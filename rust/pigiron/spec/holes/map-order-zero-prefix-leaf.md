---
id: map-order-zero-prefix-leaf
kind: hole
about: [MAP-ORDER-RECORD-1]
found-by: adversary-checks
class: check-gap
status: resolved
applied: [map-order-index]
---

# A zero leaf mask under prefix zero is corrupt

A zero mask on a required leaf is corrupt for both entry points, including when all its
prefix digits are zero.
The [original mutation report](evidence/map-order-index/before-port.txt) recorded S19 as surviving.

## Resolution

The [independent probe](evidence/map-order-index/adv-map-order-boundaries.rs) passed on the original
and rejected [S19](evidence/map-order-index/semantic-mutants.json).
The replay killed the mutant with the retained Cargo check
[`adv-map-order-boundaries::zero_leaf_under_zero_prefix_is_corrupt`](../../gen/map-order-index/check/adv-map-order-boundaries.rs).
