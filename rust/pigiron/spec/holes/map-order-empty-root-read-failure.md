---
id: map-order-empty-root-read-failure
kind: hole
about: [MAP-ORDER-RECORD-1]
found-by: adversary-checks
class: check-gap
status: resolved
applied: [map-order-index]
---

# Root read failures propagate when the root is expected absent

Both entry points must return a root read failure as `Read(E)` even when the caller expects
an absent root.
The [original mutation report](evidence/map-order-index/before-port.txt) recorded S18 as surviving.

## Resolution

The [independent probe](evidence/map-order-index/adv-map-order-boundaries.rs) passed on the original
and rejected [S18](evidence/map-order-index/semantic-mutants.json).
The replay killed the mutant with the retained Cargo check
[`adv-map-order-boundaries::reads_preserve_failure_when_metadata_expects_an_empty_index`](../../gen/map-order-index/check/adv-map-order-boundaries.rs).
