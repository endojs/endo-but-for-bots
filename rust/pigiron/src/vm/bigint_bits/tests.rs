use super::*;

fn integer(value: i128) -> BigInt {
    let magnitude = value.unsigned_abs().to_be_bytes();
    let width = magnitude
        .iter()
        .position(|&byte| byte != 0)
        .unwrap_or(magnitude.len());
    let mut payload = vec![u8::from(value < 0)];
    payload.extend_from_slice(&magnitude[width..]);
    BigInt::from_payload(&payload).unwrap()
}

fn decode(value: Value) -> BigInt {
    let Value::BigInt(integer) = value else {
        panic!("not a BigInt: {value:?}")
    };
    integer
}

fn metered(
    grant: u64,
    execute: impl FnOnce(&mut dyn FnMut(u64) -> VmResult<()>) -> VmResult<Value>,
) -> (VmResult<Value>, Vec<u64>) {
    let mut remaining = grant;
    let mut debits = Vec::new();
    let result = execute(&mut |work| {
        remaining = remaining.checked_sub(work).ok_or(Stop::Fuel)?;
        debits.push(work);
        Ok(())
    });
    (result, debits)
}

#[test]
fn bitwise_matches_signed_integer_oracle_and_charges_shared_operands() {
    let choices = [
        -65535i128, -32768, -257, -256, -255, -129, -128, -1, 0, 1, 127, 128, 255, 256, 65535,
    ];
    for a in choices {
        let left = integer(a);
        assert_eq!(
            decode(bitwise(&left, None, |_| Ok(())).unwrap()),
            integer(!a),
        );
        for b in choices {
            let right = integer(b);
            for (opcode, expected) in [
                (Binary::BitAnd, a & b),
                (Binary::BitOr, a | b),
                (Binary::BitXor, a ^ b),
            ] {
                assert_eq!(
                    decode(bitwise(&left, Some((opcode, &right)), |_| Ok(())).unwrap()),
                    integer(expected),
                    "{a} {opcode:?} {b}"
                );
            }
        }
    }

    let shared = integer(-257);
    let charge = |budget| {
        metered(budget, |debit| {
            bitwise(&shared, Some((Binary::BitXor, &shared)), debit)
        })
    };
    let (short, paid) = charge(17);
    assert!(matches!(short, Err(Stop::Fuel)));
    assert_eq!(paid, [1, 15]);
    let (exact, paid) = charge(18);
    assert_eq!(decode(exact.unwrap()), integer(0));
    assert_eq!(paid, [1, 15, 2]);
}

#[test]
fn bitwise_guard_carries_into_new_magnitude_byte_and_checks_capacity_before_result() {
    let (result, paid) = metered(15, |debit| {
        bitwise(
            &integer(-128),
            Some((Binary::BitAnd, &integer(-129))),
            debit,
        )
    });
    assert_eq!(decode(result.unwrap()), integer(-256));
    assert_eq!(paid, [1, 10, 4]);

    let mut payload = vec![0xff; MAX_BIGINT_PAYLOAD];
    payload[0] = 0;
    let max = BigInt::from_payload(&payload).unwrap();
    let unary_bulk = 4 * MAX_BIGINT_PAYLOAD as u64;
    let (one_short_bulk, paid) = metered(unary_bulk, |debit| bitwise(&max, None, debit));
    assert!(matches!(one_short_bulk, Err(Stop::Fuel)));
    assert_eq!(paid, [1]);
    let (over, paid) = metered(u64::MAX, |debit| bitwise(&max, None, debit));
    assert!(matches!(
        over,
        Err(Stop::Resource("bigint-magnitude-bytes"))
    ));
    assert_eq!(paid, [1, unary_bulk]);

    payload[MAX_MAGNITUDE_BYTES] = 0xfe;
    let below = BigInt::from_payload(&payload).unwrap();
    let (exact, paid) = metered(1 + unary_bulk + MAX_MAGNITUDE_BYTES as u64 + 2, |debit| {
        bitwise(&below, None, debit)
    });
    assert_eq!(paid, [1, unary_bulk, MAX_MAGNITUDE_BYTES as u64 + 2]);
    payload[0] = 1;
    payload[MAX_MAGNITUDE_BYTES] = 0xff;
    assert_eq!(&*decode(exact.unwrap()), &payload);
    let (over, paid) = metered(u64::MAX, |debit| {
        bitwise(&max, Some((Binary::BitXor, &integer(-1))), debit)
    });
    assert!(matches!(
        over,
        Err(Stop::Resource("bigint-magnitude-bytes"))
    ));
    assert_eq!(paid, [1, 5 * MAX_BIGINT_PAYLOAD as u64]);
}

#[test]
fn signed_shifts_match_integer_oracle_across_partial_and_whole_bytes() {
    let values = [
        -32769i128, -32768, -257, -256, -255, -129, -128, -1, 0, 1, 128, 255, 256, 32768,
    ];
    for a in values {
        for count in [-80i128, -17, -16, -9, -8, -7, -1, 0, 1, 7, 8, 9, 16, 17, 80] {
            for left in [true, false] {
                let q = count.unsigned_abs() as u32;
                let expected = if left == (count >= 0) { a << q } else { a >> q };
                let result = shift(&integer(a), &integer(count), left, |_| Ok(())).unwrap();
                assert_eq!(
                    decode(result),
                    integer(expected),
                    "{a} shift {count} left={left}"
                );
            }
        }
    }

    // Truncating produces 255, while rounding toward minus infinity needs the
    // extra output bit specified for a negative right shift.
    let charge = |budget| {
        metered(budget, |debit| {
            shift(&integer(-65535), &integer(8), false, debit)
        })
    };
    let (short_bulk, paid) = charge(6);
    assert!(matches!(short_bulk, Err(Stop::Fuel)));
    assert_eq!(paid, [1]);
    let (short, paid) = charge(10);
    assert!(matches!(short, Err(Stop::Fuel)));
    assert_eq!(paid, [1, 6]);
    let (exact, paid) = charge(11);
    assert_eq!(decode(exact.unwrap()), integer(-256));
    assert_eq!(paid, [1, 6, 4]);
    let (exact, paid) = metered(8, |debit| shift(&integer(65535), &integer(8), false, debit));
    assert_eq!(decode(exact.unwrap()), integer(255));
    assert_eq!(paid, [1, 4, 3]);
}

#[test]
fn shift_bounds_huge_counts_and_uses_exact_maximum_width() {
    let mut payload = vec![0xff; MAX_BIGINT_PAYLOAD];
    payload[0] = 1;
    let large_negative = BigInt::from_payload(&payload).unwrap();
    payload[0] = 0;
    let large_positive = BigInt::from_payload(&payload).unwrap();
    for (value, count, left, expected, expected_work) in [
        (0, &large_positive, true, 0, 2),
        (0, &large_negative, false, 0, 2),
        (1, &large_positive, false, 0, 2),
        (-1, &large_negative, true, -1, 3),
    ] {
        let (result, paid) = metered(1 + expected_work, |debit| {
            shift(&integer(value), count, left, debit)
        });
        assert_eq!(decode(result.unwrap()), integer(expected));
        assert_eq!(paid, [1, expected_work]);
    }
    let (result, paid) = metered(u64::MAX, |debit| {
        shift(&integer(1), &large_negative, false, debit)
    });
    assert!(matches!(
        result,
        Err(Stop::Resource("bigint-magnitude-bytes"))
    ));
    assert_eq!(paid, [1]);

    let bulk = 1 + 2 * MAX_MAGNITUDE_BYTES as u64;
    let result_charge = 2 + MAX_MAGNITUDE_BYTES as u64;
    let (exact, paid) = metered(1 + bulk + result_charge, |debit| {
        shift(
            &integer(1),
            &integer(i128::from(MAX_MAGNITUDE_BITS - 1)),
            true,
            debit,
        )
    });
    let exact = decode(exact.unwrap());
    assert_eq!(exact.len(), MAX_BIGINT_PAYLOAD);
    assert_eq!(&exact[..2], &[0, 0x80]);
    assert!(exact[2..].iter().all(|&byte| byte == 0));
    assert_eq!(paid, [1, bulk, result_charge]);
    let (over, paid) = metered(u64::MAX, |debit| {
        shift(
            &integer(1),
            &integer(i128::from(MAX_MAGNITUDE_BITS)),
            true,
            debit,
        )
    });
    assert!(matches!(
        over,
        Err(Stop::Resource("bigint-magnitude-bytes"))
    ));
    assert_eq!(paid, [1]);
}
