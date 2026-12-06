---
id: native-map-pin-publication
kind: registry
target: rust
depends: [native-durable-map, native-publication, native-selective-wake]
affects: [IH-MAP-TRACE-1, IH-PUB-ATOMIC-1, IH-PUB-RECONCILE-1, IH-WAKE-ACCOUNTING-1, IH-WAKE-RELEASE-1]
---

# Retired M4H1 object-handle proposal

The former M4H1 draft proposed an IronHorse service for selecting guest references,
assigning persistent names and resolving them across publications.
It also proposed binding rows, a dedicated strong root, typed request and result encodings,
and an independently recoverable submission.
The proposal is superseded by the [consumer boundary decision](../decisions/native-pin-recovery.md).
The original draft is preserved in Git at revision `0c82a8b76` at this path.
M4H1 is retired as an IronHorse profile proposal.

IronHorse qualifies the guest-side pieces through existing contracts.
[Map and VM state](../nodes/native-durable-map.md) preserve object identity and trace ordinary
roots. [Selective wake](../nodes/native-selective-wake.md) bounds access to selected state.
[Publication](../nodes/native-publication.md) commits the machine, output and bounded opaque
consumer transaction data in one transition.
Persistent consumer object names, lifetimes and recovery belong to the embedding consumer.
Capability exchange belongs to the messaging protocol.
