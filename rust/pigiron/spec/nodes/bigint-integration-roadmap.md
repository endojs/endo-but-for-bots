---
id: bigint-integration-roadmap
kind: behaviour
target: rust
world: open
prefix: BIGINT-INTEGRATION
depends: [bigint-arithmetic, bigint-representation]
upstream: [ecmascript:spec.html]
sources: [upstream:ecma262, upstream:ecma262-bigint-arithmetic]
---

# Open BigInt integration roadmap

## Contract

The [closed arithmetic contract](bigint-arithmetic.md) computes integers independently.
The [language baseline][language] includes BigInt in strict ECMAScript 2025.
The [native representation contract](bigint-representation.md) defines the canonical
primitive payload and storage constraints for a future adapter.
Guest adoption requires independently qualified integration and compatibility work.
This roadmap assigns no Script profile, Code schema, heap schema, intrinsic manifest,
record selector, or fuel schedule version.

The open node describes future guest-visible requirements.
The [integration decision](../decisions/bigint-integration-boundary.md) tracks
the admission and version selections.

Native development is divided into the [primitive candidate](bigint-guest-primitive.md)
and the [arithmetic candidate](bigint-guest-arithmetic.md).
The arithmetic candidate covers negation, the five basic numeric binary operators,
their compound assignments and updates under a distinct native tuple.
The following sections retain the cumulative integration requirements for full
strict ECMAScript and cross-target qualification.

## Requirements

- **BIGINT-INTEGRATION-SCRIPT-1** — Qualify strict source admission, coercion,
  dispatch and the remaining language operations against the pinned edition.
- **BIGINT-INTEGRATION-INTRINSICS-1** — Qualify intrinsic identity, explicit and
  implicit conversions, branded receivers, JSON interaction and binary views.
- **BIGINT-INTEGRATION-STATE-1** — Preserve canonical BigInt value and wrapper
  behaviour through durable records, transfers, and cold reopen.
- **BIGINT-INTEGRATION-METER-1** — Preserve deterministic logical capacities,
  charging, and trap boundaries across native and WASM.
- **BIGINT-INTEGRATION-RELEASE-1** — Publish qualification evidence for the admitted
  Script surface and the retained predecessor.

## Source admission and numeric dispatch

Admit the standard strict BigInt literal grammar with separators, radices and early
errors. `4n` is the simplest positive control. `-4n` applies ordinary unary minus.
Keep source limits distinct from malformed literals. Define metered digit-to-limb
conversion and canonical Code verification before guest admission. Literal conversion
must never route through Number. [Numeric literals][literals]

Preserve evaluation, coercion and abrupt order. Numeric binary operators evaluate and
get both operands before coercion. Addition first performs ToPrimitive left then
right and dispatches string concatenation before ToNumeric. Other numeric operations
perform ToNumeric left then right. Mixed BigInt and Number numeric operands throw
TypeError after both conversions. Unary plus uses ToNumber and throws for BigInt.
Unary minus uses ToNumeric. Updates classify the old value and use one of that numeric
type. Charge adapter work at the appropriate boundary after user coercion and preserve
semantic error precedence. [Binary dispatch][binary] · [ToNumeric][tonumeric] ·
[Unary plus][plus] · [Unary minus][minus]

The two original native RegExp tests
`test/built-ins/RegExp/prototype/flags/this-val-non-obj.js#strict` and
`test/built-ins/RegExp/prototype/unicodeSets/this-val-non-obj.js#strict`
exercise TypeError on a BigInt receiver via `4n`.
After literal and value admission, run independent locked guest witnesses passing
`4n` to each accessor. Preserve the original Test262 sources and harness.
Getting past guest compilation exposes the original sta.js lockdown failure where
applicable. Record the actual official result. Preserve the owner's
[prototype-override decision][overrides].

## Additional mandatory language and intrinsic work

- Implement exact BigInt exponentiation including negative-exponent RangeError
  and `0n ** 0n === 1n`. Handle bases 0, 1 and −1, and exponent parity without
  narrowing a wide exponent. General powers need charged, capacity-checked growth.
  A provable lower bound can show the result exceeds a value allocation budget.
  An upper bound alone cannot prove the canonical result exceeds that quota.
- Implement unbounded two's-complement bitwise semantics. Shift direction depends
  on the signed count. Arithmetic right shift rounds down; sufficiently large
  right shifts saturate to 0 or −1 by sign. Compare a wide count against bit length
  or output capacity before machine indexing. Unsigned right shift on two BigInts
  throws TypeError. [The BigInt Type][numeric]
- Implement same-type and mixed equality and ordering including binary64 and String.
  Compare exact values, including fractional Numbers, infinities and NaN outcomes.
  Cover SameValue, SameValueZero, truthiness, typeof, and rendering/coercion paths
  such as property keys, templates and addition.
  [IsLessThan][less] · [IsLooselyEqual][loose] · [SameValueZero][samezero]
- Add callable BigInt, constructor rejection under new, brand-checked wrappers,
  prototype methods, standard input/output conversions, and asIntN/asUintN.
  Distinguish ToBigInt from the constructor's explicit integral Number path.
  A bit count defined by ToIndex has that operation's own range semantics.
  Arbitrary BigInt widths and shift counts have no such bound.
  A huge valid width can leave a small result unchanged.
  Handle `Number(bigint)` via explicit binary64 rounding, including overflow to
  infinity. Implicit ToNumber still rejects BigInt. Apply the realm's deterministic
  no-Intl `BigInt.prototype.toLocaleString` behavior.
  [ToBigInt][tobigint] · [BigInt Objects][objects] · [Number conversion][number]
- In the JSON surface, perform `toJSON` lookup and any call for a BigInt or object,
  then the replacer call, then unbox any BigInt wrapper that remains.
  A BigInt that reaches serialization after those steps throws TypeError.
  [SerializeJSONProperty][json]

## Storage, equality, binary views and metering

- Extend the [heap contract][heap] with canonical immutable mathematical values.
  Future encodings must distinguish BigInt from other primitives, validate sizes
  and padding before constructing values, carry through applicable Value locations,
  and preserve object wrapper identity separately. Account for wide value loading,
  allocation, durable validation and retention.
  Cover cold execution with BigInts in bindings, closures, containers, and suspended
  continuations, as well as wrapper identity, aliases and intrinsic provenance.
  Exercise native-to-WASM and WASM-to-native checkpoint transfers using the same
  Code and values. Compare canonical outcomes, fuel, effects and reopen behavior.
  A fuel or logical quota trap terminates the delivery outside guest catch handlers
  and rolls back staged writes and outbound effects within the existing
  [delivery scope][turn]. Catchable ECMAScript errors preserve the standard order
  and effects of earlier coercions.
  Select the enclosing tags, budgets and version compatibility when the integrated
  Code, values, heap and runtime plan is reviewed. [Point records][point]
- Follow the [Map contract][map]. Equal independently computed BigInts select one
  durable entry and remain distinct from Number keys. Meter canonicalization and
  point lookup by logical key size independent of entry count or cache. Preserve
  bounded unrelated materialization on cold hits and misses. Cover Set reuse,
  checkpoint reopen, and weak-collection key rejection where required.
- DataView and BigInt typed arrays use the relevant ToBigInt64 or ToBigUint64
  conversion and the standard endian, aliasing, offset and detach checks.
  The cell has specified 64-bit modulo semantics. Arithmetic and Map equality do
  not acquire a 64-bit restriction. Compare ordering with the
  [binary view baseline][views]. [ToBigInt64][int64] · [ToBigUint64][uint64] ·
  [RawBytesToNumeric][raw]
- Separate fuel from resource caps on input payloads, transient scratch, canonical
  result and durable writes. Set deterministic charges for limb import/export,
  initialization, conversion, copying, and cold reads in the adapter. An explicit
  capacity schedule needs architecture-independent resource limits and replay
  checks. Physical allocator failure belongs at the host-failure boundary.
  [Metering contract][meter]

## Candidate inline adapter

The framing convention for future Code is an enclosing length followed by the payload,
like the existing variable-width constant arm in the [wire registry][code].
The future heap Value would use its own distinct tag followed by the payload, using
the existing enclosing Value length. These are implementation conventions for
review. The existing verifiers continue to reject unknown tags.
BigInt wrapper objects hold a primitive and separately retain object identity.

The current point Value bound is 131,073 bytes, including the tag
(`MAX_VALUE_BYTES` in `src/heap/promise.rs`).
The same bound also governs indexed Map canonical order keys and entry values, and
appears in property, binding, continuation, Promise and transfer validation.
A first adapter can inherit that width, giving a maximum magnitude of
131,071 bytes for a one-byte tag and one-byte sign. This is a proposed
implementation limit for inline guest Values, independent of the codec's domain.
The full Map entry key also has nine bytes of point namespace and receiver
identity. Its body has eight bytes of ordinal overhead. The order point has
a 17-byte key and a body containing the canonical key Value. Check those
footprints separately. A magnitude of 131,072 bytes exceeds the
proposed inline limit even though its limb count fits. A larger admitted
magnitude requires auditing all applicable Value bounds and aggregate record
budgets or a separate paged format. Increasing just the key limit or one read
bound would make otherwise valid state fail transfer or cold reopen.
The artifact size, constant count and decoded operand budgets apply separately.
Any new budget for BigInt constants must count decoded widths and repeated uses
where the loader stores expanded operands.

Preserve the full typed canonical Value as the [Map point][point] key for this
inline convention. Equivalence follows from byte identity, independent of
allocation identity, backend sorting or guest coercion. Store the same key bytes
in the order record. Meter canonicalization and logical lookup by requested key
width, even when cached or absent. Charge selected value read and decoding separately.
Avoid fetching unrelated keys or value bodies in the VM.
A backend may navigate a bounded index by its own rules while keeping guest
charges independent of comparison count and cache. A short key must not cause
large unrelated key bodies to be returned or decoded. Set can use the same
typed equality. Avoid a new digest index unless the inline representation
actually exceeds a selected backend's key bounds.

The StoreGroup `read_bounded` primitive bounds a whole point copy and returns it
in one buffer. It cannot enforce a dynamic pre-copy charge based on the selected
record's exact width. If the chosen schedule requires a size-dependent pre-copy charge, use a same-view
size probe with an exact bounded body read, or equivalent bounded header/payload
reads. The existing `read_artifact_len` primitive provides a precedent for Code
only. Add range reads only if the selected envelope uses incremental store
delivery.
A size probe and any reads must agree on the private overlay, tombstones and
expected revision. A miss returns no bytes. A present oversized or inconsistent
record is corrupt checkpoint state, distinct from a request to create a new
over-quota Value. Apply the width bound before copying or converting the body.
A size probe implemented by first copying the body into VM memory fails this
condition. Any future chunking applies to both resumed and cold reads with
identical logical charging, regardless of physical cache or I/O.

At each adapter phase apply the fixed debit, semantic checks and relevant
resource cap before variable work under the [meter contract][meter].
Charge import/export and byte movement by logical width in bounded windows or
prepay the verified complete width before the copy. Track scratch in words and
canonical result and staged records in bytes; a cap on the arithmetic workspace
does not establish whether its canonical result fits. For insert, include the
full lookup key, selected entry and order record footprints in the successor
staging accounting phase. Account for retained bytes and repeated writes using
the selected schedule's release boundaries. A large number of individually valid
Values still needs aggregate accounting. Existing [spread][spread] and
[AggregateError][aggregate] schedules count canonical Value bytes for each
retained occurrence, including repeated aliases, with separate invocation and
delivery limits. Audit those counters and equivalent retention sites for the
successor encoding. The per-Value ceiling by itself supplies no aggregate cap. Fuel or resource failure must leave
no published writes or effects. Exact tariffs, aggregate caps, backend transport
qualification and rollback/transfer witnesses belong to guest integration.

## Release evidence

Inventory pinned original Test262 strict BigInt and cross-feature cases by exact
ID. Include operators, coercion, intrinsic and boxed behavior, indexed operations,
DataView, collections, and the two RegExp receiver cases. Run locked native guest
witnesses for coercion order, falsey zero, mixed failures, wide counts, cold aliasing
and rollback. Run original harness qualification with a retained predecessor
and a full unsharded comparison. Preserve denominator, outcomes and diagnostics.
Arithmetic leaf qualification supplies no new official guest passes.

## Vectors

| Requirement | Input | Observation |
| --- | --- | --- |
| BIGINT-INTEGRATION-SCRIPT-1 | `4n`, `+4n`, `2n + 1` | BigInt 4; TypeError; TypeError |
| BIGINT-INTEGRATION-INTRINSICS-1 | `Number(9007199254740993n)`; `JSON.stringify(1n, (_, v) => String(v))` | Number 9007199254740992; JSON string containing 1 |
| BIGINT-INTEGRATION-STATE-1 | Save independently computed equal BigInt keys and a distinct equal Number key in a Map. Transfer in both directions and reopen cold. | The two BigInts resolve one entry. The Number resolves a distinct entry. |
| BIGINT-INTEGRATION-METER-1 | Reopen equivalent native and WASM checkpoints. Run at the scheduled successful budget and one credit below it. | Successful values, fuel and effects agree. Both shortfalls trap at the same debit and publish no staged changes. |
| BIGINT-INTEGRATION-RELEASE-1 | Run the two original strict RegExp BigInt receiver cases. | Record full original harness outcomes. Locked guest witnesses throw TypeError. |

## Decisions

The [integration decision](../decisions/bigint-integration-boundary.md) applies to
BIGINT-INTEGRATION-SCRIPT-1, BIGINT-INTEGRATION-INTRINSICS-1,
BIGINT-INTEGRATION-STATE-1, BIGINT-INTEGRATION-METER-1 and
BIGINT-INTEGRATION-RELEASE-1.

## Open questions

Select the admitted profile, fuel schedule, record formats and version transitions
under [bigint-integration-boundary](../decisions/bigint-integration-boundary.md)
before guest adoption.

[language]: language.md
[heap]: heap.md
[map]: persistent-map.md
[meter]: meter.md
[point]: ../registries/heap-point-records.md
[views]: ../registries/script-binary-views.md
[overrides]: ../decisions/prototype-overrides.md
[literals]: https://262.ecma-international.org/16.0/#sec-literals-numeric-literals
[binary]: https://262.ecma-international.org/16.0/#sec-applystringornumericbinaryoperator
[tonumeric]: https://262.ecma-international.org/16.0/#sec-tonumeric
[plus]: https://262.ecma-international.org/16.0/#sec-unary-plus-operator
[minus]: https://262.ecma-international.org/16.0/#sec-unary-minus-operator
[numeric]: https://262.ecma-international.org/16.0/#sec-ecmascript-language-types-bigint-type
[less]: https://262.ecma-international.org/16.0/#sec-islessthan
[loose]: https://262.ecma-international.org/16.0/#sec-islooselyequal
[samezero]: https://262.ecma-international.org/16.0/#sec-samevaluezero
[tobigint]: https://262.ecma-international.org/16.0/#sec-tobigint
[objects]: https://262.ecma-international.org/16.0/#sec-bigint-objects
[int64]: https://262.ecma-international.org/16.0/#sec-tobigint64
[uint64]: https://262.ecma-international.org/16.0/#sec-tobiguint64
[raw]: https://262.ecma-international.org/16.0/#sec-rawbytestonumeric
[number]: https://262.ecma-international.org/16.0/#sec-number-constructor-number-value
[json]: https://262.ecma-international.org/16.0/#sec-serializejsonproperty
[setview]: https://262.ecma-international.org/16.0/#sec-setviewvalue
[turn]: turn.md
[code]: ../registries/script-wire.md
[spread]: ../registries/script-spread.md
[aggregate]: ../registries/script-aggregate-error.md
