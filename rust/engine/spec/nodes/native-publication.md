---
id: native-publication
kind: behaviour
target: rust
prefix: IH-PUB
depends: [native-delivery-accounting, native-delivery]
---

# Publish and recover a staged native group

## Contract

One authoritative durable head identifies the complete published state for the machine.
The trusted consumer explicitly publishes a quiescent staged group against its expected head.
The consumer owns input resubmission, external dispatch, acknowledgement and output disposition.
The consumer's recoverable input source retains the original ordered inputs until covered
by the committed frontier.
Bind that frontier to the corresponding source identities or cursor in consumer transaction
data or an equivalent recoverable mapping.
IronHorse stores consumer transaction data as bounded opaque bytes. Persistent consumer
object handles and their transport belong to the embedding and messaging boundaries.
The [consumer boundary decision](../decisions/native-pin-recovery.md) records that split.

## Requirements

- **IH-PUB-ATOMIC-1** — A consumer-requested compare-and-publish may proceed only when the
  staged prefix is complete and no delivery or runnable job remains.
  Publish in one atomic transition the heap and execution state, the
  [admitted profile](native-delivery-accounting.md), consumed input frontier, ordered
  outbox, publication identity and consumer transaction data.
  Private writes may occur before quiescence if no reader can observe them as published
  and a failed input or group can discard them.
  Advance the frontier by the number of staged inputs, counting each position once
  even for inputs with no effects.
  A stale expected head cannot replace a newer one.
  Closing or dropping a live group without a publication request never publishes it.
  An explicit group abort or known publication failure drops the group's provisional state and
  queued outbound calls and exposes none of its changes.
  An independent reader or fresh-process reopen sees one complete old or new durable tuple.
- **IH-PUB-RECONCILE-1** — Identify each submitted publication with a stable marker bound to
  its attempted transition.
  Use a fresh identity for a new attempt after confirmed failure.
  Timeout, cancellation or an error after submission can hide a successful write.
  Until reconciled, permit no new publication or disposition against that history.
  If the result is ambiguous, block further execution and dispatch of the attempted batch until
  the original attempt has settled or can no longer publish and the outcome is established from
  authoritative durable state.
  A matching durable publication confirms commitment.
  After process loss the authoritative store must identify the last committed transition.
  A submitted attempt identifier alone is insufficient to confirm a commit.
  A marker reused for a different transition cannot confirm it.
  Preserve the last authoritative publication proof across process death even for zero
  outputs, independently of whether output records remain pending.
  The exclusive owner may advance the head only after resolving its outstanding attempt.
  A later resolved publication may supersede that proof.
  Keep the originating publication identity with each still-pending batch.
  No lookup of arbitrary retired attempts is required.
  An unchanged expected head confirms nonpublication once the original attempt cannot commit.
  Confirm that fact by a completed rollback, recovery of a terminated writer's transaction
  or an equivalent store guarantee.
  A timeout followed by a read of the old head is insufficient.
  A different head alone proves neither inclusion nor exclusion.
  Require proof of exclusion to report a conflict after an ambiguous result.
  An unavailable or inconclusive read keeps the operation unresolved.
  After commitment the consumer resumes at the durable frontier and skips its covered inputs.
  After confirmed nonpublication the consumer can resubmit unpublished inputs from the durable
  frontier.
  Reconciliation uses the authoritative tuple and consumer data, without an engine retry or
  receipt retention database.
- **IH-PUB-OUTBOX-1** — Release outputs only from a confirmed committed tuple in delivery and
  emission order.
  Each committed output has a durable occurrence identity that is distinct from other
  occurrences in that history and stable across reopen and retransmission.
  The consumer can recover still-undisposed batches after a later publication, in their original
  order with their original payloads and identities.
  After a lost send acknowledgement the consumer can retransmit with the same occurrence ID.
  The consumer controls retention and disposition through its durable transaction data and
  drives all external dispatch.
  A durable disposition or transfer of responsibility may retire a batch without deleting
  other pending batches, rewinding the frontier or permitting identity reuse.
  Serialize that update with publication using the expected head or an equivalent check.
  Recovery observes the old or complete new disposition even with no new guest input.
  The bound on private staging does not bound pending committed batches.
  The consumer controls committed backlog policy and may defer admitting more inputs.
  Storage pressure never authorizes silent deletion of an undisposed batch.
  Output bytes and occurrence identifiers convey no guest heap references.

## Vectors

The [delivery vectors](../registries/native-delivery-vectors.md) cover interrupted publication,
reconciliation and ordered recovery.
The [review inventory](../registries/native-delivery-review.md) records inherited evidence and gaps.

## Decisions

- [Native delivery boundary](../decisions/native-delivery-boundary.md)
- [Retained-code qualification](../decisions/retained-code-qualification.md)

## Open questions

The store compatibility tuple, representation of publication and occurrence identities, and
adapter-to-consumer transaction interface require review before production format assignment.
