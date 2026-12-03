//! Exact metered comparison against a UTF-16 StringIntegerLiteral.

use core::cmp::Ordering;

use crate::heap::BigInt;

use super::super::GuestError;
use super::{
    buffer, decimal_width, digit, import_decimal_digits, integer_text, magnitude_bits, payload,
    IntegerText, Stop, VmResult,
};

/// Compare the canonical integer on the left to the parsed String on the right.
/// A well-funded grammar failure is unordered, while host and fuel stops propagate.
// req: BIGINT-COMPARE-STRING-1, BIGINT-COMPARE-WORK-1
pub(super) fn compare(
    left: &BigInt,
    right: &[u16],
    mut debit: impl FnMut(u64) -> VmResult<()>,
) -> VmResult<Option<Ordering>> {
    debit(1 + 2 * right.len() as u64)?;
    let text = match integer_text(right) {
        Ok(text) => text,
        Err(Stop::Abrupt(GuestError::SyntaxError)) => return Ok(None),
        Err(error) => return Err(error),
    };
    let integer = payload(left)?;
    let magnitude = &integer.as_bytes()[1..];
    let left_sign = sign(integer.is_negative(), magnitude.is_empty());
    let right_sign = sign(text.negative, text.digits.is_empty());
    let sign_order = left_sign.cmp(&right_sign);
    if sign_order != Ordering::Equal || magnitude.is_empty() {
        return Ok(Some(sign_order));
    }

    let order = if text.radix == 10 {
        compare_decimal(magnitude, text.digits, &mut debit)?
    } else {
        compare_radix(magnitude, &text, &mut debit)?
    };
    Ok(Some(if integer.is_negative() {
        order.reverse()
    } else {
        order
    }))
}

fn sign(negative: bool, zero: bool) -> i8 {
    match (negative, zero) {
        (_, true) => 0,
        (false, false) => 1,
        (true, false) => -1,
    }
}

fn compare_decimal(
    magnitude: &[u8],
    digits: &[u16],
    debit: &mut impl FnMut(u64) -> VmResult<()>,
) -> VmResult<Ordering> {
    let count = digits.len() as u64;
    let lower = 3 * (count - 1) + 1;
    let upper = decimal_width(count);
    let left_bits = magnitude_bits(magnitude);
    if left_bits < lower {
        return Ok(Ordering::Less);
    }
    if left_bits > upper {
        return Ok(Ordering::Greater);
    }

    let width = upper.div_ceil(32);
    debit(count + 5 * width + width * count.div_ceil(9))?;
    let mut limbs = buffer(width as usize)?;
    limbs.resize(width as usize, 0);
    import_decimal_digits(digits, &mut limbs);
    let highest = limbs
        .iter()
        .rposition(|&limb| limb != 0)
        .expect("nonzero decimal magnitude");
    let high_padding = limbs[highest].leading_zeros();
    let right_bits = highest as u64 * 32 + u64::from(32 - high_padding);
    let width_order = left_bits.cmp(&right_bits);
    if width_order != Ordering::Equal {
        return Ok(width_order);
    }

    debit(magnitude.len() as u64)?;
    let bytes = limbs[..=highest]
        .iter()
        .rev()
        .flat_map(|limb| limb.to_be_bytes())
        .skip((high_padding / 8) as usize);
    Ok(magnitude.iter().copied().cmp(bytes))
}

fn compare_radix(
    magnitude: &[u8],
    text: &IntegerText<'_>,
    debit: &mut impl FnMut(u64) -> VmResult<()>,
) -> VmResult<Ordering> {
    let bits_per_digit = text.radix.trailing_zeros();
    let mut digits = text.digits.iter().copied();
    let first = digit(digits.next().expect("nonempty radix digits"), text.radix)?;
    let leading = u32::BITS - first.leading_zeros();
    let right_bits =
        (text.digits.len() as u64 - 1) * u64::from(bits_per_digit) + u64::from(leading);
    let width_order = magnitude_bits(magnitude).cmp(&right_bits);
    if width_order != Ordering::Equal {
        return Ok(width_order);
    }

    debit(text.digits.len() as u64 + magnitude.len() as u64)?;
    // Consume just enough high-order bits for each canonical byte. The first
    // digit and first byte may both be partial. Later digits have a fixed width.
    // The 16-bit lane holds at most eleven pending bits.
    let mut buffered = first as u16;
    let mut buffered_bits = leading;
    let mut byte_bits = ((right_bits - 1) % 8 + 1) as u32;
    for &left in magnitude {
        while buffered_bits < byte_bits {
            let next = digit(digits.next().expect("matching radix bit width"), text.radix)?;
            buffered = (buffered << bits_per_digit) | next as u16;
            buffered_bits += bits_per_digit;
        }
        buffered_bits -= byte_bits;
        let right = (buffered >> buffered_bits) as u8;
        let order = left.cmp(&right);
        if order != Ordering::Equal {
            return Ok(order);
        }
        buffered &= (1 << buffered_bits) - 1;
        byte_bits = 8;
    }
    Ok(Ordering::Equal)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(operand: &[u8], text: &[u16], grant: u64) -> (VmResult<Option<Ordering>>, u64) {
        let left = BigInt::from_payload(operand).unwrap();
        let mut balance = grant;
        let result = compare(&left, text, |cost| {
            balance = balance.checked_sub(cost).ok_or(Stop::Fuel)?;
            Ok(())
        });
        (result, grant - balance)
    }

    #[test]
    fn decimal_validation_conversion_and_magnitude_have_exact_independent_debits() {
        let text: Vec<_> = "123456789".encode_utf16().collect();
        let payload = [0, 7, 91, 205, 21];
        // Validation 19, a single normalized limb 15, and four compared bytes.
        for (grant, expected_work) in [(18, 0), (33, 19), (37, 34)] {
            let (result, work) = check(&payload, &text, grant);
            assert!(matches!(result, Err(Stop::Fuel)), "{grant}: {result:?}");
            assert_eq!(work, expected_work);
        }
        let (result, work) = check(&payload, &text, 38);
        assert_eq!(result.unwrap(), Some(Ordering::Equal));
        assert_eq!(work, 38);

        let (result, work) = check(&[0, 7, 91, 205, 22], &text, 38);
        assert_eq!(result.unwrap(), Some(Ordering::Greater));
        assert_eq!(work, 38);
        // The early decimal bit-width interval is conclusive after validation.
        let (result, work) = check(&[1, 3, 232], &"-99".encode_utf16().collect::<Vec<_>>(), 7);
        assert_eq!(result.unwrap(), Some(Ordering::Less));
        assert_eq!(work, 7);
        // Same interval but different exact widths after conversion.
        let (result, work) = check(&[0, 8], &"1".encode_utf16().collect::<Vec<_>>(), 10);
        assert_eq!(result.unwrap(), Some(Ordering::Greater));
        assert_eq!(work, 10);

        // Two limbs with only one significant byte in the top limb.
        let text: Vec<_> = "-4294967297".encode_utf16().collect();
        let (result, work) = check(&[1, 1, 0, 0, 0, 1], &text, 52);
        assert_eq!(result.unwrap(), Some(Ordering::Equal));
        assert_eq!(work, 52);
        let (result, work) = check(&[1, 1, 0, 0, 0, 2], &text, 52);
        assert_eq!(result.unwrap(), Some(Ordering::Less));
        assert_eq!(work, 52);
    }

    #[test]
    fn validation_refuses_invalid_final_units_before_any_width_or_sign_fast_path() {
        let mut text = vec![u16::from(b'9'); crate::vm::MAX_STRING_UNITS];
        let last = text.len() - 1;
        text[last] = 0xd800;
        let validation = 1 + 2 * text.len() as u64;
        let (result, work) = check(&[1, 1], &text, validation - 1);
        assert!(matches!(result, Err(Stop::Fuel)));
        assert_eq!(work, 0);
        let (result, work) = check(&[1, 1], &text, validation);
        assert_eq!(result.unwrap(), None);
        assert_eq!(work, validation);

        for invalid in [
            "-0x10",
            "+0O7",
            "-0B1",
            "1_0",
            "1n",
            "1\0",
            "\u{180e}1",
            "١",
        ] {
            let units: Vec<_> = invalid.encode_utf16().collect();
            let validation = 1 + 2 * units.len() as u64;
            let (result, work) = check(&[0], &units, validation);
            assert_eq!(result.unwrap(), None, "{invalid:?}");
            assert_eq!(work, validation);
        }
    }

    #[test]
    fn nondecimal_comparison_streams_partial_leading_digits_and_whole_bytes() {
        for (spelling, digits, expected) in [
            ("\u{feff}0X0001234\n", 4, 0x1234_u64),
            ("0o0001234567", 7, 0o1234567),
            ("0B001001000110100101", 16, 0b1001000110100101),
        ] {
            let text: Vec<_> = spelling.encode_utf16().collect();
            let validation = 1 + 2 * text.len() as u64;
            let integer_bytes = expected.to_be_bytes();
            let index = integer_bytes.iter().position(|&byte| byte != 0).unwrap();
            let mut payload = [vec![0], integer_bytes[index..].to_vec()].concat();
            let work = validation + digits + (payload.len() - 1) as u64;
            let (result, actual) = check(&payload, &text, work - 1);
            assert!(matches!(result, Err(Stop::Fuel)), "{spelling:?}");
            assert_eq!(actual, validation);
            let (result, actual) = check(&payload, &text, work);
            assert_eq!(result.unwrap(), Some(Ordering::Equal), "{spelling:?}");
            assert_eq!(actual, work);

            let byte = payload.last_mut().unwrap();
            *byte -= 1;
            let (result, actual) = check(&payload, &text, work);
            assert_eq!(result.unwrap(), Some(Ordering::Less), "{spelling:?}");
            assert_eq!(actual, work);

            payload[0] = 1;
            let (result, actual) = check(&payload, &text, validation);
            assert_eq!(result.unwrap(), Some(Ordering::Less), "{spelling:?}");
            assert_eq!(actual, validation);
        }
    }
}
