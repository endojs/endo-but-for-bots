# Browser checkpoint and transfer registry

This registry refines
[BROWSER-EXECUTE-1, BROWSER-STORE-1 and BROWSER-PARITY-1](../nodes/browser.md) for a
developer prototype in a real browser.
Other embeddings may satisfy those requirements with their own storage and transport.
Use the [checkpoint-store operations and result vocabulary](checkpoint-store.md),
the [output retention contract](../decisions/output-retention.md), and the
[exclusive ownership contract](../decisions/store-authority.md).

## Developer prototype configuration

Run safe Rust compiled to WebAssembly with SQLite disabled.
The host adapter opens an IndexedDB database in a dedicated test origin and browser profile.
Reuse the origin and profile across cold runs and report the browser version and configuration.
Keep the database beyond the lifetime of either the page or the Wasm instance.
Use origin-local assets already supplied by the harness for offline execution.
Record the results of ordinary reopen and process termination separately.
The prototype assumes working storage and control of the origin and profile.
A strict durability hint is evidence of the request made to the browser.
Process termination tests establish recovery for the tested browser and failure window.
OS crash, power loss, storage eviction, and profile deletion need separate evidence.

The host takes storage requests and returns typed outcomes and copied record bytes.
Only the trusted consumer can open, publish, reconcile, transfer or read committed output.
Storage callbacks, timers, browser globals, database handles, and the authority to look up raw
heap identities stay outside the guest compartment.
The Wasm boundary validates request correlation and byte framing.
An admitted engine operation awaiting storage retains its exact execution position, overlay,
budget and job queue position.
Resume it once with the corresponding response.
A duplicate or obsolete response cannot resume execution or authorize new work.
Host event-loop tasks, elapsed time and adapter byte counters create no guest jobs or fuel debits.
Guest awaits use only the engine's language queue and explicit consumer deliveries.
An implementation may choose how to suspend the host operation across a browser callback.
The current synchronous Rust store interface needs an integration that meets this requirement.

## Point storage and publication

The prototype can use these IndexedDB record groups.

| Record group | Key and access |
| --- | --- |
| Current head | Vat key. Open reads this one record and checks its format. |
| Current points | Vat, point space and canonical byte key. Read, put and delete by exact key. |
| Checkpoint history | Vat and revision. Retain committed head metadata and previous revision for each retained history entry. |
| Retained batches | Vat and publishing revision, with records in ordinal order or keyed by ordinal. Retire only on an authorized disposition. |

For a point or batch read, compare the requested revision with the current head and read the
requested keys in the same readonly transaction.
An old view may return `stale`.
History metadata supports recovery and audit without requiring access to the old heap versions.
The revision marker remains unique for the lineage, including after transfer.
Staging uses a private delta and staged outputs, with enough undo information to restore the
active delivery's entry state while keeping earlier sealed deliveries.
Reads consult that delta first and use the expected revision for committed point misses.
A memory-resident private delta is adequate for this prototype.
Its size depends on the staged work.
Closing or killing its writer before publication discards it.

Profile 50 supports a size query on an ordinary committed point and can read a
single byte at a specified offset to validate its tag or encoded length.
Each query observes the same expected head as the final bounded read.
The VM can therefore assess the deterministic charge before requesting the full value.
An ordinary debit refusal leaves the point unread and the delivery can roll back.
A probe or validation error invalidates the store group.
Earlier profiles retain their existing Code length query.
The [IndexedDB adapter test](../../browser/indexed-store.test.mjs) checks the size
and a single byte of a 1 MiB record and exercises stale reads and invalid offsets.

On the consumer's publish request at quiescence, use one readwrite transaction with strict
durability requested and all required record groups in scope.
Compare the expected head inside that transaction.
Apply only the sealed point delta, insert the new batch and history record, apply authorized
retirements, and install the new head including frontier and consumer metadata.
Stage the transaction's database requests while it is active.
The transaction covers publication only and can run independently of the Wasm operation's
asynchronous point reads.
Individual request success leaves publication pending.
Release committed output after transaction completion or authoritative reconciliation.
A definitive abort, including one after some put requests succeeded, exposes the old state.
Loss of acknowledgement after a submitted commit yields an indeterminate result until the
original transaction can no longer publish and a fresh authoritative read proves its outcome.
If the head is inaccessible or the original attempt remains live, block retry and dispatch.
Record the durability option and the completion or abort event in the harness evidence.
These transaction rules use the pinned
[Indexed Database API 3.0 Working Draft of 13 August 2025](https://www.w3.org/TR/2025/WD-IndexedDB-3-20250813/).

## Explicit logical checkpoint transfer

Transfer is a separate trusted consumer operation at a committed quiescent boundary.
The consumer closes or discards any private group, reconciles any submitted publication, records
which dispatch obligations remain with the lineage, and freezes the source driver.
Capture a coherent view of one authoritative head.
The transfer includes:

- Lineage, head revision, format and execution compatibility metadata, frontier, consumer
  metadata, retained revision metadata and publication identity information.
- All authoritative logical point records, including roots, allocation state, heap and
  execution records, retained verified artifact bytes or their authorized content-addressed
  dependencies, and admission state.
- Retained batches with original revision, ordinals, operation tags and payload bytes,
  together with the consumer information governing dispositions and further dispatch.

Use canonical logical fields with exact integer and byte representations.
The transport is owned by the harness or embedding and carries data rather than host callbacks,
live storage handles, Wasm memory images or source compilation state.
Any enrollment of host capabilities and input suffixes remains an explicit consumer action.
Import into a fresh inactive destination and validate the transfer framing, compatibility,
unique and consistent record keys, artifact integrity and authority to resume the lineage.
Preserve canonical point values and validate records on use under the applicable registry.
Report malformed or incompatible data through store or artifact failure.
Install the complete imported state before making the destination head authoritative.
Interrupted import leaves the destination unavailable for execution and dispatch until a complete
import is proven.
Use the original head revision and frontier so the destination skips covered inputs.
Retained batch IDs continue to identify the same obligations.
Enable the destination only after the source has relinquished execution and dispatch authority.
A copy used for conformance runs in isolation with simulated dispatch.

Explicit transfer may enumerate and stream the logical dataset.
Opening an existing database, querying a batch, running or resuming a delivery, and publishing
a small delta use point access and bounded bookkeeping.
These ordinary operations cannot implement wake by doing an export followed by import.

## Conformance vectors

| Requirements | Fixture | Pass conditions |
| --- | --- | --- |
| BROWSER-EXECUTE-1 | Launch in the configured browser with SQLite disabled and run an admitted artifact. Probe for browser, storage and clock authority outside explicit endowments. | Match the admitted native compartment observations. The trusted adapter alone receives storage responses and commit information. |
| BROWSER-STORE-1 | Run the golden transaction and retry fixture, snapshot reads and failure/reconciliation vectors in the checkpoint-store registry using real IndexedDB. Use a second connection to inspect committed state during staging. Publish again without retiring the first nonempty batch, close the page, and reopen from fresh Wasm. | Preserve the sealed prefix on delivery discard. If an older snapshot changed, reads give its old values or `stale`. Fresh open sees the exact durable head, frontier, consumer data and retained batch IDs and bytes. Stale expected head loses. An undisposed older batch remains readable after newer publication, including after reopen. |
| BROWSER-STORE-1 | Gate publication in separate runs before submission, inside the transaction while abortable after a point put succeeds, and after transaction completion with reply suppressed. Terminate the writer before submission and after the suppressed reply and reopen the persistent profile. Attempt reconciliation while a gated publication can still finish. | Before submission and after known abort recover the old head and batch set. After complete recover the new head and exact batch, skip its inputs and retain its original IDs. While the transaction might still commit, the old head cannot authorize retry or dispatch. If testing termination during the transaction itself, accept either complete checkpoint. |
| BROWSER-STORE-1, BROWSER-PARITY-1 | Publish a pending await. In the next input, settle it and queue a sibling reaction. Gate a cold point response during restoration of the queued continuation. Compare immediate and delayed responses, and run with one credit less than the successful control requires. Precede the settlement with a sealed quiescent input in the same group. Retry settlement with the full control budget. | No guest work overtakes the pending operation. Compare ordered syscall tags and payload bytes, frontier, fuel accounting and exact rollback. Exhaustion preserves the earlier sealed delivery and original continuation, releases no attempted output, and the successful retry produces the same batch as the successful control using the same revision. |
| BROWSER-PARITY-1 | Use the [async restart fixture](script-async.md) with a retained resolver, captured cell, receiver, partial expression and overlapping byte views. Run with uninterrupted native control, browser-to-browser reopen, native-to-browser import and browser-to-native import. For each cold run seed and publish in one instance, close it, then provide another instance with the committed store and the settlement input. | Match the guest probes for identity, indexed writes and aliasing, result Promise settlement, ordered syscalls, consumed fuel and final frontier. Reopen and Resume compile zero sources. Recover an undisposed pre-transfer batch by its exact original IDs. Reject incompatible metadata or an incomplete import before dispatch or execution. |
| BROWSER-STORE-1 | Cold-open two stores containing the same awaited continuation and either 1,024 or 1,000,000 unrelated fixed-size heap records. Settle the await and publish the same small delta. Start the trace before open and include deferred work until all wake-triggered tasks finish. | The fixture's selected logical record requests and puts/deletes are identical across sizes under the same execution path. No data bytes from the unrelated records are returned or examined by Wasm or walked, copied or decoded by adapter code. Detect full enumeration, monolithic storage, and a loop of individual reads as negative controls. |

Report point keys, operation and phase, returned bytes, adapter copies and decoded records,
and distinguish enumeration from exact-key requests.
Count repeated and deferred accesses.
Attach canonical logical output and fuel to each run.
The browser API trace describes application-visible storage operations and transfer volume.
It provides no browser engine page-visit count.
Apply the [vat wake trace rules](../nodes/vat-wake.md) at the observable layers and report
the coverage boundary explicitly.
