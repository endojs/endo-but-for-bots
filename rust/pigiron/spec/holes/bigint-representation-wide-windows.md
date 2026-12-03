---
id: bigint-representation-wide-windows
kind: hole
about: [BIGINT-REPR-BOUNDS-1, BIGINT-REPR-BYTES-1]
found-by: adversary-checks
class: check-gap
status: resolved
applied: [bigint-representation]
---

# Wide inputs and interior windows

S13 and S17 add format caps that reject a canonical 131,073-byte
magnitude and a canonical 32,769-word input.
S42 and S46 lose the nonzero interior word at offset 8,193 during import or export.

## Resolution

The [ported wide-window check](evidence/bigint-representation/adv-wide-and-logical.rs) accepts both input views,
copies the independently specified interior word in both directions, and checks
the untouched canaries on either side of each output.
All four controls failed this check after the port.

[Mutation lineage](evidence/bigint-representation/mutation-lineage.tsv) · [Review and receipts](evidence/bigint-representation/review.md)
