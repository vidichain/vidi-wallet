// Copyright 2026 The VIDI Project Authors
// SPDX-License-Identifier: Apache-2.0
// Host-target tests for the pure faces (the JNI layer is a thin string
// shell over these — the same choreography the GUI/web e2es pin).
use vidi_wallet_android as core;

const SEED: &str = "2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a";
const SECRET_HEX: &str = "5353535353535353535353535353535353535353535353535353535353535353";
const HASH_HEX: &str = "c4ed6cc9444165adc1760e90422af0c023ae0b01e1c5f52a6a17c3d719190469";

fn tx_json(op: &str, nonce: u64, to: &str, amount: &str, hash: &str, secret: &str, timeout: u64, fee: u64) -> String {
    serde_json::json!({
        "op": op, "seed_hex": SEED, "nonce": nonce, "to": to, "amount": amount,
        "hash_hex": hash, "secret_hex": secret, "timeout": timeout,
        "include_pk": true, "fee": fee,
    })
    .to_string()
}

fn to_display() -> String {
    let v: serde_json::Value = serde_json::from_str(&core::derive_json(SEED).unwrap()).unwrap();
    v["address"].as_str().unwrap().to_string()
}

#[test]
fn derive_is_deterministic_and_prefixed() {
    assert_eq!(core::derive_json(SEED).unwrap(), core::derive_json(SEED).unwrap());
    let v: serde_json::Value = serde_json::from_str(&core::derive_json(SEED).unwrap()).unwrap();
    assert!(v["address"].as_str().unwrap().starts_with("vidi1"));
    assert_eq!(v["pk_hex"].as_str().unwrap().len(), 5184, "full ML-DSA-87 pk hex");
}

#[test]
fn htlc_hash_matches_the_kat() {
    assert_eq!(core::htlc_hash_hex(SECRET_HEX).unwrap(), HASH_HEX);
}

#[test]
fn send_prices_signs_decodes_and_verifies() {
    let to = to_display();
    let fee: u64 = core::fee_from_status_json(
        r#"{"status":{"base_fee":0}}"#,
        &tx_json("send", 0, &to, "2.5", "", "", 0, 0),
    )
    .unwrap()
    .parse()
    .unwrap();
    assert_eq!(fee, 0, "fees-inactive face prices to zero");
    let signed = core::sign_tx_json(&tx_json("send", 0, &to, "2.5", "", "", 0, fee)).unwrap();
    let tx = tnet_core::v03::decode_tx_v03(&tnet_core::tx::hex_to_bytes(&signed).unwrap()).unwrap();
    assert_eq!(tx.kind, tnet_core::v03::TX_KIND_SEND);
    assert_eq!(tx.amount, 2_500_000_000, "2.5 tVIDI = exact atoms");
    let msg = tnet_core::v03::tx_sign_msg(&tx).unwrap();
    assert!(
        tnet_core::keys::verify(
            &tnet_core::keys::keypair_from_seed(&hex_seed(SEED)).1,
            &msg,
            &tx.sig
        ),
        "the signature verifies"
    );
}

fn hex_seed(s: &str) -> [u8; 32] {
    let mut a = [0u8; 32];
    a.copy_from_slice(&tnet_core::tx::hex_to_bytes(s).unwrap());
    a
}

#[test]
fn htlc_arms_build_and_decode() {
    let to = to_display();
    assert!(core::check_timeout(26, 10).unwrap());
    assert!(!core::check_timeout(20, 10).unwrap());
    let signed = core::sign_tx_json(&tx_json("htlc-create", 1, &to, "0.000008", HASH_HEX, "", 26, 0)).unwrap();
    let tx = tnet_core::v03::decode_tx_v03(&tnet_core::tx::hex_to_bytes(&signed).unwrap()).unwrap();
    assert_eq!(tx.kind, tnet_core::v03::TX_KIND_HTLC_CREATE);
    assert_eq!(tx.htlc.as_ref().unwrap().hash, hex_seed(HASH_HEX));
    let signed = core::sign_tx_json(&tx_json("htlc-claim", 2, "", "", HASH_HEX, SECRET_HEX, 0, 0)).unwrap();
    let tx = tnet_core::v03::decode_tx_v03(&tnet_core::tx::hex_to_bytes(&signed).unwrap()).unwrap();
    assert_eq!(tx.htlc.as_ref().unwrap().secret, hex_seed(SECRET_HEX));
    assert_eq!(tx.to, [0u8; 33], "lazy recipient structurally zero");
    let signed = core::sign_tx_json(&tx_json("htlc-refund", 3, "", "", HASH_HEX, "", 0, 0)).unwrap();
    let tx = tnet_core::v03::decode_tx_v03(&tnet_core::tx::hex_to_bytes(&signed).unwrap()).unwrap();
    assert_eq!(tx.kind, tnet_core::v03::TX_KIND_HTLC_REFUND);
}

#[test]
fn bad_faces_fail_loud() {
    assert!(core::sign_tx_json(&tx_json("send", 0, "vidi1not-hex", "1", "", "", 0, 0)).is_err());
    assert!(core::sign_tx_json(&tx_json("send", 0, "", "0.0000000011", "", "", 0, 0)).is_err());
    assert!(core::sign_tx_json(&tx_json("htlc-create", 0, "", "1", &"00".repeat(32), "", 26, 0)).is_err());
    assert!(core::registered_json(r#"{"acct":{}}"#).is_err());
}
