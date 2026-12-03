---
id: bigint-representation-target-width-byte-order
kind: hole
about: [BIGINT-REPR-BOUNDS-1, BIGINT-REPR-BYTES-1]
found-by: adversary-checks
class: check-gap
status: open
---

# Target width and byte-order coverage

The 64-bit little-endian public suite leaves three genuine gaps.
S26 round-trips the synthetic count through `usize`. With count 2³² and top
word 1 on wasm32, the changed code returns SizeOverflow instead of 2³⁴ − 2.
S41 and S45 substitute host byte order. On a big-endian host, importing
`00 12 34 56 78` would yield `0x78563412`, and exporting `[0x12345678]`
would yield `00 78 56 34 12`.

The independent WASI run passed the original test and failed S26 at its
assertion. The independent Clippy run passed the original library and
diagnosed the exact native-endian substitutions in S41 and S45.
The [pinned auxiliary replay](evidence/bigint-representation/replay-portability.py) reproduces those
differential observations. The public suite still needs portability coverage.
Big-endian runtime execution remains unverified.

[Mutation lineage](evidence/bigint-representation/mutation-lineage.tsv) · [Review and receipts](evidence/bigint-representation/review.md)
