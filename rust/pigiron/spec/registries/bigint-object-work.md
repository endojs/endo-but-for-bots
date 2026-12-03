---
id: bigint-object-work
kind: registry
target: rust
depends: [bigint-guest-objects, bigint-guest-arithmetic, bigint-representation, array-prototype-to-string]
affects: [BIGINT-OBJECT-WORK-1, BIGINT-OBJECT-CALL-1, BIGINT-OBJECT-STATIC-1, BIGINT-OBJECT-TEXT-1, BIGINT-OBJECT-NUMBER-1]
---

# Profile 57 BigInt object and conversion work

These debits are specific to the profile 57 native successor.
Charge them in the shown order after ordinary call entry and guest coercion, unless a row
specifies a debit before inspecting an operand.
Keep inherited native call, property access, allocation, turn, and storage costs.
The ordinary native entry debit is one.
The BigInt payload cap is 131,072 bytes including the sign.
The largest magnitude therefore contains 1,048,568 bits.
The String cap is 65,536 UTF-16 units.
A refused debit consumes nothing at its site and performs none of the work it funds.
Earlier debits remain charged.
Guest traps and delivery rollback follow the existing contract.

## Canonical output and wrappers

Canonical result emission uses the predecessor arithmetic result debit of payload width
plus one, covering the existing BigInt tag, before allocating or exporting bytes.
Zero has a one-byte payload.
An unchanged BigInt value can retain its existing immutable backing without an emission
charge.
For runtime conversion buffers, reserve at the funded size and report a refusal through the
existing storage error boundary.
A mathematically oversized result uses `bigint-magnitude-bytes`.
An oversized rendered String uses `string-code-units`.

Charge one for actual wrapper object allocation, then use the existing BigInt point
write tariff for the wrapper companion: key width plus two times the encoded Value width
with no additional body prefix.
There is no allocation tariff for a lookup-only primitive GetV shortcut.
A brand lookup charges one before the fixed object kind check, including an invalid receiver.
An actual wrapper reads only its selected companion.
Use the existing BigInt pre-copy read tariff with a zero offset, one full encoded body
width for reading and one for decoding, after bounded framing.
The header check never materializes the companion.

## Numeric conversion

- **Number to BigInt:** debit one to classify integral binary64 input and obtain its
  sign and exponent. Fractions, NaN, and infinities throw RangeError here.
  For nonzero, let `L` be the ceiling of the exact magnitude bit count divided by
  32. Debit `4 × L` before allocating or initializing that many magnitude limbs.
  Recover the represented significand and shift it into the selected limbs.
  Emit the exact canonical payload with the result debit above.
  Either zero sign skips the limb debit and emits canonical zero.
- **BigInt to Number:** debit one to inspect canonical framing, sign, and magnitude
  width, including the high byte. Canonical zero returns positive zero.
  Width above 1,024 bits returns signed Infinity without traversing the magnitude.
  Otherwise debit the magnitude byte length, then inspect up to its complete bit
  content for a 53-bit significand, round bit, and sticky evidence.
  Apply ties-to-even and exponent carry, including exactly the halfway overflow.
  There is no output allocation or payload debit.
  This conversion is used by the explicit Number call and construction path only.

## Runtime StringIntegerLiteral

For `N` UTF-16 input units, debit `1 + 2 × N` before inspecting any units.
This covers exact ECMAScript whitespace and line terminator trimming, radix and sign
recognition, the complete digit validation and removal of leading zeroes.
No parser scan occurs before that debit.
An invalid spelling throws SyntaxError with no conversion debit.
A valid all-zero or empty String emits canonical zero.

For `D > 0` significant digits, let `L` be the ceiling of the conservative bit bound
divided by 32. The bit bound is `ceil(10 × D / 3)` for decimal and `D × k` for radix
`2^k`. Decimal conversion processes groups of at most nine digits, so
`C = ceil(D / 9)`. Debit `D + 4 × L + L × C` for decimal.
For binary, octal and hexadecimal debit `D + 4 × L`.
This prepayment covers the second digit pass, writing the magnitude limbs and their
final normalization, and at most one bounded limb multiply-add pass per decimal group.
Then apply the ordinary canonical result debit.
Use the exact result width or a proven lower bound for cap checks, never a conservative
upper estimate to reject a result.

## Width operations

After ToIndex and ToBigInt complete, debit one to classify input magnitude and the
requested mathematical width.
At width zero emit canonical zero, or retain the input if it was already zero.
Retain an unchanged result for canonical zero, a signed width strictly greater than the
input's magnitude bits, or an unsigned width at least the nonnegative input's magnitude bits.
An exactly signed-minimum result may use the ordinary residue calculation.
A negative unsigned input with requested width beyond the magnitude cap necessarily
produces an oversized result and stops after the shape debit.
Other admitted width transformations use `W = ceil(bits / 8)` bytes.
Debit `4 × W` before allocating the residue. This covers low-byte import,
possible complement and increment, a possible second sign-magnitude conversion, and
normalization. Mask the top partial byte and read its sign bit only for signed conversion.
Emit using the canonical output debit.
These steps never allocate or construct a modulus separately.

## Radix rendering

After receiver-brand and radix validation, default/radix 10 and no-Intl locale rendering
reuse the exact profile-56 decimal tariff:
zero costs two; otherwise with `L` magnitude limbs, import costs `4 × L`,
each decimal chunk costs `L` for the division pass plus four for retaining the chunk,
and final output costs twice its exact UTF-16 unit count including sign.

Other radices use the same import, division and output debits.
The division base is the largest power `radix^k` fitting a u32.
After import, reserve chunk capacity `C` by debiting `4 × C`.
Use the smaller of `ceil(32 × L / floor(log2(base)))` and
`ceil(65536 / k) + 1` for `C`. This prepays one allocation with no growth copies.
Each pass operates over at most the initial `L` limbs.
Retain at most `ceil(65536 / k)` chunks for an admitted result, plus a single funded
lookahead chunk if required to establish the exact limit.
When saved chunks already imply more than 65,536 units, refuse without rendering.
Check exact digit and sign width before the final output debit and allocation.
No extra output debit is taken on return.

## Native restart and browser transfer evidence

The native SQLite test in `tests/bigint_objects_checkpoint.rs` starts a separate
process to create the checkpoint, reopens it, and compares a one-credit-short delivery
and its exact-budget replay against the successful control.
The producer and receiver also exercise typed checkpoint transfer.
The fixture preserves distinct wrappers with equal magnitudes, boxed zero, saved and
bound method identities, and an async activation awaiting its reply.

| Fixture and phase | Consumed credits |
| --- | ---: |
| Base profile 57, seed | 12,026 |
| Base profile 57, settle | 29,534 |
| Base profile 57, verify | 27,802 |
| Consumer invocation, release the suspended call | 1,566 |

The browser driver `browser/test-vm.mjs` runs these fixtures as `bigint-objects`
and `consumer-invoke-bigint-objects`.
Chrome 158 and the optimized native executable agreed on the checkpoint transfers.
At 1,565 credits the consumer checkpoint still contained the pending invocation
and its outbox was empty.
At 1,566 credits it retired the invocation and published the single byte 42.
The base fixture's 100,000-credit setup allowance covers construction of its large
test value. The measured delivery costs above use the profile 57 schedules.
