---
id: string-slice-code-units
kind: behaviour
target: rust
world: closed
prefix: STRCU
depends: [reflect-call, object-descriptors, intrinsic-manifest-string-slice-code-units, regexp-profile, fuel-balance]
sources:
  - upstream:ecma262-string-slice
  - upstream:ecma262-string-from-char-code
  - upstream:ecma262-string-slice-integer
  - upstream:ecma262-string-code-unit-modulo
  - upstream:ecma262-string-coercion
  - upstream:ecma262-string-tostring
  - upstream:ecma262-string-require-object-coercible
  - upstream:ecma262-string-getmethod
---

# Native String slice and code-unit construction

## Contract

Expose the strict Script methods `String.prototype.slice(start, end)` and
`String.fromCharCode(...codeUnits)` through ordinary guest property access.
Each successful call returns a primitive String represented as UTF-16 code units.
The native VM is the integration boundary for this behavior.
The [successor registry](../registries/script-string-slice-code-units.md) fixes
tuple routing and the [qualification registry](../registries/string-slice-code-units-test262.md)
ties the release inventory to the native checks.

## Requirements

- **STRCU-SLICE-1** Apply RequireObjectCoercible to the original receiver first.
  Null and undefined throw TypeError before reading either argument for conversion.
  Convert the original receiver with abstract ToString once before converting start.
  Use ToPrimitive with the string hint for an object, including boxed Strings.
  Primitive Symbol and a Symbol returned by a conversion hook throw TypeError.
  A coercion hook returning null or undefined yields the respective String spelling.
  Preserve the result of this first conversion across both argument conversions.
- **STRCU-SLICE-2** Apply ToIntegerOrInfinity to start, supplying undefined when absent.
  Then apply ToIntegerOrInfinity to end unless end is absent or the actual value
  undefined, in which case select the source length. An object yielding undefined
  still converts through ToNumber, producing NaN and hence index zero.
  Ignore later argument values. All argument expressions still evaluate under the
  inherited call machinery before the native body begins.
  Finish end conversion even if the String is empty or start is at its length.
- **STRCU-SLICE-3** Compute each endpoint independently in UTF-16 units.
  Treat NaN, both zero signs and finite fractions truncating to zero as zero.
  A finite negative truncated integer maps to max(length + integer, 0).
  A nonnegative truncated integer maps to min(integer, length).
  Negative infinity maps to zero and positive infinity to length.
  A start at or beyond the end produces the empty primitive String. Otherwise
  return the original units in the half-open range from start to end.
  Preserve every unit including lone surrogates and halves of valid pairs.
- **STRCU-CHAR-1** `String.fromCharCode` ignores its receiver. Convert each actual
  argument exactly once, in order from left to right, using ToNumber with the
  number hint for objects. An omitted argument contributes no unit, and an
  explicit undefined contributes one zero unit. For each Number that is NaN,
  infinite or either zero sign, append unit zero. For each other Number, append
  one unit equal to its mathematical truncation modulo 65536 in [0, 65535].
  Preserve NUL, noncharacters and surrogate code units verbatim.
  The result is a primitive String.
- **STRCU-COERCE-1** Use the ordinary guest lookup and call paths for coercion.
  For an object, get its Symbol.toPrimitive once per conversion with the
  original receiver. A nullish method selects OrdinaryToPrimitive.
  A nonnullish noncallable method or a callable that returns an object throws
  TypeError. The callable gets the original receiver and the exact hint.
  OrdinaryToPrimitive gets and calls callable methods in toString/valueOf order
  for the string hint and valueOf/toString order for the number hint.
  Each ordinary call takes zero arguments and the original receiver.
  Skip noncallable ordinary methods and continue after an object return.
  Accept the first primitive and propagate any subsequent ToString or ToNumber
  error, including TypeError for a Symbol primitive in either operation.
  The profile 43 baseline admits no BigInt values. If the selected immediate
  predecessor admits BigInt, propagate its abstract ToNumber TypeError and use
  its abstract ToString behavior for a BigInt slice receiver.
  An abrupt lookup or call propagates the exact guest throw and prevents
  subsequent steps. A successful earlier NaN conversion does not stop later
  fromCharCode conversions.
- **STRCU-REENTER-1** Hooks can call either intrinsic again and mutate objects
  reachable by later hooks. Keep pending argument values live via the normal
  call machinery, and retain captured UTF-16 units and partial output in each
  invocation's own context. Take subsequent gets only when conversion reaches
  their arguments, even when two arguments are the same object. Retain ordinary
  reentry, call depth, native and guest error propagation, and turn semantics.
  There is no exposed intermediate String and no native storage write or
  publication performed by either operation. Guest hooks retain their normal
  effects subject to inherited turn finalization rules.

- **STRCU-FUEL-1** Use the inherited 65,536-unit String and call argument
  ceilings. Validate the inherited argument limit before native dispatch.
  It bounds fromCharCode output one-for-one. Slice cannot exceed the converted
  input limit. For conversion and internally supplied values, check width before narrowing or indexing. An oversized converted input takes the inherited string-code-units Resource stop before either endpoint conversion. The native scope
  introduces no smaller limit and does not reserve fuel for all later conversions.
  Build output incrementally in O(n) work with at most O(n) units of transient
  output. Pay per-unit work before appending or copying, and avoid reserving for
  the entire unprocessed argument list before the first conversion.
- **STRCU-FUEL-2** On a failed debit, propagate the standard Fuel stop at that
  point, leave the failed debit’s balance unchanged, preserve prior debits and run no later hooks or copies.
  There is no partially returned value. Do not transform Fuel into a guest
  TypeError or into a new rollback mode.

| Step | Charge and boundary |
| --- | --- |
| Both calls | Inherited native entry debit of 1 after native-reference validation and before the body, plus ordinary caller, argument handoff, property and nested call work. |
| Slice receiver | After rejecting nullish, debit 1 before abstract ToString. Inherit existing conversion work, including ceil(input units / 64) before copying a primitive String via the current conversion helper. |
| Slice endpoints | One existing metered Number debit before each actual ToNumber step. The omitted start still converts undefined. Missing or actually undefined end skips the debit and conversion. Clamping is constant work covered by these debits. |
| Slice result | Debit ceil(selected units / 64) before materializing the result. Empty selection requires zero result credits. |
| fromCharCode | Debit 1 before each ToNumber, including explicit undefined. Reuse Number coercion charges. The per-argument debit also covers narrowing and appending that one unit. An empty list has no argument debit. |

- **STRCU-ABI-1** Route through the normal manifest-selected native call system
  for methods fetched by ordinary property access or borrowed via call, apply,
  bind, Reflect.apply and ordinary calls of extracted functions.
  Use exact canonical names through the existing native value codec.
  Reuse the shared locked method objects across compartments in one isolate.
  Construction takes the inherited absent-construct path.
  Store no method-local state, records or roots.
- **STRCU-COMPAT-1** Admit the new canonical references through the successor
  tuple only. Qualify existing envelope, native reference codec and checkpoint
  routing by saving both methods as values and property values, transferring a
  checkpoint to a fresh reader, and reopening persistent storage.
  Every registered predecessor keeps its existing profile, authenticated Code,
  accepted reference IDs, work schedules, records and initial realm shape.
  Reject both successor native names when decoded under a predecessor manifest.
  Preserve Value encoding, Code wire, opcodes, and grammar. The versioned
  profile and storage/work qualifiers change as listed in the successor registry.
- **STRCU-QUAL-1** Require all directed and successor manifest checks to pass on the
  exact native candidate tuple against an independent oracle before selection.
  Reconcile the full pinned official native runs by release ID and original
  source hash. Preserve original files, flags, harness and release denominator.
  Run eligible body cases on the original harness once it reaches the body.
  Classify remaining outcomes by stage and specific cause. A reached body
  failure attributable to either method blocks qualification. Classify
  mutable-metadata expectations, unavailable independent features and harness
  staging independently. For any previously passing applicable release ID,
  require a pass or independently reproduce the regression with the methods
  disabled under the candidate runner to identify the unrelated cause.

## Vectors

Code-unit values in this table are expressed as hexadecimal UTF-16 units where shown.
Run native end-to-end with exact UTF-16 assertions. The proposed qualification target is native Rust.

| Directed check | Requirement | Probe | Expected |
| --- | --- | --- | --- |
| SCN-01 | STRCU-SLICE-1 | Borrow slice with receiver null and a start object with throwing getter. Borrow on 12345 with inputs 1, 4. Borrow on a primitive Symbol. | TypeError without running the getter. `"234"`. TypeError. |
| SCN-02 | STRCU-SLICE-1, STRCU-COERCE-1 | Object's Symbol.toPrimitive accessor records the receiver and returns a hook that records the hint, then yields null. Also test a boxed String with an own toString defined using Object.defineProperty that returns `"override"`, and a hook yielding Symbol. | One getter and one call with the original receiver and hint `"string"`, yielding `"null"` when all indices omitted. The boxed result is `"override"`. The Symbol result yields TypeError. |
| SCN-03 | STRCU-SLICE-2, STRCU-SLICE-3 | `"abcd"` with omitted start, explicit undefined end, end object yielding undefined, and end null. Also test (-2.9, +Infinity), (-Infinity, -1), (+Infinity, -Infinity), (NaN, -0.9), (1e300, 1e300), and (-1e300, +1e300). | Omissions or actual undefined end give `"abcd"` with start zero. Object end or null end gives empty. Number pairs yield `"cd"`, `"abc"`, empty, empty, empty and `"abcd"`, respectively. |
| SCN-04 | STRCU-SLICE-3 | Slice [0041 D83D DE00 D800 0042 DC00] at (1,2), (2,3), (1,3), (3,4), and (-1). | [D83D], [DE00], [D83D DE00], [D800], [DC00]. |
| SCN-05 | STRCU-SLICE-2, STRCU-REENTER-1 | Receiver records R and yields `"abc"`. Start records S, changes receiver's hook and end's valueOf, reenters with `"xy"` to take `"y"`, then returns 1. End records E and returns 3. Third argument has a recording conversion hook. | Trace R,S,E. Outer result `"bc"`, inner result `"y"`. No third conversion. Start returning 99 still runs E and yields empty. An end throw still wins over the empty result. |
| SCN-06 | STRCU-CHAR-1 | Borrow on null, with [], [undefined], and [0xD83D, 0xDE00, 0xD800, 0xDC00, 0x10041, -1.9, 65536, -65537, -0, NaN, Infinity, -Infinity, 4503599627370497, 2**67]. | [], [0000], and [D83D DE00 D800 DC00 0041 FFFF 0000 FFFF 0000 0000 0000 0000 0001 0000]. Verify isolated surrogate values in separate one-argument calls. |
| SCN-07 | STRCU-CHAR-1, STRCU-COERCE-1, STRCU-REENTER-1 | Three valueOf hooks record A, B, C. A returns NaN and changes B's hook. B reenters fromCharCode then throws a unique object. Repeat with A returning an object from valueOf and a numeric String from toString. | Trace A,B, inner result survives as an ordinary hook effect, original thrown object is caught by identity, C never runs. In the fallback variation, calls are valueOf then toString, and both use A as receiver. |
| SCN-08 | STRCU-COERCE-1 | Exercise a throwing Symbol.toPrimitive getter, throwing ordinary getter, callable returning an object, noncallable exotic method, and Symbol numeric result. | Original errors propagate from getters. Remaining cases are TypeError without a fallback. Also check nullish exotic selects fallback and two nonprimitive ordinary results fail. |
| SCN-09 | STRCU-FUEL-1, STRCU-FUEL-2 | Compare native leaf cost below at widths 0, 1, 64, 65 and near the inherited ceiling. Probe pre-debit remaining fuel at 0, one less than the debit, and the exact debit; bracket each target step separately. Use recording hooks and successful replay. | The failed debit leaves its pre-debit balance unchanged. Earlier debits remain consumed and failed delivery effects follow the inherited rollback rules. Unpaid work, including later hooks and result copies, never runs. Replay has the same cost and complete result. |
| SCN-10 | INTRINSIC-STRING-SHAPE-1, STRCU-ABI-1, STRCU-COMPAT-1 | Reflect metadata and links, try construction with each method, compare cross-compartment identity, persist and transfer both method references. Reopen the retained predecessor fixtures. | Exact locked graph and absent construction. Successor references survive and resolve to canonical shared identities. Predecessor lookups and codecs retain their original surface. |

Leaf fuel examples exclude caller charges and hook work. Slice on a pre-existing
primitive String with number start and undefined end costs
`3 + ceil(inputUnits/64) + ceil(resultUnits/64)`.
An explicit numeric end adds 1. For full copies at widths 0, 1, 64 and 65,
the undefined-end totals are 3, 5, 5 and 7.
fromCharCode with zero, one, or 65 primitive Number arguments costs 1, 2, or 66.
Number arguments provided as Strings additionally pay the inherited String
numeric conversion work. Qualify exact balances on both sides of each debit.


| Directed check | Requirement | Probe | Expected |
| --- | --- | --- | --- |
| SCN-11 | STRCU-QUAL-1 | Join original IDs, source hashes, applicability and stages from the frozen and candidate full native runs. Run SCN-01 through SCN-10, SCN-12 through SCN-15, and the manifest checks separately. | One record per release ID and one independently passing result per directed check. Each changed stage has the classifications required by STRCU-QUAL-1. |
| SCN-12 | STRCU-FUEL-1, STRCU-CHAR-1 | Call fromCharCode through Reflect.apply with a dense array of 65,536 numeric entries, then a sparse array of length 65,537 with an instrumented index accessor. Use the inherited list byte and execution budgets. | The first returns a primitive String of 65,536 units with exact sentinel values at both ends. The second takes the inherited limit path before index access or native body entry. |
| SCN-13 | STRCU-COERCE-1, STRCU-REENTER-1 | Pass the same object twice with an own conversion accessor that replaces itself, and a bound or ordinary guest method as the replacement. Use separate hooks returning undefined and null for the receiver string, and test strict receiver identity and method arity. | One lookup per argument in conversion order. The replacement is used on the second lookup; the String spellings are "undefined" and "null"; exotic and ordinary calls observe one and zero arguments respectively. |
| SCN-14 | STRCU-ABI-1, STRCU-COMPAT-1 | Save the two method references as property values and in dormant callable state, restore into a fresh native process from both a transferred checkpoint and SQLite reopen, and invoke. Substitute exact successor names into predecessor references. | Successor references resolve identically to current realm method objects, including after invocation. The predecessor decoder rejects both exact names before guest effects. Frozen predecessor controls retain their data and authentication results. |
| SCN-15 | STRCU-SLICE-3, STRCU-CHAR-1 | Construct binary64 inputs from both signs, all exponent fields, and significands 0, 1, 65535, 65536 and 2^52 − 1. Derive truncation by arbitrary-precision integer division of the exact binary64 rational, then compare endpoint clamping and low 16 bits. | The exact rational oracle agrees for each input, including huge finite numbers and every special encoding class admitted as a guest Number. |

## Decisions

[Successor admission and native work](../decisions/string-slice-code-units-admission.md).

## Open questions

Native implementation, independent execution evidence and tuple selection are pending.
