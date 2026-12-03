---
id: bigint-arithmetic-planner-layout
kind: hole
about: [BIGINT-ARITH-BOUNDS-1, BIGINT-ARITH-WORK-1]
found-by: adversary-checks
class: check-gap
status: resolved
applied: [bigint-arithmetic]
---

# Overflow of the required workspace

BIG-N01 through BIG-N03 replace distinct checked layout additions with wrapping arithmetic.
See the [initial results](evidence/bigint-arithmetic/initial-mutation.txt) and
[single-site definitions](evidence/bigint-arithmetic/semantic-mutants.json).

## Resolution

The public preflight probes exercise product overflow and both additions in division layout.
They require Workspace after the dispatch debit, even with the largest possible capacity.

The [scalar planning probes](evidence/bigint-arithmetic/adv-planning.rs) and
[arithmetic probes](evidence/bigint-arithmetic/adv-arithmetic.rs) use the public interface.
The [final classifications](evidence/bigint-arithmetic/classification.txt) and
[native Cargo receipt](evidence/bigint-arithmetic/native-cargo-receipt.json) record the results.
