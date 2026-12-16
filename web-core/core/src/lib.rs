// Copyright 2026 The VIDI Project Authors
// SPDX-License-Identifier: Apache-2.0
// Licensed under the Apache License, Version 2.0 — see the LICENSE file
// shipped alongside this crate.
//! Browser-side VIDI transaction signer (wasm). OFFLINE by construction:
//! no network calls, no storage — the seed lives in the page's memory for
//! as long as the tab holds it, and every signed transaction is returned
//! as standalone wire hex the user submits themselves (via a node operator,
//! the CLI, or any RPC channel they control). The judgment faces are the
//! CLI's own: display-address parsing, exact-atom amounts, the HTLC
//! timeout window, and the two-pass fee ordering (draft at fee 0, priced
//! from the status face, signed only after the fee enters the preimage).

use serde_json::Value;
use sha2::{Digest, Sha256};
use wasm_bindgen::prelude::*;

fn err<T>(msg: impl AsRef<str>) -> Result<T, JsValue> {
    Err(JsValue::from_str(msg.as_ref()))
}

fn seed_bytes(seed_hex: &str) -> Result<[u8; 32], JsValue> {
    let b = tnet_core::tx::hex_to_bytes(seed_hex.trim())
        .map_err(|e| JsValue::from_str(&format!("seed: not valid hex: {e}")))?;
    let a: [u8; 32] = b
        .try_into()
        .map_err(|_| JsValue::from_str("seed: expected 64 hex characters (32 bytes)"))?;
    Ok(a)
}

/// sha256 of the escrow secret — the commitment the seller needs. sha256
/// runs over the RAW secret bytes, so the input is the 64-hex encoding of
/// those bytes (the demo shows a live example of the whole flow).
#[wasm_bindgen]
pub fn htlc_hash(secret_hex: &str) -> Result<String, JsValue> {
    let b = tnet_core::tx::hex_to_bytes(secret_hex.trim())
        .map_err(|e| JsValue::from_str(&format!("secret: not valid hex: {e}")))?;
    let h = Sha256::digest(&b);
    Ok(tnet_core::tx::hex(&h))
}

/// Derive the identity from a seed: display address + FULL ML-DSA-87
/// public key hex (2592 bytes — the raw pk, not the 33-byte address).
#[wasm_bindgen]
pub fn derive(seed_hex: &str) -> Result<String, JsValue> {
    let (_sk, pk) = tnet_core::keys::keypair_from_seed(&seed_bytes(seed_hex)?);
    let from = tnet_core::v03::addr_bytes_of_pk(&pk);
    Ok(serde_json::json!({
        "address": tnet_core::v03::addr_str(&from),
        "pk_hex": tnet_core::tx::hex(&pk),
    })
    .to_string())
}

/// Parse a `vidi1…` display address — the exact CLI face (prefix strip,
/// 66-hex body, version byte 0x01).
fn parse_addr33(s: &str) -> Result<[u8; 33], JsValue> {
    let body = s
        .trim()
        .strip_prefix("vidi1")
        .ok_or_else(|| JsValue::from_str("address must start with \"vidi1\""))?;
    let b = tnet_core::tx::hex_to_bytes(body)
        .map_err(|e| JsValue::from_str(&format!("address: not valid hex: {e}")))?;
    let a: [u8; 33] = b.try_into().map_err(|_| {
        JsValue::from_str(format!("address body must be {} bytes", tnet_core::v03::ADDR_LEN).as_str())
    })?;
    if a[0] != 0x01 {
        return err(format!("address version byte must be 0x01, got {:#04x}", a[0]));
    }
    Ok(a)
}

fn parse_hash32(s: &str, what: &str) -> Result<[u8; 32], JsValue> {
    let b = tnet_core::tx::hex_to_bytes(s.trim())
        .map_err(|e| JsValue::from_str(&format!("{what}: not valid hex: {e}")))?;
    b.try_into()
        .map_err(|_| JsValue::from_str(format!("{what}: expected 64 hex characters", ).as_str()))
}

/// tVIDI -> exact atoms, integer arithmetic only (the CLI's hardened face).
fn parse_amount(s: &str) -> Result<u64, JsValue> {
    let t = s.trim();
    let Some((_unit, frac)) = t.split_once('.') else {
        return t
            .parse::<u64>()
            .map_err(|_| JsValue::from_str(format!("bad amount: {t}").as_str()))
            .and_then(|n| {
                n.checked_mul(1_000_000_000)
                    .ok_or_else(|| JsValue::from_str("amount overflow"))
            });
    };
    if frac.len() > 9 {
        return err("bad amount: more than 9 fractional digits");
    }
    let unit: u64 = t[..t.len() - frac.len() - 1]
        .parse()
        .map_err(|_| JsValue::from_str(format!("bad amount: {t}").as_str()))?;
    let mut frac9 = frac.to_string();
    while frac9.len() < 9 {
        frac9.push('0');
    }
    let f: u64 = frac9
        .parse()
        .map_err(|_| JsValue::from_str(format!("bad amount: {t}").as_str()))?;
    unit.checked_mul(1_000_000_000)
        .and_then(|u| u.checked_add(f))
        .ok_or_else(|| JsValue::from_str("amount overflow"))
}

/// The node's create-timeout window, verbatim ((tip+10, tip+43200]).
/// Offline the caller supplies the tip (from their node's tip face).
#[wasm_bindgen]
pub fn check_timeout(timeout: u64, tip: u64) -> Result<bool, JsValue> {
    let lo = tip
        .checked_add(tnet_core::v03::HTLC_MIN_TIMEOUT_MARGIN)
        .ok_or_else(|| JsValue::from_str("timeout window overflow"))?;
    let hi = tip
        .checked_add(tnet_core::v03::HTLC_MAX_TIMEOUT)
        .ok_or_else(|| JsValue::from_str("timeout window overflow"))?;
    Ok(timeout > lo && timeout <= hi)
}

#[derive(Clone, Copy, PartialEq)]
enum Op {
    Send,
    HtlcCreate,
    HtlcClaim,
    HtlcRefund,
}

fn op_of(op: &str) -> Result<Op, JsValue> {
    match op.trim() {
        "send" => Ok(Op::Send),
        "htlc-create" => Ok(Op::HtlcCreate),
        "htlc-claim" => Ok(Op::HtlcClaim),
        "htlc-refund" => Ok(Op::HtlcRefund),
        _ => err("op must be one of: send | htlc-create | htlc-claim | htlc-refund"),
    }
}

/// Build one transaction body. `fee` is the caller-priced value (two-pass:
/// build a draft at 0, price it, rebuild here and sign).
fn build_tx(
    op: Op,
    seed_hex: &str,
    nonce: u64,
    fee: u64,
    to: &str,
    amount: &str,
    hash_hex: &str,
    secret_hex: &str,
    timeout: u64,
    include_pk: bool,
) -> Result<tnet_core::v03::TxV03, JsValue> {
    let (sk, pk) = tnet_core::keys::keypair_from_seed(&seed_bytes(seed_hex)?);
    let from = tnet_core::v03::addr_bytes_of_pk(&pk);
    let zero33 = [0u8; 33];
    let (kind, to33, atoms, htlc) = match op {
        Op::Send => {
            let atoms = parse_amount(amount)?;
            if atoms == 0 {
                return err("amount must be positive");
            }
            let to33 = parse_addr33(to)?;
            (tnet_core::v03::TX_KIND_SEND, to33, atoms, None)
        }
        Op::HtlcCreate => {
            let atoms = parse_amount(amount)?;
            if atoms == 0 {
                return err("amount must be positive");
            }
            let to33 = parse_addr33(to)?;
            let hash = parse_hash32(hash_hex, "hash")?;
            if hash == [0u8; 32] {
                return err("htlc hash must be nonzero");
            }
            (
                tnet_core::v03::TX_KIND_HTLC_CREATE,
                to33,
                atoms,
                Some(tnet_core::v03::HtlcFields {
                    hash,
                    secret: [0u8; 32],
                    timeout,
                }),
            )
        }
        Op::HtlcClaim => {
            let hash = parse_hash32(hash_hex, "hash")?;
            let secret = parse_hash32(secret_hex, "secret")?;
            (
                tnet_core::v03::TX_KIND_HTLC_CLAIM,
                zero33,
                0,
                Some(tnet_core::v03::HtlcFields {
                    hash,
                    secret,
                    timeout: 0,
                }),
            )
        }
        Op::HtlcRefund => {
            let hash = parse_hash32(hash_hex, "hash")?;
            (
                tnet_core::v03::TX_KIND_HTLC_REFUND,
                zero33,
                0,
                Some(tnet_core::v03::HtlcFields {
                    hash,
                    secret: [0u8; 32],
                    timeout: 0,
                }),
            )
        }
    };
    let _ = sk; // signing happens in sign_tx; the builder stays pure
    Ok(tnet_core::v03::TxV03 {
        htlc,
        kind,
        from,
        nonce,
        fee,
        to: to33,
        amount: atoms,
        ops: Vec::new(),
        gov: None,
        first_pk: if include_pk { Some(pk.clone()) } else { None },
        sig: Vec::new(),
    })
}

/// The tx-argument object every face takes:
/// `{op, seed_hex, nonce, to, amount, hash_hex, secret_hex, timeout, include_pk}`
/// (op: send | htlc-create | htlc-claim | htlc-refund).
fn tx_args(v: &Value) -> Result<(Op, String, u64, String, String, String, String, u64, bool), JsValue> {
    let op = op_of(
        v.get("op").and_then(Value::as_str).ok_or_else(|| JsValue::from_str("op: expected a string"))?,
    )?;
    let seed = v
        .get("seed_hex")
        .and_then(Value::as_str)
        .ok_or_else(|| JsValue::from_str("seed_hex: expected a string"))?
        .to_string();
    let nonce = v
        .get("nonce")
        .and_then(Value::as_u64)
        .ok_or_else(|| JsValue::from_str("nonce: expected a u64"))?;
    let g = |k: &str| -> Result<String, JsValue> {
        Ok(v.get(k)
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string())
    };
    let to = g("to")?;
    let amount = g("amount")?;
    let hash = g("hash_hex")?;
    let secret = g("secret_hex")?;
    let timeout = v.get("timeout").and_then(Value::as_u64).unwrap_or(0);
    let include_pk = v.get("include_pk").and_then(Value::as_bool).unwrap_or(false);
    Ok((op, seed, nonce, to, amount, hash, secret, timeout, include_pk))
}

/// Price a transaction from the node's `{"status"}` face (paste the JSON
/// your node gives you): the SDK's uniform formula, two blocks of headroom.
/// The tx body is rebuilt in memory at fee 0 — an UNSIGNED body has no wire
/// face (the decoder pins the signature length), so there is no draft hex.
#[wasm_bindgen]
pub fn fee_from_status(status_json: &str, tx_json: &str) -> Result<u64, JsValue> {
    let status: Value = serde_json::from_str(status_json)
        .map_err(|e| JsValue::from_str(&format!("status: not JSON: {e}")))?;
    let a: Value = serde_json::from_str(tx_json)
        .map_err(|e| JsValue::from_str(&format!("tx: not JSON: {e}")))?;
    let (op, seed, nonce, to, amount, hash, secret, timeout, include_pk) = tx_args(&a)?;
    let mut tx = build_tx(op, &seed, nonce, 0, &to, &amount, &hash, &secret, timeout, include_pk)?;
    vidi_sdk::TxBuilder::fee_from_status(&status, &mut tx, 2)
        .map_err(|e| JsValue::from_str(&format!("fee intake failed: {e}")))
}

/// The final face: same body with the priced fee (`fee` in tx_json),
/// ML-DSA-87 signed, returned as standalone wire hex ready to submit.
#[wasm_bindgen]
pub fn sign(tx_json: &str) -> Result<String, JsValue> {
    let a: Value = serde_json::from_str(tx_json)
        .map_err(|e| JsValue::from_str(&format!("tx: not JSON: {e}")))?;
    let (op, seed, nonce, to, amount, hash, secret, timeout, include_pk) = tx_args(&a)?;
    let fee = a
        .get("fee")
        .and_then(Value::as_u64)
        .ok_or_else(|| JsValue::from_str("fee: expected a u64 (price it with fee_from_status first)"))?;
    let mut tx = build_tx(op, &seed, nonce, fee, &to, &amount, &hash, &secret, timeout, include_pk)?;
    let (sk, pk) = tnet_core::keys::keypair_from_seed(&seed_bytes(&seed)?);
    let msg = tnet_core::v03::tx_sign_msg(&tx).map_err(|e| JsValue::from_str(&e))?;
    let sig = tnet_core::keys::sign_checked(&sk, &pk, &msg)
        .map_err(|e| JsValue::from_str(&format!("signing failed: {e}")))?;
    tx.sig = sig;
    Ok(tnet_core::tx::hex(
        &tnet_core::v03::encode_tx_v03(&tx).map_err(|e| JsValue::from_str(&e))?,
    ))
}

/// Registration face from a pasted `{"acct": …}` object: an unregistered
/// address must carry its public key inline (the first-spend witness).
#[wasm_bindgen]
pub fn registered(acct_json: &str) -> Result<bool, JsValue> {
    let v: Value = serde_json::from_str(acct_json)
        .map_err(|e| JsValue::from_str(&format!("acct: not JSON: {e}")))?;
    let a = v.get("acct").unwrap_or(&v);
    a.get("registered")
        .and_then(Value::as_bool)
        .ok_or_else(|| JsValue::from_str("no usable \"registered\" in the acct answer"))
}
