// wasm-bindgen tests: the signer's faces against tnet-core's own decoder
// and verifier — everything runs in the node target (pure compute, no DOM;
// the demo page is the visual gate). Use `wasm-pack test --node`.
use wasm_bindgen_test::*;
use vidi_wallet_web as w;

const SEED: &str = "2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a";
const SECRET_HEX: &str = "5353535353535353535353535353535353535353535353535353535353535353";
const HASH_HEX: &str = "c4ed6cc9444165adc1760e90422af0c023ae0b01e1c5f52a6a17c3d719190469";
// the recipient = a second deterministic identity's display address
const TO_SEED: &str = "3b3b3b3b3b3b3b3b3b3b3b3b3b3b3b3b3b3b3b3b3b3b3b3b3b3b3b3b3b3b3b3b";

fn seed32(s: &str) -> [u8; 32] {
    let mut a = [0u8; 32];
    let b = tnet_core::tx::hex_to_bytes(s).unwrap();
    a.copy_from_slice(&b);
    a
}

fn pk_of(seed_hex: &str) -> Vec<u8> {
    tnet_core::keys::keypair_from_seed(&seed32(seed_hex)).1
}

fn to_display(seed_hex: &str) -> String {
    let v: serde_json::Value = serde_json::from_str(&w::derive(seed_hex).unwrap()).unwrap();
    v["address"].as_str().unwrap().to_string()
}

fn tx_json(op: &str, nonce: u64, to: &str, amount: &str, hash: &str, secret: &str, timeout: u64, fee: u64) -> String {
    serde_json::json!({
        "op": op, "seed_hex": SEED, "nonce": nonce, "to": to, "amount": amount,
        "hash_hex": hash, "secret_hex": secret, "timeout": timeout,
        "include_pk": true, "fee": fee,
    })
    .to_string()
}

#[wasm_bindgen_test]
fn derive_is_deterministic_and_prefixed() {
    let a = w::derive(SEED).unwrap();
    let b = w::derive(SEED).unwrap();
    assert_eq!(a, b, "same seed -> same identity");
    let v: serde_json::Value = serde_json::from_str(&a).unwrap();
    assert!(v["address"].as_str().unwrap().starts_with("vidi1"), "display form");
    // the pk_hex is the FULL ML-DSA-87 public key (2592 bytes = 5184 hex)
    assert_eq!(v["pk_hex"].as_str().unwrap().len(), 5184, "FIPS 204 pk size");
    assert_eq!(v["pk_hex"].as_str().unwrap(), tnet_core::tx::hex(&pk_of(SEED)), "pk face matches keypair_from_seed");
}

#[wasm_bindgen_test]
fn htlc_hash_matches_the_kat() {
    assert_eq!(w::htlc_hash(SECRET_HEX).unwrap(), HASH_HEX, "sha256(0x53*32) pinned");
}

#[wasm_bindgen_test]
fn send_prices_signs_decodes_and_verifies() {
    let to = to_display(TO_SEED);
    let args = tx_json("send", 0, &to, "2.5", "", "", 0, 0);
    // two-pass: price from a pasted status face, then sign with the fee in
    let fee = w::fee_from_status(r#"{"status":{"base_fee":0}}"#, &args).unwrap();
    assert_eq!(fee, 0, "fees-inactive face prices to zero");
    let signed = w::sign(&tx_json("send", 0, &to, "2.5", "", "", 0, fee)).unwrap();
    let tx = tnet_core::v03::decode_tx_v03(&tnet_core::tx::hex_to_bytes(&signed).unwrap()).unwrap();
    assert_eq!(tx.kind, tnet_core::v03::TX_KIND_SEND);
    assert_eq!(tx.amount, 2_500_000_000, "2.5 tVIDI = exact atoms");
    assert_eq!(tx.first_pk.as_deref(), Some(pk_of(SEED).as_slice()), "witness rides");
    let msg = tnet_core::v03::tx_sign_msg(&tx).unwrap();
    assert!(
        tnet_core::keys::verify(&pk_of(SEED), &msg, &tx.sig),
        "the signature verifies over the wire face"
    );
}

#[wasm_bindgen_test]
fn htlc_arms_build_and_decode() {
    let to = to_display(TO_SEED);
    // the create arm: window gate judged against the caller-supplied tip
    assert!(w::check_timeout(26, 10).unwrap(), "tip+16 inside the window");
    assert!(!w::check_timeout(20, 10).unwrap(), "the floor excludes tip+10");
    let signed = w::sign(&tx_json("htlc-create", 1, &to, "0.000008", HASH_HEX, "", 26, 0)).unwrap();
    let tx = tnet_core::v03::decode_tx_v03(&tnet_core::tx::hex_to_bytes(&signed).unwrap()).unwrap();
    assert_eq!(tx.kind, tnet_core::v03::TX_KIND_HTLC_CREATE);
    let f = tx.htlc.as_ref().unwrap();
    assert_eq!(f.hash, seed32(HASH_HEX));
    assert_eq!(f.secret, [0u8; 32], "create carries no secret");
    // the claim arm: the secret rides, lazy fields structurally zero
    let signed = w::sign(&tx_json("htlc-claim", 2, "", "", HASH_HEX, SECRET_HEX, 0, 0)).unwrap();
    let tx = tnet_core::v03::decode_tx_v03(&tnet_core::tx::hex_to_bytes(&signed).unwrap()).unwrap();
    assert_eq!(tx.kind, tnet_core::v03::TX_KIND_HTLC_CLAIM);
    let f = tx.htlc.as_ref().unwrap();
    assert_eq!(f.secret, seed32(SECRET_HEX));
    assert_eq!(tx.to, [0u8; 33], "lazy recipient structurally zero");
    assert_eq!(tx.amount, 0, "lazy amount structurally zero");
    // the refund arm
    let signed = w::sign(&tx_json("htlc-refund", 3, "", "", HASH_HEX, "", 0, 0)).unwrap();
    let tx = tnet_core::v03::decode_tx_v03(&tnet_core::tx::hex_to_bytes(&signed).unwrap()).unwrap();
    assert_eq!(tx.kind, tnet_core::v03::TX_KIND_HTLC_REFUND);
    assert_eq!(tx.htlc.as_ref().unwrap().hash, seed32(HASH_HEX));
}

#[wasm_bindgen_test]
fn bad_faces_fail_loud() {
    assert!(w::sign(&tx_json("send", 0, "", "", "", "", 0, 0)
        .replace(SEED, "zz")).is_err(), "bad seed");
    assert!(
        w::sign(&tx_json("send", 0, "vidi1not-hex", "1", "", "", 0, 0)).is_err(),
        "bad recipient"
    );
    assert!(
        w::sign(&tx_json("send", 0, "vidi1", "1", "", "", 0, 0)).is_err(),
        "truncated address"
    );
    assert!(
        w::sign(&tx_json("send", 0, "", "0.0000000011", "", "", 0, 0)).is_err(),
        "11 fractional digits refuse"
    );
    assert!(
        w::sign(&tx_json("htlc-create", 0, "", "1", &"00".repeat(32), "", 26, 0)).is_err(),
        "zero hash refuses"
    );
    assert!(
        w::fee_from_status(r#"{"status":{"base_fee":0}}"#, r#"{"op":"send"}"#).is_err(),
        "missing tx args refuse"
    );
}

#[wasm_bindgen_test]
fn registered_face_reads_the_pasted_acct() {
    assert!(w::registered(r#"{"acct":{"registered":true}}"#).unwrap(), "registered face");
    assert!(!w::registered(r#"{"registered":false}"#).unwrap(), "bare acct face");
    assert!(w::registered(r#"{"acct":{}}"#).is_err(), "missing field refuses");
}
