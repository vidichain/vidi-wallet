//! Key-custody pins — vidi-wallet.
//!
//! Two faces the CLI itself owns, probed end-to-end through the binary
//! (`CARGO_BIN_EXE_vidi-wallet`):
//!   1. `keygen` draws its seed from the OS CSPRNG (the swap away
//!      from the clock/pid/exe-path hash) — two consecutive keygens must
//!      yield different addresses, and each freshly minted key must pass
//!      the load-time permission gate (birth-tightened file).
//!   2. A key file readable beyond its owner is refused LOUDLY at load
//!      (exit 4, "SECURITY" on stderr) and the SAME file loads again once
//!      the permissions are tightened — the gate is permission-driven,
//!      not content-driven.
//!
//! Fix-only file: synthetic keys only, no node, no network.

use std::path::{Path, PathBuf};
use std::process::Command;
use tnet_core::keys;

static SEQ: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

fn temp_dir(label: &str) -> PathBuf {
    let n = SEQ.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let d = std::env::temp_dir().join(format!(
        "keycustody-{}-{}-{label}",
        std::process::id(),
        n
    ));
    std::fs::create_dir_all(&d).expect("keycustody: temp dir");
    d
}

fn wallet_cli(args: &[&str]) -> (i32, String, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_vidi-wallet"))
        .args(args)
        .output()
        .expect("keycustody: spawn vidi-wallet");
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

/// Birth-tighten a key file exactly like `cmd_keygen` does (icacls on
/// Windows; `bytes_save` 0600 on Unix). The Windows arm additionally
/// removes an explicit Everyone grant by name — `/inheritance:r` strips
/// only INHERITED ACEs and `/grant:r` replaces only the named trustee's
/// rights, so an explicit Everyone allow (what widen_beyond_owner adds)
/// survives both and must be /remove:g'ed for the re-tighten face.
/// Like the production path, this helper now FAILS LOUDLY when
/// the ACL tooling does not do its job — a fixture that silently kept a wide
/// ACL would make the custody pins lie.
#[cfg(windows)]
fn tighten_like_keygen(path: &Path) {
    let user = std::env::var("USERNAME").expect("keycustody: USERNAME unset");
    assert!(!user.trim().is_empty(), "keycustody: USERNAME empty");
    let _ = Command::new("icacls")
        .arg(path)
        .args(["/remove:g", "*S-1-1-0"])
        .output();
    let st = Command::new("icacls")
        .arg(path)
        .args(["/inheritance:r", "/grant:r", &format!("{user}:F")])
        .status()
        .expect("keycustody: spawn icacls");
    assert!(st.success(), "keycustody: icacls tighten failed (exit {:?})", st.code());
}

#[cfg(unix)]
fn tighten_like_keygen(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))
        .expect("keycustody: chmod 600");
}

/// Make the file readable beyond its owner: Everyone on Windows (the
/// locale-independent SID form), 0644 on Unix.
#[cfg(windows)]
fn widen_beyond_owner(path: &Path) {
    let _ = Command::new("icacls")
        .arg(path)
        .args(["/grant", "*S-1-1-0:F"])
        .output();
}

#[cfg(unix)]
fn widen_beyond_owner(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o644))
        .expect("keycustody: chmod 644");
}

/// Pin 1: keygen is CSPRNG-seeded (two keygens differ) and every fresh
/// key passes the load gate at birth.
#[test]
fn keygen_is_nondeterministic_and_birth_tight() {
    let dir = temp_dir("keygen");
    let k1 = dir.join("k1.key");
    let k2 = dir.join("k2.key");
    let (c1, out1, err1) = wallet_cli(&["keygen", k1.to_str().expect("path")]);
    assert_eq!(c1, 0, "keygen 1 must succeed (stderr: {err1})");
    let (c2, out2, err2) = wallet_cli(&["keygen", k2.to_str().expect("path")]);
    assert_eq!(c2, 0, "keygen 2 must succeed (stderr: {err2})");
    let addr_of = |out: &str| -> String {
        out.lines()
            .find(|l| l.starts_with("address: "))
            .unwrap_or_else(|| panic!("keygen printed no address (stdout: {out})"))
            .to_string()
    };
    let a1 = addr_of(&out1);
    let a2 = addr_of(&out2);
    assert_ne!(a1, a2, "two CSPRNG keygens must never collide");
    // birth-tight: both fresh keys load cleanly (permission gate passes)
    for k in [&k1, &k2] {
        let (c, _o, err) = wallet_cli(&["show", k.to_str().expect("path")]);
        assert_eq!(c, 0, "fresh key {} must pass the load gate (stderr: {err})", k.display());
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// Pin 2: an over-permissive key file is refused loudly (exit 4 +
/// SECURITY), and the same file loads again after re-tightening — the
/// gate follows the file mode, not the content.
#[test]
fn over_permissive_key_file_is_refused_then_loads_when_tightened() {
    let dir = temp_dir("gate");
    let k = dir.join("gate.key");
    // a real (synthetic-seed) key so the only variable is the permission
    let (sk, _pk) = keys::keypair_from_seed(&[0x34u8; 32]);
    keys::bytes_save(&k, &sk).expect("keycustody: write key file");
    tighten_like_keygen(&k);
    let kp = k.to_str().expect("path").to_string();

    // positive control: tight file loads
    let (c, _o, err) = wallet_cli(&["show", &kp]);
    assert_eq!(c, 0, "tight key must load (stderr: {err})");

    // widen beyond the owner -> refused loudly, exit 4, SECURITY line
    widen_beyond_owner(&k);
    let (c, _o, err) = wallet_cli(&["show", &kp]);
    assert_eq!(c, 4, "over-permissive key must be refused with exit 4 (stderr: {err})");
    assert!(err.contains("SECURITY"), "refusal must name SECURITY (stderr: {err})");

    // re-tighten -> the same bytes load again (permission-driven gate)
    tighten_like_keygen(&k);
    let (c, _o, err) = wallet_cli(&["show", &kp]);
    assert_eq!(c, 0, "re-tightened key must load again (stderr: {err})");

    let _ = std::fs::remove_dir_all(&dir);
}
