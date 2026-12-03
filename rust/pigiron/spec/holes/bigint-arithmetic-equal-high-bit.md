---
id: bigint-arithmetic-equal-high-bit
kind: hole
about: [BIGINT-ARITH-DIV-1]
found-by: adversary-checks
class: check-gap
status: resolved
applied: [bigint-arithmetic]
---

# Equal full-width operands in division

BIG-N44 drops a dividend bit when the current word and the one-limb divisor both equal
0x80000000.
See the [initial results](evidence/bigint-arithmetic/initial-mutation.txt) and
[single-site definitions](evidence/bigint-arithmetic/semantic-mutants.json).

## Resolution

The probe divides negative 0x80000000 by positive 0x80000000.
It checks a negative unit quotient, a canonical zero remainder and exact spent fuel.

The [scalar planning probes](evidence/bigint-arithmetic/adv-planning.rs) and
[arithmetic probes](evidence/bigint-arithmetic/adv-arithmetic.rs) use the public interface.
The [final classifications](evidence/bigint-arithmetic/classification.txt) and
[native Cargo receipt](evidence/bigint-arithmetic/native-cargo-receipt.json) record the results.
