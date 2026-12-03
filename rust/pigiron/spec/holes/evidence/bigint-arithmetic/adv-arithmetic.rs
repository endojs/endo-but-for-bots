#![forbid(unsafe_code)]

use pigiron_bigint_arithmetic::{execute, view, ArithmeticError, BinaryOp, Outcome, Request};

fn binary<'a>(
    op: BinaryOp,
    left: (bool, &'a [u32]),
    right: (bool, &'a [u32]),
) -> Result<Request<'a>, &'static str> {
    Ok(Request::Binary {
        op,
        left: view(left.0, left.1).ok_or("specgraph assertion")?,
        right: view(right.0, right.1).ok_or("specgraph assertion")?,
    })
}

// check: BIGINT-ARITH-EXACT-1, BIGINT-ARITH-WORK-1
#[test]
fn zero_encodings_and_wide_negative_copy() -> Result<(), &'static str> {
    if view(false, &[0, 0]).is_some() || view(true, &[0, 1, 0]).is_some() {
        return Err("specgraph assertion");
    }
    let magnitude = [7, 4, 0, 1];
    let mut scratch = [u32::MAX; 4];
    let mut fuel = 9;
    let request = binary(BinaryOp::Add, (false, &[]), (true, &magnitude))?;
    if !matches!(execute(request, &mut scratch, &mut fuel),
        Ok(Outcome::Integer(value)) if value.is_negative() && value.limbs() == magnitude
    ) || fuel != 0
    {
        return Err("specgraph assertion");
    }
    Ok(())
}

// check: BIGINT-ARITH-EXACT-1, BIGINT-ARITH-BOUNDS-1, BIGINT-ARITH-WORK-1
#[test]
fn negative_addition_carries_through_two_maximum_words() -> Result<(), &'static str> {
    let magnitude = [u32::MAX; 2];
    let mut scratch = [42; 4];
    let mut fuel = 13;
    let request = binary(BinaryOp::Add, (true, &magnitude), (true, &magnitude))?;
    if !matches!(execute(request, &mut scratch, &mut fuel),
        Ok(Outcome::Integer(value))
            if value.is_negative() && value.limbs() == [u32::MAX - 1, u32::MAX, 1]
    ) || fuel != 0
        || scratch[3] != 42
    {
        return Err("specgraph assertion");
    }
    Ok(())
}

// check: BIGINT-ARITH-DIV-1, BIGINT-ARITH-BOUNDS-1, BIGINT-ARITH-WORK-1
#[test]
fn equal_high_bit_only_words_divide_exactly() -> Result<(), &'static str> {
    let digit = [1 << 31];
    let mut scratch = [42; 4];
    let mut fuel = 263;
    let request = binary(BinaryOp::DivRem, (true, &digit), (false, &digit))?;
    if !matches!(execute(request, &mut scratch, &mut fuel),
        Ok(Outcome::DivRem { quotient, remainder })
            if quotient.is_negative() && quotient.limbs() == [1]
                && !remainder.is_negative() && remainder.limbs().is_empty()
    ) || fuel != 0
        || scratch[3] != 42
    {
        return Err("specgraph assertion");
    }
    Ok(())
}

// check: BIGINT-ARITH-DIV-1, BIGINT-ARITH-BOUNDS-1, BIGINT-ARITH-WORK-1
#[test]
fn two_word_divisor_needs_guard_carry() -> Result<(), &'static str> {
    // (2^128 - 2^65 + 2^64 - 1) / (2^64 - 1)
    // gives 2^64 - 1 and remainder 2^64 - 2.
    let max = u32::MAX;
    let left = [max, max, max - 1, max];
    let right = [max; 2];
    let mut scratch = [42; 8];
    let mut fuel = 1423;
    let request = binary(BinaryOp::DivRem, (false, &left), (false, &right))?;
    if !matches!(execute(request, &mut scratch, &mut fuel),
        Ok(Outcome::DivRem { quotient, remainder })
            if !quotient.is_negative() && quotient.limbs() == [max; 2]
                && !remainder.is_negative() && remainder.limbs() == [max - 1, max]
    ) || fuel != 0
        || scratch[7] != 42
    {
        return Err("specgraph assertion");
    }
    Ok(())
}

// check: BIGINT-ARITH-WORK-1, BIGINT-ARITH-BOUNDS-1
#[test]
fn reuse_paid_prefix_then_reject_without_scrubbing() -> Result<(), &'static str> {
    let mut scratch = [90, 90, 21, 22, 23];
    let request = binary(BinaryOp::Multiply, (false, &[2]), (false, &[7]))?;
    let mut fuel = 9;
    if !matches!(execute(request, &mut scratch, &mut fuel),
        Ok(Outcome::Integer(value)) if value.limbs() == [14]
    ) || fuel != 1
        || scratch[2..] != [21, 22, 23]
    {
        return Err("specgraph assertion");
    }
    let retained = scratch;
    let request = binary(BinaryOp::Multiply, (false, &[2]), (false, &[7]))?;
    if !matches!(
        execute(request, &mut scratch, &mut fuel),
        Err(ArithmeticError::Fuel)
    ) || fuel != 0
        || scratch != retained
    {
        return Err("specgraph assertion");
    }
    scratch[1] = u32::MAX;
    let retained = scratch;
    let mut fuel = 1;
    let request = binary(BinaryOp::Multiply, (false, &[]), (true, &[7]))?;
    if !matches!(execute(request, &mut scratch, &mut fuel),
        Ok(Outcome::Integer(value)) if !value.is_negative() && value.limbs().is_empty()
    ) || fuel != 0
        || scratch != retained
    {
        return Err("specgraph assertion");
    }
    Ok(())
}
