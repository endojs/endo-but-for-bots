---
id: script-boxed-scalars
kind: registry
target: rust
depends: [script-bitwise, script-math, script-string-objects, script-symbols, script-bound-functions, script-object-methods, heap-point-records, intrinsic-manifest-v10, number-radix-text]
affects: [LANG-PROFILE-1, LANG-OBJECTS-1, AOT-LINK-1, AOT-RESTART-1, HEAP-EXECUTION-1, METER-SCHEDULE-1, METER-BOUNDARY-1, TURN-REPLAY-1, BROWSER-PARITY-1, TEST262-SELECT-1, TEST262-RUN-1]
---

# Boxed Number and Boolean core

Extend [profile 22](script-bitwise.md) with the [Number] and [Boolean] constructors,
their ordinary wrappers, scalar prototype methods, and Number constants and predicates.

| Profile and artifact ABI | Wire version | Goal | Required mask | Checkpoint | Work schedule | Manifest |
| --- | --- | --- | --- | --- | --- | --- |
| Boxed Scalars (23) | 1 | 1 | 8388607 | 23 | `pigiron-script-work-23` | `locked-realm-bootstrap-v10` |

Require exactly feature bits zero through twenty-two. Header offsets 10 and 16
carry hexadecimal bytes `17 00` and `ff ff 7f 00` respectively. Select on a
fresh group at an administrative safe point. Require exact tuple agreement
through compilation, admission, grants, checkpoint open and transfer. Use the
existing intrinsic-name reference encoding and validate names against the
selected manifest, including rejection of v10 additions under older tuples.
Preserve all predecessor tuples and meaning. There are no grammar, instruction,
Value, or operand role additions.
The [consumer delivery registry](consumer-message-delivery.md) specifies the extended
checkpoint format for invoking a retained Promise resolver with a typed reply.

This increment leaves BigInt, Number.parseFloat, Number.parseInt,
Number.prototype.toExponential, toFixed, toLocaleString and toPrecision as release
targets. No stubs or ambient host delegates are installed. Class, Reflect.construct
and additional realm capabilities retain their independent dispositions.

## Calls, construction and boxing

For a Number call or construct, use +0 if no argument was supplied. Otherwise
apply the inherited shared ToNumber operation once to the first argument.
This is equivalent to the ES2025 Number constructor's ToNumeric path over the
admitted domain. An explicit undefined produces NaN. Preserve signed zero and
canonical NaN, Symbol TypeError, number hint, operation order, guest callbacks,
and abrupt completion. BigInt's explicit conversion exception belongs to its
future profile. Boolean uses ToBoolean on the first argument or undefined and
runs no coercion hooks. Objects are truthy, including wrappers of false, ±0 or NaN.
A call returns the primitive and ignores the supplied receiver.

A construct performs that conversion before the ordinary constructor prototype
lookup. Get the effective NewTarget's prototype once and use it if it is an
object. Otherwise use that NewTarget's realm's corresponding intrinsic prototype,
shared by the admitted compartments. Preserve the bound-function NewTarget
substitution rules and throws during lookup. Allocate a fresh extensible ordinary
object with the selected prototype and its immutable NumberData or BooleanData.
The constructor and prototype are shared within a locked Realm, whereas wrappers
are ordinary heap objects with their own identity and property/prototype state.

ToObject, including Object called or constructed under its existing identity
rule, produces a fresh wrapper for each Number or Boolean primitive conversion.
Use the same boxing behavior wherever an admitted operation needs a materialized
object, for example Array.prototype.map passing its object receiver to a callback.
A primitive member Get or Set uses the relevant intrinsic prototype as its
lookup start, without allocating a wrapper, and keeps the original primitive as
receiver. Preserve strict Set failure, inherited setter invocation and accessor
receiver identity. Operations that merely inspect own descriptors or keys of
a boxed scalar observe an empty own surface without allocation. Truthiness,
strict equality, Map key identity and nullish dispatch keep their existing rules.

Both valueOf methods accept the matching primitive, matching branded ordinary
wrappers and the respective canonical prototype itself. Boolean.prototype.toString
uses the same Boolean check and returns `"true"` or `"false"`. Test brand
independently of prototype, properties and constructor identity. Reject wrong
brands without querying guest properties or attempting coercion. For
Object.prototype.toString, use the Number or Boolean default tag for the
corresponding brand or primitive. Perform Symbol.toStringTag lookup using
the ToObject receiver, including a wrapper if an accessor can observe it. A
String result replaces the default tag. Preserve abrupt completion. A forged
prototype does not affect the default tag. Number/Boolean objects participate in the inherited ToPrimitive protocol
using the actual method properties, including overrides and exact thrown values.
No slot shortcut replaces that protocol.

Number.prototype.toString first reads thisNumberValue. An omitted or undefined
radix selects 10. Otherwise apply ToIntegerOrInfinity, including guest coercion
and its abrupt effects. Throw RangeError outside 2–36, including either infinity.
Run the radix check for NaN, both zeros and infinities as well. Then run
[Number radix text](../nodes/number-radix-text.md). String-hint conversions use
ordinary method lookup and thus reach this same native formatter.

The four Number predicates inspect only the first argument's primitive type.
Missing, Object, and other non-Number arguments return false without callbacks.
isFinite tests finiteness, isInteger tests finiteness and integrality, isSafeInteger
additionally checks absolute value ≤ 2^53 − 1, and isNaN tests NaN.
Both zero signs count as finite, integral and safe.

## Checkpoint and bounded work

At the existing object metadata point, encode Boolean as exactly `0x12` followed
by `0x00` or `0x01`; encode Number as exactly `0x13` followed by eight
big-endian binary64 bytes. Existing object metadata tags end at `0x11`. Reuse the existing canonical NaN and signed-zero rules.
The tags are metadata values, not new key prefixes. The point has no object
edge beyond the object's ordinary separate prototype and descriptor records.
The intrinsic slots are manifest metadata, never heap wrapper records.
Treat wrong widths, invalid Boolean bytes, noncanonical NaNs and predecessor
use as store corruption, including during logical transfer and on cold access.
No side points, synthetic own keys or new tracing edges are added.
An explicitly stored null prototype remains null on reopen. A malformed edge
must fail through the inherited store channel.

Use inherited native call/construct, heap allocation, prototype and descriptor
work. Charge one before attempting scalar constructor conversion (including
the omitted case), plus existing ToNumber work where used. Charge one before
a receiver brand check, regardless of primitive, intrinsic, valid stored box,
or invalid receiver, plus inherited metadata read work when a heap object
must be examined. Charge one per Number predicate application. Charge one
before attempted non-undefined radix conversion plus inherited ToNumber work,
then the [formatter debit](../nodes/number-radix-text.md#contract) before invoking its kernel. Apply existing
String allocation/write work after formatting. The formatter and slot access
introduce no suspension points or guest callbacks. Existing async frames can
retain the wrapper, a bound method and an independent alias. Quota or fuel
failure rolls back staged allocation, globals, output and the input frontier.

## Acceptance

Check omitted vs explicit undefined, Symbol failure and exact throws, both
zeros, NaN, object truthiness and all four predicates without coercion.
Trace Number conversion before effective prototype lookup, including a bound
constructor. Check primitive and boxed method calls, fresh Object boxing, generic
array callbacks, absent own keys, constructor and prototype descriptors, wrong
brands, forged prototypes, custom tags and a valid box with changed prototype.
Exercise String conversion, numeric coercion, unary and binary operators, and
property-key conversion against boxes with explicitly installed overrides.
Verify that assigning to a frozen inherited method still throws and explicit
own definition still succeeds.

Persist mutable, hardened and null-prototype wrappers, aliases, captured methods,
Map keys and a wrapper across an Await in separate SQLite processes. Compare
exact Number bits, object and method identity, committed effects and fuel against
an uninterrupted native control.
In the extended format, let a fresh SQLite process deliver an external Number to a retained
resolver. Have the resumed continuation read a stored wrapper and format the reply in an
admitted radix. Check the exact bytes, profile 23 resolver schedule and checkpoint frontier. Reject malformed metadata and a predecessor
header relabel. Exhaust immediately before conversion, allocation and formatting
and replay at the exact budget. Compare the formatter debit against its input
bit and radix formula, including subnormal leading exponents and radix ten. Transfer the same checkpoint between supported
targets under the existing release parity requirement. Use the separate
[official Test262 shard](boxed-scalars-test262.md) for native qualification.

[Number]: https://262.ecma-international.org/16.0/#sec-number-objects
[Boolean]: https://262.ecma-international.org/16.0/#sec-boolean-objects
