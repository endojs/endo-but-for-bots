---
id: commit-boundary
kind: decision
status: decided
affects: [HEAP-ROOTS-1, HEAP-EXECUTION-1, STORE-COMMIT-1, STORE-FAILURE-1, SQLITE-TRANSACTIONS-1, SQLITE-DURABILITY-1, TURN-PUBLISH-1, TURN-DELIVERY-1, TURN-QUIESCENCE-1]
---

# Consumer-controlled checkpoint publication

## Decision

A trusted consumer drives one exclusively owned vat and decides when to publish its next
checkpoint. The portable safe point for the first profile is quiescence following zero or more
complete deliveries. Each delivery drains runnable JavaScript jobs. Pending promises awaiting external
input are compatible with quiescence, as are pending outbound effects.

An uncaught JavaScript exception ends its job. The VM continues draining remaining jobs.
Only explicit syscalls contribute to the published result series.
Fuel or other deterministic resource exhaustion rolls back that delivery while keeping earlier
quiescent deliveries staged in the live checkpoint group.
After fuel exhaustion the consumer can replay that input from its original delivery boundary
with a fresh, larger budget.
An engine failure aborts the unpublished checkpoint group.
Cancellation and timeout that hide a submitted publication's outcome require reconciliation.

The consumer may stage several quiescent inputs in one checkpoint attempt.
Publication atomically installs VM state, input consumption frontier, ordered syscall
records with stable IDs, and a consumer marker or opaque consumer transaction data.
The consumer can use an equivalent composition if recovery sees the same atomic transition.
Aborting the group discards all its deliveries.
A process crash before publication discards the group and may require replay of the entire
unpublished input suffix. After publication, reopening exposes the committed frontier and
the retained output batch by its original identity.

Physical writes to private state may begin before quiescence and continue incrementally during
execution. The publication safe point governs which logical state becomes visible. It does
not require a snapshot of an executing instruction or imply one full copy of the heap.
A backend can use an abortable write transaction or prepare private versions for a durable
root publication. A backend for a WASM embedding follows the same logical contract.

## Alternatives

Publishing one checkpoint per quiescent input simplifies recovery and spends a durable
publication per input. Grouping trades a larger replay suffix for fewer publications.
The consumer selects the cadence within the safe-point contract.
