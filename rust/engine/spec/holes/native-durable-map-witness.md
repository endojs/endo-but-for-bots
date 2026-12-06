---
id: native-durable-map-witness
kind: hole
about: [IH-MAP-KEY-1, IH-MAP-EDIT-1, IH-MAP-ITER-1, IH-MAP-PUBLISH-1, IH-MAP-TRACE-1, IH-MAP-FORMAT-1]
found-by: spec-author
class: check-gap
status: open
evidence: [spec/registries/native-map-vectors.md, targets/native/evidence/README.md]
---

# The production path lacks a combined indexed Map witness

The trial has observed deltas for replacement and insert and restart and exact-GC
controls. Require checks for full key equivalence, live clear, affected edge and
cursor retention, bounded edits, atomic M3 publication and offline conversion
using one admitted tuple. Exercise deliberately wrong equality, cursor retirement
and torn rows or a stale index through independent observations.

The [clean mark trial](../../targets/native/evidence/m4/README.md#marking-the-mutable-map-after-publication)
observes the current entries of a reachable owner on both reference stores.
The dropped-owner control retains the physical directory and visits zero Map rows.
The [M6G1 tests](../../targets/native/evidence/m6/README.md) cover a durable sweep,
slot reuse and recovery on the collection trial.
Larger heaps and additional Map key types still need qualification.
