---
id: script-array-methods
kind: registry
target: rust
depends: [script-math, script-indexed-descriptors, script-iterators, script-reflection-keys, intrinsic-manifest-v8, heap-point-records, fuel, turn, checkpoint-store, test262]
affects: [LANG-PROFILE-1, LANG-ARRAY-1, LANG-OBJECTS-1, INTRINSIC-LIBRARY-1, HEAP-RECORDS-1, HEAP-EXECUTION-1, METER-SCHEDULE-1, METER-NATIVE-1, METER-BOUNDARY-1, BROWSER-PARITY-1, TEST262-SELECT-1, TEST262-RUN-1]
---

# Array predicates, visits, and end mutations

Use pinned ES2025 [Array.isArray][isarray], [IsArray][brand], [Array forEach][each],
[Array push][push], [Array pop][pop], [LengthOfArrayLike][length],
[ToLength][to-length], [Set][set], and [DeletePropertyOrThrow][delete].

| Script profile and artifact ABI | Wire version | Goal | Required feature mask | Checkpoint format | Work schedule | Intrinsic manifest |
| --- | --- | --- | --- | --- | --- | --- |
| Array Methods (18) | 1 | 1 | 262143 | 18 | `pigiron-script-work-18` | [`locked-realm-bootstrap-v8`](../nodes/intrinsic-manifest-v8.md) |

Require feature bits zero through seventeen. Select at an administrative safe point
for a fresh group. Require exact profile agreement for grants, execution, reopen
and logical transfer. Inherit profile 17 source, verifier, Value and checkpoint
record encodings. The added canonical identities use existing native name records.
The four operations need no new syntax or opcode. Predecessors retain their methods,
native identity admission and charges.

The installed predecessor Array surface includes Array construction, join, map,
keys, values, entries, the Symbol.iterator alias of values, and the existing Array
Iterator and indexed descriptor primitives. Keep their dispatch and behavior,
including their existing profiles and limits. The [release inventory](intrinsic-release.md)
still requires the other applicable Array methods, species and unscopables,
remaining TypedArray constructors and their libraries. This slice supplies the
Array.isArray and push dependencies of the unchanged property helper discussed in
[reflection keys](script-reflection-keys.md), and forEach for the
[Math f16round companion case](script-math.md). Pop uses the same generic object
and length boundaries as push.

## Array.isArray

After inherited argument evaluation, inspect only the first argument, defaulting
to undefined. Ignore the method receiver and other arguments.
Return true exactly for an admitted Array exotic, including the canonical locked
Array.prototype and heap Array instances with any prototype, extent or integrity
state. Return false for primitives, ordinary Array-like objects, typed arrays,
objects that inherit from Array.prototype, and other admitted Native and heap objects.
Never read a property, prototype, length, constructor, tag or user method to decide
the result. A point-backed Object requires only the fixed object brand read.
Keep existing identity/reference validity checks. Proxy's recursive IsArray and
revocation rules remain a dependency of Proxy admission, including in the strict
release denominator.

## Shared array-like operations

For forEach, push and pop, ToObject the receiver first. Null and undefined throw
TypeError. An admitted primitive gets its ordinary Realm boxing behavior, including
String's virtual UTF-16 indices and immutable length. Retain one boxed identity
for the whole call, including all callback uses and property receivers.
Respect the [existing primitive shape and prototype admission](script-string-objects.md).
Private boxing elision is allowed only when it preserves observable identity,
property semantics and scheduled charges. A missing standard specialized boxing
prototype remains a release dependency; none of these methods fabricates one.
Existing Object and Native receivers keep their original identity and authority.
Where a Number or Boolean has no specialized existing prototype, use the same
private ordinary boxing fallback as synchronous for-in.

Use one ordinary Get of `length` with that Object as receiver, then ToLength.
Execute getters and number coercions in normal order with inherited exception and
effect handling. ToLength truncates toward zero, clamps negatives, NaN and −0
to +0, and caps large positive results, including +∞, at 2^53 − 1.
Symbol and admitted BigInt length Values throw via ToNumber.
Keep the resulting nonnegative integer as a mathematical-domain count, such as u64.
Use exact decimal key spelling and exact Number callback indices and return counts.
Avoid an int32, Array-length, or host-size narrowing of the array-like length.
Subsequent indexed operations use the one captured length and live properties.
Neither array-like admission nor a primitive wrapper is selected by constructor,
Symbol.species, Symbol.iterator or `Symbol.toStringTag`.

Use ordinary admitted internal HasProperty, Get, Set and Delete operations,
including inherited accessors, prototype edges and indexed exotics. Maintain the
difference between HasProperty and own presence, and between DeletePropertyOrThrow
and a prototype walk. Array length uses existing ArraySetLength. Uint8Array indexed
Set on the same receiver follows its integer-indexed branch, including ToNumber on
the RHS before validity and before a later length failure. An out-of-range index
on that branch produces no byte write. For HasProperty or Get, an invalid canonical
numeric index at a typed-array level terminates lookup, even if a higher prototype
owns the same spelling. A noncanonical numeric-looking key follows ordinary
prototype lookup. Delete of a valid integer-indexed property fails. No bulk
descriptor preflight replaces individual operations.

## forEach

Get and convert the length before checking callback callability, including when
the resulting length is zero. A length getter or conversion throw therefore wins
over a noncallable callback. Use the normal callable check even on an empty range.
The second argument is the callback receiver, including exact null, undefined or a
primitive. Use ordinary Call, so bound callbacks and arrows keep their own
receiver behavior.

Visit increasing integer indices from zero through captured length minus one.
At each index do a live HasProperty that can see a property on the current
prototype chain and ignores Enumerable. If absent, advance without Get or callback.
If present, do a separate Get with the same array-like object receiver, then call
the callback with exactly the value, Number index and that Object.
Present undefined invokes the callback. A sparse hole with no inherited property
does not. An earlier callback or Get can add, delete, redefine or expose a later
index, including by replacing the prototype. Observe those changes when that index
is reached. Never visit an index outside the original range even if length grows.
A decrease in length does not shorten the range of property probes.
No own-key snapshot, enumerable-key iteration or Map iteration determines visits.

Ignore callback results and return undefined. A guest throw from the property
operations or callback exits immediately with that value. No next index is visited.
A callable returning an async Promise has completed its synchronous Call and
supplies an ignored result. The method has no own Await, queued job or
continuation. Jobs scheduled by guest callbacks retain their existing policy.

## push

After successful ToLength compute captured length plus actual item count with
checked integer arithmetic. If it exceeds 2^53 − 1, throw TypeError before any
indexed write or final length Set. Earlier length getter and conversion effects
still follow the caller's ordinary protected handling.
Otherwise Set each item in source order at the current index with Throw true,
incrementing the local index after each successful Set.
An inherited setter can consume the item without creating an own index and can
mutate the live receiver between items. The next index still comes from the local
count. Finish with Set of `length` to the computed Number and Throw true, even
when no item was supplied or the value equals current length.
After that Set succeeds, return that Number independently of what a setter stored.

For a real Array, writes at indices through 2^32 − 2 follow ordinary Array index
semantics, including nonwritable length checks and automatic growth for newly
created own indices. A decimal key at or above 2^32 − 1 is an ordinary named key
for Array. A later final length Set above 2^32 − 1 can throw RangeError after
earlier named writes. The generic length-domain check must not be replaced by
preemptive Array length validation.

## pop

If captured length is zero, Set `length` to +0 with Throw true, then return
undefined. Perform this Set even when the length was already +0.
Otherwise compute the exact index `length - 1`, Get its value, invoke
DeletePropertyOrThrow for that exact own key, then Set `length` to the
computed Number with Throw true. Return the saved Get result after successful
length Set, preserving object identity and signed zero.
The Get may invoke an inherited getter or return undefined for a hole.
Deleting an absent own property succeeds and leaves an inherited property intact.
A throwing getter prevents Delete and Set. Failed Delete prevents the final Set.
A failed final Set preserves a completed Delete if the guest catches the failure.

The Get may also alter the receiver's current length, descriptors and prototype.
Final Set follows that live state. For a heap Array whose actual length is still
the captured length after the selected own key deletion, a guarded one-step
ArraySetLength shrink proves there is no remaining own tail to scan.
It must still apply the ordinary writable-length and descriptor checks.
It may recheck only length, the selected descriptor state, and fixed metadata.
If the actual Array grew during Get and additional indices may be affected,
apply the inherited sparse shrink and descending deletion, including its
partial-failure behavior. A guarded fast path cannot suppress relevant effects,
reduce unrelated predecessor operation charges or assume a generic receiver's
`length` is a simple data property.

## Failures, persistence and work

A caught guest failure keeps preceding authorized effects and mutations.
In particular, an earlier indexed write or setter can complete before a later
setter, frozen/nonextensible check or final length Set throws. A nonextensible
receiver can still permit writes to eligible existing properties. Never preempt
those attempts just because a later mutation would fail. The final same-value
length Set on frozen Array.prototype or an Array with nonwritable length
still throws. An uncaught guest error follows the inherited language completion
and job-drain rules. Deterministic fuel or resource exhaustion discards only
the active delivery's changes, provisional jobs and outputs. Earlier quiescent
deliveries remain staged in the checkpoint group, with the failed input still
pending. A store read or staging failure invalidates the unpublished group.
An engine or persisted-state integrity failure aborts the unpublished group
under the inherited failure channel rather than permitting a delivery retry in it.
Recover from the committed frontier, subject to the inherited publication
reconciliation rules. No engine, storage or resource failure becomes a catchable
guest exception.

Use existing sparse Array and ordinary property records including the index and
Enumerable projection where applicable. A cold call needs no new persistent cache
or array-wide scan for isArray, ordinary push, the guarded pop path, or any
individual forEach step. The methods have no suspendable native frame.
Persist their mutations, callback effects and aliases as ordinary checkpoint
state. Compare cold reopen with uninterrupted runs using the saved native name
identities and verified grants.

Inherit native-call and existing object-operation debits. For isArray pay one
credit for classification before checking the admitted Value brand. This covers
the single bounded heap metadata read or the intrinsic brand query.
For each generic method, pay inherited ToObject work and the usual length Get
and ToNumber charges. Pay one before normalizing the ToLength result.
For forEach pay one before the callback-brand check. Then pay one before each
candidate index and presence probe, including holes. This covers decimal key
formation and the initial presence probe. Pay the inherited one credit before
each prototype edge. This covers the next level's probe if nonnull; there is no
additional per-level descriptor surcharge. An ordinary String-key presence probe
may use the existing one-byte descriptor projection, with a matching virtual
indexed presence check for exotics. It reads no property payload merely to
determine presence. On a hit pay inherited Get and Call work in sequence.
The iteration uses fixed-size state and every attempted candidate counts against
fuel. Keep the full ToLength domain. Exhaustion bounds sparse
visits progressively; a fixed up-front length cutoff would hide callbacks and
throws at early indices. Do not apply the predecessor map/join length cap here.

For push pay one before the aggregate length check and one before preparing each
index Set. Pay ordinary Set and callback charges, including accepted descriptor
and Array length edits. For pop pay one before generating the positive-length
index. Pay ordinary Get and one before the own DeletePropertyOrThrow work,
including its selected descriptor/index edits. Pay normal Set work when
attempting final length on every normal route of either operation. A guarded
one-position Array shrink pays fixed metadata work and no unrelated key scan.
Any actual sparse shrink with additional possible trailing keys uses inherited
ArraySetLength charges. The cost follows visited indices, relevant property
operations and callback effects. It does not depend on unrelated payloads,
backend layout, caches or physical copying. Incoming argument bounds stay those
of the inherited caller. Use the same debit order in Memory, SQLite and Wasm.

## Acceptance and conformance

- Check Array.prototype and heterogeneous instances, including Arrays with null
  prototype, arrays copied by spread, array-like lookalikes and Uint8Array.
  Give lookalikes poisoned length, prototype method and tag accessors.
  Check no observable lookup while classifying. Exercise frozen Math/Array graph
  predecessor rejection and added method shapes independently of behavior.
- Probe forEach with String code units and a single retained wrapper identity,
  sparse holes, present undefined, inherited nonenumerable indices, a changing
  prototype, deleted own indices and a newly populated in-range hole.
  Capture length once and change it in a getter or callback. Observe increasing
  callback indices, exact thisArg, no visit above the initial limit, noncallable
  callback ordering and first thrown value. Use length 9007199254740991 and a callback
  throwing at index zero to require no premature resource rejection.
- Test push/pop on nullish and primitive receivers, generic length accessors,
  typed arrays, nonextensible and frozen objects, and empty/zero-argument calls
  requiring a strict final length Set. For a nonempty Uint8Array, borrowed push
  first coerces an attempted out-of-range item with its visible conversion,
  changes no bytes, then fails the final length Set. Borrowed pop reads the last
  byte, fails Delete, and never reaches the length Set. Exercise −0 preservation for an element
  returned by pop and +0 when normalizing a negative length.
  At ordinary length 9007199254740990 push one element, accessing decimal key
  `9007199254740990`, then pop it. Reject pushes above the array-like limit before
  any indexed work. On Array length 4294967295 push two items into the keys
  `4294967295` and `4294967296`, then catch RangeError and observe both writes.
- Show partial effects with an inherited setter that throws on the second push
  item, a configurable popped index whose deletion survives a readonly final
  length failure, and a failed nonconfigurable Delete that preserves length.
  Test Array length 3 with a configurable getter at index 2 that creates
  nonconfigurable index 5 and configurable index 7. Pop deletes 2, starts shrinking
  toward 2, deletes 7, then stops at 5. Catch TypeError and observe length 6 and
  index 5 still present.
- Qualify native Memory and SQLite before browser execution. Compare exact budgets
  with dense, sparse and inherited index populations. Trace one length Get,
  per-candidate presence and prototype-edge probes, and zero hole value reads.
  Check a canonical invalid typed-array index masks an inherited same-named key.
- For cold isArray, one-item push and one-position Array pop, create two committed
  images with identical selected receiver, relevant descriptors and grants.
  The amplified image also retains a million unrelated ordinary objects behind
  independent roots. Reopen without warmed caches, trace the exact point keys,
  number and bytes of records read and written, and compare with the small control.
  The selected logical work is constant. No unrelated object payload is decoded
  or scanned. If a selected dense own-index update relocates an index entry,
  include that fixed related slot in both controls. Separately measure a real
  Array shrink caused by a getter. For forEach report visited work over the captured
  range, including holes; the unrelated graph contributes no work.
- Check a guest-caught failure persists across a cold reopen. Stage an earlier
  quiescent input, then cut fuel after a callback stages output, during indexed
  mutation, or before final length on the next input. Require its local rollback,
  survival of the earlier staged input, and exact-budget retry. Inject a backend
  failure independently and require recovery from the committed group frontier.
  Verify native/browser logical transfer in both directions for profile acceptance.
- Verify the [pinned Test262 revision][test262] before selecting native strict
  `test/built-ins/Array/isArray/` and
  `test/built-ins/Array/prototype/{forEach,push,pop}/`. Rerun the existing ordinary
  descriptor/propertyHelper cases and the f16round value-conversion case unchanged.
  Report exact case paths, metadata, harness and body dispositions. Preserve
  per-case lockdown flags and other real missing prerequisites. Proxy, remaining
  library methods and independently unsupported grammar remain in the broad
  strict release accounting. Keep native conformance and interoperability
  evidence separately identified.

[isarray]: https://262.ecma-international.org/16.0/#sec-array.isarray
[brand]: https://262.ecma-international.org/16.0/#sec-isarray
[each]: https://262.ecma-international.org/16.0/#sec-array.prototype.foreach
[push]: https://262.ecma-international.org/16.0/#sec-array.prototype.push
[pop]: https://262.ecma-international.org/16.0/#sec-array.prototype.pop
[length]: https://262.ecma-international.org/16.0/#sec-lengthofarraylike
[to-length]: https://262.ecma-international.org/16.0/#sec-tolength
[set]: https://262.ecma-international.org/16.0/#sec-set-o-p-v-throw
[delete]: https://262.ecma-international.org/16.0/#sec-deletepropertyorthrow
[test262]: https://github.com/tc39/test262/tree/380d42b73e4b386bdd4364655ca130b03c3ba735
