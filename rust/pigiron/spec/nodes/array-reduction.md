---
id: array-reduction
kind: behaviour
target: rust
world: closed
prefix: ARRRED
depends: [array-callback-methods, intrinsic-manifest-v23, reflect-call, object-descriptors, fuel-balance]
sources: [upstream:ecma262-array-reduction, upstream:ecma262-reflect-array-like-length, upstream:ecma262-reflect-to-length]
---

# Native Array reduction

## Contract

Authenticated profile 53 dispatch supplies the [v23 manifest](intrinsic-manifest-v23.md)
identities of Array.prototype.reduce and Array.prototype.reduceRight.
Ordinary Call supplies the receiver and actual arguments and receives a synchronous
completion.
The [profile 53 registry](../registries/script-array-reduction.md) specifies the tuple,
native reference spelling and qualification vectors.

## Requirements

- **ARRRED-ENTRY-1** Apply ToObject using the admitted Array-like receiver domain.
  Get length once with that retained object as receiver, apply ToLength, and then
  validate the callback with IsCallable even at zero length.
  A missing callback is undefined.
  A second actual argument supplies a seed even when it is undefined.
  Ignore all later actual arguments.
  Propagate abrupt completion immediately and perform no later operations.
- **ARRRED-VISIT-1** Visit the captured half-open range [0, length) in ascending
  order for reduce and descending order for reduceRight.
  Use exact integer arithmetic and decimal keys throughout the ToLength domain
  up to 2^53 − 1.
  For each candidate apply fresh HasProperty, including inherited nonenumerable
  indices and terminal integer-indexed misses, then perform a separate Get on a
  hit using the retained object as receiver.
  Holes and present undefined differ.
  Observe mutation of indices, length and prototype through subsequent live
  property operations within the captured range.
  Use point operations without enumerating or prefetching indices.
- **ARRRED-ACCUMULATE-1** Start with the supplied seed or use the first found
  Get value and skip its callback.
  A seedless traversal without a hit throws TypeError.
  For each remaining hit call the callback with undefined as the supplied receiver
  and exactly four arguments in order, the accumulator, the Get value, the Number
  index and the retained object.
  Each normal callback result becomes the next accumulator.
  Return the exact final value without coercion.
  There is no predicate stop, constructor or species lookup, result allocation,
  or native Await.
  Ordinary Call governs bound, arrow, strict and suspendable functions, including
  when they return Promise or iterator accumulators.
- **ARRRED-WORK-1** Reuse inherited Array callback entry, boxing, length Get,
  ToNumber, ToLength and IsCallable costs in order.
  Charge a supplied seed after successful callback validation with the inherited
  retained-value schedule before the first probe, even at zero length.
  Charge one per 64 UTF-16 units rounded up for String and one plus payload bytes
  for BigInt.
  Debit one before forming each candidate key and its initial presence probe,
  including in an implicit-seed search.
  Reuse inherited point probes, metered prototype traversal, Get and ordinary
  four-argument Call costs where each operation is reached.
  There is no extra fixed cost for cursor movement, seed selection, exhausted
  decisions or return.
  Preserve existing costs for each underlying value transfer, independent of
  backing layout, caching, or unrelated heap size.
- **ARRRED-REPLAY-1** Retain bounded invocation-local traversal state across
  nested guest calls, including reentry with a receiver or seed alias.
  Use inherited guest completion and delivery rollback boundaries.
  A caught guest throw leaves ordinary preceding guest effects visible, and a
  failed delivery must preserve earlier accepted deliveries and the replay frontier.
  Save result and callable aliases through existing codecs under the authenticated
  originating profile and manifest, including ordinary, bound and captured
  references.
  Authenticate the full originating tuple before use and transfer publication
  and validate native references at their inherited codec boundaries.
  SQLite validates point references on their first normal read and typed transfer
  validates the entire image before publication.
  Introduce neither a native job nor a persistent cursor.

## Vectors

See the [direction, exact-budget and durability vectors](../registries/script-array-reduction.md).

The [runtime dispatch and traversal](../../src/vm/array_methods.rs) and
[native guest witnesses](../../tests/array_reduction53.rs) cite these requirements.
The [base handoff](../../tests/array_reduction_transfer.rs) and
[consumer handoff](../../tests/consumer_sqlite.rs) supply additional replay witnesses.

The Rust graph target qualifies standalone generated libraries.
Reduction runs in the PigIron VM and uses the integration tests in its native crate.
The v23 manifest's generated leaf and lock cover its static intrinsic contract.
This node has no generated behavior crate or standalone lock.

## Decisions

[Admission through the profile 53 VM](../decisions/array-reduction-admission.md).

## Open questions

The [Array compatibility frontier](../holes/array-compatibility-frontier.md) tracks remaining
generic receiver prerequisites.
The registry records the status of native and browser qualification.
