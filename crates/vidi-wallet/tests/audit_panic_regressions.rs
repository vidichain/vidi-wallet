//! Audit regressions — vidi-wallet (application-layer panic/DoS).
//!
//! UPDATE: the shared-core and wallet fixes have landed, so the audit's
//! panic pins are FLIPPED:
//! - `addr_valid` and `hex_to_bytes` (tnet-core tx.rs) are
//!   hardened — multibyte input is a typed Err, never a panic (ASCII
//!   precheck + per-byte validation). The pins below now assert the
//!   fail-closed behavior on the wallet's real call shapes.
//! - `parse_amount` is exact integer arithmetic now (pinned in-bin by
//!   `amounts_parse_exactly_to_atoms_and_reject_float_syntax`); this file
//!   keeps the proof of WHY float parsing is banned.
//!
//! Audit-only file: no src/ changes, no key material touched.

use tnet_core::keys::ADDR_LEN;
use tnet_core::tx::{addr_valid, hex_to_bytes};

/// The local-argument face (now flipped from panic to typed Err):
/// `vidi-wallet send <key> <node>
/// vidi1\u{4E2D}\u{4E2D}… 1` reaches the handler's clean `bad recipient` path — the
/// 71-byte multibyte face is a typed Err inside addr_valid, never a panic.
#[test]
fn send_recipient_multibyte_is_typed_err() {
    // exactly ADDR_LEN (71) bytes: the old byte-slice panic shape
    let to = format!("vidi1{}", "中".repeat(22));
    assert_eq!(to.len(), ADDR_LEN);
    let err = addr_valid(&to).expect_err("multibyte recipient must be a typed Err");
    assert!(!err.is_empty(), "{err}");
    // wrong-length multibyte keeps its format Err (unchanged behavior)
    assert!(addr_valid("vidi1中").is_err());
}

/// The node-controlled-input face (now flipped from panic to typed Err):
/// `pool_pending` decodes each
/// `pool.txs` face with hex_to_bytes; a hostile/compromised node response
/// with multibyte hex degrades through the `.ok()?` path — a typed Err the
/// CLI can handle, never a panic.
#[test]
fn pool_face_multibyte_hex_is_typed_err() {
    assert!(hex_to_bytes("中中").is_err(), "even-BYTE multibyte: the old panic shape");
    assert!(hex_to_bytes("中").is_err());
}

/// Control (unchanged): ascii garbage on the pool face stays a clean Err
/// (the `.ok()?` degradation path works as designed for non-panicking inputs).
#[test]
fn pool_face_ascii_garbage_is_clean_err() {
    assert!(hex_to_bytes("zzzz").is_err());
    assert!(hex_to_bytes("abc").is_err()); // odd length
}

/// FIXED: `parse_amount` is now exact integer arithmetic (the
/// exact-atom contract is pinned in-bin by
/// `amounts_parse_exactly_to_atoms_and_reject_float_syntax`). This test
/// keeps the WHY on record: the old f64 expression provably miscounts real
/// money — 2.01 landed one nano short, 1e30 saturated to u64::MAX — so any
/// regression back to float parsing is a silent-misaccounting bug by
/// construction.
#[test]
fn the_f64_amount_expression_is_proven_wrong_hence_banned() {
    let v: f64 = "2.01".parse().expect("parse");
    assert_eq!(
        (v * 1e9) as u64,
        2_009_999_999,
        "the f64 path truncates real money (the bug parse_amount had)"
    );
    let big: f64 = "1e30".parse().expect("parse");
    assert_eq!(
        (big * 1e9) as u64,
        u64::MAX,
        "the f64 path saturates absurd input (the bug parse_amount had)"
    );
}
