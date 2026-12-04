---
id: turn
kind: behaviour
depends: [aot, heap, meter, realm]
---

# Executing a persistent delivery

## Contract

One trusted consumer exclusively drives the vat. The consumer supplies inputs in an explicit
order and decides when to publish a checkpoint.

- An **input** or **message** is one consumer-supplied delivery, including a notification that
  completes a previously pending request. Inputs carry the values and authority needed for
  delivery.
- A **job** is one runnable JavaScript execution unit, including a promise reaction or an
  async continuation.
- A **JS turn** runs one job from an empty execution stack through its return or abrupt
  completion. Synchronous nested calls remain part of that job.
- A **delivery**, or **crank**, is one consumer scheduler step that starts with an input and
  drains all runnable jobs, including jobs enqueued during the drain, in the specified order.
  The consumer may stage it alongside earlier quiescent deliveries awaiting publication.
- A **logical GC delivery** is an ordered, replayable input with an empty payload in an admitting
  [FinalizationRegistry profile](finalization-registry.md).
  It runs to completion without guest dispatch and atomically installs clearing and cleanup
  eligibility from the coherent input view.
- A **cleanup delivery** is a separate ordered, replayable input that runs guest finalizers
  selected from the current eligible index without fresh discovery.
  The trusted consumer owns the external input queues and schedules each delivery explicitly.
  A quiet vat stays asleep until the consumer schedules a delivery.
  [Physical reclamation](heap-reclamation.md) runs privately and creates no inputs.
- **Quiescence** means the current delivery has ended and the VM has no executing or runnable
  job. Unresolved promises awaiting future inputs and staged outbound work are compatible with
  quiescence.

ECMAScript specifies run-to-completion for [Jobs](https://262.ecma-international.org/16.0/#sec-jobs).
The object-capability terms *turn* and *crank* distinguish reaching an empty stack from
draining the runnable job queue.
[Turn and crank terminology](https://github.com/Agoric/agoric-sdk/discussions/9651)

A retained callable executes in its persisted home compartment. The delivery target determines
admission and cannot rehome the callable. Cross-compartment calls and evaluations join the active
delivery.

Delivery progress uses the [metering contract's](meter.md) `FuelAccounting` record.

```ts
export type DeliveryProgress =
  | { readonly kind: 'quiescent'; readonly fuel: FuelAccounting }
  | { readonly kind: 'fuel-exhausted'; readonly fuel: FuelAccounting }
  | { readonly kind: 'resource-exhausted'; readonly resource: string; readonly fuel: FuelAccounting }
  | { readonly kind: 'rejected' | 'cancelled' | 'host-timeout' | 'engine-failure' };
```

The trusted consumer may be notified that execution is quiescent and a batch is ready for
publication. The notification conveys execution status and fuel accounting.
The result of publication is the ordered series of explicit outbound syscall records.
A guest return or throw has only its ECMAScript meaning inside the VM.
It creates no syscall record. Operational host diagnostics belong to the control interface.
Publication outcomes follow the [store contract](store.md).

## First syscall primitive

The consumer can explicitly endow a compartment with a native function whose operation tag
is fixed by that endowment. The tag is an unsigned 32-bit integer assigned by the consumer.
Calling the function with exactly one attached, non-shared Uint8Array copies the bytes
in the view's current range. The copy preserves the exact byte order, including empty
payloads, and invokes no guest accessors or conversions. Invalid argument shape or backing
storage raises guest TypeError without appending a record.

A successful call stages the operation tag and an immutable copy of the supplied bytes and
returns `undefined` synchronously. Later writes to the view or its buffer cannot change
the staged record. Meter the copy and bound its size under the selected fuel and quota
schedule. Payload interpretation belongs to the consumer. Payload bytes grant no
authority to resolve raw heap identities. The endowment does not invoke external code
during the call. A consumer reply, if any, is a separate ordered input supplied later.
This primitive defines no application protocol.

## Requirements

- **TURN-ORDER-1** — Run the message and its jobs in the specified language and queue order.
  A synchronous cross-compartment call uses the same provisional state and budget.
  The consumer starts the next message only after the current delivery reaches quiescence.
- **TURN-QUIESCENCE-1** — Continue draining runnable jobs after an uncaught JavaScript
  exception ends a job. Its thrown value stays within the language completion semantics.
  Preserve pending continuations when no jobs are runnable.
  Fuel or other deterministic resource exhaustion terminates the delivery outside guest
  exception handling. Restore its pre-delivery state and discard its provisional jobs and
  outputs. Earlier quiescent deliveries remain staged in the live checkpoint group.
  The consumer can retry the same input from that state with a fresh, larger fuel budget
  after fuel exhaustion. The input frontier cannot advance past the failed input.
  Operational cancellation, timeout and storage failures are distinct.
- **TURN-PUBLISH-1** — Publish only when requested by the consumer at a supported safe point.
  A normal return or a thrown exception leaves publication under consumer control.
  The consumer may stage several complete quiescent deliveries before one publication.
  It may seal or publish logical GC and cleanup deliveries separately.
  Publish the staged state, input frontier, ordered syscall series and consumer transaction data
  together.
  Abort or known publication failure discards the unpublished group, including all its
  provisional effects. Recovery uses the last durable checkpoint.
  Cancellation or timeout that obscures a submitted publication requires reconciliation.
- **TURN-DELIVERY-1** — Use the consumer's ordered inputs and authority. A checkpoint advances
  its input frontier by the complete consumed prefix of the staged inputs.
  A successful logical GC delivery consumes one position, including a pass with no clearing.
  A successful cleanup delivery consumes its own position.
  The consumer makes unpublished inputs available after recovery and resumes from the
  committed frontier. Unpublished inputs can execute again. The consumer skips inputs covered
  by the durable frontier.
- **TURN-EFFECT-1** — Stage each supported syscall or outbound intent in execution order.
  Any results available within execution must come from deterministic engine primitives or
  explicit consumer inputs. Guest execution cannot synchronously perform external I/O or call
  host code that retains speculative references or performs irreversible effects.
  Record syscall arguments in a durable representation. Later guest writes cannot change a
  staged record. Release the group's complete ordered syscall series only after durable
  publication.
- **TURN-REPLAY-1** — Fix the initial logical checkpoint, profile, artifacts, inputs, budgets and
  consumer checkpoint decisions. Replaying the sequence yields the same job outcomes, identity
  and key order, consumed fuel, ordered logical output and state changes.
  Infrastructure failure ends the comparison at the last known committed checkpoint.

## Vectors

| Requirement | Input | Expected observation |
| --- | --- | --- |
| TURN-ORDER-1 | A calls B, which calls back into A and schedules two reactions. | The callback sees A's provisional writes. Reactions run in queue order before the consumer starts the next message. |
| TURN-QUIESCENCE-1 | A handler schedules one runnable reaction and awaits an unresolved external dependency. A runnable job throws while another remains queued. | The later job still runs. The pending await permits quiescence, and a future input can resume it. |
| TURN-PUBLISH-1 | Stage two quiescent messages. The first writes a counter and the second writes again before throwing. Abort, then repeat and publish. | The aborted group leaves the prior counter, frontier and outputs intact. Publication of the retried group installs both writes. The throw adds no outbound record. |
| TURN-DELIVERY-1 / TURN-PUBLISH-1 | Submit logical GC for an unreachable registered target and publish it before supplying cleanup. Reopen and supply cleanup as a separate input. | The first input consumes one frontier position and publishes clearing and eligibility without callback effects. The cleanup input consumes its own position and publishes its callback effects under the ordinary output contract. |
| TURN-DELIVERY-1 | Lose the response after publishing a group. Reopen and supply its suffix of pending inputs from the durable frontier. | None of the published inputs executes again. The recoverable batch has its original IDs and ordering. |
| TURN-EFFECT-1 | Stage two distinct syscalls during a delivery, abort, then repeat and publish. Advance the head without recording a disposition for the batch and reopen. Offer an arbitrary synchronous host callback. | The aborted syscalls cannot escape. The older retained batch recovers both published records in their original order with stable IDs and payloads. The callback is rejected before guest execution. |
| TURN-QUIESCENCE-1 | Stage a quiescent delivery, then exhaust fuel in a promise reaction of the next delivery after it writes state and stages a syscall. Retry that input with a larger budget. | Earlier staged effects remain. The failed delivery's state, jobs and syscall are discarded. The retry starts at that delivery's original state. |
| TURN-REPLAY-1 | Replay the same input and checkpoint history with warm caches and with reopen between checkpoints. Supply insufficient fuel to the last delivery. | The preceding logical checkpoints and batches agree. The last delivery exhausts fuel at the same debit and preserves the earlier quiescent deliveries. |

- **TURN-EFFECT-1** — Endow `emit` with tag 7. Call `emit(new Uint8Array([16, 32, 48]).subarray(1))`.
  Observe `undefined` inside guest code. Mutate the underlying buffer and return a guest
  object. On publication recover one record with tag 7 and payload hex `2030`.
  The mutation and returned object convey no additional outbound record.
  Invalid inputs append no record. A reply delivered later executes as a new input.

## Decisions

- [Commit boundary](../decisions/commit-boundary.md)
- [Output retention](../decisions/output-retention.md)

## Open questions

- Which byte and record limits apply to the staged syscall series in each conformance tier?
