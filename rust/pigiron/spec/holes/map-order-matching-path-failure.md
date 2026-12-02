---
id: map-order-matching-path-failure
kind: hole
about: [MAP-ORDER-RECORD-1]
found-by: adversary-checks
class: check-gap
status: resolved
applied: [map-order-index]
---

# A matching path read failure propagates before any fallback

A read failure reached on the path matching the lower bound is returned as `Read(E)`,
including when a higher branch can supply a successor.
The [original mutation report](evidence/map-order-index/before-port.txt) recorded S24 as surviving.

## Resolution

The [independent probe](evidence/map-order-index/adv-map-order-boundaries.rs) passed on the original
and rejected [S24](evidence/map-order-index/semantic-mutants.json).
The replay killed the mutant with the retained Cargo check
[`adv-map-order-boundaries::matching_path_failure_cannot_be_hidden_by_a_valid_higher_branch`](../../gen/map-order-index/check/adv-map-order-boundaries.rs).
