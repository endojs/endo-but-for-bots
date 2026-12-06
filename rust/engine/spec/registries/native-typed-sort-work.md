---
id: native-typed-sort-work
kind: registry
target: rust
depends: [native-delivery-accounting, native-delivery]
affects: [IH-ACC-RECEIPT-1, IH-DLV-WORK-1, IH-DLV-STAGE-1]
---

# Measure default TypedArray sort work and replay

The legacy M3 TypedArray helper in `interp/natives/buffer.rs` calls
`reserve_work_scratch` in `interp/admission.rs` to admit scratch and prepay by length.
The default numeric insertion loop can compare and shift more slots as input order
changes, with no debit, metering checkpoint, interruption poll or guest dispatch
in the loop itself.
Record the scratch admission and precharge separately from the loop and writeback.
The ordinary Array S1 trial covers a different path.

## Method boundaries

`sort` sorts in place and returns the receiver.
`toSorted` returns a fresh TypedArray of the same intrinsic element type and leaves
the receiver intact.
The specification creates the target and sorts a list read from the source.
IronHorse creates the target, copies the source buffer range, then runs the shared
helper on the copy.
Treat target allocation and the buffer copy as separate work when measuring
`toSorted`. [ECMAScript sort][sort] [ECMAScript toSorted][toSorted]

## Isolated work

Use independent copies of a published seed with fixed-length `Uint32Array` values
and ordinary backing buffers.
At each length use the same verified entry for ascending and descending distinct
values, holding artifact, element type, allocator geometry and output limits fixed
within each method.
Use lengths 0, 1, 8 and 16.
Call one method once with the comparator omitted.
Capture method identity and result in a constant-size observation and verify the
entire source and result in a separate readback.
Check numeric order with values that differ from string order.
Require receiver identity for `sort` and a distinct result and buffer of the same
intrinsic type for `toSorted`.
Require the original descending order to survive `toSorted`.

Use test-only observers outside normal builds to count collection reads, default
comparisons, shifts, final scratch placements, writeback elements, `toSorted` copy
bytes, checkpoints and actual interruption polls.
Bracket the shared insertion loop separately from precharge and writeback.
Observe interruption polls at the poll implementation, and record checkpoints
separately because a checkpoint may skip polling.
Reset observers per operation and verify that seed and readback activity is excluded.
Record raw debit, gross debit, whole receipt and dispatches independently of those
counts, using native-boundary deltas for costs attributed to a method.
Run the same semantic cases without observers and compare the delivery receipts.

For lengths 0 and 1 require zero insertion comparisons, shifts and placements.
At length 8 require ascending counts of 7 comparisons and 0 shifts, and descending
counts of 28 comparisons and 28 shifts.
At length 16 require 15 and 0 for ascending, and 120 and 120 for descending.
Both orders place one scratch value per outer iteration, collect and write back one
element per input element, and have zero checkpoints and polls inside the loop.
For `toSorted` independently expect four copied bytes per input element from the
source-to-target buffer copy.
At fixed length expect the default loop debit and dispatch deltas to be zero in both
orders.
Attribute any differences elsewhere to specific charging sites.
Use an adjacent precharge observation and a separate direct poll control to
establish that a zero count is observable.
Use an explicit comparator once with a callback counter as a dispatch control and
require its comparisons to leave the default comparison counter at zero.

## Group restoration

On MemoryStore and the resident SQLite route, stage one small successful sort
delivery A from the published seed and use the existing cheap failed-delivery
test fixture for B.
Use input 1 for setup, input 2 for A and input 3 for B.
Measure original A and replay A independently, tagging observations by execution
phase.
Require exactly one replay for the first B failure, the same method work counts,
and identical receipt, outcome and ordered staged outputs for A.
Verify that the committed frontier and durable outputs stay at the seed through
the B failure, then check publication and reopen expose A exactly once.
In an independent arm abort after B and reopen at the seed with no A output.
Run both method arms with independent seeds.

Reuse the `recovery_capacity` scenarios in `rust/endo/tests/ironhorse_delivery.rs`
to test the configured logical limits separately.
Derive reserve expectations from recorded gross work and dispatches, plus the
declared arena, journal, relink and output terms.
Check exact-cap and one-short extension, including refusal of a tentative extension
with a staged prefix and restoration of that prefix.
On repeated recoverable failures check cumulative spend and attempts, then prove
that spent plus the next restore reservation refuses the next input before any
guest dispatch and leaves the accepted prefix resolvable.
Record entry into reconstruction independently of reservation bookkeeping.
Use a bounded validation-failure control to check the failed attempt is included.

Report primitive work by kind, along with the maximum observed comparisons and shifts
between polls and the logical reserve and spend.
The reservation debit establishes the accounting arithmetic.
To establish a conservative recovery bound, a work model must cover the measured
native loop as well as all replay attempts, validation, store and output work in
defined units.
These diagnostics identify the unpolled region and test replay behavior and budget
arithmetic.
A validated work conversion and a host latency bound remain open.

[sort]:
  https://tc39.es/ecma262/multipage/indexed-collections.html#sec-%typedarray%.prototype.sort
[toSorted]:
  https://tc39.es/ecma262/multipage/indexed-collections.html#sec-%typedarray%.prototype.tosorted
