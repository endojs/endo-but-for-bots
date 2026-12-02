---
id: map-order-first-insert-upper-digit
kind: hole
about: [MAP-ORDER-UPDATE-1]
found-by: adversary-checks
class: check-gap
status: resolved
applied: [map-order-index]
---

# A first insert at ordinal 15 creates the root and full path

First insertion must set the leaf bit and each ancestor bit, including the root at ordinal
15.
The [original mutation report](evidence/map-order-index/before-port.txt) recorded S37 as surviving.

## Resolution

The [independent probe](evidence/map-order-index/adv-map-order-boundaries.rs) passed on the original
and rejected [S37](evidence/map-order-index/semantic-mutants.json).
The replay killed the mutant with the retained Cargo check
[`adv-map-order-boundaries::first_insert_at_local_upper_boundary_creates_root_with_ancestors`](../../gen/map-order-index/check/adv-map-order-boundaries.rs).
