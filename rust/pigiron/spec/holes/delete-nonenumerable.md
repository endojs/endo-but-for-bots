---
id: delete-nonenumerable
kind: hole
about: [DESC-DELETE-1]
found-by: adversary-checks
class: check-gap
status: resolved
applied: [object-descriptors]
---

# Configurability governs deletion of a hidden property

The original checks allowed a mutant to refuse deletion of a configurable nonenumerable data property.

## Resolution

The [independent probe](evidence/object-descriptors/adv-descriptor-boundaries.rs) passed on
the original and rejected [mutant S37](evidence/object-descriptors/semantic-mutants.json).
The retained Cargo check is `adv-descriptor-boundaries::configurable_non_enumerable_data_is_deletable` in
[adv-descriptor-boundaries.rs](../../gen/object-descriptors/check/adv-descriptor-boundaries.rs).
