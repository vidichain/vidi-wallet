//! Post-fix amount pins — vidi-wallet: the fuzz finding "parse_amount
//! saturates big numbers into u64::MAX", pinned POST-FIX (the
//! exact-integer parse landed in `src/main.rs`; `1e30` is now a
//! typed Err, never a saturation).
//!
//! Reachability: wallet has no lib.rs — `parse_amount` is bin-private, so
//! this file follows the audit-file convention for bin-private code:
//!
//! 1. a line-faithful MIRROR of `src/main.rs::parse_amount` asserting the
//!    fixed semantics exactly (mirror drift is a footgun: the header of
//!    the mirror names the sync duty);
//! 2. END-TO-END probes through the bin's PUBLIC entry (the CLI itself,
//!    `CARGO_BIN_EXE_vidi-wallet`): a bad amount must exit 2 with
//!    `bad amount` on stderr BEFORE any node contact; an exact large
//!    amount must pass the amount gate and die only at the (dead) node —
//!    exit 1, `no acct answer from node`. These are the real-behavior
//!    pins; the mirror is the fine-grained atom-exactness pin.
//!
//! Fix-only file: synthetic keys only, dead node `127.0.0.1:1` (connection
// refused instantly — no network traffic beyond localhost).

use std::path::PathBuf;
use std::process::Command;

const DEAD_NODE: &str = "127.0.0.1:1";

// ---------------------------------------------------------------------------
// 1. Mirror of src/main.rs::parse_amount (bin-private; SYNC DUTY: any edit
//    to the real function must be mirrored here in the same commit)
// ---------------------------------------------------------------------------

/// Mirror of `src/main.rs::parse_amount` (the exact-integer parse).
/// Keep byte-faithful to the real body.
fn parse_amount_mirror(s: &str) -> Result<u64, String> {
    const ATOMS_PER_UNIT: u64 = 1_000_000_000;
    let bad = || format!("not a valid amount (decimal units, at most 9 fractional digits): {s}");
    let (int_part, frac_part) = match s.split_once('.') {
        Some((i, f)) => (i, f),
        None => (s, ""),
    };
    if int_part.is_empty() && frac_part.is_empty() {
        return Err(bad());
    }
    if !int_part.bytes().all(|b| b.is_ascii_digit())
        || !frac_part.bytes().all(|b| b.is_ascii_digit())
    {
        return Err(bad());
    }
    if frac_part.len() > 9 {
        return Err(format!(
            "amount has more than 9 fractional digits (finer than one atom, refusing to round): {s}"
        ));
    }
    let units: u64 = if int_part.is_empty() {
        0
    } else {
        int_part
            .parse()
            .map_err(|_| format!("amount exceeds the u64 atom supply: {s}"))?
    };
    let atoms = units
        .checked_mul(ATOMS_PER_UNIT)
        .ok_or_else(|| format!("amount exceeds the u64 atom supply: {s}"))?;
    let mut frac_atoms: u64 = if frac_part.is_empty() {
        0
    } else {
        frac_part
            .parse()
            .map_err(|_| format!("amount exceeds the u64 atom supply: {s}"))?
    };
    // scale the fraction to atoms by exact decimal padding (at most 9
    // digits, so this stays far inside u64)
    for _ in frac_part.len()..9 {
        frac_atoms *= 10;
    }
    atoms
        .checked_add(frac_atoms)
        .ok_or_else(|| format!("amount exceeds the u64 atom supply: {s}"))
}

/// POST-FIX behavior pin (mirror face): exponent/float/saturation syntax is
/// a typed Err — `1e30` used to saturate to u64::MAX and the CLI sent it
/// without complaint — and every accepted amount is EXACT to the atom.
#[test]
fn pin_parse_amount_post_fix_semantics_mirror() {
    // the exact saturation-trigger faces from the fuzz corpus, now refused
    for bad in ["1e30", "1E30", "NaN", "inf", "-inf", "+1", "-1", "1_000", "1e-3"] {
        assert!(parse_amount_mirror(bad).is_err(), "{bad} must be a typed Err");
    }
    // beyond the u64 atom supply: refused, never saturated
    assert!(parse_amount_mirror("99999999999999999999").is_err());
    assert!(parse_amount_mirror("18446744074").is_err(), "one unit past the supply");
    // finer than one atom: refused, never rounded
    assert!(parse_amount_mirror("0.0000000001").is_err());
    assert!(parse_amount_mirror("1.9999999999").is_err());
    assert!(parse_amount_mirror("").is_err());

    // exact atoms: the OLD f64 path's two famous wrong answers
    assert_eq!(parse_amount_mirror("2.01").unwrap(), 2_010_000_000, "no nano-short truncation");
    assert_eq!(parse_amount_mirror("0.000000001").unwrap(), 1, "the smallest atom");
    assert_eq!(parse_amount_mirror(".5").unwrap(), 500_000_000);
    assert_eq!(parse_amount_mirror("12.5").unwrap(), 12_500_000_000);
    assert_eq!(parse_amount_mirror("34028236.999999999").unwrap(), 34_028_236_999_999_999);
    // the MAXIMAL legal amount: exactly u64::MAX atoms (18,446,744,073
    // units + 709,551,615 atoms) — the boundary the old saturation masqueraded at
    assert_eq!(parse_amount_mirror("18446744073.709551615").unwrap(), u64::MAX);
}

// ---------------------------------------------------------------------------
// 2. End-to-end CLI probes (the real pub entry of the bin-private fn)
// ---------------------------------------------------------------------------

struct ProbeKey {
    _dir: PathBuf,
    key: PathBuf,
    recipient: String,
}

/// A fresh temp workspace with a valid key file (synthetic seed, ACL
/// tightened exactly like `cmd_keygen` so `require_private` passes) and a
/// valid recipient address.
fn probe_key(test: &str) -> ProbeKey {
    let dir = std::env::temp_dir().join(format!("vidi-wallet-pins-{}-{test}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let s: [u8; 32] = std::array::from_fn(|i| i as u8);
    let (sk, _pk) = tnet_core::keys::keypair_from_seed(&s);
    let key = dir.join("probe.key");
    tnet_core::keys::bytes_save(&key, &sk).expect("write key file");
    #[cfg(windows)]
    {
        let _ = Command::new("icacls")
            .arg(&key)
            .args([
                "/inheritance:r",
                "/grant:r",
                &format!("{}:F", std::env::var("USERNAME").unwrap_or_default()),
            ])
            .output();
    }
    let rs: [u8; 32] = std::array::from_fn(|i| (i as u8).wrapping_add(200));
    let (_rsk, rpk) = tnet_core::keys::keypair_from_seed(&rs);
    ProbeKey {
        recipient: tnet_core::keys::addr_of_pk(&rpk),
        key,
        _dir: dir,
    }
}

impl Drop for ProbeKey {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self._dir);
    }
}

fn run_wallet(key: &std::path::Path, recipient: &str, amount: &str) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_vidi-wallet"))
        .args(["send", key.to_str().expect("utf-8 path"), DEAD_NODE, recipient, amount])
        .output()
        .expect("spawn vidi-wallet")
}

/// The real CLI face refuses the saturation triggers with exit 2
/// and `bad amount` on stderr, BEFORE any node contact.
#[test]
fn pin_cli_rejects_saturation_amounts_with_exit_2() {
    let p = probe_key("reject");
    for amount in ["1e30", "1E30", "NaN", "inf"] {
        let out = run_wallet(&p.key, &p.recipient, amount);
        assert_eq!(
            out.status.code(),
            Some(2),
            "`send … {amount}` must exit 2 (got {:?}); stderr: {}",
            out.status.code(),
            String::from_utf8_lossy(&out.stderr)
        );
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(err.contains("bad amount"), "`{amount}` must say `bad amount`: {err}");
    }
}

/// The real CLI face ACCEPTS an exact large amount: `34028236.999999999`
/// passes the amount gate (and the recipient gate) and dies only at the
/// dead node — exit 1 with `no acct answer from node`. (Old behavior: the
/// f64 path would have mangled the amount or saturated; it never got to
/// prove acceptance this precisely.)
#[test]
fn pin_cli_accepts_exact_large_amount_past_the_amount_gate() {
    let p = probe_key("accept");
    let out = run_wallet(&p.key, &p.recipient, "34028236.999999999");
    let err = String::from_utf8_lossy(&out.stderr);
    assert_eq!(
        out.status.code(),
        Some(1),
        "exact large amount must pass the amount gate and fail only at the dead node; stderr: {err}"
    );
    assert!(
        err.contains("no acct answer from node"),
        "the failure must be the node contact, not the amount gate: {err}"
    );
    assert!(!err.contains("bad amount"), "the amount must not be called bad: {err}");
}
