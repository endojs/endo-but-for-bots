---
id: array-prototype-to-string
kind: behaviour
target: rust
world: open
prefix: ARRSTR
depends: [string-from-code-point, array-reduction, typed-array-set, reflect-call, fuel-balance, intrinsic-manifest-v25]
sources: [upstream:ecma262-array-prototype-to-string, upstream:ecma262-typed-array-prototype-to-string, upstream:ecma262-typed-array-prototype-join, upstream:ecma262-array-string-to-object, upstream:ecma262-string-built-in-metadata, upstream:test262-interpretation]
---

# Native Array and Uint8Array string methods

## Contract

Expose the shared `Array.prototype.toString` method and the branded
`%TypedArray%.prototype.join` method in a successor native Script profile.
`Uint8Array` is the admitted typed array.
It inherits both methods from the abstract typed-array prototype.
The successor retains the existing fixed Uint8Array and ArrayBuffer storage model
and the existing Object.prototype.toString and Array.prototype.join operations.

## Requirements

- **ARRSTR-ARRAY-1** Apply ToObject to the receiver before reading a property.
  Array branding is unnecessary.
  Preserve object receivers by identity, including intrinsic and callable objects.
  Null and undefined throw TypeError.
  Use the existing genuine Boolean, Number, String and Symbol wrappers for supported
  primitive receivers, retaining the boxed receiver for the whole operation.
  Keep the inherited unsupported boundary for BigInt boxing.
  Perform one ordinary Get of the string key `join` on the object, with that object
  as receiver, including own and inherited accessors.
  If the result is callable, select it.
  Otherwise select the intrinsic %Object.prototype.toString% by its canonical identity.
  Looking up a receiver's or global object's `toString` would invoke a different
  algorithm. Use ordinary Call on the selected function with the object as this and
  zero arguments. Ignore actual arguments after ordinary caller evaluation.
  Return the exact result of that call, including a primitive of any admitted type or
  an object by identity. Preserve every abrupt completion from ToObject, Get, callability
  validation or Call. An abrupt getter or callable `join` cannot trigger the fallback.
  The fallback retains its own branding, ordinary Symbol.toStringTag lookup and charges.
  A callable `join` has full control over whether any length or indexed property is read.
- **ARRSTR-TYPED-JOIN-1** Validate the Uint8Array typed brand and view before converting
  the separator. Validate the backing and range with the existing fixed-view checks.
  Capture the view and its internal length once, independently of any shadowing
  JavaScript `length` property. A prototype impostor, ordinary Array or primitive
  throws TypeError before separator conversion.
  Undefined selects a comma. Otherwise perform abstract ToString once, using the
  inherited string-hint coercion, with its ordinary side effects and abrupt completions.
  Even an empty view performs separator conversion. Fetch the current bytes in ascending
  view-relative index order after conversion, including writes made by a separator hook.
  Format each byte as a Number's unsigned base-ten digits and place the separator between
  successive elements. Preserve the separator's exact UTF-16 code units, including lone
  surrogates. Ignore extra arguments after ordinary caller evaluation.
  Reuse the fixed-view byte storage and bounds without eager copying or enumerating the
  backing store. Detachment, resizing and other typed-array brands remain outside this
  profile's inherited storage model.
- **ARRSTR-ALIAS-1** `Array.prototype` has a frozen own `toString` descriptor
  targeting the new callable. The abstract `TypedArray.prototype` owns a frozen
  `toString` descriptor targeting the identical callable and a frozen `join`
  descriptor targeting the separate branded method.
  `Uint8Array.prototype` inherits both descriptors through its unchanged prototype.
  The method is generic even when obtained through the typed-array owner.
  Both actual callables inherit Function.prototype, are nonextensible and
  nonconstructible, and have only frozen `length` then `name`.
  Their respective lengths and names are 0 and `toString`, and 1 and `join`.
  The manifest shares these identities across compartments of the isolate.
  No public global, native alias identity, override rule or predecessor descriptor changes.
- **ARRSTR-WORK-1** Charge the ordinary native entry debit of one after native reference
  validation. Retain the inherited boxing, metered prototype traversal, getter, call-depth,
  callable dispatch, coercion and callee debits.
  Debit one before the Array method’s ordinary Get, in addition to the inherited
  per-edge charges and ordinary dispatch of the selected callable. It keeps no length snapshot and performs no element loop or allocation
  proportional to array length.
  After typed Join converts the separator, use the length and separator width to compute
  the minimum possible output width. Each byte contributes at least one unit.
  For a nonempty view the minimum is length plus the separator width multiplied by
  length minus one. Use checked arithmetic or a width that represents the full domain.
  If the minimum exceeds the cap, stop before reading any backing page.
  Otherwise debit one before each ordered byte read and apply the inherited UTF-16
  output debit for the units appended, including separator units.
  The implementation may retain a single fixed-size page during rendering.
  Do not fetch later pages speculatively.
  Check projected output width before appending and take the inherited uncatchable
  `string-code-units` Resource stop above 65,536 units. Allocate incrementally bounded
  output and charge no second copy on return. A 100 MiB view or a sparse backing has the
  same bound on output and scratch; admission of the view alone reserves no output.
  A refused debit leaves that debit unapplied and prevents subsequent reads and appends.
- **ARRSTR-TURN-1** Reentry runs under ordinary guest call and compartment rules.
  A getter, separator hook or selected callable may mutate state, enqueue jobs, invoke
  endowments and throw exact guest values. Preserve effect and throw ordering, ordinary
  handling of caught throws, and inherited job finalization. Fuel, resource and host stops
  remain outside guest catch and roll back the turn, including staged bytes, jobs and
  output. Use invocation-local state. Method execution creates no new persistent
  operation record, continuation or host capability.
- **ARRSTR-ABI-1** Use the candidate tuple below. Authenticate the enclosing tuple,
  then use the inherited `07 11` UTF-8 canonical-name Value representation for
  `Array.prototype.toString` and `TypedArray.prototype.join`.
  Only the canonical Array name represents the shared function, including when obtained
  through a Uint8Array. Reject the name `TypedArray.prototype.toString` as an encoded
  intrinsic identity. Save extracted, aliased and bound references through fresh-process
  SQLite reopen and typed transfer for base and consumer histories.
  Compare result identity, exact work and durable effects to uninterrupted execution.
  Reject changed tuple fields and successor identities in predecessor checkpoints.
  Profile 55 retains its original manifest, named references, Code framing, execution
  behavior, checkpoints and schedules. Add no grammar, opcode, record family, Value tag
  or resumption phase.
- **ARRSTR-QUAL-1** Qualify the manifest and native guest tuple separately.
  Inventory and replay all original variants selected by the pinned strict runner under
  `test/built-ins/Array/prototype/toString/`, the typed-array `prototype/toString.js`
  and `prototype/toString/` cases, and `TypedArray/prototype/join/`.
  Preserve original sources, harness, flags, include lists, exclusions and denominators.
  Record unchanged profile-55 controls and before/after cases that require the newly
  reachable methods. Keep analytical probes and directed locked-realm witnesses separate
  from official Test262 outcomes. Classify setup failures and independent unsupported
  capabilities by their actual cause.
  Report applicable failures attributable to this slice as qualification failures.
  This development candidate does not assert support for every TypedArray case, Proxy,
  mutable intrinsics or BigInt ToObject. A borrowed call with a BigInt receiver remains a
  release dependency on the genuine BigInt wrapper described in the
  [Array compatibility frontier](../holes/array-compatibility-frontier.md).

## Candidate native tuple

| Field | Development candidate |
| --- | --- |
| Script profile | 56 (`ArrayPrototypeToString56`) |
| Header after PIGIRON including NUL | `02 00 38 00 01 00 00 00 00 00 00 00` |
| Wire and goal | Wire 2, Script 1, reserved zero |
| Base checkpoint and schedule | `56`, `pigiron-script-work-56` |
| Consumer invocation checkpoint and schedule | `56+consumer-invoke-1`, `pigiron-script-work-56+consumer-invoke-1` |
| Realm manifest | `locked-realm-bootstrap-v25` |

Select the tuple explicitly on a fresh native group.
Browser enrollment requires separate evidence.

## Vectors

| Check | Guest witness and expected outcome |
| --- | --- |
| Standard Array method | Empty, populated and sparse arrays agree with inherited comma-join. Nested arrays select their own Array method during normal coercion. Borrow on ordinary receivers, including null-prototype and function receivers, and check null and undefined TypeErrors. |
| Lookup and Call | Record one inherited getter on the original receiver, followed by one call with zero arguments and the same receiver. Return a fresh object and a non-String primitive unchanged. Throw distinct getter and call sentinels and observe neither fallback nor speculative length reads. |
| Intrinsic fallback | Use absent and noncallable join values, including BigInt data. Give the receiver an own throwing `toString` and a recording Symbol.toStringTag getter. The result uses the tag and never consults the shadowing method. Test tag-getter throws and absence of tag lookup when join is callable. Test admitted boxed primitive fallback tags. |
| Typed alias | Compare the two owner descriptors, the inherited Uint8Array method, and the extracted reference across compartments. Borrow the alias on an ordinary object with a custom join. Compare default Uint8Array output on empty, populated and offset views and an instance with its own custom join. |
| Typed Join ordering | A bad receiver with a recording or throwing separator fails before any hook. A genuine empty view still converts. A shadowing length getter does not run. A separator getter mutates a view byte, returns lone-surrogate units and records its string hint. Ascending reads see the new value and exact view offsets. |
| Bounds and rollback | Use a 100 MiB view with distant sparse pages, observed read counters, and controlled fuel. A guaranteed oversized result stops after separator conversion with zero backing-page reads, and a throwing separator wins. Check exactly 65,536 units, the next unit caused by a byte’s decimal width, and insufficient fuel before a byte read. Reenter via a getter or separator and force a later resource stop after guest writes, jobs and output. Compare preturn and post-failure state and retry from the same checkpoint. |
| Retention | Reopen the genuine 55 tuple and compare retained method and join observations. Reopen and transfer 56 extracted and bound references, including the shared alias, in base and consumer histories. Independently reject unregistered alias names, altered formats and cross-profile references. |

## Retained profile observations

Standalone strict native profile-55 probes with the existing adapter established
that `Array.prototype` has no own `toString`.
`[1, 2].toString()` returns `"[object Array]"` through Object.prototype and
`[1, 2].join()` returns `"1,2"`.
A profile-55 Uint8Array with bytes 1 and 2 has no `join` and inherits the
`"[object Uint8Array]"` result.
The adapter reports `unimplemented` for native
`Object.prototype.toString.call(1n)` and
`Array.prototype.reduce.call(1n, (x, y) => x, 0)`.
These directed observations are separate from official Test262 results.

The pinned Array method folder has 11 originals.
It includes the Sputnik `S15.4.4.2` group, a Boolean receiver witness,
a nonconstructibility witness and three descriptor checks.
The original noncallable-join case first deletes Object.prototype.toString and
also uses other unadmitted capabilities. A locked directed test can exercise its
fallback semantics using an own shadowing method and a Symbol.toStringTag getter.
Retain the original test and record its actual outcome separately.

## Decisions

[Opt-in native successor and inherited boundaries](../decisions/array-prototype-to-string-admission.md).

## Implementation evidence and remaining scope

The [native method tests](../../tests/array_prototype_to_string.rs) exercise generic and
typed dispatch, output bounds, metering and rollback.
The [native checkpoint tests](../../tests/array_string_checkpoint.rs) compare both tuples
through uninterrupted execution, a fresh SQLite process and logical checkpoint transfer.
The [predecessor fixture](../../tests/support/array-string55/README.md) replays profile 55
with its original work charge and syscall batch.
The [Test262 ledger](../registries/array-string-test262.md) records the pinned strict
cases and the separate diagnostic.
The browser fixtures `array-string` and `consumer-invoke-array-string` exercise
SQLite and IndexedDB transfer in both directions with the same release Wasm build.

## Open questions

Full ToObject coverage depends on the genuine BigInt wrapper and prototype.
