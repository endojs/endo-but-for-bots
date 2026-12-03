//! Exact metered comparisons over canonical BigInt magnitudes.

use core::cmp::Ordering;

use crate::{heap::BigInt, store::StoreGroup};

use super::{Vm, VmResult};

const FRACTION_BITS: u32 = 52;
const IMPLICIT_BIT: u64 = 1 << FRACTION_BITS;
const FRACTION_MASK: u64 = IMPLICIT_BIT - 1;
const EXPONENT_BIAS: u32 = 1023;
const NONFINITE_EXPONENT: u32 = 0x7ff;

impl<G: StoreGroup> Vm<'_, G> {
    pub(super) fn compare_bigint_number(
        &mut self,
        left: &BigInt,
        right: f64,
    ) -> VmResult<Option<Ordering>> {
        compare_bigint_number(left, right, |work| self.charge(work))
    }

    pub(super) fn compare_bigints(&mut self, left: &BigInt, right: &BigInt) -> VmResult<Ordering> {
        compare_bigints(left, right, |work| self.charge(work))
    }
}

fn signed_order(negative: bool, magnitude_order: Ordering) -> Ordering {
    if negative {
        magnitude_order.reverse()
    } else {
        magnitude_order
    }
}

// req: BIGINT-COMPARE-INTEGER-1, BIGINT-COMPARE-WORK-1
fn compare_bigints(
    left: &BigInt,
    right: &BigInt,
    mut debit: impl FnMut(u64) -> VmResult<()>,
) -> VmResult<Ordering> {
    debit(1)?;
    let left_negative = left[0] != 0;
    let right_negative = right[0] != 0;
    let sign_order = right_negative.cmp(&left_negative);
    if sign_order != Ordering::Equal {
        return Ok(sign_order);
    }

    let left_magnitude = &left[1..];
    let right_magnitude = &right[1..];
    let width_order = left_magnitude.len().cmp(&right_magnitude.len());
    let magnitude_order = if width_order == Ordering::Equal && !left_magnitude.is_empty() {
        debit(left_magnitude.len() as u64)?;
        left_magnitude.cmp(right_magnitude)
    } else {
        width_order
    };
    Ok(signed_order(left_negative, magnitude_order))
}

// req: BIGINT-COMPARE-NUMBER-1, BIGINT-COMPARE-WORK-1
fn compare_bigint_number(
    left: &BigInt,
    right: f64,
    mut debit: impl FnMut(u64) -> VmResult<()>,
) -> VmResult<Option<Ordering>> {
    debit(1)?;
    let binary = right.to_bits();
    let exponent = ((binary >> FRACTION_BITS) & u64::from(NONFINITE_EXPONENT)) as u32;
    let fraction = binary & FRACTION_MASK;
    let right_zero = exponent == 0 && fraction == 0;
    let right_negative = binary >> 63 != 0 && !right_zero;
    if exponent == NONFINITE_EXPONENT {
        return Ok((fraction == 0).then_some(signed_order(right_negative, Ordering::Less)));
    }

    let left_negative = left[0] != 0;
    let sign_order = right_negative.cmp(&left_negative);
    if sign_order != Ordering::Equal {
        return Ok(Some(sign_order));
    }

    let magnitude = &left[1..];
    let left_bits = magnitude.first().map_or(0, |first| {
        magnitude.len() as u64 * 8 - u64::from(first.leading_zeros())
    });
    // The integer portion of every subnormal, and every normal below one,
    // has zero bits. Remaining normal integer widths range from 1 to 1,024.
    let right_bits = u64::from(exponent.saturating_sub(EXPONENT_BIAS - 1));
    let width_order = left_bits.cmp(&right_bits);
    if width_order != Ordering::Equal {
        return Ok(Some(signed_order(left_negative, width_order)));
    }
    if left_bits == 0 {
        let order = if right_zero {
            Ordering::Equal
        } else {
            Ordering::Less
        };
        return Ok(Some(signed_order(left_negative, order)));
    }

    debit(magnitude.len() as u64)?;
    // Here the finite Number is normal and its unbiased exponent is nonnegative.
    let unbiased = exponent - EXPONENT_BIAS;
    let dropped = FRACTION_BITS.saturating_sub(unbiased);
    let significand = IMPLICIT_BIT | fraction;
    let remainder = significand & ((1 << dropped) - 1);
    let integer_significand = significand >> dropped;
    let shift = unbiased.saturating_sub(FRACTION_BITS);
    // The shifted significand uses at most 60 bits after leaving the whole-byte
    // shift virtual. The equal bit widths bound the comparison to 128 byte pairs.
    let window = (integer_significand << (shift % 8)).to_le_bytes();
    let zero_bytes = (shift / 8) as usize;
    let virtual_bytes = (0..magnitude.len()).rev().map(|index| {
        index
            .checked_sub(zero_bytes)
            .and_then(|offset| window.get(offset))
            .copied()
            .unwrap_or(0)
    });
    let order = magnitude.iter().copied().cmp(virtual_bytes).then_with(|| {
        if remainder == 0 {
            Ordering::Equal
        } else {
            Ordering::Less
        }
    });
    Ok(Some(signed_order(left_negative, order)))
}

#[cfg(test)]
mod tests;
