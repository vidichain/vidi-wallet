// Copyright 2026 The VIDI Project Authors
// SPDX-License-Identifier: Apache-2.0
// Licensed under the Apache License, Version 2.0 — see the LICENSE file
// shipped alongside this crate. You may not use this file except in
// compliance with the License.
//! Deterministic fuzz — the wallet CLI argument faces.
//!
//! The decode fuzz covered the tnet-core faces the WALLET reaches
//! (amount/identity/
//! pool/recipient wire faces) — the CLI's OWN bin-private parsers
//! (`parse_amount`, `parse_addr33`, the command dispatch) were unreachable
//! in-process. This round runs the REAL `vidi-wallet` binary with
//! deterministic hostile argument vectors and asserts typed exit codes and
//! refusal text; the control group proves canonical inputs are accepted.
//!
//! Refusal map (pinned from main.rs):
//!   usage / unknown command            -> exit 2 + "usage:"
//!   keygen refuses to overwrite        -> exit 1 + "refusing to overwrite"
//!   bad amount  (before recipient)     -> exit 2 + "bad amount"
//!   bad recipient (after amount)       -> exit 2 + "bad recipient"
//!   send/balance against a dead node   -> exit 1 / loud FATAL, no panic
//!
//! Determinism: SEED = 0xC9_2026_1119, CLI_EDGES + N_ITER = 24 LCG spawns
//! on top of the hand-crafted edge set. No `#[should_panic]`; every spawn
//! asserts an exit code. Audit-only file: no src/ changes; keys used here
//! are TEST-GENERATED files in the run's temp dir (referenced by path only).

use std::path::PathBuf;
use std::process::Command;

// ---------------- deterministic LCG (fixed seed, no external deps) ----------------

struct Lcg(u64);

impl Lcg {
    fn new(seed: u64) -> Lcg {
        Lcg(seed ^ 0x9E37_79B9_7F4A_7C15)
    }
    fn next_u64(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        self.0
    }
    fn below(&mut self, n: usize) -> usize {
        if n == 0 {
            0
        } else {
            (self.next_u64() % n as u64) as usize
        }
    }
}

const SEED: u64 = 0xC9_2026_1119;
const N_ITER: usize = 24;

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

fn scratch() -> PathBuf {
    let d = std::env::temp_dir().join(format!("wallet_fuzz_cli_{}", std::process::id()));
    std::fs::create_dir_all(&d).expect("scratch dir");
    d
}

/// Write a test-generated key file the way `keygen` stores it, ACL-tightened
/// so `require_private` passes. The KEY VALUE never appears in this test —
/// it exists only as a file path.
fn write_key(path: &std::path::Path) {
    let seed: [u8; 32] = std::array::from_fn(|i| (i as u8).wrapping_mul(23).wrapping_add(9));
    let (sk, _pk) = tnet_core::keys::keypair_from_seed(&seed);
    tnet_core::keys::bytes_save(path, &sk).expect("write test key");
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

/// LCG-generated hostile amount strings (all must be typed refusals).
fn lcg_amounts(lcg: &mut Lcg) -> Vec<String> {
    (0..N_ITER)
        .map(|_| {
            let shape = lcg.below(6);
            match shape {
                0 => format!("{}e{}", lcg.below(10_000), lcg.below(40)), // float syntax
                1 => format!("-{}", lcg.below(10_000)),                  // negative
                2 => format!("{}.{:010}", lcg.below(100), lcg.next_u64()), // > 9 frac digits
                3 => format!("9999999999999999999{}", lcg.below(10)),    // beyond u64 atoms
                4 => format!("{} ", "1".repeat(1 + lcg.below(6))),       // trailing space
                _ => rand_word(lcg, 10),                                 // plain garbage
            }
        })
        .collect()
}

fn rand_word(lcg: &mut Lcg, max_len: usize) -> String {
    let n = lcg.below(max_len) + 1;
    let mut s: String = (0..n)
        .map(|_| {
            let b = (lcg.next_u64() % 62) as u8;
            match b {
                0..=25 => (b + b'A') as char,
                26..=51 => (b - 26 + b'a') as char,
                _ => (b - 52 + b'0') as char,
            }
        })
        .collect();
    // a pure-digit word would be a VALID amount and leave the hostile set —
    // this round is the refusal map, so force one non-digit character in
    if s.chars().all(|c| c.is_ascii_digit()) {
        s.replace_range(0..1, "x");
    }
    s
}

#[test]
fn fuzz_wallet_cli_args() {
    let dir = scratch();
    let key = dir.join("cli.key");
    write_key(&key);
    let key_s = key.to_str().expect("key path");
    let dead_node = "127.0.0.1:1"; // nothing listens: every online path fails closed

    // ---- dispatch faces: usage / unknown command -> exit 2 + usage text
    for args in [
        vec![],
        vec!["nonsense"],
        vec!["send"],
        vec!["send", key_s],
        vec!["balance"],
    ] {
        let (code, _o, err) = wallet_cli(&args);
        assert_eq!(code, 2, "incomplete/unknown args {args:?} must exit 2");
        assert!(err.contains("usage:"), "usage face (stderr: {err})");
    }

    // ---- keygen fail-closed: refuses to overwrite, exit 1
    let (code, _o, err) = wallet_cli(&["keygen", key_s]);
    assert_eq!(code, 1, "keygen overwrite must exit 1");
    assert!(err.contains("refusing to overwrite"), "refusal text ({err})");

    // ---- missing key file: every online/offline command fails LOUD
    // (require_private/sk_load), never exit 0
    let missing = dir.join("missing.key").to_string_lossy().to_string();
    for args in [
        vec!["show", missing.as_str()],
        vec!["balance", missing.as_str(), dead_node],
        vec!["send", missing.as_str(), dead_node, "vidi101", "1"],
    ] {
        let (code, _o, err) = wallet_cli(&args);
        assert_ne!(code, 0, "missing key {args:?} must fail loudly");
        assert!(!err.is_empty(), "failure must be loud (stderr)");
    }

    // ---- bad amounts: exit 2 + "bad amount" — and they fire BEFORE the
    // recipient check (order pinned: amount, then recipient)
    let mut amounts: Vec<String> = vec![
        "abc".into(),
        "1e30".into(),
        "1E30".into(),
        "-1".into(),
        "+1".into(),
        "NaN".into(),
        "inf".into(),
        String::new(),
        ".".into(),
        "1.0000000001".into(),  // finer than one atom: refused, never rounded
        "0.00000000001".into(), // same
        "99999999999999999999".into(), // beyond the u64 atom supply
        "1_000".into(),
    ];
    let mut lcg = Lcg::new(SEED);
    amounts.extend(lcg_amounts(&mut lcg));
    for a in &amounts {
        let (code, _o, err) =
            wallet_cli(&["send", key_s, dead_node, "also-not-an-addr", a]);
        assert_eq!(code, 2, "bad amount {a:?} must exit 2 (stderr: {err})");
        assert!(err.contains("bad amount"), "refusal text for {a:?} ({err})");
    }

    // ---- bad recipients (valid amount): exit 2 + "bad recipient"
    let recipients: Vec<String> = vec![
        String::new(),
        "no-prefix".into(),
        "vidi2".to_owned() + &"0".repeat(64),
        format!("vidi1{}", "zz".repeat(33)),  // bad hex
        format!("vidi1{}", "0".repeat(64)),   // v0.2-era 32B body: refused
        format!("vidi1{}", "2".repeat(66)),   // wrong version byte
        format!("vidi1{}", "0".repeat(67)),   // odd hex tail
        format!("vidi1{}0", "0".repeat(66)),  // 34B body
    ];
    for r in &recipients {
        let (code, _o, err) = wallet_cli(&["send", key_s, dead_node, r, "0.001"]);
        assert_eq!(code, 2, "bad recipient {r:?} must exit 2 (stderr: {err})");
        assert!(err.contains("bad recipient"), "refusal text for {r:?} ({err})");
    }

    // ---- well-formed args against a dead node: typed failure, no panic,
    // exit 1 with the FATAL face (never a partial submit — nothing to
    // submit to)
    let to = {
        let seed: [u8; 32] = std::array::from_fn(|i| (i as u8).wrapping_add(77));
        let (_sk, pk) = tnet_core::keys::keypair_from_seed(&seed);
        tnet_core::keys::addr_of_pk(&pk)
    };
    let (code, _o, err) = wallet_cli(&["send", key_s, dead_node, &to, "0.001"]);
    assert_eq!(code, 1, "dead node send must exit 1 (stderr: {err})");
    assert!(err.contains("FATAL"), "loud failure face (stderr: {err})");
    // balance DEGRADES by design (read-only): exit 0 with the loud note face
    let (code, out, _e) = wallet_cli(&["balance", key_s, dead_node]);
    assert_eq!(code, 0, "dead node balance degrades, never dies");
    assert!(
        out.contains("node gave no acct answer"),
        "degradation note face (stdout: {out})"
    );

    // ---- control group: canonical inputs are ACCEPTED end to end
    // keygen (fresh path) -> show -> sign-file
    let fresh = dir.join("fresh.key");
    let fresh_s = fresh.to_string_lossy().to_string();
    let (code, out, err) = wallet_cli(&["keygen", &fresh_s]);
    assert_eq!(code, 0, "fresh keygen must exit 0 (stderr: {err})");
    assert!(out.contains("address: vidi1"), "keygen prints the address ({out})");
    let written = std::fs::metadata(&fresh).expect("key file written").len();
    assert_eq!(
        written as usize,
        tnet_core::keys::KEYFILE_OVERHEAD + tnet_core::keys::SK_LEN,
        "stored sk rides the envelope face (magic + integrity digest + the full 4896B key)"
    );
    let (code, out, err) = wallet_cli(&["show", &fresh_s]);
    assert_eq!(code, 0, "show must exit 0 (stderr: {err})");
    assert!(out.contains("address: vidi1") && out.contains("pk fingerprint:"), "show face ({out})");
    let target = dir.join("payload.txt");
    std::fs::write(&target, b"deterministic payload").expect("payload");
    let (code, out, err) = wallet_cli(&["sign-file", &fresh_s, target.to_str().expect("path")]);
    assert_eq!(code, 0, "sign-file must exit 0 (stderr: {err})");
    assert!(out.contains("signer_pk_sha256_16=") && out.contains("signature_b64="), "sign-file face ({out})");
    // LCG-generated VALID amount faces parse through to the dead-node FATAL
    // (proving the refusal map is about correctness, not over-blocking)
    for _ in 0..N_ITER / 2 {
        let atoms = lcg.next_u64() % 1_000_000_000; // < 1 tVIDI, >= 0
        let valid = format!("0.{atoms:09}");
        let (code, _o, err) = wallet_cli(&["send", key_s, dead_node, &to, &valid]);
        assert_eq!(
            code, 1,
            "valid amount {valid} must pass parsing and die on the dead node ({err})"
        );
    }
    eprintln!(
        "[fuzz] wallet CLI: usage=5 overwrites=1 missing=3 amounts={} \
         recipients={} dead-node=3 + control (keygen/show/sign-file/lcg-valids) ok",
        amounts.len(),
        recipients.len()
    );
}
