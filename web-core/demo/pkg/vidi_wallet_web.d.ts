/* tslint:disable */
/* eslint-disable */

/**
 * The node's create-timeout window, verbatim ((tip+10, tip+43200]).
 * Offline the caller supplies the tip (from their node's tip face).
 */
export function check_timeout(timeout: bigint, tip: bigint): boolean;

/**
 * Derive the identity from a seed: display address + FULL ML-DSA-87
 * public key hex (2592 bytes — the raw pk, not the 33-byte address).
 */
export function derive(seed_hex: string): string;

/**
 * Price a transaction from the node's `{"status"}` face (paste the JSON
 * your node gives you): the SDK's uniform formula, two blocks of headroom.
 * The tx body is rebuilt in memory at fee 0 — an UNSIGNED body has no wire
 * face (the decoder pins the signature length), so there is no draft hex.
 */
export function fee_from_status(status_json: string, tx_json: string): bigint;

/**
 * sha256 of the escrow secret — the commitment the seller needs. sha256
 * runs over the RAW secret bytes, so the input is the 64-hex encoding of
 * those bytes (the demo shows a live example of the whole flow).
 */
export function htlc_hash(secret_hex: string): string;

/**
 * Registration face from a pasted `{"acct": …}` object: an unregistered
 * address must carry its public key inline (the first-spend witness).
 */
export function registered(acct_json: string): boolean;

/**
 * The final face: same body with the priced fee (`fee` in tx_json),
 * ML-DSA-87 signed, returned as standalone wire hex ready to submit.
 */
export function sign(tx_json: string): string;

export type InitInput = RequestInfo | URL | Response | BufferSource | WebAssembly.Module;

export interface InitOutput {
    readonly memory: WebAssembly.Memory;
    readonly check_timeout: (a: bigint, b: bigint) => [number, number, number];
    readonly derive: (a: number, b: number) => [number, number, number, number];
    readonly fee_from_status: (a: number, b: number, c: number, d: number) => [bigint, number, number];
    readonly htlc_hash: (a: number, b: number) => [number, number, number, number];
    readonly registered: (a: number, b: number) => [number, number, number];
    readonly sign: (a: number, b: number) => [number, number, number, number];
    readonly __wbindgen_externrefs: WebAssembly.Table;
    readonly __externref_table_dealloc: (a: number) => void;
    readonly __wbindgen_malloc: (a: number, b: number) => number;
    readonly __wbindgen_realloc: (a: number, b: number, c: number, d: number) => number;
    readonly __wbindgen_free: (a: number, b: number, c: number) => void;
    readonly __wbindgen_start: () => void;
}

export type SyncInitInput = BufferSource | WebAssembly.Module;

/**
 * Instantiates the given `module`, which can either be bytes or
 * a precompiled `WebAssembly.Module`.
 *
 * @param {{ module: SyncInitInput }} module - Passing `SyncInitInput` directly is deprecated.
 *
 * @returns {InitOutput}
 */
export function initSync(module: { module: SyncInitInput } | SyncInitInput): InitOutput;

/**
 * If `module_or_path` is {RequestInfo} or {URL}, makes a request and
 * for everything else, calls `WebAssembly.instantiate` directly.
 *
 * @param {{ module_or_path: InitInput | Promise<InitInput> }} module_or_path - Passing `InitInput` directly is deprecated.
 *
 * @returns {Promise<InitOutput>}
 */
export default function __wbg_init (module_or_path?: { module_or_path: InitInput | Promise<InitInput> } | InitInput | Promise<InitInput>): Promise<InitOutput>;
