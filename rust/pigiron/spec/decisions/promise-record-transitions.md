---
id: promise-record-transitions
kind: decision
status: convention
affects: [promise-jobs]
---

# Indexed promise records and FIFO jobs

## Decision

Use caller-owned fixed-width records for promise settlement and job scheduling.
A shared gate tracks whether a resolving pair has been called.
A pending promise carries a count of reaction records indexed in registration order.
Settlement produces a cursor the VM can step before guest reentry.
An isolate-wide queue uses a head and count with wrapping indices so repeated drains can
reuse record positions.
The transitions return point-write plans to the existing VM transaction, which owns record
encoding, authority resolution, committed heap roots and rollback.
The declarations of this internal unit define no storage format or guest quota.

## Alternatives

Storing all pending reactions in the promise record would require reading or rewriting that
record in proportion to the number of registrations.
Appending the whole fanout in one transition would require scheduling work that scales with
the number of reactions before the caller can apply a separate debit for each job.
A separate queue in each compartment would require external ordering metadata to recover
the isolate-wide enqueue order.
