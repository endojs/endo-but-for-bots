---
id: bigint-guest-comparison
kind: behaviour
target: rust
world: open
prefix: BIGINT-COMPARE
depends: [bigint-guest-objects, bigint-guest-arithmetic, bigint-integration-roadmap, bigint-representation, fuel-balance]
sources: [upstream:ecma262-bigint-comparison, upstream:ecma262-relational-evaluation, upstream:ecma262-loose-equality-evaluation, upstream:ecma262-stringtobigint-comparison, upstream:test262-interpretation]
---

# Native exact BigInt comparison

## Contract

Admit the BigInt paths of loose equality, loose inequality and the four relational
operators on the proposed native profile 58.
The new paths compare BigInt with Number and String after the inherited coercions,
including Boolean through its numeric conversion.
Relational operators also order two BigInts.
The result is a Boolean under the existing ECMAScript operators.
The candidate adds no guest syntax, bytecode instruction, heap record, value kind or intrinsic.
BigInt bitwise operations, shifts and exponentiation retain their own admission boundary.

The [integration roadmap](bigint-integration-roadmap.md) and
[BigInt object contract](bigint-guest-objects.md) remain the references for other operations.
The [comparison baseline](../registries/bigint-comparison-test262.md) identifies the exact
original tests and directed predecessor observations.

## Requirements

- **BIGINT-COMPARE-ORDER-1** Evaluate the left expression and get its value, then
  evaluate and get the right value, before any comparison coercion.
  A failure in evaluation or GetValue stops subsequent stages.
  For each relational operator call ToPrimitive with number hint on the source left
  value, then on the source right value.
  This order also applies to `>` and `<=`, whose specification reverses the mathematical
  less-than arguments.
  Stop on the first abrupt coercion and propagate the thrown guest value exactly.
  Each operand uses its existing receiver, accessor, hook, reentry and harden rules.
  After both primitives are available, retain lexicographic UTF-16 order for two Strings.
  If a BigInt/String pair remains, use StringToBigInt.
  Otherwise use ToNumeric and the exact numeric ordering below for any BigInt path.
  Preserve ToNumeric's TypeError for Symbol, even when the other value is a BigInt.
  A second operand's throwing ToPrimitive takes precedence over a later primitive
  ToNumeric failure or StringToBigInt decision.
  For a BigInt relational comparison, Boolean becomes Number 0 or 1, null becomes
  positive zero and undefined becomes NaN through the inherited conversions.
- **BIGINT-COMPARE-EQUAL-1** The loose equality operators retain IsLooselyEqual's
  type dispatch after both operand values have been obtained.
  Compare mixed BigInt/Number by exact mathematical value, and mixed BigInt/String
  by StringToBigInt followed by integer equality.
  Convert Boolean through ToNumber and restart the same dispatch.
  Apply default-hint ToPrimitive once to the selected object when the algorithm pairs
  an object with a BigInt, String, Number or Symbol primitive.
  This includes genuine BigInt wrappers, whose observable coercion still honors ordinary
  guest hooks.
  Evaluate both objects for a two-object equality and use identity with no coercion.
  A nullish comparison that does not select object conversion performs no conversion.
  A direct BigInt paired with null, undefined or Symbol is loosely unequal.
  Preserve existing Symbol validation and same-kind loose and strict equality semantics
  and grants.
  The `!=` result negates only a successful loose equality Boolean.
  Identity, SameValue, SameValueZero, typed collection lookup and `===` or `!==`
  keep their inherited meaning and charges.
- **BIGINT-COMPARE-NUMBER-1** Compare a canonical integer to the exact real value
  represented by finite binary64, including fractions and subnormals.
  Equality holds only when the finite Number is integral and mathematically equal.
  Both signed zeros represent the same mathematical zero.
  Reconstruct the sign, significand and binary exponent from the represented Number,
  including the implicit leading bit only for normal values.
  Compare signs and magnitude lengths before comparing matching significant bits.
  For a finite fractional operand, compare its integer magnitude first and use the
  nonzero fractional remainder to break an integral tie.
  Reverse magnitude order for two negative values.
  This comparison must never round the BigInt to Number, create a BigInt from a
  truncated or rounded Number, or use a saturating machine-width conversion.
  Positive Infinity is larger than every BigInt, and negative Infinity is smaller.
  Neither infinity is equal to a BigInt.
  NaN gives loose inequality and an unordered relational comparison.
  Both orientations of a mixed pair have symmetric equality and reversed ordered relations.
- **BIGINT-COMPARE-INTEGER-1** Two BigInts in a relational operator compare exact
  signed mathematical integers.
  Use canonical sign and magnitude length and compare the magnitudes only when their
  signs and widths have not decided the order.
  Compare corresponding unsigned bytes most significant first.
  For two negative values the larger magnitude denotes the smaller integer.
  Order across zero and sign boundaries without allocating a normalized copy.
  A four-way internal result of less, equal, greater or unordered may serve the relational
  operators.
  A selected unordered comparison produces false for all four operators, including
  `<=` and `>=`.
- **BIGINT-COMPARE-STRING-1** Compare a BigInt with a String using the pinned
  StringIntegerLiteral grammar over the supplied UTF-16 code units.
  Reuse the runtime BigInt integer-text rules for exact whitespace and digit classification.
  Empty or ECMAScript-whitespace-only input denotes zero.
  Accept signed decimal and unsigned binary, octal and hexadecimal prefixes, with ASCII
  digits and leading zeroes as the grammar allows.
  Preserve the mathematical sign only for a nonzero magnitude.
  Reject a sign on a nondecimal prefix, bare signs and prefixes, missing digits, internal
  whitespace, numeric separators, literal suffixes, fractional or exponent spellings,
  Infinity and NaN spellings, non-ASCII digits, NUL and surrogate code units.
  Trim only the ECMAScript whitespace and line terminators.
  Do not perform Unicode normalization, scalar substitution or conversion through Number.
  Validate the whole grammar before using a sign or width to decide the comparison.
  Invalid spelling yields false for `==`, true for `!=`, and unordered for a
  relational operator, without a guest SyntaxError.
  A prior thrown ToPrimitive value or an insufficient validation debit retains its original
  outcome. An explicit `BigInt(invalidString)` still throws SyntaxError when funded.
- **BIGINT-COMPARE-WORK-1** Preserve predecessor instruction, heap read, hook and
  equality charges.
  Apply the dedicated comparison debits below only after the ordered coercions select a
  newly admitted comparison.
  Use canonical BigInt byte views and either a bounded virtual Number window or the
  existing String integer-text and block-conversion primitives, with no new heap values.
  Bound variable work before each phase and do not examine unselected points.
  A failed debit prevents the phase it precedes, exits outside guest catch, and rolls back
  writes, jobs and outbound calls under the existing delivery rules.
  Successful results and logical work depend on admitted source data and the exact schedule.
  Allocator or host faults retain the existing host failure boundary.
- **BIGINT-COMPARE-ABI-1** Admit the exact successor tuple below only by explicit
  enrollment on a fresh native store.
  Preserve the profile 57 execution, fuel, code framing, manifests, values and checkpoint
  contracts. Existing stores receive no implicit promotion.
  Use the inherited grammar, opcodes, Code body, Value and point encodings, and
  `locked-realm-bootstrap-v26` identity graph.
  Authenticate the enclosing tuple and reject relabelled or incompatible artifacts and
  transfer inputs before admitting a delivery or publishing the destination.
  A comparison has no durable instruction or scratch record.
  Cold delivery derives it from the same operands under the authenticated schedule.
- **BIGINT-COMPARE-QUAL-1** Run the pinned original Test262 selected comparison cases
  and the radix-letter companion, both on the retained 57 runtime and the candidate.
  Reconcile complete original-harness native inventories under the [Test262 contract](test262.md)
  and preserve original sources,
  flags, includes, exclusions, denominators and results.
  Record diagnostic-mode and directed guest evidence separately.
  Applicable admitted comparison failures prevent qualification.
  Compare uninterrupted native behavior with fresh-process SQLite reopen and compatible
  native interchange and replay under both candidate tuples.
  Match exact budget, one-credit-short rollback, effect order, output, frontier and
  published state. Prove that profile 57 still selects its own unsupported paths and
  retains previously supported results and charges.

## Comparison work schedule

These candidate debits are additional to the inherited operator, operand, and
coercion charges under the [meter](meter.md) and [delivery](turn.md) contracts.
Lengths use natural-number arithmetic before conversion to bounded native indexes.

For BigInt against Number, charge one unit for classification, sign and bit-width
metadata, including the first magnitude byte.
Resolve NaN, infinity, zero, sign and decisive magnitude width without traversing the
whole integer.
Compare the BigInt magnitude with the integer portion of the finite Number's
magnitude, including when the Number has a fraction.
If both integer portions have nonzero equal bit widths and need comparison, charge
one unit per BigInt magnitude byte before examining those bytes.
For example, the integer portions of 17n and 17.25 both have five bits.
This pass compares the canonical bytes against the exact shifted significand and
examines at most 128 bytes because a finite binary64 has at most 1,024 integer bits.
The fractional bit test is fixed work.
Keep the Number representation in fixed workspace independent of exponent and integer
length.
Apply the same rule when Boolean or null selects this numeric path.

For same-kind BigInt relational ordering, charge one unit for sign and byte-width metadata.
If signs and nonzero byte widths match, charge one unit per byte of one magnitude before
examining the corresponding byte pairs.
Maximum selected width is 131,071 magnitude bytes.
The zero, sign and unequal width cases use only the fixed debit.
No canonical copy or new conversion is needed.

For BigInt against String, let U be its UTF-16 code-unit length and D the number of
significant digits after validation and removal of leading zeroes.
Charge `1 + 2U` before grammar validation, trimming and significant-digit metadata.
Invalid spelling stops at that phase even if an unexamined digit could reverse a width
comparison.
A validated zero or different sign decides the outcome without scratch.
For a nondecimal radix 2, 8 or 16, determine the exact bit width from D and the first
significant digit.
If that width matches the BigInt operand's width, charge `D + M` for a single
high-to-low comparison of the significant digits and the M BigInt magnitude bytes.
Use fixed workspace to align digits to bytes, without a separate parsed magnitude.

For decimal, a nonzero D-digit magnitude has at least `3(D - 1) + 1` bits and at
most `ceil(10D/3)` bits.
A BigInt bit width outside this interval decides magnitude after validation.
For overlap, use a single bounded buffer of `W = ceil(ceil(10D/3)/32)` 32-bit
limbs and the inherited nine-digit block recurrence.
Charge `D + 5W + W * ceil(D/9)` before allocation, digit import, the multiply/add
passes and normalization.
Use the exact normalized bit width to compare to the original BigInt width.
If those widths match, charge M BigInt magnitude bytes before comparing the
canonical operand and the already converted scratch, in most-significant-byte order.
Avoid importing the BigInt operand or exporting the decimal scratch to a second BigInt
Value.
Comparison never mutates either operand or allocates a wrapper.
A 65,536-unit decimal input needs at most 6,827 scratch limbs.
Even the largest admitted valid unsigned hexadecimal String represents at most
262,144 bits, within the existing BigInt magnitude capacity.
Available work may fall short on a large valid String, independently of this capacity.

## Proposed native tuple

| Field | Development candidate |
| --- | --- |
| Script profile | 58 (`BigIntComparisons58`) |
| Header after PIGIRON including NUL | `02 00 3a 00 01 00 00 00 00 00 00 00` |
| Wire and goal | Wire 2, Script 1, reserved zero |
| Base checkpoint and schedule | `58`, `pigiron-script-work-58` |
| Consumer invocation checkpoint and schedule | `58+consumer-invoke-1`, `pigiron-script-work-58+consumer-invoke-1` |
| Realm manifest | `locked-realm-bootstrap-v26` |

An existing profile 57 checkpoint retains its original tuple.
Browser enrollment can use the same semantics only after the existing independent
cross-target and interchange qualification.

## Vectors

| Case | Required observation |
| --- | --- |
| Finite Number magnitudes | Compare integers at 2**53 and 2**53+1, plus both signs of the largest finite Number against the equivalent exact BigInt and its adjacent integers. Include small signed fractions, smallest positive and negative subnormals, signed zero and fractional values sharing an integer truncation. Compare both operand orientations through all six operators. |
| Unordered, infinite and primitive conversion | All four relational operators return false for NaN and undefined when paired with a BigInt. Compare infinities against positive and negative maximum admitted BigInts without allocation. Both signed zeros, null under relation, and Boolean numeric coercion behave mathematically. BigInt/null equality is false and BigInt/Symbol relation throws TypeError. |
| Same-kind integer order | Compare canonical zero, signs, widths, limb boundaries and very wide equal-width magnitudes differing at the first or last byte. Compare negative reversals and genuine wrappers after primitive conversion. Match exact bounded debit without an allocated magnitude copy. |
| String spelling | Check empty, whitespace-only, signed and zero-padded decimal, all radix-prefix case forms, a negative decimal zero, ECMAScript BOM and line terminators, and both orientations. Compare String rather than Number rounding around 2**53. Check invalid exponents, decimal points, signed radix prefixes, bare signs, separators, suffixes, Infinity, NUL, high units, surrogate units and JavaScript non-whitespace U+180E. |
| Invalid prefix and budget | Use a long candidate whose early digits or sign might decide magnitude, with an invalid final code unit. A fully funded parse yields unordered or unequal. One credit short of validation fails before parsing, irrespective of the decisive early prefix. An input with matching textual width tests the conversion/comparison debit boundaries. |
| Coercion trace | Use left and right GetValue accessors and two separately recording number-hint primitive hooks, expecting left GetValue, right GetValue, left hook, right hook for each relation. Test `>` and `<=` with asymmetric mathematical answers, left throws preventing right hook, and a right hook throw after a left Symbol primitive. |
| Equality hooks | Use a default-hint hook returning equivalent Number, String, Boolean or BigInt, plus a throwing sentinel. Two object operands retain identity rules with no hooks, and nullish comparison does not coerce a wrapper. Keep strict equality and distinct Map/Set keys unchanged. |
| Native exact replay | Persist state and a resumable delivery with hooks and outbound effects. Compare uninterrupted and cold base and consumer checkpoints at exact fuel and one credit short, including a decimal scratch phase and same-kind magnitude pass. Verify coherent strict failure rollback, retained outbound IDs and unchanged predecessor execution. |

## Decisions

The [mixed comparison admission record](../decisions/bigint-comparison-admission.md)
defines the candidate boundary under the existing profile convention.

## Open questions

None requiring an owner decision for this draft.
Implementation and independent native qualification must still establish the candidate
tariffs and replay properties.
