---
id: frozen-distinct-handle
kind: hole
about: [DESC-DATA-1]
found-by: adversary-checks
class: check-gap
status: resolved
applied: [object-descriptors]
---

# Frozen descriptors reject a different handle

A permissive equality check for compact handles could accept a change to the value of a frozen data property.

## Resolution

The [independent probe](evidence/object-descriptors/adv-descriptor-boundaries.rs) passed on
the original and rejected [mutant S23](evidence/object-descriptors/semantic-mutants.json).
The retained Cargo check is `adv-descriptor-boundaries::frozen_data_rejects_a_distinct_compact_handle` in
[adv-descriptor-boundaries.rs](../../gen/object-descriptors/check/adv-descriptor-boundaries.rs).
