---
id: frozen-equivalent-handle
kind: hole
about: [DESC-DATA-1, DESC-RESULT-1]
found-by: adversary-checks
class: check-gap
status: resolved
applied: [object-descriptors]
---

# Frozen descriptors accept an equivalent handle

The comparator supplied by the caller can equate two distinct Rust representations of the same guest value. A frozen descriptor must accept that patch and retain its original representation.

## Resolution

The [independent probe](evidence/object-descriptors/adv-descriptor-boundaries.rs) passed on
the original and rejected [mutant S22](evidence/object-descriptors/semantic-mutants.json).
The retained Cargo check is `adv-descriptor-boundaries::frozen_data_accepts_an_alternate_representation_of_the_same_handle` in
[adv-descriptor-boundaries.rs](../../gen/object-descriptors/check/adv-descriptor-boundaries.rs).
