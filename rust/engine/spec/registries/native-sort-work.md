---
id: native-sort-work
kind: registry
target: rust
depends: [native-delivery-accounting, native-delivery]
affects: [IH-ACC-RECEIPT-1, IH-DLV-WORK-1]
---

# Measure default native sort work in a delivery

On the M3 consensus native delivery profile, `interp/natives/array.rs` prepays
a built-in step per index before collection.
The stable merge has no corresponding per-comparison check or charge for moving its slots.
Default comparison calls `interp/coerce.rs` for the left operand and then the right.
For an existing String, including one returned by a coercion hook, that path
decodes the entire UTF-16BE payload into a temporary vector before comparing the two vectors.
A long common prefix also makes the native lexicographic comparison scan more code units.
Existing coercion and conversion charges can contribute to the receipt independently.

## Sort-only probe

Use a strict, verified seed entry to build a dense ordinary array and publish it.
Take each sort-only measurement from an independent copy of the seeded state.
Use a separate entry for each method, with the same entry bytes across lengths
for that method, and call the method once with the comparator omitted.
Use a fixed-size observation of the sorted result and receiver, outside the native
work measurement, with no guest string construction or content scan in that delivery.
Use the same entry to measure total delivery fuel and take the difference of raw meter
samples at native entry and exit to isolate the sort.
Use the active delivery debit, since the lifetime index advances only on successful return.
A previous settled check may precede the current debit.
Keep the seed receipt out of both measurements.
For the first diagnostic, pair a black-box seeded and reopened run with a separate
instrumented build of the same entries.
Compare complete receipts and check that the seed and readback deliveries contribute
nothing to the isolated counters.
Keep observation code outside normal builds.

Use two preexisting strings `p.repeat(L - 1) + "a"` and `p.repeat(L - 1) + "b"`,
where `p` is a single code unit.
Fill the array with alternating references to the strings ending in `b` and `a`,
starting with `b` at index zero.
Hold the count, representation, pattern, suffix ordering and dispatch path fixed
while sweeping `L` through 1, 64 and 4,096.
Run the sweep at counts 64 and 256.
Require identical merge comparison counts and operand-rank traces across lengths
within each count and method.
For the current merge, expect 272 comparisons at count 64 and 1,472 at count 256.
The first pass makes one comparison per adjacent pair.
Each later pass consumes both runs' lower keys and the left run's upper keys
before copying the right run's remaining upper keys.
Record comparisons, UTF-16 units decoded and a logical comparison volume derived
from the operand trace.
For these equal-length strings, each lexicographic comparison reaches the last unit,
so with `C` comparisons the expected comparison volume is `C * L` unit pairs
and the current decoder processes `2 * C * L` units.
Keep these counters independent of meter charges.
Counters should describe semantic units and avoid reliance on the width of host
comparison instructions.
A timing series may corroborate the counters but has no pass threshold.

The baseline signature is a flat raw sort debit across lengths at each count and
method while the two work volumes grow.
Report any difference by charging site and check that the same path ran before
attributing it to length.
Require `sort` to return and update its receiver and `toSorted` to return a new
array while preserving its receiver.
Check the complete ordering outside the measured entry.

## Observable controls

- For each method, use tagged objects whose `Symbol.toPrimitive` getters and hooks
  log the operand and hint and return preexisting strings.
  Pin the trace against the merge operand order for the fixture.
  Check left-before-right with the string hint, repeated coercion of the same object
  across comparisons, and stability for distinct objects with equal keys.
  Include a hook whose return depends on earlier calls so an eager or cached
  conversion changes an observable result.
  Include an ordinary fallback with `toString` returning an object followed by
  `valueOf` returning a string.
- Throw a sentinel from the first left hook, then in a separate arm from the right.
  In a caught delivery require the exact abrupt completion and the trace prefix,
  with the right operand untouched in the left-throw arm and no sort writeback.
  Use hooks that only append to the trace, so receiver mutation cannot mask writeback.
  Also run an uncaught arm and check the receipt through the throwing prefix.
- In the separately seeded object fixture, run a supplied comparator that uses the operands' fixed
  numeric ranks, matching the order and comparison count of the default arm with
  fixed keys across the length sweep.
  Require an empty default-coercion trace.
  Report comparator invocation and result coercion as their own workload and receipt.
  Separately return an object with an observable numeric coercion, including a
  throwing variant, and require the comparator result's number hint.
  A comparator arm must bypass the default String path.
  Add explicit undefined operands and require them to sort last without invoking
  either the comparator or default coercion for those pairs.

## Candidate debit and interruption

Use a distinct experimental schedule identity for any added charges or changed
checkpoints and retain the original M3 receipt as the legacy control.
A candidate can reuse the built-in step of 16,384 raw units for a merge comparison
dispatch and a slot move, since each is a bounded operation in the current merge.
Count both the initial scratch copy and moves on all merge paths, including tails.
The existing length charge covers index collection.
Admit the merge scratch before allocation and check its copy prepaid or in bounded blocks.
Keep existing guest hook and conversion costs.

For the current default String path, one built-in step per decoded code unit
would cover reading and producing that unit.
Obtain each operand's length from its String metadata after its coercion has
succeeded and before allocating and decoding its vector.
A logical chunk debit for a nonempty temporary of `n` code units would be
`16 + 8 * ceil(2 * n / 8)` raw units if temporary allocation is included.
For comparison, one built-in step per unit pair of the shorter input is a
precharge based on a constant-time upper bound.
It pays for the full potential scan even for an early mismatch.
A chunked alternative could charge blocks before inspecting them, with a
profile-defined maximum block size and an oracle fixed to that rule.
A design that compares directly from existing storage needs its own debit and
checkpoint definition.
Settle charges with checked arithmetic and check before each expensive reservation
or scan, keeping the largest admitted unchecked block explicit in the trial definition.
Keep a left-side refusal ahead of right coercion, and a right-side failure ahead
of the comparison scan.
Any inputs with unbounded conversion work before String metadata is available
need their own bounded or charged conversion path.

With the full-length precharge, equal-size strings and no temporary chunk debit,
the length-dependent increase between two arms of the same count is
`49,152 * C * (L2 - L1)` raw units.
If including the chunk debit, also expect twice `C` times the per-operand chunk
debit difference.
Use literal weights and independent counters for the oracle.
Check the funded sort-only delivery and repeat at its exact whole budget and
one whole unit below.
Require the full attempted raw and floored whole work at the first failing settled
check with zero remaining fuel, and rollback of the delivery.
Choose a long arm and a second budget one whole unit below a recorded internal
checkpoint, with the preceding check still affordable, to prove refusal before
the corresponding native work.
At the checkpoint's exact whole cost that check must pass.
Repeat from a warmed interpreter with nonzero lifetime debit and the same logical
seed, requiring the same receipt and refusal point.

Make the packet sensitive to dropping either decode or comparison charges,
moving the check past the work, charging default scans on the comparator path,
and reordering or hoisting guest coercion.
Verify each change independently against the targeted observations.
If a candidate uses the precharge bound, also use short common prefixes of the
same lengths to show that it charges by the bound while observed comparison
volume falls.

This packet isolates dense primitive String comparisons and checks representative
coercion boundaries.
It leaves production pricing, bounds for other conversions and generic indexed
collection and writeback, and host cancellation latency open.
Deterministic logical work and a wall-clock bound require separate evidence.
