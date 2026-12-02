---
id: script-set-composition
kind: registry
target: rust
depends: [script-durable-set, persistent-set, intrinsic-manifest-v12, ecma262-set, ecma262-set-iteration]
affects: [LANG-PROFILE-1, LANG-SET-1, AOT-LINK-1, AOT-VERIFY-1, AOT-RESTART-1, SET-INDEX-1, SET-ITERATION-1, SET-STATE-1, METER-SCHEDULE-1, METER-NATIVE-1, METER-BOUNDARY-1, TURN-REPLAY-1, BROWSER-PARITY-1, TEST262-SELECT-1, TEST262-RUN-1]
---

# Set composition

| Profile and artifact ABI | Wire | Goal | Required mask | Checkpoint | Work schedule | Manifest |
| --- | --- | --- | --- | --- | --- | --- |
| Set Composition (25) | 1 | 1 | 33554431 | 25 | `pigiron-script-work-25` | `locked-realm-bootstrap-v12` |

Require exactly bits zero through twenty-four. Header offsets 10 and 16 contain
`19 00` and `ff ff ff 01`, respectively.
Select the complete tuple on a fresh group at an administrative safe point.
Apply it to trusted compilation, precompiled admission, grants, opening, commit,
transfer and the separately selected [consumer extension](consumer-message-delivery.md).
Inherit the grammar, opcode and operand definitions, heap and pin record encodings
and all existing debits. Admit the new canonical references only through v12.
Prior formats retain their tuple, descriptors, debits and data across restart and
transfer. Reject relabeling or mixing artifacts, grants, checkpoint and manifest
versions, including extended formats. Maintain trusted-side SQLite and the
existing authority and target parity boundaries.

## Common guest prelude

Require the receiver's actual SetData before examining the argument.
Receiver prototype changes and own overrides do not affect the brand.
For the argument, require an Object (callables qualify), then perform ordinary
Get of `size` once and ECMAScript ToNumber once.
Preserve the number-hint ToPrimitive protocol, observable getters and calls and
the exact thrown value. A Symbol and an admitted BigInt value fail ToNumber.
NaN, including the conversion of undefined or a nonnumeric string, throws TypeError.
Apply ToIntegerOrInfinity to the resulting Number, truncating toward zero and
treating either zero as zero. Its ToNumber on the Number runs no guest code.
Throw RangeError on a negative result, including negative infinity.
Thus `-0.9` is accepted as zero and `+Infinity` is accepted.
Keep a finite truncated Number or positive infinity for comparison against exact
nonnegative live cardinality. No clamping, modulo, unsigned cast or allocation
based on this advertised size. Large finite Numbers retain their mathematical
comparison semantics even above the store's cardinality domain.

Get `has` and check callability, then Get `keys` and check callability.
Get both exactly once even when neither method will be called.
Record both captured values and the argument Object. All these operations can
change the receiver or replace properties. Read live receiver cardinality for
a branch or shortcut only after this prelude. Choose the branch once.
Call captured has with the argument Object and exactly one selected element.
Apply ToBoolean directly to its return value. Objects, including Promise
objects, are truthy without further conversion or waiting.
Use internal receiver SetData access throughout.

## Direct keys protocol

Call the captured keys with the argument Object and no arguments.
Require an Object result and Get its `next` exactly once. GetIteratorDirect
captures that value and defers callability failure to the first Call.
There is no access to Symbol.iterator or Symbol.asyncIterator.
Each step calls the captured next on the returned iterator with no arguments,
requires an Object response, Gets `done` and applies ToBoolean, then Gets
`value` only if unfinished. A yielded undefined is a value.
All getters and calls can mutate either operand. Observe those effects at each
subsequent live receiver access. Exhaustion does not Get `return`.

Only the keys-branch disjoint hit and superset miss perform IteratorClose,
with a normal completion. GetMethod of `return` at the time of close.
Undefined or null preserves the planned false result.
A noncallable return, a nonobject result from calling return with the iterator
and no arguments, or a throw from the getter or method supersedes that result.
No read of the return result's done or value. Keys acquisition, next Get, next
Call, result validation, done Get and value Get propagate their own abrupt
completions without closing. Has failures propagate without an iterator.
Delivery failures remain in the delivery channel and never trigger guest cleanup.

## Algorithms and result order

Size in the branches below is the live receiver cardinality after GetSetRecord.
Do not substitute native fast paths based on operand brand, alias identity,
advertised emptiness, or the identity of inherited functions.

| Method | Receiver-based work | Keys-based work |
| --- | --- | --- |
| difference | Capture a receiver snapshot after the prelude. At size ≤ advertised size, visit initial live entries in snapshot order and keep each whose has result is falsy. Later receiver mutations do not affect this traversal. | At size > advertised size, acquire keys after capture. Remove each yielded member from the snapshot. Result is the remaining snapshot order. |
| intersection | At size ≤ advertised size, visit live receiver entries, advance before has and append the selected value on a truthy result if still absent in the result. | At size > advertised size, step keys and append each yielded value present in current receiver data and absent in the result. |
| isDisjointFrom | At size ≤ advertised size, traverse live and return false at the first truthy has. Return true on exhaustion. | At size > advertised size, close and return false at the first yielded live receiver member. Return true on exhaustion. |
| isSubsetOf | Return false if size > advertised size. Otherwise traverse live and return false at the first falsy has, true on exhaustion. | None. |
| isSupersetOf | Return false if size < advertised size. | Otherwise close and return false at the first yielded nonmember of the live receiver. Return true on exhaustion. |
| symmetricDifference | Acquire keys through the next getter first, then capture the receiver snapshot for the initial result. | For each yielded key, test current result membership and fresh receiver membership. If present in both, remove from result. If absent from both, append. Otherwise leave unchanged. |
| union | Acquire keys through the next getter first, then capture the receiver snapshot for the initial result. | Append each yielded key absent from the current result, independently of later receiver mutations. |

In live receiver traversal, use the current staged live successor of the saved
ordinal at every selection. Select the value and advance the cursor before calling
has. Re-read live order after return. Additions can extend traversal, deletions
skip pending entries, a reinsertion can revisit a key at its new ordinal, and
clear preserves ordinal monotonicity. Branch selection is unaffected.
The selected value remains the value considered even if has deletes it.
No duplicate appends in intersection. In symmetricDifference a repeated key
uses current receiver and result membership each time. A removed and later
appended key occupies its new position. A keys iterator may be a native Map or
Set iterator, a guest object, or part of a reentrant invocation.

Use the inherited canonical point key and SameValueZero semantics.
Normalize -0 to +0, use canonical NaN and preserve object, function and Symbol
identity without key conversion or unrelated body reads.
Preserve one logical result occurrence per key; never toggle symmetricDifference
solely on the number of occurrences.

On normal completion of each set-valued method, return a fresh extensible
ordinary Set with the executing intrinsic realm's shared canonical Set.prototype
and independent SetData. The result has no initial ordinary own properties.
Do not inspect the receiver's constructor, species, prototype or public methods
to build it. Do not call a constructor or public adder. Subsequent mutations of
inputs or result do not alter the other membership. Element references are shared
by identity as in a shallow collection copy.

## Incremental storage

Capture the current staged receiver metadata and a delivery-local epoch.
That view includes earlier sealed deliveries and earlier callbacks in the
same delivery. Each capture starts a fresh epoch and reads no member, order
or mask records. A nested capture sees all completed writes before its own
capture point. Holding an outer capture does not change live reads.

Use a centralized forward-write path for covered Set records over
StoreGroup. Before the first overwrite or delete of a covered point in the
current epoch, retain the former staged value, or an explicit absence, under
(point key, epoch). Do this before overwriting the VM overlay or invoking
StoreGroup stage, whatever consumes the change first. Use the ordinary
current-view read across any overlay and StoreGroup to obtain the former
value. If a write already has that exact value in hand, reuse it.
Track ordinary Put and Delete, including metadata updates, membership and
order points, root and descendant masks, and covered generation reclamation.
Bulk deletion of a covered generation must wait until its last capture
releases it, or go through the same per-point interception. A clear changes
metadata and keeps the old generation available to captures. No per-Set
method is responsible for maintaining the journal independently.

To serve a captured point, look up the earliest saved version at or after
the capture epoch. Use that former value, including absence, when present.
Otherwise use the current staged point. The captured metadata supplies the
generation and ordinal interval for membership and successor queries.
Resolve each successor mask and selected point through the same captured
view. Use an index for version lookup and record each point at most once per
epoch. Do not scan the mutation history on read or duplicate a saved record
per nested capture. Release unreachable versions when captures end, with
cleanup bounded by records already retained. Covered point reads and writes
remain subject to profile 24 framing limits. A mid-delivery flush, including
SQLite WAL spill, can discard ordinary overlay writes already staged but must
preserve the capture history, captured roots and points still needed by a
capture. A store savepoint alone cannot recover the old staged view during a
guest call. The version journal has no published record or independent
transaction; its lifetime ends within the delivery.

For snapshot-initialized keys branches, keep an indexed private exclusion
set for captured keys and an indexed append order. Logical result membership
consults the capture together with those edits. A removed snapshot member
that is later appended keeps its original position excluded and occupies the
new append position. Deletion of a pending append leaves no live append.
On ordinary exhaustion, build the detached result in the following canonical
order: visit every live candidate in the capture's ordinal order, even if
excluded, then visit the live appended candidates in append order. Skipping a
captured candidate by a physical optimization still incurs its complete logical
candidate sequence below. The difference has branch builds the detached result
directly by filtering its captured order. Intersection builds the detached
result directly from selected successors or yielded keys. The latter two
builders install each accepted member once, with no second membership pass or
copy. All builders hold unpublished state inaccessible to guest code and expose
their wrapper only on success. Roll back or discard such state on abrupt
completion without scanning input membership. Scratch references stay live
for every operation that can observe them.

Size shortcuts need metadata alone. Boolean keys branches require one
membership point per yield until the decision, with no receiver order reads.
Boolean has branches read at most one order point per tried element, with
bounded successor navigation through retired or deleted positions. Intersection
keys never traverses receiver order. A first throw in a snapshot-initialized
keys branch requires no receiver member, order or mask reads to capture the
view, except version retention attributable to actual guest writes. Ordinary
completion of a snapshot-initialized keys branch traverses the captured
candidates and emitted append order. Difference has calls has for every live
candidate in the capture. All four set-valued keys branches exhaust the
actual iterator irrespective of advertised size. Boolean branches without
a decision exhaust the selected traversal. No whole-Set read or precharge
front-loads these traversals.

## Deterministic work and failures

Apply inherited instruction, dispatch, ordinary property lookup, coercion,
Call and iterator protocol debits. The following are additional debits.
Execute and debit each event before its work, in the listed order.
Pay once even if an adapter resumes. No debit occurs for an event skipped
by an earlier abrupt completion or decision.

| Event | Credit and scope |
| --- | --- |
| Prelude | One before receiver brand validation, then one before the argument object check, one before size Get, one before size conversion and validation, one before has Get and callability check, then one before keys Get and callability check. Six on normal completion. |
| C | One before reading live size for branch comparison or shortcut. |
| F | One before capture, independent of C. |
| K, T, H, L | One before keys acquisition, each keys step attempt (even done), each has Call, or IteratorClose respectively. Inherited protocol work is separate. |
| S, R | One before each successor attempt, even exhaustion. On hit debit one before the selected order point read plus one per started 64 UTF-16 code units for a selected String after bounded framing and before processing the contents. |
| V | One dynamic Symbol identity probe on each selected order value after R, or yielded key after normalization in E and before the first point query. Charge at most once per occurrence, including duplicate keys. An appended candidate already validated as a yielded key needs no second V. |
| E | Canonical key encoding. One for fixed-width values, or one plus one per started 16 UTF-16 code units for Strings. Debit before normalization. Reuse these bytes for all point operations and writes within the event sequence for that occurrence. |
| P | Two before each logical point query, whether membership in receiver/result or an exclusion check. A logical result query combines sparse edits and base as the case requires. |
| D | Two before each actual private delta change in snapshot-initialized keys branches, including a removal or an append. A no-op takes no D. |
| A, W | A costs one before reserving a fresh heap identity for the private Set wrapper at the specified branch position. W costs four before writing each appended member, including its membership and order writes. Successful return exposes that wrapper without another reservation, install debit or member pass. |

Use the following event sequences after the complete prelude. In each
listed order loop charge S, then R and V on a hit. In the keys loop charge
T, then E and V on a yield. Finish on the S or T exhaustion event unless
the sequence specifies additional work. For an append conditional on
multiple point queries, take queries in the listed order.

| Branch | Event sequence |
| --- | --- |
| difference, has | F, C, A. Traverse captured order. After S/R/V, H; if falsy, E then W. |
| difference, keys | F, C, K. Each yield queries private result membership P and on hit removes D. On done finalize as below. |
| intersection, has | C, A. Traverse live order. After S/R/V, H; if truthy, E, P for builder membership, W on absence. |
| intersection, keys | C, K, A. Each yield queries live membership P; on hit query builder membership P, W on absence there. |
| isDisjointFrom, has | C. Traverse live order. After S/R/V, H. A truthy result returns false immediately. |
| isDisjointFrom, keys | C, K. Each yield queries live membership P. On hit L and return false if close succeeds. |
| isSubsetOf | C, return false on size shortcut. Otherwise traverse live order. After S/R/V, H. A falsy result returns false immediately. |
| isSupersetOf | C, return false on size shortcut. Otherwise K. Each yield queries live membership P. On miss L and return false if close succeeds. |
| symmetricDifference | K, F. Each yield queries private result membership P then live receiver membership P, even if both resolve to the same physical point. Apply D only for actual edits. On done finalize as below. |
| union | K, F. Each yield queries private result membership P and appends D on absence. On done finalize as below. |

Finalize snapshot-initialized keys results by A, then captured order traversal.
After each S/R/V hit charge E and P for original-position exclusion, then W
only if this original position survives. Take final S for exhaustion.
Then charge S per live append successor attempt, including exhaustion. On
an append hit charge R and W, reusing encoded and validated key bytes from
the delta. Append R costs one plus one per started 64 UTF-16 code units for a String,
including when its encoded bytes are already resident. Empty append order still charges one S.
These sequences specify logical events independently of physical paging or
sharing. Count journal and private result records against the scratch limits below.
Staging uses the ordinary store contract. Existing Set mutation debits also cover the bounded
before-write point retention for that mutation. No charge or retention
work scales with untouched members or copies whole captured views.

Across all active Set compositions in one delivery, allow at most 131,072
scratch entries and 16,777,216 canonical bytes, inclusive.
These development limits reuse the two aggregate values in [iterable spread](script-spread.md)
as a starting capacity, with separate counters for Set operations.
They bound the amount of guest-controlled temporary state independently of allocator
layout, page size and backend flushing. A lookup or size shortcut on a million-member Set
charges only the scratch actually retained. A method materializing a sufficiently large
new Set can exhaust scratch even when fuel remains.

| Retained item | Entries | Canonical bytes |
| --- | ---: | --- |
| Capture | 1 | 40 (identity, generation, next ordinal, cardinality and epoch, eight each) |
| First former value or absence of a point in an epoch | 1 | 10 (epoch, presence and space) + point key length + former value length, zero for absence |
| Detached Set wrapper | 1 | 35 (space, nine-byte object key and 25-byte metadata) |
| Detached member, order or mask point | 1 per distinct point | One space byte + point key length + payload length |
| Excluded original position | 1 | Canonical member key length |
| Pending append | 2 | Twice the sum of eight ordinal bytes and the canonical member key length, for the forward and reverse indexes |

Reserve the complete growth before recording a mutation, allocating the wrapper
identity or exposing any partial result. Rewriting an existing equal-width mask
uses the same reservation. On removal of a pending append, release both indexes
immediately. On transferring an append to the builder, hold both reservations until
the builder has accepted it. Release exclusions at the end of the method, the
builder's rows after install or abandonment, and former values as soon as the last
capture needing them exits. End all remaining reservations on delivery rollback.
Report `set-composition-scratch` through the uncatchable resource outcome.
At the exact entry and byte bounds allow the reservation. Probe the first excess
entry and byte separately, retry after a nested capture releases its last version,
and verify that earlier sealed effects remain available after resource exhaustion.

For native traces below, count only the additional debits, with no charge
for inherited work or for guest calls' own effects.

| Trace | Additional credits |
| --- | ---: |
| difference keys, capture [1, 2], yields 1 twice and then done | Prelude 6 + F/C/K 3 + first T/E/P/D 6 + duplicate T/E/P 4 + done T 1 + A 1 + excluded S/R/E/P 5 + surviving S/R/E/P/W 9 + final captured S 1 + empty append S 1 = 37 |
| intersection has, live [dynamic Symbol, 17-unit String], both accepted | Prelude 6 + C/A 2 + Symbol S/R/V/H/E/P/W 11 + String S/R/H/E/P/W 13 + exhausted S 1 = 33 |
| intersection keys, yields the same live dynamic Symbol twice then done | Prelude 6 + C/K/A 3 + first T/E/V/P/P/W 11 + duplicate T/E/V/P/P 7 + done T 1 = 28 |
| subset size shortcut, or disjoint keys first hit with fixed-width nonsymbol and successful close | Prelude 6 + C 1 = 7; prelude 6 + C/K/T/E/P/L 7 = 13, respectively |
| symmetricDifference, capture a 17-unit String followed by 1, keys yield that String, delete it from the live receiver, then yield it again | Prelude 6 + K/F 2 + two edits of 10 each + done T 1 + A 1 + excluded captured String 8 + surviving 1 9 + captured exhaustion 1 + appended String 7 + append exhaustion 1 = 56. Result order is 1 then the String. |

Fuel or quota exhaustion at A stops execution before the next guest hook or iterator step.
Once A succeeds, a later caught guest throw consumes its reserved identity in that
delivery, like an ordinary allocation that becomes unreachable. No result edge or
private collection data becomes visible. Delivery rollback restores the allocator along
with the other staged state. A catchable guest throw preserves earlier guest side effects and discards the
unreachable result. It runs IteratorClose only at the two specified normal
early-close sites, where close itself can throw. Fuel or quota failure rolls
back the failed delivery, including all staged collection, iterator, allocation,
job, frontier and output changes, while earlier sealed deliveries in the group
survive. Store failure, corruption or an engine failure that invalidates the
transaction makes the unpublished group noncommittable, including its sealed
prefix. Do not treat those failures as ordinary fuel rollback or expose staged
effects. Follow the authoritative head and settlement rules for uncertain
publication. Retry against the same authoritative inputs after applying the
appropriate rollback boundary. No delivery failure runs guest cleanup.

## Vectors

- On a forged, primitive or Map receiver, a throwing size getter sees no call.
  On a genuine Set with replaced prototype the borrowed method succeeds.
  Run all seven entry points through direct and extracted/bound calls.
  Verify get/convert/has/keys order and one-time reads even on size shortcuts.
  Use size with Symbol.toPrimitive, valueOf fallback and throwing conversions;
  cover missing or undefined, null, signed zero, -0.9, -1.1, fractional positives,
  both infinities, NaN and an enormous finite Number. A size of -0.9 passes the
  zero tests, a size of -1.1 throws RangeError before either method Get.
- Compare sizes less than, equal to and greater than advertised. Check distinct
  iteration order with receiver [3, 1, 2] and keys [2, 1, 3, 2]. At equality
  intersection using truthful has gives [3, 1, 2]. With lower advertised size,
  keys intersection gives [2, 1, 3]. Check duplicate canonical NaNs, signed zeros,
  equal-description Symbols, references, and stored or yielded undefined.
- Mutate the receiver during size conversion, has and keys property getters,
  keys call and next getter, next call and done/value getters. For difference
  keys, with initial [1, 2], keys or next acquisition can clear and insert 3,
  then yield 2, leaving [1] in the result. For union and symmetricDifference
  the same acquisition makes [3] the base. Subsequent next can clear and insert
  2 before yielding 2. Union gives [3, 2], symmetricDifference gives [3].
  Repeat with pending staged state, nested composition and a second clear.
- In a live has traversal, delete an upcoming element, delete/reinsert the
  current key and add a new key. Ensure the deleted position is skipped, the
  resumed visit sees the later ordinal, and intersection deduplicates an
  already accepted key. A clear and append extends the live traversal even
  after visiting the former last entry. Difference has visits its original
  snapshot despite the same changes. On symmetricDifference yield a matching
  key, remove it from the receiver and yield it again, then test that it
  reappears after surviving original members. A repeated key with stable
  receiver membership does not toggle.
- Use a keys result with throwing Symbol.iterator and asynchronously returned
  ordinary Promise objects in protocol positions to verify direct synchronous
  semantics. Replace next after acquisition and assert the captured method and
  exact receiver/arity at each call. Probe primitive iterator and step results,
  noncallable next, throwing next getter, next call, done and value getters.
  Each failure propagates without reading return; done truthy skips value.
  Probe both early-close sites with absent/null return, a noncallable value,
  primitive result and exact getter/method exceptions. Close sees late return
  replacement, uses the same iterator and zero arguments, and never steps again.
- For all four result methods, install getters on receiver constructor and an
  own add override that would throw. Include a changed receiver prototype,
  frozen receiver and two invocations sharing the same operands. Results have
  canonical shared prototype, fresh identities and independent mutable data.
  Compare through compartments, native SQLite restart, and supported transfer.
- Cold reopen with 1,024 and 1,000,000 fixed-width reference members and ample
  retired generations. Independently measure first has decision/hit or miss,
  first keys decision/hit or miss, both size shortcuts, first iterator throw without receiver writes for
  snapshot-initialized keys branches, and one-result intersection keys. Reject
  any bulk enumeration. Measure wrapper, member, order, search path and object
  body reads, decoded records and bytes, page work, writes and fuel from before
  open through publication. Size shortcuts access zero member/order records;
  Boolean keys decisions access one member and zero order points; a first has
  decision reads one receiver order point; a first keys throw requires zero
  snapshot member/order reads. Match fuel for matched logical traces at both
  scales and satisfy the inherited [page and byte bounds](../nodes/vat-wake.md). A full copy control reads
  only actual snapshot/order and emitted records incrementally, demonstrating
  the linear unavoidable work apart from index navigation.
- Seal a prefix that adds [1, 2, 3]. In the next delivery add 4 and start an
  outer difference has with captured [1, 2, 3, 4]. In its first callback
  delete 2 and add 5, force staging and a SQLite spill, then start a nested
  difference has with captured [1, 3, 4, 5]. In its first callback delete 5,
  add 2, clear, add 6 and force a second spill. Let both callbacks return false.
  Inner result is [1, 3, 4, 5], outer is [1, 2, 3, 4], live receiver is [6].
  For a snapshot-based keys variant, query a key absent at capture that gets
  inserted, a point overwritten between the two captures and again after the
  inner capture, and a previously present point removed after capture. Verify
  the saved absence and each former value, mask, ordinal and generation are
  returned in the appropriate view. Observe no capture-time record walk and
  at most one retained former value per touched point per epoch.
- Verify exact derived charge and one-below budgets for the traces, aliases,
  both iteration paths, close and result writing. A one-below fuel or quota
  failure after the nested mutation and staging preserves the sealed prefix,
  but none of the failed delivery. Retrying yields the same successful result,
  consumer reply, and effects once. Inject accessed-point corruption, a
  successor I/O failure and known publication failure. The unpublished group
  becomes noncommittable and its sealed prefix stays unpublished. Reopen and
  replay from the authoritative head. Independently inject uncertainty and
  resolve against the authoritative marker before retry. A caught guest
  iterator or has throw keeps earlier guest effects and no partial result.
