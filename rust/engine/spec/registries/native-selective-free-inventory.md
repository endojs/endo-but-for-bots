---
id: native-selective-free-inventory
kind: registry
target: rust
depends: [native-selective-wake, native-allocator-collection-trial]
affects: [IH-WAKE-QUIET-1, IH-WAKE-ACCOUNTING-1, IH-MAP-PUBLISH-1, IH-DLV-ROLLBACK-1, IH-RECLAIM-EQUIVALENCE-1]
---

# Cold wake with a large free inventory

The [A1 cleared-Map history](../../targets/native/evidence/m6/allocator-publication/README.md)
accessed one Map row and read 977 packed allocator segments.
Use that checkpoint shape to test both the cost of the first delivery and the order of
subsequent allocations.

## Admission and ownership

The native store may serve the free list selectively under its exclusive publication
lease when it can establish that its membership index and ordered segments describe
the same committed slots. Bind that fact to the committed generation and slot and free
counts. Establish it on verified fresh bootstrap, then carry it forward in the same
transaction that checks and changes both representations. Every retained ID must
still be in range when geometry changes. Missing or stale evidence takes the existing
fully checked restore path. An ordinary write to an unqualified history does not
qualify its unchanged prefix. Existing stores can continue using eager restore.

Verify roots, side-table references and selected live records against current free
membership. The staged changes to a slot take precedence over committed membership.
An allocation takes the same last available ID as uninterrupted execution.
A store fault during attachment, allocation or replay must preserve the last
published state and its output. Advance the allocator's backing generation only
when the paired heap commit succeeds. A lost reply uses authoritative store recovery.

## Measurements and controls

- Measure cold open, one Map lookup or arithmetic delivery, publication or rollback,
  and close. Run an unchanged delivery beside small and million-entry histories.
  Zero ordered segments are needed until an operation consults or changes order.
  Count actual allocations made by the VM, including helpers used by the guest.
- Measure a small allocation within a partial segment and one that crosses into
  its predecessor. Charge all materialized segments and membership probes, including
  those for validating roots, separately from pager reads and WAL bytes. Reading the
  untouched prefix or creating an in-memory entry per free slot fails the wake target.
- Verify exact LIFO reuse, successful and failed deliveries, private replay, complete
  export, full GC and separately requested finalization against the eager reference.
  Whole-inventory operations can read the whole inventory. Keep their costs out of
  the foreground point measurement.
- Include a missing or mismatched generation, malformed selected segment, free root,
  stale writer, and loss before and after commit. A touched segment must match its
  expected width and contain distinct in-range IDs consistent with its index. A
  certified, untouched portion inherits its validity under the trusted-store contract.
  Keep comprehensive validation available to audit the complete stored representation.

### Publishing Promise state after collection

Open a certified A1 checkpoint with free slots from a completed collection and a
retained child whose async function is suspended.
Settle its Promise, drain its jobs and publish through the ordinary indexed session.
Selection of live Promise records during publication must observe the candidate's
allocator state, including slots reused since the committed checkpoint.
A lookup that needs an unchanged slot's committed membership must use the same backing
and generation as the rest of the checkpoint operation.
A store error leaves the committed heap, frontier and output available for recovery.

Check the observation and receipt against a fresh reopen.
Count membership lookups and ordered free-list segment reads separately for guest work
and publication.
Compare small and million-entry histories at equivalent input boundaries.
Hosts using the ordinary checkpoint entry point need no preliminary materialization of
the free list for this operation.
The [paired pruning trial](native-combined-release-vector.md#physical-pruning-with-a-retained-child)
exercises this publication after a wide collection and again after a finalizer's Promise job.
