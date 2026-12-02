---
id: map-order-successor-two-before-maximum
kind: hole
about: [MAP-ORDER-NEXT-1]
found-by: adversary-checks
class: check-gap
status: resolved
applied: [map-order-index]
---

# The maximum is a valid successor two positions below it

With the maximum live, a cursor two less than the maximum must still return it.
The [original mutation report](evidence/map-order-index/before-port.txt) recorded S44 as surviving.

## Resolution

The [independent probe](evidence/map-order-index/adv-map-order-boundaries.rs) passed on the original
and rejected [S44](evidence/map-order-index/semantic-mutants.json).
The replay killed the mutant with the retained Cargo check
[`adv-map-order-boundaries::two_before_maximum_is_not_exhausted`](../../gen/map-order-index/check/adv-map-order-boundaries.rs).
