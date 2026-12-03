use core::cmp::Ordering::{Equal, Greater, Less};

use crate::{compiler::bigint_literal::MAX_BIGINT_PAYLOAD, vm::Stop};

use super::{compare_bigint_number, compare_bigints, BigInt, VmResult};

fn integer(value: i128) -> BigInt {
    let magnitude = value.unsigned_abs().to_be_bytes();
    let start = magnitude.iter().position(|&byte| byte != 0).unwrap_or(16);
    let mut payload = vec![u8::from(value < 0)];
    payload.extend_from_slice(&magnitude[start..]);
    BigInt::from_payload(&payload).unwrap()
}

fn exact<T: Eq + core::fmt::Debug>(
    tariff: u64,
    fixed_when_short: u64,
    expected: T,
    compare: impl Fn(&mut dyn FnMut(u64) -> VmResult<()>) -> VmResult<T>,
) {
    let mut remaining = tariff;
    let mut debit = |work| {
        remaining = remaining.checked_sub(work).ok_or(Stop::Fuel)?;
        Ok(())
    };
    assert_eq!(compare(&mut debit).unwrap(), expected);
    assert_eq!(remaining, 0);

    let mut remaining = tariff - 1;
    let mut debit = |work| {
        remaining = remaining.checked_sub(work).ok_or(Stop::Fuel)?;
        Ok(())
    };
    assert!(matches!(compare(&mut debit), Err(Stop::Fuel)));
    assert_eq!(remaining, tariff - 1 - fixed_when_short);
}

#[test]
fn finite_binaries_compare_with_exact_integer_and_fractional_parts() {
    for (left, right, order, tariff) in [
        (0, 0.0, Equal, 1),
        (0, -0.0, Equal, 1),
        (0, f64::from_bits(1), Less, 1),
        (0, f64::from_bits((1 << 63) | 1), Greater, 1),
        (1, f64::MIN_POSITIVE, Greater, 1),
        (-1, -f64::MIN_POSITIVE, Less, 1),
        (-1, 0.0, Less, 1),
        (17, -17.25, Greater, 1),
        (-17, 17.25, Less, 1),
        (17, 17.25, Less, 2),
        (-17, -17.25, Greater, 2),
        (18, 17.25, Greater, 2),
        (-18, -17.25, Less, 2),
        (16, 17.25, Less, 2),
        (-16, -17.25, Greater, 2),
        (17, 17.0, Equal, 2),
        (256, 256.5, Less, 3),
        (257, 256.5, Greater, 3),
        (16, 32.125, Less, 1),
        (9007199254740992, 9007199254740992.0, Equal, 8),
        (9007199254740993, 9007199254740992.0, Greater, 8),
        (-9007199254740993, -9007199254740992.0, Less, 8),
        (i128::MIN, -(2f64.powi(127)), Equal, 17),
    ] {
        let left = integer(left);
        exact(tariff, u64::from(tariff > 1), Some(order), |debit| {
            compare_bigint_number(&left, right, debit)
        });
    }
}

#[test]
fn classification_and_virtual_bytes_do_not_expand_into_bigints() {
    let mut payload = vec![0; MAX_BIGINT_PAYLOAD];
    payload[1] = 1;
    let huge = BigInt::from_payload(&payload).unwrap();
    for (right, order) in [
        (f64::NAN, None),
        (f64::from_bits(0xfff0_0000_0000_0001), None),
        (f64::INFINITY, Some(Less)),
        (f64::NEG_INFINITY, Some(Greater)),
        (f64::MAX, Some(Greater)),
    ] {
        exact(1, 0, order, |debit| {
            compare_bigint_number(&huge, right, debit)
        });
    }

    let mut payload = [0; 129];
    payload[1..7].fill(0xff);
    payload[7] = 0xf8;
    let max_binary64 = BigInt::from_payload(&payload).unwrap();
    exact(129, 1, Some(Equal), |debit| {
        compare_bigint_number(&max_binary64, f64::MAX, debit)
    });
    payload[128] = 1;
    let beyond_binary64 = BigInt::from_payload(&payload).unwrap();
    exact(129, 1, Some(Greater), |debit| {
        compare_bigint_number(&beyond_binary64, f64::MAX, debit)
    });
    payload[0] = 1;
    let below_binary64 = BigInt::from_payload(&payload).unwrap();
    exact(129, 1, Some(Less), |debit| {
        compare_bigint_number(&below_binary64, -f64::MAX, debit)
    });
}

#[test]
fn same_kind_order_prepays_only_equal_width_nonzero_magnitudes() {
    for (left, right, expected, tariff) in [
        (0, 0, Equal, 1),
        (0, -1, Greater, 1),
        (0, 1, Less, 1),
        (1, -1, Greater, 1),
        (255, 256, Less, 1),
        (-255, -256, Greater, 1),
        (256, 511, Less, 3),
        (-256, -511, Greater, 3),
        (511, 511, Equal, 3),
        (-511, -511, Equal, 3),
    ] {
        let (left, right) = (integer(left), integer(right));
        exact(tariff, u64::from(tariff > 1), expected, |debit| {
            compare_bigints(&left, &right, debit)
        });
    }

    let mut payload = vec![0; MAX_BIGINT_PAYLOAD];
    payload[1] = 1;
    let wide = BigInt::from_payload(&payload).unwrap();
    payload[MAX_BIGINT_PAYLOAD - 1] = 1;
    let wide_next = BigInt::from_payload(&payload).unwrap();
    exact(MAX_BIGINT_PAYLOAD as u64, 1, Less, |debit| {
        compare_bigints(&wide, &wide_next, debit)
    });
    exact(MAX_BIGINT_PAYLOAD as u64, 1, Equal, |debit| {
        compare_bigints(&wide, &wide, debit)
    });
}
