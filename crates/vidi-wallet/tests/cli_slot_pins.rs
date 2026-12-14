// Copyright 2026 The VIDI Project Authors
// SPDX-License-Identifier: Apache-2.0
// Licensed under the Apache License, Version 2.0 — see the LICENSE file
// shipped alongside this crate. You may not use this file except in
// compliance with the License.
//! Every positional slot refuses flags loudly (the pin family first
//! written for the node's CLI, ported to vidi-wallet).
//!
//! Before this gate existed, a flag-shaped token was swallowed into a slot
//! and surfaced as a
//! wrong-diagnosis failure — or worse, as silent success:
//!   `keygen --bogus`   -> exit 0, WROTE a key file named "--bogus"
//!   `balance k --bogus` -> exit 0, a silent "chain tip: 0 (?)" fake face
//!   `send k n --bogus …` -> "bad recipient" (a flag is not a recipient)
//!   `lock k n --bogus`  -> "bad amount" (a flag is not an amount)
//!   `gov-propose k --bogus 0` -> bare usage (a missing-args pretense)
//! The gates now fire before any of that: `vidi-wallet: unknown flag {a}` +
//! usage, exit 2 — at the key-file slot, at the sign-file slot, and as one
//! sweep across `rest` in every online verb (node/to/amount/param/… are all
//! positional; there is no legal flag anywhere in there).
//!
//! Spawn cwd is a self-cleaning temp dir so the keygen-hazard pin can prove
//! the "--bogus" file is NOT written. Test keys are deterministic fixtures
//! referenced by path only — no key value appears in this file.

use std::path::PathBuf;
use std::process::Command;

/// Self-cleaning scratch dir used as the spawn cwd (dropped even on panic).
struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let p = std::env::temp_dir().join(format!(
            "wallet_slot_pins_{}_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("clock")
                .as_nanos(),
            tag
        ));
        std::fs::create_dir_all(&p).expect("create temp dir");
        TempDir(p)
    }

    fn path(&self) -> &std::path::Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn run_in(dir: &TempDir, args: &[&str]) -> (i32, String, String) {
    let o = Command::new(env!("CARGO_BIN_EXE_vidi-wallet"))
        .args(args)
        .current_dir(dir.path())
        .output()
        .expect("spawn vidi-wallet");
    (
        o.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&o.stdout).into_owned(),
        String::from_utf8_lossy(&o.stderr).into_owned(),
    )
}

fn face_has(flag: &str, err: &str) -> bool {
    err.starts_with(&format!("vidi-wallet: unknown flag {flag}\n"))
        && err.contains("usage: vidi-wallet <command>")
}

/// The key-file slot: `keygen --bogus` must refuse AND must not write a key
/// file named "--bogus" (before the gate this was exit 0 + a 4896-byte key file
/// silently created).
#[test]
fn wallet_key_file_slot_refuses_flags_and_writes_nothing() {
    let t = TempDir::new("key_slot");
    let (code, out, err) = run_in(&t, &["keygen", "--bogus"]);
    assert_eq!(code, 2);
    assert!(out.is_empty(), "refusal stays on stderr: {out}");
    assert!(face_has("--bogus", &err), "verbatim flag face: {err}");
    let leftovers: Vec<_> = std::fs::read_dir(t.path())
        .expect("scratch dir readable")
        .collect();
    assert!(
        leftovers.is_empty(),
        "keygen must not write anything for a flag-shaped path: {leftovers:?}"
    );
    // the read side of the same slot
    let (code, _out, err) = run_in(&t, &["show", "--bogus"]);
    assert_eq!(code, 2);
    assert!(face_has("--bogus", &err), "show faces the same gate: {err}");
    println!("==== SLOT PINS REPORT [wallet key-file slot] refuses + writes nothing ====");
}

/// The sign-file slot: `sign-file k --bogus` refuses the flag-shaped file
/// argument instead of trying to read it.
#[test]
fn wallet_sign_file_slot_refuses_flags() {
    let t = TempDir::new("sign_slot");
    let (code, out, err) = run_in(&t, &["sign-file", "k.key", "--bogus"]);
    assert_eq!(code, 2);
    assert!(out.is_empty(), "refusal stays on stderr: {out}");
    assert!(face_has("--bogus", &err), "verbatim flag face: {err}");
    println!("==== SLOT PINS REPORT [wallet sign-file slot] verbatim face exit 2 ====");
}

/// The online verbs: a flag anywhere in `rest` (node/to/amount/…) is
/// refused with the same named face — never a slot-swallowed misdiagnosis.
/// Paths need not exist: the sweep fires before require_private/sk_load.
#[test]
fn wallet_online_slots_refuse_flags_everywhere() {
    let t = TempDir::new("online_slots");
    // recipient slot (previously: "bad recipient", exit 2)
    let (code, out, err) = run_in(&t, &["send", "k.key", "n", "--bogus", "0.001"]);
    assert_eq!(code, 2);
    assert!(out.is_empty(), "refusal stays on stderr: {out}");
    assert!(face_has("--bogus", &err), "verbatim flag face: {err}");
    assert!(
        !err.contains("bad recipient"),
        "a flag is not a recipient: {err}"
    );
    // amount slot (previously: "bad amount", exit 2)
    let (code, _out, err) = run_in(&t, &["lock", "k.key", "n", "--bogus"]);
    assert_eq!(code, 2);
    assert!(face_has("--bogus", &err), "verbatim flag face: {err}");
    assert!(!err.contains("bad amount"), "a flag is not an amount: {err}");
    // node slot on balance (previously: exit 0 + a silent "chain tip: 0 (?)")
    let (code, out, err) = run_in(&t, &["balance", "k.key", "--bogus"]);
    assert_eq!(code, 2);
    assert!(out.is_empty(), "no fake tip line on stdout: {out}");
    assert!(face_has("--bogus", &err), "verbatim flag face: {err}");
    // node slot on gov-propose (previously: bare usage — a missing-args pretense)
    let (code, _out, err) = run_in(&t, &["gov-propose", "k.key", "--bogus", "0"]);
    assert_eq!(code, 2);
    assert!(face_has("--bogus", &err), "verbatim flag face: {err}");
    println!("==== SLOT PINS REPORT [wallet online slots] send/lock/balance/gov all refuse ====");
}

/// The offline verbs carry exact arity too: `keygen k extra` used to drop
/// the surplus token silently and exit 0 (the same class the online verbs
/// already refuse). Nothing may be written on the usage face.
#[test]
fn offline_verbs_refuse_surplus_args() {
    let t = TempDir::new("surplus_offline");
    let (code, _out, _err) = run_in(&t, &["keygen", "k.key", "extra"]);
    assert_eq!(code, 2, "keygen with a surplus argument is the usage face");
    let (code, _out, _err) = run_in(&t, &["show", "k.key", "extra"]);
    assert_eq!(code, 2, "show with a surplus argument is the usage face");
    assert!(
        !t.path().join("k.key").exists(),
        "a usage refusal must not write a key file"
    );
}

/// Windows: a reserved device name is not a key path — refused on the
/// key-face exit code before any generate/harden step.
#[cfg(windows)]
#[test]
fn windows_device_name_key_path_is_refused() {
    let t = TempDir::new("device_name");
    let (code, _out, err) = run_in(&t, &["keygen", "nul"]);
    assert_eq!(code, 4, "a device-name key path is a key-face refusal: {err}");
    assert!(err.contains("reserved device name"), "{err}");
}
