---
id: bigint-representation-scalar-edges
kind: hole
about: [BIGINT-REPR-BOUNDS-1]
found-by: adversary-checks
class: check-gap
status: resolved
applied: [bigint-representation]
---

# Logical widths and empty-window offsets

S24 rejects count 2³¹ and top word 1, which require payload width 2³³ − 2.
S35 accepts an empty window at offset 2³² beyond the end of a short view.

## Resolution

The [ported scalar check](evidence/bigint-representation/adv-wide-and-logical.rs) checks counts around 2³¹,
a count of 2³², and empty windows around offset 2³² on both view types.
Both controls failed the ported check.
The native-index narrowing in S26 has a separate target-width ruling.

[Mutation lineage](evidence/bigint-representation/mutation-lineage.tsv) · [Review and receipts](evidence/bigint-representation/review.md)
