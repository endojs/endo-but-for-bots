---
id: indexed-ephemeron-mark-workspace
kind: decision
status: convention
affects: [EPHMARK-EPOCH-1, EPHMARK-ROOTS-1, EPHMARK-STRONG-1, EPHMARK-ACTIVATE-1, EPHMARK-COMPLETE-1, EPHMARK-RETRY-1, EPHMARK-BUDGET-1]
---

# Index each conditional row by both guards

## Decision

Run strong adjacency and incident conditional adjacency when an indexed pending
node is selected. Persist one exclusive incident-row cursor. A conditional
row occurs under at most two distinct guard identities. When its second guard
becomes marked, at least one visit can activate the value, and the existing mark
index prevents duplicate pending entries. This scheme uses no mutable wait list
or per-row liveness bit. The private workspace is bound to the exact source and
requires no changes to the authoritative store or prior strong-mark unit.

## Alternatives

Repeated full passes through conditional rows are simple but can reread large
unaffected ranges for each newly marked key. A mutable wait index could avoid
some mark probes, at the cost of another durable workspace index and atomic
registration and wakeup edits.
