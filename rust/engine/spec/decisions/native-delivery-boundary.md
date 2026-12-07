---
id: native-delivery-boundary
kind: decision
status: decided
affects: [IH-DLV-ORDER-1, IH-DLV-QUIESCENCE-1, IH-DLV-STAGE-1, IH-DLV-ROLLBACK-1, IH-DLV-EFFECT-1, IH-PUB-ATOMIC-1, IH-PUB-RECONCILE-1, IH-PUB-OUTBOX-1]
sources: [ecmascript, ironhorse-baseline]
---

# One consumer controls the publication boundary

## Decision

Keep the existing evaluation and worker APIs.
The native delivery API accepts one ordered input at a time.
A guest throw ends the current guest computation with its language-defined consequences.
The VM still drains runnable Promise jobs.
A quiet machine may hold unresolved awaits and undelivered effects.
Only the consumer requests publication, schedules a later reply or asks to run finalizers.

An input that exhausts its budget loses its own provisional changes.
Earlier successful inputs remain staged in a live group.
The consumer can publish that prefix, abort the group or retry the failed input with a
larger budget if recovery capacity permits.
A crash can lose all unpublished work.
The authoritative publication binds the heap, complete frontier, output and consumer data.
It provides the evidence needed to reconcile missing acknowledgements.
External dispatch, retry and disposition remain with the consumer.

## Alternatives

Publishing after each input remains a valid consumer strategy.
Forcing that cadence would exclude grouped publication.
Rewinding the whole live group on exhaustion makes an earlier success disappear.
Calling the outside world before publication leaves no way to withdraw a failed input's
effects.
Implementations may use private replay, undo or private store versions if they meet the
same visible behavior and declare their resource bounds.
