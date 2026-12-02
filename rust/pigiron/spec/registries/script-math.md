---
id: script-math
kind: registry
target: rust
depends: [script-object-methods, script-bound-functions, script-reflection-keys, intrinsic-manifest-v7, heap-point-records, fuel, test262]
affects: [LANG-PROFILE-1, LANG-OBJECTS-1, INTRINSIC-LIBRARY-1, HEAP-RECORDS-1, METER-SCHEDULE-1, METER-NATIVE-1, METER-BOUNDARY-1, BROWSER-PARITY-1, TEST262-SELECT-1, TEST262-RUN-1]
---

# Deterministic Math constants and exact operations

Use the pinned ES2025 [Math object][math], [ToNumber][number], [GetMethod][method], [ToUint32][uint32]
and [Number rounding][number-values], with the existing
[Hardened JavaScript confinement model](../upstream/hardenedjs.md) and
[PigIron Realm policy](../decisions/realm-capabilities.md).

| Script profile and artifact ABI | Wire version | Goal | Required feature mask | Checkpoint format | Work schedule | Intrinsic manifest |
| --- | --- | --- | --- | --- | --- | --- |
| Exact Math (17) | 1 | 1 | 131071 | 17 | `pigiron-script-work-17` | [`locked-realm-bootstrap-v7`](../nodes/intrinsic-manifest-v7.md) |

Require feature bits zero through sixteen.
Select the successor at an administrative safe point in a fresh group.
Inherit profile 16 grammar, instructions, continuation formats and existing intrinsic
identities. Require profile agreement through compilation, grants, reopen and transfer.
Math dispatch needs no new opcode or native instance, and its numeric result uses the
existing canonical Number Value.
Each predecessor retains its own protected names and binding behavior, including any
guest global named Math already persisted in that history.
A profile 17 group uses the shared nonextensible Math object and own frozen Math global
recipe of the new manifest. Initial global creation, protected-name resolution and
endowment checks retain their existing rules using that manifest.

## Coercion and exact results

Evaluate callee, receiver and call arguments in the inherited call order.
All methods ignore the receiver; borrowing does not impose a brand check.
A unary method converts only its first argument, or undefined when omitted.
Imul converts its first and second arguments in that order, substituting undefined
for either missing argument. Extra argument expressions still evaluate in the caller.
Max and min convert all arguments with ToNumber, left to right, before their reduction
has an observable outcome. A successful conversion to NaN or an infinity cannot skip
a later conversion. The first abrupt conversion propagates exactly and prevents
every later conversion. This applies even after an earlier NaN and when the argument
comes from a native or guest accessor, spread, apply or bind.
A streaming reducer can retain a NaN flag and running extremum without allocating an
array or coerced list. It applies the same charges and result timing.

Use the shared ToNumber and ToPrimitive with the number hint.
For an Object, use GetMethod on its Symbol.toPrimitive property, with ordinary
receiver and inherited accessor behavior. A result of null or undefined selects the
ordinary fallback, whether the property is missing or explicitly produces that result.
A nonnullish noncallable result throws TypeError without fallback.
Call a retrieved callable with the original object as receiver and one argument,
the exact string `"number"`. A primitive result proceeds to ToNumber. An Object
result throws TypeError without fallback, including an admitted native object result.
A lookup or call that throws propagates the original guest value and prevents fallback.

OrdinaryToPrimitive looks up valueOf and then toString, in that order.
For each lookup, skip a noncallable result, or call a callable with the original
object as receiver and zero arguments. Accept the first primitive return. An Object
return advances to the next candidate. If no primitive is returned, throw TypeError.
Once a primitive is accepted, a subsequent ToNumber TypeError, such as for Symbol,
does not try another candidate. All lookup and call throws propagate unchanged.
Run the same StringNumericLiteral conversion for exact UTF-16 inputs as elsewhere
in this profile. Symbols and, when admitted, BigInts cause the ES ToNumber TypeError.
The integer conversion in clz32 and imul does not introduce ToNumeric or BigInt
coercion. Return canonical NaN in the existing encoding and preserve both zero signs
in Values and persistence.

| Operation | Exact result after required conversions |
| --- | --- |
| abs | Preserve NaN. Clear the sign of zero, infinities and other Numbers. |
| ceil | Return integers, NaN and infinities unchanged, including both zeros. Round other Numbers toward positive infinity. Values from −1 exclusive to −0 exclusive give −0. |
| clz32 | Convert with ToUint32, then count zero bits before the first one of the 32-bit word. Zero gives 32. |
| floor | Return integers, NaN and infinities unchanged, including both zeros. Round other Numbers toward negative infinity. Positive fractions below 1 give +0. |
| fround | Preserve NaN, signed zeros and infinities. Round directly from binary64 to binary32 with roundTiesToEven, then return the exact binary64 representation of that result, including sign at underflow. |
| f16round | Preserve NaN, signed zeros and infinities. Round directly from binary64 to binary16 with roundTiesToEven, then return its exact binary64 representation. A rounded binary32 intermediate must not cause double rounding. |
| imul | ToUint32 each operand. Return the low 32 bits of their product interpreted as a signed two's-complement integer and represented exactly as Number. A zero result is +0. |
| max | Empty input gives −∞. If any conversion yields NaN and all complete normally, give NaN. Otherwise return the mathematically greatest input, ordering +0 above −0. |
| min | Empty input gives +∞. If any conversion yields NaN and all complete normally, give NaN. Otherwise return the mathematically least input, ordering −0 below +0. |
| round | Return integers, NaN and infinities unchanged, including both zeros. Choose the nearest integer, preferring the larger integer on a tie. Return −0 from −0.5 inclusive to −0 exclusive and +0 for positive values below 0.5. |
| sign | Return NaN and both zeros unchanged. Return −1 for negative Numbers and +1 for positive Numbers, including the corresponding infinities. |
| sqrt | Return NaN, both zeros and +∞ unchanged. A negative nonzero input, including −∞, gives NaN. For a positive finite input return the binary64 rounding of its exact real square root, ties to even. |
| trunc | Return integers, NaN and infinities unchanged, including both zeros. Drop fractional digits toward zero; a nonzero magnitude below 1 gives a zero with the original sign. |

ToUint32 truncates finite Number input toward zero and reduces modulo 2^32; it maps
NaN, both zeros and infinities to +0. Apply the modulo to the full finite binary64
domain, including Numbers outside the signed or unsigned 32-bit or 53-bit ranges.
Do not use a saturating cast or safe-integer restriction as the reduction.
Round against the original input; adding a rounded 0.5 before floor can select the
wrong result. For sqrt require either a target instruction with the specified
binary64 rounding or a verified deterministic fallback with the same fixed-width
result. No approximate host sqrt fallback is part of the contract.
Use no ambient entropy, clock, locale, process, platform math approximation or
guest authority other than the ordinary explicitly invoked conversion methods.

The installed exact methods are the 13 nonrandom methods whose ES2025 algorithms
specify their full numeric results without an implementation-approximated branch.
The remaining methods require a portable deterministic reference within their
allowed ECMAScript results: acos, acosh, asin, asinh, atan, atanh, atan2, cbrt, cos,
cosh, exp, expm1, hypot, log, log1p, log10, log2, pow, sin, sinh, tan and tanh.
Cbrt, hypot and pow belong in that work even though they are not all
transcendental functions. Their special cases are specified, but do not justify
installing incomplete built-ins. Pow shares requirements with Number exponentiation.
The [release inventory](intrinsic-release.md) keeps these methods in scope.
Math.random is omitted under the existing ambient-authority policy, rather than
through a new numeric choice.

## Dispatch, persistence and cost

Canonical Math functions enter the ordinary native-call path and use the existing
immutable native name reference. The graph supplies identities and exact frozen
descriptors before an operation reads the heap. An ordinary Number call allocates
no guest object or checkpoint state and triggers no heap point read after dispatch
has selected a canonical function and all inputs are Numbers. Creation of Realm
globals follows the existing graph recipe and provisioning budget. Persisted guest
aliases, bound wrappers and closure captures retain their original canonical
intrinsic identity; the exact name is decoded against the saved profile when used.
Reject unknown or future names with the inherited invalid-reference outcome.
A predecessor image rejects Math and Math method native references even if encoded
using the otherwise admitted native name tag.
Cold reopen does not scan the intrinsic graph on disk or materialize unrelated
instance data. Existing native-value demand reads and endowment validation apply.

Inherit call and operand preparation charges. Pay one credit before each required
conversion attempt, then the ordinary ToNumber charges for that value, including the
existing UTF-16 group charge for a String and inherited callback/lookup costs.
A missing required argument pays the same conversion credit for the default undefined.
For fixed-arity methods, pay one fixed-width kernel credit after conversions complete
and before numeric work and returning the result. It is also paid on NaN, infinity
and signed-zero paths. The integer and float kernels work on bounded-width words.
No charge depends on whether a target uses a native instruction or a bounded fallback.

For max and min, use one kernel credit before attending to each successfully converted
Number, including any NaN, and no per-result debit.
The reducer's update has no guest effect and may stream after each conversion.
A failed conversion pays its attempted conversion and inherited work, but no kernel
credit for that element. Empty min/max pay only normal dispatch.
No separate Math arity cap is needed: retain the bounds of the caller's inherited
argument-list, spread, apply, bound and invocation machinery. Reduction state is fixed
size. The prescribed ordering still applies when conversion callbacks reenter Math.
An ordinary guest throw keeps earlier authorized callback effects under the caller's
protected-region semantics. A resource stop or failed debit rolls back staged point
updates and output under the ordinary delivery rule, including any callbacks already
run. Exact retry starts from the prior committed frontier.
Use the same logical debit and bit-level results on Memory, SQLite, and Wasm.
The initial integration priority is native; require Wasm execution and import parity
before reporting those paths as verified.

## Acceptance and conformance

- Verify the corpus checkout revision is
  [`380d42b73e4b386bdd4364655ca130b03c3ba735`][test262] before deriving the selected paths
  or reporting results, including `test/built-ins/Math/f16round/`.
  Run unmodified native strict Test262 cases from the member directories under
  `test/built-ins/Math/` for each installed operation and constant. Include the Math
  root cases `prop-desc.js`, `proto.js` and `Symbol.toStringTag.js` under that same
  directory. Report exact strict case identities and outcomes. At this pin the
  five f16round cases carry the Float16Array feature tag. Assess their actual
  use of companion APIs and includes rather than filtering the directory by that
  tag alone. In particular, value-conversion.js calls Math.f16round and uses the
  byteConversionValues.js data and Array.prototype.forEach.
  Maintain the per-case lockdown distinction between mutable ES primordial
  method/global flags and frozen installed flags.
  Do not exclude a whole method directory for its descriptor probes. Preserve
  existing denominator and disposition for independently unsupported features.
- The existing [property helper analysis](script-reflection-keys.md) records the
  eager Math.max capture and its numeric-string conversion use. Rerun unmodified
  applicable includes and descriptor cases, including the ordinary property
  descriptor case cited there. This supplies the Math dependency; Array.isArray
  and push remain independent for the helper paths that use them.
  Record the first actual failing harness or body path on the native runner.
- Probe NaN followed by effectful successful conversion, followed separately by a
  throwing conversion and a later sentinel. Max/min must preserve all earlier
  conversion effects, throw the same marker, and skip only subsequent conversions.
  Compare fixed-arity ignored extras, imul's ordered conversions, missing inputs,
  ±0 and infinities. For GetMethod include null and undefined from accessors, a
  noncallable value, a throwing getter and a throwing method. Check receiver and
  exact hint, object-result TypeError without fallback, and a primitive Symbol
  result's ToNumber failure. On the ordinary path test a noncallable or object-returning
  valueOf, with an effectful toString as the next candidate.
  Check Call or Construct of the namespace and Construct of its functions,
  preserving ordinary evaluation before TypeError.
- Check f16round ties at `1 + 2^-11` versus
  `1 + 2^-11 + 2^-25`, producing 1 and `1 + 2^-10`.
  Check `±2^-25` rounds to corresponding signed zero, and 65520 rounds to +∞.
  Check fround at `1 + 2^-24`, and sqrt at the least positive binary64 subnormal,
  where the result is exactly `2^-537`. Check sqrt's negative-domain and −0 behavior.
  Check imul across modulo wrap and round just below 0.5 where adding 0.5 first
  can yield the wrong integer.
- Persist aliases to Math and at least two methods through ordinary properties,
  a captured closure and a bound wrapper. Check identity, bits, descriptors,
  inherited compartment discipline and predecessor rejection on cold Memory and
  SQLite reopen. Transfer the same admitted image to and from the browser target.
  Count native point reads and debits with a large unrelated graph. At the same
  exact budget compare ordered conversion output. Fail at one credit below the
  uninterrupted work threshold, verify rollback, then retry at the exact threshold.

[math]: https://262.ecma-international.org/16.0/#sec-math-object
[number]: https://262.ecma-international.org/16.0/#sec-tonumber
[method]: https://262.ecma-international.org/16.0/#sec-getmethod
[uint32]: https://262.ecma-international.org/16.0/#sec-touint32
[number-values]: https://262.ecma-international.org/16.0/#sec-ecmascript-language-types-number-type
[test262]: https://github.com/tc39/test262/tree/380d42b73e4b386bdd4364655ca130b03c3ba735
