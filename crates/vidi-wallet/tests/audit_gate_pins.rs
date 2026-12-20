// Copyright 2026 The VIDI Authors
// SPDX-License-Identifier: Apache-2.0
//! Audit regression pins for the node-facing gates found unpinned:
//!
//!   1. pool face: an entry this wallet cannot decode is a TYPED FATAL —
//!      skipping it would silently undercount the in-flight nonce offset
//!      and build a stale-nonce tx (the hazard the nonce gate exists for).
//!      A populated pool of DECODABLE faces drives the offset itself:
//!      one own-address tx in flight → the constructed tx carries
//!      nonce = used + 1 (captured off the wire at the fake node).
//!   2. balance display: a present acct object with missing/mistyped
//!      decision fields is a typed FATAL — it used to render concrete
//!      zeros ("balance: 0.00 tVIDI" against a funded address). A present
//!      but unusable tip is the same refusal.
//!   3. exact arity: surplus positionals are refused (they used to be
//!      silently dropped — `send k n addr 5 7` sent 5).
//!   4. zero amount: refused locally BEFORE any network touch (the node
//!      accepts a 0-amount send/lock and charges the fee — a signed no-op).
//!   5. key-file envelope: a corrupted byte is a typed load failure (the
//!      seed-region rot that used to load as a valid DIFFERENT identity);
//!      legacy bare bytes still load (fleet compat).
//!
//! Fake node answers per request kind; keys are deterministic TEST
//! fixtures referenced by path only — no key value in this file.

use std::io::BufRead;
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};

fn wallet_cli(args: &[&str]) -> (i32, String, String) {
    let o = Command::new(env!("CARGO_BIN_EXE_vidi-wallet"))
        .args(args)
        // the fake node below speaks PLAINTEXT line-JSON — pin the CLI's
        // transport face down to plaintext for this test binary only
        .env("TN_NODE_TLS", "0")
        .output()
        .expect("spawn vidi-wallet");
    (o.status.code().unwrap_or(-1),
     String::from_utf8_lossy(&o.stdout).into_owned(),
     String::from_utf8_lossy(&o.stderr).into_owned())
}

fn scratch(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!(
        "gatepins_{}_{}_{}", std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).expect("clock").as_nanos(),
        tag));
    std::fs::create_dir_all(&d).expect("scratch dir");
    d
}

/// Deterministic TEST key fixture, hardened the way keygen does.
fn write_key(path: &Path, seed_byte: u8) -> (Vec<u8>, Vec<u8>) {
    let seed: [u8; 32] = std::array::from_fn(|i| (i as u8).wrapping_add(seed_byte));
    let (sk, pk) = tnet_core::keys::keypair_from_seed(&seed);
    tnet_core::keys::bytes_save(path, &sk).expect("write test key");
    #[cfg(windows)]
    {
        let _ = Command::new("icacls")
            .arg(path)
            .args(["/inheritance:r", "/grant:r",
                   &format!("{}:F", std::env::var("USERNAME").unwrap_or_default())])
            .output();
    }
    (sk, pk)
}

/// A fake node whose pool face carries exactly `txs`, that records every
/// submit line it receives (so a test can decode the wire face the wallet
/// actually built and pin the nonce it picked).
fn fake_node_pool(txs: Vec<String>) -> (String, Arc<Mutex<Vec<String>>>) {
    let seen: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let seen_t = seen.clone();
    let l = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
    let addr = l.local_addr().expect("local addr").to_string();
    std::thread::spawn(move || {
        for stream in l.incoming() {
            let Ok(mut s) = stream else { break };
            let mut line = String::new();
            let _ = std::io::BufReader::new(&s).read_line(&mut line);
            let resp = if line.contains("\"pool\"") {
                format!("{}\n", serde_json::json!({"pool": {"size": txs.len(), "ids": [], "txs": txs}}))
            } else if line.contains("\"status\"") {
                format!("{}\n", serde_json::json!({"status": {"base_fee": 0u64, "base_fee_next": 0u64}}))
            } else if line.contains("\"submit\"") {
                seen_t.lock().expect("seen lock").push(line.trim().to_string());
                format!("{}\n", serde_json::json!({"ok": true, "tx_id": "ab"}))
            } else {
                format!("{}\n", serde_json::json!({"acct": {"balance": 10_000_000_000u64, "locked": 0u64, "nonce": 0u64, "registered": true}}))
            };
            let _ = std::io::Write::write_all(&mut s, resp.as_bytes());
        }
    });
    (addr, seen)
}

/// A fake node with scripted acct/tip faces (balance-command display pins).
fn fake_node_faces(acct: serde_json::Value, tip: serde_json::Value) -> String {
    let l = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
    let addr = l.local_addr().expect("local addr").to_string();
    std::thread::spawn(move || {
        for stream in l.incoming() {
            let Ok(mut s) = stream else { break };
            let mut line = String::new();
            let _ = std::io::BufReader::new(&s).read_line(&mut line);
            let resp = if line.contains("\"tip\"") {
                format!("{tip}\n")
            } else {
                format!("{acct}\n")
            };
            let _ = std::io::Write::write_all(&mut s, resp.as_bytes());
        }
    });
    addr
}

/// The canonical wire face of a SEND tx from `from` (any 33-byte address),
/// nonce 0 — used to populate the fake pool.
fn wire_face(from: [u8; 33]) -> String {
    let tx = tnet_core::v03::TxV03 {
        htlc: None,
        kind: tnet_core::v03::TX_KIND_SEND,
        from,
        nonce: 0,
        fee: 0,
        to: from,
        amount: 1,
        ops: Vec::new(),
        gov: None,
        challenge: None,
        first_pk: None,
        sig: vec![0u8; tnet_core::keys::SIG_LEN],
    };
    tnet_core::tx::hex(&tnet_core::v03::encode_tx_v03(&tx).expect("encode fixture tx"))
}

const DEAD_NODE: &str = "127.0.0.1:1";

/// Pin 1a: one undecodable pool entry = typed FATAL, naming the entry.
#[test]
fn pool_with_undecodable_entry_is_a_typed_fatal() {
    let dir = scratch("poolbad");
    let key = dir.join("k.key");
    write_key(&key, 0xA1);
    let (node, _seen) = fake_node_pool(vec!["zz-not-hex".into()]);
    let (code, _out, err) = wallet_cli(&["lock", key.to_str().expect("path"), &node, "1.0"]);
    assert_eq!(code, 1, "undecodable pool entry: loud exit 1 (stderr: {err})");
    assert!(
        err.contains("pool.txs entry 0") && err.contains("cannot count"),
        "the fatal names the entry and the refusal (stderr: {err})"
    );
    std::fs::remove_dir_all(&dir).ok();
}

/// Pin 1b: a populated pool of decodable faces DRIVES the nonce — one
/// own-address tx in flight moves the constructed tx to used+1, pinned
/// off the wire face the wallet actually submitted.
#[test]
fn pool_offset_lands_in_the_submitted_nonce() {
    let dir = scratch("pooloff");
    let key = dir.join("k.key");
    let (_sk, pk) = write_key(&key, 0xB2);
    let from = tnet_core::v03::addr_bytes_of_pk(&pk);
    // a foreign address: version byte 0x01 (a decode-fail-closed shape
    // would trip the pool gate instead of counting)
    let other: [u8; 33] = std::array::from_fn(|i| {
        if i == 0 {
            0x01
        } else {
            (i as u8).wrapping_add(0x11)
        }
    });
    // one own tx in flight + one foreign tx (must NOT count)
    let (node, seen) = fake_node_pool(vec![wire_face(from), wire_face(other)]);
    let (code, out, err) =
        wallet_cli(&["lock", key.to_str().expect("path"), &node, "1.0"]);
    assert_eq!(code, 0, "lock against the fake node succeeds (stderr: {err})");
    assert!(out.contains("accepted: lock"), "accepted face (stdout: {out})");
    let lines = seen.lock().expect("seen lock").clone();
    assert_eq!(lines.len(), 1, "exactly one submit");
    let hexline = lines[0].clone();
    let json: serde_json::Value = serde_json::from_str(&hexline).expect("submit line is json");
    let wire = tnet_core::tx::hex_to_bytes(json["submit"]["tx"].as_str().expect("tx hex"))
        .expect("tx hex decodes");
    let built = tnet_core::v03::decode_tx_v03(&wire).expect("submitted face decodes");
    assert_eq!(
        built.nonce, 1,
        "the constructed tx carries used(0) + one in-flight own tx = 1"
    );
    std::fs::remove_dir_all(&dir).ok();
}

/// Pin 2a: a present acct object with missing fields is a typed FATAL —
/// never concrete zeros.
#[test]
fn balance_malformed_acct_is_a_typed_fatal_not_zeros() {
    let dir = scratch("balbad");
    let key = dir.join("k.key");
    write_key(&key, 0xC3);
    let node = fake_node_faces(
        serde_json::json!({"acct": {"nonce": 5u64, "registered": true}}),
        serde_json::json!({"tip": {"height": 7u64, "hash": "aa"}}),
    );
    let (code, out, err) = wallet_cli(&["balance", key.to_str().expect("path"), &node]);
    assert_eq!(code, 1, "malformed acct face: exit 1 (stderr: {err})");
    assert!(
        err.contains("refusing to render zeros"),
        "the fatal names the refusal (stderr: {err})"
    );
    assert!(!out.contains("balance: 0.00"), "no zero is rendered (stdout: {out})");
    std::fs::remove_dir_all(&dir).ok();
}

/// Pin 2b: a present but unusable tip is the same typed refusal.
#[test]
fn balance_malformed_tip_is_a_typed_fatal() {
    let dir = scratch("tipbad");
    let key = dir.join("k.key");
    write_key(&key, 0xD4);
    let node = fake_node_faces(
        serde_json::json!({"acct": {"balance": 1u64, "locked": 0u64, "nonce": 0u64, "registered": true}}),
        serde_json::json!({"tip": {}}),
    );
    let (code, _out, err) = wallet_cli(&["balance", key.to_str().expect("path"), &node]);
    assert_eq!(code, 1, "malformed tip face: exit 1 (stderr: {err})");
    assert!(
        err.contains("no usable tip"),
        "the fatal names the tip (stderr: {err})"
    );
    std::fs::remove_dir_all(&dir).ok();
}

/// Pin 3: surplus positionals are refused with the usage face (exit 2) —
/// never silently dropped.
#[test]
fn surplus_args_are_refused() {
    let dir = scratch("arity");
    let key = dir.join("k.key");
    write_key(&key, 0xE5);
    let key_s = key.to_str().expect("path");
    for (verb, args) in [
        ("send", vec![key_s, DEAD_NODE, "vidi101", "1", "9"]),
        ("lock", vec![key_s, DEAD_NODE, "1", "9"]),
        ("balance", vec![key_s, DEAD_NODE, "extra"]),
        ("gov-propose", vec![key_s, DEAD_NODE, "vouch-slash-bps", "1500", "junk"]),
    ] {
        let (code, _o, err) = wallet_cli(&[&[verb], args.as_slice()].concat());
        assert_eq!(code, 2, "{verb} surplus args: usage exit 2 (stderr: {err})");
        assert!(err.contains("usage:"), "{verb}: the usage face (stderr: {err})");
    }
    std::fs::remove_dir_all(&dir).ok();
}

/// Pin 4: a zero amount refuses LOCALLY (exit 2, "amount must be positive")
/// before any network touch — against a DEAD node it must die at this gate,
/// not at the acct gate further down the line.
#[test]
fn zero_amount_is_refused_before_the_network() {
    let dir = scratch("zero");
    let key = dir.join("k.key");
    write_key(&key, 0xF6);
    let key_s = key.to_str().expect("path");
    for verb in ["send", "lock", "unlock"] {
        let args: Vec<&str> = if verb == "send" {
            vec![verb, key_s, DEAD_NODE, "vidi101", "0"]
        } else {
            vec![verb, key_s, DEAD_NODE, "0"]
        };
        let (code, _o, err) = wallet_cli(&args);
        assert_eq!(code, 2, "{verb} 0: exit 2 (stderr: {err})");
        assert!(
            err.contains("amount must be positive"),
            "{verb}: the local gate names itself (stderr: {err})"
        );
        assert!(
            !err.contains("no acct answer"),
            "{verb}: the refusal happened BEFORE the network (stderr: {err})"
        );
    }
    std::fs::remove_dir_all(&dir).ok();
}

/// Pin 5: the key-file envelope — a corrupted byte is a typed load
/// failure (never a different valid identity); legacy bare bytes still
/// load unchanged.
#[test]
fn corrupted_envelope_is_typed_and_legacy_bare_still_loads() {
    let dir = scratch("envelope");
    // (a) keygen-born file, one flipped byte in the key region
    let k1 = dir.join("born.key");
    let (_c, _o, _e) = wallet_cli(&["keygen", k1.to_str().expect("path")]);
    let mut raw = std::fs::read(&k1).expect("read born key");
    assert!(raw.starts_with(tnet_core::keys::KEYFILE_MAGIC), "envelope magic");
    let key_start = tnet_core::keys::KEYFILE_MAGIC.len() + 32;
    raw[key_start] ^= 0x01;
    std::fs::write(&k1, &raw).expect("write corrupted key");
    let (c, _o, err) = wallet_cli(&["show", k1.to_str().expect("path")]);
    assert_eq!(c, 4, "corrupted key: typed exit 4 (stderr: {err})");
    assert!(
        err.contains("integrity"),
        "the refusal names the integrity digest (stderr: {err})"
    );

    // (b) legacy bare bytes (the pre-envelope format) still load
    let k2 = dir.join("legacy.key");
    let (sk, _pk) = tnet_core::keys::keypair_from_seed(&[0x77u8; 32]);
    std::fs::write(&k2, &sk).expect("write legacy bare key");
    #[cfg(windows)]
    {
        let _ = Command::new("icacls")
            .arg(&k2)
            .args(["/inheritance:r", "/grant:r",
                   &format!("{}:F", std::env::var("USERNAME").unwrap_or_default())])
            .output();
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&k2, std::fs::Permissions::from_mode(0o600))
            .expect("chmod legacy bare key owner-only");
    }
    let (c, out, err) = wallet_cli(&["show", k2.to_str().expect("path")]);
    assert_eq!(c, 0, "legacy bare key loads (fleet compat) (stderr: {err})");
    assert!(out.contains("address: vidi1"), "show face (stdout: {out})");
    std::fs::remove_dir_all(&dir).ok();
}
