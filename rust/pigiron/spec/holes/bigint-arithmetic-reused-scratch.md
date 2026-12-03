---
id: bigint-arithmetic-reused-scratch
kind: hole
about: [BIGINT-ARITH-WORK-1, BIGINT-ARITH-BOUNDS-1]
found-by: adversary-checks
class: check-gap
status: resolved
applied: [bigint-arithmetic]
---

# Repeated calls on a caller-owned scratch slice

BIG-N46 changes a spare word during a zero-size success.
BIG-N47 clears the whole caller slice before a bulk debit that will fail.
See the [initial results](evidence/bigint-arithmetic/initial-mutation.txt) and
[single-site definitions](evidence/bigint-arithmetic/semantic-mutants.json).

## Resolution

The caller poisons the second word before a zero-prefix operation and preserves a result
across a low-fuel call. Both observations check the entire unchanged caller slice.

The [scalar planning probes](evidence/bigint-arithmetic/adv-planning.rs) and
[arithmetic probes](evidence/bigint-arithmetic/adv-arithmetic.rs) use the public interface.
The [final classifications](evidence/bigint-arithmetic/classification.txt) and
[native Cargo receipt](evidence/bigint-arithmetic/native-cargo-receipt.json) record the results.
