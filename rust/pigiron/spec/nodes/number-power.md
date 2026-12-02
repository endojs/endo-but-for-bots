---
id: number-power
kind: behaviour
target: rust
world: closed
prefix: NUMBER-POWER
depends: []
---

# Deterministic Number power

## Contract

The unit is pure and total over the full binary64 encoding, including signed zeros
and every NaN payload. It uses no allocation, host service or external state.

```rust
pub fn exponentiate(base_bits: u64, exponent_bits: u64) -> u64;
```

Return canonical NaN bits `0x7ff8000000000000` for every NaN result.
Apply the ES2025 [Number::exponentiate][pow] classification in this order.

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

## Requirements

- **NUMBER-POWER-CLASSIFY-1** Apply the ordered table to all input encodings,
  canonicalizing NaNs and preserving the specified signs of zero and infinity.
  Determine exponent integrality and parity from the input bits across the full
  binary64 range.
- **NUMBER-POWER-FINITE-1** Return the bit result of the pinned finite magnitude
  algorithm and scaling path, with the sign from the classification table.
  This includes the early exits, square root and both overflow and underflow.
- **NUMBER-POWER-BOUNDS-1** Use safe Rust and bounded fixed-width scratch space,
  with no allocation, external state or host service. Publish operation-count and
  scratch-space bounds for all paths, including any software primitives used for
  square root or rounding.
- **NUMBER-POWER-TARGETS-1** Produce the same bits in native and browser Wasm
  builds. Audit both linkages for target-selected approximations, dynamic rounding
  state, system libc and other host dependencies ruled out by the contract.

## Vectors

### NUMBER-POWER-CLASSIFY-1 and NUMBER-POWER-FINITE-1

All values below are hexadecimal binary64 encodings. Check table precedence,
signed special cases and parity both sides of the all-even threshold.

| Base bits | Exponent bits | Result bits |
| --- | --- | --- |
| `fff0000000000001` | `8000000000000000` | `3ff0000000000000` |
| `3ff0000000000000` | `fff8000000000042` | `7ff8000000000000` |
| `7ff8000000000042` | `4000000000000000` | `7ff8000000000000` |
| `fff0000000000000` | `4008000000000000` | `fff0000000000000` |
| `fff0000000000000` | `bff0000000000000` | `8000000000000000` |
| `fff0000000000000` | `bfe0000000000000` | `0000000000000000` |
| `8000000000000000` | `4008000000000000` | `8000000000000000` |
| `8000000000000000` | `bff0000000000000` | `fff0000000000000` |
| `8000000000000000` | `3fe0000000000000` | `0000000000000000` |
| `0000000000000000` | `fff0000000000000` | `7ff0000000000000` |
| `bff0000000000000` | `7ff0000000000000` | `7ff8000000000000` |
| `3ff0000000000000` | `fff0000000000000` | `7ff8000000000000` |
| `3ff0000000000001` | `7ff0000000000000` | `7ff0000000000000` |
| `3ff0000000000001` | `fff0000000000000` | `0000000000000000` |
| `3fefffffffffffff` | `7ff0000000000000` | `0000000000000000` |
| `3fefffffffffffff` | `fff0000000000000` | `7ff0000000000000` |
| `c000000000000000` | `3fe0000000000000` | `7ff8000000000000` |
| `bff0000000000000` | `4330000000000001` | `bff0000000000000` |
| `bff0000000000000` | `433fffffffffffff` | `bff0000000000000` |
| `bff0000000000000` | `4340000000000000` | `3ff0000000000000` |
| `c000000000000000` | `c090cc0000000000` | `8000000000000000` |
| `c000000000000000` | `408ff80000000000` | `ffe0000000000000` |
| `4000000000000000` | `4090000000000000` | `7ff0000000000000` |

### NUMBER-POWER-FINITE-1 pinned reference examples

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

### NUMBER-POWER-BOUNDS-1 and NUMBER-POWER-TARGETS-1

- Review every branch against the pinned source, including difficult-case handling
  and the published operation-count and scratch-space bounds. Inspect the native
  and browser Wasm linkage for prohibited imports. Exercise the classification and
  finite vectors in both builds and require exact agreement with the expected bits.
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
  approximation branch. Run the same bit corpus through native and browser Wasm
  builds of the closed unit. Report pinned target builds and exact mismatches.
- Characterize approximation error with pinned [GNU MPFR][mpfr] offline.
  Decode inputs exactly, use precision 53, MPFR exponent limits
  `emin = -1073` and `emax = 1024`, and round-to-nearest-even `mpfr_pow`
  followed by `mpfr_subnormalize` with the original ternary result.
  Follow the manual's binary64 emulation procedure. Report deviations from
  correct rounding separately from required agreement with the fdlibm reference.

## Integration boundary

The [exponentiation registry](../registries/script-exponentiation.md) owns conversions,
call and operator dispatch, fuel and checkpoint behavior. Its fixed charge depends on
the published bounds. Numeric scratch state is local to one synchronous kernel call.

## Decisions

- [Number power reference](../decisions/number-power-reference.md)

## Open questions

None for the observable Number result.

[pow]: https://262.ecma-international.org/16.0/#sec-numeric-types-number-exponentiate
[core-paper]: https://arith2023.arithsymposium.org/papers/Towards%20a%20Correctly-Rounded%20and%20Fast%20Power%20Function%20in%20Binary64%20Arithmetic.pdf
[fd-pow]: https://netlib.org/fdlibm/e_pow.c
[fd-scale]: https://netlib.org/fdlibm/s_scalbn.c
[fd-sqrt]: https://netlib.org/fdlibm/e_sqrt.c
[mpfr]: https://www.mpfr.org/mpfr-4.2.2/mpfr.html
[worst]: https://core-math.gitlabpages.inria.fr/worst.html
