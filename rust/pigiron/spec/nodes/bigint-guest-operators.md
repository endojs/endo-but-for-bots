---
id: bigint-guest-operators
kind: behaviour
target: rust
world: open
prefix: BIGINT-OPERATORS
depends: [bigint-guest-comparison, bigint-guest-arithmetic, bigint-representation, bigint-arithmetic, number-power, fuel-balance]
sources: [upstream:ecma262-bigint-power, upstream:ecma262-bigint-shifts, upstream:ecma262-bigint-bitwise, upstream:ecma262-bigint-bitwise-not, upstream:ecma262-math-pow-order, upstream:ecma262-numeric-operator-coercion, upstream:ecma262-numeric-operator-unary-and-binary, upstream:ecma262-numeric-operator-dispatch, upstream:ecma262-numeric-operator-references, upstream:test262-interpretation]
---

# Native BigInt bitwise, shift and power operators

## Contract

Profile 59 completes the BigInt paths for the existing unary `~` and binary
`&`, `|`, `^`, `<<`, `>>`, and `**`, including their admitted compound forms.
BigInt unsigned right shift and its compound form retain the inherited TypeError.
Correct the conversion order of the existing `Math.pow` call on this tuple.
The existing Number kernels, numeric operator tariffs, grammar, opcodes, intrinsic
identity and canonical BigInt representation carry forward from profile 58.
This is an explicit native candidate governed by the
[admission decision](../decisions/bigint-operators-admission.md).

## Requirements

- **BIGINT-OPERATORS-COERCE-1** Unary `~` evaluates its operand, gets its value,
  and applies ToNumeric once.
  A binary operator evaluates and gets the left value, then evaluates and gets the
  right value, before applying ToNumeric first to the left and then to the right.
  Stop on the first abrupt completion.
  Each conversion uses the inherited number hint, receiver and guest hook semantics.
  A BigInt wrapper contributes whichever primitive its observable conversion returns.
  With both conversions complete, unlike numeric types throw ordinary TypeError.
  Two BigInts on `>>>` also throw ordinary TypeError, with the predecessor's work
  and without the new adapter dispatch.
  Two Numbers use the inherited operator kernel and debit sequence, including
  32-bit bitwise conversion, the five-bit Number shift count, unsigned Number
  result for `>>>`, and Number exponentiation.
  The exponentiation grammar retains its precedence, associativity and unary-base
  early errors.
- **BIGINT-OPERATORS-REFERENCE-1** For `**=`, `&=`, `|=`, `^=`, `<<=`,
  `>>=`, and `>>>=`, retain the single selected strict Reference and its already
  converted property key and receiver.
  Read once before evaluating and getting the right value.
  In [ECMAScript 2025 §§6.2.5.5–6](https://262.ecma-international.org/16.0/index.html#sec-getvalue),
  GetValue stores the converted property key in the Reference's `[[ReferencedName]]`.
  PutValue converts only a referenced name that is still awaiting property-key conversion.
  A compound assignment therefore uses the same converted key for the get and the set.
  Run the matching binary operation and perform one ordinary PutValue through the
  retained Reference only when it succeeds.
  Return the assigned value only after PutValue succeeds.
  Follow the inherited identifier, public member, private and super reference rules
  wherever those forms are already admitted.
  Retain and verify the same reference through an admitted suspension in RHS
  evaluation, with existing layouts and rollback.
  Neither a coercion throw, mixed-type or unsigned-shift TypeError, negative exponent,
  nor a resource trap can perform that assignment's PutValue.
  Earlier guest effects follow the inherited distinction between caught throws and
  delivery traps.
  Existing arithmetic and logical compound assignments keep their own behavior.
- **BIGINT-OPERATORS-BITWISE-1** Interpret BigInt bitwise operations with infinite
  two's-complement sign extension and return one canonical signed magnitude.
  Unary NOT equals `-x - 1`.
  Binary AND, OR and XOR operate on corresponding bits.
  The finite guard byte in the work schedule carries the infinite result sign
  through conversion back to magnitude, including when a carry needs the guard.
  Test the actual normalized magnitude before producing a Value.
  In particular NOT of the largest admitted positive magnitude exceeds the limit.
- **BIGINT-OPERATORS-SHIFT-1** A negative count reverses the requested signed shift
  direction.
  Left shift multiplies by the exact power of two and preserves sign.
  Arithmetic right shift divides by that power and rounds toward negative infinity.
  Sufficiently wide effective right shifts saturate to 0 or −1 by sign.
  Check a count against a proved bound on the canonical magnitude before narrowing
  it to a native shift index.
  Zero stays zero for any count.
  No BigInt count is reduced modulo a machine width or converted through Number.
- **BIGINT-OPERATORS-POWER-1** Two BigInt operands select exact signed integer power.
  A negative exponent throws ordinary RangeError for every base, including 0 and ±1.
  Exponent zero gives 1, including `0n ** 0n`.
  For positive exponent, bases 0 and 1 return themselves and base −1 uses the
  exponent's parity, even at maximum admitted exponent width.
  For other bases, use proved bit-width lower bounds for early cap rejection, then
  paid exact multiplication for the unresolved cases.
  Preserve the mathematical sign and reject an actual over-cap magnitude.
- **BIGINT-OPERATORS-MATH-POW-1** After ordinary call evaluation of callee and
  all argument expressions, `Math.pow` applies ToNumber to the first supplied
  argument or undefined, then ToNumber to the second supplied argument or undefined.
  A BigInt first argument or a number-hint conversion returning BigInt throws
  TypeError before any second-argument conversion.
  A second-argument expression may already have run before the native call.
  A normally converted NaN does not skip the second conversion, and an earlier
  thrown value propagates unchanged.
  Apply the existing one credit for each selected conversion and the existing
  one-credit Number kernel after two Number results.
  Keep the inherited receiver, arity, ignored extra argument, construct rejection,
  borrowed-call and intrinsic identity behavior.
  The `**` operator instead applies ToNumeric to both values and can dispatch BigInt.
- **BIGINT-OPERATORS-WORK-1** Apply the deterministic post-coercion schedule below
  only to a newly admitted BigInt request.
  Reserve variable work before scanning, allocating or computing the selected
  phase, including imported operands, scratch and result materialization.
  Use checked natural-number products and sums before deriving native indexes.
  No host allocation, interpreter or cache optimization changes the logical debit.
  Insufficient fuel and over-cap magnitude are delivery traps and run no guest
  catch or finally.
  They abandon staged records, queued jobs and outbound effects of the failed
  delivery under the inherited trap contract.
  Host allocation failure retains the inherited host failure boundary.
- **BIGINT-OPERATORS-ABI-1** Admit the tuple below only by an explicit fresh-store
  selector.
  Reuse predecessor Code framing, layout, values, continuation and manifest.
  Authenticate each exact source tuple, Code profile, schedule and manifest
  before execution and native transfer publication.
  The operator writes no scratch state or new point kind.
  Retain profile 58's existing results, fuel, unsupported branches and
  `Math.pow` coercion ordering when replaying its own authenticated tuple.
- **BIGINT-OPERATORS-QUAL-1** Qualify the arithmetic, conversion and reference paths
  with an independent integer oracle and directed locked guest tests.
  Run the pinned original strict Test262 operator, assignment and `Math.pow`
  cases relevant to the changes, retaining original flags, includes, selection,
  exclusions and release accounting.
  Keep reduced-harness diagnostics and direct probes separate.
  Compare retained profile 58 and profile 59 original results and classify every
  change.
  Exercise both exact profile 59 tuples in uninterrupted execution, cold native
  SQLite resume, and compatible native interchange and replay with exact and
  one-credit-short budgets, including a suspended compound reference.
  Compare guest result, fuel, frontier, effect order and publication and prove
  rejection before guest work or publication for incompatible or relabelled inputs.

## Post-coercion work schedule

Let `M = 131071` be the maximum magnitude bytes and `B = 8M` its maximum bit length.
The canonical payload is one sign byte and the minimal big-endian magnitude.
Use `m` and `n` for canonical magnitude byte widths and `b` for the bit length
of a nonzero magnitude.
Bit lengths use only width and the first magnitude byte.
All new requests pay one dispatch credit before classifications and size proofs.
That fixed work includes sign, zero and unit classification, each needed top byte,
parity from the last exponent byte, and bounded count comparison.
A limit used to select a shift or exponent is at most `B`.
Compare its width to the canonical count first, then read at most three count bytes
when the width permits.
No phase reads the rest of a wider count.

When the selected phase yields a normalized magnitude of `r` bytes, verify `r <= M`
before paying the `2 + r` signed-result charge and producing the result.
Static small results, shared inputs and cache hits pay this same charge wherever
specified below.
This charge is separate from inherited Value-occurrence, retention, encoding,
point-write and continuation tariffs.
An over-cap result uses the existing `bigint-magnitude-bytes` resource outcome.
An atomic fuel shortfall spends no credits for its failed phase.
Prior phase debits stay consumed.

### Bitwise operations

Let `k` be one for NOT and two for a binary operation.
Use `W = 1 + m` for NOT and `W = 1 + max(m, n)` for a binary operation.
After dispatch prepay `(k + 3)W` credits for the bounded bitwise pass.
Produce each operand's two's-complement bytes beginning at the least significant
end, with implicit zero magnitude padding and complement-plus-carry for negative
inputs.
Apply the selected bitwise operation bytewise into one `W`-byte scratch buffer.
The extra byte contains the result of the infinite sign extension.
When negative, complement and add one within that buffer to recover the magnitude.
Normalize by dropping high zero bytes and check the canonical magnitude before the
result debit.
The bulk charge covers `k` input streams and three result traversals for production,
sign conversion and normalization.
Use at most `M + 1` scratch bytes and constant scalar state, without materializing
two full input streams or an over-cap canonical payload.

### Signed shifts

Classify the effective direction from the opcode and the count's sign.
If the value is zero or the count is zero, use the result charge and finish.
For nonzero magnitude and effective right shift, if `q = |count| >= b`,
return zero for positive input or −1 for negative input with the result charge.
For effective left shift, reject if `q > B - b`.
Only decode a bounded `q` after the applicable comparison.

For the remaining shifts, let `W` be the output scratch bound:

| Direction | `W` |
| --- | ---: |
| Left | `ceil((b + q) / 8)` |
| Right of a positive value | `ceil((b - q) / 8)` |
| Right of a negative value | `ceil((b - q + 1) / 8)` |

Prepay `m + 2W` credits before accessing selected magnitude bytes or scratch.
Move bytes and partial bits directly between the canonical input and at most `W`
scratch bytes, including the zero fill on the left-shift path.
On the negative right-shift path, detect whether discarded bits are nonzero and
add one to the unsigned truncated result exactly when they are.
The extra bit in the bound covers the carry.
The charge covers one selected input scan and two output traversals, allowing
production and an in-place carry and normalization pass.
The bound is at most `M` bytes because the effective count in this phase is
positive and already checked.
Finish with the canonical result debit.

### Exponentiation

After dispatch, check the exponent sign before any fast path or capacity proof.
For nonnegative exponent, return the independent zero exponent result, then the
0 and ±1 base fast-path results, then the exponent-one result.
Each fast path pays its canonical result charge and uses fixed metadata work.

For `|base| >= 2` and exponent `e >= 2`, the result bit length is at least
`(b - 1)e + 1`, since `|base| >= 2^(b - 1)`.
Compare the canonical exponent with `floor((B - 1) / (b - 1))` before decoding it.
An exponent above the threshold proves overflow.
The upper bound `be` does not prove overflow when it exceeds `B`.
Use exact multiplication for the unresolved cases.

Prepay `bit_length(e) - 1` credits for the schedule over the remaining exponent bits.
Start the accumulator at the signed base for the leading one.
For each remaining bit from most to least significant, square the accumulator,
then multiply by the original signed base if the bit is one.
The intermediate exponents are positive and never exceed the final exponent.
Their magnitudes are nondecreasing, so rejecting an over-cap intermediate cannot
discard a fitting final result.
A signed multiply naturally yields the sign for the exponent prefix.

Immediately before each multiply, the two nonzero input bit lengths `a` and `c`
give the result lower bound `a + c - 1`.
If it exceeds `B`, trap before the leaf dispatch, using the prepaid schedule
credit for that iteration's scalar decisions.
If the lower bound fits, run exact multiplication, including when `a + c > B`.
Use the locked [arithmetic adapter](../registries/script-bigint-arithmetic.md#leaf-and-adapter)
with positive magnitude word widths `p` and `q`.
Pay its one dispatch credit, bulk `3(p + q) + pq`, and operand imports
`4(p + q)` in that order.
Then run the prepaid leaf, determine the exact canonical width and enforce the
magnitude cap before paying `2 + r` to materialize that product.
The result of the last multiply already pays this charge, so there is no
additional power-result debit.
Each multiply pays the same import costs when squaring or sharing operand backing.

Both operand word widths are at most 32,768.
Only one multiplication may hold scratch and imports at a time, each at most
65,536 words.
Retain the original input borrows, at most one previous canonical accumulator
and one newly paid canonical product of at most `M + 1` payload bytes each.
Release the previous accumulator when advancing and discard all scratch after
the operation.
No intermediate creates a guest-visible Value occurrence, survives a guest
callback or persists across deliveries.
The decoded exponent has at most 20 bits by the initial lower-bound check.

## Proposed native tuple

| Field | Development candidate |
| --- | --- |
| Script profile | 59 (`BigIntOperators59`) |
| Header after PIGIRON including NUL | `02 00 3b 00 01 00 00 00 00 00 00 00` |
| Wire and goal | Wire 2, Script 1, reserved zero |
| Base checkpoint and schedule | `59`, `pigiron-script-work-59` |
| Consumer invocation checkpoint and schedule | `59+consumer-invoke-1`, `pigiron-script-work-59+consumer-invoke-1` |
| Realm manifest | `locked-realm-bootstrap-v26` |

## Vectors

| Case | Required observation |
| --- | --- |
| Bitwise sign and width | Compare both signs, zero, all-one and all-zero tails, cancellation and widths around byte, word and maximum-width boundaries. Exercise `~0n === -1n`, `~(-1n) === 0n`, mixed-width negative sign extension and actual over-cap NOT of an all-ones positive magnitude. |
| Signed and unsigned shifts | Exercise positive and negative counts, exact boundaries around zero, byte and word shifts, and saturating shifts at and above the input bit length in both opcode directions. Use maximum-width counts of both signs, zero inputs, and actual left capacity edges. Verify TypeError and no write for `>>>=`, after both required numeric conversions. |
| Power range and capacity | Check negative exponents on 0 and ±1, `0n ** 0n`, huge positive even and odd exponents on −1, and positive and negative ordinary bases. Exercise provably oversized exponents, exact-bound fitting results and ambiguous upper bounds where exact multiply must distinguish fitting from oversized results. |
| Operand and reference order | Log left and right evaluation, gets, number-hint hooks, exact throws and one setter through every admitted compound form. Include real BigInt wrappers, hooks yielding Number or BigInt, key conversion, a reentrant getter and a throwing setter. |
| Math.pow distinction | Compare a BigInt-producing base hook and a side-effecting or throwing exponent hook in `Math.pow` and `**`. Verify ordinary argument evaluation runs first, a ToNumber failure skips the later hook, NaN permits it, and the Number-only result and fuel stay equal. |
| Native persistence and grants | Apply fast paths and actual arithmetic under exact and one-short grants at each charged phase. Exercise arithmetic failure after a normal RHS and retry a committed suspension after SQLite reopen, then repeat under native interchange for both tuples. Compare rollback observations, including staged writes, jobs and outbound effects. |

At a 17-bit cap in an isolated size-proof fixture, `256 ** 2` fits and
`511 ** 2` overflows.
Both bases have nine bits, and the same 17-to-18-bit product bound requires exact
computation in each case.

Adapter-only debit controls, excluding inherited conversion and result-occurrence work:

| BigInt request | Exact credits or error phase | One-credit-short observation |
| --- | --- | --- |
| `~1n` | `1 + 8 + 3 = 12`, result −2 | Traps at result with 9 consumed |
| `1n & 1n` | `1 + 10 + 3 = 14`, result 1 | Traps at result with 11 consumed |
| `-3n >> 1n` | `1 + 3 + 3 = 7`, result −2 | Traps at result with 4 consumed |
| `2n ** 3n` | One dispatch, one exponent-bit credit and two 19-credit multiplies, for 40 total | Traps at the last result debit with 37 consumed |
| `0n ** -1n` | One dispatch followed by RangeError | Zero credits trap at dispatch before RangeError |

At the production cap, cube both `3 × 2^349521` and `2^349523 − 1`.
Both final multiplications have possible widths from 1,048,568 through 1,048,569 bits.
The first cube equals `27 × 2^1048563` and fits exactly.
The second cube requires 1,048,569 bits and traps before the canonical-result debit.
The same preflight and exact multiplication path must distinguish these cases.

## Decisions

The [native operator admission decision](../decisions/bigint-operators-admission.md)
selects the tuple, shared numeric boundaries and bounded integer algorithms.

## Open questions

Native implementation and qualification of this tuple are pending.
Browser enrollment and browser interchange require their independent qualification.
