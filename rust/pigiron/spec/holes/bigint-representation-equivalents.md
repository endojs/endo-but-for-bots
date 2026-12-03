---
id: bigint-representation-equivalents
kind: hole
about: [BIGINT-REPR-BYTES-1, BIGINT-REPR-BOUNDS-1]
found-by: adversary-checks
class: clarification
status: resolved
applied: [bigint-representation]
---

# Equivalent changes to admitted values

Four surviving edits preserve the contract for every admitted input.

## Resolution

- S15 compares the checked sign against zero instead of one. Its domain is exactly {0, 1}.
- S27 is a textually identical control.
- S36 takes the maximum of the start and successful endpoint. Checked addition of
  an unsigned length guarantees that the endpoint is at least the start.
- S51 clamps an unsigned remaining byte count to [0, 4] in place of taking
  its minimum with 4. Both produce the same count and read the same bytes.

[Mutation lineage](evidence/bigint-representation/mutation-lineage.tsv) · [Review and receipts](evidence/bigint-representation/review.md)
