---
id: integrity-third-property
kind: hole
about: [DESC-TEST-1]
found-by: adversary-checks
class: check-gap
status: resolved
applied: [object-descriptors]
---

# A later configurable property defeats both integrity predicates

The original checks allowed a mutated integrity test to examine only the first two descriptors.

## Resolution

The [independent probe](evidence/object-descriptors/adv-descriptor-boundaries.rs) passed on
the original and rejected [mutant S44](evidence/object-descriptors/semantic-mutants.json).
The retained Cargo check is `adv-descriptor-boundaries::third_descriptor_can_prevent_sealing_or_freezing` in
[adv-descriptor-boundaries.rs](../../gen/object-descriptors/check/adv-descriptor-boundaries.rs).
