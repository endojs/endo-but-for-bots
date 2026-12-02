---
id: map-order-minimum-upper-root-child
kind: hole
about: [MAP-ORDER-WORK-1]
found-by: adversary-checks
class: check-gap
status: resolved
applied: [map-order-index]
---

# An unbounded minimum leaves the upper root branch unread

An unbounded successor query follows the descent to the minimum.
The original checks missed a second root descent with digits 0 and 8 set.
The [original mutation report](evidence/map-order-index/before-port.txt) recorded S42 as surviving.

## Resolution

The [independent probe](evidence/map-order-index/adv-map-order-boundaries.rs) passed on the original
and rejected [S42](evidence/map-order-index/semantic-mutants.json).
The replay killed the mutant with the retained Cargo check
[`adv-map-order-boundaries::minimum_uses_only_its_selected_descent`](../../gen/map-order-index/check/adv-map-order-boundaries.rs).
