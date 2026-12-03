---
id: bigint-guest-objects
kind: behaviour
target: rust
world: open
prefix: BIGINT-OBJECT
depends: [bigint-guest-arithmetic, bigint-integration-roadmap, bigint-representation, array-prototype-to-string, reflect-call, fuel-balance, intrinsic-manifest-v26]
sources: [upstream:ecma262-bigint-objects, upstream:ecma262-tobigint-and-string-integers, upstream:ecma262-number-explicit-bigint, upstream:ecma262-bigint-width-toindex, upstream:ecma262-object-constructor-boxing, upstream:ecma262-array-string-to-object, upstream:ecma262-bigint-primitive-getv, upstream:ecma262-bigint-radix-text, upstream:ecma262-integrity, upstream:hardenedjs, upstream:test262-interpretation]
---

# Native BigInt objects and explicit conversion

## Contract

Admit a real BigInt ordinary wrapper with durable identity and immutable internal BigInt data.
Expose the protected BigInt constructor and its complete ECMAScript 2025 own method set.
Complete the existing explicit Number conversion for BigInt inputs, including BigInt wrappers
that supply a BigInt during coercion.
The candidate uses the existing canonical BigInt primitive representation, rejects new
constructor use of BigInt, and completes admitted paths that require boxing or primitive lookup.
It inherits the deterministic realm without Intl and the existing String and BigInt capacity
limits.
ECMA-402, BigInt.parseInt, new operators, BigInt binary views, Proxy, and JSON are outside
this candidate.

## Requirements

- **BIGINT-OBJECT-BOX-1** ToObject of an admitted BigInt primitive creates a fresh ordinary
  object with the canonical BigInt.prototype and an immutable [[BigIntData]] value equal
  to the primitive. The new instance is extensible before guest integrity operations and
  initially has no own properties. Repeated observable conversions create distinct wrapper
  identities. Unchanged object inputs preserve identity. Use the same conversion for
  `Object(1n)`, `new Object(1n)` with Object as the effective new target, and existing
  borrowed built-ins that actually call ToObject, including Array methods.
  Use genuine boxing on other admitted ToObject paths such as the array-like
  source branch of TypedArray.set.
  Retain Object's distinct-new-target branch, which creates an ordinary instance with
  the prototype selected by the approved constructor algorithm and ignores its value argument.
  For direct primitive property access and subsequent ordinary method dispatch, model
  GetV using the canonical prototype and retain the original primitive as the receiver
  for any accessor. A lookup-only wrapper with no observable identity need not be allocated.
  Preserve the separate strict assignment, primitive integrity, and reflection rules.
  ECMAScript operations that require an actual Object, such as Reflect.ownKeys,
  Object.defineProperty, and branded TypedArray operations, continue to reject primitives.
  Complete the existing Object reflection paths that allow a primitive, including
  getPrototypeOf, keys, own-property predicates, and own descriptor reflection.
  Real wrappers use ordinary own descriptors, prototypes, enumeration, integrity, and harden.
- **BIGINT-OBJECT-BRAND-1** ThisBigIntValue yields the primitive itself or the immutable
  internal slot on a real wrapper, regardless of its current prototype or own properties.
  An ordinary lookalike, the canonical BigInt.prototype, and a different wrapper brand
  throw TypeError. Neither property lookup nor coercion can fabricate the brand.
  BigInt.prototype is an ordinary, frozen root object, with Object.prototype as parent
  and no [[BigIntData]]. Object.prototype.toString operates through its existing
  Symbol.toStringTag lookup, so the inherited tag says BigInt without creating a brand.
  Without a string tag the fallback builtin tag is Object, even for a BigInt wrapper.
  Ordinary instanceof follows prototypes independently of the internal slot.
- **BIGINT-OBJECT-CALL-1** BigInt's normal call performs ToPrimitive with number hint once.
  For a Number result, convert its exact represented integral binary64 value into the
  corresponding BigInt, including both signs of zero as canonical zero. Nonintegral,
  NaN and infinite Numbers throw RangeError. Decode or otherwise exactly recover the
  sign, significand and exponent without a decimal round trip or machine-width saturation.
  For other primitives apply ToBigInt. BigInt passes through, Boolean maps to 0n or 1n,
  undefined, null and Symbol throw TypeError, and String uses StringIntegerLiteral with
  invalid input yielding SyntaxError. Empty or ECMAScript-whitespace-only input yields
  zero. Accept decimal signs and leading zeros and unsigned binary, octal and hexadecimal
  prefixes. Reject numeric separators, literal suffixes, fractional or exponent notation,
  invalid digits and signs on nondecimal forms. All ordinary coercion hooks preserve
  effect and throw identity.
  BigInt implements [[Construct]] for IsConstructor and lawful use as an independent
  NewTarget, but its own construct entry throws TypeError before any argument coercion.
  Direct `new BigInt`, Reflect.construct targeting BigInt, and a derived `super` into
  BigInt have this behavior. Invoking it as an alternative NewTarget of another
  constructible function uses that function's ordinary creation rules.
- **BIGINT-OBJECT-STATIC-1** asIntN and asUintN ignore their receiver. Convert bits via
  ToIndex before any coercion of the second argument. ToIndex truncates after implicit
  ToNumber and checks the mathematical interval 0 through 2**53−1. Negative or infinite
  values beyond this range throw RangeError. A value such as −0.5 truncates to zero.
  Number, Symbol and BigInt inputs take the
  established ToNumber route for bits. Then apply ToBigInt to the second argument,
  including when bits is zero. In this route Number primitives throw TypeError.
  asUintN returns the nonnegative residue modulo 2**bits. asIntN returns its signed
  two's-complement interpretation, or canonical zero at width zero.
  Compare the requested width to the exact operand width and capacity before narrowing
  to a machine index. When the canonical result equals the original operand or zero,
  avoid constructing a wide modulus or buffer. Compute a bounded residue from selected
  low bits, and use a proven lower bound before rejecting an oversized result.
  A valid wide bits argument alone is not a resource error.
- **BIGINT-OBJECT-TEXT-1** valueOf returns ThisBigIntValue. toString validates the same
  receiver before looking at radix. Undefined selects 10. Otherwise use
  ToIntegerOrInfinity via ordinary implicit ToNumber and accept only 2 through 36.
  Return exact lowercase digits, a leading minus only for negative values, and no other
  leading zeros. A throwing radix conversion wins before rendering. Invalid range throws
  RangeError after coercion. A BigInt or Symbol radix throws TypeError.
  Preserve the existing exact decimal path at radix 10 and meter other rendering work.
  The separate canonical toLocaleString validates the same brand and returns invariant
  decimal text under the locked no-Intl regime. It ignores both reserved parameters
  without coercion and never delegates to a mutable toString property or host locale.
- **BIGINT-OBJECT-NUMBER-1** Existing Number call and construction use ToNumeric with
  ordinary number-hint conversion. Convert a BigInt result to binary64 by rounding the
  exact mathematical value to nearest, ties to even, with signed Infinity for overflow.
  Reuse exact magnitude bits and discarded-bit evidence when rounding.
  Use existing NumberData allocation and effective newTarget behavior after conversion.
  Number predicates, unary plus, implicit ToNumber, and existing mixed-operand rules
  retain their individual semantics. In particular, implicit conversion of a BigInt
  continues to throw TypeError.
- **BIGINT-OBJECT-MANIFEST-1** Propose cumulative manifest v26, adding canonical identities
  `BigInt`, `BigInt.asIntN`, `BigInt.asUintN`, `BigInt.prototype`,
  `BigInt.prototype.toLocaleString`, `BigInt.prototype.toString`, and
  `BigInt.prototype.valueOf`, for 229 total identities in UTF-8 byte order.
  Add the protected BigInt global with the existing frozen intrinsic-global policy.
  BigInt has Function.prototype and native call, a TypeError construct entry, and frozen
  descriptors `length` (1), `name` (BigInt), `prototype`, `asUintN`, `asIntN`.
  The static methods have length 2. Prototype own keys are constructor, toLocaleString,
  toString, valueOf, and the existing well-known Symbol.toStringTag with value BigInt.
  The three prototype methods each have length 0.
  All five methods have Function.prototype, native call, absent construct, and frozen
  length and name. All new objects are nonextensible, and none carries a manifest
  scalar slot. All owner descriptors are frozen. Canonical identities are shared across
  compartments of the isolate. Lift every v25 identity and recipe without modification
  apart from the added global in the proposed manifest.
- **BIGINT-OBJECT-STATE-1** Store wrapper identity with a bounded fixed header and an
  independently addressed immutable canonical BigInt value record. A proposed encoding
  is Heap object header byte `22` and an Execution key
  `script-bigint-wrapper/` followed by its nonzero eight-byte big-endian object identity.
  The companion body is exactly one value with the existing `0d` tag and canonical
  signed-magnitude payload. Allocate the two records atomically within existing delivery
  staging. The ObjectType/header read does not materialize the payload.
  ThisBigIntValue uses the exact wrapper's selected companion; a missing, wrongly typed,
  oversized, or noncanonical companion is corruption.
  Typed export and import validate both directions of header and companion ownership
  and the allocation frontier. Reject orphan bodies, duplicate or bad addresses, and
  successor-only brands, payload records, or native names under predecessor tuples.
  Existing ordinary descriptor and prototype writes cannot change the internal slot.
  Retain identities and aliases through native and browser transfer and fresh-process
  restart. Canonical intrinsic references use the inherited name-backed Value codec.
  The companion is an owned record with no outgoing guest reference. This storage
  addition does not authorize reclamation for a newly admitted tuple.
- **BIGINT-OBJECT-WORK-1** Retain the existing native entry, coercion, call, reentry,
  and exact-read failure boundaries. Charge selected widths before boxed slot copying
  or decoding; do not enumerate records to test a brand. On writing a wrapper, admit
  its full payload and selected address work before staging.
  Use the inherited inclusive 131,072-byte payload limit and 65,536 UTF-16-unit String
  limit. For StringIntegerLiteral, account for validation and conversion separately
  and avoid unmetered partial parsing or repeated work. Preserve SyntaxError for validly
  funded malformed input. Charge conversion and rendering before scratch allocation
  and before each planned pass, with a conservative charged bound on work and scratch.
  Width operations may preflight using the actual canonical output width or a
  mathematically proven lower bound. They must not allocate proportionally to an
  unbounded requested exponent. Preserve the existing Resource outcomes
  `bigint-magnitude-bytes` and `string-code-units` where those limits apply.
  Apply the exact debits in the [profile 57 work registry](../registries/bigint-object-work.md).
  Qualify the unchanged charged schedule across native and browser execution.
  A fuel, resource or host stop remains outside guest catch and rolls back delivery,
  including effects already staged during operand coercion. An ordinary guest throw
  preserves existing catch and turn semantics.
- **BIGINT-OBJECT-QUAL-1** Use original pinned Test262 strict cases that exercise the
  BigInt global, constructor, asIntN/asUintN, prototype methods and cross-feature boxing.
  Preserve the runner, harness, exclusions and denominators. Treat future proposal cases,
  ECMA-402 and unrelated locked metadata demands as separate from admitted execution.
  Keep directed locked-realm evidence separate from official outcomes. Demonstrate
  exact fuel and one-credit-short replay, retained profile 56 behavior, and byte-for-byte
  interchange of both candidate tuples. An applicable behavioral failure blocks the
  candidate qualification.

## Retained profile observations

Directed strict native profile-56 probes still complete primitive BigInt arithmetic.
The same adapter reports an absent BigInt global, a ReferenceError for BigInt(1),
and an unimplemented outcome for Object(1n), Object.getPrototypeOf(1n),
primitive valueOf and radix toString, borrowed Object and Array toString, and Number(1n).
These observations identify successor reachability, separately from official Test262.

The pinned BigInt constructor witness expects IsConstructor to return true even
though constructing BigInt throws.
The pinned BigInt.parseInt absence case makes the proposal boundary explicit.

## Candidate native tuple

| Field | Development candidate |
| --- | --- |
| Script profile | 57 (`BigIntObjects57`) |
| Header after PIGIRON including NUL | `02 00 39 00 01 00 00 00 00 00 00 00` |
| Wire and goal | Wire 2, Script 1, reserved zero |
| Base checkpoint and schedule | `57`, `pigiron-script-work-57` |
| Consumer invocation checkpoint and schedule | `57+consumer-invoke-1`, `pigiron-script-work-57+consumer-invoke-1` |
| Realm manifest | `locked-realm-bootstrap-v26` |

Use explicit admission rather than changing the incumbent tuple or its schedule.
The candidate adds a wrapper brand and companion record, with no new Value,
opcode, syntax or resumption phase.
Browser enrollment and production release require their own qualification.

## Vectors

| Check | Witness and expected observation |
| --- | --- |
| Real boxing | `Object(1n) !== Object(1n)`, prototype is BigInt.prototype, zero initial own keys, and a wrapper can become nonextensible without losing its data. Verify `new Object(1n)`, Object.prototype.valueOf on a primitive, and the distinct new-target Object path. |
| Brand and prototype | Primitive valueOf works. BigInt.prototype.valueOf(), Object.create(BigInt.prototype), and a Symbol wrapper passed to the borrowed method throw. Remove a real wrapper's prototype then apply both borrowed methods. Its slot still succeeds, while Object.prototype.toString falls back to Object. |
| Admitted routes | `Object.getPrototypeOf(1n)` sees BigInt.prototype, Object.keys and own descriptors see an empty wrapper, and Reflect.ownKeys rejects the primitive. Array callback receivers are real wrappers retaining exact values. Borrowed Array toString follows ToObject and the inherited BigInt tag. |
| Constructibility | Test new BigInt with a throwing coercion getter and prove it never runs. `Reflect.construct(F, [], BigInt)` yields the ordinary object selected by F with BigInt.prototype; it does not acquire the brand. An extends declaration alone succeeds, while its default super call throws. |
| Input and roundoff | Test empty and Unicode-trimmed String, `"+001"`, `"0O17"`, forbidden signs and separators, booleans, Symbol, NaN, Infinity, fraction, both zero signs, and exact large integral Numbers. Round BigInt halfway above 2**53 to an even Number and repeat with a negative value and overflow. Preserve exact hook throws and the one ToPrimitive call. |
| Width limiting | Observe bits coercion before value including at zero. Use width 2**53−1 and a small positive input, a small signed input, and a negative unsigned result requiring impossible output. Verify overflow after coercion rather than treating the width itself as invalid. |
| Radix and locale | Compare known digits in radices 2, 3, 10, 16, 35, and 36; use fractions, Symbol and BigInt radix input, a throwing getter with a wrong receiver, and an output exactly at and beyond the String cap. No locale-argument hooks run, and the two canonical text methods are distinct. |
| Replay | Save two distinct equal-valued wrappers, an alias and extracted/bound methods. Reopen and transfer base and consumer tuples across native and browser, including a large payload and zero. Compare identities, exact work and effects; one-short rolls back. Reject malformed, orphan, oversized and profile-substituted bodies. Test a genuine profile 56 checkpoint retaining the lack of the new names and boxing path. |

## Decisions

[Admit the coherent BigInt object surface](../decisions/bigint-guest-objects-admission.md).

## Open questions

Independent manifest generation and native and browser qualification are pending.
The BigInt operator, JSON, Proxy, typed-array, and ECMA-402 exclusions remain distinct.
