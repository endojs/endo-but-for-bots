#![forbid(unsafe_code)]

use pigiron_bigint_arithmetic::{preflight, ArithmeticError, BinaryOp, Shape};

fn binary(op: BinaryOp, left: u64, right: u64, same_sign: bool) -> Shape {
    Shape::Binary {
        op,
        left,
        right,
        same_sign,
    }
}

type Case = (Shape, u64, Result<u64, ArithmeticError>);

fn agrees(cases: impl IntoIterator<Item = Case>) -> Result<(), &'static str> {
    for (shape, capacity, expected) in cases {
        let mut fuel = u64::MAX;
        let observed = preflight(shape, capacity, &mut fuel);
        if !matches!(
            (observed, expected),
            (
                Err(ArithmeticError::Workspace),
                Err(ArithmeticError::Workspace)
            ) | (Err(ArithmeticError::Fuel), Err(ArithmeticError::Fuel))
                | (
                    Err(ArithmeticError::DivisionByZero),
                    Err(ArithmeticError::DivisionByZero)
                )
        ) || fuel != u64::MAX - 1
        {
            return Err("specgraph assertion");
        }
    }
    Ok(())
}

// check: BIGINT-ARITH-BOUNDS-1, BIGINT-ARITH-WORK-1
#[test]
fn each_layout_overflow_precedes_bulk() -> Result<(), &'static str> {
    use ArithmeticError::Workspace;
    use BinaryOp::{DivRem, Multiply, Subtract};
    let max = u64::MAX;
    agrees([
        (binary(Multiply, max, 1, false), max, Err(Workspace)),
        (binary(DivRem, max, 1, true), max, Err(Workspace)),
        (binary(DivRem, max - 1, 1, true), max, Err(Workspace)),
        (binary(Subtract, max, 1, false), max, Err(Workspace)),
    ])
}

// check: BIGINT-ARITH-BOUNDS-1, BIGINT-ARITH-WORK-1
#[test]
fn each_bulk_overflow_preserves_dispatch_debit() -> Result<(), &'static str> {
    use ArithmeticError::Fuel;
    use BinaryOp::{Add, DivRem, Multiply};
    let max = u64::MAX;
    let cases = [
        (Shape::Negate { limbs: 1 << 63 }, 1 << 63, Err(Fuel)),
        (binary(Add, (1 << 62) - 1, 1, false), 1 << 62, Err(Fuel)),
        (binary(Multiply, 2, max / 5, false), max / 5 + 2, Err(Fuel)),
        (binary(Multiply, 1, max / 3, true), max / 3 + 1, Err(Fuel)),
        (binary(DivRem, 1 << 59, 1, true), (1 << 59) + 2, Err(Fuel)),
        (binary(DivRem, 1 << 56, 1, false), (1 << 56) + 2, Err(Fuel)),
        (
            binary(DivRem, max / 258 + 1, 1, true),
            max / 258 + 3,
            Err(Fuel),
        ),
    ];
    agrees(cases)
}

// check: BIGINT-ARITH-BOUNDS-1, BIGINT-ARITH-WORK-1
#[test]
fn logical_capacity_does_not_narrow_to_word_size() -> Result<(), &'static str> {
    let mut fuel = 3;
    let shape = Shape::Negate { limbs: 1 };
    if !matches!(preflight(shape, 1 << 32, &mut fuel), Ok(1)) || fuel != 0 {
        return Err("specgraph assertion");
    }
    let mut fuel = 1;
    let shape = Shape::Negate { limbs: 1 << 32 };
    if !matches!(
        preflight(shape, 0, &mut fuel),
        Err(ArithmeticError::Workspace)
    ) || fuel != 0
    {
        return Err("specgraph assertion");
    }
    Ok(())
}
