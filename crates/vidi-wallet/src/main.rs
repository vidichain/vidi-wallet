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

// Copyright 2026 The VIDI Project Authors
// SPDX-License-Identifier: Apache-2.0
// Licensed under the Apache License, Version 2.0 — see the LICENSE file
// shipped alongside this crate. You may not use this file except in
// compliance with the License.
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
        "balance" | "send" | "lock" | "unlock" => cmd_online(&cmd, key_file, &args[2..]),
        "gov-propose" | "gov-vote" | "gov-challenge" => cmd_online(&cmd, key_file, &args[2..]),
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
        "balance" => 1,
        "lock" | "unlock" => 2,
        "gov-challenge" => 2,
        "send" => 3,
        "gov-propose" | "gov-vote" => 3,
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
                    // First-spend witness (SPEC-3): an unregistered address
                    // must carry its pk inline; a registered one omits it.
                    first_pk: if registered { None } else { Some(pk.clone()) },
                    sig: Vec::new(),
                },
                cmd,
                tvidi,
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
                    first_pk: if registered { None } else { Some(pk.clone()) },
                    sig: Vec::new(),
                },
                cmd,
                tvidi,
            ) {
                // same refusal face as send
                std::process::exit(1);
            }
        }
        "gov-propose" | "gov-vote" | "gov-challenge" => {
            cmd_gov(cmd, node, &sk, &pk, &from_hex66, rest)
        }
        _ => unreachable!(),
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
    tvidi: &str,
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
    submit_signed_tx(node, &tx, cmd, &format!("{tvidi} tVIDI"))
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
fn rpc(node: &str, msg: serde_json::Value) -> serde_json::Value {
    const TIMEOUT: std::time::Duration = std::time::Duration::from_secs(8);
    let Ok(s) = std::net::TcpStream::connect(node) else {
        return serde_json::json!({"rpc_err": "connect failed"});
    };
    if s.set_read_timeout(Some(TIMEOUT)).is_err() || s.set_write_timeout(Some(TIMEOUT)).is_err() {
        return serde_json::json!({"rpc_err": "socket option failed"});
    }
    let mut w = &s;
    if w.write_all(format!("{}\n", msg).as_bytes()).is_err() {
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
            sig: Vec::new(),
        };
        sign_vouch(&sk, &pk, &mut va).unwrap();
        let mut vb = tnet_core::v03::VouchV03 {
            signer,
            block_hash: tnet_core::v03::header_hash_v03(&hb).unwrap(),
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
}
