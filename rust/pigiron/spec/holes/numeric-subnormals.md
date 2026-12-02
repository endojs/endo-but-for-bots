---
id: numeric-subnormals
kind: hole
about: [DESC-SAME-1]
found-by: adversary-checks
class: check-gap
status: resolved
applied: [object-descriptors]
---

# Number equality for two distinct positive subnormal values

The original checks allowed a mutated comparison to equate two different positive subnormal numbers.

## Resolution

The [independent probe](evidence/object-descriptors/adv-descriptor-boundaries.rs) passed on
the original and rejected [mutant S07](evidence/object-descriptors/semantic-mutants.json).
The retained Cargo check is `adv-descriptor-boundaries::distinct_subnormals_of_the_same_sign_are_not_same_value` in
[adv-descriptor-boundaries.rs](../../gen/object-descriptors/check/adv-descriptor-boundaries.rs).
