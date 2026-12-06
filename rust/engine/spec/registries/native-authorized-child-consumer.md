---
id: native-authorized-child-consumer
kind: registry
target: rust
depends: [native-verified-artifact, native-compartment-restart, native-delivery, native-publication, native-aot-staged-resume, native-combined-release-vector]
affects: [IH-AOT-RESTORE-1, IH-RSM-HOME-1, IH-DLV-STAGE-1, IH-DLV-ROLLBACK-1, IH-DLV-IDENTITY-1, IH-PUB-ATOMIC-1, IH-PUB-RECONCILE-1, IH-PUB-OUTBOX-1]
---

# Authorized child execution through the native consumer

The [delivery boundary decision](../decisions/native-delivery-boundary.md) specifies the
consumer's behavior and allows private replay, undo or private store versions.
An existing public adapter qualifies if it provides those semantics and passes this vector.
The guest engine owns execution, Promise jobs and finalizer eligibility.
The trusted consumer owns ordered inputs, the private group and publication decisions.
External delivery scheduling, dispatch and acknowledgement remain consumer responsibilities.

## Current evidence and gap

The [live-Map fixture](../../targets/native/evidence/m7/live-staged-recovery.md) exercises
authorized child execution and paired publication through the public engine and store interfaces.
The fixture reconstructs A, assembles the publication request and observes the committed batch.
Endo's opt-in [delivery adapter](../../../endo/src/ironhorse_delivery.rs) already stages, replays,
publishes and reconciles ordinary deliveries with finite limits.
Its indexed path executes ordinary entries and calls catalog-free collection and notification.
Running the authorized-child matrix through a normal consumer remains open.
The existing [ordinary delivery control](../../../endo/tests/native_aot_child_delivery.rs)
records the refusal when an ordinary catalog attempts to enter a shared-child history.

## Consumer vector

1. Admit an immutable trusted catalog of verified root entries and exact mapped sources.
   Bind artifact, entry, context, child grant and validation profile to the input identity.
   Bind the catalog, meter, store format and finite consumer limits to the history profile.
   Reopen in a fresh process and confirm the retained closures, child home, lexical cells,
   Promise and suspended frame refer to their original authorized identities.
   Refuse a substituted catalog or artifact, a missing child grant and invalid resume
   metadata before any input advances or observable write occurs.
2. Compare a funded A/B group against a group whose B refuses at one whole unit below
   its funded receipt and then succeeds at the exact allowance.
   A stages a non-idempotent mutation and an effect, and B resumes the child and its jobs.
   After refusal inspect the durable predecessor and the consumer's staged position.
   Retry B alone through the public API.
   When the adapter replays A, require its original allowance and verify its receipt,
   state and ordered bytes before accepting the restored prefix.
   Check that A's mutation and output each appear once at publication.
3. Exercise declared input-count, journal, outbox and cumulative replay limits through
   the same entry points.
   Include repeated B refusals, replay failure and a displaced predecessor.
   Reserve reconstruction work before executing B and account for failed attempts
   separately from guest fuel.
   A deterministic capacity refusal leaves the established prefix publishable or
   abortable. An operational replay failure invalidates the unpublished group.
4. Publish through the production compare-and-publish path with a stable attempt identity.
   Confirm one transition binds heap and execution state, input frontier, ordered output
   and consumer transaction data.
   Exercise a known precommit failure and an uncertain commit reply.
   Reconcile the original attempt through the consumer before accepting another input.
   Reopen after writer exits on both sides of commit and check the authoritative tuple.
   Before commit, replay starts at the old frontier. After commit, recovery skips A and B
   and exposes their complete batch in order with its original occurrence identities.
5. Run the combined vector through that consumer on MemoryStore and SQLite with 1,024
   and 1,000,000 live distinct Map values.
   Include a selected guest object key whose restored identity is tested by guest lookup.
   Include both fulfillment and rejection of the retained await and an uncaught guest
   throw followed by FIFO jobs that see a write made before the throw.
   Check that the throw and its jobs stage together and that the throw adds no effect record.
   Compare funded and exact receipts and the one-short refusal across warm, reopened,
   replayed and physically pruned histories.
   Keep logical collection and notification independently ordered and check the cold
   point reads and repeated notification against the combined vector.

An additive Endo implementation can reuse the existing staging journal, recovery
reserve, publication and reconciliation paths.
A child-capable program would supply verified startup and entry resolution plus
catalog-aware execution, collection and notification to those paths.
An initial SQLite check can commit a small A/B group but lose the return from publication,
then call the adapter's own reconciliation entry point and compare its recovered batch.
After a process exit the local store supplies the authoritative transition and frontier.
The [reader policy](native-iterator-ready-surface.md#qualification) retains a pinned
historical reader when an adapter source change advances the ordinary profile fingerprint.
The release decision still needs the supported opt-in entry point, artifact, meter and
store tuple, the finite default limits and the compatibility policy for existing stores.
