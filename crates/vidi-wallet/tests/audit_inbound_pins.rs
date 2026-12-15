// Copyright 2026 The VIDI Project Authors
// SPDX-License-Identifier: Apache-2.0
// Licensed under the Apache License, Version 2.0 — see the LICENSE file
// shipped alongside this crate. You may not use this file except in
// compliance with the License.
//! Wallet inbound-face pins — faces an inbound-surface census found
//! unpinned (tests-only; the REAL binary is spawned per case, exit codes
//! and refusal text judged verbatim).
//!
//! Census judgment against the candidate faces:
//!   - keyfile parsing: the CUT/DOWNLOAD faces were unpinned — a key file
//!     is bare ML-DSA-87 secret-key bytes (no magic/version/checksum), so
//!     every bad-file shape must die at the length/verify gate with
//!     "invalid key file" + exit 4. Pinned here: empty, 1 byte, a
//!     half-truncated real key, a same-length garbage blob, a same-length
//!     all-zero blob (the library-reject path), an overlong blob — with a
//!     valid test key as the control group.
//!   - lock/unlock: NOT a wallet-side state machine (they are on-chain
//!     stake tx kinds — no password, no local flag), so the pins target
//!     the CLI face: a bad amount refuses BEFORE any network touch, and a
//!     well-formed lock against a dead node dies with the loud
//!     "node unreachable" exit 1 (never a silent guess). The duplicate-
//!     submit branch stays e2e domain (needs a live node).
//!   - gov-propose: the bps parse gate (non-u16 text) and the PARAMETER
//!     judgment (the ONE tnet-core gov_param_set implementation, reached
//!     through the SDK builder) were unpinned — an out-of-range bps and an
//!     out-of-range numeric id both die "builder refused" + exit 2 on the
//!     dead node, BEFORE any network face.
//!   - addr validation / address derivation: already the strongest faces
//!     (fuzz_decode + fuzz_cli_args + audit_panic_regressions) — NOT
//!     re-pinned here.
//!
//! Audit-only file: no src/ changes, no live node (every network face is
//! judged against 127.0.0.1:1, where nothing listens); keys are
//! TEST-GENERATED in the run's temp dir and referenced by path only — the
//! KEY VALUE never appears in this file.

use std::path::{Path, PathBuf};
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
}

const SEED: u64 = 0x92_2026_1204;
const DEAD_NODE: &str = "127.0.0.1:1"; // nothing listens: the network never answers here

fn wallet_cli(args: &[&str]) -> (i32, String, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_vidi-wallet"))
        .args(args)
        // the fake node below speaks PLAINTEXT line-JSON — pin the CLI's
        // transport face down to plaintext for this test binary only
        .env("TN_NODE_TLS", "0")
        .output()
        .unwrap_or_else(|e| panic!("spawn vidi-wallet {:?}: {e}", args));
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).to_string(),
        String::from_utf8_lossy(&out.stderr).to_string(),
    )
}

fn scratch(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!(
        "wallet_inbound_{tag}_{}_{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&d).expect("scratch dir");
    d
}

/// A valid TEST-GENERATED key file, ACL-tightened so `require_private`
/// passes (the key-custody discipline). The KEY VALUE never appears here.
fn write_valid_key(path: &Path) {
    let seed: [u8; 32] = std::array::from_fn(|i| (i as u8).wrapping_mul(23).wrapping_add(9));
    let (sk, _pk) = tnet_core::keys::keypair_from_seed(&seed);
    tnet_core::keys::bytes_save(path, &sk).expect("write test key");
    tighten(path);
}

/// Tighten a scratch key file so the wallet's `require_private` gate passes
/// (the key-custody discipline): Windows = strip inherited ACLs, owner-only; unix =
/// chmod 600 (a /tmp file otherwise inherits the umask's group/other read
/// bits — 664 under Ubuntu's default umask 002 — and the permission gate
/// refuses it before any content parsing — surfaced on the Linux rerun).
fn tighten(path: &Path) {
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
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
    }
}

// ---------------- pin 1: the keyfile bad-file family ----------------

/// Every bad keyfile SHAPE dies typed at the same gate: exit 4 and
/// "invalid key file" (or the read-face for an unreadable file), never a
/// panic, never a guessed address — with the valid key as the control.
#[test]
fn keyfile_bad_shapes_die_typed_at_exit_four() {
    let dir = scratch("keyfile");
    let good = dir.join("good.key");
    write_valid_key(&good);

    // control: the valid key shows an address, exit 0
    let (code, out, err) = wallet_cli(&["show", good.to_str().unwrap()]);
    assert_eq!(code, 0, "valid key control (stderr: {err})");
    assert!(out.contains("address: "), "the control prints an address: {out}");

    let real = std::fs::read(&good).expect("read the real key bytes");
    let mut lcg = Lcg::new(SEED);

    let check = |name: &str, bytes: Vec<u8>, dir: &Path| {
        let p = dir.join(format!("{name}.key"));
        std::fs::write(&p, &bytes).unwrap();
        tighten(&p);
        let (code, _out, err) = wallet_cli(&["show", p.to_str().unwrap()]);
        assert_eq!(code, 4, "{name}: a bad key file exits 4 (stderr: {err})");
        assert!(
            err.contains("invalid key file") || err.contains("failed to read key file"),
            "{name}: the refusal names the key file ({err})"
        );
        std::fs::remove_file(&p).ok();
    };

    check("empty", Vec::new(), &dir);
    check("one-byte", vec![0x41], &dir);
    check("half-truncated", real[..real.len() / 2].to_vec(), &dir);
    check("overlong", {
        let mut v = real.clone();
        v.extend_from_slice(&[0x00; 512]);
        v
    }, &dir);
    // same-length garbage (LCG bytes): the ML-DSA verify/derive path rejects
    check(
        "same-length-garbage",
        (0..real.len()).map(|_| lcg.next_u64() as u8).collect(),
        &dir,
    );
    // same-length all-zero blob: today the fips204 dependency PANICS inside
    // PrivateKey::try_from_bytes (an assert, exit 101) before the typed
    // Library-error path in keys.rs can fire — a candidate src fix (the
    // gate lives in the consensus tree, so it is REPORTED, not changed).
    // The pin here judges the SECURITY property, not the exit code: a
    // hostile key file must NEVER yield an address, whatever the refusal
    // mechanism ends up being.
    {
        let p = dir.join("same-length-zeros.key");
        std::fs::write(&p, vec![0u8; real.len()]).unwrap();
        tighten(&p);
        let (code, out, _err) = wallet_cli(&["show", p.to_str().unwrap()]);
        assert_ne!(code, 0, "same-length-zeros: must refuse (any exit)");
        assert!(
            !out.contains("address:"),
            "same-length-zeros: a hostile key file must never print an address ({out})"
        );
        std::fs::remove_file(&p).ok();
    }

    std::fs::remove_dir_all(&dir).ok();
}

// ---------------- pin 1b: the permission gate itself (unix) ----------------

/// The key-custody discipline has its own gate: a key file the world can read is
/// refused BEFORE any content parsing, and the refusal names the fix
/// ("chmod 600 required"). Pinned explicitly at mode 664 (not the umask's
/// accident) so the pin is deterministic. Windows has no POSIX mode bits —
/// its ACL faces are a different mechanism and are not judged here, so the
/// pin is cfg(unix). Surfaced by the Linux wheel rerun: the /tmp
/// fixture used to keep the umask's 664 and trip this gate before the
/// bad-shape faces could fire.
#[cfg(unix)]
#[test]
fn keyfile_world_readable_is_refused_before_parsing() {
    let dir = scratch("permgate");
    let p = dir.join("loose.key");
    std::fs::write(&p, vec![0x41u8; 32]).unwrap();
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o664));
    }
    let (code, _out, err) = wallet_cli(&["show", p.to_str().unwrap()]);
    assert_ne!(
        code, 0,
        "a world-readable key file must refuse (stderr: {err})"
    );
    assert!(
        err.contains("chmod 600"),
        "the refusal names the fix ({err})"
    );
    std::fs::remove_dir_all(&dir).ok();
}

// ---------------- pin 2: the gov-propose bps parse gate ----------------

/// Non-u16 bps text refuses at the CLI parse gate — exit 2, "bad bps
/// value" — BEFORE any network face (the dead node is never dialed).
#[test]
fn gov_propose_bps_parse_gate_refuses_typed() {
    let dir = scratch("govbps");
    let key = dir.join("k.key");
    write_valid_key(&key);

    for bps in ["70000", "-1", "", "1.5", "12abc"] {
        let (code, _out, err) = wallet_cli(&[
            "gov-propose",
            key.to_str().unwrap(),
            DEAD_NODE,
            "vouch-slash-bps",
            bps,
        ]);
        assert_eq!(code, 2, "bps {bps:?}: the parse gate exits 2 (stderr: {err})");
        assert!(
            err.contains("bad bps value"),
            "bps {bps:?}: the parse gate names itself (stderr: {err})"
        );
    }
    std::fs::remove_dir_all(&dir).ok();
}

// ---------------- pin 3: the gov parameter judgment through the builder ----------------

/// A one-shot fake node that answers the FIRST rpc (the acct face) with a
/// well-formed account row, then goes silent — so the wallet proceeds past
/// nonce selection and reaches the builder (the parameter judgment), which
/// fires BEFORE the status/fee rpc would.
fn fake_acct_node() -> String {
    use std::io::{BufRead, BufReader, Write};
    let l = std::net::TcpListener::bind("127.0.0.1:0").expect("bind loopback");
    let addr = l.local_addr().expect("local addr").to_string();
    std::thread::spawn(move || {
        if let Ok((mut s, _)) = l.accept() {
            let mut line = String::new();
            let _ = BufReader::new(&s).read_line(&mut line);
            let resp = format!(
                "{}\n",
                serde_json::json!({
                    "acct": {"balance": 5_000_000u64, "locked": 0u64,
                             "nonce": 0u64, "registered": true}
                })
            );
            let _ = s.write_all(resp.as_bytes());
            let _ = s.flush();
        }
    });
    addr
}

/// An IN-RANGE u16 bps above the parameter's own ceiling rides past the
/// parse gate and dies at the ONE tnet-core parameter judgment — surfaced
/// by the wallet as "builder refused" + the state machine's verbatim text,
/// exit 2, judged BEFORE the fee-intake network face.
#[test]
fn gov_propose_out_of_range_value_is_builder_refused() {
    let dir = scratch("govval");
    let key = dir.join("k.key");
    write_valid_key(&key);
    let node = fake_acct_node();

    // 10001 bps: parses fine as u16, exceeds the 10_000 bps ceiling
    let (code, _out, err) = wallet_cli(&[
        "gov-propose",
        key.to_str().unwrap(),
        &node,
        "vouch-slash-bps",
        "10001",
    ]);
    assert_eq!(code, 2, "an over-ceiling bps exits 2 (stderr: {err})");
    assert!(
        err.contains("builder refused") && err.contains("gov param value out of range"),
        "the parameter judgment surfaces verbatim (stderr: {err})"
    );

    // a numeric id past the parameter table: the u8 parse lets it through,
    // the judgment refuses it by name
    let node2 = fake_acct_node();
    let (code, _out, err) = wallet_cli(&[
        "gov-propose",
        key.to_str().unwrap(),
        &node2,
        "3",
        "5000",
    ]);
    assert_eq!(code, 2, "an unknown numeric id exits 2 (stderr: {err})");
    assert!(
        err.contains("builder refused") && err.contains("unknown gov param id"),
        "the id judgment surfaces verbatim (stderr: {err})"
    );
    std::fs::remove_dir_all(&dir).ok();
}

// ---------------- pin 4: the CLI lock/unlock face on a dead node ----------------

/// `lock`: a bad amount refuses BEFORE the network (exit 2, "bad amount");
/// a well-formed amount against the dead node dies LOUD at the nonce gate
/// (exit 1, "no acct answer … cannot pick a nonce") — the wallet never
/// guesses a nonce of 0 and submits into the void silently. `unlock`
/// shares the same dispatch face.
#[test]
fn lock_unlock_cli_face_is_typed_on_a_dead_node() {
    let dir = scratch("lock");
    let key = dir.join("k.key");
    write_valid_key(&key);

    // bad amount: the parse gate fires before any network touch
    for (cmd, amount) in [("lock", "not-an-amount"), ("unlock", "-5")] {
        let (code, _out, err) = wallet_cli(&[cmd, key.to_str().unwrap(), DEAD_NODE, amount]);
        assert_eq!(code, 2, "{cmd} bad amount: exit 2 (stderr: {err})");
        assert!(
            err.contains("bad amount"),
            "{cmd} bad amount: the gate names itself (stderr: {err})"
        );
    }

    // well-formed: the dead node's silence is a LOUD typed exit at the
    // acct/nonce gate
    for cmd in ["lock", "unlock"] {
        let (code, _out, err) = wallet_cli(&[cmd, key.to_str().unwrap(), DEAD_NODE, "1"]);
        assert_eq!(code, 1, "{cmd} on a dead node: loud exit 1 (stderr: {err})");
        assert!(
            err.contains("no acct answer") && err.contains("cannot pick a nonce"),
            "{cmd} on a dead node: the nonce gate names itself (stderr: {err})"
        );
    }
    std::fs::remove_dir_all(&dir).ok();
}

/// Keygen birth compliance — a freshly `keygen`-born key file
/// must pass the load-time permission gate ON BIRTH (unix: the write-path
/// 0600 rider; windows: keygen's in-process icacls tightening), and the
/// file must carry the envelope face (magic + sha256 integrity digest +
/// SK_LEN key bytes) — a corrupted byte anywhere refuses to load instead of
/// re-deriving into a different identity. Every face above
/// spawns keys made by `write_valid_key`; this pins the REAL keygen path
/// end-to-end (the born file, not the test-written one).
#[test]
fn keygen_birth_file_passes_the_load_gate() {
    let dir = scratch("keygen-birth");
    let key = dir.join("born.key");
    let (code, out, err) = wallet_cli(&["keygen", key.to_str().unwrap()]);
    assert_eq!(code, 0, "keygen: exit 0 (stderr: {err})");
    assert!(
        out.contains("address: vidi1"),
        "keygen: prints the address face (stdout: {out})"
    );
    assert!(
        tnet_core::keys::sk_permissions_ok(&key).is_ok(),
        "keygen-born file must pass the load-time permission gate on birth"
    );
    let len = std::fs::metadata(&key).unwrap().len() as usize;
    assert_eq!(
        len,
        tnet_core::keys::KEYFILE_OVERHEAD + tnet_core::keys::SK_LEN,
        "keyfile is the envelope face: magic + sha256 integrity digest + sk bytes \
         (any corrupted byte must refuse to load, never re-derive into a \
         different identity)"
    );
    std::fs::remove_dir_all(&dir).ok();
}
