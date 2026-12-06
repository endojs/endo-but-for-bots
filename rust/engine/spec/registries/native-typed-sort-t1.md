---
id: native-typed-sort-t1
kind: registry
target: rust
depends: [native-typed-sort-work, native-delivery-accounting, native-delivery]
affects: [IH-ACC-PROFILE-1, IH-ACC-RECEIPT-1, IH-DLV-WORK-1, IH-DLV-ROLLBACK-1, IH-DLV-IDENTITY-1]
---

# T1 native TypedArray sort trial

The consumer selects T1 using `Program::compile_typed_sort`.
Give this ordinary M3 catalog a distinct identity binding its name, schedule
definition and ordinary build inputs at admission, publication and reconstruction.
Use the T1 schedule for the two default numeric TypedArray sort methods during
delivery and private replay.
Existing catalogs retain their schedules.

## Guest observations

An omitted or explicitly undefined comparator selects this path.
Preserve each method's validation order and the existing path for callable
comparators, including callback order, coercion, exceptions and resize effects.
Capture the validated view length.
For `sort`, collect from and write back to the receiver, then return it.
For `toSorted`, allocate the same intrinsic type and length using the existing
constructor, collect directly from the source and write to the fresh target.
Preserve all surrounding bytes and the entire `toSorted` source.
Read and write only bounded ranges within the selected views.
Preserve ordering for all twelve supported element kinds, including exact signed
and unsigned 64-bit integers, negative zero before positive zero, and NaNs last.
Use a stable insertion traversal with equality stopping a shift.
Preserve the legacy writeback of positive quiet NaNs at each float width,
including a singleton, and preserve the bits of every other element.

## Work schedule

The experimental unit is 16,384 raw units, the existing built-in work price.
Use checked delivery arithmetic and settle charges before the described work.
Use one fallibly reserved vector of eight-byte primitive records for all kinds.
Count its requested bytes against the active chunk ceiling as outstanding sort
scratch. Release the reservation on every exit.
Keep allocation failure reporting consistent with the ordinary delivery interface.

1. Settle a charge for `n` elements before scratch admission and collection.
   On simultaneous fuel and scratch refusal, report fuel first.
   Read source elements in ascending index order.
2. For each index from 1, save the element and compare it with each predecessor
   in turn, working backwards. Charge one unit before each comparison.
   When it is strictly smaller, charge one unit before shifting the predecessor
   right by one position. Charge one unit before the final placement for each
   outer iteration, including placement back at the original index.
3. Settle a charge for `n` elements before writing back in ascending order.
   In both linear phases perform a zero-debit delivery check before each
   subsequent block of at most 1,024 elements. Keep the initial checks for
   `n = 0`. A fuel refusal may return before the interruption poll.

The helper price in steps is twice the length plus actual comparisons, shifts
and final placements. The rest of the delivery retains its own accounting,
including invocation and `toSorted` target construction.
Ascending distinct inputs of length 0, 1, 8 and 16 cost 0, 2, 30 and 62 steps.
Descending inputs of those lengths cost 0, 2, 79 and 287 steps.
The bound concerns priced logical actions between checks.
Allocation time, page faults and target initialization require separate measurements.

## Acceptance

Check whole and raw receipts, exact-budget acceptance, one-short rollback and
the first refused charge at phase and loop boundaries.
Measure actual polling and work sites, scratch capacity, release after failure,
byte results and alias identity. Exercise offsets, all element kinds, supported
view modes, both comparator forms and callable controls.
Require private replay to reproduce receipt and outputs on MemoryStore and SQLite.
Refuse cross-catalog restore. Measure observer-free funded ordered and reversed
inputs at multiple lengths, and a tight-budget reversed input.
Report outstanding coverage and retain the earlier baseline evidence.
