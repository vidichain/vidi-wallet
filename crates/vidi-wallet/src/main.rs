//! vidi-wallet — post-quantum wallet CLI for the VIDI testnet.
//!
//! Keys and addresses are ML-DSA-87 (FIPS 204) only. The transaction surface
//! is the v0.3 face: `send` / `lock` / `unlock` are built as `TxV03`
//! (33-byte address v2 forms, single nonce, first-spend pk witness), signed
//! over `tx_sign_msg` and submitted to a v0.3 node (`vidid-genesis`) through
//! the `submit` RPC as `encode_tx_v03` hex. Older nodes reject the v0.3 face
//! by design — fail-closed; the v0.2 face (pk-hex from, JSON tx objects) is
//! gone, hard cut, no dual-read.
//!
//! Usage:
//!   vidi-wallet keygen \<key-file>                     generate a key (refuses to overwrite)
//!   vidi-wallet show \<key-file>                       address + public-key fingerprint
//!   vidi-wallet balance \<key-file> \<node>             address balance / lock / nonce
//!   vidi-wallet send \<key-file> \<node> \<to> \<tVIDI>   transfer to a vidi1… address
//!   vidi-wallet lock \<key-file> \<node> \<tVIDI>        submit a stake-lock transaction
//!   vidi-wallet unlock \<key-file> \<node> \<tVIDI>      submit a stake-unlock transaction
//!   vidi-wallet claim \<key-file> \<node>               claim mining escrow (seal submit; free)
//!   vidi-wallet gov-propose \<key-file> \<node> <param> \<bps>   propose a governance parameter change
//!   vidi-wallet gov-vote \<key-file> \<node> \<proposal-hex32> <yes|no>  vote on an open proposal
//!   vidi-wallet gov-challenge \<key-file> \<node> <evidence.json>  submit vouch-equivocation evidence
//!
//! `<node>` is the node RPC endpoint (host:port), e.g. 127.0.0.1:19511.
//! `<param>` is one of `vouch-slash-bps` / `challenger-share-bps` /
//! `missed-vouch-penalty-bps` or an id `0|1|2`; the bps value and the id are
//! judged by the chain's own function through the SDK builder (fail-closed,
//! the CLI never re-implements a judgment). Governance transactions are
//! refused by the node verbatim until the governance activation height is
//! set — the wallet builds and submits them all the same, and prints the
//! node's refusal word for word. Testnet tokens have no value.
//!
//! The escrow claim face (`claim`): the wallet reads the account's
//! outstanding mining escrow from the `acct` face's additive `escrow_list`
//! field (one `[height, amount]` pair per accepted own block), partitions it
//! against the burn window (an entry whose height sits more than
//! ESCROW_WINDOW below the tip would be burned), groups the claimable
//! heights into seal ranges a `validate_seal` accepts (at most SEAL_RUN_MAX
//! entries per seal, span at most ESCROW_WINDOW, never crossing a sealed
//! height — the `{"mine"}` face's `sealed` list is the DoubleSeal wall),
//! rebuilds each seal through the tnet-core faces only (seal_leaf +
//! merkle_root + SealV03 + sign_seal) and submits it over the
//! `{"seal":{"face":"<hex>"}}` RPC. Seals carry no fee field — claiming is
//! free, and no nonce is spent. Both the `escrow_list` field and the
//! `{"seal"}` verb need the claim-transport node build (v0.4.0 line);
//! against an older node the command says so honestly and exits without
//! spinning or retrying.

// Copyright 2026 The VIDI Project Authors
// SPDX-License-Identifier: Apache-2.0
// Licensed under the Apache License, Version 2.0 — see the LICENSE file
// shipped alongside this crate. You may not use this file except in
// compliance with the License.
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::Path;
use zeroize::{Zeroize, Zeroizing};

fn main() {
    // args_os, not args: a non-Unicode argv token (unpaired UTF-16 on
    // Windows) used to panic inside args() with a raw exit-101 face —
    // the one untyped entry into argument handling. Refuse it typed.
    let mut args: Vec<String> = Vec::new();
    for a in std::env::args_os().skip(1) {
        match a.into_string() {
            Ok(s) => args.push(s),
            Err(_) => {
                eprintln!("vidi-wallet: argument is not valid Unicode — refused");
                usage();
            }
        }
    }
    if args.len() < 2 {
        usage();
    }
    let cmd = args[0].clone();
    let key_file = Path::new(&args[1]);
    // The key-file slot takes no flags — `keygen --bogus` used to
    // silently WRITE a key file named "--bogus" (exit 0) and `show --bogus`
    // to read one. A flag-shaped token here is refused loudly.
    if args[1].starts_with("--") {
        flag_in_positional(&args[1]);
    }
    // A Windows reserved device name is not a file: a key "written" to NUL
    // vanishes, and CON echoes. Refuse it on the key-face exit code before
    // any generate/harden step can touch it.
    if key_path_is_device(key_file) {
        eprintln!(
            "vidi-wallet: refusing a Windows reserved device name as the key file: {}",
            key_file.display()
        );
        std::process::exit(4);
    }
    match cmd.as_str() {
        // Exact arity: a surplus argument used to be dropped silently
        // (keygen/show ignored it), the same class the online verbs refuse.
        "keygen" => {
            if args.len() != 2 {
                usage();
            }
            cmd_keygen(key_file)
        }
        "show" => {
            if args.len() != 2 {
                usage();
            }
            cmd_show(key_file)
        }
        "sign-file" => {
            if args.len() != 3 {
                usage();
            }
            if args[2].starts_with("--") {
                flag_in_positional(&args[2]);
            }
            cmd_sign_file(key_file, Path::new(&args[2]));
        }
        "balance" | "send" | "lock" | "unlock" | "claim" => cmd_online(&cmd, key_file, &args[2..]),
        "gov-propose" | "gov-vote" | "gov-challenge" => cmd_online(&cmd, key_file, &args[2..]),
        "htlc-create" | "htlc-claim" | "htlc-refund" => cmd_online(&cmd, key_file, &args[2..]),
        _ => usage(),
    }
}

/// A flag-shaped token reached a positional slot — refuse loudly
/// with the usage face (exit 2, the same family as an unknown verb).
fn flag_in_positional(a: &str) -> ! {
    eprintln!("vidi-wallet: unknown flag {a}");
    usage()
}

/// Windows reserved device names target hardware, not files. A key path whose
/// final component is one (plain or dotted, case-insensitive) is refused on
/// Windows; on Unix these are ordinary file names.
#[cfg(windows)]
fn key_path_is_device(p: &Path) -> bool {
    let Some(name) = p.file_name().and_then(|s| s.to_str()) else {
        return false;
    };
    let base = name.split('.').next().unwrap_or("").to_ascii_lowercase();
    matches!(
        base.as_str(),
        "con"
            | "prn"
            | "aux"
            | "nul"
            | "com1"
            | "com2"
            | "com3"
            | "com4"
            | "com5"
            | "com6"
            | "com7"
            | "com8"
            | "com9"
            | "lpt1"
            | "lpt2"
            | "lpt3"
            | "lpt4"
            | "lpt5"
            | "lpt6"
            | "lpt7"
            | "lpt8"
            | "lpt9"
    )
}

#[cfg(not(windows))]
fn key_path_is_device(_p: &Path) -> bool {
    false
}

fn usage() -> ! {
    eprintln!(
        "usage: vidi-wallet <command> <key-file> [args…]\n\
         \x20 keygen  <key-file>\n\
         \x20 show    <key-file>\n\
         \x20 balance <key-file> <node>\n\
         \x20 send    <key-file> <node> <to-vidi1-addr> <tVIDI>\n\
         \x20 lock    <key-file> <node> <tVIDI>\n\
         \x20 unlock  <key-file> <node> <tVIDI>\n\
         \x20 claim   <key-file> <node>  claim mining escrow as seals (free — seals carry no fee)\n\
         \x20 htlc-create <key-file> <node> <to-vidi1-addr> <tVIDI> <hash-hex32> <timeout-height>\n\
         \x20 htlc-claim  <key-file> <node> <hash-hex32> <secret-hex32>\n\
         \x20 htlc-refund <key-file> <node> <hash-hex32>\n\
         \x20 gov-propose  <key-file> <node> <param> <bps>\n\
         \x20 gov-vote     <key-file> <node> <proposal-hex32> <yes|no>\n\
         \x20 gov-challenge <key-file> <node> <evidence.json>\n\
         \x20 sign-file <key-file> <file>  detached ML-DSA-87 signature over file bytes (base64)\n\
         node = v0.3 node RPC endpoint (host:port)\n\
         param = vouch-slash-bps | challenger-share-bps | missed-vouch-penalty-bps | 0|1|2"
    );
    std::process::exit(2);
}

/// The platform ACL step for a FRESH key. Windows: refuse to
/// proceed without a real user name and treat a non-zero icacls exit as a
/// hard failure (the old `let _ =` swallowed both, leaving an inherited
/// wide ACL and exit 0). Unix: bytes_save already writes 0600.
#[cfg(windows)]
fn harden_key_acl(path: &Path) -> Result<(), String> {
    let user = match std::env::var("USERNAME") {
        Ok(u) if !u.trim().is_empty() => u,
        _ => {
            return Err(
                "USERNAME env is unset/empty; cannot harden the fresh key ACL".to_string(),
            )
        }
    };
    let st = std::process::Command::new("icacls")
        .arg(path)
        .arg("/inheritance:r")
        .arg("/grant:r")
        .arg(format!("{user}:F"))
        .status()
        .map_err(|e| format!("failed to spawn icacls: {e}"))?;
    if !st.success() {
        return Err(format!("icacls key hardening failed (exit {:?})", st.code()));
    }
    Ok(())
}

#[cfg(unix)]
fn harden_key_acl(_path: &Path) -> Result<(), String> {
    // bytes_save creates the file 0600 on Unix; the self-check below proves it.
    Ok(())
}

/// Harden FIRST (the same discipline as the miner tail), then prove the
/// result through the SAME permission gate every later command uses. A
/// fresh key that is not owner-private is not a usable key.
fn birth_harden_and_check<F, G>(path: &Path, harden: F, check: G) -> Result<(), String>
where
    F: FnOnce(&Path) -> Result<(), String>,
    G: FnOnce(&Path) -> Result<(), String>,
{
    harden(path)?;
    check(path)
}

fn cmd_keygen(key_file: &Path) {
    // The key seed comes from the OS CSPRNG (getrandom) — the old
    // tnet_core::keys::seed_random() hashed clock/pid/exe-path inputs,
    // which is predictable material, not secret. The seed is zeroized
    // right after the keypair expansion and the secret key rides a
    // Zeroizing buffer until it lands in its owner-only file.
    let mut seed32 = [0u8; 32];
    if let Err(e) = getrandom::fill(&mut seed32) {
        eprintln!("vidi-wallet: OS CSPRNG unavailable: {e}");
        std::process::exit(4);
    }
    let (sk, pk) = tnet_core::keys::keypair_from_seed(&seed32);
    seed32.zeroize();
    let sk = Zeroizing::new(sk);
    // Atomic overwrite refusal: create the file EXCLUSIVE and EMPTY.
    // The old exists() pre-check raced — two concurrent keygens both
    // passed it and the second write silently clobbered the first key,
    // orphaning the printed address with no error surfaced. The
    // filesystem enforces the contract now.
    if let Err(e) = tnet_core::keys::bytes_create_exclusive(key_file) {
        if e.kind() == std::io::ErrorKind::AlreadyExists {
            eprintln!(
                "refusing to overwrite existing key file: {}",
                key_file.display()
            );
            std::process::exit(1);
        }
        eprintln!("vidi-wallet: failed to create key file: {e}");
        std::process::exit(4);
    }
    // Harden and verify the ACL on the EMPTY file BEFORE the plaintext
    // key exists — the old order wrote the key first, leaving a window
    // where the fresh key sat under the directory's inherited wide ACL
    // until icacls finished.
    if let Err(e) = birth_harden_and_check(key_file, harden_key_acl, |p| {
        tnet_core::keys::sk_permissions_ok(p).map_err(|e| e.to_string())
    }) {
        // The removal claim must be HONEST: on Windows remove_file can fail
        // (an AV scanner or indexer holding the handle) — claiming "removed"
        // while a wide-ACL key survives on disk would be worse than the bug
        // this message reports. Here the file is still empty, but the same
        // honesty applies to the write-failure path below, where it holds
        // real key bytes.
        let removal = match std::fs::remove_file(key_file) {
            Ok(()) => "the key file was removed".to_string(),
            Err(re) => format!(
                "AND the removal itself failed ({re}) — the fresh key file still sits at {} \
                 and MUST be deleted manually before re-running keygen",
                key_file.display()
            ),
        };
        eprintln!(
            "vidi-wallet: FATAL: fresh key failed its birth permission gate: {e}\n\
             {removal} — fix the ACL tooling/environment and re-run \
             keygen (or place the key where only this user can read it)"
        );
        std::process::exit(4);
    }
    // The file is owner-private; only now do the key bytes touch disk.
    if let Err(e) = tnet_core::keys::bytes_write_existing(key_file, &sk) {
        let removal = match std::fs::remove_file(key_file) {
            Ok(()) => "the key file was removed".to_string(),
            Err(re) => format!(
                "AND the removal itself failed ({re}) — the HALF-WRITTEN key file still \
                 sits at {} and MUST be deleted manually before re-running keygen",
                key_file.display()
            ),
        };
        eprintln!(
            "vidi-wallet: FATAL: failed to write key bytes: {e}\n\
             {removal} — a half-written key never loads (typed refusal), so no \
             funds are at risk; fix the disk condition and re-run keygen"
        );
        std::process::exit(4);
    }
    let addr = tnet_core::keys::addr_of_pk(&pk);
    println!("address: {addr}");
    println!("pk fingerprint: sha256(pk)={}", pk_fingerprint(&pk));
    println!(
        "key written: {} ({} bytes; keep it safe, never commit it)",
        key_file.display(),
        sk.len()
    );
}

fn require_private(key_file: &Path) {
    if let Err(e) = tnet_core::keys::sk_permissions_ok(key_file) {
        eprintln!("SECURITY: {e}");
        std::process::exit(4);
    }
}

/// Detached ML-DSA-87 signature over a file's raw bytes (release manifests,
/// audit artifacts). Output: signer key fingerprint + base64 signature.
fn cmd_sign_file(key_file: &Path, file: &Path) {
    require_private(key_file);
    // The secret key lives in a Zeroizing buffer for the whole
    // command (zeroized on drop, every exit path).
    let sk = match tnet_core::keys::sk_load(key_file) {
        Ok(k) => Zeroizing::new(k),
        Err(e) => {
            eprintln!("vidi-wallet: failed to read key file: {e}");
            std::process::exit(4);
        }
    };
    let (_addr, pk) = match tnet_core::keys::addr_of_sk(&sk) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("vidi-wallet: invalid key file: {e}");
            std::process::exit(4);
        }
    };
    let data = match std::fs::read(file) {
        Ok(d) => d,
        Err(e) => {
            eprintln!("vidi-wallet: failed to read input file: {e}");
            std::process::exit(4);
        }
    };
    let sig = match tnet_core::keys::sign_checked(&sk, &pk, &data) {
        Ok(s) => s,
        Err(tnet_core::keys::SignError::SelfVerifyFailed) => {
            eprintln!("FATAL: self-verify failed");
            std::process::exit(3);
        }
        Err(e) => {
            eprintln!("signing failed: {e}");
            std::process::exit(2);
        }
    };
    const TBL: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut b64 = String::with_capacity(sig.len().div_ceil(3) * 4);
    let mut i = 0;
    while i < sig.len() {
        let b0 = sig[i] as u32;
        let b1 = *sig.get(i + 1).unwrap_or(&0) as u32;
        let b2 = *sig.get(i + 2).unwrap_or(&0) as u32;
        let n = (b0 << 16) | (b1 << 8) | b2;
        let rem = (sig.len() - i).min(3);
        for k in 0..4 {
            if k <= rem {
                b64.push(TBL[((n >> (18 - k * 6)) & 63) as usize] as char);
            } else {
                b64.push('=');
            }
        }
        i += 3;
    }
    println!("signer_pk_sha256_16={}", pk_fingerprint(&pk));
    println!("signature_b64={b64}");
}

fn cmd_show(key_file: &Path) {
    require_private(key_file);
    // The secret key lives in a Zeroizing buffer for the whole
    // command (zeroized on drop, every exit path).
    let sk = match tnet_core::keys::sk_load(key_file) {
        Ok(k) => Zeroizing::new(k),
        Err(e) => {
            eprintln!("vidi-wallet: failed to read key file: {e}");
            std::process::exit(4);
        }
    };
    let (addr, pk) = match tnet_core::keys::addr_of_sk(&sk) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("vidi-wallet: invalid key file: {e}");
            std::process::exit(4);
        }
    };
    println!("address: {addr}");
    println!("pk fingerprint: sha256(pk)={}", pk_fingerprint(&pk));
}

fn cmd_online(cmd: &str, key_file: &Path, rest: &[String]) {
    // Every slot after the verb is positional (node/to/amount/…)
    // — there is no legal flag anywhere in `rest`, so a flag-shaped token is
    // refused loudly instead of landing in a slot (where it used to surface
    // as "bad recipient" / "bad amount" / a silent tip-of-0 face).
    if let Some(f) = rest.iter().find(|a| a.starts_with("--")) {
        flag_in_positional(f);
    }
    // Exact arity per verb: surplus positionals used to be silently
    // dropped (`send k n addr 5 7` sent 5 and ignored 7 — a paste or
    // script error masked by an exit-0 success face). Missing args keep
    // the usage() face; surplus args now get it too. Counts INCLUDE the
    // node slot (rest[0]).
    let arity = match cmd {
        "balance" | "claim" => 1,
        "lock" | "unlock" => 2,
        "gov-challenge" => 2,
        "htlc-refund" => 2,
        "htlc-claim" => 3,
        "send" => 3,
        "gov-propose" | "gov-vote" => 3,
        "htlc-create" => 5,
        _ => unreachable!(),
    };
    if rest.len() != arity {
        usage();
    }
    require_private(key_file);
    let node = match rest.first() {
        Some(n) => n.as_str(),
        None => usage(),
    };
    // The secret key lives in a Zeroizing buffer for the whole
    // command (zeroized on drop, every exit path).
    let sk = match tnet_core::keys::sk_load(key_file) {
        Ok(k) => Zeroizing::new(k),
        Err(e) => {
            eprintln!("vidi-wallet: failed to read key file: {e}");
            std::process::exit(4);
        }
    };
    let (_addr, pk) = match tnet_core::keys::addr_of_sk(&sk) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("vidi-wallet: invalid key file: {e}");
            std::process::exit(4);
        }
    };
    // v0.3 identity: `from` is the 33-byte address v2 binary (ADDR_LEN=33 —
    // the v0.2 wire face carried the full pk hex; that format is abolished,
    // so every address buffer below is 33 bytes, never 32). The vidi1…
    // display string is unchanged (addr_str == keys::addr_of_pk).
    let from = tnet_core::v03::addr_bytes_of_pk(&pk);
    let from_hex66 = tnet_core::tx::hex(&from); // acct RPC parameter (66 hex chars)
    let addr = tnet_core::v03::addr_str(&from);

    match cmd {
        "balance" => {
            let tip = rpc(node, serde_json::json!({"tip": null}));
            // A malformed tip is version drift → typed refusal; a
            // transport failure degrades with the loud note face below
            // (read-only command, pinned exit-0 degrade face).
            if tip.get("rpc_err").is_some() {
                eprintln!(
                    "warning: tip unavailable ({})",
                    tip["rpc_err"].as_str().unwrap_or("?")
                );
            } else {
                let h = tip["tip"]["height"].as_u64();
                let hash = tip["tip"]["hash"].as_str();
                match (h, hash) {
                    (Some(h), Some(hash)) => println!("chain tip: {h} ({hash})"),
                    _ => {
                        eprintln!("FATAL: node status answer has no usable tip — refusing to render 0");
                        std::process::exit(1);
                    }
                }
            }
            println!("address: {addr}");
            let acct = rpc(node, serde_json::json!({"acct": {"a": from_hex66}}));
            match acct["acct"].as_object() {
                Some(a) => {
                    // The display path gets the SAME typed gate as the tx
                    // path: a present acct object with missing/mistyped
                    // decision fields used to render as concrete zeros
                    // ("balance: 0.00 tVIDI" against a funded address) —
                    // a wrong answer printed as fact. Fields are read via
                    // .get(): Map indexing PANICS on a missing key, and a
                    // missing field is exactly the shape this gate exists
                    // for.
                    let bal = a.get("balance").and_then(|v| v.as_u64());
                    let locked = a.get("locked").and_then(|v| v.as_u64());
                    let nonce = a.get("nonce").and_then(|v| v.as_u64());
                    let registered = a.get("registered").and_then(|v| v.as_bool());
                    if bal.is_none() || locked.is_none() || nonce.is_none() || registered.is_none()
                    {
                        eprintln!(
                            "FATAL: node acct answer has missing/mistyped balance/locked/nonce/registered \
                             fields — refusing to render zeros (version drift?)"
                        );
                        std::process::exit(1);
                    }
                    println!("balance: {} tVIDI", fmt_atoms(bal.unwrap()));
                    println!("locked:  {} tVIDI", fmt_atoms(locked.unwrap()));
                    // v0.3 has no "pending": a single per-account nonce, and a
                    // tx is valid only when its nonce equals the used nonce.
                    println!(
                        "used nonce: {} (next tx must use exactly this nonce)",
                        nonce.unwrap()
                    );
                    println!(
                        "registered: {}",
                        if registered.unwrap() {
                            "yes"
                        } else {
                            "no (first spend must carry the public key)"
                        }
                    );
                }
                None => println!(
                    "note: node gave no acct answer ({}); balances are otherwise \
                     verified by ledger replay",
                    acct["err"].as_str().unwrap_or("no response")
                ),
            }
        }
        "send" => {
            let to = match rest.get(1) {
                Some(v) => v.as_str(),
                None => usage(),
            };
            let tvidi = match rest.get(2) {
                Some(v) => v.as_str(),
                None => usage(),
            };
            let amount = parse_amount(tvidi).unwrap_or_else(|e| {
                eprintln!("bad amount: {e}");
                std::process::exit(2);
            });
            if amount == 0 {
                // The node accepts a 0-amount send/lock (and charges the
                // fee): a signed no-op that burns a nonce. Refuse locally.
                eprintln!("amount must be positive");
                std::process::exit(2);
            }
            if let Err(e) = tnet_core::tx::addr_valid(to) {
                eprintln!("bad recipient: {e}");
                std::process::exit(2);
            }
            let to33 = match parse_addr33(to) {
                Ok(a) => a,
                Err(e) => {
                    eprintln!("bad recipient: {e}");
                    std::process::exit(2);
                }
            };
            // The display format carries no checksum, so the last
            // human defense against a one-character typo is an echo the
            // user can compare against the source. It rides stderr (the
            // stdout face is pinned by the send e2e) and lands BEFORE
            // any network touch — visible while the tx is being built.
            eprintln!("to: {to}");
            let (nonce, registered, _balance) = acct_state(node, &from_hex66);
            if !submit_tx(
                node,
                &sk,
                &pk,
                tnet_core::v03::TxV03 {
                    htlc: None,
                    kind: tnet_core::v03::TX_KIND_SEND,
                    from,
                    nonce,
                    fee: 0, // fail-closed to zero until the Forks table activates fees
                    to: to33,
                    amount,
                    ops: Vec::new(),
                    gov: None,
                    challenge: None,
                    // First-spend witness (SPEC-3): an unregistered address
                    // must carry its pk inline; a registered one omits it.
                    first_pk: if registered { None } else { Some(pk.clone()) },
                    sig: Vec::new(),
                },
                cmd,
                &format!("{tvidi} tVIDI"),
            ) {
                // the node refused the tx — the reason was printed verbatim;
                // surface it in the exit code (the README exit-1 contract —
                // the gov path has done this since it landed)
                std::process::exit(1);
            }
        }
        "lock" | "unlock" => {
            let tvidi = match rest.get(1) {
                Some(v) => v.as_str(),
                None => usage(),
            };
            let amount = parse_amount(tvidi).unwrap_or_else(|e| {
                eprintln!("bad amount: {e}");
                std::process::exit(2);
            });
            if amount == 0 {
                eprintln!("amount must be positive");
                std::process::exit(2);
            }
            let (nonce, registered, _balance) = acct_state(node, &from_hex66);
            if !submit_tx(
                node,
                &sk,
                &pk,
                tnet_core::v03::TxV03 {
                    htlc: None,
                    kind: if cmd == "lock" {
                        tnet_core::v03::TX_KIND_LOCK
                    } else {
                        tnet_core::v03::TX_KIND_UNLOCK
                    },
                    from,
                    nonce,
                    fee: 0,
                    to: [0u8; 33], // lock/unlock must not carry a recipient
                    amount,
                    ops: Vec::new(),
                    gov: None,
                    challenge: None,
                    first_pk: if registered { None } else { Some(pk.clone()) },
                    sig: Vec::new(),
                },
                cmd,
                &format!("{tvidi} tVIDI"),
            ) {
                // same refusal face as send
                std::process::exit(1);
            }
        }
        "htlc-create" | "htlc-claim" | "htlc-refund" => {
            cmd_htlc(cmd, node, &sk, &pk, from, &from_hex66, rest)
        }
        "claim" => cmd_claim(node, &sk, &pk, from, &from_hex66),
        "gov-propose" | "gov-vote" | "gov-challenge" => {
            cmd_gov(cmd, node, &sk, &pk, &from_hex66, rest)
        }
        _ => unreachable!(),
    }
}

/// The HTLC escrow face: `htlc-create` / `htlc-claim` / `htlc-refund`
/// (tx kinds 7/8/9). A seller locks `amount` for a buyer behind
/// `sha256(secret)` at an absolute timeout height; the buyer claims by
/// revealing the secret strictly before the timeout, the creator refunds
/// at/after it. Local gates mirror the node's admission exactly so a
/// refused escrow fails before any network touch; the shared `submit_tx`
/// face keeps ONE fee/sign/submit implementation (the fee enters the
/// preimage before signing — the same reason send/lock hand-build their
/// tx bodies instead of calling the SDK's pre-signed builders).
fn cmd_htlc(cmd: &str, node: &str, sk: &[u8], pk: &[u8], from: [u8; 33], from_hex66: &str, rest: &[String]) {
    // ---- the 32-byte hash field every verb carries ----
    let hash_idx = match cmd {
        "htlc-create" => 3,
        "htlc-claim" | "htlc-refund" => 1,
        _ => unreachable!(),
    };
    let hash_hex = match rest.get(hash_idx) {
        Some(v) => v.as_str(),
        None => usage(),
    };
    let hash = parse_hash32(hash_hex).unwrap_or_else(|e| {
        eprintln!("bad htlc hash: {e}");
        std::process::exit(2);
    });

    // ---- per-verb fields and the tx body ----
    let (tx_body, label) = match cmd {
        "htlc-create" => {
            let to = match rest.get(1) {
                Some(v) => v.as_str(),
                None => usage(),
            };
            let tvidi = match rest.get(2) {
                Some(v) => v.as_str(),
                None => usage(),
            };
            let amount = parse_amount(tvidi).unwrap_or_else(|e| {
                eprintln!("bad amount: {e}");
                std::process::exit(2);
            });
            if amount == 0 {
                eprintln!("amount must be positive");
                std::process::exit(2);
            }
            if let Err(e) = tnet_core::tx::addr_valid(to) {
                eprintln!("bad recipient: {e}");
                std::process::exit(2);
            }
            let to33 = parse_addr33(to).unwrap_or_else(|e| {
                eprintln!("bad recipient: {e}");
                std::process::exit(2);
            });
            if hash == [0u8; 32] {
                // mirrors the node's admission ("htlc create hash must be
                // nonzero"): a zero-hash escrow could never be claimed
                eprintln!("bad htlc hash: must be nonzero");
                std::process::exit(2);
            }
            let timeout: u64 = match rest.get(4) {
                Some(v) => v.parse().unwrap_or_else(|_| {
                    eprintln!("bad timeout (absolute block height, decimal integer): {v}");
                    std::process::exit(2);
                }),
                None => usage(),
            };
            // window gate mirrors the node's admission exactly:
            // timeout rides (current_height + margin, current_height + max]
            let h = tip_height_tx(node);
            check_htlc_timeout_window(timeout, h).unwrap_or_else(|e| {
                eprintln!("bad timeout: {e}");
                std::process::exit(2);
            });
            // The display address carries no checksum, so every decision
            // input is echoed on stderr (stdout stays machine-readable)
            // BEFORE any network touch — the same typo defense as send.
            eprintln!("to: {to}");
            eprintln!("hash: {hash_hex}");
            eprintln!(
                "timeout: {timeout} (absolute height; claimable strictly before, refundable from)"
            );
            let (nonce, registered, _balance) = acct_state(node, from_hex66);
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
                amount,
                ops: Vec::new(),
                gov: None,
                challenge: None,
                first_pk: if registered { None } else { Some(pk.to_vec()) },
                sig: Vec::new(),
            };
            let short = hash_hex.get(..16).unwrap_or(hash_hex);
            (tx, format!("{tvidi} tVIDI hash {short}"))
        }
        "htlc-claim" => {
            let secret_hex = match rest.get(2) {
                Some(v) => v.as_str(),
                None => usage(),
            };
            let secret = parse_hash32(secret_hex).unwrap_or_else(|e| {
                eprintln!("bad htlc secret: {e}");
                std::process::exit(2);
            });
            // the secret is public the moment it is revealed on-chain;
            // echoing it back lets the operator spot a paste error before
            // the tx is built (stdout stays machine-readable)
            eprintln!("hash: {hash_hex}");
            eprintln!("secret: {secret_hex}");
            let (nonce, registered, _balance) = acct_state(node, from_hex66);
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
                first_pk: if registered { None } else { Some(pk.to_vec()) },
                sig: Vec::new(),
            };
            let short = hash_hex.get(..16).unwrap_or(hash_hex);
            (tx, format!("hash {short}"))
        }
        "htlc-refund" => {
            eprintln!("hash: {hash_hex}");
            let (nonce, registered, _balance) = acct_state(node, from_hex66);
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
                first_pk: if registered { None } else { Some(pk.to_vec()) },
                sig: Vec::new(),
            };
            let short = hash_hex.get(..16).unwrap_or(hash_hex);
            (tx, format!("hash {short}"))
        }
        _ => unreachable!(),
    };

    if !submit_tx(node, sk, pk, tx_body, cmd, &label) {
        // the node refused the tx — the reason was printed verbatim;
        // surface it in the exit code (the README exit-1 contract)
        std::process::exit(1);
    }
}

/// Parse an exact 64-hex-character 32-byte field (the htlc hash / secret).
/// No shorthand: an escrow hash is a commitment — truncation or padding
/// would silently target the wrong lock.
fn parse_hash32(s: &str) -> Result<[u8; 32], String> {
    let b = tnet_core::tx::hex_to_bytes(s).map_err(|e| format!("not valid hex: {e}"))?;
    if b.len() != 32 {
        return Err(format!(
            "expected 64 hex characters (32 bytes), got {} bytes",
            b.len()
        ));
    }
    let mut a = [0u8; 32];
    a.copy_from_slice(&b);
    Ok(a)
}

/// The node's create-timeout window, verbatim: the timeout is an ABSOLUTE
/// block height riding `(h + margin, h + max]` — floor excluded, ceiling
/// included, exactly the state machine's admission face (state_v03 htlc
/// admission). Pure so the unit tests pin it against the same constants.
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

/// The tx-path tip face: the create timeout window is judged against a
/// REAL height, so an unusable tip is typed-fatal (exit 1) — unlike the
/// read-only balance display, which degrades to a note. A tx built
/// against a guessed height could mint a timeout the node refuses (or
/// worse, one it accepts at the wrong boundary).
fn tip_height_tx(node: &str) -> u64 {
    let tip = rpc(node, serde_json::json!({"tip": null}));
    if tip.get("rpc_err").is_some() {
        eprintln!(
            "FATAL: node unreachable: {}",
            tip["rpc_err"].as_str().unwrap_or("?")
        );
        std::process::exit(1);
    }
    match tip["tip"]["height"].as_u64() {
        Some(h) => h,
        None => {
            eprintln!(
                "FATAL: node tip answer has no usable height — refusing to judge \
                 the timeout window against a guessed height"
            );
            std::process::exit(1);
        }
    }
}

/// Nonce + registry + balance lookup for tx construction. Base = the
/// account's used nonce from `acct` (v0.3 single-nonce semantics: `tx.nonce`
/// must equal the used nonce exactly; mempool admission does not check it,
/// block application does — a stale-nonce tx would be pooled and then poison
/// the next block that includes it). The used nonce is offset by this
/// address's txs already in flight, counted by decoding `pool.txs`
/// client-side (v0.3 `acct` has no pending counter). Falls back to the bare
/// used nonce with a loud warning if the pool face is unavailable. The
/// balance rides along for the callers that need it (the governance
/// proposal deposit warning); the transfer commands ignore it.
fn acct_state(node: &str, from_hex66: &str) -> (u64, bool, u64) {
    let acct = rpc(node, serde_json::json!({"acct": {"a": from_hex66}}));
    let a = match acct["acct"].as_object() {
        Some(a) => a,
        None => {
            // Prefer the transport error when it is the cause — "connect
            // failed" surfaced as "no response" sent the user debugging
            // the wrong layer.
            let why = acct["rpc_err"]
                .as_str()
                .or_else(|| acct["err"].as_str())
                .unwrap_or("no response");
            eprintln!("FATAL: no acct answer from node ({why}); cannot pick a nonce");
            std::process::exit(1);
        }
    };
    // The decision fields are TYPED — a node answer whose acct
    // object exists but carries a missing/mistyped nonce or registered flag
    // used to fall back silently (nonce 0 = a stale-nonce tx that poisons
    // the next block; registered=false = a wrong witness). Balance stays a
    // fallback: it feeds only the informational deposit warning.
    let mut nonce = a.get("nonce").and_then(|v| v.as_u64()).unwrap_or_else(|| {
        eprintln!("FATAL: node acct answer has no usable \"nonce\" — refusing to guess 0");
        std::process::exit(1);
    });
    let registered = a.get("registered").and_then(|v| v.as_bool()).unwrap_or_else(|| {
        eprintln!("FATAL: node acct answer has no usable \"registered\" — refusing to guess the witness shape");
        std::process::exit(1);
    });
    let balance = a.get("balance").and_then(|v| v.as_u64()).unwrap_or(0); // informational only (deposit warning)
    match pool_pending(node, from_hex66) {
        Some(pending) => nonce += pending,
        None => eprintln!(
            "warning: pool face unavailable; if another tx of yours is in \
             flight, its nonce may collide with this one"
        ),
    }
    (nonce, registered, balance)
}

/// Count this address's txs sitting in the node mempool, by decoding each
/// `pool.txs` wire hex (standalone encode_tx_v03 faces) and matching `from`.
/// Fail-closed per entry, matching the SDK's `Pool::decoded_txs` discipline:
/// an entry this wallet cannot decode is either a node newer than the
/// wallet or a corrupted/hostile pool face — skipping it would silently
/// undercount the in-flight nonce offset and build a stale-nonce tx (the
/// exact hazard the typed nonce gate above refuses to guess its way into).
/// None = the pool FACE itself is missing/malformed (caller degrades loudly).
fn pool_pending(node: &str, from_hex66: &str) -> Option<u64> {
    let pool = rpc(node, serde_json::json!({"pool": null}));
    let txs = pool["pool"]["txs"].as_array()?;
    let mut pending = 0u64;
    for (i, f) in txs.iter().enumerate() {
        let die_entry = |why: String, detail: &str| -> ! {
            eprintln!(
                "FATAL: pool.txs entry {i} {why} ({detail}) — cannot count the \
                 in-flight nonce offset; refusing to build a tx on a guessed nonce"
            );
            std::process::exit(1);
        };
        let face_hex = f.as_str().unwrap_or_else(|| {
            die_entry("is not a hex string".into(), "wrong JSON type")
        });
        let face = match tnet_core::tx::hex_to_bytes(face_hex) {
            Ok(b) => b,
            Err(e) => die_entry("is not valid hex".into(), &e),
        };
        let t = match tnet_core::v03::decode_tx_v03(&face) {
            Ok(t) => t,
            Err(e) => die_entry("does not decode as a v0.3 tx".into(), &e),
        };
        if tnet_core::tx::hex(&t.from) == from_hex66 {
            pending += 1;
        }
    }
    Some(pending)
}

fn submit_tx(
    node: &str,
    sk: &[u8],
    pk: &[u8],
    mut tx: tnet_core::v03::TxV03,
    cmd: &str,
    label: &str,
) -> bool {
    // The fee comes from the node's {"status"} face via the
    // SDK's uniform formula (base_fee 0 = fees inactive = the legacy 0; else
    // the worst-case schedule walk with 2 blocks of headroom, fixed-point
    // over the fee's own varint length). The helper leaves the FINAL fee in
    // the tx — the preimage input — so signing below covers it.
    let status = rpc(node, serde_json::json!({"status": null}));
    let _fee = match vidi_sdk::TxBuilder::fee_from_status(&status, &mut tx, 2) {
        Ok(f) => f,
        Err(e) => {
            eprintln!("FATAL: fee intake failed: {e}");
            std::process::exit(2);
        }
    };
    // Deterministic rnd=0 signing with mandatory self-verify over the v0.3
    // sign message (chain_id || DOMAIN_TX || body); SelfVerifyFailed is fatal
    // (exit code 3) — never submit an unverifiable tx.
    let msg = match tnet_core::v03::tx_sign_msg(&tx) {
        Ok(m) => m,
        Err(e) => {
            eprintln!("FATAL: transaction construction failed: {e}");
            std::process::exit(2);
        }
    };
    let sig = match tnet_core::keys::sign_checked(sk, pk, &msg) {
        Ok(s) => s,
        Err(tnet_core::keys::SignError::SelfVerifyFailed) => {
            eprintln!("FATAL: self-verify failed on transaction signature; refusing to submit");
            std::process::exit(3);
        }
        Err(e) => {
            eprintln!("signing failed: {e}");
            std::process::exit(2);
        }
    };
    if std::env::var("TN_WALLET_PARANOID").is_ok() {
        // paranoid mode: deterministic signing must reproduce the same bytes
        let again = match tnet_core::keys::sign_checked(sk, pk, &msg) {
            Ok(s) => s,
            Err(_) => std::process::exit(3),
        };
        if again != sig {
            eprintln!("FATAL: paranoid double-sign mismatch; refusing to submit");
            std::process::exit(3);
        }
    }
    tx.sig = sig;
    submit_signed_tx(node, &tx, cmd, label)
}

/// The submit-and-report face every command shares: encode the
/// canonical wire face, compute the id, one submit RPC, the outcome line.
/// Prints exactly the historical formats — the transfer commands' output
/// faces are pinned by the send e2e and must not move a byte. Returns true
/// when the tx is in the pool (accepted or duplicate); false = the node
/// refused it (the reason is printed verbatim). Exit codes: a refused tx
/// exits 1 on EVERY path (the gov path always did; the
/// transfer commands used to return 0 after printing `rejected:` — the
/// README exit-1 contract is now honored everywhere).
fn submit_signed_tx(node: &str, tx: &tnet_core::v03::TxV03, cmd: &str, label: &str) -> bool {
    // Wire face: hex(encode_tx_v03(..)) ONLY. The node decodes the canonical
    // standalone tx encoding — no JSON tx objects, no bare body bytes.
    let face = match tnet_core::v03::encode_tx_v03(tx) {
        Ok(f) => f,
        Err(e) => {
            eprintln!("FATAL: tx encoding failed: {e}");
            std::process::exit(2);
        }
    };
    let id_hex = match tnet_core::v03::tx_id_v03(tx) {
        Ok(id) => tnet_core::v03::hash_str(&id),
        Err(e) => {
            eprintln!("FATAL: tx id failed: {e}");
            std::process::exit(2);
        }
    };
    let resp: serde_json::Value = rpc(
        node,
        serde_json::json!({"submit": {"tx": tnet_core::tx::hex(&face)}}),
    );
    if resp.get("rpc_err").is_some() {
        eprintln!(
            "node unreachable: {}",
            resp["rpc_err"].as_str().unwrap_or("?")
        );
        std::process::exit(1);
    }
    if resp["ok"].as_bool() == Some(true) {
        let node_id = resp["tx_id"].as_str().unwrap_or(&id_hex);
        let shown = node_id.get(..16).unwrap_or(node_id);
        println!("accepted: {cmd} {label} (tx {shown})");
        return true;
    }
    match resp["err"].as_str() {
        // Not a failure: the tx is already pooled (e.g. a retried submit or a
        // gossip echo). Treat as accepted, never loop retrying a duplicate.
        Some(err) if err.starts_with("duplicate") => {
            println!(
                "already in mempool: {cmd} {label} (tx {})",
                &id_hex[..16]
            );
            true
        }
        Some(err) => {
            println!(
                "rejected: {cmd} {label} (tx {}) err={err}",
                &id_hex[..16]
            );
            false
        }
        None => {
            println!(
                "rejected: {cmd} {label} (tx {}) err=unexpected node response",
                &id_hex[..16]
            );
            false
        }
    }
}

/// The one governance call, fully parsed. Every variant here is
/// decodable WITHOUT the network — the local phase builds it before the
/// first RPC, so malformed arguments die before any packet is sent. The
/// Challenge variant carries the full evidence (the tx body itself is
/// ≈10 KB by protocol shape); the size spread is inherent to the faces.
#[allow(clippy::large_enum_variant)]
enum GovCall {
    Propose { param_id: u8, new_value: u16 },
    Vote { proposal_id: [u8; 32], yes: bool },
    Challenge {
        header_a: tnet_core::v03::HeaderV03,
        vouch_a: tnet_core::v03::VouchV03,
        header_b: tnet_core::v03::HeaderV03,
        vouch_b: tnet_core::v03::VouchV03,
    },
}

/// Build the SDK-signed tx for a parsed call — ONE judgment implementation:
/// wire shapes, parameter texts and the evidence shape gate all live in
/// tnet-core via the SDK builders; this face re-implements nothing.
fn build_gov_tx(
    call: &GovCall,
    sk: &[u8],
    pk: &[u8],
    fee: u64,
    nonce: u64,
    witness: Option<&[u8]>,
) -> Result<tnet_core::v03::TxV03, vidi_sdk::Error> {
    match call {
        GovCall::Propose { param_id, new_value } => {
            vidi_sdk::TxBuilder::gov_propose_v03_with_fee(sk, pk, *param_id, *new_value, fee, nonce, witness)
        }
        GovCall::Vote { proposal_id, yes } => {
            vidi_sdk::TxBuilder::gov_vote_v03_with_fee(sk, pk, proposal_id, *yes, fee, nonce, witness)
        }
        GovCall::Challenge {
            header_a,
            vouch_a,
            header_b,
            vouch_b,
        } => vidi_sdk::TxBuilder::gov_challenge_v03_with_fee(
            sk, pk, header_a, vouch_a, header_b, vouch_b, fee, nonce, witness,
        ),
    }
}

/// The governance transaction face: `gov-propose` / `gov-vote` /
/// `gov-challenge`. Argument parsing and evidence decoding run BEFORE the
/// first RPC (a malformed argument dies locally even when the node is
/// unreachable — the gate precedes the network); the tx is built by the
/// SDK's `*_with_fee` builders and priced by the TWO-PASS pattern: draft at
/// fee 0 → the node's status face prices the draft (its signature voids
/// during pricing — expected, it was never going anywhere) → rebuild with
/// the priced fee → submit. The first-spend witness follows the send rule
/// (carried iff unregistered). The node's own judgments — governance
/// activation, the proposal deposit, open-proposal rules, the equivocation
/// verdict — are the chain's business; a refusal is printed verbatim and
/// this command exits non-zero.
fn cmd_gov(cmd: &str, node: &str, sk: &[u8], pk: &[u8], from_hex66: &str, rest: &[String]) {
    // ---- local phase: everything decidable without the node ----
    let call = match cmd {
        "gov-propose" => {
            let param = match rest.get(1) {
                Some(v) => v.as_str(),
                None => usage(),
            };
            let value = match rest.get(2) {
                Some(v) => v.as_str(),
                None => usage(),
            };
            let param_id = gov_param_id(param).unwrap_or_else(|e| {
                eprintln!("{e}");
                std::process::exit(2);
            });
            let new_value: u16 = value.parse().unwrap_or_else(|_| {
                eprintln!("bad bps value (decimal integer): {value}");
                std::process::exit(2);
            });
            GovCall::Propose { param_id, new_value }
        }
        "gov-vote" => {
            let proposal = match rest.get(1) {
                Some(v) => v.as_str(),
                None => usage(),
            };
            let vote = match rest.get(2) {
                Some(v) => v.as_str(),
                None => usage(),
            };
            let proposal_id = parse_proposal_id(proposal).unwrap_or_else(|e| {
                eprintln!("{e}");
                std::process::exit(2);
            });
            let yes = parse_yes_no(vote).unwrap_or_else(|e| {
                eprintln!("{e}");
                std::process::exit(2);
            });
            GovCall::Vote { proposal_id, yes }
        }
        "gov-challenge" => {
            let path = match rest.get(1) {
                Some(v) => v.as_str(),
                None => usage(),
            };
            let (header_a, vouch_a, header_b, vouch_b) =
                parse_evidence_file(Path::new(path)).unwrap_or_else(|e| {
                    eprintln!("{e}");
                    std::process::exit(2);
                });
            GovCall::Challenge {
                header_a,
                vouch_a,
                header_b,
                vouch_b,
            }
        }
        _ => unreachable!(),
    };

    // ---- network phase: nonce / registry / balance ----
    let (nonce, registered, balance) = acct_state(node, from_hex66);
    if matches!(call, GovCall::Propose { .. })
        && balance < tnet_core::gov::GOV_PROPOSAL_DEPOSIT
    {
        // informational only: the deposit rule is the node's judgment, the
        // wallet never blocks on it
        eprintln!(
            "warning: balance {} tVIDI is below the {} tVIDI proposal deposit; \
             the node will refuse the proposal",
            fmt_atoms(balance),
            fmt_atoms(tnet_core::gov::GOV_PROPOSAL_DEPOSIT)
        );
    }
    // First-spend witness, same rule as send: carried iff unregistered.
    let witness: Option<&[u8]> = if registered { None } else { Some(pk) };

    // ---- two-pass pricing: draft at fee 0, priced off the status face ----
    let mut draft = build_gov_tx(&call, sk, pk, 0, nonce, witness)
        .unwrap_or_else(|e| {
            eprintln!("builder refused: {e}");
            std::process::exit(2);
        });
    let status = rpc(node, serde_json::json!({"status": null}));
    let fee = match vidi_sdk::TxBuilder::fee_from_status(&status, &mut draft, 2) {
        Ok(f) => f,
        Err(e) => {
            eprintln!("FATAL: fee intake failed: {e}");
            std::process::exit(2);
        }
    };
    // the draft's signature is void the moment pricing moves the fee —
    // expected; the submittable tx is the rebuild below
    let tx = build_gov_tx(&call, sk, pk, fee, nonce, witness).unwrap_or_else(|e| {
        eprintln!("builder refused: {e}");
        std::process::exit(2);
    });
    if std::env::var("TN_WALLET_PARANOID").is_ok() {
        // paranoid mode: deterministic builders must rebuild the same bytes
        let again = match build_gov_tx(&call, sk, pk, fee, nonce, witness) {
            Ok(t) => match tnet_core::v03::encode_tx_v03(&t) {
                Ok(f) => f,
                Err(e) => {
                    eprintln!("FATAL: tx encoding failed: {e}");
                    std::process::exit(2);
                }
            },
            Err(_) => std::process::exit(3),
        };
        let face = match tnet_core::v03::encode_tx_v03(&tx) {
            Ok(f) => f,
            Err(e) => {
                eprintln!("FATAL: tx encoding failed: {e}");
                std::process::exit(2);
            }
        };
        if again != face {
            eprintln!("FATAL: paranoid rebuild mismatch; refusing to submit");
            std::process::exit(3);
        }
    }

    println!("fee: {fee} atoms");
    let id_hex = match tnet_core::v03::tx_id_v03(&tx) {
        Ok(id) => tnet_core::v03::hash_str(&id),
        Err(e) => {
            eprintln!("FATAL: tx id failed: {e}");
            std::process::exit(2);
        }
    };
    println!("tx_id: {id_hex}");
    let label = match &call {
        GovCall::Propose { param_id, new_value } => {
            format!("param {param_id} -> {new_value} bps")
        }
        GovCall::Vote { proposal_id, yes } => format!(
            "proposal {} vote {}",
            &tnet_core::v03::hash_str(proposal_id)[..16],
            if *yes { "yes" } else { "no" }
        ),
        GovCall::Challenge { .. } => "equivocation evidence".to_string(),
    };
    if !submit_signed_tx(node, &tx, cmd, &label) {
        // the node refused the tx (e.g. governance not yet activated) —
        // the reason was printed verbatim; surface it in the exit code
        std::process::exit(1);
    }
}

/// Map a governance parameter NAME (or a raw numeric id) to the wire id.
/// The three stable names are translated here; a numeric id passes through
/// UNJUDGED — its validity (and the value's range) is the chain's own
/// function via the SDK builder, verbatim. Anything else is a local
/// refusal before any packet is sent.
fn gov_param_id(s: &str) -> Result<u8, String> {
    match s {
        "vouch-slash-bps" => Ok(tnet_core::gov::GOV_PARAM_VOUCH_SLASH_BPS),
        "challenger-share-bps" => Ok(tnet_core::gov::GOV_PARAM_CHALLENGER_SHARE_BPS),
        "missed-vouch-penalty-bps" => Ok(tnet_core::gov::GOV_PARAM_MISSED_VOUCH_PENALTY_BPS),
        _ => s.parse::<u8>().map_err(|_| {
            format!(
                "unknown gov parameter \"{s}\" (names: vouch-slash-bps | \
                 challenger-share-bps | missed-vouch-penalty-bps, or an id 0|1|2)"
            )
        }),
    }
}

fn parse_proposal_id(s: &str) -> Result<[u8; 32], String> {
    let b = tnet_core::tx::hex_to_bytes(s).map_err(|e| format!("bad proposal id hex: {e}"))?;
    <[u8; 32]>::try_from(b.as_slice())
        .map_err(|_| format!("proposal id must be 32 bytes (64 hex chars), got {} bytes", b.len()))
}

fn parse_yes_no(s: &str) -> Result<bool, String> {
    match s {
        "yes" => Ok(true),
        "no" => Ok(false),
        _ => Err(format!("vote must be \"yes\" or \"no\", got \"{s}\"")),
    }
}

/// The challenge evidence file: a JSON object with EXACTLY the four keys
/// `header_a` / `vouch_a` / `header_b` / `vouch_b`, each a hex-encoded
/// canonical face, decoded with tnet-core's own decoders — the same faces
/// the builder re-encodes into the tx body. A missing key, an extra key,
/// bad hex or a face that does not decode all die locally, before any
/// network or signing.
fn parse_evidence_file(
    path: &Path,
) -> Result<
    (
        tnet_core::v03::HeaderV03,
        tnet_core::v03::VouchV03,
        tnet_core::v03::HeaderV03,
        tnet_core::v03::VouchV03,
    ),
    String,
> {
    use tnet_core::v03::{decode_header_v03, decode_vouch_v03};
    let text = std::fs::read_to_string(path)
        .map_err(|e| format!("cannot read evidence file {}: {e}", path.display()))?;
    let v: serde_json::Value = serde_json::from_str(&text)
        .map_err(|e| format!("evidence file is not valid JSON: {e}"))?;
    let obj = v
        .as_object()
        .ok_or_else(|| "evidence file must be a JSON object".to_string())?;
    const KEYS: [&str; 4] = ["header_a", "vouch_a", "header_b", "vouch_b"];
    for k in KEYS {
        if !obj.contains_key(k) {
            return Err(format!("evidence file missing key \"{k}\""));
        }
    }
    if obj.len() != KEYS.len() {
        let extra: Vec<String> = obj
            .keys()
            .filter(|k| !KEYS.contains(&k.as_str()))
            .cloned()
            .collect();
        return Err(format!(
            "evidence file carries keys beyond the four evidence faces: {extra:?}"
        ));
    }
    let hex_field = |k: &str| -> Result<Vec<u8>, String> {
        let s = obj[k]
            .as_str()
            .ok_or_else(|| format!("evidence key \"{k}\" must be a hex string"))?;
        tnet_core::tx::hex_to_bytes(s).map_err(|e| format!("evidence key \"{k}\" is not valid hex: {e}"))
    };
    let (ha, va, hb, vb) = (
        hex_field("header_a")?,
        hex_field("vouch_a")?,
        hex_field("header_b")?,
        hex_field("vouch_b")?,
    );
    Ok((
        decode_header_v03(&ha).map_err(|e| format!("header_a does not decode: {e}"))?,
        decode_vouch_v03(&va).map_err(|e| format!("vouch_a does not decode: {e}"))?,
        decode_header_v03(&hb).map_err(|e| format!("header_b does not decode: {e}"))?,
        decode_vouch_v03(&vb).map_err(|e| format!("vouch_b does not decode: {e}"))?,
    ))
}

// ---------------- mining-escrow claim face ----------------
//
// `claim <key-file> <node>` — the MANUAL seal submit: the wallet rebuilds
// the miner's outstanding escrow from the chain's own faces and seals it,
// exactly the way vidi-mine's build_seal_hex_range does, but with zero
// miner memory involved. Construction is single-sourced through the
// tnet-core faces (seal_leaf + merkle_root + SealV03 + sign_seal) — the
// CLI re-implements NO judgment the core already owns. The wire contract
// this face targets:
//   {"acct":{"a":"<hex66>"}}  -> acct object with the claim-transport
//       build's additive "escrow_list": [[height, amount], …] (one pair
//       per accepted own block, the state.escrow projection verbatim)
//   {"mine":{"miner":"<hex66>","from":F,"to":T}} -> {"mine":{"pairs":
//       [[h,"<64-hex header hash>"],…],"tip":h,"sealed":[h,…]}} — the
//       chain-authoritative hash source AND the sealed-heights wall
//       (already-covered heights must never re-enter a seal: an overlap
//       with a different root is a DoubleSeal slash, §4.3)
//   {"block":{"h":N}} -> {"block":{"h":N,"face":"<hex>","pruned":…}} —
//       the per-height fallback when the mine face did not answer a
//       height (both faces answer only held rows)
//   {"seal":{"face":"<hex seal>"}} -> {"sealr":{"ok":true,"id":"<hex>"}} |
//       {"sealr":{"ok":false,"err":…}} — the claim transport, riding the
//       action-verb answer convention (the hit/hitr family); nodes without
//       it answer {"err":"unknown rpc"} and the wallet stops honestly (no
//       spin, no retry)
// Seals carry NO fee field and spend NO nonce — claiming is free.

/// The node's `{"mine"}` page cap (genesis.rs mine handler). The escrow
/// window bounds a claimable span at ESCROW_WINDOW+1 heights, far below
/// this cap; the check is the honest typed guard, not a paging loop.
const CLAIM_MINE_PAGE_CAP: u64 = 256;

/// The chain face a seal is built from: header hashes by height plus the
/// sealed-heights wall inside the queried window.
struct MineFace {
    hashes: BTreeMap<u64, [u8; 32]>,
    sealed: Vec<u64>,
}

/// The claim-path tip face: the burn window and the strictly-in-the-past
/// guard are judged against a REAL height, so an unusable tip is typed-fatal
/// (exit 1) — a claim planned against a guessed height could burn escrow or
/// submit a seal the chain refuses.
fn tip_height_for_claim(node: &str) -> u64 {
    let tip = rpc(node, serde_json::json!({"tip": null}));
    if tip.get("rpc_err").is_some() {
        eprintln!(
            "FATAL: node unreachable: {}",
            tip["rpc_err"].as_str().unwrap_or("?")
        );
        std::process::exit(1);
    }
    match tip["tip"]["height"].as_u64() {
        Some(h) => h,
        None => {
            eprintln!(
                "FATAL: node tip answer has no usable height — refusing to judge \
                 the claim window against a guessed height"
            );
            std::process::exit(1);
        }
    }
}

/// Typed parse of the acct face's `escrow_list`: an array of exactly
/// `[height, amount]` u64 pairs, one per outstanding escrow entry. Any
/// other shape is version drift or corruption — refuse, never guess.
fn parse_escrow_entries(v: &serde_json::Value) -> Result<Vec<(u64, u64)>, String> {
    let arr = v
        .as_array()
        .ok_or_else(|| "\"escrow_list\" must be an array of [height, amount] pairs")?;
    let mut out = Vec::with_capacity(arr.len());
    for (i, e) in arr.iter().enumerate() {
        let pair = e
            .as_array()
            .ok_or_else(|| format!("escrow entry {i} must be a [height, amount] pair"))?;
        if pair.len() != 2 {
            return Err(format!(
                "escrow entry {i} must be exactly [height, amount], got {} fields",
                pair.len()
            ));
        }
        let h = pair[0]
            .as_u64()
            .ok_or_else(|| format!("escrow entry {i} height is not a u64"))?;
        let amt = pair[1]
            .as_u64()
            .ok_or_else(|| format!("escrow entry {i} amount is not a u64"))?;
        out.push((h, amt));
    }
    Ok(out)
}

/// Pure partition of the acct escrow entries against the tip (the same
/// boundaries the state machine enforces): heights still inside the burn
/// window AND strictly below the tip are claimable; heights more than
/// ESCROW_WINDOW below the tip would be burned at the next sweep; heights
/// at/above the tip fail the strictly-in-the-past guard. Duplicate entry
/// heights are a node-face corruption (one escrow entry per accepted block
/// by construction) — typed refusal.
fn partition_escrow(
    entries: &[(u64, u64)],
    tip: u64,
) -> Result<(Vec<u64>, Vec<(u64, u64)>, Vec<u64>), String> {
    let mut sorted = entries.to_vec();
    sorted.sort_by_key(|e| e.0);
    let mut claimable = Vec::new();
    let mut burned = Vec::new();
    let mut future = Vec::new();
    for (i, (h, amt)) in sorted.iter().enumerate() {
        if i > 0 && sorted[i - 1].0 == *h {
            return Err(format!(
                "duplicate escrow entry height {h} — node face corruption \
                 (one escrow entry per accepted block by construction)"
            ));
        }
        if *h >= tip {
            future.push(*h);
        } else if tip.saturating_sub(*h) > tnet_core::v03::ESCROW_WINDOW {
            burned.push((*h, *amt));
        } else {
            claimable.push(*h);
        }
    }
    Ok((claimable, burned, future))
}

/// Pure grouping of ascending, unique claimable heights into seal ranges a
/// `validate_seal` accepts: at most SEAL_RUN_MAX entries per seal (the
/// count gate), span at most ESCROW_WINDOW (the bounded-recount gate),
/// and never crossing a `sealed` height (the overlap gate — an accepted
/// seal's range must not be entered again with a different root, that is
/// the DoubleSeal slash). Greedy oldest-first packing: each range takes as
/// many consecutive entries as both caps allow before the wall or a cap
/// closes it. An entry height that is ITSELF sealed is a node-face
/// disagreement (the release sweep would have removed it) — typed refusal.
fn group_seal_ranges(heights: &[u64], sealed: &[u64]) -> Result<Vec<Vec<u64>>, String> {
    let mut walls = sealed.to_vec();
    walls.sort_unstable();
    walls.dedup();
    for &h in heights {
        if walls.binary_search(&h).is_ok() {
            return Err(format!(
                "node faces disagree: escrow entry h={h} is inside a sealed \
                 range — the release sweep should have removed it; refusing to \
                 build a seal over inconsistent faces"
            ));
        }
    }
    let mut groups: Vec<Vec<u64>> = Vec::new();
    let mut cur: Vec<u64> = Vec::new();
    for &h in heights {
        if let Some(&first) = cur.first() {
            if h < first {
                return Err(format!(
                    "claim heights are not ascending (saw h={h} after {first}) — \
                     the caller must sort ascending before grouping"
                ));
            }
            let count_ok = cur.len() as u64 + 1 <= tnet_core::v03::SEAL_RUN_MAX;
            let span = (h - first)
                .checked_add(1)
                .ok_or_else(|| "claim height span overflow".to_string())?;
            let span_ok = span <= tnet_core::v03::ESCROW_WINDOW;
            // wall: any sealed height strictly between the current last and h
            let last = cur[cur.len() - 1];
            let wall_idx = walls.partition_point(|&s| s <= last);
            let walled = wall_idx < walls.len() && walls[wall_idx] < h;
            if !count_ok || !span_ok || walled {
                groups.push(std::mem::take(&mut cur));
            }
        }
        cur.push(h);
    }
    if !cur.is_empty() {
        groups.push(cur);
    }
    Ok(groups)
}

/// Typed parse of the `{"mine"}` answer restricted to the queried window:
/// `pairs` ([height, "64-hex header hash"]) into a lookup map, `sealed`
/// heights normalized (sorted, deduped). Any other shape is refused —
/// the claim never builds a seal without the chain's own wall.
fn parse_mine_face(
    resp: &serde_json::Value,
    from: u64,
    to: u64,
) -> Result<MineFace, String> {
    let why = resp
        .get("err")
        .and_then(|e| e.as_str())
        .or_else(|| resp.get("rpc_err").and_then(|e| e.as_str()))
        .unwrap_or("missing \"mine\" object");
    let m = resp
        .get("mine")
        .and_then(|m| m.as_object())
        .ok_or_else(|| why.to_string())?;
    let pairs = m
        .get("pairs")
        .and_then(|p| p.as_array())
        .ok_or_else(|| "\"mine\" answer has no pairs array")?;
    let mut hashes = BTreeMap::new();
    for (i, p) in pairs.iter().enumerate() {
        let pair = p
            .as_array()
            .ok_or_else(|| format!("mine pair {i} must be a [height, hash] pair"))?;
        if pair.len() != 2 {
            return Err(format!(
                "mine pair {i} must be exactly [height, hash], got {} fields",
                pair.len()
            ));
        }
        let h = pair[0]
            .as_u64()
            .ok_or_else(|| format!("mine pair {i} height is not a u64"))?;
        let hex = pair[1]
            .as_str()
            .ok_or_else(|| format!("mine pair {i} hash is not a hex string"))?;
        let b = tnet_core::tx::hex_to_bytes(hex)
            .map_err(|e| format!("mine pair {i} hash is not valid hex: {e}"))?;
        let hash = <[u8; 32]>::try_from(b.as_slice())
            .map_err(|_| format!("mine pair {i} hash must be 64 hex chars (32 bytes)"))?;
        if h < from || h > to {
            return Err(format!(
                "mine pair {i} answers height {h} outside the queried window \
                 [{from}..={to}]"
            ));
        }
        hashes.insert(h, hash);
    }
    let sealed_raw = m
        .get("sealed")
        .and_then(|s| s.as_array())
        .ok_or_else(|| "\"mine\" answer has no sealed array")?;
    let mut sealed: Vec<u64> = Vec::with_capacity(sealed_raw.len());
    for (i, s) in sealed_raw.iter().enumerate() {
        let h = s
            .as_u64()
            .ok_or_else(|| format!("mine sealed entry {i} is not a u64"))?;
        sealed.push(h);
    }
    sealed.sort_unstable();
    sealed.dedup();
    Ok(MineFace { hashes, sealed })
}

/// The `{"block"}` answer face -> the header hash the seal leaf binds.
/// A full block face decodes through the core's block decoder; a head-only
/// row honestly labeled `"pruned": true` carries the HEADER (the block's
/// full commitment) and decodes through the header decoder — both yield
/// the same sha256(header) notion, checked against the requested height.
fn block_face_response_hash(resp: &serde_json::Value, h: u64) -> Result<[u8; 32], String> {
    if let Some(e) = resp.get("rpc_err").and_then(|e| e.as_str()) {
        return Err(format!("node unreachable: {e}"));
    }
    if let Some(e) = resp.get("err").and_then(|e| e.as_str()) {
        return Err(format!("node refused: {e}"));
    }
    let blk = resp
        .get("block")
        .and_then(|b| b.as_object())
        .ok_or_else(|| "block answer has no \"block\" object")?;
    let face_hex = blk
        .get("face")
        .and_then(|f| f.as_str())
        .ok_or_else(|| "block answer has no \"face\" hex")?;
    let face = tnet_core::tx::hex_to_bytes(face_hex)
        .map_err(|e| format!("block face is not valid hex: {e}"))?;
    let pruned = blk
        .get("pruned")
        .and_then(|p| p.as_bool())
        .unwrap_or(false);
    if pruned {
        let hd = tnet_core::v03::decode_header_v03(&face)
            .map_err(|e| format!("pruned block face does not decode as a header: {e}"))?;
        if hd.height != h {
            return Err(format!(
                "header face answers height {} for requested h={h}",
                hd.height
            ));
        }
        tnet_core::v03::header_hash_v03(&hd)
    } else {
        let b = tnet_core::v03::decode_block_v03(&face)
            .map_err(|e| format!("block face does not decode: {e}"))?;
        if b.header.height != h {
            return Err(format!(
                "block face answers height {} for requested h={h}",
                b.header.height
            ));
        }
        tnet_core::v03::block_hash_v03(&b)
    }
}

/// The header hash for one claimable height: the chain-authoritative mine
/// pair first, the spec's per-block face as the fallback for a height the
/// mine face did not answer. Both faces answer only held rows — a height
/// neither holds fails typed (an archive node is the honest remedy).
fn claim_block_hash(node: &str, h: u64, mine: &MineFace) -> Result<[u8; 32], String> {
    if let Some(&hash) = mine.hashes.get(&h) {
        return Ok(hash);
    }
    let resp = rpc(node, serde_json::json!({"block": {"h": h}}));
    block_face_response_hash(&resp, h).map_err(|e| {
        format!("cannot establish the header hash for h={h} (the seal leaf binds it): {e}")
    })
}

/// One claim seal, built exactly the way the miner builds seals
/// (vidi-mine build_seal_hex_range) but from chain faces: seal_leaf over
/// each covered block's header hash, merkle_root over the leaves, the
/// SealV03 face with the inline pk witness (carries_pk — the seal's own
/// ML-DSA signature is possession of the key, no registry needed), signed
/// through the core's sign_seal. Returns the seal and its wire face.
fn build_claim_seal(
    sk: &[u8],
    pk: &[u8],
    miner: &[u8; 33],
    group: &[u64],
    mine: &MineFace,
    node: &str,
) -> Result<(tnet_core::v03::SealV03, Vec<u8>), String> {
    if group.is_empty() {
        return Err("empty seal group".into());
    }
    let first = group[0];
    let last = group[group.len() - 1];
    if group.len() as u64 > tnet_core::v03::SEAL_RUN_MAX {
        return Err(format!(
            "seal group covers {} entries, above SEAL_RUN_MAX={}",
            group.len(),
            tnet_core::v03::SEAL_RUN_MAX
        ));
    }
    let span = last
        .checked_sub(first)
        .and_then(|d| d.checked_add(1))
        .ok_or_else(|| "claim height span overflow".to_string())?;
    if span > tnet_core::v03::ESCROW_WINDOW {
        return Err(format!(
            "seal span {span} exceeds ESCROW_WINDOW={} (the chain's bounded \
             recount gate would refuse it)",
            tnet_core::v03::ESCROW_WINDOW
        ));
    }
    let mut leaves = Vec::with_capacity(group.len());
    for &h in group {
        let hash = claim_block_hash(node, h, mine)?;
        leaves.push(tnet_core::v03::seal_leaf(h, &hash));
    }
    let mut seal = tnet_core::v03::SealV03 {
        carries_pk: true,
        miner: *miner,
        first_height: first,
        last_height: last,
        count: group.len() as u32,
        block_root: tnet_core::v03::merkle_root(&leaves),
        pk: Some(pk.to_vec()),
        sig: Vec::new(),
    };
    tnet_core::v03::sign_seal(sk, pk, &mut seal)
        .map_err(|e| format!("seal signing failed: {e}"))?;
    let wire = tnet_core::v03::encode_seal_v03(&seal)?;
    Ok((seal, wire))
}

/// The escrow claim command: read the outstanding escrow, partition it
/// against the burn window, group the claimable heights into seal ranges,
/// build and submit one seal per range, one receipt line per seal. Every
/// judgment rides a chain face or a core function — the CLI invents
/// nothing. All key handling reuses the online-verb loading face in
/// cmd_online (Zeroizing buffer, permission gate); no key material is
/// ever printed.
fn cmd_claim(node: &str, sk: &[u8], pk: &[u8], from: [u8; 33], from_hex66: &str) {
    let addr = tnet_core::v03::addr_str(&from);
    let tip = tip_height_for_claim(node);
    eprintln!("claiming mining escrow for: {addr}");
    eprintln!("chain tip: {tip}");
    let acct = rpc(node, serde_json::json!({"acct": {"a": from_hex66}}));
    let a = match acct["acct"].as_object() {
        Some(a) => a,
        None => {
            let why = acct["rpc_err"]
                .as_str()
                .or_else(|| acct["err"].as_str())
                .unwrap_or("no response");
            eprintln!("FATAL: no acct answer from node ({why}); cannot read the escrow entries");
            std::process::exit(1);
        }
    };
    let Some(list_raw) = a.get("escrow_list") else {
        eprintln!(
            "FATAL: this node's acct answer carries no \"escrow_list\" — the \
             per-entry escrow face needs the claim-transport node build \
             (v0.4.0 line); refusing to reconstruct escrow heights by guesswork"
        );
        std::process::exit(1);
    };
    let entries = parse_escrow_entries(list_raw).unwrap_or_else(|e| {
        eprintln!("FATAL: node escrow_list is malformed: {e}");
        std::process::exit(1);
    });
    if entries.is_empty() {
        println!("no escrow entries");
        return;
    }
    // Cross-check the list against the two aggregate projections of the
    // same state the acct face already ships — a disagreement is a node
    // bug the claim must not build on.
    if let Some(sum) = a.get("escrow").and_then(|v| v.as_u64()) {
        let total = entries
            .iter()
            .try_fold(0u64, |acc, (_, amt)| acc.checked_add(*amt))
            .unwrap_or_else(|| {
                eprintln!("FATAL: escrow amounts overflow u64");
                std::process::exit(1);
            });
        if sum != total {
            eprintln!(
                "FATAL: node faces disagree: acct escrow sum {sum} != escrow_list total {total}"
            );
            std::process::exit(1);
        }
    }
    if let Some(n) = a.get("escrow_entries").and_then(|v| v.as_u64()) {
        if n != entries.len() as u64 {
            eprintln!(
                "FATAL: node faces disagree: acct escrow_entries {n} != escrow_list length {}",
                entries.len()
            );
            std::process::exit(1);
        }
    }
    let (claimable, burned, future) = partition_escrow(&entries, tip).unwrap_or_else(|e| {
        eprintln!("FATAL: {e}");
        std::process::exit(1);
    });
    for (h, amt) in &burned {
        eprintln!(
            "note: h={h} ({} tVIDI) sits more than {} blocks below the tip — it \
             would be burned at the next sweep (skipped)",
            fmt_atoms(*amt),
            tnet_core::v03::ESCROW_WINDOW
        );
    }
    for h in &future {
        eprintln!(
            "note: h={h} is not strictly in the past yet — a seal covering it \
             would be refused by the circularity guard (skipped)"
        );
    }
    if claimable.is_empty() {
        eprintln!(
            "no claimable escrow entries: {} would be burned, {} not yet past",
            burned.len(),
            future.len()
        );
        std::process::exit(1);
    }
    // The chain's sealed-range wall: without the mine face the claim
    // refuses to build ANY seal (an unnoticed overlap with a different
    // root is a DoubleSeal slash — the failure mode this guard exists for).
    let q_from = claimable[0];
    let q_to = claimable[claimable.len() - 1];
    let window = q_to
        .checked_sub(q_from)
        .and_then(|d| d.checked_add(1))
        .unwrap_or(0);
    if window > CLAIM_MINE_PAGE_CAP {
        eprintln!(
            "FATAL: claimable window {q_from}..={q_to} spans {window} heights, \
             above the mine-face page cap {CLAIM_MINE_PAGE_CAP}"
        );
        std::process::exit(1);
    }
    let resp = rpc(
        node,
        serde_json::json!({"mine": {"miner": from_hex66, "from": q_from, "to": q_to}}),
    );
    let mine = parse_mine_face(&resp, q_from, q_to).unwrap_or_else(|e| {
        eprintln!(
            "FATAL: no usable \"mine\" answer ({e}) — the claim refuses to build \
             seals without the chain's sealed-range wall (DoubleSeal guard)"
        );
        std::process::exit(1);
    });
    let groups = group_seal_ranges(&claimable, &mine.sealed).unwrap_or_else(|e| {
        eprintln!("FATAL: {e}");
        std::process::exit(1);
    });
    eprintln!(
        "claim plan: {} seal(s) over {} claimable entries ({} sealed height(s) \
         excluded by the wall)",
        groups.len(),
        claimable.len(),
        mine.sealed.len()
    );
    let dry = std::env::var_os("TN_WALLET_CLAIM_DRY").is_some();
    if dry {
        eprintln!(
            "claim dry run: TN_WALLET_CLAIM_DRY is set — seals are built and \
             printed below, nothing is submitted"
        );
    }
    let mut any_refused = false;
    let mut claimed_seals = 0u64;
    let mut claimed_entries = 0u64;
    let mut claimed_atoms = 0u64;
    let mut dry_atoms = 0u64;
    for group in &groups {
        let first = group[0];
        let last = group[group.len() - 1];
        let atoms = entries
            .iter()
            .filter(|(h, _)| group.binary_search(h).is_ok())
            .map(|(_, a)| *a)
            .try_fold(0u64, |acc, a| acc.checked_add(a))
            .unwrap_or_else(|| {
                eprintln!("FATAL: claim amount sum overflow");
                std::process::exit(1);
            });

        let (seal, wire) = match build_claim_seal(sk, pk, &from, group, &mine, node) {
            Ok(v) => v,
            Err(e) => {
                eprintln!("FATAL: seal build failed for h={first}..={last}: {e}");
                std::process::exit(1);
            }
        };
        let our_id = match tnet_core::v03::seal_id_v03(&seal) {
            Ok(id) => tnet_core::v03::hash_str(&id),
            Err(e) => {
                eprintln!("FATAL: seal id failed: {e}");
                std::process::exit(2);
            }
        };
        if dry {
            // dry path: the submit rpc below is unreachable — the built face
            // is printed and the loop moves on before any {"seal"} dial
            dry_atoms = dry_atoms.checked_add(atoms).unwrap_or_else(|| {
                eprintln!("FATAL: claim amount total overflow");
                std::process::exit(1);
            });
            println!(
                "dry: seal id {our_id} h {first}..={last} count {} {} tVIDI face {}",
                group.len(),
                fmt_atoms(atoms),
                tnet_core::tx::hex(&wire)
            );
            continue;
        }
        let resp = rpc(
            node,
            serde_json::json!({"seal": {"face": tnet_core::tx::hex(&wire)}}),
        );
        if resp.get("rpc_err").is_some() {
            eprintln!(
                "node unreachable: {} — the claim submit is the {{\"seal\"}} RPC \
                 (claim-transport node build, v0.4.0 line); not retrying",
                resp["rpc_err"].as_str().unwrap_or("?")
            );
            std::process::exit(1);
        }
        // the ack rides the action-verb convention {"sealr":{"ok","id","err"}}
        // (the hit/hitr family: action faces take the r-suffixed answer);
        // a node without the claim transport answers a top-level
        // {"err":"unknown rpc"} and the wallet stops honestly below
        let sr = resp.get("sealr");
        if sr.and_then(|s| s["ok"].as_bool()) == Some(true) {
            let node_id = sr
                .and_then(|s| s["id"].as_str())
                .unwrap_or(our_id.as_str());
            let shown = node_id.get(..16).unwrap_or(node_id);
            println!(
                "claim ok: seal {shown} h {first}..={last} count {} ({})",
                group.len(),
                fmt_atoms(atoms)
            );
            claimed_seals += 1;
            claimed_entries += group.len() as u64;
            claimed_atoms = claimed_atoms.checked_add(atoms).unwrap_or_else(|| {
                eprintln!("FATAL: claimed amount total overflow");
                std::process::exit(1);
            });
            continue;
        }
        if let Some(sr_v) = sr {
            // a {"sealr"} face with ok:false: the node's own refusal words
            let err = sr_v["err"].as_str().unwrap_or("(ok:false without an err field)");
            println!(
                "claim err: seal {} h {first}..={last} count {} err={err}",
                &our_id[..16],
                group.len()
            );
            any_refused = true;
            continue;
        }
        match resp["err"].as_str() {
            Some(err) if err.contains("unknown rpc") => {
                eprintln!(
                    "FATAL: this node does not answer the {{\"seal\"}} claim \
                     transport — the node must run the claim-transport build \
                     (v0.4.0 line); not retrying the remaining seal(s)"
                );
                std::process::exit(1);
            }
            _ => {
                println!(
                    "claim err: seal {} h {first}..={last} count {} err=unexpected node response",
                    &our_id[..16],
                    group.len()
                );
                any_refused = true;
            }
        }
    }
    if dry {
        println!(
            "dry done: {} seal(s) built {} tVIDI total, nothing submitted",
            groups.len(),
            fmt_atoms(dry_atoms)
        );
        return;
    }
    if claimed_seals > 0 {
        println!(
            "done: {claimed_seals} seal(s) claimed {claimed_entries} entries, {} tVIDI",
            fmt_atoms(claimed_atoms)
        );
    }
    if any_refused {
        std::process::exit(1);
    }
}

/// Parse a `vidi1…` display address into the 33-byte v0.3 binary form
/// (ADDR_LEN=33; every v0.2-era 32-byte address buffer is a trap — this is
/// the only place the display face decodes to bytes). Fail-closed on prefix,
/// hex, length and version byte.
fn parse_addr33(s: &str) -> Result<[u8; 33], String> {
    let body = s
        .strip_prefix("vidi1")
        .ok_or_else(|| "address must start with \"vidi1\"".to_string())?;
    let b = tnet_core::tx::hex_to_bytes(body)?;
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
        return Err(format!(
            "address version byte must be 0x01, got {:#04x}",
            a[0]
        ));
    }
    Ok(a)
}

fn pk_fingerprint(pk: &[u8]) -> String {
    use sha2::Digest as _;
    let h = sha2::Sha256::digest(pk);
    h.iter().take(8).map(|b| format!("{b:02x}")).collect()
}

/// tVIDI (decimal) -> nano-unit atoms, same convention as the node.
/// Amounts parse EXACTLY to atoms (1 unit = 10^9 atoms) by integer
/// arithmetic. Hardened after an audit: the old f64 path silently
/// truncated — `send 2.01` minted an amount ONE NANO SHORT (2.01 * 1e9 as
/// u64) — and saturated absurd inputs (1e30 became u64::MAX). Now:
/// exponent/float syntax is rejected outright, more than 9 fractional
/// digits is rejected (finer than one atom — refuse, never round), and any
/// total beyond the u64 atom supply is rejected.
fn parse_amount(s: &str) -> Result<u64, String> {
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

/// atoms -> "N.MM" tVIDI display string.
fn fmt_atoms(atoms: u64) -> String {
    format!(
        "{}.{:02}",
        atoms / 1_000_000_000,
        (atoms % 1_000_000_000) / 10_000_000
    )
}

/// Newline-delimited JSON RPC over TCP. Any transport failure returns
/// {"rpc_err": …} instead of panicking, so callers can degrade gracefully
/// (an unknown request key would otherwise go unanswered — no response).
/// The response line is bounded at the SDK's RESPONSE_LINE_MAX_BYTES (the
/// same judgment, one constant): the old private copy read unboundedly, so
/// a broken/hostile endpoint streaming without a newline grew the buffer
/// until OOM. Socket option failures are typed like every other transport
/// failure, and a write timeout keeps a stalled node from hanging the CLI.
// ---- node-RPC TLS client face (E6 parity with the pool/miner) ----------
// The wallet dials the node exactly the way the pool does: the node's own
// transport_tls module is path-included so the TLS stack and its pin
// policy are one compiled shape across the family (same rustls/rcgen
// pins). On a non-test network the node RPC is TLS-only on every face
// including localhost (the node's boot face), so a wallet without this
// client face cannot reach the chain at all. Pins come from TN_NODE_PIN
// (comma-separated certificate fingerprint prefixes, sha256 hex16) — the
// node prints its fingerprint on the startup line.
#[path = "../../../../vidi-node/crates/tnet-node/src/transport_tls.rs"]
// the module compiles whole (server face + gossip link included) so the TLS
// stack stays one compiled shape across the family; the wallet only dials,
// so its unused halves are silenced here — the node crate exercises them.
#[allow(dead_code)]
mod node_tls_stack;

static NODE_TLS_FACE: std::sync::OnceLock<Option<std::sync::Arc<rustls::ClientConfig>>> =
    std::sync::OnceLock::new();

fn node_tls_face() -> Option<std::sync::Arc<rustls::ClientConfig>> {
    NODE_TLS_FACE
        .get_or_init(|| {
            let tls_flag = match std::env::var("TN_NODE_TLS") {
                Ok(v) => matches!(v.as_str(), "1" | "true" | "TRUE"),
                // Non-test networks are TLS-only: the default flips with the
                // network identity, exactly like the node's boot face.
                Err(_) => tnet_core::keys::NETWORK != "vidi/test",
            };
            if !tls_flag {
                return None;
            }
            let pins: Vec<String> = std::env::var("TN_NODE_PIN")
                .unwrap_or_default()
                .split(',')
                .map(|p| p.trim().to_string())
                .filter(|p| !p.is_empty())
                .collect();
            let face = match node_tls_stack::client_face(&pins, tnet_core::keys::NETWORK) {
                Ok(f) => f,
                Err(e) => {
                    eprintln!("vidi-wallet FATAL: node TLS client face refused: {e}");
                    std::process::exit(2);
                }
            };
            match face.enforcement {
                node_tls_stack::PinEnforcement::RefuseDial => {
                    eprintln!(
                        "vidi-wallet FATAL: network {} is TLS-only and TN_NODE_PIN is empty — \
                         refusing to dial the node unpinned",
                        tnet_core::keys::NETWORK
                    );
                    std::process::exit(2);
                }
                node_tls_stack::PinEnforcement::WarnAllow => {
                    eprintln!(
                        "vidi-wallet warn: TLS on with empty TN_NODE_PIN (testnet warn-allow; \
                         the pin verifier refuses every peer cert without pins)"
                    );
                }
                node_tls_stack::PinEnforcement::Enforce => {}
            }
            Some(face.config)
        })
        .clone()
}

/// One node-RPC connection: plain TCP with TLS off, pinned TLS 1.3 with the
/// face on (handshake refusal is a typed rpc_err — never a plaintext
/// fallback). The tls variant is intrinsically the bigger face (the rustls
/// connection state); boxing it would heap-allocate every node dial for no
/// benefit.
#[allow(clippy::large_enum_variant)]
enum NodeLink {
    Plain(std::net::TcpStream),
    Tls(rustls::StreamOwned<rustls::ClientConnection, std::net::TcpStream>),
}

impl NodeLink {
    fn set_timeouts(&self, d: std::time::Duration) -> Result<(), ()> {
        match self {
            NodeLink::Plain(s) => {
                s.set_read_timeout(Some(d)).map_err(|_| ())?;
                s.set_write_timeout(Some(d)).map_err(|_| ())
            }
            // The timeout rides the raw socket: rustls owns the framing, the
            // socket owns the clock (the pool face does the same).
            NodeLink::Tls(s) => {
                s.sock.set_read_timeout(Some(d)).map_err(|_| ())?;
                s.sock.set_write_timeout(Some(d)).map_err(|_| ())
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

/// Dial the node with a bounded connect (a SYN-dropping path must not stall
/// the wallet the way the miner's 2026-11-30 stall family did), then wrap
/// the socket in the TLS face when one is configured.
fn dial_node_link(addr: &str, connect_timeout: std::time::Duration) -> Option<NodeLink> {
    let sock = match std::net::ToSocketAddrs::to_socket_addrs(addr) {
        Ok(mut it) => it
            .next()
            .and_then(|a| std::net::TcpStream::connect_timeout(&a, connect_timeout).ok()),
        Err(_) => None,
    }?;
    match node_tls_face() {
        Some(cfg) => match node_tls_stack::client_handshake(sock, &cfg) {
            Ok(s) => Some(NodeLink::Tls(s)),
            Err(e) => {
                eprintln!("vidi-wallet: node tls handshake failed: {e}");
                None
            }
        },
        None => Some(NodeLink::Plain(sock)),
    }
}

fn rpc(node: &str, msg: serde_json::Value) -> serde_json::Value {
    const TIMEOUT: std::time::Duration = std::time::Duration::from_secs(8);
    let mut s = match dial_node_link(node, TIMEOUT) {
        Some(s) => s,
        None => return serde_json::json!({"rpc_err": "connect failed"}),
    };
    if s.set_timeouts(TIMEOUT).is_err() {
        return serde_json::json!({"rpc_err": "socket option failed"});
    }
    if s.write_all(format!("{}\n", msg).as_bytes()).is_err() {
        return serde_json::json!({"rpc_err": "write failed"});
    }
    let r = BufReader::new(s);
    let mut line = String::new();
    let cap = vidi_sdk::RESPONSE_LINE_MAX_BYTES;
    // read at most cap+1 bytes: hitting the +1 means the line itself
    // exceeds the cap — bounded, typed, no panic (SDK `call` discipline).
    match r.take(cap as u64 + 1).read_line(&mut line) {
        Ok(n) if n > 0 => {
            if n > cap {
                return serde_json::json!({"rpc_err": format!(
                    "response line exceeds the {cap}-byte cap"
                )});
            }
            serde_json::from_str(line.trim())
                .unwrap_or(serde_json::json!({"rpc_err": "malformed response"}))
        }
        _ => serde_json::json!({"rpc_err": "no response from node"}),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_amounts() {
        assert_eq!(parse_amount("1").unwrap(), 1_000_000_000);
        assert_eq!(parse_amount("12.5").unwrap(), 12_500_000_000);
        assert_eq!(parse_amount("0").unwrap(), 0);
        assert!(parse_amount("-1").is_err());
        assert!(parse_amount("abc").is_err());
    }

    /// The birth gate is fail-closed on BOTH halves — a harden
    /// that fails and a self-check that fails each stop keygen (the caller
    /// removes the file and exits non-zero); only both-success proceeds.
    #[test]
    fn birth_gate_fails_closed_on_harden_or_check() {
        let dir = std::env::temp_dir().join(format!(
            "vidi-wallet-birth-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("key.bin");
        std::fs::write(&f, [1u8; 8]).unwrap();
        let e = birth_harden_and_check(&f, |_| Err("icacls exit 5".into()), |_| Ok(()))
            .expect_err("a failed harden must fail the birth gate");
        assert!(e.contains("icacls"), "{e}");
        let e = birth_harden_and_check(&f, |_| Ok(()), |_| Err("ACL grants Everyone".into()))
            .expect_err("a failed self-check must fail the birth gate");
        assert!(e.contains("Everyone"), "{e}");
        birth_harden_and_check(&f, |_| Ok(()), |_| Ok(())).expect("honest gate passes");
        std::fs::remove_dir_all(&dir).ok();
    }

    /// Windows: the self-check really notices a loose ACL — the
    /// same predicate keygen now refuses on.
    #[cfg(windows)]
    #[test]
    fn loose_acl_is_refused_by_the_birth_check() {
        let dir = std::env::temp_dir().join(format!(
            "vidi-wallet-loose-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("key.bin");
        std::fs::write(&f, [2u8; 8]).unwrap();
        let granted = std::process::Command::new("icacls")
            .arg(&f)
            .args(["/grant", "*S-1-1-0:F"]) // Everyone (locale-independent SID)
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        if granted {
            assert!(
                tnet_core::keys::sk_permissions_ok(&f).is_err(),
                "an Everyone grant must be refused by the birth self-check"
            );
        }
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn formats_atoms() {
        assert_eq!(fmt_atoms(1_000_000_000), "1.00");
        assert_eq!(fmt_atoms(1_500_000_000), "1.50");
        assert_eq!(fmt_atoms(0), "0.00");
        assert_eq!(fmt_atoms(123_456_789_000), "123.45");
    }

    #[test]
    fn parses_display_addresses_to_33_bytes() {
        // any 2592-byte blob behaves as a pk for addressing purposes
        let pk = vec![7u8; tnet_core::keys::PK_LEN];
        let a = tnet_core::v03::addr_bytes_of_pk(&pk);
        let s = tnet_core::v03::addr_str(&a);
        assert_eq!(s.len(), 5 + 2 * tnet_core::v03::ADDR_LEN); // vidi1 + hex66
        assert_eq!(parse_addr33(&s).unwrap(), a);
        assert_eq!(a.len(), 33); // v0.3 ADDR_LEN — never the v0.2 32B face
        assert_eq!(a[0], 0x01);
    }

    #[test]
    fn rejects_bad_addresses_fail_closed() {
        let pk = vec![9u8; tnet_core::keys::PK_LEN];
        let s = tnet_core::v03::addr_str(&tnet_core::v03::addr_bytes_of_pk(&pk));
        // missing prefix
        assert!(parse_addr33(&s[5..]).is_err());
        // a v0.2-era 32-byte body (64 hex chars) must NOT parse as v0.3
        let short = format!("vidi1{}", &s[5..69]);
        assert!(parse_addr33(&short).is_err());
        // wrong version byte (first hex nibble of the body flipped 0->2)
        let mut bad = s.clone().into_bytes();
        bad[5] = b'2';
        assert!(parse_addr33(std::str::from_utf8(&bad).unwrap()).is_err());
        // odd-length hex tail
        assert!(parse_addr33(&format!("{s}7")).is_err());
    }

    /// Audit regression pin: amounts parse EXACTLY to atoms — the old f64
    /// path silently truncated (`send 2.01` moved one nano LESS than the
    /// user asked) and saturated absurd inputs (`1e30` became u64::MAX).
    #[test]
    fn amounts_parse_exactly_to_atoms_and_reject_float_syntax() {
        // the exact truncation repro: 2.01 must be exactly 2_010_000_000
        assert_eq!(parse_amount("2.01").unwrap(), 2_010_000_000);
        assert_eq!(parse_amount("2").unwrap(), 2_000_000_000);
        assert_eq!(parse_amount("0.000000001").unwrap(), 1, "the smallest atom");
        assert_eq!(parse_amount("0.5").unwrap(), 500_000_000);
        assert_eq!(parse_amount("34028236.999999999").unwrap(), 34_028_236_999_999_999, "large exact fraction");
        assert_eq!(parse_amount(".5").unwrap(), 500_000_000);
        // exponent / float syntax: rejected outright (was: 1e30 -> u64::MAX)
        for bad in ["1e30", "1E30", "NaN", "inf", "-inf", "-1", "+1", "1_000", "1e-3"] {
            assert!(parse_amount(bad).is_err(), "{bad} must be rejected");
        }
        // finer than one atom: refused, never rounded
        assert!(parse_amount("0.0000000001").is_err());
        assert!(parse_amount("1.9999999999").is_err());
        // beyond the u64 atom supply: refused, never saturated
        assert!(parse_amount("99999999999999999999").is_err());
        assert!(parse_amount("").is_err());
    }

    #[test]
    fn send_tx_roundtrips_through_the_wire_face() {
        let pk = vec![3u8; tnet_core::keys::PK_LEN];
        let from = tnet_core::v03::addr_bytes_of_pk(&pk);
        let to = tnet_core::v03::addr_bytes_of_pk(&vec![4u8; tnet_core::keys::PK_LEN]);
        let tx = tnet_core::v03::TxV03 {
            htlc: None,
            kind: tnet_core::v03::TX_KIND_SEND,
            from,
            nonce: 0,
            fee: 0,
            to,
            amount: 1,
            ops: Vec::new(),
            gov: None,
            challenge: None,
            first_pk: Some(pk.clone()),
            sig: vec![0u8; tnet_core::keys::SIG_LEN],
        };
        let face = tnet_core::v03::encode_tx_v03(&tx).unwrap();
        let back = tnet_core::v03::decode_tx_v03(&face).unwrap();
        assert_eq!(back, tx);
        assert_eq!(back.from.len(), tnet_core::v03::ADDR_LEN);
        assert_eq!(back.to.len(), tnet_core::v03::ADDR_LEN);
        assert_eq!(
            tnet_core::v03::tx_id_v03(&tx).unwrap(),
            tnet_core::v03::tx_id_v03(&back).unwrap()
        );
    }

    #[test]
    fn htlc_tx_bodies_roundtrip_through_the_wire_face() {
        // the three hand-built htlc faces the CLI submits must survive the
        // node's decoder bit-for-bit (create carries recipient/amount/
        // timeout; claim carries the secret; refund is the bare hash —
        // the lazy common fields of kinds 8/9 are structurally zero, the
        // exact face the state machine's apply re-checks)
        let pk = vec![6u8; tnet_core::keys::PK_LEN];
        let from = tnet_core::v03::addr_bytes_of_pk(&pk);
        let to = tnet_core::v03::addr_bytes_of_pk(&vec![7u8; tnet_core::keys::PK_LEN]);
        let hash = [0xA9u8; 32];
        let secret = [0x53u8; 32];
        let cases = [
            (
                tnet_core::v03::TX_KIND_HTLC_CREATE,
                tnet_core::v03::HtlcFields {
                    hash,
                    secret: [0u8; 32],
                    timeout: 500,
                },
                to,
                7_000u64,
            ),
            (
                tnet_core::v03::TX_KIND_HTLC_CLAIM,
                tnet_core::v03::HtlcFields {
                    hash,
                    secret,
                    timeout: 0,
                },
                [0u8; 33],
                0u64,
            ),
            (
                tnet_core::v03::TX_KIND_HTLC_REFUND,
                tnet_core::v03::HtlcFields {
                    hash,
                    secret: [0u8; 32],
                    timeout: 0,
                },
                [0u8; 33],
                0u64,
            ),
        ];
        for (kind, htlc, to33, amount) in cases {
            let tx = tnet_core::v03::TxV03 {
                htlc: Some(htlc),
                kind,
                from,
                nonce: 1,
                fee: 0,
                to: to33,
                amount,
                ops: Vec::new(),
                gov: None,
                challenge: None,
                first_pk: Some(pk.clone()),
                sig: vec![0u8; tnet_core::keys::SIG_LEN],
            };
            let face = tnet_core::v03::encode_tx_v03(&tx).unwrap();
            let back = tnet_core::v03::decode_tx_v03(&face).unwrap();
            assert_eq!(back, tx, "kind {kind} must roundtrip bit-for-bit");
        }
    }

    #[test]
    fn htlc_timeout_window_matches_the_state_machine() {
        // the exact window the node's admission enforces ((h+10, h+43,200]):
        // floor excluded, ceiling included — the same boundaries the
        // state tests pin at h=10 (state_v03 htlc admission tests)
        let h = 10u64;
        let margin = tnet_core::v03::HTLC_MIN_TIMEOUT_MARGIN;
        let max = tnet_core::v03::HTLC_MAX_TIMEOUT;
        assert!(check_htlc_timeout_window(h + margin, h).is_err());
        assert!(check_htlc_timeout_window(h + margin + 1, h).is_ok());
        assert!(check_htlc_timeout_window(h + max, h).is_ok());
        assert!(check_htlc_timeout_window(h + max + 1, h).is_err());
        assert!(check_htlc_timeout_window(0, 0).is_err());
        assert!(check_htlc_timeout_window(11, 0).is_ok());
    }

    #[test]
    fn parse_hash32_is_exact_64_hex() {
        let ok = "a1".repeat(32);
        assert_eq!(parse_hash32(&ok).unwrap(), [0xa1; 32]);
        assert!(parse_hash32("a1").is_err(), "too short must fail");
        assert!(parse_hash32(&"zz".repeat(32)).is_err(), "bad hex must fail");
        assert!(parse_hash32(&"a1".repeat(31)).is_err(), "31 bytes must fail");
        assert!(parse_hash32(&"a1".repeat(33)).is_err(), "33 bytes must fail");
    }

    #[test]
    fn lock_tx_carries_no_recipient_and_roundtrips() {
        let pk = vec![5u8; tnet_core::keys::PK_LEN];
        let from = tnet_core::v03::addr_bytes_of_pk(&pk);
        let tx = tnet_core::v03::TxV03 {
            htlc: None,
            kind: tnet_core::v03::TX_KIND_LOCK,
            from,
            nonce: 3,
            fee: 0,
            to: [0u8; 33],
            amount: 100,
            ops: Vec::new(),
            gov: None,
            challenge: None,
            first_pk: None,
            sig: vec![1u8; tnet_core::keys::SIG_LEN],
        };
        let face = tnet_core::v03::encode_tx_v03(&tx).unwrap();
        assert_eq!(tnet_core::v03::decode_tx_v03(&face).unwrap(), tx);
    }

    // ---- governance command local faces ----

    /// The three stable parameter names map to the tnet-core wire ids; a
    /// numeric id passes through UNJUDGED (its validity is the chain's own
    /// function via the builder, verbatim); anything else refuses locally.
    #[test]
    fn gov_param_names_map_and_ids_pass_through() {
        assert_eq!(gov_param_id("vouch-slash-bps").unwrap(), tnet_core::gov::GOV_PARAM_VOUCH_SLASH_BPS);
        assert_eq!(gov_param_id("challenger-share-bps").unwrap(), tnet_core::gov::GOV_PARAM_CHALLENGER_SHARE_BPS);
        assert_eq!(gov_param_id("missed-vouch-penalty-bps").unwrap(), tnet_core::gov::GOV_PARAM_MISSED_VOUCH_PENALTY_BPS);
        assert_eq!(gov_param_id("0").unwrap(), 0);
        assert_eq!(gov_param_id("1").unwrap(), 1);
        assert_eq!(gov_param_id("2").unwrap(), 2);
        for bad in ["not-a-param", "", "Vouch-Slash-Bps", "0x0", "vouch_slash_bps"] {
            let e = gov_param_id(bad).unwrap_err();
            assert!(
                e.contains("unknown gov parameter"),
                "{bad}: {e}"
            );
        }
    }

    #[test]
    fn proposal_ids_and_votes_parse_fail_closed() {
        let ok = "ab".repeat(32);
        assert_eq!(parse_proposal_id(&ok).unwrap(), [0xab; 32]);
        assert!(parse_proposal_id(&"ab".repeat(31)).is_err(), "31 bytes");
        assert!(parse_proposal_id(&"ab".repeat(33)).is_err(), "33 bytes");
        assert!(parse_proposal_id("zz").is_err(), "not hex");
        assert!(parse_proposal_id("").is_err());
        assert!(parse_yes_no("yes").unwrap());
        assert!(!parse_yes_no("no").unwrap());
        for bad in ["YES", "Yes", "y", "true", "1", ""] {
            let e = parse_yes_no(bad).unwrap_err();
            assert!(e.contains("\"yes\" or \"no\""), "{bad}: {e}");
        }
    }

    /// A helper writing a deterministic evidence file the way the e2e does:
    /// real headers/vouches encoded with tnet-core's own encoders.
    fn write_evidence(path: &std::path::Path, mutate: impl FnOnce(&mut serde_json::Value)) {
        use tnet_core::v03::{encode_header_v03, encode_vouch_v03, sign_vouch, UnitV03};
        let (sk, pk) = tnet_core::keys::keypair_from_seed(&[0xC1u8; 32]);
        let signer = tnet_core::v03::addr_bytes_of_pk(&pk);
        let mk_header = |prev_byte: u8| tnet_core::v03::HeaderV03 {
            height: 77,
            prev: [prev_byte; 32],
            ts: 1_700_000_077,
            bits: 4,
            unit: UnitV03 {
                seed: [prev_byte; 32],
                nonce: 0,
                prompt_sha: [0u8; 32],
                toks: vec![0, 0, 0, 0],
                logits_digest: [0u8; 32],
                pow_digest: [0u8; 32],
            },
            miner: {
                let mut m = [0u8; 33];
                m[0] = 0x01;
                for b in m.iter_mut().skip(1) {
                    *b = 0x71;
                }
                m
            },
            tx_count: 0,
            tx_root: [0u8; 32],
            state_root: None,
            seals_count: 0,
            seals_root: [0u8; 32],
            vouches_count: 0,
            vouches_root: [0u8; 32],
            base_fee: 0,
            fee_burned: 0,
        };
        let ha = mk_header(1);
        let hb = mk_header(2);
        let hex_face = |b: Vec<u8>| b.iter().map(|x| format!("{x:02x}")).collect::<String>();
        let mut va = tnet_core::v03::VouchV03 {
            signer,
            block_hash: tnet_core::v03::header_hash_v03(&ha).unwrap(),
            work_nonce: [0u8; 32],
            work_logits: [0u8; 32],
            sig: Vec::new(),
        };
        sign_vouch(&sk, &pk, &mut va).unwrap();
        let mut vb = tnet_core::v03::VouchV03 {
            signer,
            block_hash: tnet_core::v03::header_hash_v03(&hb).unwrap(),
            work_nonce: [0u8; 32],
            work_logits: [0u8; 32],
            sig: Vec::new(),
        };
        sign_vouch(&sk, &pk, &mut vb).unwrap();
        let mut v = serde_json::json!({
            "header_a": hex_face(encode_header_v03(&ha).unwrap()),
            "vouch_a": hex_face(encode_vouch_v03(&va).unwrap()),
            "header_b": hex_face(encode_header_v03(&hb).unwrap()),
            "vouch_b": hex_face(encode_vouch_v03(&vb).unwrap()),
        });
        mutate(&mut v);
        std::fs::write(path, v.to_string()).unwrap();
    }

    /// The evidence file face: exactly the four keys, tnet-core-decoded;
    /// missing keys, extra keys, bad hex and non-string values all refuse
    /// locally with a named error.
    #[test]
    fn evidence_file_parses_and_refuses_fail_closed() {
        let dir = std::env::temp_dir().join(format!("vidi-wallet-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let good = dir.join("good.json");
        write_evidence(&good, |_| {});
        let (ha, va, hb, vb) = parse_evidence_file(&good).expect("good evidence must parse");
        assert_eq!(
            tnet_core::v03::header_hash_v03(&ha).unwrap(),
            va.block_hash,
            "vouch_a commits to header_a"
        );
        assert_ne!(ha, hb, "the two headers differ");
        assert_ne!(va, vb);
        assert_eq!(vb.sig.len(), tnet_core::keys::SIG_LEN);

        let missing = dir.join("missing.json");
        write_evidence(&missing, |v| {
            v.as_object_mut().unwrap().remove("vouch_b");
        });
        let e = parse_evidence_file(&missing).unwrap_err();
        assert!(e.contains("missing key \"vouch_b\""), "{e}");

        let extra = dir.join("extra.json");
        write_evidence(&extra, |v| {
            v.as_object_mut().unwrap().insert("narrative".into(), "story".into());
        });
        let e = parse_evidence_file(&extra).unwrap_err();
        assert!(e.contains("beyond the four evidence faces"), "{e}");

        let badhex = dir.join("badhex.json");
        write_evidence(&badhex, |v| {
            v["header_a"] = serde_json::json!("zznot-hex");
        });
        let e = parse_evidence_file(&badhex).unwrap_err();
        assert!(e.contains("\"header_a\" is not valid hex"), "{e}");

        let nonstring = dir.join("nonstring.json");
        write_evidence(&nonstring, |v| {
            v["vouch_a"] = serde_json::json!(12345);
        });
        let e = parse_evidence_file(&nonstring).unwrap_err();
        assert!(e.contains("\"vouch_a\" must be a hex string"), "{e}");

        let notjson = dir.join("notjson.txt");
        std::fs::write(&notjson, "clearly not json").unwrap();
        let e = parse_evidence_file(&notjson).unwrap_err();
        assert!(e.contains("not valid JSON"), "{e}");

        let absent = dir.join("absent.json");
        let _ = std::fs::remove_file(&absent);
        let e = parse_evidence_file(&absent).unwrap_err();
        assert!(e.contains("cannot read evidence file"), "{e}");

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The with_fee rebuild parity: for every gov kind, building at fee 0
    /// and at a priced fee differs ONLY in the fee (and its derived wire
    /// bytes) — the two-pass pattern's rebuild face is the same judgment.
    #[test]
    fn gov_builds_are_deterministic_across_fees() {
        use tnet_core::v03::TX_KIND_GOV_PROPOSE;
        let call = GovCall::Propose {
            param_id: tnet_core::gov::GOV_PARAM_VOUCH_SLASH_BPS,
            new_value: 1500,
        };
        // a real deterministic keypair — the builder self-verifies its
        // signature, so synthetic key material would refuse to sign
        let (sk, pk) = tnet_core::keys::keypair_from_seed(&[0x5Eu8; 32]);
        let zero = build_gov_tx(&call, &sk, &pk, 0, 3, Some(&pk)).unwrap();
        let priced = build_gov_tx(&call, &sk, &pk, 173_305, 3, Some(&pk)).unwrap();
        assert_eq!(zero.kind, TX_KIND_GOV_PROPOSE);
        assert_eq!(zero.fee, 0);
        assert_eq!(priced.fee, 173_305);
        // deterministic: same inputs, same bytes (twice)
        let again = build_gov_tx(&call, &sk, &pk, 173_305, 3, Some(&pk)).unwrap();
        assert_eq!(
            tnet_core::v03::encode_tx_v03(&priced).unwrap(),
            tnet_core::v03::encode_tx_v03(&again).unwrap(),
            "the paranoid rebuild must be byte-identical"
        );
        // the witness rule rides the builder: None means no first_pk
        let registered = build_gov_tx(&call, &sk, &pk, 1, 3, None).unwrap();
        assert!(registered.first_pk.is_none(), "registered face omits the witness");
    }

    // ---- claim command pure faces ----

    /// The seal-range grouping: the caps are the chain's own constants
    /// (SEAL_RUN_MAX entries, ESCROW_WINDOW span) and the sealed heights
    /// act as walls a range may never cross (DoubleSeal guard).
    #[test]
    fn claim_range_grouping_caps_and_walls() {
        // the expectations below pin the CORE constants, not local copies —
        // a consensus change moves the grouping with it, loudly
        assert_eq!(tnet_core::v03::SEAL_RUN_MAX, 32);
        assert_eq!(tnet_core::v03::ESCROW_WINDOW, 64);
        // empty: no entries, no seals
        assert_eq!(group_seal_ranges(&[], &[]).unwrap(), Vec::<Vec<u64>>::new());
        // single entry: one one-entry seal
        assert_eq!(group_seal_ranges(&[5], &[]).unwrap(), vec![vec![5]]);
        // 33 consecutive entries = two seals (count cap, oldest-first)
        let h33: Vec<u64> = (1..=33).collect();
        let g = group_seal_ranges(&h33, &[]).unwrap();
        assert_eq!(g.len(), 2, "33 entries must split at the 32-entry cap");
        assert_eq!(g[0], (1..=32).collect::<Vec<u64>>());
        assert_eq!(g[1], vec![33]);
        // span-capped split: the gaps between entries stretch the span
        // past ESCROW_WINDOW before the count cap binds
        let g = group_seal_ranges(&[1, 62, 63, 124], &[]).unwrap();
        assert_eq!(g, vec![vec![1, 62, 63], vec![124]]);
        // span boundary: two entries 64 apart fit one seal, a third at
        // span 65 forces the close
        let g = group_seal_ranges(&[100, 163], &[]).unwrap();
        assert_eq!(g, vec![vec![100, 163]]); // span 64 == ESCROW_WINDOW: one seal
        let g = group_seal_ranges(&[100, 163, 164], &[]).unwrap();
        assert_eq!(g, vec![vec![100, 163], vec![164]]); // span 65 > 64: close
        // count cap with gaps: 40 entries two heights apart — the count
        // cap closes at 32 entries while the span is still 63
        let h40: Vec<u64> = (0..40).map(|i| 2 + 2 * i).collect();
        let g = group_seal_ranges(&h40, &[]).unwrap();
        assert_eq!(g.len(), 2);
        assert_eq!(g[0].len(), 32);
        assert_eq!(g[0][0], 2);
        assert_eq!(*g[0].last().unwrap(), 64);
        assert_eq!(g[1].len(), 8);
        assert_eq!(g[1][0], 66);
        // sealed wall: a range may never straddle an already-sealed height
        let g = group_seal_ranges(&[10, 20, 30], &[15]).unwrap();
        assert_eq!(g, vec![vec![10], vec![20, 30]]);
        // unsorted/duplicated wall input is normalized
        let g = group_seal_ranges(&[10, 20, 30], &[16, 15, 15]).unwrap();
        assert_eq!(g, vec![vec![10], vec![20, 30]]);
        // an escrow entry height that is ITSELF sealed is a node-face
        // disagreement (the release sweep would have removed it)
        assert!(group_seal_ranges(&[10, 14, 20], &[14]).is_err());
        // heights must arrive ascending — an unsorted caller is a contract
        // violation, refused (partition_escrow sorts before this runs)
        let e = group_seal_ranges(&[30, 10, 20], &[]).unwrap_err();
        assert!(e.contains("not ascending"), "{e}");
    }

    /// The claim-window partition: the exact sweep boundaries — an entry
    /// more than ESCROW_WINDOW below the tip would be burned, an entry at
    /// or above the tip fails the strictly-in-the-past guard, duplicates
    /// refuse.
    #[test]
    fn claim_partition_skips_out_of_window_entries() {
        let tip = 1000u64;
        let entries = vec![(995u64, 11u64), (880, 5), (1000, 9), (990, 7)];
        let (claimable, burned, future) = partition_escrow(&entries, tip).unwrap();
        assert_eq!(claimable, vec![990, 995], "claimable sorts ascending");
        assert_eq!(burned, vec![(880, 5)], "tip-h=120 > 64: would be burned");
        assert_eq!(future, vec![1000], "at the tip: not strictly in the past");
        // burn boundary: tip-h == 64 exactly is still claimable (the sweep
        // burns at > ESCROW_WINDOW), tip-h == 65 is the first burned height
        let (c, b, f) = partition_escrow(&[(936, 1)], 1000).unwrap();
        assert_eq!(c, vec![936]);
        assert!(b.is_empty());
        assert!(f.is_empty());
        let (c, b, _) = partition_escrow(&[(935, 1)], 1000).unwrap();
        assert!(c.is_empty());
        assert_eq!(b, vec![(935, 1)]);
        // duplicate entry heights are a node-face corruption: refuse
        let e = partition_escrow(&[(990, 1), (990, 2)], tip).unwrap_err();
        assert!(e.contains("duplicate escrow entry height 990"), "{e}");
    }

    /// The claim construction face, offline end to end: real block faces
    /// encoded with the core's own encoder, decoded through the same
    /// response-parse the node answer takes (full and pruned-header
    /// shapes), the mine-face parse, and a seal built by build_claim_seal
    /// that decodes bit-exactly and verifies under the exact context
    /// validate_seal uses. No network — the mine map answers every height.
    #[test]
    fn claim_seal_construction_and_block_face_decode() {
        use tnet_core::v03::{encode_block_v03, encode_header_v03, UnitV03};
        let (sk, pk) = tnet_core::keys::keypair_from_seed(&[0xC7u8; 32]);
        let miner = tnet_core::v03::addr_bytes_of_pk(&pk);
        let mk_block = |height: u64, byte: u8| tnet_core::v03::BlockV03 {
            header: tnet_core::v03::HeaderV03 {
                height,
                prev: [byte; 32],
                ts: 1_700_000_000 + height,
                bits: 4,
                unit: UnitV03 {
                    seed: [0u8; 32],
                    nonce: 0,
                    prompt_sha: [0u8; 32],
                    toks: vec![0, 0, 0, 0],
                    logits_digest: [0u8; 32],
                    pow_digest: [0u8; 32],
                },
                miner,
                tx_count: 0,
                tx_root: [0u8; 32],
                state_root: None,
                seals_count: 0,
                seals_root: [0u8; 32],
                vouches_count: 0,
                vouches_root: [0u8; 32],
                base_fee: 0,
                fee_burned: 0,
            },
            body: tnet_core::v03::BodyV03 {
                txs: Vec::new(),
                seals: Vec::new(),
                vouches: Vec::new(),
                service_vouches: Vec::new(),
                seal_votes: Vec::new(),
            },
        };
        let hexs = |b: &[u8]| b.iter().map(|x| format!("{x:02x}")).collect::<String>();
        let b10 = mk_block(10, 0xAA);
        let b11 = mk_block(11, 0xBB);
        let h10 = tnet_core::v03::block_hash_v03(&b10).unwrap();
        let h11 = tnet_core::v03::block_hash_v03(&b11).unwrap();

        // full-block answer shape -> block_hash_v03
        let full = serde_json::json!({
            "block": {"h": 10, "face": hexs(&encode_block_v03(&b10).unwrap())}
        });
        assert_eq!(block_face_response_hash(&full, 10).unwrap(), h10);
        // height mismatch refuses
        assert!(block_face_response_hash(&full, 11).is_err());
        // pruned head-only answer shape -> header hash, same notion
        let pruned = serde_json::json!({
            "block": {
                "h": 11,
                "face": hexs(&encode_header_v03(&b11.header).unwrap()),
                "pruned": true,
            }
        });
        assert_eq!(block_face_response_hash(&pruned, 11).unwrap(), h11);
        // err / rpc_err faces refuse typed
        assert!(block_face_response_hash(&serde_json::json!({"err": "not held"}), 11).is_err());
        assert!(
            block_face_response_hash(&serde_json::json!({"rpc_err": "connect failed"}), 11).is_err()
        );

        // mine-face parse: pairs map + normalized sealed wall
        let mine_resp = serde_json::json!({
            "mine": {
                "pairs": [[11u64, hexs(&h11)], [10u64, hexs(&h10)]],
                "tip": 12u64,
                "sealed": [14u64, 13u64, 13u64],
            }
        });
        let mine = parse_mine_face(&mine_resp, 10, 12).unwrap();
        assert_eq!(mine.hashes.get(&10), Some(&h10));
        assert_eq!(mine.hashes.get(&11), Some(&h11));
        assert_eq!(mine.sealed, vec![13, 14]);
        // a pair outside the queried window refuses; so does a bad shape
        assert!(parse_mine_face(&mine_resp, 10, 10).is_err());
        assert!(parse_mine_face(&serde_json::json!({"err": "cap"}), 10, 12).is_err());

        // the seal: built from the mine map (no network — the dummy node
        // endpoint is never dialed), verified under the consensus context
        let group = vec![10, 11];
        let (seal, wire) =
            build_claim_seal(&sk, &pk, &miner, &group, &mine, "127.0.0.1:1").unwrap();
        assert!(seal.carries_pk);
        assert_eq!(seal.first_height, 10);
        assert_eq!(seal.last_height, 11);
        assert_eq!(seal.count, 2);
        assert_eq!(seal.pk.as_deref(), Some(pk.as_slice()));
        let dec = tnet_core::v03::decode_seal_v03(&wire).unwrap();
        assert_eq!(dec, seal, "claim seal must roundtrip bit-exactly");
        // the leaves bind the block hashes the core way, and the signature
        // verifies under the exact context validate_seal checks with
        let expect_root = tnet_core::v03::merkle_root(&[
            tnet_core::v03::seal_leaf(10, &h10),
            tnet_core::v03::seal_leaf(11, &h11),
        ]);
        assert_eq!(seal.block_root, expect_root);
        let msg = tnet_core::v03::seal_msg_bytes(&seal).unwrap();
        assert!(tnet_core::keys::verify_with_ctx(
            &pk,
            &msg,
            &seal.sig,
            &tnet_core::keys::CTX_V03
        ));
        // a too-wide group refuses before any signing (count cap)
        let big_group: Vec<u64> = (0..33u64).map(|i| 10 + i).collect();
        let mut big_mine = MineFace { hashes: BTreeMap::new(), sealed: Vec::new() };
        for h in &big_group {
            big_mine.hashes.insert(*h, h10);
        }
        assert!(build_claim_seal(&sk, &pk, &miner, &big_group, &big_mine, "127.0.0.1:1").is_err());
        // an empty group refuses
        assert!(build_claim_seal(&sk, &pk, &miner, &[], &mine, "127.0.0.1:1").is_err());
        // a height the mine map misses falls to the per-block face; against
        // a closed localhost port the fetch fails typed (no guess, no retry)
        let empty = MineFace { hashes: BTreeMap::new(), sealed: Vec::new() };
        assert!(build_claim_seal(&sk, &pk, &miner, &[10], &empty, "127.0.0.1:1").is_err());
    }
}
