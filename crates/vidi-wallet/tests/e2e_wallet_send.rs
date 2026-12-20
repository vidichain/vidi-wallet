// Copyright 2026 The VIDI Project Authors
// SPDX-License-Identifier: Apache-2.0
// Licensed under the Apache License, Version 2.0 — see the LICENSE file
// shipped alongside this crate. You may not use this file except in
// compliance with the License.
//! E2E — the wallet CLI full chain against a REAL node.
//!
//! The one chain no other test drives: the actual `vidi-wallet` binary
//! (keygen -> show -> balance -> send x2) against a hermetic `vidid-genesis`
//! ordering node, with the honest miner flow funding the wallet, and every
//! settlement reconciled from the node's own face (acct balances, nonce,
//! registry, mempool drain, exact-atom conservation).
//!
//! Choreography:
//!   1. key written test-side (deterministic seed, ACL-tightened) -> the CLI
//!      `show` must echo the address computed independently from tnet-core.
//!   2. mine h=1..=4 by the wallet identity -> income sits in escrow
//!      (balance 0); a seal over [1..=4] rides h=5 -> balance = the exact
//!      sum of the miner shares.
//!   3. CLI `balance` -> the display face must match the node's acct.
//!   4. CLI `keygen` (fresh random key) -> the recipient.
//!   5. CLI `send` #1 (payer unregistered: witness carried) -> the pooled
//!      face is decoded and pinned (from/to/amount/nonce/first_pk), mined at
//!      h=6, mempool drains, both balances move the exact atoms, nonce 0->1,
//!      registry flips.
//!   6. CLI `send` #2 (payer now registered: witness-less face) -> mined at
//!      h=7 -> second exact-atom settlement.
//!   7. conservation: sender delta == recipient gain + burn - tips (W mines),
//!      escrow
//!      outstanding = the carrying block's own fresh coinbase only.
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
//! Fleet discipline: FleetLock file (same contract as tnet-node tests/common);
//! the node rides `:0` and the address is learned off its own
//! stdout listening line (local learner, no reserve windows).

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
    encode_block_v03, encode_seal_v03, genesis_anchor, merkle_root, pow_seed_v03,
    seal_leaf, sign_seal, tx_id_v03, tx_sign_msg, AssembleParams, BodyV03, SealV03, TxV03,
    TX_KIND_SEND,
};

// ---------------- fleet basics (file-local, mirrors tnet-node tests/common) ----------------

static FLEET_HELD: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Cross-invocation lock: one app-fleet test process at a time, app-wide
/// (distinct lock name from the tnet-node fleet lock so the two layers
/// never block each other — a node fleet drill and an app E2E MAY run
/// concurrently, they bind disjoint reserved ports).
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
        let path = std::env::temp_dir().join("vidi-app-e2e-send.lock");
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

    fn spawn_node(&mut self, data_dir: &Path, rpc: &str, gossip: &str, tag: &str) -> (PathBuf, PathBuf) {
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
            // Force tree-kill first (see the vault k-of-n e2e over in
            // vidi-vault for the why): TerminateProcess via Child::kill can
            // silently no-op on a spawned service child; the fleet contract —
            // no leaked processes — matters more than how it dies.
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
    // Drain to EOF before dropping - the node then closes first, so
    // this client never lands in TIME_WAIT on its ephemeral port (Windows
    // reuses the same source port for the next connect to the same node
    // port -> WSAEADDRINUSE under gate pressure).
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

/// Local learner (this crate's tests cannot reach tnet-node's
/// common::wait_listening_port). Reads the node's own stdout listening line
/// — readiness AND address discovery in one wait; deadline-bounded with
/// stdout/stderr tails on timeout.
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
    let tip = v.get("tip").cloned().unwrap_or_else(|| panic!("no tip object: {v}"));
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

// ---------------- miner flow (honest template cycle, from the soak drill) ----------------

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
    let seal_wires: Vec<String> = seals.iter().map(|s| to_hex(&encode_seal_v03(s).expect("encode seal"))).collect();
    let seal_refs: Vec<&str> = seal_wires.iter().map(|s| s.as_str()).collect();
    let tpl = template_call(addr, miner_hex, &seal_refs);
    assert_eq!(u64_field(&tpl, "height", "template"), height, "{label}: template height");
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
    block.header.unit.seed = pow_seed_v03(&block.header, block.header.unit.nonce).expect("seed");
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
    let leaves: Vec<[u8; 32]> = hashes
        .iter()
        .map(|(h, hash)| seal_leaf(*h, hash))
        .collect();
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

// ---------------- the drill ----------------

#[test]
fn e2e_wallet_cli_send_full_chain() {
    let _lock = FleetLock::acquire("e2e_wallet_cli_send_full_chain");
    let t0 = Instant::now();

    // ---- identities: W = wallet under test (deterministic seed), R via CLI keygen
    let seed_w: [u8; 32] = std::array::from_fn(|i| (i as u8).wrapping_mul(37).wrapping_add(11));
    let (w_sk, w_pk) = keys::keypair_from_seed(&seed_w);
    let w_from = addr_bytes_of_pk(&w_pk);
    let w_hex66 = tx::hex(&w_from);
    let w_disp = addr_str(&w_from);

    let uniq = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock")
        .as_nanos();
    let base = std::env::temp_dir().join(format!("e2ewallet_{}_{}", std::process::id(), uniq));
    std::fs::create_dir_all(&base).expect("temp base");
    let key_w = base.join("wallet.key");
    write_key_file(&key_w, &w_sk);

    // ---- fleet: one ordering node.
    // The node's rpc and gossip ride `:0` and the rpc address
    // is learned off its own listening line (the learn IS the readiness).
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

    // ---- 1: CLI `show` must echo the independently computed identity
    let (code, out, err) = wallet_cli(&["show", key_w.to_str().expect("key path")]);
    assert_eq!(code, 0, "show must exit 0 (stderr: {err})");
    let shown = out
        .lines()
        .find_map(|l| l.strip_prefix("address: "))
        .unwrap_or_else(|| panic!("show printed no address (stdout: {out})"))
        .to_string();
    assert_eq!(shown, w_disp, "CLI show must echo the computed display address");

    // ---- 2: fund W by mining, then release the escrow with a seal
    let miner_hex = w_hex66.clone();
    let mut prev = anchor;
    let mut prev_ts: u64 = 0;
    let mut hashes: BTreeMap<u64, [u8; 32]> = BTreeMap::new();
    for h in 1..=4u64 {
        let mb = mine_from_template(&rpc, &miner_hex, h, &mut prev, &mut prev_ts, vec![], &[], "mine");
        hashes.insert(h, mb.hash);
    }
    let mut acct_w = acct_obj(&rpc, &w_hex66);
    assert_eq!(u64_field(&acct_w, "balance", "W escrowed"), 0, "income must sit in escrow");
    assert_eq!(
        u64_field(&acct_w, "escrow_entries", "W escrowed"),
        4,
        "one escrow entry per mined height"
    );
    let fund: u64 = (1..=4u64).map(|h| coinbase_for(h).0).sum();
    let seal = make_seal(&w_sk, &w_pk, &w_from, &hashes);
    mine_from_template(&rpc, &miner_hex, 5, &mut prev, &mut prev_ts, vec![seal], &[], "seal block");
    acct_w = acct_obj(&rpc, &w_hex66);
    assert_eq!(
        u64_field(&acct_w, "balance", "W funded"),
        fund,
        "seal [1..=4] must release exactly the miner shares"
    );
    assert_eq!(u64_field(&acct_w, "escrow_entries", "W after seal"), 1);

    // ---- 3: CLI `balance` display face must match the node acct
    let (code, out, err) = wallet_cli(&["balance", key_w.to_str().expect("key path"), &rpc]);
    assert_eq!(code, 0, "balance must exit 0 (stderr: {err})");
    assert!(
        out.contains(&format!("balance: {} tVIDI", fmt_atoms(fund))),
        "balance display must be fmt_atoms(fund) (stdout: {out})"
    );
    assert!(out.contains("used nonce: 0"), "nonce face (stdout: {out})");
    // First-seal registration: the payer mined AND sealed, so the registry
    // already holds its pk — no tx has been spent yet.
    assert!(
        out.contains("registered: yes"),
        "first-seal registration must show before any spend (stdout: {out})"
    );

    // ---- 4: recipient via the real keygen path
    let key_r = base.join("recipient.key");
    let (code, out, err) = wallet_cli(&["keygen", key_r.to_str().expect("key path")]);
    assert_eq!(code, 0, "keygen must exit 0 (stderr: {err})");
    let r_disp = out
        .lines()
        .find_map(|l| l.strip_prefix("address: "))
        .unwrap_or_else(|| panic!("keygen printed no address (stdout: {out})"))
        .to_string();
    assert!(tnet_core::tx::addr_valid(&r_disp).is_ok(), "keygen address must validate");
    // refuse to overwrite a key (fail-closed surface, live)
    let (code, _o, err) = wallet_cli(&["keygen", key_r.to_str().expect("key path")]);
    assert_eq!(code, 1, "keygen must refuse to overwrite");
    assert!(err.contains("refusing to overwrite"), "refusal text (stderr: {err})");

    // ---- 5: send #1 — payer already registered by its first seal,
    // so the CLI omits the first-spend witness
    let amount1: u64 = 8_000;
    let (code, out, err) = wallet_cli(&[
        "send",
        key_w.to_str().expect("key path"),
        &rpc,
        &r_disp,
        &atoms_literal(amount1),
    ]);
    assert_eq!(code, 0, "send #1 must exit 0 (stderr: {err})");
    assert!(
        out.starts_with("accepted: send"),
        "send #1 must be accepted (stdout: {out})"
    );
    let accepted_line = out
        .lines()
        .find(|l| l.starts_with("accepted:"))
        .unwrap_or_else(|| panic!("send #1 must print an accepted line (stdout: {out})"))
        .to_string();
    let id1_prefix = accepted_line
        .split("(tx ")
        .nth(1)
        .unwrap_or_else(|| panic!("send #1 must print the tx id (line: {accepted_line})"))
        .trim_end_matches(')')
        .to_string();
    // the pooled face must decode to exactly what the CLI meant
    let pool = pool_obj(&rpc);
    assert_eq!(u64_field(&pool, "size", "pool (send #1)"), 1);
    let face1 = pool
        .get("txs")
        .and_then(Value::as_array)
        .and_then(|a| a.first())
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("pool must list the wire face ({pool})"))
        .to_string();
    let tx1 = decode_tx_v03(&tx::hex_to_bytes(&face1).expect("face hex")).expect("decode pooled tx");
    assert_eq!(tx1.kind, TX_KIND_SEND);
    assert_eq!(tx::hex(&tx1.from), w_hex66, "sender must be W");
    assert_eq!(addr_str(&tx1.to), r_disp, "recipient must be R");
    assert_eq!(tx1.amount, amount1, "exact atoms");
    assert_eq!(tx1.nonce, 0, "first tx nonce 0");
    assert!(tx1.fee > 0, "THE FLIP: the wallet prices a real fee from the status face");
    assert!(
        tx1.first_pk.is_none(),
        "registered payer (first-seal) must omit the witness"
    );
    assert!(keys::verify(&w_pk, &tx_sign_msg(&tx1).expect("preimage"), &tx1.sig), "signature must verify");
    let id1 = to_hex(&tx_id_v03(&tx1).expect("tx id"));
    assert!(
        id1.starts_with(&id1_prefix),
        "CLI-printed id prefix must match the pooled tx id ({id1_prefix} vs {id1})"
    );
    // mine h=6 carrying exactly this face; pool drains
    let mb6 = mine_from_template(&rpc, &miner_hex, 6, &mut prev, &mut prev_ts, vec![], &[face1], "tx1 block");
    assert_eq!(u64_field(&pool_obj(&rpc), "size", "pool drained"), 0);
    // The wallet prices with TWO blocks of compound headroom
    // against a decaying schedule — the overpay above the landing charge is
    // the miner's tip, and W mines every block, so the tip comes right back
    let tip1 = tx1.fee - mb6.fee_burned;
    assert!(tip1 > 0, "margin-2 pricing must overpay the decaying schedule");
    acct_w = acct_obj(&rpc, &w_hex66);
    assert_eq!(u64_field(&acct_w, "balance", "W after tx1"), fund - amount1 - tx1.fee + tip1);
    assert_eq!(u64_field(&acct_w, "nonce", "W after tx1"), 1);
    assert_eq!(u64_field(&acct_obj(&rpc, &tx::hex(&addr_bytes_of_pk(&read_pk(&key_r)))), "balance", "R after tx1"), amount1);
    assert!(acct_w.get("registered").and_then(Value::as_bool) == Some(true), "registered since the first seal");

    // ---- 6: send #2 — registered payer, witness-less face
    let amount2: u64 = 1_000;
    let (code, out, err) = wallet_cli(&[
        "send",
        key_w.to_str().expect("key path"),
        &rpc,
        &r_disp,
        &atoms_literal(amount2),
    ]);
    assert_eq!(code, 0, "send #2 must exit 0 (stderr: {err})");
    assert!(out.starts_with("accepted: send"), "send #2 accepted (stdout: {out})");
    let pool = pool_obj(&rpc);
    assert_eq!(u64_field(&pool, "size", "pool (send #2)"), 1);
    let face2 = pool
        .get("txs")
        .and_then(Value::as_array)
        .and_then(|a| a.first())
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("pool must list the face ({pool})"))
        .to_string();
    let tx2 = decode_tx_v03(&tx::hex_to_bytes(&face2).expect("face hex")).expect("decode");
    assert_eq!(tx2.nonce, 1, "second tx nonce 1");
    assert!(tx2.first_pk.is_none(), "registered payer must omit the witness");
    let mb7 = mine_from_template(&rpc, &miner_hex, 7, &mut prev, &mut prev_ts, vec![], &[face2], "tx2 block");

    // ---- 7: reconcile + conservation
    assert_eq!(tip_of(&rpc).0, 7);
    acct_w = acct_obj(&rpc, &w_hex66);
    let acct_r = acct_obj(&rpc, &tx::hex(&addr_bytes_of_pk(&read_pk(&key_r))));
    let tip2 = tx2.fee - mb7.fee_burned;
    assert_eq!(u64_field(&acct_w, "balance", "W final"), fund - amount1 - amount2 - tx1.fee - tx2.fee + tip1 + tip2);
    assert_eq!(u64_field(&acct_w, "nonce", "W final"), 2);
    assert_eq!(u64_field(&acct_r, "balance", "R final"), amount1 + amount2);
    assert_eq!(
        u64_field(&acct_w, "escrow", "W final"),
        (5..=7u64).map(|h| coinbase_for(h).0).sum::<u64>(),
        "escrow = one fresh entry per block W mined since the seal (h=5,6,7)"
    );
    // CLI balance faces for both sides one last time
    let (code, out, _) = wallet_cli(&["balance", key_w.to_str().expect("key path"), &rpc]);
    assert_eq!(code, 0);
    assert!(
        out.contains(&format!("balance: {} tVIDI", fmt_atoms(fund - amount1 - amount2 - tx1.fee - tx2.fee + tip1 + tip2))),
        "final W display (stdout: {out})"
    );
    assert!(out.contains("used nonce: 2"), "final nonce face (stdout: {out})");
    let (code, out, _) = wallet_cli(&["balance", key_r.to_str().expect("key path"), &rpc]);
    assert_eq!(code, 0);
    assert!(
        out.contains(&format!("balance: {} tVIDI", fmt_atoms(amount1 + amount2))),
        "final R display (stdout: {out})"
    );
    kid.kill_all();
    println!(
        "e2e-wallet: ok — keygen/show/balance/send x2 over a real node, \
         exact atoms both sides, {fund} funded, {amount1}+{amount2} settled, tip 7, {:?}",
        t0.elapsed()
    );
}

/// Read the pk back out of a key file (sk -> addr via addr_of_sk face).
fn read_pk(key: &Path) -> Vec<u8> {
    let sk = keys::sk_load(key).expect("read key");
    keys::addr_of_sk(&sk).expect("addr_of_sk").1
}
