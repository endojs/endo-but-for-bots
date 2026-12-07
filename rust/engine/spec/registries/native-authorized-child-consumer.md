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

## Current evidence

The [live-Map fixture](../../targets/native/evidence/m7/live-staged-recovery.md) exercises
authorized child execution and paired publication through the public engine and store interfaces.
The fixture reconstructs A, assembles the publication request and observes the committed batch.
Through Endo's [delivery adapter](../../../endo/src/ironhorse_delivery.rs), the
[small native pilot](../../targets/native/evidence/m7/authorized-consumer.md) now runs
A, refuses B on fuel, reconstructs A, retries B and reconciles publication.
It also runs collection and a later finalizer input through the same child catalog.
The [populated fulfillment witness](../../targets/native/evidence/m7/authorized-consumer-scale.md)
also exercises both backends at 1,024 and 1,000,000 values with a selected guest object key.
The two-entry pilot also exercises rejection of the retained await and FIFO jobs after
a guest TypeError.
Extending those paths to both populations and admitting explicit root throws remain open.
The [physical-pruning witness](../../targets/native/evidence/m7/authorized-consumer-pruning.md)
compares deferred and eager pruning through the public adapter at both populations.
The populated fulfillment results agree through retry, publication, collection and the cold probe.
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

The adapter admits owned, previously authorized Scripts and a verified mapped catalog
through `Program::authorized_child_allocator_collection`.
The indexed machine reuses the existing private journal, replay and publication paths.
The consumer chooses the input order and explicitly requests publication.
After a process exit the local store supplies the authoritative transition and frontier.
The [reader policy](native-iterator-ready-surface.md#qualification) retains a pinned
historical reader when an adapter source change advances the ordinary profile fingerprint.
The release decision still needs the supported opt-in entry point, artifact, meter and
store tuple, the finite default limits and the compatibility policy for existing stores.


## Explicit root throw admission

The small consumer witness exercises an uncaught guest TypeError raised by a call to an
undefined function.
The FIFO jobs observe the write made before the exception, and the publication contains
neither an exception record nor the effect following the failed call.
That witness qualifies the delivery boundary for this admitted input.

The distinct source `throw 93;` compiles as strict Script but current combined artifact
profile 5 refuses its lowered code with `Malformed`.
The same refusal occurs when the literal throw follows the write and FIFO job scheduling.
The verifier recognizes the instruction width and admits a checked synthetic rethrow in
its structured exception pattern.
Its ordinary transfer refuses a general `THROW` instruction.
The interpreter already implements the instruction, so this refusal occurs during artifact
admission, before the adapter stages an input.

The proposed first extension is a separately identified artifact admission profile for a
reachable terminal throw in a trusted strict root with no active handler.
Require one verified value operand, no pending linkage or control-flow joins, and validation
of the complete compiler-emitted epilogue.
Reject corrupted instruction boundaries, forged targets into the terminal sequence, missing
operands, unexpected trailing instructions and mismatched source context or grants.
Root authorization and mapped-child authority remain distinct.

A successor qualification must exercise the literal source through the normal offline compiler,
verifier, trusted root authorization and public consumer.
Compare warm and reopened execution, one-short refusal and replay, the prethrow write,
the FIFO job payloads and the absence of an exception effect.
Retain a pinned reader for existing profile-5 histories and keep the profile-5 literal refusal.
Use fresh histories for the successor and test bidirectional profile mismatch before any writes.
Any broader throw control flow, conversion or new guest charge requires its own qualification.
This proposal enables no producer or runtime flag and claims no historical migration.
