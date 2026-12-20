// Copyright 2026 The VIDI Project Authors
// SPDX-License-Identifier: Apache-2.0
// Licensed under the Apache License, Version 2.0 — see the LICENSE file
// shipped alongside this crate. You may not use this file except in
// compliance with the License.
//! E2E — the wallet's governance commands against a REAL node.
//!
//! The full CLI path for `gov-propose` / `gov-vote` / `gov-challenge` on a
//! hermetic solo `vidid-genesis` node (GPU skipped): each command builds a
//! real ML-DSA-87-signed governance tx through the SDK builders, prices it
//! with the two-pass pattern off the node's own status face (`fee: N atoms`,
//! N > 0 — a brand-new chain's floor already charges the next height's
//! base), prints the `tx_id`, and submits. Governance is INACTIVE
//! (`GOV_ACTIVATION_HEIGHT` is `None`), so the node's gov door — the first
//! judgment after decode — refuses every kind VERBATIM, the wallet prints
//! the refusal word for word, and the command exits NON-ZERO. Nothing
//! governance-shaped ever pools. Locality: unknown parameter names and
//! malformed evidence files die locally even with the node UNREACHABLE —
//! the argument gate precedes the network.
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
use tnet_core::v03::{
    addr_bytes_of_pk, encode_header_v03, encode_vouch_v03, header_hash_v03, sign_vouch, UnitV03,
};

/// The exact production refusal every governance kind meets while
/// `GOV_ACTIVATION_HEIGHT` is unset (the gov door is the first judgment
/// after decode — ahead of the fee gate and the pool).
const GOV_REFUSAL: &str = "gov txs are fail-closed to zero until governance activates";

// ---------------- fleet basics (file-local, mirrors e2e_wallet_send) ----------------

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
        let path = std::env::temp_dir().join("vidi-app-e2e-gov.lock");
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

    fn spawn_solo_node(&mut self, data_dir: &Path, rpc: &str, gossip: &str, miner_rpc: &str, tag: &str) -> (PathBuf, PathBuf) {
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

/// A deterministic equivocation-style evidence file (real signed vouches,
/// same fixture shape as the SDK drill), written as the JSON the
/// `gov-challenge` command parses.
fn write_evidence_file(path: &Path) {
    let (sk, pk) = keys::keypair_from_seed(&[0xC1u8; 32]);
    let signer = addr_bytes_of_pk(&pk);
    let mk_header = |prev_byte: u8| tnet_core::v03::HeaderV03 {
        height: 77,
        prev: [prev_byte; 32],
        ts: 1_700_000_077,
        bits: 4,
        unit: UnitV03 {
            seed: [prev_byte; 32],
            nonce: 0,
            prompt_sha: [0u8; 32],
            toks: vec![0, 0, 0, 0],
            logits_digest: [0u8; 32],
            pow_digest: [0u8; 32],
        },
        miner: {
            let mut m = [0u8; 33];
            m[0] = 0x01;
            for b in m.iter_mut().skip(1) {
                *b = 0x71;
            }
            m
        },
        tx_count: 0,
        tx_root: [0u8; 32],
        state_root: None,
        seals_count: 0,
        seals_root: [0u8; 32],
        vouches_count: 0,
        vouches_root: [0u8; 32],
        base_fee: 0,
        fee_burned: 0,
    };
    let ha = mk_header(1);
    let hb = mk_header(2);
    let hex_face = |b: Vec<u8>| b.iter().map(|x| format!("{x:02x}")).collect::<String>();
    let mut va = tnet_core::v03::VouchV03 {
        signer,
        block_hash: header_hash_v03(&ha).expect("hash a"),
        work_nonce: [0u8; 32],
        work_logits: [0u8; 32],
        sig: Vec::new(),
    };
    sign_vouch(&sk, &pk, &mut va).expect("sign a");
    let mut vb = tnet_core::v03::VouchV03 {
        signer,
        block_hash: header_hash_v03(&hb).expect("hash b"),
        work_nonce: [0u8; 32],
        work_logits: [0u8; 32],
        sig: Vec::new(),
    };
    sign_vouch(&sk, &pk, &mut vb).expect("sign b");
    let v = serde_json::json!({
        "header_a": hex_face(encode_header_v03(&ha).expect("encode ha")),
        "vouch_a": hex_face(encode_vouch_v03(&va).expect("encode va")),
        "header_b": hex_face(encode_header_v03(&hb).expect("encode hb")),
        "vouch_b": hex_face(encode_vouch_v03(&vb).expect("encode vb")),
    });
    std::fs::write(path, v.to_string()).expect("write evidence file");
}

/// The shared assertions for one live gov submission: the command built a
/// real signed tx (fee priced off the fresh-chain status face, tx id
/// printed), the node's gov door refused it verbatim, and the exit code is
/// non-zero. Returns the printed tx id (full hex).
fn assert_refused_gov_submission(code: i32, out: &str, err: &str, what: &str) -> String {
    assert_ne!(code, 0, "{what}: the gov refusal must exit non-zero (stdout: {out})");
    let fee_line = out
        .lines()
        .find_map(|l| l.strip_prefix("fee: "))
        .unwrap_or_else(|| panic!("{what}: no \"fee: N atoms\" line (stdout: {out})"));
    let fee: u64 = fee_line
        .strip_suffix(" atoms")
        .unwrap_or_else(|| panic!("{what}: malformed fee line \"{fee_line}\""))
        .parse()
        .unwrap_or_else(|e| panic!("{what}: fee not a u64 (\"{fee_line}\"): {e}"));
    assert!(fee > 0, "{what}: a fresh-chain status must price, never zero-short-circuit");
    let tx_id = out
        .lines()
        .find_map(|l| l.strip_prefix("tx_id: "))
        .unwrap_or_else(|| panic!("{what}: no \"tx_id: <hex>\" line (stdout: {out})"))
        .to_string();
    assert_eq!(tx_id.len(), 64, "{what}: tx id must be 64 hex chars");
    assert!(
        out.contains(GOV_REFUSAL),
        "{what}: the verbatim gov-door refusal must be printed (stdout: {out})"
    );
    assert!(
        !out.contains("accepted:"),
        "{what}: a refused tx must never print accepted (stdout: {out})"
    );
    let _ = err;
    tx_id
}

// ---------------- the drill ----------------

#[test]
fn e2e_wallet_gov_commands_hit_the_gov_door_on_a_live_node() {
    let _lock = FleetLock::acquire("e2e_wallet_gov_commands");
    let t0 = Instant::now();

    // ---- identity: a fresh, UNREGISTERED, UNFUNDED wallet key (the gov
    // door sits ahead of the fee gate and the pool, so it must not care)
    let seed_w: [u8; 32] = std::array::from_fn(|i| (i as u8).wrapping_mul(29).wrapping_add(3));
    let (w_sk, _w_pk) = keys::keypair_from_seed(&seed_w);
    let uniq = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock")
        .as_nanos();
    let base = std::env::temp_dir().join(format!("e2ewalletgov_{}_{}", std::process::id(), uniq));
    std::fs::create_dir_all(&base).expect("temp base");
    let key_w = base.join("wallet.key");
    write_key_file(&key_w, &w_sk);
    let key_str = key_w.to_str().expect("key path");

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

    // ---- 1: gov-propose — built, priced, refused verbatim
    let (code, out, err) = wallet_cli(&["gov-propose", key_str, &rpc, "vouch-slash-bps", "1500"], &[]);
    let id_propose = assert_refused_gov_submission(code, &out, &err, "gov-propose");
    assert!(
        err.contains("warning: balance"),
        "a zero-balance propose must print the deposit warning (stderr: {err})"
    );

    // ---- 2: gov-vote — same door, different face
    let proposal_hex = "ab".repeat(32);
    let (code, out, err) = wallet_cli(&["gov-vote", key_str, &rpc, &proposal_hex, "yes"], &[]);
    let id_vote = assert_refused_gov_submission(code, &out, &err, "gov-vote");
    assert_ne!(id_propose, id_vote, "the two faces must be different txs");

    // ---- 3: gov-challenge — real signed evidence file, same door
    let evidence = base.join("evidence.json");
    write_evidence_file(&evidence);
    let evidence_str = evidence.to_str().expect("evidence path");
    let (code, out, err) = wallet_cli(&["gov-challenge", key_str, &rpc, evidence_str], &[]);
    let id_challenge = assert_refused_gov_submission(code, &out, &err, "gov-challenge");
    assert_ne!(id_vote, id_challenge, "the challenge is its own tx");

    // ---- 4: paranoid rebuild parity — the deterministic builders must
    // reproduce byte-identical faces; any mismatch would die BEFORE the
    // submit with a fatal, never reaching the gov door
    let (code, out, err) = wallet_cli(
        &["gov-vote", key_str, &rpc, &proposal_hex, "no"],
        &[("TN_WALLET_PARANOID", "1")],
    );
    let id_vote_no = assert_refused_gov_submission(code, &out, &err, "gov-vote paranoid");
    assert_ne!(id_vote, id_vote_no, "the no-vote is its own tx");
    assert!(
        !err.contains("paranoid"),
        "paranoid rebuild parity must hold (stderr: {err})"
    );

    // ---- 5: nothing governance-shaped ever pooled
    let pool = rpc_raw(&rpc, r#"{"pool":null}"#);
    assert_eq!(
        pool.pointer("/pool/size").and_then(Value::as_u64),
        Some(0),
        "all four refusals must have died at the gov door (pool: {pool})"
    );

    // ---- 6: locality — the argument gate precedes the network. With the
    // node endpoint unreachable, malformed arguments still die LOCALLY with
    // the named error, never a network error.
    let dead = "127.0.0.1:1"; // nothing listens there
    let (code, out, err) = wallet_cli(&["gov-propose", key_str, dead, "not-a-param", "1500"], &[]);
    assert_eq!(code, 2, "unknown param name must exit 2 (stdout: {out})");
    assert!(err.contains("unknown gov parameter"), "local refusal text (stderr: {err})");
    assert!(
        !err.contains("node unreachable") && !err.contains("no acct answer"),
        "the local gate must fire before any packet (stderr: {err})"
    );
    let bad_evidence = base.join("bad-evidence.json");
    std::fs::write(&bad_evidence, "{\"header_a\": \"00\"}").expect("write bad evidence");
    let (code, out, err) = wallet_cli(
        &["gov-challenge", key_str, dead, bad_evidence.to_str().expect("path")],
        &[],
    );
    assert_eq!(code, 2, "bad evidence file must exit 2 (stdout: {out})");
    assert!(
        err.contains("missing key"),
        "local evidence refusal text (stderr: {err})"
    );
    assert!(
        !err.contains("node unreachable") && !err.contains("no acct answer"),
        "the evidence gate must fire before any packet (stderr: {err})"
    );

    kid.kill_all();
    let _ = std::fs::remove_dir_all(&base);
    println!(
        "e2e-wallet-gov: ok — propose/vote/challenge built, priced and refused \
         verbatim by the live gov door; paranoid rebuild parity held; the \
         argument gate preceded the network; {:?}",
        t0.elapsed()
    );
}
