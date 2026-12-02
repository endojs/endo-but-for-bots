---
id: script-reflection-keys
kind: registry
target: rust
depends: [script-for-in, script-indexed-descriptors, script-string-objects, heap-point-records, intrinsic-manifest-v6, test262]
affects: [LANG-PROFILE-1, LANG-OBJECTS-1, LANG-ARRAY-1, HEAP-EXECUTION-1, METER-SCHEDULE-1, METER-BOUNDARY-1, BROWSER-PARITY-1, TEST262-RUN-1]
---

# Own string and symbol reflection

Use the pinned [ECMAScript 2025 baseline](../upstream/ecma262.md) and its algorithms for
[Object.getOwnPropertyNames][names], [Object.getOwnPropertySymbols][symbols],
[GetOwnPropertyKeys][keys] and [OrdinaryOwnPropertyKeys][ordinary].

| Script profile and artifact ABI | Wire version | Goal | Required feature mask | Checkpoint format | Work schedule | Intrinsic manifest |
| --- | --- | --- | --- | --- | --- | --- |
| Reflection Keys (12) | 1 | 1 | 4095 | 12 | `pigiron-script-work-12` | [`locked-realm-bootstrap-v6`](../nodes/intrinsic-manifest-v6.md) |

Require feature bits zero through eleven.
Inherit the strict [For-In profile 11](script-for-in.md), including its source admission,
verified instructions, durable cursor layout and schedule for inherited operations.
The new methods use the existing native call instruction.
Require profile agreement across compilation, installation, reopen and transfer.
Select profile 12 for a fresh group at an administrative safe point.
Earlier profiles retain their original selectors, native identity decoding and charges.

## Surface

Publish `Object.getOwnPropertyNames` and `Object.getOwnPropertySymbols` as distinct
canonical intrinsics, each with native call, absent construct, and prototype
`Function.prototype`.
Each has length 1 and its specified name, with the inherited native function descriptor
order and lockdown attributes.
Apply the inherited lockdown attributes to both properties on the existing Object
constructor. In the successor view, insert both keys immediately after
`getOwnPropertyDescriptor`, in the order shown above.
Bridge predecessor identities without renumbering serialized tags.

The routines ignore their receiver and extra arguments. Apply ToObject to the first
argument, producing a guest TypeError for null or undefined, including an omitted argument.
Primitive strings contribute their UTF-16 indexed keys and nonenumerable length.
Other admitted primitives have empty own-key lists. Private boxing may be elided.
The routines take the string or symbol subsequence of the admitted target's internal
own-key order, including both enumerable and nonenumerable keys.
Ordinary array-index names come first in ascending index order, then other strings
in creation order, then symbols in creation order.
An array-index name is the canonical decimal spelling of a nonnegative integer below
2^32 − 1, with `0` the sole zero spelling.
Keep exact UTF-16 names and symbol identities. A replacement keeps its ordinal and a
deletion followed by creation gets a fresh ordinal.
Reflect the canonical key order of locked intrinsics and the established own-key
semantics of admitted exotics, including virtual length and valid Uint8Array indices.
For a Uint8Array validate its backing object's kind and the view bounds using the
buffer metadata. A legacy Uint8Array shadow record for a canonical numeric index
contributes no key. A stored key colliding with an Array or String virtual own key
is corrupt under either filter. A dynamic byte-output endowment exposes its
established empty own-key list after validation of its function identity, tag and
enrolled compartment. Both methods use bounded metadata reads for this validation.
In a String object, merge virtual and explicit index keys in numeric order, followed by
virtual length and other explicit string keys in creation order.

Return a fresh, mutable Array from the executing Realm, populated in order with ordinary
writable, enumerable and configurable own data elements.
Allocate it directly through the intrinsic Array path even for empty results, without
observably consulting a constructor, species, iterator or inherited setter.
The key query consults neither the target's prototype nor its property values.
Accessors contribute their keys without calling either accessor.
Existing Object.keys uses enumerable own strings and Reflect.ownKeys uses both key types
and requires an object. For-in has independent prototype traversal, shadowing and mutation
rules. Share an incremental, metered own-key reader for stored key metadata where inherited
filtering and charges permit. Each consumer controls which virtual keys to synthesize,
which keys to keep and how to order them. A symbols-only consumer need not sort string keys.

Read the actual admitted target, including any canonical descriptors exposed by the
selected manifest. For a descriptor returned by Object.getOwnPropertyDescriptor, reflect
its own data fields. A frozen source can give rise to an ordinary mutable descriptor
object. Profile 12 preserves the [current lockdown decision](../decisions/prototype-overrides.md).
`Object.prototype.toString` is a frozen data property. Reflection reports that descriptor.

## Persistent work and limits

Build on bounded live property-index traversal and verified creation ordinals.
Use shape, key and virtual length points for these methods.
Do not read property payloads, backing string chunks or byte buffers merely to list keys.
A sparse Array's numeric length alone adds only the virtual length key.
A dense Array result uses normal indexed element records with the usual own-property
index and Array length metadata. Its elements, length, and key-order behavior survive
cold reopen and cross-target transfer.

### Input and output quotas

Cap the input scan at 65,537 physical live property slots, regardless of key type.
Array length and other virtual names occupy no physical slot and do not count against
that limit. Check the recorded live slot count before the first slot read.
Each visited slot must have a valid key tag and a reverse point that names its position.
Validate every ordinal against the index frontier and reject duplicate ordinals across
the entire visited index, including collisions between a string and a symbol, before
publishing the result. Apply the inherited corrupt-store outcome to violations.
Use bounded metadata reads, validating one slot and its reverse point at a time.
This avoids eagerly copying the full unfiltered key table.

Cap selected output at 65,537 elements and 1,048,576 UTF-16 code units in aggregate.
Measure only retained string names against the code-unit limit.
The element limit accommodates every virtual index and length of a primitive String
with the maximum 65,536 code units.
Check each selected count or width before appending to the snapshot, using checked
arithmetic. Compute the selected virtual count from metadata before iterating the
virtual range. Exceeding a cap produces a resource stop.
A returned Array of 65,536 elements has 65,536 physical slots and 65,537 own names
including length, so name reflection on it succeeds.
A returned Array at the 65,537-element output cap still fits the input scan cap.
Symbol reflection on that Array can return an empty Array. Name reflection on it
exceeds the selected output cap because its own length brings the count to 65,538.

### Schedule 12 debits

After the ordinary native call debit, apply the following ordered phases.
The call debit covers fixed receiver-independent dispatch, nullish validation and
fixed shape metadata reads. An elided primitive wrapper does not copy backing string
units or allocate a guest object. Its source length requires no additional debit.

1. Read stored slots in dense position order, then enumerate virtual keys as applicable.
   For manifest targets read canonical descriptor-key entries in their published order.
   Pay one credit before each stored slot read, including its reverse-point validation,
   and one before each canonical manifest key examined. Pay these debits for rejected
   key types as well as selected ones.
2. Before each selected stored or canonical string name is retained, pay
   ceil(UTF-16 code units / 64) credits after the output quota checks.
   Measure exact code units, including lone surrogates. An empty name costs zero
   name credits. A selected Symbol has no name-width surcharge.
3. For the names method enumerate virtual String and Uint8Array indices in ascending
   order and add virtual Array or String length where applicable.
   Before the first synthesis, checked-add the entire selected virtual count to
   the retained count. If that would exceed the element cap, stop before synthesis.
   Check each virtual name against the remaining width quota, then pay one credit for synthesis and
   ceil(UTF-16 code units / 64) credits before retaining it. Count the ASCII digits in
   the canonical index spelling, or six code units for `length`.
   The symbols method skips virtual names, including length, and incurs neither debit.
4. Compute result order from the bounded snapshot. The preceding debits cover ordering.
   Pay one credit before allocating the guest Array, then one before each ordered
   element insertion, including its property-index updates. The name surcharge in
   steps 2 and 3 covers the result string. Physical copies carry no separate debit.

Publish no partial result on resource exhaustion, fuel interruption or store failure.
Use the enclosing savepoint contract and require the same guest charges on native and
browser. The charges are independent of the payload sizes and the number of sparse holes.

On a boxed String of 65,536 code units with exactly one extra own property named
`x`, the names method pays one stored-slot credit and one name-width credit.
The 65,537 virtual names plus the stored name exceed the element cap. This stop
uses two supplemental credits and performs zero virtual syntheses, guest Array
allocations or result writes. The already constructed receiver is the test input.

Excluding the ordinary native call debit, name reflection on a primitive two-code-unit
string pays three synthesis credits, three name credits, one Array allocation credit,
and three insertion credits, for ten credits total. Its result is
`["0", "1", "length"]`, including when the source holds one UTF-16 surrogate pair.
Symbol reflection on the same input pays one Array allocation credit for the empty
result. For an ordinary object with a 65-unit string key and a single symbol key,
name reflection pays two scan credits, two name credits, one allocation credit and
one insertion credit, for six credits total. Symbol reflection pays two scan credits,
one allocation credit and one insertion credit, for four credits total.

## Acceptance

- Check nullish and primitive inputs, including lone surrogates, and compare dense and
  sparse Array inputs containing a nonenumerable index, a hole, length, an ordinary
  string, and a supported Symbol. Include index-like strings such as `-0`, `01`, and
  `4294967295` on an ordinary object. Check delete and recreate order for both key types.
- Poison a getter and inherited setters and use a custom prototype. Check that key
  listing and direct result creation call no guest code. Compare all four existing and
  proposed own-key APIs and check the canonical Object constructor and method rows.
- Use cold reads of large-value descriptor records and byte-backed views to verify
  the metadata-only bound.
  Exercise independent scan and selected-output cap edges, re-reflection of maximum
  results, a duplicate ordinal shared by a string and a symbol, names spanning 0, 64
  and 65 UTF-16 units, exact failed debits and rollback.
  Persist and reopen both a very sparse source and its dense result on native and browser,
  and verify key order and fuel after transfer in both directions.
- Run the pinned strict Test262 selections under both new Object methods and the
  [ordinary descriptor case][descriptor] with its original [property helper][helper].
  Keep strict release accounting for independent harness failures.

## Test262 dependencies

The pinned helper reads `Object.getOwnPropertyNames` at initialization and calls it
on the expected descriptor for each defined descriptor checked by `verifyProperty`.
Before any test body runs, it captures String, Array.isArray, Math.max, Object.defineProperty,
Object.getOwnPropertyDescriptor and Object.getOwnPropertyNames.
It binds Function.prototype.call to Array.prototype.join, Array.prototype.push,
Object.prototype.hasOwnProperty and Object.prototype.propertyIsEnumerable.
With Object.getPrototypeOf and Uint8Array present, it also takes the actual getter
from the `byteLength` own descriptor on the prototype of Uint8Array.prototype and
binds Function.prototype.call to that getter. This is eager even for an ordinary-object case.
The predecessor graph already includes String, join, call, both own-property predicates,
Object definition and prototype/descriptor queries, and the TypedArray getter.
Math.max is eagerly read through the Math global, which is absent.
Function.prototype.bind is present in the manifest and still needs working dispatch.
Array.isArray and Array.prototype.push are absent. Array.isArray is used on a writable
Number verification path. Push collects mismatch messages and join formats the resulting
failure, so successful verification makes neither call even though both are captured.
BigInt is used on a conditional writable-descriptor path.
For string enumerability, the helper executes a for-in loop with an early break.
The helper checks ordinary writable and configurable behavior with actual assignment
and deletion, and checks primordial descriptors through the pinned helper's primordial
entry points. Apply the existing per-case lockdown applicability policy.
The [sta.js harness issue][sta-hole] occurs earlier and remains independently tracked.
A focused reflection fixture can establish this slice while the official runner reports
the first failure from the unchanged harness.

[names]: https://262.ecma-international.org/16.0/#sec-object.getownpropertynames
[symbols]: https://262.ecma-international.org/16.0/#sec-object.getownpropertysymbols
[keys]: https://262.ecma-international.org/16.0/#sec-getownpropertykeys
[ordinary]: https://262.ecma-international.org/16.0/#sec-ordinaryownpropertykeys
[descriptor]: https://github.com/tc39/test262/blob/380d42b73e4b386bdd4364655ca130b03c3ba735/test/built-ins/Object/defineProperty/15.2.3.6-4-58.js
[helper]: https://github.com/tc39/test262/blob/380d42b73e4b386bdd4364655ca130b03c3ba735/harness/propertyHelper.js
[sta-hole]: ../holes/test262-prototype-overrides.md
