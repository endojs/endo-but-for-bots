---
id: native-reclamation-boundary
kind: decision
status: decided
affects: [HEAP-LAZY-1, HEAP-ROOTS-1, HEAP-EXECUTION-1, HEAP-COLLECTION-1, STORE-SNAPSHOT-1, STORE-COMMIT-1, STORE-FAILURE-1, STORE-COMPATIBILITY-1, TURN-QUIESCENCE-1, WAKE-ACCOUNTING-1, PERF-HISTORY-1, PERF-PUBLICATION-1, RECLAIM-LIVE-1, RECLAIM-RETAIN-1, RECLAIM-DEAD-1, RECLAIM-BOUNDS-1, RECLAIM-PROGRESS-1, RECLAIM-RACE-1, RECLAIM-DURABLE-1, RECLAIM-INVISIBLE-1, RECLAIM-FUEL-1, RECLAIM-WAKE-1, RECLAIM-COMPAT-1]
---

# Consumer-controlled native maintenance

## Decision

Qualify general native heap reclamation through explicitly granted bounded slices at a
committed quiescent boundary.
The consumer controls cadence, authorizes publication and may decline maintenance.
Given sufficient grants and authorization on a stable guest graph, remove all records
outside the required storage retention set regardless of the unreachable graph's shape.
The [separate cleanup input](finalization-delivery.md) can still invoke callbacks after
their owners lose the last guest path. Preserve all state needed by those calls without
giving it independent liveness at the next logical GC.
A vat continues to run without maintenance, including when authorized mutation invalidates
an unfinished pass.
Completing a collection on a continuously changing graph requires a collector-specific
progress argument or a consumer-supplied stable window. The baseline guarantee uses a
stable window. Changes of revision caused solely by the pass itself do not end it.

A maintenance publication may advance the opaque head revision and may stale older tokens
under the store contract. It retains the same guest state, input frontier and outbox
obligations. Compare output bytes and order across maintenance cadences and verify IDs for
each chosen guest publication marker. For an already published batch, its original marker
and ordinal remain exact through every maintenance schedule. Retention and output
disposition remain consumer policy. Maintenance publishes no new output.
Measure a bounded slice and its native work independently of ordinary guest publication.
Physical page reuse and shrinking are backend observations.

The [native workload history](../registries/native-workload-history.md) shows that
consuming settled async frames removes their root records while unreachable captured
objects and independently unreachable cycles remain durable.
An entry-point-specific cleanup would leave allocations that never reached a durable root
and cycles spanning arbitrary admitted record families.
Explicit maintenance keeps the existing cold wake and guest replay budgets independent
of the total current or historic heap.

## Alternatives

Scheduling a mandatory collection in ordinary wake or guest publication conflicts with
the point wake and dirty-byte guarantees.
A storage layout may batch, version, or privately prepare reclamation if its exposed
snapshots and measured slice limits satisfy the behavior node.
