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
The [populated witness](../../targets/native/evidence/m7/authorized-consumer-scale.md)
exercises both backends at 1,024 and 1,000,000 values with a selected guest object key.
Separate histories cover fulfillment and rejection of the retained await.
The [pager controls](../../targets/native/evidence/m7/public-adapter-pager/README.md)
measure a fresh public-adapter wake from SQLite open through last close at both sizes.
The rejection history includes FIFO jobs that observe a write made before an uncaught
guest TypeError, and private replay of the TypeError input.
The [small explicit-throw witness](../../targets/native/evidence/m7/authorized-consumer.md#explicit-terminal-root-throw)
qualifies the profile-6 trial through the same public adapter on a two-entry Map.
The [physical-pruning witness](../../targets/native/evidence/m7/authorized-consumer-pruning.md)
compares deferred and eager pruning through the public adapter at both populations.
Fulfillment and rejection both agree across the pruned and deferred histories through
retry, publication, collection and the cold probe.
The rejection matrix covers a guest TypeError and the profile-6 terminal throw.
The [populated writer test](../../targets/native/evidence/m7/populated-writer.md) opens the
SQLite checkpoint in a fresh process after exits on either side of commit at both sizes.
A confirmed rollback permits replay and submission with a fresh attempt ID.
A committed group exposes the original proof and ordered batch.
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

The distinct source `throw 93;` compiles as strict Script but combined artifact
profile 5 refuses its lowered code with `Malformed`.
The same refusal occurs when the literal throw follows the write and FIFO job scheduling.
The verifier recognizes the instruction width and admits a checked synthetic rethrow in
its structured exception pattern.
Its ordinary transfer refuses a general `THROW` instruction.
The interpreter already implements the instruction, so this refusal occurs during artifact
admission, before the adapter stages an input.

The [profile-6 trial](native-explicit-root-throw.md) admits a reachable terminal throw
in a trusted strict root with one verified value, no active handler, no pending linkage
or control-flow join, and the compiler's single-`RETURN` trailer.
Its verifier reconstructs metadata from the complete code and refuses invalid boundaries,
forged targets into the terminal sequence, missing operands and unexpected trailers.
Exact root authorization checks the profile-specific source digest, entry and context.
Mapped-child authority still requires a profile-5 catalog and its independent grants.

The offline producer selects the trial explicitly with `--combined-root-throw`.
In the public witness, the same compiler and artifact routines produce the profile-6 root
for the unchanged consumer.
Warm and reopened execution agree on one-short refusal and replay, the prethrow write,
the FIFO job payloads and the absence of an exception record.
Fresh histories for the two artifact selections refuse each other's persisted identities
before writing.
The historical-reader policy retains the matching executable for existing profile-5 histories.
The envelope, VM throw implementation, guest charge schedule and allocator store format
are shared with the existing paths.
The remaining surface includes broader throw control flow, cold physical work and
selection of a supported release tuple and historical compatibility policy.
