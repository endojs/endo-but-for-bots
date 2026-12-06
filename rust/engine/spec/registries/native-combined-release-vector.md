---
id: native-combined-release-vector
kind: registry
target: rust
depends: [native-code-restart-vectors, native-collection-publication, native-map-reference-publication, native-uint8array-harden-resume, native-physical-reclamation]
affects: [IH-DLV-ROLLBACK-1, IH-PUB-ATOMIC-1, IH-PUB-RECONCILE-1, IH-MAP-TRACE-1, IH-WAKE-ACCOUNTING-1, IH-RECLAIM-EQUIVALENCE-1]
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

## Shared-child collection baseline

The [native indexed-child integration test](../../../endo/ironhorse-store-sqlite/tests/native_aot_indexed_child.rs)
opens a clean, quiescent, catalog-validated shared-child checkpoint on MemoryStore and
the M6P1 SQLite store.
Its retained child and one-row indexed Map fit the Trial collection geometry.
The native indexed collection call currently returns `StoreError::MachineNotQuiescent`.
The refusal leaves the publication metadata, outbox, heap pages, chunk extents, free-list
segments, small-state sections and Map directory and row unchanged.
A fresh attachment still runs an authorized indexed child delivery and emits `[41, 7]`
from the Map point and the mapped child-home probe.
This baseline locates the current refusal at collection admission.
When shared-child collection is admitted, replace the refusal check with a successful
collection, reopen and continuation control that covers the retained async and weak state
in the combined history above.
