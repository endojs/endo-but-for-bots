#![forbid(unsafe_code)]

//! Deterministic binary64 power using the pinned fdlibm finite approximation.
//!
//! # Number power bounds and target qualification
//!
//! The operation bounds count executed source arithmetic, comparisons, conversions,
//! word operations and loop control.
//! Locals, tuple construction and constants use fixed storage.
//! The bounds describe algorithmic work per call for fixed credit, independent of
//! the input encodings.
//!
//! | Path | Binary64 operations | Fixed-width integer and control operations |
//! | --- | ---: | ---: |
//! | Exceptional classification or exact exit | 0 | 128 |
//! | Reciprocal or square | 1 | 128 |
//! | Half-power | 0 | 1024 |
//! | Huge exponent, immediate overflow or underflow | 0 | 128 |
//! | Huge exponent, split logarithm and reconstruction | 64 | 256 |
//! | Midrange split logarithm and reconstruction, including subnormal scaling | 96 | 256 |
//!
//! Classification and early dispatch fit within 128 integer operations.
//! The near-one logarithm has at most 16 binary64 operations.
//! The midrange split logarithm, including subnormal normalization and the exact
//! integer conversion, has at most 56.
//! The split product and either cutoff use at most 8.
//! Rounding the integral scale, reconstruction and final scaling together use at
//! most 32.
//! Paths that exit at a cutoff omit reconstruction.
//! On the general paths, the 256 integer operation bound allows 128 additional
//! operations for word manipulation, comparisons and control after classification
//! and dispatch.
//! The half-power uses 53 restoring steps, each with at most 16 integer and control
//! operations including loop bookkeeping.
//! Classification, dispatch, setup and rounding fit in the remaining 176.
//! Leading-zero count is a primitive on a single 64-bit word.
//!
//! Finite subnormal inputs in the logarithm become normal after exact scaling by
//! 2^53.
//! The normalized high fraction selects interval 0 or 1 directly.
//! The power-product cutoff checks leave absolute magnitude at most 1075.
//! The reconstruction shift gate then gives a pre-adjustment exponent in −1..=10
//! and, after the high-word increment, an exponent in 0..=10.
//! The shift counts are respectively 0..=11, 0..=10 and 10..=20.
//! The final high-word adjustment uses modulo-2^32 addition and interprets the
//! adjusted word as signed for the exponent check.
//! The positive reconstruction lies in [0.5, 2) and the scale lies in
//! −1075..=1024, so only the normal-input cases of the pinned scaling routine
//! are reachable.
//! Its subnormal branch adjusts the biased exponent into 1..=54 before the
//! multiply by 2^−54.
//!
//! For half-power the nonzero subnormal fraction needs a normalization shift in
//! 1..=52.
//! Exponent parity makes the radicand at most 106 bits, delivered as 53 pairs
//! through one 64-bit word and implicit zero padding.
//! Before the last pair the partial root is below 2^52 and the remainder is at most
//! twice the root.
//! The shifted remainder and trial therefore stay below 2^55.
//! The exact halfway threshold for rounding the root is strictly between two
//! integers, so comparison of the final integer remainder with the root implements
//! round-to-nearest-even without a floating-point operation or rounding-mode probe.
//!
//! All reachable scratch is fixed width with no recursion, heap allocation or
//! variable-size storage.
//! A conservative source budget of 64 scalar slots of at most eight bytes per
//! active function covers parameters, named locals and expression temporaries.
//! At most five functions are active at once, including the public classifier and
//! the leaf word helper.
//! The resulting source scratch budget is 2,560 bytes.
//! Machine frame overhead and Wasm engine call-stack representation are
//! compiler- and engine-dependent.
//!
//! The optimized Rust 1.91.1 build (LLVM 21.1.2) for aarch64-apple-darwin allocated
//! 32 bytes of native stack in the kernel and had no undefined object symbols.
//! The corresponding wasm32-unknown-unknown build emitted only an internal call
//! from the classifier to the finite kernel, with no linear-memory stack use.
//! Both use primitive binary64 arithmetic and integer square root.
//! They contain no FMA, external math calls or rounding-mode probes.
//! Native embeddings must keep round-to-nearest-even and gradual underflow
//! enabled when entering the kernel.
//! Final native and browser artifacts and the shared bit corpus are qualified by
//! the closed-unit target checks.

// From e_pow.c 1.5 (2004-04-22), https://netlib.org/fdlibm/e_pow.c
/*
 * ====================================================
 * Copyright (C) 2004 by Sun Microsystems, Inc. All rights reserved.
 *
 * Permission to use, copy, modify, and distribute this
 * software is freely granted, provided that this notice
 * is preserved.
 * ====================================================
 */

const SIGN: u64 = 0x8000_0000_0000_0000;
const INFINITY: u64 = 0x7ff0_0000_0000_0000;
const NAN: u64 = 0x7ff8_0000_0000_0000;
const ONE: u64 = 0x3ff0_0000_0000_0000;
const FRACTION: u64 = 0x000f_ffff_ffff_ffff;

#[derive(PartialEq, Eq)]
enum IntegerKind {
    NonIntegral,
    Even,
    Odd,
}

// Called with a nonzero exponent magnitude after the NaN check.
fn integer_kind(magnitude: u64) -> IntegerKind {
    if magnitude == INFINITY || magnitude < ONE {
        return IntegerKind::NonIntegral;
    }
    let exponent = (magnitude >> 52) as i32 - 1023;
    if exponent >= 53 {
        return IntegerKind::Even;
    }
    // Here exponent is in 0..=52 and the leading significand bit is implicit.
    let fraction_width = (52 - exponent) as u32;
    let significand = (magnitude & FRACTION) | (1 << 52);
    if significand & ((1 << fraction_width) - 1) != 0 {
        IntegerKind::NonIntegral
    } else if (significand >> fraction_width) & 1 != 0 {
        IntegerKind::Odd
    } else {
        IntegerKind::Even
    }
}

/// Apply ECMAScript classification and evaluate the pinned finite power.
// req: NUMBER-POWER-CLASSIFY-1
pub fn exponentiate(base_bits: u64, exponent_bits: u64) -> u64 {
    let exponent = exponent_bits & !SIGN;
    if exponent > INFINITY {
        return NAN;
    }
    if exponent == 0 {
        return ONE;
    }
    let base = base_bits & !SIGN;
    if base > INFINITY {
        return NAN;
    }

    let parity = integer_kind(exponent);
    let negative_base = base_bits & SIGN != 0;
    let negative_exponent = exponent_bits & SIGN != 0;
    let sign = if negative_base && parity == IntegerKind::Odd {
        SIGN
    } else {
        0
    };

    if base == INFINITY {
        return sign | if negative_exponent { 0 } else { INFINITY };
    }
    if base == 0 {
        return sign | if negative_exponent { INFINITY } else { 0 };
    }
    if exponent == INFINITY {
        if base == ONE {
            return NAN;
        }
        return if (base > ONE) != negative_exponent {
            INFINITY
        } else {
            0
        };
    }
    if negative_base && parity == IntegerKind::NonIntegral {
        return NAN;
    }
    sign | finite_power(base, exponent_bits).to_bits()
}

#[inline]
fn high_word(x: f64) -> u32 {
    (x.to_bits() >> 32) as u32
}

#[inline]
fn with_high_word(x: f64, high: u32) -> f64 {
    f64::from_bits((u64::from(high) << 32) | (x.to_bits() & 0xffff_ffff))
}

#[inline]
fn high_part(x: f64) -> f64 {
    f64::from_bits(x.to_bits() & 0xffff_ffff_0000_0000)
}

const L1: f64 = f64::from_bits(0x3fe3_3333_3333_3303);
const L2: f64 = f64::from_bits(0x3fdb_6db6_db6f_abff);
const L3: f64 = f64::from_bits(0x3fd5_5555_518f_264d);
const L4: f64 = f64::from_bits(0x3fd1_7460_a91d_4101);
const L5: f64 = f64::from_bits(0x3fcd_864a_93c9_db65);
const L6: f64 = f64::from_bits(0x3fca_7e28_4a45_4eef);
const P1: f64 = f64::from_bits(0x3fc5_5555_5555_553e);
const P2: f64 = f64::from_bits(0xbf66_c16c_16be_bd93);
const P3: f64 = f64::from_bits(0x3f11_566a_af25_de2c);
const P4: f64 = f64::from_bits(0xbebb_bd41_c5d2_6bf1);
const P5: f64 = f64::from_bits(0x3e66_3769_72be_a4d0);
const LG2: f64 = f64::from_bits(0x3fe6_2e42_fefa_39ef);
const LG2_H: f64 = f64::from_bits(0x3fe6_2e43_0000_0000);
const LG2_L: f64 = f64::from_bits(0xbe20_5c61_0ca8_6c39);
// The exact source decimal 8.0085662595372944372e-17 rounded to binary64.
const OVT: f64 = f64::from_bits(0x3c97_1547_652b_82fe);
const CP: f64 = f64::from_bits(0x3fee_c709_dc3a_03fd);
const CP_H: f64 = f64::from_bits(0x3fee_c709_e000_0000);
const CP_L: f64 = f64::from_bits(0xbe3e_2fe0_145b_01f5);
const IVLN2: f64 = f64::from_bits(0x3ff7_1547_652b_82fe);
const IVLN2_H: f64 = f64::from_bits(0x3ff7_1547_6000_0000);
const IVLN2_L: f64 = f64::from_bits(0x3e54_ae0b_f85d_df44);

// req: NUMBER-POWER-FINITE-1
fn finite_power(base: u64, exponent: u64) -> f64 {
    let x = f64::from_bits(base);
    let y = f64::from_bits(exponent);
    match exponent {
        ONE => return x,
        NEGATIVE_ONE => return 1.0 / x,
        0x4000_0000_0000_0000 => return x * x,
        0x3fe0_0000_0000_0000 => return f64::from_bits(sqrt_bits(base)),
        _ if base == ONE => return 1.0,
        _ => {}
    }
    let ix = high_word(x);
    let iy = high_word(y) & 0x7fff_ffff;
    let (log_high, log_low) = if iy > 0x41e0_0000 {
        let y_negative = exponent & SIGN != 0;
        if iy > 0x43f0_0000 {
            if ix <= 0x3fef_ffff {
                return if y_negative { f64::INFINITY } else { 0.0 };
            }
            if ix >= 0x3ff0_0000 {
                return if y_negative { 0.0 } else { f64::INFINITY };
            }
        }
        if ix < 0x3fef_ffff {
            return if y_negative { f64::INFINITY } else { 0.0 };
        }
        if ix > 0x3ff0_0000 {
            return if y_negative { 0.0 } else { f64::INFINITY };
        }

        // Near one, a short Taylor polynomial suffices for the split log.
        let t = x - 1.0;
        let w = (t * t) * (0.5 - t * (0.333_333_333_333_333_3 - t * 0.25));
        let u = IVLN2_H * t;
        let v = t * IVLN2_L - w * IVLN2;
        let log_high = high_part(u + v);
        (log_high, v - (log_high - u))
    } else {
        split_log2(x, ix)
    };

    let y_high = high_part(y);
    let product_low = (y - y_high) * log_high + y * log_low;
    let product_high = y_high * log_high;
    let z = product_low + product_high;
    let word = high_word(z);
    if word as i32 >= 0x4090_0000 {
        if z.to_bits() != 0x4090_0000_0000_0000 || product_low + OVT > z - product_high {
            return f64::INFINITY;
        }
    } else if word & 0x7fff_ffff >= 0x4090_cc00
        && (z.to_bits() != 0xc090_cc00_0000_0000 || product_low <= z - product_high)
    {
        return 0.0;
    }

    exp2_split(product_high, product_low, word)
}

const NEGATIVE_ONE: u64 = SIGN | ONE;

fn split_log2(mut x: f64, mut high: u32) -> (f64, f64) {
    let mut exponent = 0;
    if high < 0x0010_0000 {
        x *= f64::from_bits(0x4340_0000_0000_0000);
        high = high_word(x);
        exponent -= 53;
    }
    exponent += (high >> 20) as i32 - 1023;
    let fraction = high & 0x000f_ffff;
    high = fraction | 0x3ff0_0000;
    // The reference indexes only 0 and 1. Select their constants together.
    let (interval, bp, dp_h, dp_l) = if fraction <= 0x3988e {
        (0, 1.0, 0.0, 0.0)
    } else if fraction < 0xbb67a {
        (
            1,
            1.5,
            f64::from_bits(0x3fe2_b803_4000_0000),
            f64::from_bits(0x3e4c_fdeb_43cf_d006),
        )
    } else {
        exponent += 1;
        high -= 0x0010_0000;
        (0, 1.0, 0.0, 0.0)
    };
    x = with_high_word(x, high);

    let u = x - bp;
    let v = 1.0 / (x + bp);
    let s = u * v;
    let s_h = high_part(s);
    let t_h = with_high_word(
        0.0,
        ((high >> 1) | 0x2000_0000) + 0x0008_0000 + (interval << 18),
    );
    let t_l = x - (t_h - bp);
    let s_l = v * ((u - s_h * t_h) - s_h * t_l);

    let s2 = s * s;
    let r = s2 * s2 * (L1 + s2 * (L2 + s2 * (L3 + s2 * (L4 + s2 * (L5 + s2 * L6)))));
    let r = r + s_l * (s_h + s);
    let s2 = s_h * s_h;
    let t_h = high_part(3.0 + s2 + r);
    let t_l = r - ((t_h - 3.0) - s2);

    let u = s_h * t_h;
    let v = s_l * t_h + t_l * s;
    let p_h = high_part(u + v);
    let p_l = v - (p_h - u);
    let z_h = CP_H * p_h;
    let z_l = CP_L * p_h + p_l * CP + dp_l;
    let t = f64::from(exponent);
    let log_high = high_part(((z_h + z_l) + dp_h) + t);
    let log_low = z_l - (((log_high - t) - dp_h) - z_h);
    (log_high, log_low)
}

fn exp2_split(mut product_high: f64, product_low: f64, word: u32) -> f64 {
    let magnitude = word & 0x7fff_ffff;
    let mut scale = 0;
    if magnitude > 0x3fe0_0000 {
        // The cutoff tests give |z| <= 1075. This range yields k in -1..=10
        // before the high-word increment and 0..=10 afterwards.
        let k = (magnitude >> 20) as i32 - 1023;
        let rounded = word + (0x0010_0000 >> (k + 1));
        let k = ((rounded & 0x7fff_ffff) >> 20) as i32 - 1023;
        let integral = rounded & !(0x000f_ffff >> k);
        let n = ((rounded & 0x000f_ffff) | 0x0010_0000) >> (20 - k);
        scale = if (word as i32) < 0 {
            -(n as i32)
        } else {
            n as i32
        };
        product_high -= with_high_word(0.0, integral);
    }

    let t = high_part(product_low + product_high);
    let u = t * LG2_H;
    let v = (product_low - (t - product_high)) * LG2 + t * LG2_L;
    let z = u + v;
    let w = v - (z - u);
    let t = z * z;
    let t1 = z - t * (P1 + t * (P2 + t * (P3 + t * (P4 + t * P5))));
    let r = (z * t1) / (t1 - 2.0) - (w + z * w);
    let z = 1.0 - (r - z);
    let adjusted = high_word(z).wrapping_add((scale as u32) << 20);
    if (adjusted as i32) >> 20 <= 0 {
        scale_small(z, scale)
    } else {
        with_high_word(z, adjusted)
    }
}

// From s_scalbn.c 1.3 (1995-01-18), https://netlib.org/fdlibm/s_scalbn.c
/*
 * ====================================================
 * Copyright (C) 1993 by Sun Microsystems, Inc. All rights reserved.
 *
 * Developed at SunSoft, a Sun Microsystems, Inc. business.
 * Permission to use, copy, modify, and distribute this
 * software is freely granted, provided that this notice
 * is preserved.
 * ====================================================
 */

// Reconstruction supplies a positive normal in [0.5, 2) and a bounded scale.
// The signed adjusted-word test selects only biased exponents <= 0.
fn scale_small(x: f64, scale: i32) -> f64 {
    let high = high_word(x);
    let exponent = ((high & 0x7ff0_0000) >> 20) as i32 + scale;
    if exponent <= -54 {
        return 0.0;
    }
    let scaled = with_high_word(x, (high & 0x800f_ffff) | (((exponent + 54) as u32) << 20));
    scaled * f64::from_bits(0x3c90_0000_0000_0000)
}

// Integer square-root method from e_sqrt.c 1.3 (1995-01-18),
// https://netlib.org/fdlibm/e_sqrt.c
/*
 * ====================================================
 * Copyright (C) 1993 by Sun Microsystems, Inc. All rights reserved.
 *
 * Developed at SunSoft, a Sun Microsystems, Inc. business.
 * Permission to use, copy, modify, and distribute this
 * software is freely granted, provided that this notice
 * is preserved.
 * ====================================================
 */

// req: NUMBER-POWER-BOUNDS-1
fn sqrt_bits(bits: u64) -> u64 {
    let biased = (bits >> 52) as i32;
    let fraction = bits & FRACTION;
    let (significand, exponent) = if biased == 0 {
        // The positive subnormal has a leading bit at position 0..=51.
        let shift = fraction.leading_zeros() - 11;
        (fraction << shift, -1022 - shift as i32)
    } else {
        (fraction | (1 << 52), biased - 1023)
    };
    // Make the exponent even. The radicand of the integer square root is
    // (significand << parity) << 52, which occupies at most 106 bits.
    let mut pairs = significand << ((exponent & 1) + 10);
    let mut root = 0u64;
    let mut remainder = 0u64;
    // Consume its 27 significand pairs followed by 26 zero pairs.
    for _ in 0..53 {
        remainder = (remainder << 2) | (pairs >> 62);
        pairs <<= 2;
        let trial = (root << 2) | 1;
        root <<= 1;
        if remainder >= trial {
            remainder -= trial;
            root |= 1;
        }
    }
    // The midpoint squared is root^2 + root + 1/4. The integer
    // remainder cannot equal the fractional midpoint threshold.
    if remainder > root {
        root += 1;
    }
    // A rounded carry into bit 53 naturally increments the biased exponent.
    ((((exponent >> 1) + 1022) as u64) << 52) + root
}

// req-none: NUMBER-POWER-TARGETS-1 — See the qualification checks described in the crate documentation.
