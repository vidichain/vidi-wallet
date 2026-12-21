# vidi-wallet — post-quantum wallet for VIDI

**Hold and move VIDI with ML-DSA-87 (FIPS 204) keys** — there is no ECDSA
anywhere in the stack. This is the wallet application of the VIDI fair-launch
project; the node it talks to lives in the sibling repository
[`vidi-node`](https://github.com/vidichain/vidi-node).

It is a small, auditable command-line tool: key generation and custody, balance
lookup, transfers, stake lock/unlock, and the three governance verbs (propose,
vote, challenge). Every transaction is built, signed and self-verified locally
before a single byte reaches the node.

---

## 1. Concepts

| term | meaning |
|---|---|
| **key file** | a 4896-byte ML-DSA-87 secret key on disk, owner-private (`0600` on Unix, a user-only ACL on Windows) |
| **address** | `vidi1` + 66 hex = version byte `0x01` + first 32 bytes of `sha256(public key)`; 33 bytes on the wire |
| **tVIDI / atoms** | display unit vs integer base unit: `1 tVIDI = 10^9 atoms`. All arithmetic is integer; amounts parse exactly |
| **nonce** | v0.3 per-account counter. A tx is valid only when `tx.nonce` equals the account's **used nonce** (counted from `acct`) |
| **registered** | whether the account has ever sent. An unregistered account's **first spend must carry its public key** (the "witness") |
| **lock / unlock** | stake-lock / stake-unlock transactions (no recipient field) |
| **governance** | propose a parameter change, vote on a proposal, or submit vouch-equivocation evidence. Wire-valid from day one, but the node refuses them until the governance activation height is set |
| **vouch** | a validator's signature over a block header (the equivocation evidence commits two conflicting headers + their vouches) |

Addresses carry no checksum, so a one-character typo is not locally detectable.
`send` echoes the recipient on stderr before it touches the network — compare it
with the source you copied from.

---

## 2. Quickstart — key to first spend to governance

```sh
# 0. build once (the node side lives in the vidi-node repository):
#    cargo build -p tnet-node --bin vidid-genesis
#    TN_TEST_SKIP_GPU=1 vidid-genesis --mode ordering --data <dir> \
#        --rpc 127.0.0.1:9211 --gossip 127.0.0.1:9212   # CPU-only test gate

# 1. a key and its address:
cargo run --release -- keygen my.key
cargo run --release -- show my.key

# 2. fund it — from the faucet (`vidi-faucet`), or by mining a block to the
#    address above, then check it landed:
cargo run --release -- balance my.key 127.0.0.1:9211

# 3. first spend (testnet tokens have no value):
cargo run --release -- send my.key 127.0.0.1:9211 vidi1… 1.0

# 4. governance: propose a parameter change, vote on it, or submit
#    equivocation evidence:
cargo run --release -- gov-propose my.key 127.0.0.1:9211 vouch-slash-bps 100
cargo run --release -- gov-vote my.key 127.0.0.1:9211 <propose-tx-id> yes
cargo run --release -- gov-challenge my.key 127.0.0.1:9211 evidence.json
```

Key files are secrets — never commit them (the `.gitignore` excludes `*.key`).

Connecting to a node outside your machine rides pinned TLS on mainnet — set
`TN_NODE_PIN` before pointing the wallet at a remote node (see §10).

---

## 3. Commands

| command | what it does |
|---|---|
| `keygen <key-file>` | generate a key (refuses to overwrite; hardens the file before the key bytes exist) |
| `show <key-file>` | print the `vidi1…` address and the public-key fingerprint |
| `balance <key-file> <node>` | chain tip + balance / locked / used nonce / registered, via the node `acct` RPC |
| `send <key-file> <node> <to> <tVIDI>` | transfer to a `vidi1…` address |
| `lock <key-file> <node> <tVIDI>` | submit a stake-lock transaction |
| `unlock <key-file> <node> <tVIDI>` | submit a stake-unlock transaction |
| `claim <key-file> <node>` | claim outstanding mining escrow as seals (free — seals carry no fee and no nonce is spent) |
| `htlc-create <key-file> <node> <to> <tVIDI> <hash-hex32> <timeout-height>` | lock `tVIDI` in an on-chain HTLC escrow for `<to>`: claimable by whoever reveals a `secret` with `sha256(secret) = hash`, strictly before `timeout-height` (absolute block height in `(tip+10, tip+43200]`); refundable by you at/after it |
| `htlc-claim <key-file> <node> <hash-hex32> <secret-hex32>` | claim a live HTLC escrow addressed to you by revealing its secret |
| `htlc-refund <key-file> <node> <hash-hex32>` | return a live HTLC escrow you created to yourself, at/after its timeout height |
| `gov-propose <key-file> <node> <param> <bps>` | propose a governance parameter change (`param` = `vouch-slash-bps` / `challenger-share-bps` / `missed-vouch-penalty-bps`, or id `0`/`1`/`2`) |
| `gov-vote <key-file> <node> <proposal-hex32> <yes\|no>` | vote on an open proposal (the proposal id is the propose tx id) |
| `gov-challenge <key-file> <node> <evidence.json>` | submit vouch-equivocation evidence |
| `sign-file <key-file> <file>` | detached ML-DSA-87 signature over the file's bytes (base64) |

Argument grammar: every slot after the verb is **positional**; flag-shaped tokens
are refused loudly rather than landing in a slot. The online verbs also check
**exact arity** — surplus arguments are an error, never silently dropped.

`sign-file` prints `signer_pk_sha256_16=` and `signature_b64=`. It is meant for
release manifests and audit artifacts (it reads the whole file into memory).

---

## 4. Key custody model

1. **Seed** from the OS CSPRNG (`getrandom`); the seed is zeroized right after
   key expansion, and the secret key rides a `Zeroizing` buffer on every path.
2. **Exclusive create** — `keygen` creates the file with `create_new`; an
   existing key (or a racing keygen) gets a loud refusal, never a clobber.
3. **Harden, then prove** — the empty file's ACL is hardened (Windows `icacls`,
   Unix `0600`) and then checked through the same permission gate every later
   command uses. A fresh key that is not owner-private is deleted and keygen
   fails; the message is honest if the deletion itself fails.
4. **Only then** do key bytes touch disk (atomic write to the exclusive file).
5. **Every load re-checks permissions** (`require_private`) before parsing.
6. `show` prints only the address and an 8-byte fingerprint of the public key —
   never key material.

`TN_WALLET_PARANOID` (any value) turns on a second, independent check: value
transactions are re-signed and the signatures must match byte for byte;
governance transactions are rebuilt and the encodings must match. Any divergence
is exit 3 and nothing is submitted.

---

## 5. The send pipeline

```
acct RPC ──► used nonce + registered (+ balance, informational)
pool RPC ──► count this address's in-flight txs; nonce += that count
        │      (pool face unavailable → loud warning, bare used nonce;
        │       undecodable pool entry → typed fatal, never a guessed nonce)
        ▼
build TxV03 (kind/from/to/amount/fee 0, first_pk iff unregistered)
        ▼
status RPC ──► fee from the node's fee schedule (2 blocks headroom)
        ▼
sign tx_sign_msg (chain_id ‖ DOMAIN_TX ‖ body) + mandatory self-verify
        ▼
submit RPC (hex-encoded canonical tx)
        ▼
ok=true      → "accepted: …"                       exit 0
err=duplicate→ "already in mempool: …"             exit 0
err=<reason> → "rejected: … err=<reason>"          exit 1
unreachable  → "node unreachable: …"               exit 1
```

Notes:

- **Nonce semantics**: a stale nonce would be pooled and then poison the block
  that includes it. That is why a missing/mistyped `nonce` or `registered` field
  is a fatal refusal rather than a default.
- **First-spend witness**: the public key rides the transaction only while the
  account is unregistered; a registered account omits it.
- **Fees** are read from the node's `status` face; until the chain's fee table
  activates they are zero. The wallet never invents a fee formula.

The full pipeline — RPC faces, nonce offset, witness rule, signing preimage and
the submit outcome table — is in [`docs/TX-FLOW.md`](docs/TX-FLOW.md).

---

## 6. Amounts

`tVIDI` is decimal text, parsed **exactly** into atoms by integer arithmetic:

- at most 9 fractional digits (`1.000000001` is the smallest unit); more is
  refused, never rounded;
- exponent / float syntax (`1e30`, `NaN`, `inf`, `-1`) is refused;
- a zero amount is refused locally (the node would accept it and burn a nonce);
- anything beyond the `u64` atom supply is refused, never saturated.

Display (`balance`, warnings) is formatted to two decimals, truncated — a
display convenience only; transactions always carry exact atoms.

---

## 7. Governance

- `gov-propose <param> <bps>`: parameter names are translated to the chain's
  wire ids; a numeric id (`0`/`1`/`2`) passes through **unjudged** — validity and
  range are the chain's own judgment (via the SDK builder), and a refusal is
  printed verbatim.
- `gov-vote <proposal-hex32> <yes|no>`: exactly 32 bytes of hex; anything else
  is a local refusal.
- `gov-challenge <evidence.json>`: the file must be a JSON object with
  **exactly** these four string keys, each a hex-encoded canonical face:

  ```json
  { "header_a": "<hex>", "vouch_a": "<hex>",
    "header_b": "<hex>", "vouch_b": "<hex>" }
  ```

  Missing keys, extra keys, bad hex and faces that do not decode all die
  locally, before any network or signing.
- Malformed arguments are refused **before the first RPC**, even when the node
  is unreachable. What the node decides — activation height, proposal deposit,
  open-proposal rules, the equivocation verdict — is printed word for word, and
  a refusal exits non-zero.

---

## 8. The mining escrow claim (`claim`)

`claim <key-file> <node>` converts your outstanding mining escrow into
on-chain seals. The node credits every accepted own block as an escrow
entry — one `[height, amount]` pair, exposed by the `acct` face's
additive `escrow_list` field — and an entry left unclaimed past the
burn window is burned. The wallet:

1. reads `escrow_list` from the `acct` face and partitions it against
   the burn window (an entry whose height sits more than `ESCROW_WINDOW` (64 blocks)
   below the tip would be burned);
2. groups the claimable heights into seal ranges a `validate_seal`
   accepts: at most `SEAL_RUN_MAX` entries per seal, span at most
   `ESCROW_WINDOW`, never crossing a sealed height — the `{"mine"}`
   face's `sealed` list is the double-seal wall;
3. rebuilds each seal through the tnet-core faces only (`seal_leaf` +
   `merkle_root` + `SealV03` + `sign_seal`) and submits it over the
   `{"seal":{"face":"<hex>"}}` RPC.

Seals carry no fee field — claiming is **free**, and no nonce is spent,
so `claim` never disturbs the send pipeline's nonce accounting.

**Node prerequisite**: both the `escrow_list` field and the `{"seal"}`
verb need the claim-transport node build (the **v0.4.0 line**). Against
an older node the command prints a `FATAL` line saying exactly that and
exits **1** without retrying the remaining seals.

Dry runs: set `TN_WALLET_CLAIM_DRY` to any value — the command still reads
`escrow_list` and the `{"mine"}` wall, partitions the entries, builds every
seal and prints it (full face hex), and returns before the `{"seal"}` submit
is ever dialed (`dry done: …, nothing submitted`, exit 0). This is the
off-chain inspection face: nothing is submitted.

Outcomes: `no escrow entries` (nothing outstanding, exit **0**);
`done: N seal(s) claimed M entries, X tVIDI` on success (exit **0**);
a refused seal prints the node's own refusal words
(`claim err: seal … err=…`) and the command exits **1** at the end if
any seal was refused; a malformed `escrow_list` or an amount-sum
overflow is a local `FATAL` before anything is submitted (exit **1**).

---

## 9. Exit codes

| code | trigger |
|---|---|
| 0 | success (implicit — the command prints its result and returns); `balance`'s "no acct answer" note is a success-face read-only outcome |
| 1 | keygen refusing to overwrite; no usable `acct` answer when building a tx or reading the escrow entries; node unreachable at submit; a transaction refused by the node; a refused escrow seal, the old-node claim-transport FATAL, a malformed `escrow_list`, or a claim amount-sum overflow |
| 2 | usage / argument errors — unknown command, wrong arity, a flag in a positional slot, a malformed amount, a bad address, an unknown governance parameter, a bad proposal id, unparsable evidence JSON; also a signing failure that is not a self-verify failure, a fee intake failure, and the TLS-only unpinned-dial refusal (`TN_NODE_PIN` unset on a non-test network) |
| 3 | self-verify failed (never ship a signature we could not verify); paranoid double-sign / rebuild mismatch |
| 4 | key-face failures — permission gate, unreadable key file, invalid key contents, unwritable key file, unreadable input file, CSPRNG unavailable |

Non-zero exits mean what this table says — a failed command never prints
success. Invoking `--help` (or any unrecognized invocation) prints the command
table on stderr and exits 2.

---

## 10. Environment

| var | default | meaning |
|---|---|---|
| `TN_WALLET_PARANOID` | unset | set to any value to enable paranoid double-checks (re-sign value txs / rebuild governance txs; any divergence exits 3, nothing submitted) |
| `TN_WALLET_CLAIM_DRY` | unset | set to any value to make `claim` a dry run: the escrow is read and partitioned and every seal is built and printed (full face hex, one line per seal plus a summary) but the `{"seal"}` submit is never dialed; the run ends with `dry done …, nothing submitted` (exit 0) |
| `TN_NODE_TLS` | auto | transport for the node RPC: unset means TLS on every non-test network and plaintext on `vidi/test`; `1` forces TLS, `0` forces plaintext (a mainnet node refuses plaintext — no silent fallback exists) |
| `TN_NODE_PIN` | empty | comma-separated certificate fingerprints the wallet trusts — the first 16 hex characters of the SHA-256 over the node certificate's full DER. Mandatory on mainnet: without it every online command refuses to dial (exit 2) |

## 11. Node compatibility

- **Mainnet is TLS-only, and the wallet dials pinned or not at all.** A
  non-test node refuses plaintext RPC dialers, and the wallet refuses to
  dial unpinned: without `TN_NODE_PIN`, every online command exits 2 with
  `network vidi/mainnet is TLS-only and TN_NODE_PIN is empty — refusing to
  dial the node unpinned`. That refusal is the fail-closed design working,
  not an error to work around — set the pin. Each node prints its own
  fingerprint on its startup line; the value is stable across restarts.
  For the public RPC relay (`relay.vidichain.com:9211`) the pin is
  published on the vidi-node downloads page under "Mainnet identity —
  gossip and RPC pins". The GUI carries the same rule — paste the
  fingerprint into its TLS pin field.

- Transaction surface: the **v0.3 face only** (`TxV03` — transfers, stake
  `lock`/`unlock`, governance). Older nodes reject the v0.3 face by design —
  fail-closed. The v0.2 wire face is gone, hard cut, no dual-read.
- The wallet speaks newline-JSON RPC to the node (`acct`, `pool`, `status`,
  `submit`) and bounds every response line; a malformed response is a typed
  error, never a panic.
- Claim transport: the `claim` verb needs the claim-transport node build
  (the **v0.4.0 line** — the `acct` face's `escrow_list` field plus the
  `{"seal"}` verb). Against an older node it stops honestly (exit 1, no
  retry); the transaction verbs keep working against v0.3-face nodes.
- The offline faces (`keygen`, `show`, `sign-file`) need no node.

## 12. Boundary conditions and known limitations

- Exact arity applies to every verb: `keygen` and `show` refuse surplus
  arguments with the usage face (exit 2), like the online verbs.
- Windows reserved device names (`con`, `nul`, `com1`, …) are refused as key
  paths on the key-face exit code (4) — a key "written" to NUL would vanish.
- `sign-file` loads the whole file into memory — not intended for multi-GB packs
  (use `vidi-models` for those).
- `balance` truncates display to two decimals; it also reports "note: node gave
  no acct answer" and exits **0** for an address the node has no answer for —
  the fatal exit-1 acct gate applies to transaction building, not the display.
- The in-flight nonce offset is best-effort: if the pool RPC is unavailable the
  wallet warns and submits with the bare used nonce (a collision is then the
  node's decision). Any undecodable pool entry is fatal by design.
- Windows key hardening needs `USERNAME` and a filesystem that supports ACLs;
  network shares may refuse.
- Governance transactions are refused by the node verbatim until the governance
  activation height is set — the wallet builds and submits them all the same.

---

## 13. Layout and how the code is organized

`crates/vidi-wallet/src/main.rs` (one auditable file, ~1600 lines):

| area | anchors | responsibility |
|---|---|---|
| CLI gate | `main`, `flag_in_positional`, `usage` | `args_os` Unicode gate; flag-shaped positionals refused; per-verb arity |
| key custody | `harden_key_acl`, `birth_harden_and_check`, `cmd_keygen`, `cmd_show`, `cmd_sign_file` | CSPRNG, exclusive create, ACL-then-write, zeroize, permission gate |
| tx pipeline | `cmd_online`, `acct_state`, `pool_pending`, `submit_tx`, `submit_signed_tx` | nonce/witness, fee intake, sign + self-verify, submit outcome classification |
| governance | `cmd_gov`, `gov_param_id`, `parse_proposal_id`, `parse_yes_no`, `parse_evidence_file`, `build_gov_tx` | local shape gates; SDK builders own every chain judgment |
| encoding/math | `parse_addr33`, `parse_amount`, `fmt_atoms`, `pk_fingerprint` | v0.3 address decode, exact atom math, fingerprints |
| transport | `rpc` | bounded newline-JSON RPC; transport failures degrade typed |

Cross-workspace note: depends on `tnet-core` from the sibling `vidi-node`
workspace via a relative path (valid within this monorepo), and on `vidi-sdk`
for the fee and governance builders.

## 14. Tests

`cargo test -p vidi-wallet` runs the unit pins (amounts, addresses, birth gate,
governance parsing), the audit regressions (hostile acct/pool faces, surplus
args, zero amounts), the deterministic fuzz families (CLI args, decoder faces)
and the fake-node refusal pins.

The two end-to-end tests additionally drive a real node: they require the
`vidid-genesis` binary built from the
[`vidi-node`](https://github.com/vidichain/vidi-node) repository
(`cargo build -p tnet-node --bin vidid-genesis`), provided via
`VIDID_GENESIS_EXE=<path>`. Without that env variable the two e2e tests fail by
design with build instructions — they are never a silent skip.

## 15. Release packages

`tools/make_release_packages.ps1` (Windows) and
`tools/make_release_packages.sh` (Linux) each produce one installer from a plain
release build:

- `vidi-wallet-<version>-x64.msi` — Windows Installer database (x64), installs
  to `Program Files\vidi-wallet` via a standard wizard.
- `vidi-wallet_<version>-1_amd64.deb` — Debian package (amd64), installs
  `/usr/bin/vidi-wallet` plus docs under `/usr/share/doc/vidi-wallet/`.

Every installer ships a `BUILD-INFO.txt` (git commit, toolchain versions) so
each download can be traced to the exact tree that built it. The wallet binary
is fully self-contained for its offline faces (`keygen`, `show`, `sign-file`);
the node-backed faces (`balance`, `send`, `lock`, `unlock`, HTLC escrow,
governance) additionally need a node of at least v0.3 from
[`vidi-node`](../vidi-node/), which is deliberately not bundled.

Testnet tokens have no value.

## 16. P2P escrow workflow (HTLC)

The three `htlc-*` commands are the wallet face of the chain's native
hash time-lock contract (tx kinds 7/8/9). They let two parties who do not
trust each other trade over the chain itself — no server, no custodian,
no agreement beyond the escrow:

- The **buyer** generates a random 32-byte `secret` offline and computes
  `hash = sha256(secret)` (e.g. `sha256sum`). The secret never leaves the
  buyer until the claim.
- The **seller** runs `htlc-create` with the buyer's address, the price,
  the buyer's `hash`, and a `timeout-height` far enough out to cover the
  buyer's payment window (the chain enforces `(tip+10, tip+43200]`).
  The coins leave the seller's balance immediately and sit in the
  escrow — visible to everyone, spendable by no one.
- The **buyer** pays the seller off-chain (bank transfer, cash, whatever
  the two sides agreed), then runs `htlc-claim` with the secret. The
  chain checks `sha256(secret) = hash` and credits the buyer — the
  reveal itself is the payment proof. The claim is a normal transaction:
  its fee comes out of the **buyer's** balance, so the buyer needs a
  small balance first (a prior dust `send` works).
- If the buyer never claims, the escrow comes back to the seller: the
  chain **auto-refunds** every expired escrow in the first block at/after
  its timeout height (no transaction needed, no fee) — and a block
  carrying an explicit `htlc-refund` for a hash spares that hash from the
  sweep, so `htlc-refund` submitted for the timeout block settles the
  refund explicitly, with the fee and the exact timing under the
  seller's control. Claim and refund are mutually exclusive: exactly one
  of them can ever fire for a given escrow.

Every step is enforced by the chain state machine, not by anyone's
promise: the claim arm requires the secret preimage, the refund arm
requires the timeout, and each escrow settles exactly once. One live
escrow per hash (duplicate hashes are refused), and the live escrow
table is capped (1,024 entries) so the feature cannot bloat the state.

## License

Apache-2.0 — see [`LICENSE`](LICENSE).

**If you use this code**, Apache-2.0 lets you use, modify and redistribute it
— including in closed-source and commercial products — without publishing your
own changes. In return, keep the attribution visible: ship the
[`LICENSE`](LICENSE) alongside the code, keep the copyright/SPDX notices in the
source files, and mark files you changed. You do
not have to credit VIDI in your product UI or marketing; the obligation
attaches to the distributed code. You may not use the VIDI name or logo as if
your product were official.
