// Copyright 2026 The VIDI Project Authors
// SPDX-License-Identifier: Apache-2.0
//! E2E — the GUI backend core over a REAL node, no webview involved.
//!
//! The same choreography the CLI's htlc e2e pins, driven through
//! `vidi_wallet_gui`'s public faces (create_key / list_keys / balance /
//! send / htlc_create / htlc_claim / htlc_refund / settings) against a
//! spawned hermetic node over pinned TLS:
//!   1. seller + buyer keys written into a temp keystore (deterministic).
//!   2. settings saved (node addr, fingerprint pin, tls=true); ping green.
//!   3. seller funded by the honest miner flow (mine h=1..=4, seal h=5).
//!   4. dust send seller->buyer at h=6 (the claim fee rides the buyer).
//!   5. htlc-create at h=7 -> claim at h=8, exact atoms both sides.
//!   6. htlc-create #2 at h=9 with a tight timeout; the pre-timeout
//!      refund pools at the door and is DOOMED by the template (the block
//!      mines with an empty tx prefix, the pool drains).
//!   7. the refund lands AT the timeout height (h=20): escrow returns.
//!   8. final faces: balances, nonces, the escrow carry.
//!
//! Requirements: env VIDID_GENESIS_EXE (fails loud, never a silent skip).

use serde_json::Value;
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use tnet_core::keys;
use tnet_core::tx;
use tnet_core::v03::{
    addr_bytes_of_pk, assemble_block, block_hash_v03, coinbase_for, decode_tx_v03,
    encode_block_v03, encode_seal_v03, genesis_anchor, merkle_root, pow_seed_v03, seal_leaf,
    sign_seal, AssembleParams, BodyV03, SealV03, TxV03,
};

// ---------------- the test's own node dial (pinned TLS, one family shape) ----------------
#[path = "../../../../vidi-node/crates/tnet-node/src/transport_tls.rs"]
#[allow(dead_code)]
mod node_tls_stack;

static NODE_TLS_FACE: std::sync::OnceLock<Option<std::sync::Arc<rustls::ClientConfig>>> =
    std::sync::OnceLock::new();

fn tls_face(fp: &str) -> std::sync::Arc<rustls::ClientConfig> {
    NODE_TLS_FACE
        .get_or_init(|| {
            let face = node_tls_stack::client_face(&[fp.to_string()], tnet_core::keys::NETWORK)
                .unwrap_or_else(|e| panic!("tls face refused: {e}"));
            Some(face.config)
        })
        .clone()
        .unwrap()
}

enum Link {
    Plain(std::net::TcpStream),
    Tls(rustls::StreamOwned<rustls::ClientConnection, std::net::TcpStream>),
}

impl std::io::Read for Link {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        match self {
            Link::Plain(s) => s.read(buf),
            Link::Tls(s) => s.read(buf),
        }
    }
}

impl std::io::Write for Link {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        match self {
            Link::Plain(s) => s.write(buf),
            Link::Tls(s) => s.write(buf),
        }
    }
    fn flush(&mut self) -> std::io::Result<()> {
        match self {
            Link::Plain(s) => s.flush(),
            Link::Tls(s) => s.flush(),
        }
    }
}

// ---------------- fleet basics (file-local, mirrors the app e2es) ----------------

static FLEET_HELD: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

struct FleetLock {
    path: PathBuf,
    noop: bool,
}

impl FleetLock {
    fn acquire(label: &str) -> FleetLock {
        if FLEET_HELD.swap(true, std::sync::atomic::Ordering::SeqCst) {
            return FleetLock { path: PathBuf::new(), noop: true };
        }
        let path = std::env::temp_dir().join("vidi-gui-e2e.lock");
        let deadline = Instant::now() + Duration::from_secs(120);
        loop {
            match std::fs::OpenOptions::new().create_new(true).write(true).open(&path) {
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
                Err(_) => panic!("gui-e2e fleet lock {:?} held for 120s", path),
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

struct Kid {
    procs: Vec<NodeProc>,
}

impl Kid {
    fn new() -> Kid {
        Kid { procs: Vec::new() }
    }
    fn spawn_node(&mut self, data_dir: &Path, rpc: &str, gossip: &str, tag: &str) -> (PathBuf, PathBuf) {
        let exe = std::env::var("VIDID_GENESIS_EXE")
            .ok()
            .filter(|p| !p.trim().is_empty())
            .map(PathBuf::from)
            .expect("VIDID_GENESIS_EXE is not set — build vidid-genesis once (cd vidi-node && cargo build -p tnet-node --bin vidid-genesis)");
        let stdout_path = data_dir.join(format!("{tag}-stdout.log"));
        let stderr_path = data_dir.join(format!("{tag}-stderr.log"));
        let out = std::fs::File::create(&stdout_path).unwrap();
        let err = std::fs::File::create(&stderr_path).unwrap();
        let mut cmd = Command::new(&exe);
        cmd.arg("--mode").arg("ordering").arg("--data").arg(data_dir);
        cmd.arg("--gossip").arg(gossip).arg("--rpc").arg(rpc);
        cmd.env("TN_TEST_SKIP_GPU", "1");
        cmd.stdout(Stdio::from(out)).stderr(Stdio::from(err));
        let child = cmd.spawn().unwrap_or_else(|e| panic!("spawn node: {e}"));
        self.procs.push(NodeProc { child });
        (stdout_path, stderr_path)
    }
    fn kill_all(&mut self) {
        for mut p in self.procs.drain(..) {
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                let _ = Command::new("taskkill")
                    .args(["/F", "/T", "/PID", &p.child.id().to_string()])
                    .creation_flags(0x0800_0000)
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

fn wait_listening_port(stdout_path: &Path, marker: &str, stderr_path: &Path, cap_secs: u64) -> String {
    let deadline = Instant::now() + Duration::from_secs(cap_secs);
    loop {
        if let Ok(text) = std::fs::read_to_string(stdout_path) {
            for line in text.lines() {
                if let Some(addr) = line.strip_prefix(marker) {
                    if !addr.trim().is_empty() {
                        return addr.trim().to_string();
                    }
                }
            }
        }
        if Instant::now() >= deadline {
            panic!("'{marker}' never appeared within {cap_secs}s — stderr: {}",
                std::fs::read_to_string(stderr_path).unwrap_or_default());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn node_fingerprint(stdout_path: &Path) -> String {
    let text = std::fs::read_to_string(stdout_path).unwrap_or_default();
    for line in text.lines() {
        if let Some(idx) = line.find("fingerprint=") {
            let fp = line[idx + "fingerprint=".len()..].split_whitespace().next().unwrap_or("");
            if fp.len() == 16 {
                return fp.to_string();
            }
        }
    }
    panic!("node printed no TLS fingerprint line (stdout: {text})");
}

fn u64_field(v: &Value, key: &str, ctx: &str) -> u64 {
    v.get(key).and_then(Value::as_u64).unwrap_or_else(|| panic!("{ctx}: {key:?} missing in {v}"))
}

fn to_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn hex32(s: &str) -> [u8; 32] {
    tx::hex_to_bytes(s).unwrap().try_into().unwrap()
}

fn template_call(addr: &str, miner_hex: &str, seals_hex: &[&str]) -> Value {
    let mut parts: Vec<String> = vec![format!(r#""miner":"{miner_hex}""#)];
    if !seals_hex.is_empty() {
        let list: Vec<String> = seals_hex.iter().map(|s| format!(r#""{s}""#)).collect();
        parts.push(format!(r#""seals":[{}]"#, list.join(",")));
    }
    rpc_raw(addr, &format!(r#"{{"template":{{{}}}}}"#, parts.join(",")))
        .get("template")
        .cloned()
        .unwrap_or_else(|| panic!("template missing"))
}

struct MinedBlock {
    hash: [u8; 32],
    fee_burned: u64,
}

#[allow(clippy::too_many_arguments)]
fn mine_from_template(
    addr: &str, miner_hex: &str, height: u64, prev: &mut [u8; 32], prev_ts: &mut u64,
    seals: Vec<SealV03>, expect_txs: &[String], label: &str,
) -> MinedBlock {
    let seal_wires: Vec<String> = seals.iter().map(|s| to_hex(&encode_seal_v03(s).unwrap())).collect();
    let seal_refs: Vec<&str> = seal_wires.iter().map(|s| s.as_str()).collect();
    let tpl = template_call(addr, miner_hex, &seal_refs);
    assert_eq!(u64_field(&tpl, "height", "template"), height, "{label}");
    assert_eq!(tpl.get("prev").and_then(Value::as_str), Some(to_hex(prev).as_str()), "{label}: prev");
    let root = tpl.get("state_root").and_then(Value::as_str).map(hex32);
    let tpl_txs: Vec<String> = tpl.get("txs").and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_str).map(String::from).collect())
        .unwrap_or_else(|| panic!("{label}: template txs missing"));
    assert_eq!(tpl_txs.len(), expect_txs.len(), "{label}: pinned prefix (got {} want {})", tpl_txs.len(), expect_txs.len());
    for (i, got) in tpl_txs.iter().enumerate() {
        assert_eq!(got, &expect_txs[i], "{label}: prefix [{i}] byte-exact");
    }
    let body_txs: Vec<TxV03> = tpl_txs.iter()
        .map(|h| decode_tx_v03(&tx::hex_to_bytes(h).unwrap()).unwrap()).collect();
    let ts = *prev_ts + 1;
    let miner: [u8; 33] = tx::hex_to_bytes(miner_hex).unwrap().try_into().unwrap();
    let params = AssembleParams {
        height,
        prev: *prev,
        ts,
        bits: u64_field(&tpl, "bits", "template") as u8,
        miner,
        state_root: root,
        base_fee: u64_field(&tpl, "base_fee", "template"),
        fee_burned: u64_field(&tpl, "fee_burned", "template"),
    };
    let mut block = assemble_block(&params, &BodyV03 { txs: body_txs, seals, vouches: vec![] })
        .unwrap_or_else(|e| panic!("assemble h{height}: {e}"));
    block.header.unit.seed = pow_seed_v03(&block.header, block.header.unit.nonce).unwrap();
    let hash = block_hash_v03(&block).unwrap();
    let face = to_hex(&encode_block_v03(&block).unwrap());
    let hit = rpc_raw(addr, &format!(r#"{{"hit":{{"face":"{face}"}}}}"#));
    assert_eq!(hit.pointer("/hitr/ok").and_then(Value::as_bool), Some(true), "{label}: h={height} accepted");
    *prev = hash;
    *prev_ts = ts;
    MinedBlock { hash, fee_burned: u64_field(&tpl, "fee_burned", "template") }
}

fn make_seal(sk: &[u8], pk: &[u8], miner: &[u8; 33], hashes: &BTreeMap<u64, [u8; 32]>) -> SealV03 {
    let first = *hashes.keys().next().unwrap();
    let last = *hashes.keys().next_back().unwrap();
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
    sign_seal(sk, pk, &mut seal).unwrap();
    seal
}

fn rpc_raw(addr: &str, request: &str) -> Value {
    // the node's rpc face is TLS-only on the mainnet identity: pin the
    // fingerprint the test already learned and dial TLS (the pinned cert
    // is set once; every later call reuses the face)
    let fp = FINGERPRINT.lock().unwrap().clone();
    let sock = TcpStream::connect(addr).unwrap();
    sock.set_read_timeout(Some(Duration::from_secs(30))).ok();
    let cfg = tls_face(&fp);
    let mut s = match node_tls_stack::client_handshake(sock, &cfg) {
        Ok(s) => Link::Tls(s),
        Err(e) => panic!("tls handshake: {e}"),
    };
    s.write_all(request.as_bytes()).unwrap();
    s.write_all(b"\n").unwrap();
    s.flush().unwrap();
    let mut r = BufReader::new(s);
    let mut line = String::new();
    r.read_line(&mut line).unwrap();
    serde_json::from_str(line.trim())
        .unwrap_or_else(|e| panic!("bad rpc json for {request}: {e}"))
}

static FINGERPRINT: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());

fn write_key_file(path: &Path, sk: &[u8]) {
    keys::bytes_save(path, sk).unwrap();
    #[cfg(windows)]
    {
        let _ = Command::new("icacls")
            .arg(path)
            .args(["/inheritance:r", "/grant:r", &format!("{}:F", std::env::var("USERNAME").unwrap_or_default())])
            .output();
    }
}

// ---------------- the drill ----------------

const SECRET_HEX: &str = "5353535353535353535353535353535353535353535353535353535353535353";
const HASH_HEX: &str = "c4ed6cc9444165adc1760e90422af0c023ae0b01e1c5f52a6a17c3d719190469";

#[test]
fn e2e_gui_backend_full_chain() {
    let _lock = FleetLock::acquire("e2e_gui_backend_full_chain");
    let t0 = Instant::now();

    let uniq = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let base = std::env::temp_dir().join(format!("e2egui_{}_{}", std::process::id(), uniq));
    std::fs::create_dir_all(&base).expect("temp base");
    let store = base.join("keystore");
    std::fs::create_dir_all(store.join("keys")).expect("keystore");

    // deterministic identities, written straight into the keystore the way
    // the GUI itself holds them
    let seed_s: [u8; 32] = std::array::from_fn(|i| (i as u8).wrapping_mul(41).wrapping_add(23));
    let (s_sk, s_pk) = keys::keypair_from_seed(&seed_s);
    let s_from = addr_bytes_of_pk(&s_pk);
    let s_hex66 = tx::hex(&s_from);
    write_key_file(&store.join("keys").join("seller.key"), &s_sk);
    let seed_b: [u8; 32] = std::array::from_fn(|i| (i as u8).wrapping_mul(53).wrapping_add(29));
    let (b_sk, _b_pk) = keys::keypair_from_seed(&seed_b);
    write_key_file(&store.join("keys").join("buyer.key"), &b_sk);
    let mut names = vidi_wallet_gui::list_keys(&store);
    assert_eq!(names, vec!["buyer", "seller"], "keystore listing");

    // fleet + settings (the GUI's own settings face), then the ping face
    let mut kid = Kid::new();
    let dir = base.join("ordering");
    std::fs::create_dir_all(&dir).unwrap();
    let (out1, err1) = kid.spawn_node(&dir, "127.0.0.1:0", "127.0.0.1:0", "node-1");
    let rpc = wait_listening_port(&out1, "node rpc listening on ", &err1, 60);
    let fp = node_fingerprint(&out1);
    // the test's own rpc_raw dials TLS with this pin from here on
    *FINGERPRINT.lock().unwrap() = fp.clone();
    vidi_wallet_gui::save_settings(&store, &vidi_wallet_gui::GuiSettings {
        node: rpc.clone(), pin: fp.clone(), tls: true,
    }).unwrap();
    assert_eq!(
        vidi_wallet_gui::ping(&rpc, true, &[fp.clone()]).unwrap(),
        format!("tip 0 ({})", to_hex(&genesis_anchor().unwrap())),
        "ping face at the anchor"
    );

    // ---- 1: fund the seller by mining, seal at h=5
    let miner_hex = s_hex66.clone();
    let mut prev = genesis_anchor().unwrap();
    let mut prev_ts: u64 = 0;
    let mut hashes: BTreeMap<u64, [u8; 32]> = BTreeMap::new();
    for h in 1..=4u64 {
        let mb = mine_from_template(&rpc, &miner_hex, h, &mut prev, &mut prev_ts, vec![], &[], "mine");
        hashes.insert(h, mb.hash);
    }
    let fund: u64 = (1..=4u64).map(|h| coinbase_for(h).0).sum();
    let seal = make_seal(&s_sk, &s_pk, &s_from, &hashes);
    mine_from_template(&rpc, &miner_hex, 5, &mut prev, &mut prev_ts, vec![seal], &[], "seal");
    let r = vidi_wallet_gui::balance(&rpc, true, &[fp.clone()], &store, "seller").unwrap();
    assert_eq!(r["acct"]["balance"].as_u64(), Some(fund), "seller funded");
    let b_addr = vidi_wallet_gui::balance(&rpc, true, &[fp.clone()], &store, "buyer").unwrap();
    assert_eq!(b_addr["acct"]["balance"].as_u64(), Some(0), "buyer starts empty (escrow not settled)");

    // ---- 2: dust send seller->buyer via the GUI face (0.0002 tVIDI)
    let dust: u64 = 200_000;
    let r = vidi_wallet_gui::send(&rpc, true, &[fp.clone()], &store, "seller",
        b_addr["address"].as_str().unwrap(), "0.0002").unwrap();
    assert_eq!(r["ok"].as_bool(), Some(true), "dust send accepted");
    println!("DEBUG send result: {r}");
    let pool = rpc_raw(&rpc, r#"{"pool":null}"#).get("pool").cloned().unwrap_or_default();
    println!("DEBUG pool: {pool}");
    let txs = pool["txs"].as_array().cloned().unwrap_or_default();
    let face_dust = txs[0].as_str().unwrap_or_else(|| panic!("pool txs[0] not a string: {pool}")).to_string();
    let mb6 = mine_from_template(&rpc, &miner_hex, 6, &mut prev, &mut prev_ts, vec![], &[face_dust], "dust");
    // the seller mines every block: fee overpay returns as tip, net loss = spend + burned
    let s_after_dust = fund - dust - mb6.fee_burned;
    assert_eq!(
        vidi_wallet_gui::balance(&rpc, true, &[fp.clone()], &store, "seller").unwrap()["acct"]["balance"].as_u64().unwrap(),
        s_after_dust, "seller after dust"
    );
    assert_eq!(
        vidi_wallet_gui::balance(&rpc, true, &[fp.clone()], &store, "buyer").unwrap()["acct"]["balance"].as_u64().unwrap(),
        dust, "buyer dusted"
    );

    // ---- 3: htlc create at h=7 (tip=6: window (16, 43206]) — 0.000008 tVIDI
    let amount1: u64 = 8_000;
    let timeout1: u64 = 40;
    let r = vidi_wallet_gui::htlc_create(&rpc, true, &[fp.clone()], &store, "seller",
        b_addr["address"].as_str().unwrap(), "0.000008", HASH_HEX, timeout1).unwrap();
    assert_eq!(r["ok"].as_bool(), Some(true), "create accepted");
    let pool = rpc_raw(&rpc, r#"{"pool":null}"#).get("pool").cloned().unwrap_or_default();
    let face1 = pool["txs"].as_array().unwrap()[0].as_str().unwrap().to_string();
    let mb7 = mine_from_template(&rpc, &miner_hex, 7, &mut prev, &mut prev_ts, vec![], &[face1], "create");
    let s_after_create = s_after_dust - amount1 - mb7.fee_burned;
    assert_eq!(
        vidi_wallet_gui::balance(&rpc, true, &[fp.clone()], &store, "seller").unwrap()["acct"]["balance"].as_u64().unwrap(),
        s_after_create, "seller after create (escrow left the balance)"
    );

    // ---- 4: claim by the buyer at h=8
    let r = vidi_wallet_gui::htlc_claim(&rpc, true, &[fp.clone()], &store, "buyer", HASH_HEX, SECRET_HEX).unwrap();
    assert_eq!(r["ok"].as_bool(), Some(true), "claim accepted");
    let pool = rpc_raw(&rpc, r#"{"pool":null}"#).get("pool").cloned().unwrap_or_default();
    let face2 = pool["txs"].as_array().unwrap()[0].as_str().unwrap().to_string();
    let tx2 = decode_tx_v03(&tx::hex_to_bytes(&face2).unwrap()).unwrap();
    let mb8 = mine_from_template(&rpc, &miner_hex, 8, &mut prev, &mut prev_ts, vec![], &[face2], "claim");
    let b_after_claim = dust + amount1 - tx2.fee;
    // the seller mines the claim block: the claim fee's overpay (tip) lands
    // on the miner's balance — exactly the CLI e2e's tip-return identity
    let tip8 = tx2.fee - mb8.fee_burned;
    assert_eq!(
        vidi_wallet_gui::balance(&rpc, true, &[fp.clone()], &store, "buyer").unwrap()["acct"]["balance"].as_u64().unwrap(),
        b_after_claim, "dust + escrow - fee, exact atoms"
    );
    assert_eq!(tx2.first_pk.is_some(), true, "the unregistered buyer's claim carries the witness");

    // ---- 5: create #2 with a tight timeout at h=9; the early refund pools
    // at the door and the template DOOMS it (block mines empty)
    let amount2: u64 = 3_000;
    let hash2 = "b7".repeat(32);
    vidi_wallet_gui::htlc_create(&rpc, true, &[fp.clone()], &store, "seller",
        b_addr["address"].as_str().unwrap(), "0.000003", &hash2, 20).unwrap();
    let pool = rpc_raw(&rpc, r#"{"pool":null}"#).get("pool").cloned().unwrap_or_default();
    let face3 = pool["txs"].as_array().unwrap()[0].as_str().unwrap().to_string();
    let mb9 = mine_from_template(&rpc, &miner_hex, 9, &mut prev, &mut prev_ts, vec![], &[face3], "create #2");
    let s_after_create2 = s_after_create + tip8 - amount2 - mb9.fee_burned;
    let r = vidi_wallet_gui::htlc_refund(&rpc, true, &[fp.clone()], &store, "seller", &hash2).unwrap();
    assert_eq!(r["ok"].as_bool(), Some(true), "early refund pools at the door");
    mine_from_template(&rpc, &miner_hex, 10, &mut prev, &mut prev_ts, vec![], &[], "doomed refund block");
    assert_eq!(u64_field(&rpc_raw(&rpc, r#"{"pool":null}"#).get("pool").cloned().unwrap_or_default(), "size", "pool"), 0,
        "the template's doomed arm evicts the pre-timeout refund");

    // ---- 6: refund AT the timeout height (h=20): the sweep spares the
    // block's own refund tx and the escrow returns through the tx arm
    for h in 11..=19u64 {
        mine_from_template(&rpc, &miner_hex, h, &mut prev, &mut prev_ts, vec![], &[], "drain");
    }
    vidi_wallet_gui::htlc_refund(&rpc, true, &[fp.clone()], &store, "seller", &hash2).unwrap();
    let pool = rpc_raw(&rpc, r#"{"pool":null}"#).get("pool").cloned().unwrap_or_default();
    let face4 = pool["txs"].as_array().unwrap()[0].as_str().unwrap().to_string();
    let mb20 = mine_from_template(&rpc, &miner_hex, 20, &mut prev, &mut prev_ts, vec![], &[face4], "refund");
    let s_final = s_after_create2 - mb20.fee_burned + amount2;
    let r = vidi_wallet_gui::balance(&rpc, true, &[fp.clone()], &store, "seller").unwrap();
    assert_eq!(r["acct"]["balance"].as_u64().unwrap(), s_final, "escrow #2 returned atom-exactly");
    assert_eq!(
        r["acct"]["escrow"].as_u64().unwrap(),
        (5..=20u64).map(|h| coinbase_for(h).0).sum::<u64>(),
        "escrow carry = one fresh entry per mined height since the seal"
    );

    kid.kill_all();
    println!("e2e-gui-backend: ok — keystore/settings/ping/balance/send/htlc over a real node, tip 20, {:?}", t0.elapsed());
}
