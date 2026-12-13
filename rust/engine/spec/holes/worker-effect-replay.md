---
id: worker-effect-replay
kind: hole
about: [IH-RECOVERY-INPUT-1, IH-RECOVERY-EFFECT-1, IH-RECOVERY-REPLAY-1]
found-by: spec-author
class: check-gap
status: open
---

# Verify the correspondence between a hub commit and a replayed delivery

The hub can publish a completed delivery before the next SQLite checkpoint.
Recovery then depends on the durable input and the previous heap reconstructing the
same guest state and exactly the same ordered frame bytes under the same sequence numbers.
A hub watermark alone would hide different bytes emitted under a reused sequence number.

The [multi-frame replay vectors](../registries/worker-effect-replay-vectors.md)
specify the required observations and interruption points.
Extend the counter and crash tests with a delivery that produces several distinct frames.
Record frame identities and bytes before hub deduplication, interrupt publication and
recovery repeatedly, and compare the recovered guest state and destination journals
with an uninterrupted run.
Include a sleeping destination and restart with no new traffic.
Until this correspondence is established, a checkpoint test by itself cannot demonstrate
atomic publication of an entire turn across the vat and the hub.
