---
id: native-combined-discovery-trial
kind: registry
target: rust
depends: [native-combined-source-work, native-sort-s1, native-typed-sort-t1]
affects: [IH-ARR-SOURCE-1, IH-ACC-PROFILE-1, IH-ACC-RECEIPT-1, IH-DLV-WORK-1, IH-DLV-ROLLBACK-1]
---

# Combined native discovery trial

The experimental ordinary M3 catalog selects S1, T1 and D1 together for native delivery and
private replay.
The catalog identity binds the base schedule and the three definitions.
Reuse the S1 and T1 phases, work prices and scratch accounting.
Publication and replay use the same selector.
The default and individual S1 and T1 catalogs keep their existing selectors.

D1 prices three direct walks and the retained capture representation.
One work unit is 16,384 raw.
Settle a unit before each listed owner, slot, candidate, binary search probe and final
insertion write.
Prepay moves as specified below.
Each settlement checks whole fuel (the raw counter shifted right by 16), then interruption.
Zero-debit checks still settle any preexisting debit and observe interruption.

## Selecting a source

Preserve the type and arguments-object gates before iterator readiness, followed by the
well-known iterator name lookup.
When `next` is interned, check that method on the Array iterator prototype chain first.
A failed `next` check skips the Array's iterator method check.
For each attempted method search, settle one unit on entry to each non-null owner, before
checking for a Proxy or loading its chain.
Settle one unit for each raw named slot visited, including the matching slot.
Use the first matching ID, including internal slots, and require the native data method
identity.
A miss so far continues at the prototype.
Use the authoritative slot chain independently of the named-property cache.

After a successful iterator check, a fully compact Array qualifies immediately.
Otherwise settle one unit for its receiver owner and every raw named slot in chain order.
Classify the raw slot after settlement, retaining the internal-flag filter and canonical
index test.
In-range compact entries mask named entries at the receiver.
An unmasked own accessor fails eligibility.
Full own coverage ends eligibility at the receiver.
Otherwise settle one unit before each prototype owner, including the exotic-owner gates,
then one unit for each raw named slot there.
When an in-range prototype accessor is found, examine each nearer owner in order.
Settle a unit before each nearer owner, then test compact Array storage, ordinary indexed
storage, and the exact-ID authoritative named lookup in that order.
That last lookup settles one unit per raw named slot, including a hit and internal slots.
A nearer hit masks the accessor.
A reachable accessor selects the ordinary iterator path.
No capture scratch is needed during eligibility.

Negative eligibility results use the preexisting object path.
Ordinary Get can invoke an accessor that returns the intrinsic, and can observe any length
or receiver changes resulting from the accessor.
When IteratorToList forwards an internal Array to the copy constructor, enter D1 capture
after backing admission without checking the original guard again.
TypedArray numeric sources retain their numeric copy path and array-like sources retain
the existing Get/coerce/store path.

## Backing admission, capture and copy

Keep the source length read, byte-length cap, constructor debit and buffer admission in
their existing order.
If the cap or buffer admission refuses, capture never starts.
After admission capture all source values before the first destination conversion.
An empty source visits no capture owner.
Otherwise settle one unit for the receiver owner and one for each receiver compact item,
in ascending index order.
Then, if an index remains absent, visit the receiver's named chain.
On each later non-null owner settle one unit, followed by its raw named slots, then its
in-range compact Array entries, then in-range ordinary indexed entries.
Preserve each store's ascending index order.
Charge every raw named slot before filtering and every visited compact or indexed entry,
even if shadowed.
Once an owner has been entered, complete its visit before testing for full coverage.
First value wins.
Project the retained value at capture time using the existing source-specific projection.

Maintain one sorted vector of `(u32, Slot)` only for present values.
Search an interval `[lo, hi)` with `mid = lo + (hi - lo) / 2`, after charging a probe.
An equal key ends the search and retains its earlier value.
A lower key narrows the upper end to `mid`, and a higher key advances the lower end to
`mid + 1`.
An empty interval gives the insertion point.
No capacity is allocated for an empty vector.
On a miss with no requested capacity left, grow the requested capacity from zero to one
or double it.
Prepay one unit per live entry to move, including a zero-debit admission check for the
first allocation.
Reserve the new vector fallibly, then copy the old entries in ascending blocks of at most
1,024 with a zero-debit check before each block.
Drop the old buffer before releasing its charged capacity.
If insertion has a nonempty suffix, prepay one unit per suffix entry, then shift that
suffix back to front in blocks of at most 1,024 with a zero-debit check before each block.
Settle one unit before writing the inserted entry.
This trial permits quadratic total shift work with paid, interruptible moves.

Capture scratch uses 32 bytes per entry of requested capacity.
Both old and new capacity count during growth against the same outstanding scratch
counter as S1 and T1, with the existing active chunk ceiling and independent of the
chunk arena's live usage.
Settle fuel and interruption before scratch admission.
Use checked size and accounting arithmetic.
A ceiling refusal reports heap exhaustion.
An allocator refusal reports host allocation failure.
An isolated test can hold the ceiling at 64 bytes for a first allocation of 32 bytes
followed by a growth that needs 96 live bytes, or fund exactly 96 to admit both buffers.

The increasing destination loop consumes the sorted capture with a forward cursor.
Missing indices use `undefined`.
Before each D1 Array destination conversion, check without adding a debit.
Keep existing conversion, store and element debits.
Hold captured values and scratch through guest coercion and nested S1, T1 and D1 calls.
Drop the buffers and restore the entry scratch mark on success, guest exception, host
halt and recoverable unwind.
Finite fuel and resource refusal use ordinary delivery rollback. Failed deliveries
publish no state or effects.

## Independent checks

The mixed control stages two sorts and one length-two Array copy, with one measured entry
and layouts varied in the seed.
Its added S1 and T1 debit is 2,736,128 raw over ordinary execution.
Use the adjacent oracle inputs to predict D1 as a count and an increment to that subtotal.
The oracle compares same-topology layouts without estimating the intrinsic tail from the
candidate's observations.
For an unresolved hole, each added irrelevant name costs one iterator method slot, one
eligibility slot and one capture slot.
For a fully compact source it costs only the iterator method slot.
The intermediate prototype adds one visited owner in each active walk.
The effect is `01 01 01 01 02 02 02 02 00 01 02 03 04 05 06 07 07 00` at tag 7.

Use the whole-fuel limit `R >> 16` for a checkpoint with predicted settled raw `R`.
One whole unit below that limit must refuse at the first checkpoint entering that whole
unit, which may precede the chosen checkpoint.
Compare attempted raw and prior settled raw at the actual crossing.
Inject interruption during a growth or shift copy and verify scratch release.
Compare funded and refused publication and replay with MemoryStore, resident SQLite
and reopened SQLite.
Include duplicates and shifts, a shadowed and reachable accessor, and a backing refusal.
Test nested coercion and sorting with aggregate scratch held in both directions.

## Qualification boundary

D1 retains existing iterator readiness and lazy well-known symbol materialization.
The pending intrinsic installer uses a fixed boot coordinate to look up the live
abstract TypedArray constructor.
It can still scan restored name and binding histories and property chains, including
beneath its fixed spelling probes and global rosters.
The ordinary IteratorToList path and the internals of side-table lookups also retain their
existing accounting.
The trial must identify these paths separately in evidence.
A fully qualified guard still needs interruption points and deterministic prices for
the readiness installer on every admitted image.
Physical lookup probes, allocator activity and reconstruction reserve are separate
measurements from D1 work and outstanding temporary capacity.
