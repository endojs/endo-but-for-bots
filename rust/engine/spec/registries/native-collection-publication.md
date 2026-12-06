---
id: native-collection-publication
kind: registry
target: rust
depends: [native-durable-map, native-delivery, native-publication]
affects: [IH-MAP-TRACE-1, IH-MAP-PUBLISH-1, IH-DLV-QUIESCENCE-1, IH-DLV-STAGE-1, IH-DLV-ROLLBACK-1, IH-PUB-ATOMIC-1]
---

# Publish the result of logical collection

The [clean mark experiment](native-map-clean-mark.md) observes reachability.
The next native trial must stage actual weak-reference and registry transitions,
then publish and reopen through the delivery consumer.
Start with the existing clean, exclusively attached boundary on memory and SQLite.
Use disposable histories under a distinct trial profile.
The historical M4R1 reader retains its existing maintenance behavior.

## Ordered inputs and publication

Run collection to completion as one consumer-requested input.
A successful collection consumes one input position even when nothing dies.
It invokes no guest callbacks and stages no outbound calls.
Keep all state private until the consumer requests publication.
Use the ordinary publication transaction and lost-acknowledgement reconciliation.
On abort, a read fault or a short budget, restore the preceding successful state.
Where a supported group must replay a collection, reserve its recovery work before
admission. The dispatch count for an ordinary guest call does not bound a heap traversal.

A separate, ordered notification input invokes eligible callbacks using the selected
delivery meter, stages any outbound calls and drains resulting jobs.
An ordinary intervening input must leave cleanup pending unless guest code unregisters
the relevant registration. Use held values that distinguish the registrations and
observe their callbacks through the committed output. Include a live registry reachable
only through an ordinary object and a registry whose last strong reference disappears.

## Dropping the indexed owner

Extend the [rooted and dropped histories](native-map-clean-mark.md#two-histories-with-one-indexed-owner-each).
Collect after a committed edit. Check stale and current references, free-slot state
and pending cleanup on both sides of a real close and reopen.
When the only indexed owner dies, the same publication must retire its live directory
binding before that slot can be used for a different object.
Keep the namespace allocation state independent of the number of live owners.
Retained rows from an old generation or a retired owner must never keep a later
occupant of a reused slot alive. Prove this with actual slot reuse after successful
publication, with an aborted attempt, and with loss of the commit acknowledgement.

Run a single collection between publications first, then cover the group shapes
admitted by the successor, including abort and replay. Keep the consumer in control
of the publication boundary. Exercise a collection whose changed pages exceed the
ordinary small-delivery write limits and check the failure leaves the prior head intact.

## Accounting and optional physical work

Record deterministic logical charges for edits as they happen and for the remaining
work at collection under a versioned meter. Freeze the charges and limits before
checking exact and one-short outcomes. Keep the existing physical rows in the first
paired trial. Optional physical maintenance consumes no input position and invokes no
guest code. Before enabling it, demonstrate that different physical maintenance schedules
produce the same guest fuel, quota decisions, weak transitions, output and replay.
In particular, the mutable Map trial currently admits edits using retained row and
byte inventory. Deleting those rows can change a later admission decision.

## Qualifying the next collection geometry

Start with the [combined point and collection history](native-combined-release-vector.md).
Use the 4,097-row SQLite seed to isolate the first indexed-row refusal while the
allocated slots and chunk arena still fit their current limits.
Record the replay allowance the adapter reserves, actual guest fuel consumed, indexed
rows visited, dirty slot pages and chunk extents submitted, and publication limits separately.
A successful mark alone does not establish that the consumer can publish its result.
For each refusal, inspect the committed predecessor and run an ordinary point delivery.

For a disposable comparison, change one geometry limit while keeping the program, default
consumer limits and guest operations fixed. Report the first limit reached at every phase
from collection admission through publication. Qualify the resulting weak transitions
and later notification against the existing exact collector before proposing a new range.
The consumer requests one exclusive logical collection and separately requests notification.
Internal storage batches must preserve those operation boundaries.
