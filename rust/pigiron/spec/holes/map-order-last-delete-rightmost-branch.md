---
id: map-order-last-delete-rightmost-branch
kind: hole
about: [MAP-ORDER-UPDATE-1]
found-by: adversary-checks
class: check-gap
status: resolved
applied: [map-order-index]
---

# A final delete prunes the rightmost root branch and root

Deleting the sole live ordinal 0xf000000000000000 must emit removal edits for every node
along the path.
The [original mutation report](evidence/map-order-index/before-port.txt) recorded S38 as surviving.

## Resolution

The [independent probe](evidence/map-order-index/adv-map-order-boundaries.rs) passed on the original
and rejected [S38](evidence/map-order-index/semantic-mutants.json).
The replay killed the mutant with the retained Cargo check
[`adv-map-order-boundaries::last_delete_with_rightmost_root_digit_removes_root`](../../gen/map-order-index/check/adv-map-order-boundaries.rs).
