//! Deterministic fuzz — vidi-wallet decode/CLI-input surface.
//!
//! Scope: the wallet is a bin-only crate, so the CLI handlers (`cmd_online`,
//! `parse_addr33`, `parse_amount`, `pool_pending`, `submit_tx`) are
//! bin-private and not directly testable from `tests/`. This file fuzzes the
//! exact decode primitives those handlers invoke, in the same order:
//!   send <to>      -> addr_valid -> (bin) parse_addr33 [mirror below]
//!   pool face      -> hex_to_bytes(face_hex) -> decode_tx_v03
//!   amounts        -> (bin) parse_amount [mirror below]
//!   identity faces -> addr_str / addr_bytes_of_pk, tx_sign_msg,
//!                     encode_tx_v03 -> decode_tx_v03 -> tx_id_v03
//!
//! Corpus, three tiers (all deterministic; identical every run):
//!   1. hand-crafted edge set (empty / odd hex / non-hex / multibyte incl.
//!      the 71-byte multibyte address shape / NUL / truncated & over-cap tx
//!      wire / varint runaway / absurd amount strings),
//!   2. fixed-seed LCG pseudo-random strings, buffers and tx mutations at
//!      fixed iteration counts,
//!   3. valid-input control group (canonical addresses, correct hex, a real
//!      encoded tx face) — asserted ACCEPTED/round-tripping.
//!
//! Assertion discipline: "any input must RETURN (never panic) + valid input
//! stays accepted". No `#[should_panic]` (addr_valid/hex_to_bytes are
//! hardened to typed Errs; these assertions hold either way).
//! Error values are only probed with is_ok/is_err/let-else so the typed-error
//! flip cannot break compilation.
//!
//! Audit-only file: no src/ changes, no sockets, no external fuzz deps.

use tnet_core::keys::{addr_of_pk, keypair_from_seed, PK_LEN, SIG_LEN};
use tnet_core::v03::{
    addr_bytes_of_pk, addr_str, decode_tx_v03, encode_tx_v03, tx_id_v03, tx_sign_msg, BatchOp,
    TxV03, TX_KIND_SEND, TX_MAX_BYTES,
};
use tnet_core::tx::{addr_valid, hex_to_bytes};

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
    fn below(&mut self, n: usize) -> usize {
        if n == 0 {
            0
        } else {
            // LCG low bits cycle with a 16-step period (rand_hex(64) once
            // produced identical strings); draw indices from the high half instead
            ((self.next_u64() >> 33) % n as u64) as usize
        }
    }
    fn pick<'a>(&mut self, v: &[&'a str]) -> &'a str {
        v[self.below(v.len())]
    }
    fn byte(&mut self) -> u8 {
        self.next_u64() as u8
    }
}

const ATOMS: &[&str] = &[
    "0", "1", "2", "3", "4", "5", "6", "7", "8", "9", "a", "b", "c", "d", "e", "f", //
    "A", "B", "G", "Z", "g", "z", "q", "x", //
    "!", "@", "#", "$", "%", "&", "*", "(", ")", "-", "+", "=", "_", "/", //
    "[", "]", "{", "}", ";", ":", ",", ".", "?", "\\", "|", "'", "\"", //
    " ", "\t", "\r", "\n", "\0", //
    "é", "Ω", "中", "日", "😀", "🚀", "é\u{301}", //
];

const NUM_ATOMS: &[&str] = &["0", "1", "2", "3", "4", "5", "6", "7", "8", "9", ".", "e", "E", "+", "-", ",", "_", "n", "a", "i", "f", "t", "y", " ", "\0"];

const N_ITER: usize = 2048; // fixed LCG iteration count per string family
const N_TX_ITER: usize = 1536; // fixed LCG iteration count for tx-wire buffers
const N_NUM_ITER: usize = 512; // fixed LCG iteration count for amount strings

fn rand_str(lcg: &mut Lcg, max_atoms: usize) -> String {
    let n = lcg.below(max_atoms + 1);
    (0..n).map(|_| lcg.pick(ATOMS)).collect()
}

fn rand_num(lcg: &mut Lcg, max_atoms: usize) -> String {
    let n = 1 + lcg.below(max_atoms);
    (0..n).map(|_| lcg.pick(NUM_ATOMS)).collect()
}

fn rand_hex(lcg: &mut Lcg, len: usize) -> String {
    (0..len).map(|_| lcg.pick(&["0", "1", "2", "3", "4", "5", "6", "7", "8", "9", "a", "b", "c", "d", "e", "f"])).collect()
}

fn canonical_addr(seed: u8) -> String {
    let s: [u8; 32] = std::array::from_fn(|i| (i as u8).wrapping_add(seed));
    let (_sk, pk) = keypair_from_seed(&s);
    addr_of_pk(&pk)
}

// ---------------- mirrors of bin-private handlers (keep in sync) ----------------

/// Mirror of `parse_addr33` (src/main.rs:450-471): the send-recipient decode.
fn parse_addr33_mirror(s: &str) -> Result<[u8; 33], ()> {
    let Some(body) = s.strip_prefix("vidi1") else {
        return Err(());
    };
    let Ok(b) = hex_to_bytes(body) else {
        return Err(());
    };
    if b.len() != tnet_core::v03::ADDR_LEN {
        return Err(());
    }
    let mut a = [0u8; 33];
    a.copy_from_slice(&b);
    if a[0] != 0x01 {
        return Err(());
    }
    Ok(a)
}

/// Mirror of `parse_amount` (src/main.rs:480-486): the tVIDI CLI face.
fn parse_amount_mirror(s: &str) -> Result<u64, ()> {
    let Ok(v) = s.parse::<f64>() else {
        return Err(());
    };
    if !v.is_finite() || v < 0.0 {
        return Err(());
    }
    Ok((v * 1e9) as u64)
}

// ---------------- tier 1: hand-crafted edge sets ----------------

fn addr_edge() -> Vec<String> {
    [
        "".to_string(),
        "vidi1".to_string(),
        "vidi2".to_string(),
        "VIDI101".to_string(),
        "vidi101".to_string(),
        "vidi101\0".to_string(),
        "vidi101\r\n".to_string(),
        format!("vidi101{}", "0".repeat(63)),          // 70
        format!("vidi101{}", "0".repeat(65)),          // 72
        format!("vidi101{}", "g".repeat(64)),          // non-hex
        format!("vidi102{}", "0".repeat(64)),          // wrong version
        format!("vidi101{}", "AB".repeat(32)),         // uppercase hex face
        "vidi1中".to_string(),                          // 8B multibyte
        format!("vidi1{}", "中".repeat(22)),            // 71B multibyte (old panic shape)
        format!("vidi1{}", "é".repeat(33)),            // 71B multibyte
        format!("vidi1{}", "中".repeat(23)),            // 74B multibyte
        format!("vidi101{}", "中".repeat(21)),          // 70B, ASCII ver + multibyte
        format!("vidi101{}\0", "0".repeat(64)),        // NUL suffix
    ]
    .to_vec()
}

fn hex_edge() -> Vec<String> {
    let mut v: Vec<String> = [
        "".to_string(),
        "0".to_string(),
        "00".to_string(),
        "AbCd".to_string(),
        "zz".to_string(),
        "0x".to_string(),
        "00 ".to_string(),
        "0\0".to_string(),
        "中".to_string(),
        "中中".to_string(),   // even multibyte (historical panic shape)
        "a中b中".to_string(), // even multibyte
        "😀中".to_string(),   // odd multibyte
    ]
    .to_vec();
    v.push("ff".repeat(524_288)); // at the hex input cap face
    v.push("aa".repeat(1_048_576)); // 2 MiB
    v
}

fn wire_edge() -> Vec<Vec<u8>> {
    let mut v: Vec<Vec<u8>> = vec![
        Vec::new(),
        vec![0u8],
        vec![0xFF; 12],        // varint runaway
        vec![0xFF; 4096],      // continuation bytes everywhere
        vec![0x80; 128],       // high-bit varint soup
        vec![0u8; TX_MAX_BYTES + 1], // over the wire cap
        b"not a transaction".to_vec(),
    ];
    // valid face, then truncated / trailing-padded faces
    let (sk, pk) = keypair_from_seed(&[3u8; 32]);
    let _ = sk;
    let t = TxV03 {
        htlc: None,
        kind: TX_KIND_SEND,
        from: addr_bytes_of_pk(&pk),
        nonce: 1,
        fee: 0,
        to: addr_bytes_of_pk(&pk),
        amount: 7,
        ops: Vec::new(),
        gov: None,
        challenge: None,
        first_pk: Some(pk.clone()),
        sig: vec![0u8; SIG_LEN],
    };
    let face = encode_tx_v03(&t).unwrap_or_default();
    for cut in [0usize, 1, 4, face.len() / 2, face.len().saturating_sub(1)] {
        v.push(face[..cut].to_vec());
    }
    let mut padded = face.clone();
    padded.push(0xAA); // trailing byte after the standalone face
    v.push(padded);
    let mut bitflip = face.clone();
    let last = bitflip.len() - 1;
    bitflip[last] ^= 0x01; // corrupt the trailing sig bytes
    v.push(bitflip);
    v
}

// ---------------- fuzz families ----------------

/// send-recipient face: addr_valid, then the bin's parse_addr33 mirror.
#[test]
fn fuzz_send_recipient_face() {
    let mut lcg = Lcg::new(0xC7_A0DD);
    let edge = addr_edge();
    let mut edge_ok = 0usize;
    for a in &edge {
        let ok = addr_valid(a).is_ok();
        if ok {
            edge_ok += 1;
        }
        // both faces run on every input, mirroring cmd_online's order
        let _ = parse_addr33_mirror(a);
    }
    let mut oks = 0usize;
    let mut errs = 0usize;
    for i in 0..N_ITER {
        let s = if i % 4 == 0 {
            format!("vidi101{}", rand_str(&mut lcg, 70))
        } else if i % 4 == 1 {
            format!("vidi101{}", rand_hex(&mut lcg, 64))
        } else {
            rand_str(&mut lcg, 24)
        };
        if addr_valid(&s).is_ok() {
            oks += 1;
        } else {
            errs += 1;
        }
        let _ = parse_addr33_mirror(&s);
    }
    eprintln!(
        "[fuzz] addr_valid+parse_addr33: edge={} (ok={edge_ok}) lcg={N_ITER} (ok={oks} err={errs})",
        edge.len()
    );
    assert_eq!(oks + errs, N_ITER);
}

/// pool face: hex_to_bytes on mempool face hex, then decode_tx_v03.
#[test]
fn fuzz_pool_face_decode() {
    let mut lcg = Lcg::new(0xC7_80C1);
    let hedge = hex_edge();
    let mut h_ok = 0usize;
    for h in &hedge {
        if hex_to_bytes(h).is_ok() {
            h_ok += 1;
        }
    }
    let mut oks = 0usize;
    let mut errs = 0usize;
    for _ in 0..N_ITER {
        let s = rand_str(&mut lcg, 64);
        if hex_to_bytes(&s).is_ok() {
            oks += 1;
        } else {
            errs += 1;
        }
    }
    eprintln!(
        "[fuzz] hex_to_bytes: edge={} (ok={h_ok}) lcg={N_ITER} (ok={oks} err={errs})",
        hedge.len()
    );
    assert_eq!(oks + errs, N_ITER);

    // tx wire buffers: hand-crafted edges + fixed-seed LCG buffers
    let wedge = wire_edge();
    let mut w_ok = 0usize;
    for b in &wedge {
        if decode_tx_v03(b).is_ok() {
            w_ok += 1;
        }
    }
    let mut dec_ok = 0usize;
    let mut dec_err = 0usize;
    for i in 0..N_TX_ITER {
        let buf: Vec<u8> = if i % 128 == 127 {
            vec![0xAA; TX_MAX_BYTES + 17] // over-cap face
        } else {
            let n = lcg.below(512);
            (0..n).map(|_| lcg.byte()).collect()
        };
        if decode_tx_v03(&buf).is_ok() {
            dec_ok += 1;
        } else {
            dec_err += 1;
        }
    }
    eprintln!(
        "[fuzz] decode_tx_v03: edge={} (ok={w_ok}) lcg={N_TX_ITER} (ok={dec_ok} err={dec_err})",
        wedge.len()
    );
    assert_eq!(dec_ok + dec_err, N_TX_ITER);
}

/// Identity + signing faces on mutated tx structs: encode/decode/id must
/// agree whenever encode accepts; tx_sign_msg must return, never panic.
#[test]
fn fuzz_tx_struct_faces() {
    let mut lcg = Lcg::new(0xC7_77E0);
    let pk = vec![5u8; PK_LEN];
    let base = TxV03 {
        htlc: None,
        kind: TX_KIND_SEND,
        from: addr_bytes_of_pk(&pk),
        nonce: 0,
        fee: 0,
        to: addr_bytes_of_pk(&pk),
        amount: 1,
        ops: Vec::new(),
        gov: None,
        challenge: None,
        first_pk: Some(pk.clone()),
        sig: vec![0u8; SIG_LEN],
    };
    let mut enc_ok = 0usize;
    let mut enc_err = 0usize;
    let mut rt_checked = 0usize;
    for i in 0..N_TX_ITER {
        let mut t = base.clone();
        t.kind = lcg.byte();
        t.nonce = lcg.next_u64();
        t.fee = lcg.next_u64();
        t.amount = lcg.next_u64();
        match lcg.below(3) {
            0 => t.sig = Vec::new(),
            1 => t.sig = vec![7u8; SIG_LEN],
            _ => t.sig = vec![9u8; lcg.below(40)],
        }
        match lcg.below(3) {
            0 => t.first_pk = None,
            1 => t.first_pk = Some(vec![1u8; PK_LEN]),
            _ => t.first_pk = Some(vec![2u8; lcg.below(16)]),
        }
        // occasionally attach garbage batch ops
        if i % 8 == 7 {
            for _ in 0..(1 + lcg.below(4)) {
                let mut to = [0u8; 33];
                for b in to.iter_mut() {
                    *b = lcg.byte();
                }
                if i % 16 == 15 {
                    to[0] = 0x01; // sometimes a well-formed version byte
                }
                t.ops.push(BatchOp::Send {
                    to,
                    amount: lcg.next_u64(),
                });
            }
        }
        let msg = tx_sign_msg(&t);
        let _ = msg; // must return, never panic
        match encode_tx_v03(&t) {
            Ok(face) => {
                enc_ok += 1;
                let Ok(back) = decode_tx_v03(&face) else {
                    panic!("anything encode_tx_v03 accepts must decode");
                };
                assert_eq!(back, t, "encode/decode must roundtrip losslessly");
                assert_eq!(
                    tx_id_v03(&t),
                    tx_id_v03(&back),
                    "tx id must be identical across the roundtrip"
                );
                rt_checked += 1;
            }
            Err(_) => {
                enc_err += 1;
            }
        }
    }
    eprintln!(
        "[fuzz] tx-struct faces: lcg={N_TX_ITER} (enc_ok={enc_ok} enc_err={enc_err} roundtrips={rt_checked})"
    );
    assert_eq!(enc_ok + enc_err, N_TX_ITER);
    assert!(rt_checked > 0, "the corpus must contain accepted encodings");
}

/// The tVIDI amount face (parse_amount mirror): hostile strings must return.
#[test]
fn fuzz_amount_face() {
    let mut lcg = Lcg::new(0xC7_A0A7);
    let edge = [
        "", "1", "12.5", "0", "-0", "-1", "+1", "1e3", "1e-3", "1e-30", "5e-324",
        "1e30", "1e309", "-1e309", "nan", "NaN", "-nan", "inf", "-inf", "infinity",
        "Infinity", "abc", "1,5", "1_000", "١٢", "0x10", "1.2.3", " 1", "1 ",
        "18446744073709551615", "18446744073709551616", "1e", "e1", "--1", "1-",
        "\0", "1\0", "中", "1中",
    ];
    let mut edge_ok = 0usize;
    for a in edge {
        if parse_amount_mirror(a).is_ok() {
            edge_ok += 1;
        }
    }
    let mut oks = 0usize;
    let mut errs = 0usize;
    for _ in 0..N_NUM_ITER {
        let s = if lcg.below(2) == 0 {
            rand_num(&mut lcg, 24)
        } else {
            rand_str(&mut lcg, 16)
        };
        if parse_amount_mirror(&s).is_ok() {
            oks += 1;
        } else {
            errs += 1;
        }
    }
    eprintln!(
        "[fuzz] parse_amount: edge={} (ok={edge_ok}) lcg={N_NUM_ITER} (ok={oks} err={errs})",
        edge.len()
    );
    assert_eq!(oks + errs, N_NUM_ITER);
}

/// Identity faces on arbitrary pk slices: addr_bytes_of_pk / addr_str must
/// return for any input length (empty, huge, garbage).
#[test]
fn fuzz_identity_faces() {
    let mut lcg = Lcg::new(0xC7_11D0);
    let mut lens = vec![0usize, 1, 31, 32, 33, 2591, 2592, 2593, 65536];
    for _ in 0..256 {
        lens.push(lcg.below(4096));
    }
    for n in lens {
        let pk: Vec<u8> = (0..n).map(|_| lcg.byte()).collect();
        let a = addr_bytes_of_pk(&pk); // any slice must produce the 33B face
        assert_eq!(a.len(), 33);
        assert_eq!(a[0], 0x01);
        let disp = addr_str(&a);
        assert_eq!(disp.len(), 71);
        assert!(disp.starts_with("vidi101"));
    }
}

// ---------------- tier 3: valid-input control group ----------------

/// The honest face must keep working end to end: canonical address accepted
/// on both faces; correct hex decodes byte-exactly; a real encoded tx face
/// decodes identically with a stable id; exact amounts parse exactly.
#[test]
fn control_valid_inputs_stay_accepted() {
    let a = canonical_addr(9);
    assert_eq!(a.len(), 71);
    assert!(addr_valid(&a).is_ok(), "canonical address must stay accepted");
    let a33 = parse_addr33_mirror(&a);
    assert!(a33.is_ok(), "canonical address must decode to the wire face");
    let a33 = a33.unwrap();
    assert_eq!(a33.len(), 33);
    assert_eq!(a33[0], 0x01);

    let s: [u8; 32] = std::array::from_fn(|i| (i as u8).wrapping_add(9));
    let (_sk, pk) = keypair_from_seed(&s);
    assert_eq!(a33, addr_bytes_of_pk(&pk), "wire face binds the key");

    let Ok(empty) = hex_to_bytes("") else {
        panic!("empty hex must decode");
    };
    assert!(empty.is_empty());
    let Ok(mixed) = hex_to_bytes("0Ff0") else {
        panic!("mixed-case hex must decode");
    };
    assert_eq!(mixed, vec![0x0F, 0xF0]);
    let pk_hex = tnet_core::tx::hex(&pk);
    let Ok(round) = hex_to_bytes(&pk_hex) else {
        panic!("pk hex must decode");
    };
    assert_eq!(round, pk, "pk hex roundtrip");

    let t = TxV03 {
        htlc: None,
        kind: TX_KIND_SEND,
        from: addr_bytes_of_pk(&pk),
        nonce: 4,
        fee: 0,
        to: addr_bytes_of_pk(&vec![6u8; PK_LEN]),
        amount: 1_500_000_000,
        ops: Vec::new(),
        gov: None,
        challenge: None,
        first_pk: Some(pk.clone()),
        sig: vec![1u8; SIG_LEN],
    };
    let face = encode_tx_v03(&t).unwrap_or_else(|_| panic!("valid tx must encode"));
    let back = decode_tx_v03(&face).unwrap_or_else(|_| panic!("valid face must decode"));
    assert_eq!(back, t);
    assert_eq!(tx_id_v03(&t), tx_id_v03(&back));
    let msg = tx_sign_msg(&t);
    assert!(msg.is_ok(), "valid tx must produce a sign message");

    assert_eq!(parse_amount_mirror("12.5").unwrap(), 12_500_000_000);
    assert_eq!(parse_amount_mirror("0").unwrap(), 0);
    assert!(parse_amount_mirror("-1").is_err());
    assert!(parse_amount_mirror("abc").is_err());
}
