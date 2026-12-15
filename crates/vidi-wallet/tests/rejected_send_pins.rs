// Copyright 2026 The VIDI Project Authors
// SPDX-License-Identifier: Apache-2.0
// Licensed under the Apache License, Version 2.0 — see the LICENSE file
// shipped alongside this crate. You may not use this file except in
// compliance with the License.
//! A refused transfer exits 1 (the README exit-1 contract).
//!
//! Previously the transfer commands (send / lock / unlock) printed
//! `rejected: …` and returned 0 when the node refused the tx — only the
//! governance path surfaced the refusal in the exit code. The README's
//! exit-code table has always promised exit 1 for a rejected submit; the
//! code now honors it on every path. These pins spawn the real binary
//! against a scripted fake node (the same fake-node shape as
//! audit_account_gate) and hold the faces:
//!
//!   1. send refused  -> exit 1 + the verbatim `rejected:` line
//!   2. lock refused  -> exit 1 + the verbatim `rejected:` line
//!   3. accepted      -> exit 0 + `accepted:` (control: no over-blocking)
//!   4. duplicate     -> exit 0 + `already in mempool` (a duplicate is
//!      NOT a failure — the no-retry discipline stays)
//!
//! The fake node answers by request kind (acct / status / submit), the
//! same discipline as audit_account_gate. Keys are deterministic TEST
//! fixtures referenced by path only — no key value in this file.

use std::io::BufRead;
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Fake node answering per request kind; `submit_reply` is what a submit
/// gets back (every other request gets the standard happy faces).
fn fake_node(submit_reply: String) -> String {
    let l = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
    let addr = l.local_addr().expect("local addr").to_string();
    std::thread::spawn(move || {
        for stream in l.incoming() {
            let Ok(mut s) = stream else { break };
            let mut line = String::new();
            let _ = std::io::BufReader::new(&s).read_line(&mut line);
            let resp = if line.contains("\"pool\"") {
                format!("{}\n", serde_json::json!({"pool": {"size": 0, "ids": [], "txs": []}}))
            } else if line.contains("\"status\"") {
                format!("{}\n", serde_json::json!({"status": {"base_fee": 0u64, "base_fee_next": 0u64}}))
            } else if line.contains("\"submit\"") {
                format!("{submit_reply}\n")
            } else {
                format!("{}\n", serde_json::json!({"acct": {"balance": 10_000_000_000u64, "nonce": 0u64, "registered": true}}))
            };
            let _ = std::io::Write::write_all(&mut s, resp.as_bytes());
        }
    });
    addr
}

/// Deterministic TEST key, hardened the way the wallet's own keygen does.
fn write_key(path: &Path) {
    let seed: [u8; 32] = std::array::from_fn(|i| (i as u8).wrapping_add(0x91));
    let (sk, _pk) = tnet_core::keys::keypair_from_seed(&seed);
    tnet_core::keys::bytes_save(path, &sk).expect("write test key");
    #[cfg(windows)]
    {
        let _ = Command::new("icacls")
            .arg(path)
            .args(["/inheritance:r", "/grant:r",
                   &format!("{}:F", std::env::var("USERNAME").unwrap_or_default())])
            .output();
    }
}

/// The recipient address derived from a fixed seed (a well-formed vidi1…
/// address; the fake node never validates it).
fn recipient() -> String {
    let seed: [u8; 32] = std::array::from_fn(|i| (i as u8).wrapping_add(0x77));
    let (_sk, pk) = tnet_core::keys::keypair_from_seed(&seed);
    tnet_core::keys::addr_of_pk(&pk)
}

fn scratch(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!(
        "rejected_send_pins_{}_{}_{}", std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH).expect("clock").as_nanos(),
        tag));
    std::fs::create_dir_all(&d).expect("scratch dir");
    d
}

fn wallet_cli(dir: &Path, args: &[&str]) -> (i32, String, String) {
    let o = Command::new(env!("CARGO_BIN_EXE_vidi-wallet"))
        .args(args)
        .current_dir(dir)
        // the fake node below speaks PLAINTEXT line-JSON — pin the CLI's
        // transport face down to plaintext for this test binary only
        .env("TN_NODE_TLS", "0")
        .output()
        .expect("spawn vidi-wallet");
    (o.status.code().unwrap_or(-1),
     String::from_utf8_lossy(&o.stdout).into_owned(),
     String::from_utf8_lossy(&o.stderr).into_owned())
}

/// Pin 1+2: a refused send and a refused lock each exit 1 with the verbatim
/// `rejected:` line on stdout (stdout, not stderr — the historical format
/// face is unchanged; only the exit code moved to honor the README).
#[test]
fn refused_transfers_exit_one() {
    let dir = scratch("refused");
    let key = dir.join("k.key");
    write_key(&key);
    let key_s = key.to_str().expect("key path");
    let to = recipient();

    let node = fake_node(
        serde_json::json!({"ok": false, "err": "insufficient funds"}).to_string());
    let (code, out, err) =
        wallet_cli(&dir, &["send", key_s, &node, &to, "5.0"]);
    assert_eq!(code, 1, "a refused send must exit 1 (err: {err})");
    assert!(out.contains("rejected: send 5.0 tVIDI (tx "),
            "verbatim rejected line (stdout: {out})");
    assert!(out.contains("err=insufficient funds"),
            "the node's reason rides the line verbatim: {out}");
    // the pre-submit recipient echo rides stderr (the stdout face stays
    // verdict-only); the VERDICT itself is never on stderr
    assert!(err.contains("to: "), "send echoes the recipient on stderr: {err}");
    assert!(!err.contains("rejected:"), "the verdict stays on stdout: {err}");

    let node = fake_node(
        serde_json::json!({"ok": false, "err": "nonce too low"}).to_string());
    let (code, out, err) =
        wallet_cli(&dir, &["lock", key_s, &node, "1.0"]);
    assert_eq!(code, 1, "a refused lock must exit 1 (err: {err})");
    assert!(out.contains("rejected: lock 1.0 tVIDI (tx "),
            "verbatim rejected line (stdout: {out})");
    assert!(err.is_empty(), "lock carries no recipient echo: {err}");
    println!("==== REPORT [refused send/lock] exit 1 + verbatim line ====");
}

/// Pin 3+4 (control): accepted and duplicate are NOT failures — both stay
/// exit 0 with their historical lines (the no-retry duplicate discipline
/// and the accept face are untouched by the refusal exit).
#[test]
fn accepted_and_duplicate_stay_zero() {
    let dir = scratch("control");
    let key = dir.join("k.key");
    write_key(&key);
    let key_s = key.to_str().expect("key path");
    let to = recipient();

    let node = fake_node(
        serde_json::json!({"ok": true, "tx_id": "fake-tx-id"}).to_string());
    let (code, out, err) =
        wallet_cli(&dir, &["send", key_s, &node, &to, "1.0"]);
    assert_eq!(code, 0, "an accepted send stays exit 0 (err: {err})");
    assert!(out.contains("accepted: send"), "accept face (stdout: {out})");

    let node = fake_node(
        serde_json::json!({"err": "duplicate tx"}).to_string());
    let (code, out, err) =
        wallet_cli(&dir, &["send", key_s, &node, &to, "1.0"]);
    assert_eq!(code, 0, "a duplicate is not a failure (err: {err})");
    assert!(out.contains("already in mempool"), "duplicate face: {out}");
    println!("==== REPORT [accepted/duplicate control] exit 0 faces unchanged ====");
}
