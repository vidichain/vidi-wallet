// Copyright 2026 The VIDI Project Authors
// SPDX-License-Identifier: Apache-2.0
// Licensed under the Apache License, Version 2.0 — see the LICENSE file
// shipped alongside this crate. You may not use this file except in
// compliance with the License.
//! The acct-field gate: a node answer whose acct OBJECT exists
//! but carries a missing/mistyped nonce or registered flag must die LOUD
//! (typed FATAL exit 1), never fall back to nonce 0 / registered=false —
//! a guessed nonce submits a stale-nonce tx that poisons the next block,
//! and a guessed witness shape sends the wrong first-spend form.
//! (The balance field stays a fallback by design: it feeds only the
//! informational deposit warning — pinned as the contrast face; the pin
//! command is `lock`, the walk-acct_state face.)
//!
//! Tests-only: a loopback fake node replays the hostile acct rows; keys
//! are TEST-GENERATED and referenced by path only.

use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::Command;

/// A fake node that answers EVERY connection with the same line (the
/// wallet makes two calls per balance run: acct + pool).
fn fake_node(acct_line: String) -> String {
    let l = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
    let addr = l.local_addr().expect("local addr").to_string();
    std::thread::spawn(move || {
        for stream in l.incoming() {
            let Ok(mut s) = stream else { break };
            let mut line = String::new();
            let _ = BufReader::new(&s).read_line(&mut line); // drain the request
            let resp = if line.contains("\"pool\"") {
                format!("{}\n", serde_json::json!({"pool": {"size": 0, "ids": [], "txs": []}}))
            } else if line.contains("\"status\"") {
                format!("{}\n", serde_json::json!({"status": {"base_fee": 0u64, "base_fee_next": 0u64}}))
            } else if line.contains("\"submit\"") {
                format!("{}\n", serde_json::json!({"ok": true, "tx_id": "fake-tx-id"}))
            } else {
                format!("{acct_line}\n")
            };
            let _ = s.write_all(resp.as_bytes());
            let _ = s.flush();
        }
    });
    addr
}

fn wallet_cli(args: &[&str]) -> (i32, String, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_vidi-wallet"))
        .args(args)
        // the fake node below speaks PLAINTEXT line-JSON — pin the CLI's
        // transport face down to plaintext for this test binary only (the
        // real e2e drills pin the real node's TLS fingerprint instead)
        .env("TN_NODE_TLS", "0")
        .output()
        .expect("spawn vidi-wallet");
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).to_string(),
        String::from_utf8_lossy(&out.stderr).to_string(),
    )
}

fn scratch() -> PathBuf {
    let d = std::env::temp_dir().join(format!(
        "wallet_acctgate_{}_{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&d).expect("scratch dir");
    d
}

fn write_valid_key(path: &Path) {
    let seed: [u8; 32] = std::array::from_fn(|i| (i as u8).wrapping_mul(23).wrapping_add(9));
    let (sk, _pk) = tnet_core::keys::keypair_from_seed(&seed);
    tnet_core::keys::bytes_save(path, &sk).expect("write test key");
    #[cfg(windows)]
    let _ = Command::new("icacls")
        .arg(path)
        .args([
            "/inheritance:r",
            "/grant:r",
            &format!("{}:F", std::env::var("USERNAME").unwrap_or_default()),
        ])
        .output();
}

fn acct_row(nonce: serde_json::Value, registered: serde_json::Value) -> String {
    serde_json::json!({
        "acct": {"balance": 1_000_000u64, "locked": 0u64,
                 "nonce": nonce, "registered": registered}
    })
    .to_string()
}

/// A missing or mistyped nonce dies LOUD at the typed gate (exit 1, the
/// refusal names the field and the no-guess contract) — never a silent 0.
#[test]
fn hostile_nonce_shape_is_a_typed_fatal() {
    let dir = scratch();
    let key = dir.join("k.key");
    write_valid_key(&key);

    for (name, nonce) in [
        ("missing", serde_json::Value::Null),
        ("string", serde_json::json!("7")),
        ("negative", serde_json::json!(-1)),
    ] {
        let node = fake_node(acct_row(nonce, serde_json::json!(true)));
        let (code, _out, err) =
            wallet_cli(&["lock", key.to_str().unwrap(), &node, "1"]);
        assert_eq!(code, 1, "{name} nonce: loud exit 1 (stderr: {err})");
        assert!(
            err.contains("no usable \"nonce\""),
            "{name} nonce: the gate names the field ({err})"
        );
    }
    std::fs::remove_dir_all(&dir).ok();
}

/// A missing or mistyped registered flag dies LOUD the same way — the
/// witness decision never guesses false.
#[test]
fn hostile_registered_shape_is_a_typed_fatal() {
    let dir = scratch();
    let key = dir.join("k.key");
    write_valid_key(&key);

    for (name, registered) in [
        ("missing", serde_json::Value::Null),
        ("string", serde_json::json!("yes")),
    ] {
        let node = fake_node(acct_row(serde_json::json!(5), registered));
        let (code, _out, err) =
            wallet_cli(&["lock", key.to_str().unwrap(), &node, "1"]);
        assert_eq!(code, 1, "{name} registered: loud exit 1 (stderr: {err})");
        assert!(
            err.contains("no usable \"registered\""),
            "{name} registered: the gate names the field ({err})"
        );
    }
    std::fs::remove_dir_all(&dir).ok();
}

/// CONTRAST face: a WELL-FORMED acct row passes the gate and the balance
/// command completes (exit 0) — the typed gate is shape-only, not a new
/// restriction on honest answers.
#[test]
fn well_formed_acct_row_still_passes() {
    let dir = scratch();
    let key = dir.join("k.key");
    write_valid_key(&key);
    let node = fake_node(acct_row(serde_json::json!(5), serde_json::json!(true)));
    let (code, out, err) = wallet_cli(&["lock", key.to_str().unwrap(), &node, "1"]);
    assert_eq!(code, 0, "a well-formed row passes (stderr: {err})");
    assert!(!out.is_empty(), "balance prints its faces: {out}");
    std::fs::remove_dir_all(&dir).ok();
}
