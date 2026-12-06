# Native delivery and restart

This sequence is proposed for IronHorse after the pause.
The trials pin `017ebfbe424f` and the implementation paths were checked at `372e6adc087e4`.
Rerun the baseline witnesses on the selected starting revision before using their measurements.
Use the [turn](../../pigiron/spec/nodes/turn.md), [store](../../pigiron/spec/nodes/store.md),
[meter](../../pigiron/spec/nodes/meter.md), [heap](../../pigiron/spec/nodes/heap.md), and
[AOT](../../pigiron/spec/nodes/aot.md) requirements to draft the IronHorse contract.
Review differences and assign IronHorse requirement IDs before production edits.
The IDs below identify the reference obligations.
The [grouped rollback trial](../rollback.md) demonstrates a scalar rewind to 7 and replay to 42.
PigIron also demonstrated an ordered outbox `[41, 42]` and retry of B alone.
Record those as distinct baselines in the requirement ledger.

## 1. Introduce explicit native delivery

Start with an opt-in trusted consumer in `rust/endo/src/ironhorse_engine.rs` alongside
`PersistentMachine`.
Use `Interp::run_script_shared`, `run_promise_jobs` and `has_pending_jobs` in
`ironhorse-vm/src/interp.rs` as seams for execution and drain.
Carry one input allowance through the script and all jobs, checking active execution separately
from the queue.
Keep the existing `eval`, `flush`, `collect`, and worker protocol for legacy callers.
The current `ExecutionOutcome` commit classifier treats uncaught throws as a rewind.
For `TURN-ORDER-1` and `TURN-QUIESCENCE-1`, give the consumer path an explicit quiescent
outcome that drains FIFO jobs after a guest throw, including jobs enqueued during the drain.
Only a guest exception ends an individual job through ECMAScript completion.
Meter or quota exhaustion aborts the delivery outside guest exception handling.
Classify timeout, cancellation, engine failure and storage failure separately.
Allow unresolved awaits at quiescence and reject publication with executing or runnable jobs.

Use a preverified script as an internal fixture until section 3 qualifies admission.
Start with an endowment with a fixed operation tag that copies an
attached, non-shared Uint8Array's exact view range into an immutable staged record.
The [consumer vectors](../../pigiron/spec/registries/consumer-message-delivery.md) cover replies as
later trusted inputs and the effect boundary.
Test a subview whose backing bytes change after emission, an invalid view, a throw with queued
jobs, and exhaustion during a nested job.
Observe the exact ordered byte records, queue state, input positions and budget.
Require zero external sends while executing and zero records from guest returns or throws.
For `TURN-PUBLISH-1`, mutate before a guest throw and schedule jobs that observe the write.
Verify the write and ensuing FIFO effects survive publication and disappear on group abort.
Keep `ironhorse_store_worker` cadence and throw regressions as legacy controls.

## 2. Keep the successful prefix and publish it atomically

Run the rollback trial through the new consumer and add real ordered output.
Use private replay first if needed, reopening the durable head and replaying the stable,
already-admitted prefix under the original per-input budgets.
Suppress external effects throughout replay and verify the rebuilt outputs and fuel against the
staged receipts.
Bound staged input count, cumulative replay work and retained journal and outbox bytes using
predeclared consumer limits.
Measure replay executions, fuel, elapsed time and bytes with short and expensive prefixes,
including repeated B failures.
Prove enforcement at each limit and keep replay work outside the guest meter.
At the limit require a consumer decision to publish or abort before accepting more work.
If the agreed recovery bound fails, add delivery-scoped undo or a write overlay at the existing
dirty checkpoint seam and run the same test against it before expanding the scope.

Use `ironhorse-snapshot/src/machine.rs::checkpoint_to_store` and the
`HeapStoreCommit` / `HeapStore::commit_verified` boundary in `ironhorse-snapshot/src/store.rs`.
Extend the memory and `rust/endo/ironhorse-store-sqlite/src/lib.rs` verified commit paths for
the new contract.
In one compare-and-publish transaction, bind heap and execution state, complete input frontier,
ordered outbox and consumer transaction data to the new head.
Known publication failure or explicit abort discards the unpublished group.
For ambiguous completion reconcile a stable publication identifier against durable state before
resubmitting inputs.
Only the consumer dispatches committed output, using durable occurrence identities to support
receiver-side deduplication when acknowledgements are lost.

Use a separate reader and processes killed before commit, after commit before acknowledgement,
and after send before acknowledgement.
Inject a write failure, stale expected head and competing publisher.
Observe exactly the old durable tuple or the complete new tuple with `[41, 42]`.
Retry B in the still-live group and assert A remains staged exactly once.
After precommit loss require replay from the durable frontier.
After lost commit acknowledgement assert committed inputs are skipped.
After lost send acknowledgement require repeated transmission to carry the same occurrence ID.
For `TURN-EFFECT-1`, advance to a later head before acknowledging the first batch.
Reopen and recover both in order, including their original IDs, until consumer disposition.
Leave delivery scheduling and retention after disposition to the consumer.
A competing writer is a fault injection case in this single-owner model.
Include a negative control that splits the outbox write from the heap commit and demonstrate that
the recovery harness detects the mixed tuple.

## 3. Qualify one meter and the code admission boundary

Use IronHorse's `ironhorse-meter` and `ironhorse-vm/src/{meter,interp/metering}.rs` and the Endo
`MeterBounds` path as seams.
Inventory opcode, native, size-dependent, resource and job-drain charges under an explicitly
selected meter version.
Use the [meter contract](../../pigiron/spec/nodes/meter.md) for invariants.
Derive expected costs independently from the selected IronHorse schedule.
Preserve `ironhorse-meter-10` and version any change to observable charges.
Separately capture raw amounts from IronHorse so an unexplained delta stays visible.
For every delivery kind compare exact-budget success and one-short rollback across uninterrupted,
replay, cold and warm restart, memory and SQLite, and permitted maintenance schedules.
Vary I/O latency to check that fuel follows logical work.
Retain `meter_bounds`, `ironhorse_meter_bounds` and `runtime_compile_meter` as legacy regressions.

Reuse `ironhorse-compile` lowering and the VM's bytecode and relinking machinery.
Qualify an explicit portable artifact boundary before expanding opcode coverage.
Start with literal, closure and suspension vectors from [AOT](../../pigiron/spec/nodes/aot.md)
and the [artifact decision](../../pigiron/spec/decisions/aot-artifact.md).
Measure canonical bytes and verifier limits with independent good and bad fixtures.
Restore in a fresh process with the compiler and source unavailable.
Require exact artifact, entry, capture layout and verified resume point before execution.
For source-string evaluation admit only trusted, exact source-and-context mappings with separate
compartment grants.
Reject forged mappings, unknown source, missing grants, incompatible artifacts, invalid jumps,
and malformed capture or resume state before the first observable write.
Preserve existing source compilation for legacy callers.

## 4. Prove restart with compartments, awaits and cleanup

Start with `guest_compartment`, `async_carry`, `promise_carry` and
`relink_suspend_schedules`, then drive the combined case through the native consumer in two
processes.
Persist a guest-created compartment, cross-compartment closures sharing one capture plus a
separate instance, a retained pending Promise and a suspended frame with a handler.
Reopen, deliver fulfillment or rejection, and compare home authority, capture aliasing,
original result Promise, handler order, FIFO jobs, outbox and fuel with an uninterrupted run.
Check that private state with runnable jobs fails publication and an unresolved await remains
asleep until its authorized input.
Test a wrong-compartment grant, wrong artifact and invalid resume cursor independently.
Include the newer await constructor-getter and Promise adoption cases from
`ironhorse-262/tests/await_promise_resolve_constructor.rs` in the cold and warm comparisons.
For proxies crossing the same boundary, preserve the behavior in `proxy_revocation.rs`.
The current VM reconstructs live proxy callability and constructibility from the target on first
use after restore and preserves revoked flags in the slot.
Compare cold and warm outcomes and fuel, and keep derived cache residency out of checkpoint
identity.

Once the collector and reachability work supplies the exact logical GC seam, add two ordered
input variants using [finalization delivery](../../pigiron/spec/decisions/finalization-delivery.md)
and the [cleanup vectors](../../pigiron/spec/nodes/finalization-native69-cleanup.md).
Exact logical GC runs to completion without guest dispatch and stages clearing and eligibility.
Only a separately submitted cleanup input runs callbacks and drains ensuing FIFO jobs.
Use `Interp::notify_finalizations` as a dispatch seam.
At the new entry point, separate that operation from ordinary Promise pumping because the
current pump also triggers flagged finalization automatically.
Verify an ordinary delivery between GC and cleanup leaves eligibility pending and invokes no
callback.
Publish and reopen between them and also stage both in one group.
Verify eligible ordering, unregister after collection, exhaustion during cleanup and lost
acknowledgement with both an await and a pending finalizer.
A GC with no clearing still consumes its own input position.
Private physical reclamation must leave the frontier, fuel outcome and callback ordering invariant.

Before claiming a release, record the chosen artifact, meter and store compatibility tuple.
Prove historical stores and worker adapters retain their existing behavior.
For the new path test unsupported and corrupt tuples independently, with no partial writes.
Require a reviewed compatibility decision and an offline migration or explicit rejection for
each changed format, with interruption and repeat-open witnesses for any migration claimed.
