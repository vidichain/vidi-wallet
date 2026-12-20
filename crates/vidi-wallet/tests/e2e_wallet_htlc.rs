// Copyright 2026 The VIDI Project Authors
// SPDX-License-Identifier: Apache-2.0
// Licensed under the Apache License, Version 2.0 — see the LICENSE file
// shipped alongside this crate. You may not use this file except in
// compliance with the License.
//! E2E — the wallet CLI HTLC escrow chain against a REAL node.
//!
//! The one chain no other test drives: the actual `vidi-wallet` binary
//! (`htlc-create` -> `htlc-claim` -> `htlc-refund`) against a hermetic
//! `vidid-genesis` ordering node, exercising BOTH arms of the chain's
//! native hash time-lock (kinds 7/8/9) and the local admission gates.
//!
//! Choreography:
//!   1. seller S funded by the honest miner flow (mine h=1..=4, seal at
//!      h=5); buyer B written test-side and still UNREGISTERED.
//!   2. dust `send` S->B at h=6 (the claim fee comes out of the claimer's
//!      balance — B needs a spendable dust first).
//!   3. local gate faces, NO network touch: timeout at the excluded floor
//!      (tip+10), above the included ceiling, zero hash, truncated hash —
//!      all exit 2 before any RPC.
//!   4. CLI `htlc-create` at h=7: the pooled face is pinned (kind 7, hash,
//!      zero secret, absolute timeout, recipient, exact atoms, nonce,
//!      witness-less registered sender, verifying signature), mined, and
//!      both balances move the exact atoms (S mines, so the tip returns).
//!   5. wrong-party guard exercised at the DOOMING belt instead: the
//!      refund-before-timeout leg below is the same class (a door-valid
//!      tx only state can doom); the claim signer check itself is pinned
//!      by the tnet-core apply tests.
//!   6. CLI `htlc-claim` at h=8: B reveals the secret; the pooled face
//!      carries the first-spend witness (B unregistered), mined, B = dust
//!      + escrow - fee exactly.
//!   7. `htlc-create` #2 with a tight timeout at h=9; the EARLY
//!      `htlc-refund` (h=10 < timeout) pools at the door (CLAIM/REFUND
//!      have no amount preflight) and is then DOOMED by the template —
//!      the block mines with an EMPTY tx prefix and the pool drains.
//!   8. the timeout sweep spares exactly the hashes the block's own
//!      refund txs target, so the refund is resubmitted at h=19 and
//!      mined AT the timeout height (h=20): the escrow returns to S
//!      atom-exactly through the refund arm, not the sweep. Claim and
//!      refund are mutually exclusive arms of one escrow.
//!   9. final faces: nonces, the escrow carry (one entry per mined height
//!      since the seal), and both CLI balance displays.
//!
//! Requirements:
//!   - env `VIDID_GENESIS_EXE` = absolute path to the vidid-genesis binary.
//!     Missing => the test FAILS with setup instructions (never a silent
//!     skip). Build it once with:
//!
//!     ```text
//!     cd vidi-node
//!     CARGO_TARGET_DIR=<target dir> cargo build -p tnet-node --bin vidid-genesis
//!     ```
//!
//! Fleet discipline: FleetLock file (same contract as the send e2e; a
//! distinct lock name so the two app E2Es never block each other).

use serde_json::Value;
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use tnet_core::keys;
use tnet_core::tx;
use tnet_core::v03::{
    addr_bytes_of_pk, addr_str, assemble_block, block_hash_v03, coinbase_for, decode_tx_v03,
    encode_block_v03, encode_seal_v03, genesis_anchor, merkle_root, pow_seed_v03, seal_leaf,
    sign_seal, tx_id_v03, tx_sign_msg, AssembleParams, BodyV03, SealV03, TxV03,
    TX_KIND_HTLC_CLAIM, TX_KIND_HTLC_CREATE, TX_KIND_HTLC_REFUND, TX_KIND_SEND,
};

// ---------------- fleet basics (file-local, mirrors the send e2e) ----------------

static FLEET_HELD: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Cross-invocation lock: one app-fleet test process at a time, app-wide
/// (distinct lock name from the send e2e so the two layers never block
/// each other).
struct FleetLock {
    path: PathBuf,
    noop: bool,
}

impl FleetLock {
    fn acquire(label: &str) -> FleetLock {
        if FLEET_HELD.swap(true, std::sync::atomic::Ordering::SeqCst) {
            return FleetLock {
                path: PathBuf::new(),
                noop: true,
            };
        }
        let path = std::env::temp_dir().join("vidi-app-e2e-htlc.lock");
        let deadline = Instant::now() + Duration::from_secs(120);
        loop {
            match std::fs::OpenOptions::new()
                .create_new(true)
                .write(true)
                .open(&path)
            {
                Ok(mut f) => {
                    let _ = writeln!(f, "{label} pid={}", std::process::id());
                    return FleetLock { path, noop: false };
                }
                Err(_) if Instant::now() < deadline => {
                    let stale = std::fs::metadata(&path)
                        .and_then(|m| m.modified())
                        .ok()
                        .and_then(|m| m.elapsed().ok())
                        .is_some_and(|age| age > Duration::from_secs(600));
                    if stale {
                        let _ = std::fs::remove_file(&path);
                        continue;
                    }
                    std::thread::sleep(Duration::from_millis(250));
                }
                Err(_) => panic!(
                    "app-e2e fleet lock {:?} held by another run for 120s — \
                     wait, then rerun; delete the file if nothing is running",
                    path
                ),
            }
        }
    }
}

impl Drop for FleetLock {
    fn drop(&mut self) {
        if !self.noop {
            let _ = std::fs::remove_file(&self.path);
        }
        FLEET_HELD.store(false, std::sync::atomic::Ordering::SeqCst);
    }
}

struct NodeProc {
    child: Child,
}

/// Owns every spawned process; Drop kills and reaps so a panic cannot leak
/// a binary that would lock the target file on Windows.
struct Kid {
    procs: Vec<NodeProc>,
}

impl Kid {
    fn new() -> Kid {
        Kid { procs: Vec::new() }
    }

    fn spawn_node(
        &mut self,
        data_dir: &Path,
        rpc: &str,
        gossip: &str,
        tag: &str,
    ) -> (PathBuf, PathBuf) {
        let exe = vidid_exe();
        let stdout_path = data_dir.join(format!("{tag}-stdout.log"));
        let stderr_path = data_dir.join(format!("{tag}-stderr.log"));
        let out = std::fs::File::create(&stdout_path)
            .unwrap_or_else(|e| panic!("create stdout log {:?}: {}", stdout_path, e));
        let err = std::fs::File::create(&stderr_path)
            .unwrap_or_else(|e| panic!("create stderr log {:?}: {}", stderr_path, e));
        let mut cmd = Command::new(&exe);
        cmd.arg("--mode").arg("ordering").arg("--data").arg(data_dir);
        cmd.arg("--gossip").arg(gossip);
        cmd.arg("--rpc").arg(rpc);
        cmd.env("TN_TEST_SKIP_GPU", "1");
        cmd.stdout(Stdio::from(out));
        cmd.stderr(Stdio::from(err));
        let child = cmd
            .spawn()
            .unwrap_or_else(|e| panic!("spawn vidid-genesis ({}): {e}", exe.display()));
        self.procs.push(NodeProc { child });
        (stdout_path, stderr_path)
    }

    fn kill_all(&mut self) {
        for mut p in self.procs.drain(..) {
            // Force tree-kill first (same face as the send e2e):
            // TerminateProcess via Child::kill can silently no-op on a
            // spawned service child; the fleet contract — no leaked
            // processes — matters more than how it dies.
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                let _ = Command::new("taskkill")
                    .args(["/F", "/T", "/PID", &p.child.id().to_string()])
                    .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
                    .output();
            }
            #[cfg(not(windows))]
            {
                let _ = p.child.kill();
            }
            let _ = p.child.wait();
        }
    }
}

impl Drop for Kid {
    fn drop(&mut self) {
        self.kill_all();
    }
}

/// The node binary path — required, loud, never a silent skip.
fn vidid_exe() -> PathBuf {
    match std::env::var("VIDID_GENESIS_EXE") {
        Ok(p) if !p.trim().is_empty() => PathBuf::from(p),
        _ => panic!(
            "VIDID_GENESIS_EXE is not set — this E2E needs a real vidid-genesis \
             binary. Build it once:\n  cd vidi-node\n  CARGO_TARGET_DIR=<target \
             dir> cargo build -p tnet-node --bin vidid-genesis\nthen export \
             VIDID_GENESIS_EXE=<target dir>/debug/vidid-genesis(.exe)"
        ),
    }
}

// ---------------- node-RPC TLS client face (one compiled shape across the family) ----------------
// The node's rpc face is TLS-only on the mainnet identity; every dial here
// (and every wallet CLI child, via TN_NODE_PIN) rides the node's own
// transport_tls module with the fingerprint the node prints on its
// startup line.
#[path = "../../../../vidi-node/crates/tnet-node/src/transport_tls.rs"]
#[allow(dead_code)]
mod node_tls_stack;

static NODE_TLS_FACE: std::sync::OnceLock<Option<std::sync::Arc<rustls::ClientConfig>>> =
    std::sync::OnceLock::new();

fn node_tls_face() -> Option<std::sync::Arc<rustls::ClientConfig>> {
    NODE_TLS_FACE
        .get_or_init(|| {
            let pins: Vec<String> = std::env::var("TN_NODE_PIN")
                .unwrap_or_default()
                .split(',')
                .map(|p| p.trim().to_string())
                .filter(|p| !p.is_empty())
                .collect();
            let face = node_tls_stack::client_face(&pins, tnet_core::keys::NETWORK)
                .unwrap_or_else(|e| panic!("node TLS client face refused: {e}"));
            if !matches!(face.enforcement, node_tls_stack::PinEnforcement::Enforce) {
                panic!(
                    "network {} is TLS-only and TN_NODE_PIN is empty — the drill \
                     must pin the node's fingerprint before dialing",
                    tnet_core::keys::NETWORK
                );
            }
            Some(face.config)
        })
        .clone()
}

#[allow(clippy::large_enum_variant)]
enum NodeLink {
    Plain(std::net::TcpStream),
    Tls(rustls::StreamOwned<rustls::ClientConnection, std::net::TcpStream>),
}

impl NodeLink {
    fn set_timeouts(&self, d: Duration) -> Result<(), ()> {
        match self {
            NodeLink::Plain(s) => {
                s.set_read_timeout(Some(d)).map_err(|_| ())?;
                s.set_write_timeout(Some(d)).map_err(|_| ())
            }
            NodeLink::Tls(s) => {
                s.sock.set_read_timeout(Some(d)).map_err(|_| ())?;
                s.sock.set_write_timeout(Some(d)).map_err(|_| ())
            }
        }
    }

    /// Half-close the request side so the node closes first — the same
    /// TIME_WAIT discipline on both faces (plaintext: TCP half-close; TLS:
    /// close_notify + flush).
    fn half_close(&mut self) {
        match self {
            NodeLink::Plain(s) => {
                let _ = s.shutdown(std::net::Shutdown::Write);
            }
            NodeLink::Tls(s) => {
                s.conn.send_close_notify();
                let _ = s.flush();
            }
        }
    }
}

impl std::io::Read for NodeLink {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        match self {
            NodeLink::Plain(s) => s.read(buf),
            NodeLink::Tls(s) => s.read(buf),
        }
    }
}

impl std::io::Write for NodeLink {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        match self {
            NodeLink::Plain(s) => s.write(buf),
            NodeLink::Tls(s) => s.write(buf),
        }
    }
    fn flush(&mut self) -> std::io::Result<()> {
        match self {
            NodeLink::Plain(s) => s.flush(),
            NodeLink::Tls(s) => s.flush(),
        }
    }
}

fn dial_node_link(addr: &str, connect_timeout: Duration) -> Option<NodeLink> {
    let sock = std::net::ToSocketAddrs::to_socket_addrs(addr)
        .ok()?
        .next()
        .and_then(|a| std::net::TcpStream::connect_timeout(&a, connect_timeout).ok())?;
    match node_tls_face() {
        Some(cfg) => match node_tls_stack::client_handshake(sock, &cfg) {
            Ok(s) => Some(NodeLink::Tls(s)),
            Err(e) => {
                eprintln!("e2e: node tls handshake failed: {e}");
                None
            }
        },
        None => Some(NodeLink::Plain(sock)),
    }
}

/// The node prints its TLS fingerprint on the startup line; the drill pins
/// it for every wallet CLI child (TN_NODE_PIN) and for its own dials.
fn node_fingerprint(stdout_path: &Path) -> String {
    let text = std::fs::read_to_string(stdout_path).unwrap_or_default();
    for line in text.lines() {
        if let Some(idx) = line.find("fingerprint=") {
            let fp = line[idx + "fingerprint=".len()..]
                .split_whitespace()
                .next()
                .unwrap_or("");
            if fp.len() == 16 {
                return fp.to_string();
            }
        }
    }
    panic!("node printed no TLS fingerprint line (stdout: {text})");
}

// ---------------- rpc helpers ----------------

fn rpc_raw(addr: &str, request: &str) -> Value {
    let mut s = dial_node_link(addr, Duration::from_secs(30))
        .unwrap_or_else(|| panic!("connect node rpc failed for {request}"));
    s.set_timeouts(Duration::from_secs(30)).expect("rpc socket options");
    s.write_all(request.as_bytes()).expect("write rpc");
    s.write_all(b"\n").expect("write rpc nl");
    s.flush().expect("flush rpc");
    let mut r = BufReader::new(s);
    let mut line = String::new();
    r.read_line(&mut line)
        .unwrap_or_else(|e| panic!("read rpc response for {request}: {e}"));
    // half-close so the node closes first (the TIME_WAIT discipline)
    r.get_mut().half_close();
    {
        use std::io::Read as _;
        loop {
            let mut sink = [0u8; 4096];
            match r.read(&mut sink) {
                Ok(0) | Err(_) => break,
                Ok(_) => {}
            }
        }
    }
    let line = line.trim();
    assert!(!line.is_empty(), "empty rpc response for {request}");
    serde_json::from_str(line)
        .unwrap_or_else(|e| panic!("bad rpc json for {request}: {e} ({line})"))
}

fn wait_listening_port(
    stdout_path: &Path,
    marker: &str,
    stderr_path: &Path,
    cap_secs: u64,
) -> String {
    let deadline = Instant::now() + Duration::from_secs(cap_secs);
    let tail = |p: &Path| -> String {
        std::fs::read_to_string(p)
            .unwrap_or_default()
            .lines()
            .rev()
            .take(20)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect::<Vec<_>>()
            .join("\n")
    };
    loop {
        if let Ok(text) = std::fs::read_to_string(stdout_path) {
            for line in text.lines() {
                if let Some(addr) = line.strip_prefix(marker) {
                    let addr = addr.trim();
                    if !addr.is_empty() {
                        return addr.to_string();
                    }
                }
            }
        }
        if Instant::now() >= deadline {
            panic!(
                "'{marker}' never appeared in stdout within {cap_secs}s — stdout tail:\n{}\n--- stderr tail:\n{}",
                tail(stdout_path),
                tail(stderr_path)
            );
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn u64_field(v: &Value, key: &str, ctx: &str) -> u64 {
    v.get(key)
        .and_then(Value::as_u64)
        .unwrap_or_else(|| panic!("{ctx}: field {key:?} missing/not u64 in {v}"))
}

fn tip_of(addr: &str) -> (u64, String) {
    let v = rpc_raw(addr, r#"{"tip":null}"#);
    let tip = v
        .get("tip")
        .cloned()
        .unwrap_or_else(|| panic!("no tip object: {v}"));
    (
        u64_field(&tip, "height", "tip"),
        tip.get("hash")
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("tip missing hash"))
            .to_string(),
    )
}

fn acct_obj(addr: &str, a_hex: &str) -> Value {
    rpc_raw(addr, &format!(r#"{{"acct":{{"a":"{a_hex}"}}}}"#))
        .get("acct")
        .cloned()
        .unwrap_or_else(|| panic!("acct response missing acct object"))
}

fn pool_obj(addr: &str) -> Value {
    rpc_raw(addr, r#"{"pool":null}"#)
        .get("pool")
        .cloned()
        .unwrap_or_else(|| panic!("pool response missing pool object"))
}

// ---------------- miner flow (honest template cycle) ----------------

fn to_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn hex32(s: &str) -> [u8; 32] {
    let b = tx::hex_to_bytes(s).unwrap_or_else(|e| panic!("bad hex32 {s}: {e}"));
    <[u8; 32]>::try_from(b.as_slice()).unwrap_or_else(|_| panic!("hex32 not 32B: {s}"))
}

fn template_call(addr: &str, miner_hex: &str, seals_hex: &[&str]) -> Value {
    let mut parts: Vec<String> = vec![format!(r#""miner":"{miner_hex}""#)];
    if !seals_hex.is_empty() {
        let list: Vec<String> = seals_hex.iter().map(|s| format!(r#""{s}""#)).collect();
        parts.push(format!(r#""seals":[{}]"#, list.join(",")));
    }
    let resp = rpc_raw(addr, &format!(r#"{{"template":{{{}}}}}"#, parts.join(",")));
    resp.get("template")
        .cloned()
        .unwrap_or_else(|| panic!("template response missing template object (err?): {resp}"))
}

/// The mined block plus the fee face the node's template declared for it
/// (the schedule demand and the verified Σ base charges) — the balance
/// identities consume the actual burn and the miner tips.
struct MinedBlock {
    hash: [u8; 32],
    fee_burned: u64,
}

#[allow(clippy::too_many_arguments)]
fn mine_from_template(
    addr: &str,
    miner_hex: &str,
    height: u64,
    prev: &mut [u8; 32],
    prev_ts: &mut u64,
    seals: Vec<SealV03>,
    expect_txs: &[String],
    label: &str,
) -> MinedBlock {
    let seal_wires: Vec<String> = seals
        .iter()
        .map(|s| to_hex(&encode_seal_v03(s).expect("encode seal")))
        .collect();
    let seal_refs: Vec<&str> = seal_wires.iter().map(|s| s.as_str()).collect();
    let tpl = template_call(addr, miner_hex, &seal_refs);
    assert_eq!(
        u64_field(&tpl, "height", "template"),
        height,
        "{label}: template height"
    );
    assert_eq!(
        tpl.get("prev").and_then(Value::as_str),
        Some(to_hex(prev).as_str()),
        "{label}: template prev must be the tip hash"
    );
    let root = tpl.get("state_root").and_then(Value::as_str).map(hex32);
    if height.is_multiple_of(50) {
        assert!(root.is_some(), "{label}: h={height} checkpoint root required");
    } else {
        assert!(root.is_none(), "{label}: h={height} must not carry a root");
    }
    let echo: Vec<String> = tpl
        .get("seals_echo")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_str).map(String::from).collect())
        .unwrap_or_else(|| panic!("{label}: seals_echo missing ({tpl})"));
    assert_eq!(echo, seal_wires, "{label}: seals_echo byte-exact");
    let tpl_txs: Vec<String> = tpl
        .get("txs")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_str).map(String::from).collect())
        .unwrap_or_else(|| panic!("{label}: template txs missing ({tpl})"));
    assert_eq!(
        tpl_txs.len(),
        expect_txs.len(),
        "{label}: pinned prefix length (template {tpl_txs:?}, want {expect_txs:?})"
    );
    for (i, got) in tpl_txs.iter().enumerate() {
        assert_eq!(got, &expect_txs[i], "{label}: pinned prefix [{i}] byte-exact");
    }
    let body_txs: Vec<TxV03> = tpl_txs
        .iter()
        .map(|h| decode_tx_v03(&tx::hex_to_bytes(h).expect("tx hex")).expect("template tx decode"))
        .collect();
    let ts = *prev_ts + 1;
    let miner: [u8; 33] = tx::hex_to_bytes(miner_hex)
        .expect("miner hex")
        .try_into()
        .expect("miner 33B");
    let params = AssembleParams {
        height,
        prev: *prev,
        ts,
        bits: u64_field(&tpl, "bits", "template") as u8,
        miner,
        state_root: root,
        // The template carries the schedule's demand and the
        // header's fee_burned claim — echo both into the assembled header
        base_fee: u64_field(&tpl, "base_fee", "template"),
        fee_burned: u64_field(&tpl, "fee_burned", "template"),
    };
    let mut block = assemble_block(
        &params,
        &BodyV03 {
            txs: body_txs,
            seals,
            vouches: vec![],
            service_vouches: vec![],
            seal_votes: vec![],
        },
    )
    .unwrap_or_else(|e| panic!("assemble template block h{height}: {e}"));
    block.header.unit.seed =
        pow_seed_v03(&block.header, block.header.unit.nonce).expect("seed");
    let hash = block_hash_v03(&block).expect("block hash");
    let face = to_hex(&encode_block_v03(&block).expect("encode block"));
    let hit = rpc_raw(addr, &format!(r#"{{"hit":{{"face":"{face}"}}}}"#));
    assert_eq!(
        hit.pointer("/hitr/ok").and_then(Value::as_bool),
        Some(true),
        "{label}: h={height} must be accepted (response: {hit})"
    );
    assert_eq!(
        hit.pointer("/hitr/height").and_then(Value::as_u64),
        Some(height),
        "{label}: hitr height echo"
    );
    *prev = hash;
    *prev_ts = ts;
    MinedBlock {
        hash,
        fee_burned: u64_field(&tpl, "fee_burned", "template"),
    }
}

fn make_seal(sk: &[u8], pk: &[u8], miner: &[u8; 33], hashes: &BTreeMap<u64, [u8; 32]>) -> SealV03 {
    let first = *hashes.keys().next().expect("non-empty range");
    let last = *hashes.keys().next_back().expect("non-empty range");
    let leaves: Vec<[u8; 32]> = hashes.iter().map(|(h, hash)| seal_leaf(*h, hash)).collect();
    let mut seal = SealV03 {
        carries_pk: true,
        miner: *miner,
        first_height: first,
        last_height: last,
        count: hashes.len() as u32,
        block_root: merkle_root(&leaves),
        pk: Some(pk.to_vec()),
        sig: Vec::new(),
    };
    sign_seal(sk, pk, &mut seal).expect("seal signs");
    seal
}

// ---------------- CLI helpers ----------------

/// Run the wallet CLI to completion; (exit code, stdout, stderr).
fn wallet_cli(args: &[&str]) -> (i32, String, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_vidi-wallet"))
        .args(args)
        .output()
        .unwrap_or_else(|e| panic!("spawn vidi-wallet {:?}: {e}", args));
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).to_string(),
        String::from_utf8_lossy(&out.stderr).to_string(),
    )
}

/// Write an sk file the way `keygen` stores it, with the same best-effort
/// ACL tightening so `require_private` passes everywhere.
fn write_key_file(path: &Path, sk: &[u8]) {
    keys::bytes_save(path, sk).expect("write key file");
    #[cfg(windows)]
    {
        let _ = Command::new("icacls")
            .arg(path)
            .args([
                "/inheritance:r",
                "/grant:r",
                &format!("{}:F", std::env::var("USERNAME").unwrap_or_default()),
            ])
            .output();
    }
}

/// atoms -> the CLI's own display string (N.MM, 2 decimals — intentionally
/// lossy; the raw acct RPC is the exact-atom source of truth).
fn fmt_atoms(atoms: u64) -> String {
    format!(
        "{}.{:02}",
        atoms / 1_000_000_000,
        (atoms % 1_000_000_000) / 10_000_000
    )
}

/// exact atoms -> the tVIDI literal the CLI's parse_amount accepts (9 frac digits)
fn atoms_literal(atoms: u64) -> String {
    format!("0.{atoms:09}")
}

/// Read the pk back out of a key file (sk -> addr via addr_of_sk face).
fn read_pk(key: &Path) -> Vec<u8> {
    let sk = keys::sk_load(key).expect("read key");
    let (_addr, pk) = keys::addr_of_sk(&sk).expect("pk from sk");
    pk
}

// ---------------- the drill ----------------

/// sha256 of 32 bytes of 0x53 — a fixed KAT so the escrow hash in this
/// drill is reproducible without pulling a hasher crate into the test.
const SECRET: [u8; 32] = [0x53; 32];
const SECRET_HEX: &str = "5353535353535353535353535353535353535353535353535353535353535353";
const HASH_HEX: &str = "c4ed6cc9444165adc1760e90422af0c023ae0b01e1c5f52a6a17c3d719190469";

#[test]
fn e2e_wallet_cli_htlc_escrow_full_chain() {
    let _lock = FleetLock::acquire("e2e_wallet_cli_htlc_escrow_full_chain");
    let t0 = Instant::now();

    // ---- identities: S = seller/creator (deterministic seed), B = buyer
    // (deterministic seed, written test-side, still unregistered)
    let seed_s: [u8; 32] = std::array::from_fn(|i| (i as u8).wrapping_mul(41).wrapping_add(23));
    let (s_sk, s_pk) = keys::keypair_from_seed(&seed_s);
    let s_from = addr_bytes_of_pk(&s_pk);
    let s_hex66 = tx::hex(&s_from);
    let s_disp = addr_str(&s_from);
    let seed_b: [u8; 32] = std::array::from_fn(|i| (i as u8).wrapping_mul(53).wrapping_add(29));
    let (b_sk, b_pk) = keys::keypair_from_seed(&seed_b);
    let b_from = addr_bytes_of_pk(&b_pk);
    let b_hex66 = tx::hex(&b_from);
    let b_disp = addr_str(&b_from);
    assert_ne!(s_disp, b_disp, "the two identities must differ");

    let uniq = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock")
        .as_nanos();
    let base = std::env::temp_dir().join(format!("e2ewallethtlc_{}_{}", std::process::id(), uniq));
    std::fs::create_dir_all(&base).expect("temp base");
    let key_s = base.join("seller.key");
    let key_b = base.join("buyer.key");
    write_key_file(&key_s, &s_sk);
    write_key_file(&key_b, &b_sk);

    // ---- fleet: one ordering node, address learned off its stdout line
    let mut kid = Kid::new();
    let dir = base.join("ordering");
    std::fs::create_dir_all(&dir).expect("data dir");
    let (out1, err1) = kid.spawn_node(&dir, "127.0.0.1:0", "127.0.0.1:0", "node-1");
    let rpc = wait_listening_port(&out1, "node rpc listening on ", &err1, 60);
    // pin the node's TLS fingerprint before ANY dial (the e2e's own and
    // every wallet CLI child's — children inherit this process env)
    let fp = node_fingerprint(&out1);
    std::env::set_var("TN_NODE_TLS", "1");
    std::env::set_var("TN_NODE_PIN", &fp);
    let anchor = genesis_anchor().expect("genesis anchor");
    assert_eq!(tip_of(&rpc), (0, to_hex(&anchor)), "fresh node at the anchor");

    // ---- 1: fund S by mining, then release the escrow with a seal
    let miner_hex = s_hex66.clone();
    let mut prev = anchor;
    let mut prev_ts: u64 = 0;
    let mut hashes: BTreeMap<u64, [u8; 32]> = BTreeMap::new();
    for h in 1..=4u64 {
        let mb = mine_from_template(&rpc, &miner_hex, h, &mut prev, &mut prev_ts, vec![], &[], "mine");
        hashes.insert(h, mb.hash);
    }
    let fund: u64 = (1..=4u64).map(|h| coinbase_for(h).0).sum();
    let seal = make_seal(&s_sk, &s_pk, &s_from, &hashes);
    mine_from_template(&rpc, &miner_hex, 5, &mut prev, &mut prev_ts, vec![seal], &[], "seal block");
    let acct_s = acct_obj(&rpc, &s_hex66);
    assert_eq!(u64_field(&acct_s, "balance", "S funded"), fund);
    assert_eq!(
        acct_s.get("registered").and_then(Value::as_bool),
        Some(true),
        "first-seal registration"
    );

    // ---- 2: dust send S->B at h=6 — the claim fee rides the claimer's
    // own balance (margin-2 pricing ≈ 58k atoms on this chain face), so
    // the dust must comfortably cover the claim's fee
    let dust: u64 = 200_000;
    let (code, out, err) = wallet_cli(&["send", key_s.to_str().expect("key path"), &rpc, &b_disp, &atoms_literal(dust)]);
    assert_eq!(code, 0, "dust send must exit 0 (stderr: {err})");
    assert!(out.starts_with("accepted: send"), "dust send accepted (stdout: {out})");
    let pool = pool_obj(&rpc);
    assert_eq!(u64_field(&pool, "size", "pool (dust)"), 1);
    let face_dust = pool.get("txs").and_then(Value::as_array).and_then(|a| a.first()).and_then(Value::as_str)
        .unwrap_or_else(|| panic!("pool must list the dust face ({pool})"))
        .to_string();
    let tx_dust = decode_tx_v03(&tx::hex_to_bytes(&face_dust).expect("face hex")).expect("decode");
    assert_eq!(tx_dust.kind, TX_KIND_SEND);
    assert_eq!(tx_dust.amount, dust, "exact dust atoms");
    let mb6 = mine_from_template(&rpc, &miner_hex, 6, &mut prev, &mut prev_ts, vec![], &[face_dust], "dust block");
    let tip_dust = tx_dust.fee - mb6.fee_burned;
    let s_after_dust = fund - dust - tx_dust.fee + tip_dust; // S mines: the tip comes back
    let acct_s = acct_obj(&rpc, &s_hex66);
    assert_eq!(u64_field(&acct_s, "balance", "S after dust"), s_after_dust);
    assert_eq!(
        u64_field(&acct_obj(&rpc, &b_hex66), "balance", "B after dust"),
        dust
    );

    // ---- 3: local gate faces, exit 2 BEFORE any network touch
    // (a) the excluded floor: timeout == tip+10 is refused locally
    let (code, _o, err) = wallet_cli(&["htlc-create", key_s.to_str().expect("key path"), &rpc, &b_disp, &atoms_literal(8_000), HASH_HEX, "16"]);
    assert_eq!(code, 2, "timeout at the excluded floor must exit 2");
    assert!(err.contains("outside"), "window refusal text (stderr: {err})");
    // (b) above the included ceiling: tip+43200+1
    let (code, _o, err) = wallet_cli(&["htlc-create", key_s.to_str().expect("key path"), &rpc, &b_disp, &atoms_literal(8_000), HASH_HEX, "43207"]);
    assert_eq!(code, 2, "timeout above the ceiling must exit 2");
    assert!(err.contains("outside"), "window refusal text (stderr: {err})");
    // (c) zero hash — an escrow no secret could ever claim
    let (code, _o, err) = wallet_cli(&["htlc-create", key_s.to_str().expect("key path"), &rpc, &b_disp, &atoms_literal(8_000), &"00".repeat(32), "40"]);
    assert_eq!(code, 2, "zero hash must exit 2");
    assert!(err.contains("nonzero"), "zero-hash refusal text (stderr: {err})");
    // (d) truncated hash — a commitment is never shorthand
    let (code, _o, err) = wallet_cli(&["htlc-create", key_s.to_str().expect("key path"), &rpc, &b_disp, &atoms_literal(8_000), "c4ed6cc9", "40"]);
    assert_eq!(code, 2, "truncated hash must exit 2");
    assert!(err.contains("bad htlc hash"), "hash refusal text (stderr: {err})");

    // ---- 4: htlc-create at h=7 (tip=6: the window is (16, 43206])
    let amount1: u64 = 8_000;
    let timeout1: u64 = 40;
    let (code, out, err) = wallet_cli(&[
        "htlc-create",
        key_s.to_str().expect("key path"),
        &rpc,
        &b_disp,
        &atoms_literal(amount1),
        HASH_HEX,
        &timeout1.to_string(),
    ]);
    assert_eq!(code, 0, "htlc-create must exit 0 (stderr: {err})");
    assert!(out.starts_with("accepted: htlc-create"), "create accepted (stdout: {out})");
    assert!(err.contains(&format!("to: {b_disp}")), "recipient echo (stderr: {err})");
    assert!(err.contains(&format!("hash: {HASH_HEX}")), "hash echo (stderr: {err})");
    assert!(
        err.contains(&format!("timeout: {timeout1}")),
        "timeout echo (stderr: {err})"
    );
    let pool = pool_obj(&rpc);
    assert_eq!(u64_field(&pool, "size", "pool (create #1)"), 1);
    let face1 = pool.get("txs").and_then(Value::as_array).and_then(|a| a.first()).and_then(Value::as_str)
        .unwrap_or_else(|| panic!("pool must list the create face ({pool})"))
        .to_string();
    let tx1 = decode_tx_v03(&tx::hex_to_bytes(&face1).expect("face hex")).expect("decode pooled create");
    assert_eq!(tx1.kind, TX_KIND_HTLC_CREATE);
    let f1 = tx1.htlc.as_ref().expect("create carries htlc fields");
    assert_eq!(f1.hash, hex32(HASH_HEX), "escrow hash exact");
    assert_eq!(f1.secret, [0u8; 32], "create carries no secret");
    assert_eq!(f1.timeout, timeout1, "absolute timeout height");
    assert_eq!(addr_str(&tx1.to), b_disp, "recipient must be B");
    assert_eq!(tx1.amount, amount1, "exact escrow atoms");
    assert_eq!(tx1.nonce, 1, "nonce after the dust send");
    assert!(tx1.first_pk.is_none(), "registered seller omits the witness");
    assert!(keys::verify(&s_pk, &tx_sign_msg(&tx1).expect("preimage"), &tx1.sig), "create signature verifies");
    let id1 = to_hex(&tx_id_v03(&tx1).expect("tx id"));
    let accepted_line = out.lines().find(|l| l.starts_with("accepted:")).unwrap_or_else(|| panic!("accepted line (stdout: {out})"));
    let id1_prefix = accepted_line.split("(tx ").nth(1).unwrap_or_else(|| panic!("tx id prefix (line: {accepted_line})")).trim_end_matches(')');
    assert!(id1.starts_with(id1_prefix), "CLI id prefix must match the pooled tx id ({id1_prefix} vs {id1})");
    let mb7 = mine_from_template(&rpc, &miner_hex, 7, &mut prev, &mut prev_ts, vec![], &[face1], "create #1 block");
    assert_eq!(u64_field(&pool_obj(&rpc), "size", "pool drained (create)"), 0);
    let s_after_create = s_after_dust - amount1 - mb7.fee_burned; // spend + burned; tip returns to S
    let acct_s = acct_obj(&rpc, &s_hex66);
    assert_eq!(u64_field(&acct_s, "balance", "S after create #1"), s_after_create);
    assert_eq!(u64_field(&acct_obj(&rpc, &b_hex66), "balance", "B still dust"), dust);

    // ---- 5+6: htlc-claim at h=8 — B reveals the secret
    let secret_hex: String = "53".repeat(32);
    let (code, out, err) = wallet_cli(&["htlc-claim", key_b.to_str().expect("key path"), &rpc, HASH_HEX, &secret_hex]);
    assert_eq!(code, 0, "htlc-claim must exit 0 (stderr: {err})");
    assert!(out.starts_with("accepted: htlc-claim"), "claim accepted (stdout: {out})");
    assert!(err.contains(&format!("hash: {HASH_HEX}")), "claim hash echo (stderr: {err})");
    assert!(err.contains(&format!("secret: {secret_hex}")), "claim secret echo (stderr: {err})");
    let pool = pool_obj(&rpc);
    assert_eq!(u64_field(&pool, "size", "pool (claim)"), 1);
    let face2 = pool.get("txs").and_then(Value::as_array).and_then(|a| a.first()).and_then(Value::as_str)
        .unwrap_or_else(|| panic!("pool must list the claim face ({pool})"))
        .to_string();
    let tx2 = decode_tx_v03(&tx::hex_to_bytes(&face2).expect("face hex")).expect("decode pooled claim");
    assert_eq!(tx2.kind, TX_KIND_HTLC_CLAIM);
    let f2 = tx2.htlc.as_ref().expect("claim carries htlc fields");
    assert_eq!(f2.hash, hex32(HASH_HEX));
    assert_eq!(f2.secret, SECRET, "the revealed secret rides the claim");
    assert_eq!(f2.timeout, 0, "lazy timeout is structurally zero");
    assert_eq!(tx2.to, [0u8; 33], "lazy recipient is structurally zero");
    assert_eq!(tx2.amount, 0, "lazy amount is structurally zero");
    assert_eq!(tx::hex(&tx2.from), b_hex66, "the claim signer must be B");
    assert_eq!(tx2.nonce, 0, "B's first tx");
    let b_pk_file = read_pk(&key_b);
    assert_eq!(tx2.first_pk.as_deref(), Some(b_pk_file.as_slice()), "unregistered buyer MUST carry the witness");
    assert!(keys::verify(&b_pk, &tx_sign_msg(&tx2).expect("preimage"), &tx2.sig), "claim signature verifies");
    let mb8 = mine_from_template(&rpc, &miner_hex, 8, &mut prev, &mut prev_ts, vec![], &[face2], "claim block");
    assert_eq!(u64_field(&pool_obj(&rpc), "size", "pool drained (claim)"), 0);
    // B is not the miner: pays the full fee; the tip lands on S
    let b_after_claim = dust + amount1 - tx2.fee;
    let s_after_claim = s_after_create + (tx2.fee - mb8.fee_burned);
    assert_eq!(
        u64_field(&acct_obj(&rpc, &b_hex66), "balance", "B after claim"),
        b_after_claim,
        "escrow + dust - fee, exact atoms"
    );
    let acct_s = acct_obj(&rpc, &s_hex66);
    assert_eq!(u64_field(&acct_s, "balance", "S after claim"), s_after_claim);
    assert_eq!(u64_field(&acct_s, "nonce", "S nonce"), 2, "dust + create #1");
    assert_eq!(u64_field(&acct_obj(&rpc, &b_hex66), "nonce", "B nonce"), 1);

    // ---- 7: create #2 with a tight timeout at h=9, then the EARLY refund
    // pools at the door (CLAIM/REFUND carry no amount preflight) and the
    // template DOOMS it — the block mines empty and the pool drains
    let amount2: u64 = 3_000;
    let timeout2: u64 = 20; // tip=8: the window is (18, 43208]
    let hash2_hex = "b7".repeat(32);
    let (code, out, err) = wallet_cli(&[
        "htlc-create",
        key_s.to_str().expect("key path"),
        &rpc,
        &b_disp,
        &atoms_literal(amount2),
        &hash2_hex,
        &timeout2.to_string(),
    ]);
    assert_eq!(code, 0, "htlc-create #2 must exit 0 (stderr: {err})");
    assert!(out.starts_with("accepted: htlc-create"), "create #2 accepted (stdout: {out})");
    let pool = pool_obj(&rpc);
    assert_eq!(u64_field(&pool, "size", "pool (create #2)"), 1);
    let face3 = pool.get("txs").and_then(Value::as_array).and_then(|a| a.first()).and_then(Value::as_str)
        .unwrap_or_else(|| panic!("pool must list the create #2 face ({pool})"))
        .to_string();
    let mb9 = mine_from_template(&rpc, &miner_hex, 9, &mut prev, &mut prev_ts, vec![], &[face3], "create #2 block");
    let s_after_create2 = s_after_claim - amount2 - mb9.fee_burned;
    assert_eq!(
        u64_field(&acct_obj(&rpc, &s_hex66), "balance", "S after create #2"),
        s_after_create2
    );

    // the EARLY refund: h=10 < timeout2=20 — door-valid, state-doomed
    let (code, out, _err) = wallet_cli(&["htlc-refund", key_s.to_str().expect("key path"), &rpc, &hash2_hex]);
    assert_eq!(code, 0, "the early refund pools at the door (stdout: {out})");
    assert!(out.starts_with("accepted: htlc-refund"), "early refund pooled (stdout: {out})");
    let mb10 = mine_from_template(&rpc, &miner_hex, 10, &mut prev, &mut prev_ts, vec![], &[], "doomed refund block");
    let _ = mb10;
    assert_eq!(
        u64_field(&pool_obj(&rpc), "size", "pool after dooming"),
        0,
        "the template's doomed arm must evict the pre-timeout refund"
    );
    assert_eq!(
        u64_field(&acct_obj(&rpc, &s_hex66), "balance", "S unchanged by the doomed refund"),
        s_after_create2,
        "nothing settled: the escrow did not move and no fee was charged"
    );

    // ---- 8: the refund must land AT the timeout height — the block at
    // h >= timeout sweeps every expired escrow EXCEPT the hashes its own
    // refund txs target (the sweep and the refund arm are one settlement
    // face), so drain to h=19, resubmit, and mine h=20 carrying the refund
    for h in 11..=19u64 {
        mine_from_template(&rpc, &miner_hex, h, &mut prev, &mut prev_ts, vec![], &[], "drain to timeout");
    }
    assert_eq!(tip_of(&rpc).0, 19, "tip sits one below the timeout height");
    let (code, out, _err) = wallet_cli(&["htlc-refund", key_s.to_str().expect("key path"), &rpc, &hash2_hex]);
    assert_eq!(code, 0, "the refund at the timeout height must exit 0 (stderr)");
    assert!(out.starts_with("accepted: htlc-refund"), "refund accepted (stdout: {out})");
    let pool = pool_obj(&rpc);
    assert_eq!(u64_field(&pool, "size", "pool (refund)"), 1);
    let face4 = pool.get("txs").and_then(Value::as_array).and_then(|a| a.first()).and_then(Value::as_str)
        .unwrap_or_else(|| panic!("pool must list the refund face ({pool})"))
        .to_string();
    let tx4 = decode_tx_v03(&tx::hex_to_bytes(&face4).expect("face hex")).expect("decode pooled refund");
    assert_eq!(tx4.kind, TX_KIND_HTLC_REFUND);
    let f4 = tx4.htlc.as_ref().expect("refund carries htlc fields");
    assert_eq!(f4.hash, hex32(&hash2_hex));
    assert_eq!(f4.secret, [0u8; 32], "refund carries no secret");
    assert_eq!(tx4.nonce, 3, "refund nonce after dust/create1/create2");
    assert!(tx4.first_pk.is_none(), "registered seller omits the witness");
    let mb20 = mine_from_template(&rpc, &miner_hex, 20, &mut prev, &mut prev_ts, vec![], &[face4], "refund block");
    assert_eq!(u64_field(&pool_obj(&rpc), "size", "pool drained (refund)"), 0);
    assert_eq!(tip_of(&rpc).0, 20, "the refund settled at the timeout height");
    let s_final = s_after_create2 - mb20.fee_burned + amount2; // fee burned; the escrow returns
    let acct_s = acct_obj(&rpc, &s_hex66);
    assert_eq!(u64_field(&acct_s, "balance", "S final"), s_final, "escrow #2 returned atom-exactly");
    assert_eq!(u64_field(&acct_s, "nonce", "S final nonce"), 4);

    // ---- 9: the escrow carry + both CLI balance displays
    assert_eq!(
        u64_field(&acct_s, "escrow", "S final escrow"),
        (5..=20u64).map(|h| coinbase_for(h).0).sum::<u64>(),
        "escrow = one fresh entry per mined height since the seal (h=5..=20)"
    );
    assert_eq!(u64_field(&acct_s, "escrow_entries", "S escrow entries"), 16);
    let (code, out, _) = wallet_cli(&["balance", key_s.to_str().expect("key path"), &rpc]);
    assert_eq!(code, 0);
    assert!(
        out.contains(&format!("balance: {} tVIDI", fmt_atoms(s_final))),
        "final S display (stdout: {out})"
    );
    let (code, out, _) = wallet_cli(&["balance", key_b.to_str().expect("key path"), &rpc]);
    assert_eq!(code, 0);
    assert!(
        out.contains(&format!("balance: {} tVIDI", fmt_atoms(b_after_claim))),
        "final B display (stdout: {out})"
    );
    kid.kill_all();
    println!(
        "e2e-wallet-htlc: ok — create/claim/refund over a real node, both arms \
         settled atom-exactly, doomed pre-timeout refund evicted by the template, \
         tip 21, {amount1} escrowed->claimed, {amount2} escrowed->refunded, {:?}",
        t0.elapsed()
    );
}
