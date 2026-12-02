---
id: map-order-exhausted-lower-root-child
kind: hole
about: [MAP-ORDER-WORK-1]
found-by: adversary-checks
class: check-gap
status: resolved
applied: [map-order-index]
---

# An exhausted maximum cursor leaves lower branches unread

After validating the root at the maximum cursor, a branch below the cursor belongs to
neither permitted path.
The [original mutation report](evidence/map-order-index/before-port.txt) recorded S21 as surviving.

## Resolution

The [independent probe](evidence/map-order-index/adv-map-order-boundaries.rs) passed on the original
and rejected [S21](evidence/map-order-index/semantic-mutants.json).
The replay killed the mutant with the retained Cargo check
[`adv-map-order-boundaries::exhausted_cursor_leaves_lower_root_children_unread`](../../gen/map-order-index/check/adv-map-order-boundaries.rs).
