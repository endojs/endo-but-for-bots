---
id: bigint-arithmetic-planner-debit
kind: hole
about: [BIGINT-ARITH-BOUNDS-1, BIGINT-ARITH-WORK-1]
found-by: adversary-checks
class: check-gap
status: resolved
applied: [bigint-arithmetic]
---

# Bulk fuel arithmetic after a feasible layout

BIG-N04 through BIG-N07 and BIG-N10 through BIG-N12 wrap a bulk term or its sum.
See the [initial results](evidence/bigint-arithmetic/initial-mutation.txt) and
[single-site definitions](evidence/bigint-arithmetic/semantic-mutants.json).

## Resolution

The linear, multiplication and division probes keep the prefix representable while forcing
one debit term or its final sum above u64::MAX. Each expects Fuel with only dispatch consumed.

The [scalar planning probes](evidence/bigint-arithmetic/adv-planning.rs) and
[arithmetic probes](evidence/bigint-arithmetic/adv-arithmetic.rs) use the public interface.
The [final classifications](evidence/bigint-arithmetic/classification.txt) and
[native Cargo receipt](evidence/bigint-arithmetic/native-cargo-receipt.json) record the results.
