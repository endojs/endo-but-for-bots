---
id: script-exponentiation
kind: registry
target: rust
depends: [script-coalescing, script-symbols, script-math, script-bindings-and-operators, script-object-methods, script-async, script-wire, script-instructions, intrinsic-manifest-v8, heap-point-records, checkpoint-store, turn, fuel, test262]
affects: [LANG-PROFILE-1, LANG-OBJECTS-1, LANG-COMPLETION-1, INTRINSIC-LIBRARY-1, HEAP-EXECUTION-1, METER-SCHEDULE-1, METER-NATIVE-1, METER-BOUNDARY-1, BROWSER-PARITY-1, TEST262-SELECT-1, TEST262-RUN-1]
---

# Deterministic Number exponentiation

Use the ES2025 [Exponentiation Operator][grammar], [Assignment Operators][assignment],
[GetValue][get-value], [numeric binary evaluation][binary], [Number::exponentiate][pow]
and [Math.pow][math-pow].

| Script profile and artifact ABI | Wire version | Goal | Required feature mask | Checkpoint format | Work schedule | Intrinsic manifest |
| --- | --- | --- | --- | --- | --- | --- |
| Number Exponentiation (21) | 1 | 1 | 2097151 | 21 | `pigiron-script-work-21` | `locked-realm-bootstrap-v9` |

Require feature bits zero through twenty and exact version agreement for compilation,
artifact admission, grants, checkpoints and transfers.
Select on a fresh group at an administrative safe point.
Inherit profile 20 and its supported numeric domain. BigInt remains outside this slice.
The preceding [nullish coalescing profile](script-coalescing.md) inherits the
[Symbols profile](script-symbols.md).
The v9 manifest is a required successor to v8 for this combined profile and must be
reviewed with its own graph contract before activation. Do not enable profile 21 with a
missing or partially installed Math.pow descriptor.

## Strict grammar and evaluation

Recognize the existing longest-match tokens `**` and `**=`. Parse `**` above
multiplication, division and remainder, below UpdateExpression, and right-associatively.
An exponentiation with an operator has an UpdateExpression as its left operand and an
ExponentiationExpression as its right operand. Thus `2 ** 3 ** 2` is 512,
`2 * 3 ** 2` is 18, `(-2) ** 2` is 4, `2 ** -2` is 0.25, and valid
prefix and postfix update expressions may appear as bases.
Track the syntactic category through grouping, suffixes and prefix parsing, including
forms lowered to dedicated IR nodes. Reject `-2 ** 2`, `+x ** y`, `!x ** y`,
`~x ** y`, `typeof x ** y`, `void x ** y`, `delete o.x ** y` and
`await x ** y` in an async body as SyntaxError, before unsupported-feature reporting
for a recognized unary prefix. This does not enable general bitwise NOT.
Accept `(await x) ** y` and `x ** await y` in an async body.
An ungrouped unary expression encountered after `**` is valid by itself, but
`x ** -y ** z` is SyntaxError. Preserve existing source, expression depth and
stack limits for recursive right operands.

Parse `**=` with the same precedence and right association as other compound
assignments. Check the inherited strict simple-assignment-target rules, including
`eval`, `arguments`, call results and destructuring forms as invalid targets.
Support admitted identifier, ordinary dot/bracket and super dot/bracket references.
Ignore anonymous function name inference on this compound assignment.

For `left ** right` evaluate left and obtain its value, then evaluate right and
obtain its value. After both succeed, apply ToNumeric to the left and then the right.
In the admitted domain use the existing ToNumber path, with number-hint ToPrimitive,
ordered conversion callbacks and exact UTF-16 numeric string handling.
A Symbol primitive, including one returned from coercion, causes TypeError.
If a later profile adds BigInt, both ToNumeric calls and the numeric type check must
precede dispatch, including a mixed Number/BigInt TypeError.
Preserve the exact thrown value and skip all subsequent phases on abrupt completion.
Right association affects operator applications, while operand expressions still
evaluate in source order. In `a ** b ** c`, the inner application's conversions
and kernel run before the outer application's conversions.

For `target **= rhs`, form the reference once, GetValue once, and hold both
the same reference and the old value while evaluating and obtaining the RHS.
Apply the same conversion and kernel path as `**`. PutValue through the saved
reference with strict semantics. The expression yields the computed Number after
a successful write, regardless of a setter's return. An immutable binding or
nonwritable property is a write-phase failure; TDZ, an unresolved name, or a
throwing getter fails in the read phase. An admitted identifier keeps its selected
environment record and name, including across suspension. A reference to the
global environment selects its declarative or object component at each
GetBindingValue or [SetMutableBinding][global-set]. For example, a later global
lexical declaration can shadow a configurable global object property before the
write. Reusing the inherited Load and Store sequence is permitted when scope
layout and compartment semantics make it equivalent to keeping that reference.

For an ordinary bracket target, evaluate and obtain the receiver first, then evaluate
and obtain the key. At GetValue check the receiver for nullishness before key coercion.
Canonicalize the key to String or Symbol once, retain it, and perform the read with
the original receiver. The write uses that same receiver and canonical key against
the then-current property state. Never memoize the read's descriptor or getter as
the write destination. An object-valued key can return a different key on repeated
coercion, so duplicating the raw operands into inherited Get and Set is incorrect.
Dot access uses the IdentifierName string. Reuse the
[Super reference](script-object-methods.md#super-references) contract for super:
preserve the selected base, effective receiver and canonical key for the write.
A changed home prototype does not retarget an existing Super reference.

## Instructions, suspension and work

Use the existing Binary instruction with the new exponentiation operand. Binary
operand indices 0 through 14 are occupied in the current wire table. Append
exponentiation at index 15 after confirming the profile 20 integration leaves that
slot free. Reserve any computed-reference instruction tags only after checking the
landed instruction table and graph together. Keep existing numeric tags and meanings.
Gate new operands and any new instructions under profile 21 in both encoding and
admission. Reject new encodings even if relabeled with predecessor headers.
Keep the existing two-input, one-output binary stack effect.

The computed member read must retain its receiver and canonical key below the old
value. Use a combined reference read and a canonical-key write, or a verified
equivalent. An identifier lowering must meet the same saved-reference contract. In the combined form the read replaces receiver and raw key with receiver,
canonical key and fetched value, and the write replaces receiver, canonical key and
computed Number with the same Number. The canonical-key write rejects an invalid
key operand before property effects. Add decode, stack, protected-flow and resume
validation for the chosen lowering. If lowering uses protected operands, authenticate
the producing site and its shape the same way as existing prepared references. Preserve
the old value and any needed reference components as existing serializable operands and
roots, with existing layout, quotas and tracing. Do not serialize a host pointer,
borrowed property handle, or numeric scratch state. Resume restores exact operand
order and Number bits. A rejection of Await follows the inherited protected control
flow and skips the kernel and write. A key that awaits suspends before canonicalization,
and an RHS that awaits suspends after the successful read. The same rules apply when
the RHS runs a nested compound assignment or the expression is in try/catch/finally.

Charge the inherited one credit for every executed instruction and the existing
binding or property read, key coercion and strict write work at their original
phases. For the combined member lowering, debit one instruction each for the
reference read, Binary, and canonical-key write. Charge ordinary member read and
write work for the respective phases, including their ordinary key inspection,
lookup and callback costs. Pay ToPropertyKey work once, during the read, under
existing key coercion and string charges. Do not run or charge a second ToPropertyKey
at the write. Use the existing prepared-Super debits on Super references.
Use the same instruction stream and debit sequence on supported storage adapters.

After obtaining both raw operand values, pay one credit immediately before each
attempted numeric conversion, left first. Add the normal conversion costs, including
one credit per started group of 64 UTF-16 code units for a String and ordinary
lookup and call work for Objects. Pay a single fixed
kernel credit after both successful Number conversions and before any classification
or arithmetic, also for NaN, zero and infinity. A numeric pair reaching Binary pays
four credits total for that instruction and its numeric work. The numeric work in a
native pow call similarly adds three credits to inherited call work. A first or
second conversion failure pays its attempted conversion and any work already done.
It pays no kernel or write debit. No kernel work pauses or schedules a job mid-call.
A resource stop rolls back the current delivery under the existing rule, including
its staged callback effects. Retry from the last committed frontier, which can be a
previously committed Await. Guest throws follow ordinary protected-region semantics.

## Shared frozen Math.pow

Add the canonical `Math.pow` identity to the shared Math object at the ES2025
insertion position relative to the other admitted Math methods, between min and round.
Preserve the order of all predecessor identities, Math constants and the concluding
Symbol.toStringTag key. The own Math.pow data property is nonenumerable, nonwritable
and nonconfigurable. Its value is a distinct nonextensible function with
Function.prototype as prototype, Native call and Absent construct. Its only own keys
are length then name, with values NumberBits(0x4000000000000000) and String("pow").
Both descriptors are frozen and nonenumerable. Match the existing profile 17 Math
dispatch and profile-aware canonical-name handling. There is no guest function or
instance allocation for a call on two Numbers and no heap point read by the numeric
branch after dispatch. A profile 20 image cannot decode the new intrinsic name.

The callee, receiver, and arguments still evaluate under ordinary call rules.
The native implementation ignores its receiver, converts only the first two
arguments, left to right via ToNumber, and uses undefined for each missing argument.
An extra argument expression still runs before the call. A normally converted NaN
cannot skip the second conversion. A conversion throw propagates unchanged.
Construction fails after normal argument evaluation without entering numeric
conversion. Borrowing, call, apply, bind, and spread use the same kernel and
coercion sequence. Persisted aliases and bound wrappers retain canonical identity
under the v9 graph.

## Cross-target binary64 contract

Expose one pure Number kernel, representable as
`pub fn exponentiate(base_bits: u64, exponent_bits: u64) -> u64`. Use the stored
binary64 encoding including signed zero, accept every input bit pair, and return
canonical NaN bits `0x7ff8000000000000` for every NaN result.
Apply this ordered classification after both conversions.

| First matching condition | Result |
| --- | --- |
| Exponent is NaN | NaN |
| Exponent is either zero | +1 |
| Base is NaN | NaN |
| Base is either infinity | Infinity for positive exponent, zero for negative exponent. The sign is negative only for negative base and odd integral exponent. |
| Base is either zero | Zero for positive exponent, infinity for negative exponent. The sign is negative only for negative base and odd integral exponent. |
| Remaining exponent is +∞ | +∞ for absolute base greater than one, NaN for exactly one, +0 for less than one. |
| Remaining exponent is −∞ | +0 for absolute base greater than one, NaN for exactly one, +∞ for less than one. |
| Remaining base is negative and exponent is nonintegral | NaN |
| Remaining finite nonzero arguments | Evaluate the pinned finite magnitude algorithm below on the absolute base and the original exponent. Apply a negative sign only for negative base and odd integral exponent, including a zero or infinity result. |

Determine exponent sign, integrality and parity from binary64. Exponents at or
above magnitude 2^53 are integral and even when finite. Magnitudes in
[2^52, 2^53) can be odd. Reject no finite values based on a 32-bit or safe-integer
range. The finite branch is a versioned implementation approximation as permitted
by ECMAScript. Use the result bits of [Sun fdlibm e_pow.c 1.5 (2004-04-22)][fd-pow]
for strictly positive finite base and finite nonzero exponent, with its
[s_scalbn.c 1.3 (1995-01-18)][fd-scale] scaling branch.
The ES classification above precedes that branch and owns sign, zeros, infinities
and canonical NaN. The reference has early paths for an exponent of +1, −1, +2
or +0.5, and for a base of 1. Its +0.5 path uses the correctly rounded binary64
square root. Use a verified target instruction or equivalent safe software, for
example the [fdlibm integer square-root algorithm][fd-sqrt] with fixed nearest-even
rounding. Retain reference midrange argument reduction, split logarithm and
exponent product, overflow and underflow tests, exponential reconstruction, and
the final scale in their published operation order. Preserve the intended
hexadecimal encodings of the reference constants. Define any unannotated decimal
constants by rounding the exact decimal literal to binary64, ties to even.
This profile does not claim that the approximation correctly rounds all real powers.
A future change to any returned bits requires a successor profile.

Transcribe shifts and high/low-word operations with explicit 32-bit bit
patterns, masking and signed interpretation from `u64` Number bits.
For example, scaling by adjustment of the high word adds the signed scale
shifted left by 20 modulo 2^32 before examining the adjusted word as signed.
Derive range bounds on shift counts and table indices from the source branches.
Use binary64 roundTiesToEven, gradual underflow and one rounding after each
published floating operation. Forbid regrouping, contraction into an FMA,
intermediate extended precision, flush-to-zero and a different rounding mode.
Targets whose embedding cannot guarantee these semantics must provide
equivalent software primitives. No runtime dependency on system libc,
`f64::powf`, `f64::powi`, dynamic rounding state or target-selected approximation
is part of the reference. An unbounded precision-refinement loop is unnecessary.
The reference polynomial paths and scaling use a fixed number of operations
on bounded words, plus at most one bounded sqrt. Publish bounds for operation
counts and scratch space covering each branch, including the chosen sqrt,
before assigning the fixed credit. Audit native and browser Wasm linkage.
A composition of independently rounded log and exp, and integer
exponentiation by squaring, can return different bits.

Translate the reference into safe Rust without linking C.
The source versions and SHA-256 digests below identify the exact downloaded
Netlib bytes, including original whitespace and line endings.
Preserve the Sun Microsystems notices that grant permission to use, copy,
modify and distribute when the notices are retained.
The two 1993 files also credit SunSoft as the developer.

| Netlib source | SCCS version and date | SHA-256 |
| --- | --- | --- |
| [e_pow.c][fd-pow] | 1.5, 2004-04-22 | `763b86baa63eb3518b43f7f3e44e5ed10992b62650f4a45c3a2ea6015e6d5122` |
| [s_scalbn.c][fd-scale] | 1.3, 1995-01-18 | `9ad1bb374fc2951ec086474c82373b45bccfdecd34d631974dccf8633f40d99e` |
| [e_sqrt.c][fd-sqrt] | 1.3, 1995-01-18 | `2a6e784d1089eb6351df7e59037de4240d11a5c61967611732f81ad96fe869ce` |

Rust libm has related
portable implementations whose versions and dependency paths can differ in
coefficients, operation order, target selection and notices. Reuse is contingent
on source and bit-equivalence review against this reference. CORE-MATH and MPFR
can provide additional offline comparison evidence. The [CORE-MATH paper][core-paper]
describes a final rounding-test failure path for unknown hard cases, and neither
it nor a sampled comparison establishes a total correctly rounded bounded
runtime replacement.

Make the numeric kernel a closed spec-graph unit before enabling integration.
Give it the pure bits-in/bits-out contract, bounds, pinned numerical provenance,
independently authored tests and target parity evidence. Use the repository's
review, red-first checks, selective lock and dependant recheck workflow. Review
the bit-level translation and difficult-case handling in addition to vectors.
Use v9 as a separate closed metadata unit. Admission depends on both closed units.

## Finite reference vectors

The table records hexadecimal binary64 encodings from an offline Apple Clang
21.0.0 build of the pinned pow and scaling sources.
The harness mechanically used memcpy for word access, explicit modulo-2^32
arithmetic for scale adjustment, and nearest-even target sqrt for the half-power
branch. It checked the rounding mode and ran at `-O2 -ffp-contract=off
-fno-fast-math` with the undefined-behavior sanitizer.

| Base bits | Exponent bits | Result bits |
| --- | --- | --- |
| `4000000000000000` | `3fe0000000000000` | `3ff6a09e667f3bcd` |
| `4000000000000000` | `bfe0000000000000` | `3fe6a09e667f3bcc` |
| `4008000000000000` | `3ff8000000000000` | `4014c8dc2e423980` |
| `4024000000000000` | `3fb999999999999a` | `3ff4248ef8fc2604` |
| `3ff0000000000001` | `4330000000000000` | `4005bf0a8b145768` |
| `3fefffffffffffff` | `4340000000000000` | `3fd78b56362cef38` |
| `4000000000000000` | `c090c80000000000` | `0000000000000001` |
| `4000000000000000` | `c090cc0000000000` | `0000000000000000` |
| `0000000000000001` | `3fe0000000000000` | `1e60000000000000` |
| `7fefffffffffffff` | `3ff0000000000001` | `7ff0000000000000` |

## Acceptance and conformance

- Verify the Test262 revision [380d42b73e4b386bdd4364655ca130b03c3ba735][test262]
  and the tree fingerprint in the runner profile
  (`2980dcf70d0e290e6a2cc4ad081bd51f2956396a2c22d99099e65cad3e2efec0`). Run native strict variants in
  `test/language/expressions/exponentiation/` and `test/built-ins/Math/pow/`.
  The pinned inventory lists 44 and 28 strict cases respectively, with seven
  BigInt cases in the operator directory and seven unary-left parse negatives.
  Include `test/language/expressions/compound-assignment/left-hand-side-property-reference-topropertykey-once-exp.js`,
  the six direct or parenthesized `*-star-star-exponentiationexpression-*.js`
  assignment-target cases, and
  `test/language/expressions/object/cpn-obj-lit-computed-property-name-from-exponetiation-expression.js`.
  Keep independently unsupported and lockdown dispositions per case, including
  BigInt, private references, Reflect.construct in the constructor probe and
  descriptor assertions for pre-lockdown flags. Preserve parse-negative sources
  and require a parse-phase SyntaxError of the correct type.
- The existing [Test262 harness issue](../holes/test262-prototype-overrides.md)
  records the inherited frozen Object.prototype.toString failure from the
  unchanged `sta.js` assignment. Record the first observed failure on each
  case and preserve harness errors in the denominator. Parse negatives bypass
  the harness. Test direct guest fixtures for runtime coverage in the locked
  profile; report them separately from official variants.
- Trace operand evaluation and both conversions independently, including an
  inner application in a right-associated chain. Test Symbol TypeError, a
  throwing conversion getter or method, and a throwing or mutating RHS. For
  the member case trace receiver expression, key expression, key coercion,
  getter, RHS, left conversion, right conversion and setter in that order.
  Use a key whose second coercion would pick a different string, and a
  Symbol-returning key. Check nullish-base ordering and a setter observing its
  original receiver after the property or prototype has been changed in the RHS.
  Test a throwing setter, a failed write to a readonly target, and successful
  signed-zero storage and assignment results.
- Suspend with a still-pending Promise in `o[k] **= await p` and
  `super[k] **= await p`, cold reopen, then settle in a separate delivery.
  Retain the old fetched value and key even when the guest mutates the receiver,
  key object or home prototype before settlement. Also suspend `x **= await p` where the reference resolves
  to a configurable global object property, and introduce a shadowing global lexical
  binding in a separate delivery when admitted. Verify the global environment writes
  the new lexical binding using the originally fetched value. Include rejection, an Await in the key, a live left operand in `base ** await p`, and protected scopes.
  Compare fresh and cold runs in Memory and SQLite. Transfer and resume the same
  image in the browser. Reject malformed artifacts, bad resume shapes,
  unknown future native references and predecessors relabeled with the new
  operand. Preserve point-read budgets with a large unrelated heap.
- Measure exact work at each conversion and kernel boundary and the strict write
  boundary. Verify rollback of the failing delivery at one credit below the
  measured work, with exact retry and matching staged observations. Compare
  native and Wasm Number bits and fuel, including special cases, conversions,
  the recovered Await frontier and borrowed or bound Math.pow.
- Generate reproducible hexadecimal input and expected-output triples using an
  independently compiled, pinned fdlibm reference offline. Build it in a controlled
  binary64, roundTiesToEven environment with gradual underflow and no contraction,
  fast math or excess precision. Use verified endianness-independent word
  extraction and replacement and explicit 32-bit signed/unsigned operations in
  the offline harness where required to avoid C aliasing and undefined shifts.
  Record source and patch digests, compiler and flags, exact generation command,
  seed, vector provenance and digest. Apply the ECMAScript decision table
  independently for exceptional cases. Add vectors from [CORE-MATH hard cases][worst]
  and cover exact powers, ties, overflow neighbors, normal and subnormal transition
  neighbors, both signs of zero, infinities, NaN payloads, large exponent parity,
  and both sides of |base| = 1. In particular verify
  `2 ** -1074` is the least subnormal, `2 ** -1075` is +0,
  `(-2) ** -1075` is −0, `(-2) ** 1023` is finite and negative,
  `2 ** 1024` is +∞, and `(1 + 2^-52) ** 2^52` reaches the finite
  approximation branch. Run the same bit corpus through native and Wasm
  builds of the closed unit and a representative subset through all three
  guest entry points. Report pinned target builds and exact mismatches.
- Characterize approximation error with pinned [GNU MPFR][mpfr] offline.
  Decode inputs exactly, use precision 53, MPFR exponent limits
  `emin = -1073` and `emax = 1024`, and round-to-nearest-even `mpfr_pow`
  followed by `mpfr_subnormalize` with the original ternary result.
  Follow the manual's binary64 emulation procedure. Report deviations from
  correct rounding separately from required agreement with the fdlibm reference.

[grammar]: https://262.ecma-international.org/16.0/#sec-exp-operator
[assignment]: https://262.ecma-international.org/16.0/#sec-assignment-operators
[global-set]: https://262.ecma-international.org/16.0/#sec-global-environment-records-setmutablebinding-n-v-s
[get-value]: https://262.ecma-international.org/16.0/#sec-getvalue
[binary]: https://262.ecma-international.org/16.0/#sec-applystringornumericbinaryoperator
[pow]: https://262.ecma-international.org/16.0/#sec-numeric-types-number-exponentiate
[math-pow]: https://262.ecma-international.org/16.0/#sec-math.pow
[core-paper]: https://arith2023.arithsymposium.org/papers/Towards%20a%20Correctly-Rounded%20and%20Fast%20Power%20Function%20in%20Binary64%20Arithmetic.pdf
[fd-pow]: https://netlib.org/fdlibm/e_pow.c
[fd-scale]: https://netlib.org/fdlibm/s_scalbn.c
[fd-sqrt]: https://netlib.org/fdlibm/e_sqrt.c
[mpfr]: https://www.mpfr.org/mpfr-4.2.2/mpfr.html
[worst]: https://core-math.gitlabpages.inria.fr/worst.html
[test262]: https://github.com/tc39/test262/tree/380d42b73e4b386bdd4364655ca130b03c3ba735
