// Copyright 2026 The VIDI Project Authors
// SPDX-License-Identifier: Apache-2.0
// Licensed under the Apache License, Version 2.0 — see the LICENSE file
// shipped alongside this crate. You may not use this file except in
// compliance with the License.
//! E2E — the wallet's `claim` verb (escrow seals) against a REAL node, on
//! the DRY path.
//!
//! The v0.3 chain credits the coinbase miner share into ESCROW for the
//! mining key (the coinbase enters escrow with no addr event row), so a key
//! that mines accrues one escrow entry per accepted own block. The drill:
//! a fresh key from the REAL `keygen` path mines h=1..=4 against a hermetic
//! solo `vidid-genesis` node (GPU skipped) — a solo node has no internal
//! miner, so the drill plays the honest miner through the node's own
//! `{"template"}`/`{"hit"}` faces, exactly the funding flow e2e_wallet_send
//! uses; then the node's acct face must show `escrow_entries`/`escrow_list`
//! crediting THAT key at the exact coinbase atoms; then the CLI
//! `claim <key> <node>` runs with `TN_WALLET_CLAIM_DRY=1`: every seal is
//! built (id, height range, count, atoms, full wire face printed), the
//! `dry done` summary line lands, the process exits 0, and the submit rpc
//! (`{"seal"}`) is unreachable on that path — `claim ok:` must never print.
//!
//! Requirements: env `VIDID_GENESIS_EXE` = path to a vidid-genesis binary
//! (missing => the test FAILS with build instructions, never a silent skip).
//! Fleet discipline: its own FleetLock file; the node rides `:0` and the
//! RPC address is learned off its stdout listening line.

use serde_json::Value;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use tnet_core::keys;
use tnet_core::tx;
use tnet_core::v03::{
    addr_bytes_of_pk, assemble_block, block_hash_v03, coinbase_for, genesis_anchor, pow_seed_v03,
    AssembleParams, BodyV03,
};

/// How many blocks the drill mines by the wallet identity — one escrow
/// entry per height, all inside the burn window while the tip is fresh.
const MINED_HEIGHTS: u64 = 4;

// ---------------- fleet basics (file-local, mirrors e2e_wallet_gov) ----------------

static FLEET_HELD: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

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
        let path = std::env::temp_dir().join("vidi-app-e2e-claim.lock");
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
/// a node that would lock the binary on Windows.
struct Kid {
    procs: Vec<NodeProc>,
}

impl Kid {
    fn new() -> Kid {
        Kid { procs: Vec::new() }
    }

    fn spawn_solo_node(
        &mut self,
        data_dir: &Path,
        rpc: &str,
        gossip: &str,
        miner_rpc: &str,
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
        cmd.arg("--mode").arg("solo").arg("--data").arg(data_dir);
        cmd.arg("--rpc").arg(rpc);
        cmd.arg("--gossip").arg(gossip);
        cmd.arg("--miner-rpc").arg(miner_rpc);
        cmd.env("TN_TEST_SKIP_GPU", "1");
        cmd.stdout(Stdio::from(out));
        cmd.stderr(Stdio::from(err));
        let child = cmd
            .spawn()
            .unwrap_or_else(|e| panic!("spawn vidid-genesis solo ({}): {e}", exe.display()));
        self.procs.push(NodeProc { child });
        (stdout_path, stderr_path)
    }

    fn kill_all(&mut self) {
        for mut p in self.procs.drain(..) {
            // tree-kill first: TerminateProcess via Child::kill can silently
            // no-op on a spawned service child (see e2e_wallet_send for the incident)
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

// ---------------- helpers ----------------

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
    // drain to EOF before dropping (never sit in
    // TIME_WAIT on an ephemeral port under gate pressure)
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

/// Local learner (this crate's tests cannot reach tnet-node's
/// common::wait_listening_port). Reads the node's own stdout listening line
/// — readiness AND address discovery in one wait; deadline-bounded with
/// stdout/stderr tails on timeout.
fn wait_listening_port(stdout_path: &Path, marker: &str, stderr_path: &Path, cap_secs: u64) -> String {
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

/// Run the wallet CLI to completion with extra child-only env vars;
/// (exit code, stdout, stderr).
fn wallet_cli(args: &[&str], envs: &[(&str, &str)]) -> (i32, String, String) {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_vidi-wallet"));
    cmd.args(args);
    for (k, v) in envs {
        cmd.env(k, v);
    }
    let out = cmd
        .output()
        .unwrap_or_else(|e| panic!("spawn vidi-wallet {:?}: {e}", args));
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).to_string(),
        String::from_utf8_lossy(&out.stderr).to_string(),
    )
}

// ---------------- miner flow (honest template cycle, mirrors e2e_wallet_send) ----------------

fn to_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn template_call(addr: &str, miner_hex: &str) -> Value {
    let resp = rpc_raw(addr, &format!(r#"{{"template":{{"miner":"{miner_hex}"}}}}"#));
    resp.get("template")
        .cloned()
        .unwrap_or_else(|| panic!("template response missing template object (err?): {resp}"))
}

/// Mine one EMPTY block at `height` with `miner_hex` as the credited
/// mining key: template -> assemble -> pow seed -> hit. The hit MUST be
/// accepted (hitr ok + height echo) — that acceptance is what credits the
/// coinbase miner share into the miner key's escrow.
fn mine_empty_block(
    addr: &str,
    miner_hex: &str,
    height: u64,
    prev: &mut [u8; 32],
    prev_ts: &mut u64,
    label: &str,
) -> [u8; 32] {
    let tpl = template_call(addr, miner_hex);
    assert_eq!(u64_field(&tpl, "height", "template"), height, "{label}: template height");
    assert_eq!(
        tpl.get("prev").and_then(Value::as_str),
        Some(to_hex(prev).as_str()),
        "{label}: template prev must be the tip hash"
    );
    // these heights sit far below the checkpoint interval — no root
    assert!(
        tpl.get("state_root").and_then(Value::as_str).is_none(),
        "{label}: h={height} must not carry a state root"
    );
    assert!(
        u64_field(&tpl, "fee_burned", "template") == 0,
        "{label}: an empty template must burn nothing"
    );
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
        state_root: None,
        base_fee: u64_field(&tpl, "base_fee", "template"),
        fee_burned: 0,
    };
    let mut block = assemble_block(
        &params,
        &BodyV03 {
            txs: vec![],
            seals: vec![],
            vouches: vec![],
            service_vouches: vec![],
            seal_votes: vec![],
        },
    )
    .unwrap_or_else(|e| panic!("assemble template block h{height}: {e}"));
    block.header.unit.seed = pow_seed_v03(&block.header, block.header.unit.nonce).expect("seed");
    let hash = block_hash_v03(&block).expect("block hash");
    let face = to_hex(&tnet_core::v03::encode_block_v03(&block).expect("encode block"));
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
    hash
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

// ---------------- the drill ----------------

#[test]
fn e2e_wallet_claim_dry_run_on_a_live_node() {
    let _lock = FleetLock::acquire("e2e_wallet_claim_dry_run");
    let t0 = Instant::now();

    // ---- identity: the mining key comes from the REAL keygen path (fresh
    // OS randomness, birth-hardened file) — the same file the claim verb
    // later loads
    let uniq = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock")
        .as_nanos();
    let base = std::env::temp_dir().join(format!("e2ewalletclaim_{}_{}", std::process::id(), uniq));
    std::fs::create_dir_all(&base).expect("temp base");
    let key_m = base.join("miner.key");
    let (code, out, err) = wallet_cli(&["keygen", key_m.to_str().expect("key path")], &[]);
    assert_eq!(code, 0, "keygen must exit 0 (stderr: {err})");
    assert!(
        out.contains("key written:"),
        "keygen must report the written key file (stdout: {out})"
    );
    let sk = keys::sk_load(&key_m).expect("load the keygen'd key back");
    let (disp, pk) = keys::addr_of_sk(&sk).expect("derive the identity from the keygen'd key");
    let printed = out
        .lines()
        .find_map(|l| l.strip_prefix("address: "))
        .unwrap_or_else(|| panic!("keygen printed no address (stdout: {out})"));
    assert_eq!(
        printed, disp,
        "keygen's printed address must match the independently derived identity"
    );
    let from = addr_bytes_of_pk(&pk);
    let from_hex66 = tx::hex(&from);
    let key_str = key_m.to_str().expect("key path");

    // ---- fleet: one solo node, rpc/gossip/miner-rpc all ride :0 and the
    // rpc address is learned off the node's own listening line
    let mut kid = Kid::new();
    let dir = base.join("solo");
    std::fs::create_dir_all(&dir).expect("data dir");
    let (out1, err1) = kid.spawn_solo_node(&dir, "127.0.0.1:0", "127.0.0.1:0", "127.0.0.1:0", "solo-1");
    let rpc = wait_listening_port(&out1, "node rpc listening on ", &err1, 60);
    // pin the node's TLS fingerprint before ANY dial (the e2e's own and
    // every wallet CLI child's — children inherit this process env)
    let fp = node_fingerprint(&out1);
    std::env::set_var("TN_NODE_TLS", "1");
    std::env::set_var("TN_NODE_PIN", &fp);

    // ---- mine h=1..=4 by the wallet identity: a solo node has no internal
    // miner, so the drill plays the honest miner through the node's own
    // template/hit faces; every accepted hit credits the coinbase miner
    // share into THIS key's escrow
    let anchor = genesis_anchor().expect("genesis anchor");
    assert_eq!(tip_of(&rpc), (0, to_hex(&anchor)), "fresh node at the anchor");
    let miner_hex = from_hex66.clone();
    let mut prev = anchor;
    let mut prev_ts: u64 = 0;
    for h in 1..=MINED_HEIGHTS {
        mine_empty_block(&rpc, &miner_hex, h, &mut prev, &mut prev_ts, "mine");
    }

    // ---- wait for the escrow credit: poll the acct face until the mined
    // heights all show as credited entries (bounded; the hit acceptances
    // above are synchronous, so this is a formality the drill still keeps)
    let poll_deadline = Instant::now() + Duration::from_secs(120);
    let acct = loop {
        let a = acct_obj(&rpc, &from_hex66);
        let n = a.get("escrow_entries").and_then(Value::as_u64).unwrap_or(0);
        if n >= MINED_HEIGHTS {
            break a;
        }
        if Instant::now() >= poll_deadline {
            panic!(
                "the node credited only {n}/{} escrow entries for the mining key \
                 within 120s — no (or too few) blocks landed; tip {:?}; last acct face: {a}",
                MINED_HEIGHTS,
                tip_of(&rpc)
            );
        }
        std::thread::sleep(Duration::from_millis(250));
    };
    assert_eq!(
        u64_field(&acct, "balance", "miner acct"),
        0,
        "mining income must sit in escrow, not in the spendable balance"
    );
    let list = acct
        .get("escrow_list")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("acct face carries no escrow_list array: {acct}"));
    assert_eq!(
        list.len() as u64,
        MINED_HEIGHTS,
        "one escrow entry per mined height (acct: {acct})"
    );
    let mut credited = Vec::new();
    for e in list {
        let pair = e
            .as_array()
            .unwrap_or_else(|| panic!("escrow entry must be a [height, amount] pair: {e}"));
        assert_eq!(pair.len(), 2, "escrow entry must be exactly [height, amount]: {e}");
        let h = pair[0].as_u64().unwrap_or_else(|| panic!("escrow height not u64: {e}"));
        let amt = pair[1].as_u64().unwrap_or_else(|| panic!("escrow amount not u64: {e}"));
        credited.push((h, amt));
    }
    credited.sort_unstable();
    let expected: Vec<(u64, u64)> = (1..=MINED_HEIGHTS).map(|h| (h, coinbase_for(h).0)).collect();
    assert_eq!(
        credited, expected,
        "escrow entries must be the mined heights at the exact coinbase atoms"
    );
    let escrow_total: u64 = credited.iter().map(|(_, a)| *a).sum();
    assert_eq!(
        u64_field(&acct, "escrow", "miner acct"),
        escrow_total,
        "the acct escrow aggregate must equal the escrow_list sum"
    );

    // ---- the claim, on the DRY path: tip = 4, entries 1..=4 — h=4 is not
    // strictly in the past yet, heights 1..=3 are claimable and group into
    // ONE seal (span 3, well inside both caps)
    let claimable_total: u64 = (1..MINED_HEIGHTS).map(|h| coinbase_for(h).0).sum();
    let (code, out, err) = wallet_cli(
        &["claim", key_str, &rpc],
        &[("TN_WALLET_CLAIM_DRY", "1")],
    );
    assert_eq!(
        code, 0,
        "the dry claim must exit 0 (stdout: {out}) (stderr: {err})"
    );
    // stderr: the dry banner, the plan line, and the strictly-in-the-past
    // note for the tip-height entry
    assert!(
        err.contains("claim dry run"),
        "the dry banner must be on stderr (stderr: {err})"
    );
    assert!(
        err.contains(&format!("note: h={MINED_HEIGHTS} is not strictly in the past yet")),
        "the tip-height entry must be reported as not-yet-past (stderr: {err})"
    );
    assert!(
        err.contains("claim plan: 1 seal(s) over 3 claimable entries"),
        "the plan line must name one seal over the strictly-past entries (stderr: {err})"
    );
    // stdout: at least one full dry seal line, the done line, and NOTHING
    // from the submit path
    let dry_lines: Vec<&str> = out
        .lines()
        .filter(|l| l.starts_with("dry: seal id "))
        .collect();
    assert!(
        !dry_lines.is_empty(),
        "at least one \"dry: seal id\" line must print (stdout: {out})"
    );
    for line in &dry_lines {
        let face = line
            .split(" face ")
            .nth(1)
            .filter(|f| !f.is_empty() && f.len() % 2 == 0 && f.chars().all(|c| c.is_ascii_hexdigit()));
        assert!(
            face.is_some(),
            "each dry line must carry the full wire face hex (line: {line})"
        );
    }
    assert!(
        out.contains("h 1..=3 count 3 "),
        "the seal must cover the strictly-past heights 1..=3 (stdout: {out})"
    );
    assert!(
        out.contains(&format!(
            "dry done: 1 seal(s) built {} tVIDI total, nothing submitted",
            fmt_atoms(claimable_total)
        )),
        "the dry done line must name one seal at the exact claimable atoms (stdout: {out})"
    );
    assert!(
        !out.contains("claim ok:"),
        "the dry path must never submit — \"claim ok:\" must not print (stdout: {out})"
    );
    assert!(
        !out.contains("claim err:"),
        "the dry path must never reach the node's seal door (stdout: {out})"
    );
    assert!(
        !out.contains("no escrow entries"),
        "the entries were credited — the empty face must not print (stdout: {out})"
    );
    // evidence: echo the observed dry face lines into the test log (the
    // wallet child's stdout is captured, so a green run would otherwise
    // never show what was built)
    for line in &dry_lines {
        println!("observed: {line}");
    }

    kid.kill_all();
    let _ = std::fs::remove_dir_all(&base);
    println!(
        "e2e-wallet-claim: ok — keygen key mined h=1..={MINED_HEIGHTS}, the acct face \
         credited the exact coinbase atoms into escrow, and the dry claim built and \
         printed the seal(s) without submitting; {:?}",
        t0.elapsed()
    );
}
