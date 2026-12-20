// Copyright 2026 The VIDI Project Authors
// SPDX-License-Identifier: Apache-2.0
// Licensed under the Apache License, Version 2.0 — see the LICENSE file
// shipped alongside this crate. You may not use this file except in
// compliance with the License.
//! The desktop wallet core: the vidi-wallet CLI's judgment faces, ported
//! with every global turned into an explicit parameter (keystore dir, node
//! address, pin, TLS switch) so the tauri shell stays thin and the same
//! faces stay testable without a webview. One judgment per concern, the
//! same as the CLI: amount parsing, address parsing, the HTLC timeout
//! window, the fee-before-sign ordering, and the TLS dial face are the
//! SAME implementations the CLI and e2e drills pin.

use serde_json::Value;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;
use zeroize::Zeroizing;

// ---- node-RPC TLS client face (one compiled shape across the family) ----
#[path = "../../../../vidi-node/crates/tnet-node/src/transport_tls.rs"]
#[allow(dead_code)]
mod node_tls_stack;

#[allow(clippy::large_enum_variant)]
enum NodeLink {
    Plain(std::net::TcpStream),
    Tls(rustls::StreamOwned<rustls::ClientConnection, std::net::TcpStream>),
}

impl NodeLink {
    fn set_timeouts(&self, d: Duration) -> Result<(), ()> {
        match self {
            NodeLink::Plain(s) => {
                s.set_read_timeout(Some(d)).map_err(|_| ())?;
                s.set_write_timeout(Some(d)).map_err(|_| ())
            }
            NodeLink::Tls(s) => {
                s.sock.set_read_timeout(Some(d)).map_err(|_| ())?;
                s.sock.set_write_timeout(Some(d)).map_err(|_| ())
            }
        }
    }

    fn half_close(&mut self) {
        match self {
            NodeLink::Plain(s) => {
                let _ = s.shutdown(std::net::Shutdown::Write);
            }
            NodeLink::Tls(s) => {
                s.conn.send_close_notify();
                let _ = s.flush();
            }
        }
    }
}

impl std::io::Read for NodeLink {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        match self {
            NodeLink::Plain(s) => s.read(buf),
            NodeLink::Tls(s) => s.read(buf),
        }
    }
}

impl std::io::Write for NodeLink {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        match self {
            NodeLink::Plain(s) => s.write(buf),
            NodeLink::Tls(s) => s.write(buf),
        }
    }
    fn flush(&mut self) -> std::io::Result<()> {
        match self {
            NodeLink::Plain(s) => s.flush(),
            NodeLink::Tls(s) => s.flush(),
        }
    }
}

/// Dial the node: plain TCP with the TLS switch off, pinned TLS 1.3 with it
/// on. Pins come from the settings face (the node's startup line prints the
/// fingerprint); a TLS dial with empty pins is refused — the same
/// fail-closed posture as the pool and the CLI.
fn dial_node_link(addr: &str, tls_on: bool, pins: &[String]) -> Result<NodeLink, String> {
    let sock = std::net::ToSocketAddrs::to_socket_addrs(addr)
        .map_err(|e| format!("bad node address {addr}: {e}"))?
        .next()
        .ok_or_else(|| format!("node address {addr} resolved to nothing"))?;
    let sock = std::net::TcpStream::connect_timeout(&sock, Duration::from_secs(5))
        .map_err(|e| format!("connect {addr} failed: {e}"))?;
    if !tls_on {
        return Ok(NodeLink::Plain(sock));
    }
    if pins.is_empty() {
        return Err(
            "TLS is on but no pin is set — paste the node's fingerprint (16 hex chars, \
             printed on its startup line) in Settings first"
                .into(),
        );
    }
    let face = node_tls_stack::client_face(pins, tnet_core::keys::NETWORK)
        .map_err(|e| format!("TLS face refused: {e}"))?;
    match node_tls_stack::client_handshake(sock, &face.config) {
        Ok(s) => Ok(NodeLink::Tls(s)),
        Err(e) => Err(format!("TLS handshake failed: {e}")),
    }
}

/// One line-JSON RPC round trip (the CLI's rpc face, explicit-parameter
/// form). Any transport failure returns the typed `rpc_err` object face.
fn rpc_call(node: &str, tls_on: bool, pins: &[String], msg: &Value) -> Value {
    const TIMEOUT: Duration = Duration::from_secs(8);
    let mut s = match dial_node_link(node, tls_on, pins) {
        Ok(s) => s,
        Err(e) => return serde_json::json!({"rpc_err": e}),
    };
    if s.set_timeouts(TIMEOUT).is_err() {
        return serde_json::json!({"rpc_err": "socket option failed"});
    }
    if s.write_all(format!("{msg}\n").as_bytes()).is_err() {
        return serde_json::json!({"rpc_err": "write failed"});
    }
    let _ = s.flush();
    let mut r = BufReader::new(s);
    let mut line = String::new();
    let cap = vidi_sdk::RESPONSE_LINE_MAX_BYTES;
    let got = r.by_ref().take(cap as u64 + 1).read_line(&mut line);
    match got {
        Ok(n) if n > 0 => {
            if n > cap {
                return serde_json::json!({"rpc_err": "response line exceeds the cap"});
            }
            // half-close so the node closes first (the TIME_WAIT discipline)
            r.get_mut().half_close();
            serde_json::from_str(line.trim())
                .unwrap_or(serde_json::json!({"rpc_err": "malformed response"}))
        }
        _ => serde_json::json!({"rpc_err": "no response from node"}),
    }
}

// ---------------- settings ----------------

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct GuiSettings {
    pub node: String,
    pub pin: String,
    pub tls: bool,
}

impl Default for GuiSettings {
    fn default() -> Self {
        GuiSettings {
            node: String::new(),
            pin: String::new(),
            // The network identity decides the transport default, exactly
            // like the CLI: non-test networks are TLS-only.
            tls: tnet_core::keys::NETWORK != "vidi/test",
        }
    }
}

pub fn settings_path(dir: &Path) -> PathBuf {
    dir.join("settings.json")
}

pub fn load_settings(dir: &Path) -> GuiSettings {
    std::fs::read(settings_path(dir))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

pub fn save_settings(dir: &Path, s: &GuiSettings) -> Result<(), String> {
    let body = serde_json::to_vec_pretty(s).map_err(|e| e.to_string())?;
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    std::fs::write(settings_path(dir), &body).map_err(|e| e.to_string())
}

// ---------------- keystore ----------------

/// A key name is a single path component, letters/digits/dash/underscore
/// only — the keystore path must never be able to escape its directory.
fn validate_key_name(name: &str) -> Result<(), String> {
    let ok = !name.is_empty()
        && name.len() <= 64
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    if ok {
        Ok(())
    } else {
        Err("key name: use 1-64 letters, digits, dashes or underscores".into())
    }
}

fn key_path(dir: &Path, name: &str) -> Result<PathBuf, String> {
    validate_key_name(name)?;
    Ok(dir.join("keys").join(format!("{name}.key")))
}

pub fn list_keys(dir: &Path) -> Vec<String> {
    let mut out: Vec<String> = std::fs::read_dir(dir.join("keys"))
        .map(|rd| {
            rd.filter_map(|e| e.ok())
                .filter_map(|e| e.file_name().into_string().ok())
                .filter(|f| f.ends_with(".key"))
                .map(|f| f.trim_end_matches(".key").to_string())
                .collect()
        })
        .unwrap_or_default();
    out.sort();
    out
}

/// Generate a fresh ML-DSA-87 keypair from OS randomness, save it under the
/// keystore with the CLI's hardening face, and return the display address.
pub fn create_key(dir: &Path, name: &str) -> Result<String, String> {
    let path = key_path(dir, name)?;
    if path.exists() {
        return Err(format!("a key named {name} already exists — pick another name"));
    }
    let mut seed = [0u8; 32];
    getrandom::fill(&mut seed).map_err(|e| format!("os randomness failed: {e}"))?;
    let (sk, _pk) = tnet_core::keys::keypair_from_seed(&seed);
    tnet_core::keys::bytes_save(&path, &sk).map_err(|e| format!("key write failed: {e}"))?;
    harden_key_file(&path)?;
    // addr_of_sk returns the display form directly
    let (addr, _pk) = tnet_core::keys::addr_of_sk(&sk).map_err(|e| format!("key invalid: {e}"))?;
    Ok(addr)
}

/// Windows: tighten the fresh key's ACL the same way the CLI does (the file
/// must end owner-private). Unix: bytes_save already wrote 0600.
fn harden_key_file(path: &Path) -> Result<(), String> {
    #[cfg(windows)]
    {
        let user = std::env::var("USERNAME")
            .ok()
            .filter(|u| !u.trim().is_empty())
            .ok_or_else(|| "USERNAME env is unset; cannot harden the key ACL".to_string())?;
        let st = std::process::Command::new("icacls")
            .arg(path)
            .arg("/inheritance:r")
            .arg("/grant:r")
            .arg(format!("{user}:F"))
            .output()
            .map_err(|e| format!("failed to spawn icacls: {e}"))?;
        if !st.status.success() {
            return Err("icacls key hardening failed".into());
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        Ok(())
    }
}

fn load_sk(dir: &Path, name: &str) -> Result<(Zeroizing<Vec<u8>>, Vec<u8>), String> {
    let path = key_path(dir, name)?;
    let sk = tnet_core::keys::sk_load(&path).map_err(|e| format!("failed to read key: {e}"))?;
    let (_addr, pk) =
        tnet_core::keys::addr_of_sk(&sk).map_err(|e| format!("key invalid: {e}"))?;
    Ok((Zeroizing::new(sk), pk))
}

// ---------------- parse faces (verbatim CLI discipline) ----------------

pub fn parse_amount(s: &str) -> Result<u64, String> {
    // exact atoms: 1 unit = 10^9, integer arithmetic only
    let t = s.trim();
    let Some((unit, frac)) = t.split_once('.') else {
        return t
            .parse::<u64>()
            .map_err(|_| format!("bad amount: {t}"))
            .and_then(|n| n.checked_mul(1_000_000_000).ok_or_else(|| "amount overflow".to_string()));
    };
    if frac.len() > 9 {
        return Err("bad amount: more than 9 fractional digits".to_string());
    }
    let unit: u64 = unit
        .parse()
        .map_err(|_| format!("bad amount: {t}"))?;
    let mut frac9 = frac.to_string();
    while frac9.len() < 9 {
        frac9.push('0');
    }
    let frac: u64 = frac9.parse().map_err(|_| format!("bad amount: {t}"))?;
    unit.checked_mul(1_000_000_000)
        .and_then(|u| u.checked_add(frac))
        .ok_or_else(|| "amount overflow".to_string())
}

/// Parse a `vidi1…` display address into the 33-byte v0.3 binary form —
/// the exact face the CLI pins (prefix strip, 66-hex body, version 0x01).
fn parse_addr33(s: &str) -> Result<[u8; 33], String> {
    let body = s
        .strip_prefix("vidi1")
        .ok_or_else(|| "address must start with \"vidi1\"".to_string())?;
    let b = tnet_core::tx::hex_to_bytes(body).map_err(|e| format!("not valid hex: {e}"))?;
    if b.len() != tnet_core::v03::ADDR_LEN {
        return Err(format!(
            "address body must be {} bytes (66 hex chars), got {} bytes",
            tnet_core::v03::ADDR_LEN,
            b.len()
        ));
    }
    let mut a = [0u8; 33];
    a.copy_from_slice(&b);
    if a[0] != 0x01 {
        return Err(format!("address version byte must be 0x01, got {:#04x}", a[0]));
    }
    Ok(a)
}

fn parse_hash32(s: &str) -> Result<[u8; 32], String> {
    let b = tnet_core::tx::hex_to_bytes(s).map_err(|e| format!("not valid hex: {e}"))?;
    if b.len() != 32 {
        return Err(format!("expected 64 hex characters, got {} bytes", b.len()));
    }
    let mut a = [0u8; 32];
    a.copy_from_slice(&b);
    Ok(a)
}

/// The node's create-timeout window, verbatim ((h+10, h+43200]).
fn check_htlc_timeout_window(timeout: u64, h: u64) -> Result<(), String> {
    let lo = h
        .checked_add(tnet_core::v03::HTLC_MIN_TIMEOUT_MARGIN)
        .ok_or_else(|| "timeout window overflow".to_string())?;
    let hi = h
        .checked_add(tnet_core::v03::HTLC_MAX_TIMEOUT)
        .ok_or_else(|| "timeout window overflow".to_string())?;
    if timeout <= lo || timeout > hi {
        return Err(format!("{timeout} outside ({lo}, {hi}]"));
    }
    Ok(())
}

// ---------------- chain queries ----------------

fn acct_state(node: &str, tls: bool, pins: &[String], from_hex66: &str) -> Result<(u64, bool), String> {
    let v = rpc_call(node, tls, pins, &serde_json::json!({"acct": {"a": from_hex66}}));
    if v.get("rpc_err").is_some() {
        return Err(format!(
            "node unreachable: {}",
            v["rpc_err"].as_str().unwrap_or("?")
        ));
    }
    let a = v.get("acct").and_then(Value::as_object).ok_or_else(|| {
        "node gave no acct answer — refusing to guess the nonce/registry".to_string()
    })?;
    let nonce = a
        .get("nonce")
        .and_then(Value::as_u64)
        .ok_or("no usable \"nonce\" in the acct answer")?;
    let registered = a
        .get("registered")
        .and_then(Value::as_bool)
        .ok_or("no usable \"registered\" in the acct answer")?;
    Ok((nonce, registered))
}

fn tip_height(node: &str, tls: bool, pins: &[String]) -> Result<(u64, String), String> {
    let v = rpc_call(node, tls, pins, &serde_json::json!({"tip": null}));
    if v.get("rpc_err").is_some() {
        return Err(format!(
            "node unreachable: {}",
            v["rpc_err"].as_str().unwrap_or("?")
        ));
    }
    let t = v.get("tip").ok_or("no tip object in the node answer")?;
    let h = t
        .get("height")
        .and_then(Value::as_u64)
        .ok_or("no usable height in the tip answer")?;
    let hash = t
        .get("hash")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    Ok((h, hash))
}

/// The public connection test the Settings face uses.
pub fn ping(node: &str, tls: bool, pins: &[String]) -> Result<String, String> {
    let (h, hash) = tip_height(node, tls, pins)?;
    Ok(format!("tip {h} ({hash})"))
}

// ---------------- tx submit (two-pass fee, sign, send) ----------------

fn submit_tx(
    node: &str,
    tls: bool,
    pins: &[String],
    sk: &[u8],
    pk: &[u8],
    mut tx: tnet_core::v03::TxV03,
) -> Result<Value, String> {
    let status = rpc_call(node, tls, pins, &serde_json::json!({"status": null}));
    if status.get("rpc_err").is_some() {
        return Err(format!(
            "node unreachable: {}",
            status["rpc_err"].as_str().unwrap_or("?")
        ));
    }
    let _fee = vidi_sdk::TxBuilder::fee_from_status(&status, &mut tx, 2)
        .map_err(|e| format!("fee intake failed: {e}"))?;
    let msg = tnet_core::v03::tx_sign_msg(&tx).map_err(|e| format!("tx build failed: {e}"))?;
    let sig = tnet_core::keys::sign_checked(sk, pk, &msg)
        .map_err(|e| format!("signing failed: {e}"))?;
    tx.sig = sig;
    let face = tnet_core::v03::encode_tx_v03(&tx).map_err(|e| format!("tx encode failed: {e}"))?;
    let resp = rpc_call(node, tls, pins, &serde_json::json!({"submit": {"tx": tnet_core::tx::hex(&face)}}));
    if resp.get("rpc_err").is_some() {
        return Err(format!(
            "node unreachable: {}",
            resp["rpc_err"].as_str().unwrap_or("?")
        ));
    }
    if resp["ok"].as_bool() == Some(true) {
        let id = resp["tx_id"].as_str().unwrap_or("?");
        Ok(serde_json::json!({"ok": true, "tx": id}))
    } else {
        Err(format!(
            "node refused: {}",
            resp["err"].as_str().unwrap_or("unexpected response")
        ))
    }
}

fn first_pk(registered: bool, pk: &[u8]) -> Option<Vec<u8>> {
    if registered {
        None
    } else {
        Some(pk.to_vec())
    }
}

// ---------------- public command faces ----------------

/// Balance of one key: tip + acct, exact atoms rendered by the UI.
pub fn balance(node: &str, tls: bool, pins: &[String], dir: &Path, name: &str) -> Result<Value, String> {
    let (_sk, pk) = load_sk(dir, name)?;
    let from = tnet_core::v03::addr_bytes_of_pk(&pk);
    let (h, hash) = tip_height(node, tls, pins)?;
    let acct = rpc_call(node, tls, pins, &serde_json::json!({"acct": {"a": tnet_core::tx::hex(&from)}}));
    if acct.get("rpc_err").is_some() {
        return Err(format!(
            "node unreachable: {}",
            acct["rpc_err"].as_str().unwrap_or("?")
        ));
    }
    let a = acct.get("acct").cloned().unwrap_or(Value::Null);
    Ok(serde_json::json!({
        "tip": h, "tip_hash": hash,
        "address": tnet_core::v03::addr_str(&from),
        "acct": a,
    }))
}

pub fn send(
    node: &str, tls: bool, pins: &[String], dir: &Path, name: &str,
    to: &str, amount: &str,
) -> Result<Value, String> {
    let (sk, pk) = load_sk(dir, name)?;
    let atoms = parse_amount(amount)?;
    if atoms == 0 {
        return Err("amount must be positive".into());
    }
    tnet_core::tx::addr_valid(to).map_err(|e| format!("bad recipient: {e}"))?;
    let to33 = parse_addr33(to)?;
    let from = tnet_core::v03::addr_bytes_of_pk(&pk);
    let (nonce, registered) = acct_state(node, tls, pins, &tnet_core::tx::hex(&from))?;
    let tx = tnet_core::v03::TxV03 {
        htlc: None,
        kind: tnet_core::v03::TX_KIND_SEND,
        from,
        nonce,
        fee: 0,
        to: to33,
        amount: atoms,
        ops: Vec::new(),
        gov: None,
        challenge: None,
        first_pk: first_pk(registered, &pk),
        sig: Vec::new(),
    };
    submit_tx(node, tls, pins, &sk, &pk, tx)
}

/// The create face: the timeout rides the node's admission window
/// ((tip+10, tip+43200]) and is judged against the LIVE tip.
#[allow(clippy::too_many_arguments)]
pub fn htlc_create(
    node: &str, tls: bool, pins: &[String], dir: &Path, name: &str,
    to: &str, amount: &str, hash_hex: &str, timeout: u64,
) -> Result<Value, String> {
    let (sk, pk) = load_sk(dir, name)?;
    let atoms = parse_amount(amount)?;
    if atoms == 0 {
        return Err("amount must be positive".into());
    }
    tnet_core::tx::addr_valid(to).map_err(|e| format!("bad recipient: {e}"))?;
    let to33 = parse_addr33(to)?;
    let hash = parse_hash32(hash_hex)?;
    if hash == [0u8; 32] {
        return Err("htlc hash must be nonzero".into());
    }
    let (h, _hash) = tip_height(node, tls, pins)?;
    check_htlc_timeout_window(timeout, h)?;
    let from = tnet_core::v03::addr_bytes_of_pk(&pk);
    let (nonce, registered) = acct_state(node, tls, pins, &tnet_core::tx::hex(&from))?;
    let tx = tnet_core::v03::TxV03 {
        htlc: Some(tnet_core::v03::HtlcFields {
            hash,
            secret: [0u8; 32],
            timeout,
        }),
        kind: tnet_core::v03::TX_KIND_HTLC_CREATE,
        from,
        nonce,
        fee: 0,
        to: to33,
        amount: atoms,
        ops: Vec::new(),
        gov: None,
        challenge: None,
        first_pk: first_pk(registered, &pk),
        sig: Vec::new(),
    };
    submit_tx(node, tls, pins, &sk, &pk, tx)
}

pub fn htlc_claim(
    node: &str, tls: bool, pins: &[String], dir: &Path, name: &str,
    hash_hex: &str, secret_hex: &str,
) -> Result<Value, String> {
    let (sk, pk) = load_sk(dir, name)?;
    let hash = parse_hash32(hash_hex)?;
    let secret = parse_hash32(secret_hex)?;
    let from = tnet_core::v03::addr_bytes_of_pk(&pk);
    let (nonce, registered) = acct_state(node, tls, pins, &tnet_core::tx::hex(&from))?;
    let tx = tnet_core::v03::TxV03 {
        htlc: Some(tnet_core::v03::HtlcFields {
            hash,
            secret,
            timeout: 0,
        }),
        kind: tnet_core::v03::TX_KIND_HTLC_CLAIM,
        from,
        nonce,
        fee: 0,
        to: [0u8; 33],
        amount: 0,
        ops: Vec::new(),
        gov: None,
        challenge: None,
        first_pk: first_pk(registered, &pk),
        sig: Vec::new(),
    };
    submit_tx(node, tls, pins, &sk, &pk, tx)
}

pub fn htlc_refund(
    node: &str, tls: bool, pins: &[String], dir: &Path, name: &str,
    hash_hex: &str,
) -> Result<Value, String> {
    let (sk, pk) = load_sk(dir, name)?;
    let hash = parse_hash32(hash_hex)?;
    let from = tnet_core::v03::addr_bytes_of_pk(&pk);
    let (nonce, registered) = acct_state(node, tls, pins, &tnet_core::tx::hex(&from))?;
    let tx = tnet_core::v03::TxV03 {
        htlc: Some(tnet_core::v03::HtlcFields {
            hash,
            secret: [0u8; 32],
            timeout: 0,
        }),
        kind: tnet_core::v03::TX_KIND_HTLC_REFUND,
        from,
        nonce,
        fee: 0,
        to: [0u8; 33],
        amount: 0,
        ops: Vec::new(),
        gov: None,
        challenge: None,
        first_pk: first_pk(registered, &pk),
        sig: Vec::new(),
    };
    submit_tx(node, tls, pins, &sk, &pk, tx)
}
