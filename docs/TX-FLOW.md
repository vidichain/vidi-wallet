# Transaction flow

How `vidi-wallet` turns a command line into a signed v0.3 transaction, which node
RPC faces it uses, and how each answer is classified. The CLI reference is in
the [README](../README.md); wire types and encodings are owned by
`tnet-core` / `vidi-sdk` in the sibling repositories, not re-implemented here.

## 1. Node RPC faces used

Newline-delimited JSON over TCP. One request line, one response line (the
wallet bounds the response at the SDK's `RESPONSE_LINE_MAX_BYTES`).

| request | answer used | purpose |
|---|---|---|
| `{"tip": null}` | `tip.height`, `tip.hash` | chain tip display in `balance` |
| `{"acct": {"a": "<66-hex>"}}` | `acct.{balance, locked, nonce, registered}` | state for display and tx construction |
| `{"pool": null}` | `pool.txs` — array of wire-hex txs | count this address's in-flight txs |
| `{"status": null}` | fee schedule fields | price the transaction (SDK `fee_from_status`) |
| `{"submit": {"tx": "<hex>"}}` | `ok` / `tx_id`, or `err` | submit the canonical standalone encoding |
| `{"seal": {"face": "<hex>"}}` | `{"sealr": {"ok": true, "id": …}}` or `{"sealr": {"ok": false, "err": …}}` | submit one rebuilt mining-escrow seal (the `claim` transport) |

Transport failures become a typed `rpc_err` value, not a panic. Callers decide:
read-only display degrades with a warning; tx construction fails closed.

The `acct` answer additionally carries `escrow_list` — the additive
`[height, amount]` pairs the `claim` face spends. The claim transport is
not a transaction: seals carry no fee field and no nonce is spent, and
the ack rides the action-verb convention (`{"sealr"}`); a node without
the face answers the top-level `{"err":"unknown rpc"}` and the wallet
stops honestly (the claim-transport node build is the v0.4.0 line).

## 2. The transaction object (v0.3)

Fields the wallet sets (`TxV03`):

| field | wallet behavior |
|---|---|
| `kind` | send / lock / unlock; governance kinds come from the SDK builders |
| `from` | 33-byte address (`version 0x01` + 32-byte hash), derived from the key |
| `nonce` | used nonce + this address's in-flight tx count (see §3) |
| `fee` | 0 at build time; replaced by the priced fee before signing (see §5) |
| `to` | the 33-byte recipient for `send`; all-zero for `lock`/`unlock` |
| `amount` | exact atoms, integer-parsed (see README §6) |
| `first_pk` | the public key **iff** the account is unregistered (first-spend witness) |
| `sig` | ML-DSA-87 over the sign message (see §6) |
| `htlc`, `ops`, `gov` | empty / `None` for the value verbs; `gov` set by the builders |

## 3. Nonce model

v0.3 has a single per-account nonce. A tx is valid only when `tx.nonce` equals
the account's **used nonce**; mempool admission does not check it, but block
application does — a stale nonce poisons the block that includes it.

The wallet therefore:

1. reads `acct.nonce` (typed; missing or mistyped is fatal — never guessed);
2. counts this address's txs currently in `pool.txs` (each decoded with the
   v0.3 decoder; an undecodable entry is fatal rather than silently undercounted);
3. submits with `nonce = used + pending`.

If the pool face itself is unavailable, steps 2–3 degrade to the bare used nonce
with a loud warning. That is the one case where a collision is possible, and the
node decides.

## 4. First-spend witness

An account that has never sent cannot be resolved to a public key from the
ledger alone. `acct.registered` tells the wallet which shape to build:

- `registered = true` → omit `first_pk`;
- `registered = false` → carry the public key inline.

A missing or mistyped `registered` field is a fatal refusal: guessing it would
produce the wrong witness shape.

## 5. Fee intake

The fee comes from the node's `status` face through the SDK's uniform formula
(worst-case schedule walk with two blocks of headroom, fixed-point over the
fee's own varint length). The helper writes the final fee **into the tx**, so
the signature below covers it. While the chain's fee table is inactive the fee
is zero.

Governance uses the same two-pass pattern: build a draft at fee 0 → price the
draft off `status` (its signature voids during pricing — expected) → rebuild at
the priced fee → sign and submit.

## 6. Signing

- Preimage: `chain_id ‖ DOMAIN_TX ‖ body` via `tx_sign_msg` — the scheme-binding
  domain byte precedes the body so a signature cannot be replayed in another
  context.
- ML-DSA-87, deterministic (`rnd = 0`).
- **Mandatory self-verify**: every signature is verified immediately; a failure
  exits 3 and nothing is submitted.
- `TN_WALLET_PARANOID`: signing/building runs a second time and must reproduce
  the same bytes; any divergence exits 3.

## 7. Submit outcome classification

| node answer | wallet output | exit |
|---|---|---|
| `ok = true` | `accepted: <verb> <args> (tx <id…>)` | 0 |
| `err` starting with `duplicate` | `already in mempool: …` | 0 |
| any other `err` | `rejected: … err=<verbatim>` | 1 |
| no `ok`, no `err` | `rejected: … err=unexpected node response` | 1 |
| transport failure | `node unreachable: …` | 1 |

A duplicate submission is deliberately treated as success: the tx is already
pooled, and retrying would never change that.

## 8. Governance variants

| verb | tx body | local gates before any RPC |
|---|---|---|
| `gov-propose` | kind = propose, param id, new value in bps | parameter name/id mapping; `bps` parses as `u16` |
| `gov-vote` | kind = vote, 32-byte proposal id (= propose tx id), yes/no | 32-byte hex; exact `yes`/`no` |
| `gov-challenge` | kind = challenge, two headers + two vouches | evidence file: exactly four hex keys, each decoding as its canonical face |

The chain judges everything else (activation height, deposit, open-proposal
rules, equivocation verdict). The wallet prints the refusal verbatim and exits 1.

Example evidence file (canonical faces, hex-encoded):

```json
{
  "header_a": "<hex of encode_header_v03>",
  "vouch_a":  "<hex of encode_vouch_v03>",
  "header_b": "<hex of encode_header_v03>",
  "vouch_b":  "<hex of encode_vouch_v03>"
}
```

## 9. Error taxonomy

| class | example | exit |
|---|---|---|
| usage / local shape | bad amount, bad address, unknown param, wrong arity | 2 |
| key-face | key file not owner-private, invalid key bytes, unreadable input | 4 |
| self-verify | signature failed its own check, paranoid mismatch | 3 |
| node state | no usable `acct`, refused submit, unreachable at submit | 1 |
| display-only degrade | tip unavailable, no `acct` answer for `balance` | 0 + warning/note |
