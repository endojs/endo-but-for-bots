---
id: array-callback-methods
kind: behaviour
target: rust
world: closed
prefix: ARRCB
depends: [string-char-code-at, intrinsic-manifest-v21, reflect-call, object-descriptors, fuel-balance]
sources: [upstream:ecma262-array-every, upstream:ecma262-array-filter, upstream:ecma262-array-foreach, upstream:ecma262-array-map, upstream:ecma262-array-some, upstream:ecma262-array-species-create, upstream:ecma262-array-create, upstream:ecma262-array-result-define, upstream:ecma262-array-callback-truth, upstream:ecma262-array-callback-realm, upstream:ecma262-reflect-array-like-length, upstream:ecma262-reflect-to-length]
---

# Native Array callback methods

## Contract

The profile 49 VM supplies the existing native Array.prototype.forEach and
Array.prototype.map identities and the new native every, filter and some
identities from manifest v21. All are nonconstructible and callable on any
admitted Array-like receiver. Dispatch accepts the existing receiver and
actual Value slice and returns through the synchronous VM completion channel.

```rust
fn array_callback_method(
    &mut self,
    method: ArrayCallbackMethod,
    receiver: &Value,
    args: &[Value],
) -> VmResult<Value>;
```

The declaration describes the internal entry contract. It adds no public
Rust API or wire selector. The behavior applies only after normal native
reference and tuple authentication.

## Requirements

- **ARRCB-VISIT-1** In profile 49, use a shared synchronous traversal for every,
  filter, forEach, map and some. Inherit the profile 18 forEach algorithm in
  [Array methods](../registries/script-array-methods.md). ToObject first, then
  Get length once with that boxed or original object as receiver and apply
  ToLength. Only then validate the callback, even at length zero. Read omitted
  callback and thisArg as undefined. Retain the original actual thisArg and
  invoke the normal Call path with exactly value, Number index and the single
  retained object. Keep the full 0 through 2^53 − 1 length domain and compute
  decimal keys from exact bounded integers. Only indices strictly below the
  captured length are candidates. For each candidate use a fresh HasProperty,
  including inherited nonenumerable indices and terminal integer-indexed
  misses. If absent, advance. Otherwise perform a separate Get with the original
  object receiver, then Call. A hole differs from present undefined. Mutations
  to indices, length, or prototype during a prior hook or callback affect later
  property operations, subject to the captured range. Propagate an abrupt
  completion from each operation immediately, with no later probe or effect.
  Never pre-enumerate keys,
  read hole values, or prefetch later properties. Inherit ToObject for admitted
  wrappers including the String exotic and Symbol, Number and Boolean boxing.
  BigInt boxing and Proxy remain separately tracked release prerequisites.
- **ARRCB-RESULT-1** forEach ignores callback results and returns undefined.
  every and some use abstract ToBoolean without conversion hooks. every returns
  false on the first falsy callback result and true at exhaustion. some returns
  true on the first truthy callback result and false at exhaustion. These three
  methods have no constructor or species lookup and no result object.
  map and filter perform ArraySpeciesCreate after successful callback validation
  and before the first presence probe, including when length is zero. map passes
  captured length and defines each callback result at its original decimal index.
  filter passes +0, calls ToBoolean on each callback result, and for each truthy
  result defines the original GET value at an initially zero output index, then
  increments that index after the accepted definition. The saved input value
  survives later mutation of its source slot. Neither method explicitly Sets or
  defines the result length after construction. Default map has captured length
  and holes where no property was visited. Default filter produces dense selected
  indices and length via Array exotic rules. Custom construction determines
  initial length, keys and prototype, and may return the input itself.
- **ARRCB-SPECIES-1** Test IsArray by the inherited brand, including canonical
  Array.prototype. For a non-Array, use ArrayCreate without any constructor Get.
  Otherwise Get constructor once with the original object as receiver.
  Apply the ES constructor realm normalization only for another realm's exact
  intrinsic Array constructor. Within the admitted isolate, compartments share
  the canonical frozen Array, its species getter, and Array.prototype. Using the
  canonical getter and ordinary Construct on that shared Array has the same
  guest result for those compartments, with the ordinary profile 49 debits.
  No constructor wrapping or unwrapping broadens the intrinsic identity test.
  Other admitted constructor functions retain their normal home-compartment
  behavior, including bound and derived constructors. Foreign-isolate references
  remain outside the admitted reference domain. If the post-normalization
  constructor value is an Object (including callable and native objects), Get
  Symbol.species once with that value as receiver, even if the value is itself
  nonconstructible. Normalize a null species result to undefined. An undefined
  candidate uses ArrayCreate with the shared Array.prototype, own length and no
  indexed elements. ArrayCreate throws RangeError for lengths above 2^32 − 1,
  after callback validation and before the first candidate. Primitive null as
  the constructor itself, any other non-undefined primitive constructor, or a
  nonconstructible non-undefined species candidate throws TypeError. Otherwise
  use ordinary Construct with that candidate as newTarget and one exact Number
  length argument. Preserve custom object returns and exact guest throws.
- **ARRCB-DEFINE-1** Immediately after each map result or filter selection, apply
  CreateDataPropertyOrThrow with a writable, enumerable, configurable data
  descriptor to the live result object at the exact key. Use internal
  DefineOwnProperty with no descriptor object, prototype walk, assignment, or
  inherited setter invocation. A configurable own accessor can be replaced
  without calling it. A writable nonconfigurable own data property still
  fails because the new descriptor requests configurable true. A nonextensible
  receiver permits redefining an eligible existing own property. Apply the live
  Array index and nonwritable length rules. An Array key above 2^32 − 2 is an ordinary
  string key. The canonical frozen Array.prototype and other immutable native
  results reject an indexed definition. Use the admitted integer-indexed
  definition for Uint8Array, checking a canonical key's validity before
  ToNumber of the supplied value. A valid key uses inherited byte conversion
  and backing-store write; an invalid one fails before conversion or any
  ordinary property fallback. A false internal definition result throws
  TypeError. Earlier completed definitions are observable if the guest catches
  a later failure and had access to the result.
- **ARRCB-WORK-1** Reuse the existing invocation entry debit and forEach
  receiver, LengthOfArrayLike, callback validation and index schedule exactly.
  Pay one before length Get, inherited Number conversion work, then one before
  ToLength normalization, and one before IsCallable. Before each candidate
  debit one for decimal key formation and its initial presence probe. Use the
  inherited one per prototype edge and inherited point projection, with no
  payload read to determine presence. On a hit use the inherited Get (including
  its one-credit entry) and ordinary Call, in order. Before ToBoolean for every,
  some and filter debit one for truth testing and deciding the ensuing branch.
  forEach makes no such debit. For species creation debit one before IsArray,
  then use the inherited metered Get operations whenever constructor or species
  is read. Debit one before each IsConstructor test reached by ArraySpeciesCreate
  (the initial check only after constructor Get, the final check only for a
  defined candidate). The first check covers the shared-isolate realm comparison
  without any recursive walk or unrelated reads. A default ArrayCreate debits
  one before checking the u32 range and possible sparse allocation. A selected
  Construct uses all inherited argument, entry, prototype lookup and allocation
  charges. The species getter pays inherited native entry. When borrowed
  with a primitive String or BigInt receiver it additionally uses the
  existing RegExp species getter's retained-value copy schedule, including
  ceil(units / 64) for String and the inherited BigInt retained-value debit.
  Each attempted result definition debits one before definition work, covering
  key reuse for map and output-key formation for filter, then String width
  work ceil(units / 64), if applicable, as for class field definition. Use
  inherited indexed definition work and, for String-key
  BigInt payloads proceeding to the ordinary heap definition, debit 9 + 2 × key units + 2 × (1 + payload bytes)
  before the heap definition. As for class fields, reject a nonconfigurable
  ordinary own descriptor or an absent own descriptor on a nonextensible receiver
  before this payload debit. Array's internal index/length acceptance check
  follows that debit. There is no final return surcharge. All generic receiver
  casts, calls, properties, BigInt handoffs and allocations retain their own
  inherited costs without double charging. There is no predecessor map length
  or bulk-result cap. Logical heap, call, width and journal limits continue to
  apply at the relevant inherited operation. Fuel bounds progress at each step,
  including each hole. Costs and chosen stop points do not depend on cache,
  backing layout or physical copies.
- **ARRCB-RESTART-1** Keep bounded invocation-local traversal state and use
  inherited rooting and nested guest call behavior. Hooks, callbacks and
  constructors may reenter on the same objects. Suspendable JS functions called
  as callbacks may return a Promise or iterator under ordinary Call; predicate
  methods test that returned object as truthy. There is no native Await, job,
  resumable frame, persistent cursor, or cache. The current delivery handles
  caught guest failures, uncaught errors, Fuel, resource, integrity and store
  failures under inherited rules. Any reference saved by ordinary guest effects
  uses the existing point and callable codecs of the authenticated
  [profile 49 tuple](../registries/script-array-callback-methods.md).
- **ARRCB-QUAL-1** Independently qualify the native vectors and
  [original Test262 inventory](../registries/array-callback-methods-test262.md)
  before enabling any browser selector or changing a default.

## Vectors

| Witness | Required observations |
| --- | --- |
| Receiver and call order | Borrow all five through call/apply/bind and Reflect.apply using strict callbacks. Exercise nullish receivers before length lookup, a length getter throwing before a noncallable callback, callback rejection at length zero, and length coercion mutating a later property. Use a boxed String with lone surrogate code units and a retained callback receiver object. Verify exact callback arity, index, thisArg, and ignored later arguments. |
| Live sparse visits | Use a nonenumerable inherited index, a hole, explicit undefined, and a borrowed Uint8Array receiver. Change the prototype and delete, add, and replace future indices inside a getter and a callback. Shrink and grow length after capture. Test a terminal numeric Uint8Array miss that masks a higher index. Test reentry on the same receiver. |
| Predicate and stop | Check vacuous empty/all-hole results, falsy signed zeros, NaN, empty strings, zero/nonzero BigInt and objects with poisoned conversion hooks. An async callback's returned Promise is truthy. Fail if an early result visits the next getter. Use length 9007199254740991 with an index zero early result and with a throwing index zero callback. |
| Species staging | Observe constructor and symbol getter order, receivers and throwing identity. A poisoned constructor on a generic object stays unobserved. Include constructor undefined, constructor null, species undefined/null, primitive and nonconstructible species, a callable nonconstructor carrying valid species, a bound constructor and a derived Array using inherited species across compartments. Give the bound target a poisoned species getter to require lookup on the bound function itself. Exercise a user species constructor that returns an ordinary object and receives a captured Array length of 4294967295, with an index-zero callback throw proving traversal starts. Verify the getter on arbitrary receivers, including a primitive. Exercise zero-length construction and a huge generic map with valid versus invalid callback to distinguish ordered RangeError and TypeError. |
| Definition | Return a custom ordinary result with an inherited throwing setter and own configurable accessor; retain aliases and inspect full data descriptor flags and no explicit length write. For filter mutate the input slot during the callback and save the original value. Test an aliased result that changes a later input, a configurable nonwritable own data property on a nonextensible object, a missing own property on a nonextensible object, and a later writable but nonconfigurable collision, Array length growth and nonwritable length, and valid/invalid Uint8Array species indices with observable coercion. |
| Exact budget | Use independent count-and-event witnesses for inherited entry, Get/ToLength/callability, first hole and edge, successful call, predicate, each species step, default and ordinary construction, index definition, String widths 0/1/64/65 and BigInt writes. At each new debit check one short and exact boundary. Trace no reads or effects after the failed debit. A dense or all-hole input, a huge sparse input, and an enlarged unrelated heap must not hide unscheduled work. |
| Cold restart | Persist each new and retained method plus the getter in ordinary descriptors, dormant bound references, or saved guest closures. Persist a species constructor and result alias. Verify exact logical state, replies, reference bytes and fuel after fresh-process SQLite reopen and typed transfer through both tuples in the runtime registry. Compare Memory, warm and cold SQLite. With an unrelated million-object retained graph, count identical selected point keys, decoded records and bytes. No input or result array-wide preflight. |
| Failure/retry | Stage an earlier quiescent delivery, then run nested callback/constructor calls that stage output and jobs before a later deterministic failure. Verify failed delivery rollback, earlier staged delivery survival, and exact-budget retry against uninterrupted execution. Separately catch a guest TypeError after a partial result write and reopen to observe effects. Inject store failure and recover from committed frontier. |

These exact subcall budgets measure from entry into the native method,
excluding outer JS instruction and argument setup. The input is an already
allocated ordinary object with null prototype and numeric own length. The
callback is the canonical Boolean callable, costing two credits per Call
with Number elements. A hole incurs two credits, including the null
prototype edge. The fixed entry cost is four credits (native entry, length Get, ToLength,
and IsCallable). A present index costs four before result processing
(candidate and initial HasProperty probe, own Get, and two for Boolean).
The generic map/filter species path adds two fixed credits (IsArray and
ArrayCreate). Each predicate test and each result definition adds one credit.
All result definitions here write Numbers or Booleans.

| Length and own elements | forEach | some | every | map | filter |
| --- | ---: | ---: | ---: | ---: | ---: |
| 0, none | 4 | 4 | 4 | 6 | 6 |
| 1, none | 6 | 6 | 6 | 8 | 8 |
| 1, `0: 1` | 8 | 9 | 9 | 11 | 12 |
| 1, `0: 0` | 8 | 9 | 9 | 11 | 11 |
| 2, `0: 1` and hole 1 | 10 | 9 | 11 | 13 | 14 |
| 2, `0: 0` and hole 1 | 10 | 11 | 9 | 13 | 13 |

## Decisions

[Native tuple and locked graph](../decisions/array-callback-admission.md).

## Open questions

Native implementation and independent qualification are pending.
