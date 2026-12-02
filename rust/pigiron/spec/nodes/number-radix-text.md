---
id: number-radix-text
kind: behaviour
target: rust
world: closed
prefix: RADIX-TEXT
depends: []
sources: [upstream:ecma262-number-radix-text]
---

# Deterministic Number radix text

## Contract

Implement [Number::toString] over canonical binary64 bits and radices 2 through
36 inclusive. ECMAScript permits more than one shortest result in some cases.
Use its Note 2 choice for every radix in this unit. Among radix significands
that round to the input with minimum digit count, choose closest exact
mathematical value and then prefer an even significand. If two such candidates
still tie, choose the smaller magnitude. Compare exact rational values,
including at changes of exponent and asymmetric rounding intervals at powers
of two. The finite maximum uses the overflow midpoint as its upper boundary.
Midpoint inclusivity follows binary64 round-to-nearest, ties-to-even.
Render the k digits of the chosen significand s from the first r characters
of `0123456789abcdefghijklmnopqrstuvwxyz`. Let n satisfy represented magnitude
= s × r^(n − k). Use positional notation for every nondecimal radix and for
decimal n between −5 and 21 inclusive. If n ≥ k, append n − k zeros.
If 0 < n < k, insert a point after digit n. Otherwise emit `0.` followed by
−n zeros and then the digits. For remaining decimal values place the
point after the first digit when k > 1. Then append lowercase `e`, a sign,
and the unpadded decimal magnitude of n − 1. Prefix a minus for negative
finite nonzero values. Emit `NaN`, `0` for either zero, `Infinity` for positive
infinity and `-Infinity` for negative infinity in every radix.

Bound output by 1,077 ASCII bytes and all arithmetic by the binary64 and
radix domains. A search implementation need try at most 57 significant
digits. For a positive finite magnitude x, choose the integer p with
r^p ≤ x < r^(p + 1). A 57-digit grid in this bucket has spacing r^(p − 56),
at most x / 2^56. The smaller adjacent binary64 gap is at least x / 2^53,
also at powers of two and in the subnormal range. The floor grid point
therefore lies strictly inside the rounding interval and within this
bucket. Normalize shorter candidates across a radix power before comparing.
In radix two, an exact binary64 expansion needs at most 1,074 places
after the point and 1,024 before it, with a total bound of 1,077 including
the sign, point and leading zero. In higher radices the possible position
of the first nonzero digit is closer to the point and the 57-digit ceiling
suffices for the same output bound. The unit may allocate its bounded
scratch and output, and uses no locale, guest state or IO.

```rust
pub fn number_radix_text(bits: u64, radix: u8) -> Option<String>;
```

Return None for an out-of-range radix or a NaN encoding other than
`0x7ff8000000000000`. The leaf has no fuel counter.
The caller debits one kernel credit for zero, nonfinite input or radix ten.
For other finite inputs, before invoking the kernel debit
`1 + ceil((56 + abs(e)) / 64)` credits, where e is the base-two exponent of the
leading set bit of the absolute exact finite Number. This is a deterministic
input bound for radix significant digits and positional displacement.
Guest radix coercion and result work belong to the caller.

## Requirements

- **RADIX-TEXT-ROUND-1** Choose an exact shortest round-tripping significand
  and resolve ties as specified, then format it with the correct radix and sign.
- **RADIX-TEXT-BOUND-1** Bound all arithmetic and output by the finite binary64
  and radix domains. Consume no locale, entropy, heap records, or host services.

## Vectors

- **RADIX-TEXT-ROUND-1** Use an independent arbitrary-precision interval oracle.
  Validate shortestness and ties as well as exact text for signed zeros,
  infinities, NaN, subnormal endpoints, adjacent powers of two, decimal threshold
  neighbors, and near-maximum inputs across radices 2, 3, 10, 16, and 36.
  Include radix power neighbors and values for which an exact expansion is
  longer than the specified shortest one.
- **RADIX-TEXT-BOUND-1** Check the least subnormal and maximum finite Number in
  every radix. Validate invalid inputs and compare fixed vectors across targets.

## Decisions

- [Canonical Number radix text](../decisions/number-radix-text-choice.md)

## Open questions

None.

[Number::toString]: https://262.ecma-international.org/16.0/#sec-numeric-types-number-tostring
