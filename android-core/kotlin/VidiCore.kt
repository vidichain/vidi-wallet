/*
 * Copyright 2026 The VIDI Project Authors
 * SPDX-License-Identifier: Apache-2.0
 *
 * The Kotlin call surface for libvidi_wallet_android.so — the reference
 * wrapper an Android app copies verbatim. Every function takes and returns
 * STRINGS: JSON in, JSON out, `{"err": "…"}` on any failure (never a Java
 * exception, never a null). The seeds live inside the caller's heap only;
 * the core holds nothing across calls and zeroizes on drop.
 *
 * Build: the core ships as `libvidi_wallet_android.so` (aarch64) — place it
 * under app/src/main/jniLibs/arm64-v8a/ and this object loads it once.
 */
package com.vidichain.wallet

object VidiCore {
    init {
        System.loadLibrary("vidi_wallet_android")
    }

    /** seed hex64 -> {"address":"vidi1…","pk_hex":"…"} (the FULL 2592-byte pk). */
    external fun derive(seed: String): String

    /** secret hex64 -> sha256 hex64 — the escrow commitment to hand the seller. */
    external fun htlcHash(secret: String): String

    /** (timeoutHeight, tip) -> "true"/"false" — the node's window (tip+10, tip+43200]. */
    external fun checkTimeout(timeout: Long, tip: Long): String

    /**
     * status JSON + tx JSON -> fee atoms as a string (two-pass pricing:
     * price FIRST, then sign with `"fee": <that value>` in tx JSON).
     * tx JSON: {"op":"send|htlc-create|htlc-claim|htlc-refund",
     *           "seed_hex","nonce","to","amount","hash_hex","secret_hex",
     *           "timeout","include_pk"}
     */
    external fun feeFromStatus(status: String, tx: String): String

    /** tx JSON (with the priced "fee") -> standalone wire hex, ready to submit. */
    external fun sign(tx: String): String

    /** acct JSON -> "true"/"false" — an unregistered address must set include_pk. */
    external fun registered(acct: String): String
}
