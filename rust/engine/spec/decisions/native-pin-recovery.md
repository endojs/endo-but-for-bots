---
id: native-pin-recovery
kind: decision
status: decided
affects: [IH-PUB-ATOMIC-1, IH-PUB-RECONCILE-1, IH-WAKE-ACCOUNTING-1, IH-WAKE-RELEASE-1, IH-MAP-PUBLISH-1, IH-MAP-TRACE-1]
sources: [ironhorse-baseline]
---

# Keep persistent object handles at the consumer boundary

## Decision

Persistent object handle names, bindings, authorization, lifetimes and recovery belong
to the embedding consumer. Capability exchange and wire representations belong to the
messaging protocol. The consumer boundary leaves handle recovery and handoff protocol
choices to the embedding layer.

IronHorse preserves guest object identity and the reachability of ordinary guest roots
across checkpoints, with bounded access in the selective wake profile.
The [publication contract](../nodes/native-publication.md) governs atomic checkpoints and
reconciliation of their authoritative machine state, frontier, proof and ordered output.
The same transaction can carry bounded opaque data supplied by the consumer.
IronHorse treats it as bytes and gives it no guest-root or access semantics.

For example, a process can exit after SQLite commits and before the caller receives
the acknowledgement.
On reopen, IronHorse exposes the committed input frontier and the ordered output recorded
with that heap.
The consumer uses its own input and delivery records to decide which work to retry or send.
Acknowledgement by a remote peer is a messaging-layer event.

## Alternatives

The [retired M4H1 proposal](../registries/native-map-pin-publication.md) considered an
engine-owned handle service and two recovery alternatives: comparing a recovered request
with the authoritative result, or independently saving a digest of the computed result
before submission. The earlier decision text at revision `0c82a8b76` records these superseded engine designs.
