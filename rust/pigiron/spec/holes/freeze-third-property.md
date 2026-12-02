---
id: freeze-third-property
kind: hole
about: [DESC-SEAL-1]
found-by: adversary-checks
class: check-gap
status: resolved
applied: [object-descriptors]
---

# Freezing visits every descriptor

The original checks allowed a mutated freeze operation to leave the third property writable. The result must report the first change and preserve idempotence on repetition.

## Resolution

The [independent probe](evidence/object-descriptors/adv-descriptor-boundaries.rs) passed on
the original and rejected [mutant S39](evidence/object-descriptors/semantic-mutants.json).
The retained Cargo check is `adv-descriptor-boundaries::freezing_reaches_a_third_descriptor_and_is_idempotent` in
[adv-descriptor-boundaries.rs](../../gen/object-descriptors/check/adv-descriptor-boundaries.rs).
