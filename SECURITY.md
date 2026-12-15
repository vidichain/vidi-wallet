# Security policy

## Reporting a vulnerability

Report suspected vulnerabilities to **dev@vidichain.com** (or open a GitHub
security advisory on this repository). Include the affected crate, a
minimal reproduction, and the commit you tested against. Please do not
open a public issue for an unpatched vulnerability.

## Scope

- The signing path is the crown jewel: TxBuilder-equivalent faces build
  and ML-DSA-87-sign canonical transactions; a builder that signs the wrong
  preimage, drops a field, or re-uses a nonce can move real value. The
  wire-parity golden faces pin the bytes against the node's own assembler.
- Key material: keys ride the shared key-file envelope (VIDIKEY1 magic +
  sha256 integrity digest + the bare 4896-byte key) so bit rot loads as a
  typed failure instead of silently becoming a different identity; the
  slot gates, lock/unlock faces and exclusive-create writes are all
  load-bearing. A key file that lands world-readable is a defect.
- Hostile inputs: every CLI face answers malformed arguments, truncated
  files and hostile node answers as typed errors, never a crash.
- Out of scope: the node (`vidi-node`), the pool (`vidi-pool`), denial of
  service of public endpoints.

## What this crate will never do

The wallet talks only to the node endpoint its caller configures and the
files its caller names. It never phones home; a build that does is a
vulnerability by definition. Key material never leaves the process except
as signed transactions the caller directs.
