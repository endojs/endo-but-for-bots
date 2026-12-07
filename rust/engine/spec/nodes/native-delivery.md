---
id: native-delivery
kind: behaviour
target: rust
prefix: IH-DLV
depends: [native-delivery-accounting]
---

# Stage a quiescent native delivery

## Contract

One trusted consumer exclusively drives a native IronHorse delivery machine and owns its ordered
external inputs.
A delivery starts with one admitted input and drains its runnable JavaScript jobs.
Quiescence requires a completed delivery, no active guest execution and no runnable jobs.
Neither an empty queue during a call nor an empty stack between jobs permits publication.
Unresolved promises, sleeping continuations and staged outputs can coexist with quiescence.
A group is a private, contiguous prefix of quiescent deliveries following a committed frontier.
The consumer chooses when to publish or abort the group.

## Requirements

- **IH-DLV-ORDER-1** — The consumer serializes operations on the machine.
  Execute an admitted input and its synchronous nested calls against one provisional state,
  then run runnable jobs in FIFO order, including jobs enqueued during the drain.
  Each job runs through its own ECMAScript completion unless the delivery aborts.
  A synchronous call, including one across admitted compartments, retains the callee's
  home environment and authority and shares the caller's delivery and budget.
  The consumer supplies any external reply as a separate ordered input with the authority
  to apply it.
- **IH-DLV-QUIESCENCE-1** — A guest throw completes the current job under ECMAScript semantics.
  Continue draining runnable jobs, including jobs that can observe writes made before the throw.
  Preserve unresolved promises and sleeping continuations at quiescence.
  Ordinary input delivery leaves finalizer eligibility pending and does not invoke finalizers.
  In a profile admitting logical GC and cleanup, logical GC is a separate ordered operation
  that completes discovery and stages clearing and eligibility without guest dispatch.
  A separate consumer-requested cleanup input runs eligible callbacks and drains resulting jobs.
  Each successful logical GC or cleanup delivery consumes its own position, including a logical
  GC with no clearing.
  Physical reclamation consumes no input position and dispatches no callbacks.
- **IH-DLV-STAGE-1** — A quiescent delivery stages its heap and execution changes, one input
  position and its ordered outputs, even when a job completes with an uncaught guest throw.
  Staging leaves the committed tuple untouched.
  The adapter supplies finite defaults that the consumer can configure before staging.
  Group limits bound input count, retained journal bytes and outbox bytes.
  A replay implementation also bounds recovery work.
  Reserve sufficient capacity to restore the existing prefix before accepting another input.
  A replay implementation accounts for cumulative work across repeated failures and
  retains its own private reconstruction data until the group is resolved.
  Require cumulative recovery work already spent plus a conservative restoration bound
  to fit before the first guest step of the next input.
  Count all reconstruction attempts and validation, including failed attempts.
  Do not use net guest fuel as a bound on unmetered recovery work.
  Check the extended prefix before staging a success.
  If that check fails, refuse the tentative extension and restore the old prefix using
  its reserved capacity.
  An accepted prefix remains publishable or abortable even when further inputs are refused.
  An operation that would exceed these limits cannot extend the group.
  At a limit the consumer resolves the group by publication or abort before admitting more work.
- **IH-DLV-ROLLBACK-1** — Fuel exhaustion or a deterministic logical quota failure during
  execution aborts the current delivery outside guest exception handling.
  Restore the complete pre-delivery state and staged position, and discard all jobs, changes and
  outbound calls added by the failed delivery.
  If A was staged and B fails, A and its outputs remain staged exactly once while the group is
  live.
  The consumer may resubmit B with a fresh, larger allowance at the same input position.
  The engine does not autonomously retry B.
  An implementation that privately reconstructs A must reproduce A's state, receipt and outputs
  under its original budget without emitting or duplicating external effects.
  Rebuild from the group's original expected head, checking identities, every receipt
  and output against the staged originals before exposing the restored prefix.
  An unavailable or displaced base invalidates reconstruction.
  Never rebase staged work silently.
  Report pre-execution admission or resource refusal, execution resource exhaustion, host
  cancellation, host timeout, engine failure and storage failure distinctly from work exhaustion
  and guest completion.
  A rejected input before execution leaves the live prefix intact.
  Aborting for fuel or quota bypasses both guest catch and finally blocks.
  An operational failure during execution or reconstruction, including a private replay
  mismatch, invalidates the unpublished group.
  Resume from the authoritative head and report the failure.
  If a publication may have reached the store, resolve its outcome before continuing.
- **IH-DLV-EFFECT-1** — An admitted effect endowment has a fixed unsigned 32-bit operation tag.
  It accepts exactly one genuine Uint8Array with an attached, non-shared buffer and an
  in-bounds current range, including a valid empty range.
  Proxies and out-of-bounds views fail validation.
  It copies the exact current view bytes into an immutable staged record, in execution order, and
  returns `undefined`.
  An invalid call raises a guest TypeError and adds no record.
  The endowment invokes no guest accessors or conversions, and subsequent guest writes leave the
  record bytes intact.
  Guest returns and throws add no records.
  Until publication the consumer receives delivery status and copied accounting data only.
  Never export a speculative guest reference or invoke guest code to render a diagnostic.
  Reject arbitrary externally effectful host endowments before the first guest step.
  Guest execution performs no external I/O or host callbacks capable of retaining speculative
  references or producing external effects.
  Only durable publication makes staged records available for consumer dispatch.
- **IH-DLV-WORK-1** — Use one deterministic logical-work allowance across the admitted input,
  synchronous calls, effects and the full job drain.
  Enforce the receipt boundary defined by [delivery accounting](native-delivery-accounting.md)
  before staging success, independently of periodic VM checks.
  For an otherwise successful input, require exact-budget success and, for a positive
  receipt, rollback at one whole credit below it.
  Measure any private recovery work separately from the guest input's receipt.
- **IH-DLV-IDENTITY-1** — Fix the admitted artifact, entry and execution context and the meter
  identity before a delivery begins.
  With the same pre-delivery logical state, profile, admitted input and budget, replay must
  produce the same state and guest observations, input position, receipt and ordered output
  payloads.
  Cache residency and host I/O timing cannot determine these observations.
  Treat unsupported or inconsistent identity as an admission failure before any observable
  change.

## Vectors

The [delivery vectors](../registries/native-delivery-vectors.md) define the expected observations.
The [review inventory](../registries/native-delivery-review.md) records inherited evidence and gaps.

## Decisions

- [Native delivery boundary](../decisions/native-delivery-boundary.md)
- [Native delivery meter](../decisions/native-delivery-meter.md)
- [Retained-code qualification](../decisions/retained-code-qualification.md)

## Open questions

The rollback mechanism and numerical group limits require review and evidence.
An internally preverified fixture can support initial delivery checks.
The pending await vector is required here.
Portable admission and combined compartment, closure and suspended-state restart remain M5 work.
Callback selection and callback-throw behavior belong to the later cleanup profile.
