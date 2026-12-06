---
id: native-combined-release-vector
kind: registry
target: rust
depends: [native-code-restart-vectors, native-collection-publication, native-map-reference-publication, native-uint8array-harden-resume, native-physical-reclamation]
affects: [IH-DLV-QUIESCENCE-1, IH-DLV-ROLLBACK-1, IH-PUB-ATOMIC-1, IH-PUB-RECONCILE-1, IH-MAP-TRACE-1, IH-WAKE-ACCOUNTING-1, IH-RECLAIM-EQUIVALENCE-1]
---

# Combined native publication and collection history

Use one VM, one compiled catalog, one meter and one store generation lineage throughout
each history. Report the profile identifier, capacities, input and commit ordinals, seed
size, backend configuration and build revision. Run a warm uninterrupted control and a
cold reopened counterpart with the same guest script, heap and admitted inputs.

## Guest state and operations

1. Retain a Map, a selected guest object key and its object value, a buffer with two
   overlapping views, and a separate weakly held object registered for notification.
   Keep the registry live. Retain a closure capturing a mutable cell and an async function
   awaiting a still-pending Promise that shares that cell. Queue a reaction on its result.
   Check that a pre-settlement publication leaves the job queue empty and the await pending.
2. In A harden one view, write through its alias, read the Map entry and advance the cell.
   Emit the selected bytes. Use an independent expected byte sequence with distinct alias,
   cell and Map values. In B exhaust fuel before quiescence. Confirm that nothing from B
   escaped, A remains staged, and replay reconstructed A exactly once for this attempt.
   Retry B with sufficient fuel. Resolve the retained Promise and record the resumed
   closure's reads and ordered follow-on effects. Check that A's non-idempotent changes
   appear once when published.
3. Lose the successful publication reply on the fault-capable native store. Reopen and
   inspect the authoritative input frontier and complete ordered output. Keep the
   uninterrupted and recovered streams in the same order, including async effects.
   There is no external name, queue or acknowledgment service in this test.
4. Run explicit logical collection after publication and verify a weakly held dead
   target and a strongly reachable selected value. Reopen after collection and invoke
   finalizers as a separate consumer call. Check that collection emitted no callback
   output and that a second notification cannot repeat the first.
5. Compare an otherwise identical SQLite history with physical reclamation exercised.
   Vary only the maintenance calls. Compare whole and raw fuel, first one-short
   refusals, return and throw outcomes, guest alias identity, closure state and the
   ordered output at every publication.

Run through native memory and SQLite using their normal consumer entry points. Record each
phase independently so an unsupported stage is visible alongside demonstrated stages.
Include the selected Map point operation in a cold attachment without collection or full
iteration. Count selected and unrelated bodies through close.

## Scale and scope

Use a small admitted seed first to localize failures. The release-scale Map contains
1,000,000 entries, including distinct objects reached only through unselected entries.
The native M6G1 experimental collection ceiling is 4,096 current indexed rows, 65,536
allocated slots and a 4 MiB chunk arena. Reaching a geometry ceiling is a measured
release gap. Preserve the predecessor and verify a later ordinary delivery can continue.
Do not silently substitute a smaller population, raise the limit without measuring it,
or infer successful collection from a successful point operation.

Report whether the closure and await use the same compartment or a retained child.
Native artifact admission, child-home restoration and actual browser-worker restart also
require their own evidence. A combined control on the currently admitted native profile
can establish interaction behavior before those release requirements are qualified.
The [authorized child consumer vector](native-authorized-child-consumer.md)
tracks qualification through a normal consumer API separately from the fixture driver.

## Shared-child collection baseline

The [native indexed-child integration test](../../../endo/ironhorse-store-sqlite/tests/native_aot_indexed_child.rs)
at `7503a0e38` opened a clean, quiescent, catalog-validated shared-child checkpoint on
MemoryStore and the M6P1 SQLite store.
Its retained child and one-row indexed Map fit the Trial collection geometry.
The native indexed collection call returned `StoreError::MachineNotQuiescent`.
The refusal left the publication metadata, outbox, heap pages, chunk extents, free-list
segments, small-state sections and Map directory and row unchanged.
A fresh attachment still ran an authorized indexed child delivery and emitted `[41, 7]`
from the Map point and the mapped child-home probe.
This baseline locates the current refusal at collection admission.

## Catalog-scoped shared-child collection

Qualify this experiment on MemoryStore and M6P1 SQLite through the native indexed
publication entry points.
Start at a clean, quiescent committed head with the locked-down shared root active, a
retained child, and an immutable child catalog whose digest matches the checkpoint.
Use the existing Trial geometry and collection meter.
Exercise the existing catalog-free collection entry point against that same shared
checkpoint, and the catalog-aware path with a different valid catalog.
Both attempts must refuse before reading indexed row bodies or changing the heap,
collection count, meter, publication frontier or outbox.
Supply the correct catalog on a stale or dirty attachment and require the existing
head and clean-boundary checks to refuse.

Measure a successful collection with sufficient fuel, repeat from the same predecessor
with the exact whole receipt, and attempt it with one whole unit less.
Compare the raw and whole receipts and first refused debit.
On refusal, compare the committed metadata, ordered outbox, heap pages, chunk extents,
ordered free state, small-state sections, and indexed directory and rows to the predecessor.
Reattach and collect with the exact allowance.
Verify that successful collection advances the collection count once, stages no guest
output, and commits at its own ordered input position.

Compare a warm history with a cold reopen of the published collection.
Keep a child closure and suspended await sharing a mutable capture, and distinguish the
child's home and lexical state from the root's using independent expected values.
Verify their home and the pending reaction after reopen, then settle the promise and check
the ordered effects of the resumed continuation and jobs.
Keep the selected Map references and overlapping views reachable throughout.
Make the live buffer follow a dead chunk and check that compaction relocates its backing
while preserving exact byte values and subsequent writes through the aliases.

Keep a weak target dead and its registry live.
Verify the weak target stays cleared across reopen while the registry's callback remains
pending.
Publish a catalog-authorized notification as a later input and check the callback and
its jobs in the committed outbox.
Use a child callback with a distinct home probe to check that the notification runs
under the child schedule.
A notification without a catalog or with a different valid catalog must leave the pending
callback untouched.
A second notification must produce no duplicate record.

Record which gates are exercised in the experiment, including any fixture or backend
limits on observed behavior.
The combined release history and cross-target restart retain their separate qualification
requirements.

### Large shared-child closure and indexed Map

Extend the frozen native closure and indexed Map witness at 1,024 and 1,000,000 entries.
Independently verify the distinct Map objects and marker values in the retained heap.
Select the Large geometry explicitly and publish one catalog-validated collection with
zero output.
Reopen, run the point and closure observation, then repeat it with a second publication.
Require one output record `[2, 2, 0, 7, 1]` from the first observation and one record
`[3, 3, 0, 7, 1]` from the second.
Check the publication and crank ordinals and the collection count at each step.
Count collection reads separately from the subsequent point deliveries.
On each point delivery verify one selected indexed lookup and zero direct filler-object
reads through close.
This witness qualifies collection at these sizes for the retained closure and indexed
Map shape.

### Grouped delivery while the Map remains live

Keep the 1,024- and 1,000,000-entry Maps populated across A, the refusal of B, the funded
retry, publication, explicit collection and the two separate notification inputs.
Verify the number of distinct stored values before and after the group outside the
measured VM path. Retain the selected child closure through both the Map and a guest
alias, and register a separate target with no strong path from a current Map entry.
Check the overlapping views and captured state using independently specified guest bytes.

Run the same A and B once with sufficient fuel as a control. In the retry arm stage A
and exhaust B late enough to exercise rollback of private guest work.
Record the observed debit and the preserved staged frontier and effects.
An independent reader must see the predecessor until the group publishes.
Retry only B. Compare the two-input frontier, output order, A's non-idempotent change,
B's reaction jobs and their successful receipts with the funded control.
Report whether the control held the same live VM or reopened between publications.

Fork an identical SQLite predecessor and terminate the writer immediately before and
after the group commit. Verify the first copy can replay the group and the second can
recover its entire output without reexecuting either input.
After recovery, collect with all entries live, then explicitly notify and notify again.
Compare the selected guest identity, finalizer output and continuation with MemoryStore.
Count work on a cold point separately from the intentional complete trace during collection.
Record any geometry, staged replay or compatibility boundary at the operation that hits it.

For the physical comparison, create at least one genuine retired generation before A
while keeping the complete live population identical across both arms.
Use an admitted initialization and ordinary publications to reach the fork point.
Record preparation inputs, publications, write limits and costs separately from A and B.
Fork a closed checkpoint. Leave its old generation intact in one copy and invoke
bounded store maintenance to exhaustion on the other before running the same group.
Independently verify retired and current row counts. Require the committed input frontier,
guest effects, fuel, finalizer and post-restart observations to agree.
A maintenance call that found no removable rows cannot establish this comparison.

### Physical pruning with a retained child

Publish a delivery that keeps a reference to the selected guest closure, clears a
nonempty indexed Map and puts the saved closure back.
Keep the suspended activation and its pending reaction alive across that publication.
Record the Map owner, the original and new generations and their row counts.
For the scale case, verify the initial population of distinct object values independently.
Report the live entry count at collection separately from the original population.

Start both SQLite runs from copies of that same closed checkpoint.
In the first run leave the retired generation in place.
In the second, detach the VM and call the store's bounded row-pruning operation at the
committed publication head.
Use a small slice to check the physical row delta, then prune to exhaustion and repeat
the call once to check that it returns zero.
Read the database independently and check that each removed row belongs to the retired
generation and that the current rows and live Map directory still match.
Compare the committed head, input position, ordered output and logical inventory before
and after maintenance.
Use an existing store profile capable of publishing the resulting free-slot inventory.
Record each store profile and the receipt geometry used in the comparison.

Reopen both runs and perform the same guest inputs.
Compare collection with exact and one-short fuel, guest dispatches and ordered output.
Check the saved closure's home, its captured state, the suspended continuation and bytes
seen through overlapping views where present in the fixture.
Require collection to run zero callbacks, the later notification to run the eligible
callback once, and a repeated notification to produce no second callback.
Observe the result again after closing and reopening the store.
Independent successful publications allocate their own pairing tokens.
Verify each publication chain against its own predecessor and compare the logical
transition and ordered records across the two runs.
Report separately which comparisons were exercised on the large history.
