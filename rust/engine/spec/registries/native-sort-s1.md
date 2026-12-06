---
id: native-sort-s1
kind: registry
target: rust
depends: [native-sort-work, native-delivery-accounting, native-delivery]
affects: [IH-ACC-PROFILE-1, IH-ACC-RECEIPT-1, IH-DLV-WORK-1, IH-DLV-ROLLBACK-1, IH-DLV-IDENTITY-1]
---

# S1 native delivery sort trial

## Profile and scope

The trusted host opts in when creating the catalog with `Program::compile_sort`.
S1 uses the ordinary M3 delivery path, strict Script, consensus Math, the same
endowments and journal semantics, and a distinct schedule identity.
Bind the S1 name and this schedule definition to the program identity used for
admission, publication and recovery.
Run S1 for authorized deliveries and their replays under that catalog.
Reject a profile mismatch before guest execution or durable mutation, including
catalogs with identical scripts, limits, and base weight digests.
Ordinary `Program::compile`, indexed catalogs and non-delivery execution use
their existing behavior and prices.

S1 adds charges and checkpoints to the shared merge and default String
comparison in `Array.prototype.sort` and `Array.prototype.toSorted`.
The original invocation, index prepayment, collection, coercion and writeback
charges still apply.
Generic property operations and existing conversions outside the added work,
including BigInt rendering and custom comparator result conversion, retain
their baseline paths.
S1 bounds the work specified below between native polls.
The existing paths and host operations such as allocation and backing-store
faults need separate evidence for an end-to-end cancellation latency bound.

## Order and charges

The charge unit is exactly 16,384 raw units.
Settle each precharge against the active delivery counter before performing its
work.
Use the existing 16.16 floor rule and checked arithmetic with the existing
delivery overflow receipt.
The same debit includes no separate temporary-chunk allocation charge.

1. Preserve comparator validation, receiver coercion, length lookup and
   creation of the `toSorted` result before any indexed reads.
   Keep the existing array-like cap and length prepayment.
   Admit capacity for the collected slot vector after the length check and
   prepayment, then collect in ascending index order.
   `sort` uses presence tests before reads and skips absent indices.
   `toSorted` reads through holes.
2. With fewer than two collected values, skip the merge altogether.
   Otherwise prepay one move per collected slot in a single settled check
   before admitting or allocating the initial merge scratch and copying the
   collected values into it.
   Run the existing bottom-up stable merge with widths 1, 2, 4, and so on.
   Visit adjacent runs in order with the left run's current value as the first
   operand and choose it on equality.
3. Prepay and check one step for each comparison dispatch before testing for
   `undefined` or entering either comparison path.
   `undefined` sorts after defined values and compares equal to itself.
   Such a dispatch calls neither a supplied comparator nor default coercion.
   A supplied comparator receives the two operands and `undefined` as its
   receiver.
   Coerce its result using the existing number hint and ordering rules.
   Neither a custom nor an undefined dispatch pays default decode or pair
   charges.
4. On the default path, complete the left operand's conversion before
   beginning the right operand's conversion, on every comparison.
   Use the existing `ToPrimitive` with string hint, including observable
   getters, hooks, and the ordinary `toString` then `valueOf` fallback.
   Preserve all abrupt completions.
   For a String primitive, including a hook result, get its length from the
   UTF-16BE payload header.
   In a single settled check prepay one step per code unit before reserving
   its temporary and reading its payload.
   Decode the entire String into UTF-16 code units, preserving lone
   surrogates and embedded NULs.
   An empty String pays zero and still takes the decode check.
   Other primitive renderings use their existing path and debit.
   In particular, formatting ASCII numeric output does not count as decoding
   a stored String.
5. With both vectors available, prepay and check one step per pair through the
   shorter length, including a zero charge for an empty common range.
   Scan lexicographically by unsigned UTF-16 code unit, stopping at the first
   unequal pair, and compare lengths if the common range is equal.
   Early mismatch does not refund the prepaid bound.
   Release operand scratch after the comparison.
6. Prepay and check one move before each destination slot write, including
   both tails and unpaired runs.
   Swapping the buffers at the end of a pass incurs no slot moves.
   Write back only after every pass completes, using the existing ascending
   set and trailing delete operations for `sort`, or creation of indexed
   data properties in the new array for `toSorted`.

## Scratch and operational interruption

The S1 scratch limit is the active chunk ceiling, 256 MiB for the S1 catalog.
The resource is outstanding S1 sort scratch bytes across the delivery and
synchronous reentry.
Account for requested capacity at 24 bytes per collected or merge slot and
two bytes per decoded String code unit.
Both slot vectors contribute whenever live.
Charge each reservation until its buffer is released.
Release the buffer that lacks the sorted values when the merge finishes and
keep the surviving buffer charged through writeback.
Keep the left decode charged through right coercion and comparison.
Release every reservation on abrupt completion, host halt and normal exit.
The counter is delivery-local and starts at zero on every input.
It measures S1 scratch independently of the existing heap footprint ledger and
does not depend on allocator capacity rounding, free chunk reuse or cache state.

Use checked, constant-time scratch admission after the associated fuel check
and before fallible allocation.
Refuse excess as the Heap quota at the active chunk ceiling.
If fuel and scratch would both fail, report fuel first.
Physical allocation failure remains operational.
The existing per-request scratch helper can invoke a free-list scan and cannot
substitute for cumulative S1 admission.
An admitted reservation uses uninitialized capacity and does not require an
extra pass to initialize or copy the whole buffer.

Between polls, copy at most 1,024 initial scratch slots, decode at most 1,024
String units, or examine at most 1,024 comparison pairs.
Use bounded payload ranges rather than obtaining a full-payload view for a
decode block.
Poll at zero debit before each subsequent block, using delivery control.
The full precharge is already settled before the first block and there is no
further logical debit for polls, even when cancellation cuts the work short.
Merge dispatches and individual destination moves have their own checks.
Allocation, allocator behavior and physical storage remain outside these
logical per-block limits.

## Independent vectors

Let `n` be the number of collected slots and `C` the number of merge
comparisons derived from independent operand traces.
For `n >= 2`, the move count is `n * (1 + ceil(log2(n)))`, counting one
initial copy and one destination write per slot per pass.
Let `D` count the lengths of the String vectors decoded, and `P` sum the
minimum of the two lengths on each completed default coercion.
The fully funded raw increment over M3 is `16384 * (C + moves + D + P)`.
Use complete raw receipts as well as the sort-only entry/exit samples.
Use independently seeded copies with the same bytes and observation code.
The following increments apply to either method with ample scratch.

| Collected input | Dispatches | Moves | Decoded units | Prepaid pairs | Extra raw |
| --- | ---: | ---: | ---: | ---: | ---: |
| Empty or singleton | 0 | 0 | 0 | 0 | 0 |
| `["b", "a"]` | 1 | 4 | 2 | 1 | 131,072 |
| `["", "bbb"]` | 1 | 4 | 3 | 0 | 131,072 |
| `["b", "a", "b"]` | 3 | 9 | 6 | 3 | 344,064 |
| Two defined values with a custom comparator | 1 | 4 | 0 | 0 | 81,920 |
| One or both values undefined in a two-value sort | 1 | 4 | 0 | 0 | 81,920 |

For the alternating equal-length String sweep in [native sort work](native-sort-work.md),
derive 272 dispatches and 448 moves at count 64, and 1,472 dispatches and
2,304 moves at count 256.
The following raw increments cover lengths 1, 64 and 4,096.

| Count | Length 1 | Length 64 | Length 4,096 |
| ---: | ---: | ---: | ---: |
| 64 | 25,165,824 | 867,434,496 | 54,772,629,504 |
| 256 | 134,217,728 | 4,692,377,600 | 296,414,609,408 |

Vary equal-length inputs from a last-unit mismatch to a first-unit mismatch.
Require the same precharge and fewer inspected pairs.
Use differing lengths, empty strings, embedded NULs and lone surrogates to
distinguish code-unit length and order from Unicode scalar order.
Repeat the coercion and comparator controls in [native sort work](native-sort-work.md).
Verify the exact left and right abrupt traces, stability and receiver behavior.
A caught first-left throw for two collected slots pays three added steps for
the two initial copies and one dispatch, and reaches neither decoding nor a
destination move.
A corresponding right throw after a successful left String decode adds the left
length to that three-step prefix.
Apply the same prefix rules to uncaught guest throws.

## Refusal and rollback

From the same committed seed, measure a funded delivery, rerun at its exact
whole budget and rerun one whole below.
The one-short run reports its first failing check with full attempted raw and
floored whole work and zero remaining fuel.
Separately select checkpoints for the initial scratch copy, comparison dispatch,
left decode, right decode, pair scan, and merge slot write.
Use long inputs or a preparatory raw phase to ensure the chosen checkpoint
crosses a whole-unit boundary while its predecessor remains affordable.
For a target with whole cost `W`, verify that budget `W-1` refuses before the
target work and budget `W` passes that check.
The exact checkpoint budget need not fund later work.
Internal counters or hooks must show that a left refusal precedes any right
coercion and a right refusal precedes any pair scan.
At a dispatch refusal, neither comparator invocation nor default coercion
starts.
At initial-copy refusal, scratch reservation and copy have yet to start.

Seed a durable receiver and trace, stage a marker and mutate state before
sort, and verify that refusal discards the delivery's trace, mutations and
staged records, preserving the published frontier and pending output.
Repeat with a nested sort to exercise cumulative admission across the outer
left decode, and drive simultaneous fuel and scratch exhaustion to verify
fuel precedence.
Test the limit itself and a request one element over the available scratch,
and use a post-failure retry to verify that occupancy is released.
Drive cancellation after the first block with a host-only test hook and
verify rollback and the block bound.
Repeat a pinned fuel refusal and its exact check budget on a warm interpreter
with nonzero lifetime work and after reopen.
The same logical input must reach the same first failing check and receipt.

Make the packet sensitive to removing either decode or pair charging, moving
a check after its work, charging default work on custom or undefined paths,
dropping tail or initial-copy moves, and hoisting or caching coercion.
Verify that the legacy catalog retains its established receipts.
