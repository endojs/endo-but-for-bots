---
id: map-order-clear-cursor-digit
kind: hole
about: [MAP-ORDER-WORK-1]
found-by: adversary-checks
class: check-gap
status: resolved
applied: [map-order-index]
---

# A clear cursor digit excludes lower root children

A missing matching digit with no higher branch leaves no permitted descent
Reading a populated lower branch exceeds the two allowed paths.
The [original mutation report](evidence/map-order-index/before-port.txt) recorded S26 as surviving.

## Resolution

The [independent probe](evidence/map-order-index/adv-map-order-boundaries.rs) passed on the original
and rejected [S26](evidence/map-order-index/semantic-mutants.json).
The replay killed the mutant with the retained Cargo check
[`adv-map-order-boundaries::clear_cursor_digit_excludes_lower_root_children`](../../gen/map-order-index/check/adv-map-order-boundaries.rs).
