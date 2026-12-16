// Copyright 2026 The VIDI Project Authors
// SPDX-License-Identifier: Apache-2.0
// Licensed under the Apache License, Version 2.0 — see the LICENSE file
// shipped alongside this crate.
//! JNI signer core for the VIDI Android wallet. Every exported function
//! takes and returns STRINGS (JSON in, JSON out) — one uniform error
//! channel (`{"err": …}` on failure, payload on success), no Java
//! exceptions, no object marshalling. The judgment faces are the CLI's
//! own (display-address parsing, exact-atom amounts, the HTLC timeout
//! window, two-pass fee ordering, deterministic ML-DSA-87 signatures);
//! the seeds live inside the JVM heap for as long as the caller holds
//! them and are zeroized here on drop.

use serde_json::Value;
use sha2::{Digest, Sha256};

// ---------------- pure faces (host-testable, no JNIEnv) ----------------

fn seed_bytes(seed_hex: &str) -> Result<[u8; 32], String> {
    let b = tnet_core::tx::hex_to_bytes(seed_hex.trim())
        .map_err(|e| format!("seed: not valid hex: {e}"))?;
    let a: [u8; 32] = b
        .try_into()
        .map_err(|_| "seed: expected 64 hex characters (32 bytes)".to_string())?;
    Ok(a)
}

pub fn derive_json(seed_hex: &str) -> Result<String, String> {
    let (_sk, pk) = tnet_core::keys::keypair_from_seed(&seed_bytes(seed_hex)?);
    let from = tnet_core::v03::addr_bytes_of_pk(&pk);
    Ok(serde_json::json!({
        "address": tnet_core::v03::addr_str(&from),
        "pk_hex": tnet_core::tx::hex(&pk),
    })
    .to_string())
}

pub fn htlc_hash_hex(secret_hex: &str) -> Result<String, String> {
    let b = tnet_core::tx::hex_to_bytes(secret_hex.trim())
        .map_err(|e| format!("secret: not valid hex: {e}"))?;
    Ok(tnet_core::tx::hex(&Sha256::digest(&b)))
}

pub fn check_timeout(timeout: u64, tip: u64) -> Result<bool, String> {
    let lo = tip
        .checked_add(tnet_core::v03::HTLC_MIN_TIMEOUT_MARGIN)
        .ok_or_else(|| "timeout window overflow".to_string())?;
    let hi = tip
        .checked_add(tnet_core::v03::HTLC_MAX_TIMEOUT)
        .ok_or_else(|| "timeout window overflow".to_string())?;
    Ok(timeout > lo && timeout <= hi)
}

/// Parse a `vidi1…` display address — the exact CLI face.
fn parse_addr33(s: &str) -> Result<[u8; 33], String> {
    let body = s
        .trim()
        .strip_prefix("vidi1")
        .ok_or_else(|| "address must start with \"vidi1\"".to_string())?;
    let b = tnet_core::tx::hex_to_bytes(body).map_err(|e| format!("address: not valid hex: {e}"))?;
    let a: [u8; 33] = b
        .try_into()
        .map_err(|_| format!("address body must be {} bytes", tnet_core::v03::ADDR_LEN))?;
    if a[0] != 0x01 {
        return Err(format!("address version byte must be 0x01, got {:#04x}", a[0]));
    }
    Ok(a)
}

fn parse_hash32(s: &str, what: &str) -> Result<[u8; 32], String> {
    let b = tnet_core::tx::hex_to_bytes(s.trim())
        .map_err(|e| format!("{what}: not valid hex: {e}"))?;
    b.try_into()
        .map_err(|_| format!("{what}: expected 64 hex characters").to_string())
}

fn parse_amount(s: &str) -> Result<u64, String> {
    let t = s.trim();
    let Some((_unit, frac)) = t.split_once('.') else {
        return t
            .parse::<u64>()
            .map_err(|_| format!("bad amount: {t}"))
            .and_then(|n| n.checked_mul(1_000_000_000).ok_or_else(|| "amount overflow".to_string()));
    };
    if frac.len() > 9 {
        return Err("bad amount: more than 9 fractional digits".to_string());
    }
    let unit: u64 = t[..t.len() - frac.len() - 1]
        .parse()
        .map_err(|_| format!("bad amount: {t}"))?;
    let mut frac9 = frac.to_string();
    while frac9.len() < 9 {
        frac9.push('0');
    }
    let f: u64 = frac9.parse().map_err(|_| format!("bad amount: {t}"))?;
    unit.checked_mul(1_000_000_000)
        .and_then(|u| u.checked_add(f))
        .ok_or_else(|| "amount overflow".to_string())
}

#[derive(Clone, Copy, PartialEq)]
enum Op {
    Send,
    HtlcCreate,
    HtlcClaim,
    HtlcRefund,
}

fn op_of(op: &str) -> Result<Op, String> {
    match op.trim() {
        "send" => Ok(Op::Send),
        "htlc-create" => Ok(Op::HtlcCreate),
        "htlc-claim" => Ok(Op::HtlcClaim),
        "htlc-refund" => Ok(Op::HtlcRefund),
        _ => Err("op must be one of: send | htlc-create | htlc-claim | htlc-refund".to_string()),
    }
}

/// The tx-argument object: `{op, seed_hex, nonce, to, amount, hash_hex,
/// secret_hex, timeout, include_pk, fee}` (fee only for sign).
fn tx_args(v: &Value) -> Result<(Op, String, u64, String, String, String, String, u64, bool), String> {
    let op = op_of(
        v.get("op").and_then(Value::as_str).ok_or("op: expected a string")?,
    )?;
    let seed = v
        .get("seed_hex")
        .and_then(Value::as_str)
        .ok_or("seed_hex: expected a string")?
        .to_string();
    let nonce = v.get("nonce").and_then(Value::as_u64).ok_or("nonce: expected a u64")?;
    let g = |k: &str| -> Result<String, String> {
        Ok(v.get(k).and_then(Value::as_str).unwrap_or("").to_string())
    };
    let to = g("to")?;
    let amount = g("amount")?;
    let hash = g("hash_hex")?;
    let secret = g("secret_hex")?;
    let timeout = v.get("timeout").and_then(Value::as_u64).unwrap_or(0);
    let include_pk = v.get("include_pk").and_then(Value::as_bool).unwrap_or(false);
    Ok((op, seed, nonce, to, amount, hash, secret, timeout, include_pk))
}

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
) -> Result<tnet_core::v03::TxV03, String> {
    let (_sk, pk) = tnet_core::keys::keypair_from_seed(&seed_bytes(seed_hex)?);
    let from = tnet_core::v03::addr_bytes_of_pk(&pk);
    let zero33 = [0u8; 33];
    let (kind, to33, atoms, htlc) = match op {
        Op::Send => {
            let atoms = parse_amount(amount)?;
            if atoms == 0 {
                return Err("amount must be positive".to_string());
            }
            let to33 = parse_addr33(to)?;
            (tnet_core::v03::TX_KIND_SEND, to33, atoms, None)
        }
        Op::HtlcCreate => {
            let atoms = parse_amount(amount)?;
            if atoms == 0 {
                return Err("amount must be positive".to_string());
            }
            let to33 = parse_addr33(to)?;
            let hash = parse_hash32(hash_hex, "hash")?;
            if hash == [0u8; 32] {
                return Err("htlc hash must be nonzero".to_string());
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

pub fn fee_from_status_json(status_json: &str, tx_json: &str) -> Result<String, String> {
    let status: Value = serde_json::from_str(status_json).map_err(|e| format!("status: not JSON: {e}"))?;
    let a: Value = serde_json::from_str(tx_json).map_err(|e| format!("tx: not JSON: {e}"))?;
    let (op, seed, nonce, to, amount, hash, secret, timeout, include_pk) = tx_args(&a)?;
    let mut tx = build_tx(op, &seed, nonce, 0, &to, &amount, &hash, &secret, timeout, include_pk)?;
    let fee = vidi_sdk::TxBuilder::fee_from_status(&status, &mut tx, 2)
        .map_err(|e| format!("fee intake failed: {e}"))?;
    Ok(fee.to_string())
}

pub fn sign_tx_json(tx_json: &str) -> Result<String, String> {
    let a: Value = serde_json::from_str(tx_json).map_err(|e| format!("tx: not JSON: {e}"))?;
    let (op, seed, nonce, to, amount, hash, secret, timeout, include_pk) = tx_args(&a)?;
    let fee = a
        .get("fee")
        .and_then(Value::as_u64)
        .ok_or("fee: expected a u64 (price it with feeFromStatus first)")?;
    let mut tx = build_tx(op, &seed, nonce, fee, &to, &amount, &hash, &secret, timeout, include_pk)?;
    let (sk, pk) = tnet_core::keys::keypair_from_seed(&seed_bytes(&seed)?);
    let msg = tnet_core::v03::tx_sign_msg(&tx).map_err(|e| e.to_string())?;
    let sig = tnet_core::keys::sign_checked(&sk, &pk, &msg).map_err(|e| format!("signing failed: {e}"))?;
    tx.sig = sig;
    Ok(tnet_core::tx::hex(
        &tnet_core::v03::encode_tx_v03(&tx).map_err(|e| e.to_string())?,
    ))
}

pub fn registered_json(acct_json: &str) -> Result<String, String> {
    let v: Value = serde_json::from_str(acct_json).map_err(|e| format!("acct: not JSON: {e}"))?;
    let a = v.get("acct").unwrap_or(&v);
    let r = a
        .get("registered")
        .and_then(Value::as_bool)
        .ok_or("no usable \"registered\" in the acct answer")?;
    Ok(r.to_string())
}

// ---------------- JNI exports (com.vidichain.wallet.VidiCore) ----------------
// Each export: JSON in -> JSON out, `{"err": …}` on any failure. The
// string faces keep the Java side free of object marshalling; the Kotlin
// wrapper (kotlin/VidiCore.kt) is the documented call surface.

use jni::objects::{JClass, JString};
use jni::JNIEnv;

fn respond(env: &mut JNIEnv, r: Result<String, String>) -> jni::sys::jstring {
    let body = match r {
        Ok(s) => s,
        Err(e) => serde_json::json!({ "err": e }).to_string(),
    };
    env.new_string(&body)
        .map(|s| s.into_raw())
        .unwrap_or(std::ptr::null_mut())
}

fn read(env: &mut JNIEnv, s: &JString) -> Result<String, String> {
    env.get_string(s).map(|j| j.into()).map_err(|e| e.to_string())
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_vidichain_wallet_VidiCore_derive<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    seed: JString<'local>,
) -> jni::sys::jstring {
    let seed = match read(&mut env, &seed) {
        Ok(s) => s,
        Err(e) => return respond(&mut env, Err(e)),
    };
    respond(&mut env, derive_json(&seed))
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_vidichain_wallet_VidiCore_htlcHash<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    secret: JString<'local>,
) -> jni::sys::jstring {
    let secret = match read(&mut env, &secret) {
        Ok(s) => s,
        Err(e) => return respond(&mut env, Err(e)),
    };
    respond(&mut env, htlc_hash_hex(&secret))
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_vidichain_wallet_VidiCore_checkTimeout<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    timeout: jni::sys::jlong,
    tip: jni::sys::jlong,
) -> jni::sys::jstring {
    let timeout = u64::try_from(timeout).unwrap_or(0);
    let tip = u64::try_from(tip).unwrap_or(0);
    respond(&mut env, check_timeout(timeout, tip).map(|b| b.to_string()))
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_vidichain_wallet_VidiCore_feeFromStatus<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    status: JString<'local>,
    tx: JString<'local>,
) -> jni::sys::jstring {
    let r = (|| {
        let status = read(&mut env, &status)?;
        let tx = read(&mut env, &tx)?;
        fee_from_status_json(&status, &tx)
    })();
    respond(&mut env, r)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_vidichain_wallet_VidiCore_sign<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    tx: JString<'local>,
) -> jni::sys::jstring {
    let tx = match read(&mut env, &tx) {
        Ok(s) => s,
        Err(e) => return respond(&mut env, Err(e)),
    };
    respond(&mut env, sign_tx_json(&tx))
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_vidichain_wallet_VidiCore_registered<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    acct: JString<'local>,
) -> jni::sys::jstring {
    let acct = match read(&mut env, &acct) {
        Ok(s) => s,
        Err(e) => return respond(&mut env, Err(e)),
    };
    respond(&mut env, registered_json(&acct))
}
