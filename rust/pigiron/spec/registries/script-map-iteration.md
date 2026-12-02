---
id: script-map-iteration
kind: registry
depends: [persistent-map, vat-wake, script-iterators, heap-point-records]
affects: [MAP-INDEX-1, MAP-WRITE-1, MAP-ITERATION-1, MAP-STATE-1, INTRINSIC-ID-1, INTRINSIC-SHAPE-1, METER-NATIVE-1, METER-BOUNDARY-1]
---

# Native Map iteration and clear

Use ECMAScript 2025 [Map Objects][map] and [Map Iterator Objects][map-iterator].
This registry refines the persistent Map contract for the native producers, clear and
forEach. Iteration consumers use the [synchronous iterator protocol](script-iterators.md).
The [point record slice](heap-point-records.md) records insertion positions in ordinal order.

## Guest surface

- `keys`, `values` and `entries` check the Map brand and return fresh iterators with the
  corresponding kind. Initial `Map.prototype[Symbol.iterator]` aliases `entries` by
  function identity. The named iterator factories and `clear` have length zero.
- `forEach` has length one. Check the Map brand before checking the callback's
  callability, including on an empty Map. Invoke the callback with the supplied thisArg
  (undefined when omitted) and arguments (value, key, map). Ignore the callback result
  and return undefined on normal exhaustion. A guest throw stops traversal and propagates
  the original thrown value. Its earlier guest effects follow normal completion and
  delivery rules. The method uses internal entry traversal and does not consult the Map's
  iterator or any guest-replaceable Map accessor or method.
- `clear` checks the Map brand, removes all currently live entries and returns undefined.
  Membership and size reflect the deletion immediately, including for entries staged in
  earlier quiescent deliveries of the same group. No guest callback runs.
- Use the ordinary ES2025 method descriptors and the branded Map Iterator prototype.
  That prototype inherits from the shared Iterator prototype and owns `next` (length zero)
  and the `Map Iterator` toStringTag. A borrowed `next` rejects a receiver without the
  Map Iterator brand, including other native iterator kinds. A borrowed Map method
  accepts a branded Map even if it has a different prototype.
- Each successful next produces a fresh ordinary iterator result with own `value` and
  `done` properties in that order. Exhaustion returns value undefined and done true.
  A live undefined key or value is yielded with done false. Entry pairs are fresh
  two-element arrays. Use the iterator execution realm's intrinsics for results and pairs.

## Live order

A fresh iterator starts before the first insertion position. Each active step selects the
first currently live position after the last yielded position, or completes if none exists.
An equivalent cursor can designate the next position to consider.
Use the current transactional view for every step, including staged insertions,
replacements, deletes and clear. No end position is captured at creation or at a yield.

Replacing a value preserves its position and the step observes the current value when it
reaches that position. Deleting an entry hides its position. Reinserting the same key
creates a later position and can revisit a key that was already yielded. Clear hides all
positions live at the time of the call. An unfinished cursor can still see a later insertion,
including after clearing an empty Map or reusing a key from before clear.
An iterator completes only when next finds no live successor. A later insertion never
reopens a completed iterator.

ForEach uses its own traversal position. Select the current key and value before
calling guest code and establish the position to continue from. After the callback
returns, consult current state again. A nested forEach has an independent position.
ForEach leaves no iterator object or resume state after returning or throwing.

## Durability and work

Persist the identity, realm and prototype behavior, ordinary properties, kind and
cursor of a reachable iterator. Store the live Map edge while active and release that edge
at completion. A cursor does not retain the last yielded key or value. Reload aliases
as the same guest identities, including the source Map and any returned object keys or
values reachable elsewhere. Branded iterator state uses the common heap rules. Validate
state and touched records before dependent guest work. Missing or inconsistent required
records fail through the engine or storage channel.

Order resolution can use existing ordinal records. Any equivalent representation,
including compaction or retiring an old order range on clear, must preserve the
relationship of live positions to every active cursor, including those reachable only
through committed state. A point lookup uses the current key index. It does not build
or load the order index, enumerate old clear ranges, or require the Map contents to
become resident. The [cold wake contract](../nodes/vat-wake.md) still applies after
traversal support is enabled.

A next attempt, or a single forEach successor selection, must be incremental. It can
navigate a bounded index path and inspect bounded neighboring metadata. It must
skip arbitrarily long holes or retired ranges without sweeping the historical
ordinals. It must not precompute the remaining sequence, scan the collection on
first step, or read unrelated key or value bodies. Keys iteration needs no value
body. Values and entries can return the selected reference without loading its body.
Returning a key uses the collection's stored canonical key, including positive zero.

An admitting [fuel schedule](../nodes/meter.md) must define debits for creation,
step attempts (including empty or completed next), selected live entries, result and
pair allocation, callback dispatch and any variable-sized key or value processing.
Debit before each corresponding operation, including callback calls. Charge the
logical successor and selected entry work regardless of dense or sparse positions,
cache temperature, compaction, and backend. Empty historical positions, clear ranges,
index pages and physical tombstones do not contribute fuel. Implementations with
physical tombstones still need bounded successor navigation.

Clear must define its charge in terms of logical live work. A size-based schedule
can predebit from the current live size with checked arithmetic, or debit bounded
live-entry units before processing each chunk. Keep the selected exhaustion boundaries
identical across storage backends and optimizations. Clear may stage individual
removals or retire an index range with equivalent observable state. Clearing or
reclaiming an old range must never require decoding its object bodies. Work on
retired ranges belongs under the storage reclamation and host resource contracts.

Storage wait resumes the same step without rerunning guest work, advancing twice or
charging twice. Roll back cursor changes, allocation, Map updates, guest effects and
outbound syscalls on a delivery failure, preserving earlier quiescent deliveries in
the same checkpoint group. Publish concrete charges and any new record encoding
with the compatible execution profile before admission.

## Acceptance vectors

| Probe | Expected observation |
| --- | --- |
| Compare entries with Symbol.iterator by identity. Compare two keys iterators, borrow a Map method onto an ordinary object, and borrow next onto an array iterator. | The alias is identical, independent iterators are fresh, and invalid receivers throw TypeError. The Map Iterator prototype inherits from the shared Iterator prototype. |
| Advance entries once on a Map with entries a, b, c. Replace c, delete b, reinsert a after deleting it, then reinsert b. | The remaining results are c with its replacement value, the new a, then the new b. Each result and pair is fresh. |
| Create an iterator on an empty Map and insert before the first next. Separately advance another iterator through its last live entry, then clear and insert before its next. For a third iterator observe done before inserting. | The first two iterators see the new entry. The third stays done. |
| During the first forEach callback, clear the Map and add a replacement under the current key plus one new key. Do this only once. Override the Map's iterator and get with throwing functions. | The callback sees the original entry followed by the two new entries in insertion order, with exact arguments and receiver. The overrides are unused. forEach returns undefined. |
| Iterate keys over entries for -0 and undefined. Use an object-valued fixture with cold value bodies. | The zero key is positive zero and undefined is a live yield. The key step reads no value body and leaves the Map entries clean. |
| Call forEach on an empty Map with a noncallable callback. Separately throw a sentinel from the first callback and catch it in guest code. | The empty invocation throws TypeError. The second invocation propagates the sentinel and skips the rest of its entries. |
| Retain two aliases of an active entries iterator and one completed iterator across process restart. Clear their source Map and insert an entry whose value is the Map. | The aliases remain equal, both step the same cursor, and the yielded value is identical to the reopened source Map. The completed iterator stays done. |
| Commit an active cursor preceding a large deleted gap, and make a second fixture with the same future live entries and a short gap. Compare fixed-size steps across cold and warm runs and before and after any supported compaction. | The next yield and exhaustion behavior agree, with equal scheduled fuel for equivalent logical work. The trace shows no sweep of the gap, no full collection decode and no unrelated body reads. Repeat with a deleted suffix and no live successor. |
| In a later grouped delivery, advance a saved cursor and clear or mutate its Map, stage an effect, then exhaust during a further step or callback. Retry with the successful budget. | The failed attempt publishes nothing. Retry starts with the original cursor and Map state as of that delivery, keeps earlier sealed state, and produces the successful control's effects once. |
| Run the existing million-entry cold hit and miss fixtures after enabling traversal. | Both pass the independent cold wake accounting, without building order metadata or a resident copy of the Map. |

[map]: https://262.ecma-international.org/16.0/#sec-map-objects
[map-iterator]: https://262.ecma-international.org/16.0/#sec-map-iterator-objects

The [Indexed Map development profile](script-map-profile.md) specifies admission and concrete work debits.
