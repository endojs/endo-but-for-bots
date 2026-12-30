---
id: worker-effect-replay
kind: hole
about: [IH-RECOVERY-INPUT-1, IH-RECOVERY-EFFECT-1, IH-RECOVERY-REPLAY-1]
found-by: spec-author
class: check-gap
status: resolved
---

# Verify the correspondence between a hub commit and a replayed delivery

The hub can publish a completed delivery before the next SQLite checkpoint.
Recovery then depends on the durable input and the previous heap reconstructing the
same guest state and exactly the same ordered frame bytes under the same sequence numbers.
A hub watermark alone would hide different bytes emitted under a reused sequence number.

## Resolution

The [native reliability test](../../../../packages/thixotrope/test/ironhorse/reliability.js)
runs the [multi-frame replay vectors](../registries/worker-effect-replay-vectors.md).
It interrupts the daemon before and after hub publication and after the first append
to the sleeping destination's journal.
For that append it checks both a completed sync and a full line followed by an
injected error before sync, with the matching frame still queued at the hub.
It interrupts startup twice more in each case.
The test compares complete numbered batches before duplicate suppression, the destination
journal and both guests' state with an uninterrupted run.
A further restart after checkpointing must produce no new deliveries.

This closes the check for the local two-vat workload.
The heap and the hub still commit independently.
See the [remaining storage checks](worker-recovery-power-loss.md) for failures within
those commits.
