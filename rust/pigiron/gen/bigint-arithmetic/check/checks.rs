#![forbid(unsafe_code)]

use core::cmp::Ordering::{self, Equal, Greater, Less};
use pigiron_bigint_arithmetic::{
    execute, preflight, view, workspace_limbs, ArithmeticError, BinaryOp, Int, Outcome, Request,
    Shape,
};

type Check = Result<(), &'static str>;
type Digits<'a> = (bool, &'a [u32]);

const ZERO: Digits<'static> = (false, &[]);
const U: u32 = u32::MAX;
const CANARY: u32 = 0xe73c_51d2;

#[derive(Clone, Copy)]
enum Operation {
    Negate,
    Compare,
    Add,
    Subtract,
    Multiply,
    DivRem,
}

#[derive(Clone, Copy)]
enum Expected<'a> {
    Int(Digits<'a>),
    Order(Ordering),
    DivRem(Digits<'a>, Digits<'a>),
}

fn verdict(ok: bool) -> Check {
    if ok {
        Ok(())
    } else {
        Err("specgraph assertion")
    }
}

fn operand(value: Digits<'_>) -> Result<Int<'_>, &'static str> {
    // These operands are constructed as canonical by the check.
    view(value.0, value.1).ok_or("specgraph assertion")
}

fn binary_op(operation: Operation) -> Option<BinaryOp> {
    match operation {
        Operation::Negate => None,
        Operation::Compare => Some(BinaryOp::Compare),
        Operation::Add => Some(BinaryOp::Add),
        Operation::Subtract => Some(BinaryOp::Subtract),
        Operation::Multiply => Some(BinaryOp::Multiply),
        Operation::DivRem => Some(BinaryOp::DivRem),
    }
}

fn shape(operation: Operation, left: Digits<'_>, right: Digits<'_>) -> Shape {
    let limbs = left.1.len() as u64;
    if let Some(op) = binary_op(operation) {
        Shape::Binary {
            op,
            left: limbs,
            right: right.1.len() as u64,
            same_sign: left.0 == right.0,
        }
    } else {
        Shape::Negate { limbs }
    }
}

fn request<'a>(
    operation: Operation,
    left: Digits<'a>,
    right: Digits<'a>,
) -> Result<Request<'a>, &'static str> {
    let Some(op) = binary_op(operation) else {
        return Ok(Request::Negate(operand(left)?));
    };
    Ok(Request::Binary {
        op,
        left: operand(left)?,
        right: operand(right)?,
    })
}

fn words_match(actual: &Int<'_>, expected: Digits<'_>) -> bool {
    actual.is_negative() == expected.0 && actual.limbs() == expected.1
}

fn range(words: &[u32]) -> core::ops::Range<usize> {
    let pointers = words.as_ptr_range();
    pointers.start.addr()..pointers.end.addr()
}

fn in_prefix(words: &[u32], prefix: &core::ops::Range<usize>) -> bool {
    let span = range(words);
    words.is_empty() || (prefix.start <= span.start && span.end <= prefix.end)
}

fn check_outcome(
    actual: Result<Outcome<'_>, ArithmeticError>,
    expected: Expected<'_>,
    prefix: &core::ops::Range<usize>,
) -> Check {
    match (actual, expected) {
        (Ok(Outcome::Integer(value)), Expected::Int(want)) => {
            verdict(words_match(&value, want) && in_prefix(value.limbs(), prefix))
        }
        (Ok(Outcome::Order(value)), Expected::Order(want)) => verdict(value == want),
        (
            Ok(Outcome::DivRem {
                quotient,
                remainder,
            }),
            Expected::DivRem(q, r),
        ) => {
            let qwords = quotient.limbs();
            let rwords = remainder.limbs();
            let qrange = range(qwords);
            let rrange = range(rwords);
            verdict(
                words_match(&quotient, q)
                    && words_match(&remainder, r)
                    && in_prefix(qwords, prefix)
                    && in_prefix(rwords, prefix)
                    && (qwords.is_empty()
                        || rwords.is_empty()
                        || qrange.end <= rrange.start
                        || rrange.end <= qrange.start),
            )
        }
        _ => verdict(false),
    }
}

fn check_success(
    op: Operation,
    left: Digits<'_>,
    right: Digits<'_>,
    expected: Expected<'_>,
    words: usize,
    total: u64,
) -> Check {
    let sizing = workspace_limbs(&request(op, left, right)?);
    verdict(matches!(sizing, Ok(actual) if actual == words as u64))?;

    // Test exact capacity and exact fuel, then poison spare capacity and leave fuel.
    for (extra, fill, initial) in [(0, CANARY, total), (1, !CANARY, total + 7)] {
        let mut work = vec![fill; words + extra + 2];
        let prefix = range(&work[1..1 + words]);
        let mut probe_fuel = initial;
        let supplied = (words + extra) as u64;
        verdict(
            matches!(preflight(shape(op, left, right), supplied, &mut probe_fuel),
            Ok(actual) if actual == words as u64),
        )?;
        let mut fuel = initial;
        let actual = execute(
            request(op, left, right)?,
            &mut work[1..1 + words + extra],
            &mut fuel,
        );
        check_outcome(actual, expected, &prefix)?;
        verdict(fuel == initial - total && fuel == probe_fuel && work[0] == fill)?;
        verdict(work[1 + words..].iter().all(|word| *word == fill))?;
    }
    Ok(())
}

#[derive(Clone, Copy)]
enum Failure {
    DivisionByZero,
    Workspace,
    Fuel,
}

fn check_failure(
    op: Operation,
    left: Digits<'_>,
    right: Digits<'_>,
    words: usize,
    (initial, remaining): (u64, u64),
    expected: Failure,
) -> Check {
    check_preflight_failure(
        shape(op, left, right),
        words as u64,
        (initial, remaining),
        expected,
    )?;
    let original: Vec<u32> = (0..words + 2).map(|index| CANARY ^ index as u32).collect();
    let mut work = original.clone();
    let mut fuel = initial;
    let actual = execute(
        request(op, left, right)?,
        &mut work[1..1 + words],
        &mut fuel,
    );
    verdict(matches!(
        (actual, expected),
        (
            Err(ArithmeticError::DivisionByZero),
            Failure::DivisionByZero
        ) | (Err(ArithmeticError::Workspace), Failure::Workspace)
            | (Err(ArithmeticError::Fuel), Failure::Fuel)
    ))?;
    verdict(fuel == remaining && work == original)
}

fn check_preflight_failure(
    shape: Shape,
    available: u64,
    (initial, remaining): (u64, u64),
    expected: Failure,
) -> Check {
    let mut fuel = initial;
    verdict(matches!(
        (preflight(shape, available, &mut fuel), expected),
        (
            Err(ArithmeticError::DivisionByZero),
            Failure::DivisionByZero
        ) | (Err(ArithmeticError::Workspace), Failure::Workspace)
            | (Err(ArithmeticError::Fuel), Failure::Fuel)
    ))?;
    verdict(fuel == remaining)
}

// check: BIGINT-ARITH-EXACT-1
#[test]
fn canonical_views_and_negation() -> Result<(), &'static str> {
    verdict(view(true, &[]).is_none())?;
    for negative in [false, true] {
        verdict(view(negative, &[9, 0]).is_none())?;
        verdict(view(negative, &[0]).is_none())?;
        verdict(words_match(
            &operand((negative, &[0, 1]))?,
            (negative, &[0, 1]),
        ))?;
        verdict(words_match(
            &operand((negative, &[0, U]))?,
            (negative, &[0, U]),
        ))?;
    }
    check_success(Operation::Negate, ZERO, ZERO, Expected::Int(ZERO), 0, 1)?;
    for negative in [false, true] {
        check_success(
            Operation::Negate,
            (negative, &[0, 0, 1]),
            ZERO,
            Expected::Int((!negative, &[0, 0, 1])),
            3,
            7,
        )?;
    }
    Ok(())
}

// check: BIGINT-ARITH-EXACT-1, BIGINT-ARITH-CHECK-1
#[test]
fn exact_integer_witnesses() -> Result<(), &'static str> {
    use Expected::{Int, Order};
    use Operation::{Add, Compare, Multiply, Subtract};

    let cancellation = &[1, 0, 0, 0, 0, 0, 1];
    let equal_left = [0, 0, 0, 1];
    let equal_right = equal_left;
    let mut far = vec![0; 12001];
    far[12000] = 1;
    let cases: &[(Operation, Digits<'_>, Digits<'_>, Expected<'_>, usize, u64)] = &[
        (
            Add,
            (false, &[U; 4]),
            (false, &[1]),
            Int((false, &[0, 0, 0, 0, 1])),
            5,
            21,
        ),
        (
            Subtract,
            (false, &[0, 0, 0, 0, 1]),
            (false, &[1]),
            Int((false, &[U; 4])),
            6,
            25,
        ),
        (
            Add,
            (true, cancellation),
            (false, cancellation),
            Int(ZERO),
            8,
            33,
        ),
        (
            Subtract,
            ZERO,
            (true, &[0, 0, 1]),
            Int((false, &[0, 0, 1])),
            3,
            7,
        ),
        (
            Compare,
            (true, &[1, 0, 1]),
            (true, &[0, 0, 1]),
            Order(Less),
            0,
            4,
        ),
        (
            Compare,
            (false, &equal_left),
            (false, &equal_right),
            Order(Equal),
            0,
            5,
        ),
        (Compare, (true, &[1]), (true, &[0, 1]), Order(Greater), 0, 1),
        (Compare, (true, &[U]), (false, &[U]), Order(Less), 0, 1),
        (
            Multiply,
            (false, &[U; 2]),
            (false, &[U; 2]),
            Int((false, &[1, 0, U - 1, U])),
            4,
            17,
        ),
        (Multiply, ZERO, (true, &far), Int(ZERO), 0, 1),
    ];
    for &(op, left, right, expected, words, total) in cases {
        check_success(op, left, right, expected, words, total)?;
    }

    let carry = vec![U; 4096];
    let mut carried = vec![0; 4097];
    carried[4096] = 1;
    check_success(
        Add,
        (false, &carry),
        (false, &[1]),
        Int((false, &carried)),
        4097,
        16389,
    )?;
    check_success(
        Subtract,
        (true, &carried),
        (true, &[1]),
        Int((true, &carry)),
        4098,
        16393,
    )
}

// check: BIGINT-ARITH-DIV-1, BIGINT-ARITH-CHECK-1, BIGINT-ARITH-WORK-1
#[test]
fn exact_division_witnesses() -> Result<(), &'static str> {
    let cases: &[(Digits<'_>, Digits<'_>, Digits<'_>, Digits<'_>, usize, u64)] = &[
        (
            (false, &[7]),
            (false, &[3]),
            (false, &[2]),
            (false, &[1]),
            3,
            263,
        ),
        (
            (true, &[7]),
            (false, &[3]),
            (true, &[2]),
            (true, &[1]),
            3,
            263,
        ),
        (
            (false, &[7]),
            (true, &[3]),
            (true, &[2]),
            (false, &[1]),
            3,
            263,
        ),
        (
            (true, &[7]),
            (true, &[3]),
            (false, &[2]),
            (true, &[1]),
            3,
            263,
        ),
        (
            (true, &[3]),
            (
                false,
                &[
                    0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1,
                ],
            ),
            ZERO,
            (true, &[3]),
            1,
            3,
        ),
        (
            (true, &[U; 3]),
            (false, &[U]),
            (true, &[1; 3]),
            ZERO,
            5,
            779,
        ),
        (
            (false, &[5, 0, 0, 0, 1]),
            (false, &[1, 0, 1]),
            (false, &[U; 2]),
            (false, &[6]),
            9,
            2259,
        ),
        (
            (false, &[U; 3]),
            (false, &[U; 3]),
            (false, &[1]),
            ZERO,
            7,
            1359,
        ),
        (
            (false, &[U, U - 1]),
            (false, &[U]),
            (false, &[U]),
            (false, &[U - 1]),
            4,
            521,
        ),
        ((true, &[3]), (false, &[7]), ZERO, (true, &[3]), 3, 263),
        (ZERO, (true, &[U]), ZERO, ZERO, 0, 1),
    ];
    for &(left, right, q, r, words, total) in cases {
        check_success(
            Operation::DivRem,
            left,
            right,
            Expected::DivRem(q, r),
            words,
            total,
        )?;
    }
    Ok(())
}

fn layout(op: Operation, left: Digits<'_>, right: Digits<'_>) -> (usize, u64) {
    let m = left.1.len();
    let n = right.1.len();
    let k = m.max(n);
    let (words, bulk) = match op {
        Operation::Negate => (m, 2 * m),
        Operation::Compare if left.0 == right.0 && m == n => (0, m),
        Operation::Compare => (0, 0),
        Operation::Add | Operation::Subtract if m.min(n) == 0 => (k, 2 * k),
        Operation::Add | Operation::Subtract => (k + 1, 4 * (k + 1)),
        Operation::Multiply if m.min(n) == 0 => (0, 0),
        Operation::Multiply => (m + n, 3 * (m + n) + m * n),
        Operation::DivRem if m.min(n) == 0 => (0, 0),
        Operation::DivRem if m < n => (m, 2 * m),
        Operation::DivRem => {
            let words = m + n + 1;
            (words, 2 * words + m * 32 * (3 * (n + 1) + 2))
        }
    };
    (words, bulk as u64 + 1)
}

fn check_shortfalls(op: Operation, left: Digits<'_>, right: Digits<'_>) -> Check {
    let (words, total) = layout(op, left, right);
    check_failure(op, left, right, words, (0, 0), Failure::Fuel)?;
    if words > 0 {
        check_failure(op, left, right, words - 1, (0, 0), Failure::Fuel)?;
        check_failure(
            op,
            left,
            right,
            words - 1,
            (total - 1, total - 2),
            Failure::Workspace,
        )?;
        check_failure(
            op,
            left,
            right,
            words - 1,
            (total, total - 1),
            Failure::Workspace,
        )?;
    }
    if total > 1 {
        for capacity in [words, words + 1] {
            check_failure(
                op,
                left,
                right,
                capacity,
                (total - 1, total - 2),
                Failure::Fuel,
            )?;
        }
    }
    Ok(())
}

// check: BIGINT-ARITH-BOUNDS-1, BIGINT-ARITH-WORK-1, BIGINT-ARITH-DIV-1
#[test]
fn workspace_fuel_and_zero_division_precedence() -> Result<(), &'static str> {
    use Operation::{Add, Compare, DivRem, Multiply, Negate, Subtract};
    let a = (false, &[U][..]);
    let b = (true, &[1, 7][..]);
    let same_width = (true, &[1][..]);
    let cases = [
        (Negate, ZERO, ZERO),
        (Negate, b, ZERO),
        (Compare, a, b),
        (Compare, a, a),
        (Compare, b, same_width),
        (Add, ZERO, ZERO),
        (Add, ZERO, b),
        (Add, a, b),
        (Subtract, ZERO, ZERO),
        (Subtract, b, ZERO),
        (Subtract, b, b),
        (Multiply, b, ZERO),
        (Multiply, a, b),
        (DivRem, ZERO, b),
        (DivRem, a, b),
        (DivRem, b, a),
    ];
    for (op, left, right) in cases {
        check_shortfalls(op, left, right)?;
    }
    check_failure(Multiply, a, b, 3, (11, 10), Failure::Fuel)?;
    check_failure(Multiply, a, b, 2, (11, 10), Failure::Workspace)?;
    check_success(Multiply, a, b, Expected::Int((true, &[U, U - 6, 6])), 3, 12)?;

    for left in [ZERO, a, b] {
        verdict(matches!(
            workspace_limbs(&request(DivRem, left, ZERO)?),
            Ok(0)
        ))?;
        for words in [0, 3] {
            check_failure(DivRem, left, ZERO, words, (0, 0), Failure::Fuel)?;
            check_failure(DivRem, left, ZERO, words, (1, 0), Failure::DivisionByZero)?;
            check_failure(
                DivRem,
                left,
                ZERO,
                words,
                (531, 530),
                Failure::DivisionByZero,
            )?;
        }
    }
    Ok(())
}

// check: BIGINT-ARITH-BOUNDS-1, BIGINT-ARITH-WORK-1
#[test]
fn preflight_checks_full_u64_domain() -> Result<(), &'static str> {
    let maximum = u64::MAX;
    check_preflight_failure(
        Shape::Binary {
            op: BinaryOp::Add,
            left: maximum,
            right: maximum,
            same_sign: true,
        },
        maximum,
        (maximum, maximum - 1),
        Failure::Workspace,
    )?;
    for (available, failure) in [
        (1 << 33, Failure::Fuel),
        ((1 << 33) - 1, Failure::Workspace),
    ] {
        check_preflight_failure(
            Shape::Binary {
                op: BinaryOp::Multiply,
                left: 1 << 32,
                right: 1 << 32,
                same_sign: false,
            },
            available,
            (maximum, maximum - 1),
            failure,
        )?;
    }
    check_preflight_failure(
        Shape::Negate { limbs: maximum },
        maximum,
        (0, 0),
        Failure::Fuel,
    )?;
    check_preflight_failure(
        Shape::Binary {
            op: BinaryOp::DivRem,
            left: maximum,
            right: 0,
            same_sign: false,
        },
        0,
        (maximum, maximum - 1),
        Failure::DivisionByZero,
    )?;
    check_preflight_failure(
        Shape::Binary {
            op: BinaryOp::Compare,
            left: maximum,
            right: maximum,
            same_sign: true,
        },
        0,
        (maximum, maximum - 1),
        Failure::Fuel,
    )?;
    let mut fuel = 1;
    verdict(matches!(
        preflight(
            Shape::Binary {
                op: BinaryOp::Compare,
                left: maximum,
                right: maximum,
                same_sign: false
            },
            0,
            &mut fuel,
        ),
        Ok(0)
    ))?;
    verdict(fuel == 0)?;

    let limb_count = (maximum - 1) / 2;
    let mut fuel = maximum;
    verdict(matches!(
        preflight(Shape::Negate { limbs: limb_count }, limb_count, &mut fuel),
        Ok(actual) if actual == limb_count
    ))?;
    verdict(fuel == 0)
}

fn integer(value: i128) -> (bool, Vec<u32>) {
    let mut magnitude = value.unsigned_abs();
    let mut limbs = Vec::new();
    while magnitude != 0 {
        limbs.push(magnitude as u32);
        magnitude >>= 32;
    }
    (value < 0, limbs)
}

fn digits(value: &(bool, Vec<u32>)) -> Digits<'_> {
    (value.0, &value.1)
}

fn check_small_pair(x: i128, y: i128) -> Check {
    let left = integer(x);
    let right = integer(y);
    let left = digits(&left);
    let right = digits(&right);
    for (op, want) in [
        (Operation::Negate, -x),
        (Operation::Add, x + y),
        (Operation::Subtract, x - y),
        (Operation::Multiply, x * y),
    ] {
        let (words, total) = layout(op, left, right);
        let expected = integer(want);
        check_success(
            op,
            left,
            right,
            Expected::Int(digits(&expected)),
            words,
            total,
        )?;
    }

    let op = Operation::Compare;
    let (words, total) = layout(op, left, right);
    check_success(op, left, right, Expected::Order(x.cmp(&y)), words, total)?;
    if y != 0 {
        let op = Operation::DivRem;
        let (words, total) = layout(op, left, right);
        let quotient = integer(x / y);
        let remainder = integer(x % y);
        check_success(
            op,
            left,
            right,
            Expected::DivRem(digits(&quotient), digits(&remainder)),
            words,
            total,
        )?;
    }
    Ok(())
}

// check: BIGINT-ARITH-EXACT-1, BIGINT-ARITH-DIV-1, BIGINT-ARITH-CHECK-1
#[test]
fn bounded_signed_integer_oracle() -> Result<(), &'static str> {
    for x in -18..=18 {
        for y in -18..=18 {
            check_small_pair(x, y)?;
        }
    }
    let b = 1i128 << 32;
    let values = [0, 1, b - 1, b, b + 1, b * b - 1, b * b, b * b + b + 1];
    // Keep products in i128 while putting high bits past three limb boundaries.
    for x in values {
        for y in [1, b - 1, b + 1, (1i128 << 62) - 1] {
            for (sx, sy) in [(1, 1), (-1, 1), (1, -1), (-1, -1)] {
                check_small_pair(sx * x, sy * y)?;
            }
        }
    }
    Ok(())
}

fn decode_integer(hex: &str) -> Result<(bool, Vec<u32>), &'static str> {
    let (negative, magnitude) = match hex.strip_prefix('-') {
        Some(digits) => (true, digits),
        None => (false, hex),
    };
    if magnitude == "0" {
        return Ok((negative, Vec::new()));
    }
    let mut words = Vec::new();
    let mut end = magnitude.len();
    while end != 0 {
        let start = end.saturating_sub(8);
        let word =
            u32::from_str_radix(&magnitude[start..end], 16).map_err(|_| "invalid fixture hex")?;
        words.push(word);
        end = start;
    }
    Ok((negative, words))
}

fn fixture_fields<const N: usize>(row: &str) -> Result<[&str; N], &'static str> {
    let fields: Vec<_> = row.split_ascii_whitespace().collect();
    fields.try_into().map_err(|_| "wrong fixture column count")
}

fn identity(left: Digits<'_>, divisor: Digits<'_>) -> Check {
    use Operation::{Add, DivRem, Multiply};
    let (words, mut fuel) = layout(DivRem, left, divisor);
    let mut division = vec![CANARY; words];
    let Ok(Outcome::DivRem {
        quotient,
        remainder,
    }) = execute(request(DivRem, left, divisor)?, &mut division, &mut fuel)
    else {
        return verdict(false);
    };
    let q = (quotient.is_negative(), quotient.limbs());
    let r = (remainder.is_negative(), remainder.limbs());

    let (words, mut fuel) = layout(Multiply, q, divisor);
    let mut product = vec![CANARY; words];
    let Ok(Outcome::Integer(product)) =
        execute(request(Multiply, q, divisor)?, &mut product, &mut fuel)
    else {
        return verdict(false);
    };
    let product = (product.is_negative(), product.limbs());
    let (words, mut fuel) = layout(Add, product, r);
    let mut sum = vec![CANARY; words];
    let Ok(Outcome::Integer(sum)) = execute(request(Add, product, r)?, &mut sum, &mut fuel) else {
        return verdict(false);
    };

    verdict(words_match(&sum, left))?;
    let magnitude_order =
        r.1.len()
            .cmp(&divisor.1.len())
            .then_with(|| r.1.iter().rev().cmp(divisor.1.iter().rev()));
    verdict(magnitude_order == Less && (r.1.is_empty() || r.0 == left.0))
}

// check: BIGINT-ARITH-EXACT-1, BIGINT-ARITH-DIV-1, BIGINT-ARITH-CHECK-1
#[test]
fn arbitrary_integer_oracle_corpus() -> Result<(), &'static str> {
    for row in DIVISION_CORPUS.lines() {
        let [left, right, q, r] = fixture_fields(row)?;
        let left = decode_integer(left)?;
        let right = decode_integer(right)?;
        let q = decode_integer(q)?;
        let r = decode_integer(r)?;
        let (left, right) = (digits(&left), digits(&right));
        let op = Operation::DivRem;
        let (words, total) = layout(op, left, right);
        check_success(
            op,
            left,
            right,
            Expected::DivRem(digits(&q), digits(&r)),
            words,
            total,
        )?;
        identity(left, right)?;
    }
    for row in ARITHMETIC_CORPUS.lines() {
        let [left, right, added, subtracted, multiplied, order] = fixture_fields(row)?;
        let left = decode_integer(left)?;
        let right = decode_integer(right)?;
        let (left, right) = (digits(&left), digits(&right));
        for (op, value) in [
            (Operation::Add, added),
            (Operation::Subtract, subtracted),
            (Operation::Multiply, multiplied),
        ] {
            let expected = decode_integer(value)?;
            let (words, total) = layout(op, left, right);
            check_success(
                op,
                left,
                right,
                Expected::Int(digits(&expected)),
                words,
                total,
            )?;
        }
        let op = Operation::Compare;
        let (words, total) = layout(op, left, right);
        let expected = match order {
            "-1" => Less,
            "0" => Equal,
            "1" => Greater,
            _ => return Err("invalid fixture order"),
        };
        check_success(op, left, right, Expected::Order(expected), words, total)?;
    }
    Ok(())
}

// Embedded fixtures generated with Python integers and Random(0xB17A71).
// Division uses abs(x) // abs(y), sign application, then x - y*q.

const DIVISION_CORPUS: &str = "\
11a15820d42ff05aed6a718e65d2ffb8e0b377114b1bf8d3b4 bf8d3d697ceaf26ace439bb01f968f919db37f7b1a13973ba11c9284281138d8a33e0edca27df6bcac158bf3d3389c9b091e2cc0c40 0 11a15820d42ff05aed6a718e65d2ffb8e0b377114b1bf8d3b4
-39811b6a91e6a293fd40814cb8593ec8b29943bbb255e41a1f0bdc69d9205ce1b917d1d5 1ab297139c61fa75b6f458c7791545cc121fc9aa5557d3b824 -22766ca3be75fe5ac4b28f7 -4809a57765fc98dc2fa3782211861999cd6b79fddc47f8719
342b6a507ef8d0f720fd9bdf8b0f8d9c361d4e4ad6b5c155e03fd5639ca9383df927ceb882373e2bed223ac43754d43 -bf6de130964887bf273dac5620ddfb130a6ec006a -45c450e58d399703d4b4a340c17933b8850684f9ed64c3e7f53360 55116097bbd3c50dfcfa50593ae6493329b6e0783
-7e -6 15 0
3699853ce8cc49cfd2e855864ed9203fbda45 5827bc27b050736a5a2 9e8e48cdced6f9a11b e01d6c15885c7b802f
-2c263790ea16c2ad38b3629252522e55449be0 1a15c3a16923a33259 -1b148ac473ea6382aba47 -1860b6aa125d2fb31
7283964b14cd8565e3869529c9 -b51cd8d98cf699dd3b06 -a1dd21 aa5763b2932396566003
-186e7cb0bc8c533d8 -10129a 1852361c9393 -4176a
32756367fa6b4108d978ea21 1d70650f93e6a62ea804ab5b3b9fd37bb4cef1f807ca52326fe70560db4f88 0 32756367fa6b4108d978ea21
-1c932399904e31fdc9ca2445422cb33911287fd05bf0b3d83a2a92a81a8bb983a20f558dbbc5bc7e682ede433b5040c99d61 f58aefeec4c64a59cfe7 -1dcaade4a47212a905c8a8c865e8aefc19ec9abba1c80d07e31bd523100e482d97e495fd04012c27 -dd4e3da1906f11783d30
3e7e4fda0a88a3 -104 -3d882f1d9437 c7
-1202110f145605f5d33ad3df2e6cab9fcab628b353 -1317d8d3b714ce6649bbfc2fd f1738915848385881 -73f9f391aa349ccc802879d6
e2dcad9886b4c5f605d27f2194cbecc1fbf07da1 291e7b4e93f5ae67054b29065333f8ceabf5ce8f6886dba405cb6608e107b 0 e2dcad9886b4c5f605d27f2194cbecc1fbf07da1
-1190ffcf0649e4458e930c1e5b2375ac77074986103ca64d795ebb06c0c6f3ca817609e45ce1b66c7bc3734325dfff5c8809d9c57fd1e124a656f67ee837 3d3b1cfe7cfaeba2741942bc7b610e5fee408c0fecfb0021c36e11a984a16f66aff3dd2260e5549f -49717b1e558971ab091088d513d5237cd31e4349782d -1f19a3be555f0db9efa10047c590dea82dbb72b990e556a7783dc2f846b80a0a7bd20bb3b02d8044
c4b7fd9091194224d46ed9c -ed7dd5015 -d40cb44eb5d2f8 99e571f44
-152f33e5220ca903318041a4bb542d9fbd80d2b7722e8112f21ce5d71562 -7a268ec6b405f9cd9185010316aaf67f80c77a10ae6342 2c65cdaf92c099 -61023c6c66a804d53e29f4c666e2204a54ee7d698842f0
a2122b1899526dcf2b63c961d2a4e118cb3ddb114dff7ec8256d9a48fa95d70 4eaf4413ce142b6928c8a9bbc3549545d60863cf36ad14dde4ee41341f6a93036bfed65a5541e 0 a2122b1899526dcf2b63c961d2a4e118cb3ddb114dff7ec8256d9a48fa95d70
-17ebaa2eb51ab0e1796680cbcf536ed364d20561bc4f24692a7e629a8dd0e56a6fb069c8a9fad76ea992e12b0128b261757609e2cb65882bab11afbc 3fa048bb58adeb7a28d6981d22125922 -603e99408c9199207d6b0281b90c10514164533101a277d4a8180ecaa602376604c88780d35ac5cec6d16e9d -6c5cfe93f7f65feecfbd462d2c269e2
320a8779a6bb5194fafad6863bc3c5bbe2a313612b3ceae4d64ded1f33eefbfc260446ba -d6df393cc54e9c95ff72ae79e4c08c -3b9e8e637b85d4bc52e3623f1b073cc54c01431724 39b5f89f82a71449ac7d5083e89f0a
-52d1e897de79434264d6b30cb0688565c040ca95e4c961da9763bdfa9dfea94c6617b593d37bb22402d29be82481187a21a65cf1ec -287a0ab447baa81e251c8c20 20bce0fef0e8b018180687dcc9ec3a3b309ede7ad693c468ea784d1c16112a1ff950813b77d42e9df65 -98684eee585752d5ae9c94c
b9dcb0ca43c2bf3f5bfe7170a31cea20e08fefada46aad2f76c85d356ad2619af0a3876977055958fa80f1e74d1cf6a1669f1f0475120 1b9f14249980e2faf7a521 6ba9a33ea2c3b47e441e09f6501b1e731ab91c1ccffa477968bbddf5faf64e010735d10791567a2e37559fe1 ffb4118f39f1a21ab01f
-25000cb3a1c700c5864918f8358e7c750ec5a4f13e34fd629b83e29e1182b52ecb8578c42525b5d2f1521f13de8 c0167e8ab27408fb -314f9f500c414732a67bc82e672bf7a898680704681cd0474e5212d6880b094ee47754a03ce -6e7d461fdce912ee
18063d8214f8aece9e1a1bd0d90df97032d01cc9b3accbca0690719d08f38f6f894edbfa3928b9fb831997b56d1aaf6be18bc586e4f3876c730f772ce60a -8762cf5b844cb84a18699489 -2d6d6da5b51951a28f339c0afcda542b3cbfb2a2ecdd07afb875ad4f6482330e468d873bc08407e71f550e632a100ee080aa 2d3caebe3a37209500ebc310
-b1533923c02c8498910de4e48d7f000e4a -7e82b6982a 166d3510e5f4f731dd1ccbd50 -64c217f2a
1a2af9759b68f1079fdbad9665cfe31736872139696a9d42991cd233a403e9aa59b 1a9214842cc0ab2250a7f34722bacf5ea2deb6d08d8c39a59a29a0feb14bb fc1e9b ea57202e522d31f982cfddb0aa58e828dd8f3b860ed0c8280db2a6c32e62
-ec1968757945cb325ccd440d92410509cfa61959be6b479e976008411f3323a07e4f151881f64317da878c2f1208a1887cfd98c644e548568cf6c1fe1fc1a 23fe7ce8f062fbf728206538d83fc86888adc7d95189750fcb95866cbfac849f434f35 -68f34191ffb5f234632075ce179ff8ca8774915fb8d04ff60f61bfd1 -11f51dc2f57939aa8ba816da3d3cf86278243bed48679e04cf9ad65471423fc3c0c6d5
143f65dc20c47b32c9803ccff900bc1a10a21cf5526f49cb11a7f1fa4cfa820fe86175146e89e8f68dc23 -449374463cc8ae717429c4 -4b9610694ae15c2a7595e767ea7680c32f53f12b869445ac217b100d85e3015 9f84daf658d24c314af0f
-1fee03d8be9fc8175b8357ce652d6426893991c0381c09b1d86465129f6546e281732071cdd60e4f20532542367f1c4d01b915553ae5 -3c1e9a89cd8753e83df9feb50c91fb0620c80d40d7dfdbf94a452caf420c2abe7085b5e53d0a3d7edd56e6d2886ce7 87f672bb209019 -36b82542551ef4dc2294587abb08ddf1b187711b5d72bbf0788afcac2e5a547177f47d35628df177f23d496ee0a856
10f08a2d6c4a7a50cb0478ef3d83193fe5d13e3600e20b2e16c88020b2bd140 f2a610112616d71cadbeacbe25529b98a8da01d3f8aea3f41e0cd535b7b53e6f3d7f7ec614377f805689eefc10bc41b50c4f970db650a73d7aced9 0 10f08a2d6c4a7a50cb0478ef3d83193fe5d13e3600e20b2e16c88020b2bd140
-14ef7ce0fd68c6a40bf9aa510ea7b5315c9f14b764847cfdd56e177bcf15a1511294775f7819d5b007088f6600cbf0a 511b05f18aaa859a424193 -42149517c03ab06529f24528e9cbaad8dd4a79c646087cf5c1f97815af5ddd2ca97f3caf5 -242446646615d1835cff5b
cf8f9efe71197052b3ebd26271b8813263d95cfe517d5b9f758785 -667 -206b66c61f190f337f48ea0970e23ef9f82ab2870013947afed5 1d2
-a2f45b5b2ea3ec1ffdc751dc81af029899f82a564b4842404820e82 -98532a36b948b0cc192e9b67dbdc8fab9ec 111dd492e7f709c0763d2 -2b9605d203359845c98ff6246554b7b46ea
919997206e4dcc1a4fb5e92dde84c58787dc5428640319f9a3 d9dd95aee1b84d73c ab15d4a45039d3b71239b5fa2a7429f81 b51b93ab102034067
-66f31128af48c0920a183c 163a38 -4a1b36a557bff8670 -f4fbc
78447ad63c876fdcfa31c64b1ef708ecbd1aa06108c79155e775c65f11419f3a7c6a54aeceb001a3ba686227bbc810158c56f61700ed5bb -15e31a19010058 -57eb1b51ae0dc0c730f9d970713c1999b53c79656c28aee097872902549f96cf162e3e9140de7c160c4eacec63aeb67b03 585159b518cb3
-62c951f6221bb074523fabfbf5867e9d16db4982be23a85b953ef4070b -20d3f57d0d4cc7d8a8733ba8c8a59cc2fa30f 3025bebc43e8be693b2e85 -2f11aa205bfc63b6aa2cd849223fdf729e40
4a566b562403487fa70d84f325fc45ec9420787cb323f33a831753f14f56a c64cabeb4b71f1b466745f137 5ff7d327b43ce5c683d45a3148bbef53cce2 7e137700690c28ff5c9492edc
-66a27e4b2acc70aea64b1fcf3c16d7d0e124bceb1f3bf129217da5d04c8af8738e8dfd09622169c449135a7f77dcbcc36dc3aa 60248f717ac87137ed60628162 -111493cf970b13c2d114425b64bfe2374ee75dc232d33c895ac7ff02b12d7dbd33709e05dc183 -1c3cf3541c85c379296ce0ac84
b0d7da7bfe3ecd792bff9fb1624c6f996035480e9e2b4f54061d67166e37480ca8d28b8354becf -fe00b -b23bd7a21e3bd050ae2470da08c819c3552950227c0bb16ed9d4db0a2bf83a468dddc585e 8b2c5
-b6ddfd99239bdd2ce9da159dc0aebc2d339087f098a1d8eba52ac8b53b18617d4b698d9ae6512285 -10ed3d65dee5beda acdafaa8d4c99bf18433b69905b00aac1875b87493b0dad6d07191edc10d71328 -93547ec1c2b2275
1eec4ebcccb5cf11bb9c200156182f553b87b1650b5c73f9395d802def9163548ea9b5af6f03638fddf cbe9de036eff440e6b87764201e66c9b721e40873fee2ca3520cde5e6543fbe6c485d4f9f7249a2f8f98fef284596cdc 0 1eec4ebcccb5cf11bb9c200156182f553b87b1650b5c73f9395d802def9163548ea9b5af6f03638fddf
-7cfad2c439db2165aaaa66982a011c25dc98644a 10317e2bbecaabbbe51c145 -7b7cd6aa16735b8a3c -ec8fb2e23814bd7cb8e61e
163b0942c1e80a1a8e9c90217cad340ccd8d8bc93c240724d691deabf77947 -9511cda9b1b5097 -262d53779a1e39a9b6af08ee02c7900ed91ec945a345143 8eef266faa59ac2
-2cd9cc281816ea8eec18e9d89c86521bda1cca618c898c7cff688cd5a1a7209ebc87dbc0a3502404f6333372ee7472e016b22 -3b0ef1047b3cc8d444c788bea95ee152f766ddddc18bbef8d c26a1713c368b2508d3da2fbb505164f8816b0ab1914a10edb6c -8ee38e50f35033e709f07ddbd1793a5f7a2ffd513214bca6
3f61ee4e09c909 357dc3d3 12f5682 1da675e3
-1125458c9a6719e2421431a06e51dd2928aa235507fcc537bc6915f72c7 2da9945 -601fd744872d5d23da61d0344934985714e02dd62822ef17a8ac -1b8306b
b6320fce65b123cc750219 -276278a3ff5eced43df -4a04 c939bf9acf83217c9d
-25cad88c8eb3e10eb5a87243b73ff44f6483e323794cf58da028ed2d61916723e8920 -102d051e4352bb11634a7261f57e8cb3e151c1c81fd98d4a3d02957ae8c 2561a9e9749 -a40d0b180cba1cd0540df126cece2a8806874bc7f800157377fde12f34
3163db752daff988b4e69c812d190791becaa559e83462d8445bd00abf70d6af0744f68 156c37c19234289e55a3fb063c4b870131e8b557404214c3d719a80d3a78ed6e5de92c08d8 0 3163db752daff988b4e69c812d190791becaa559e83462d8445bd00abf70d6af0744f68
-1b39301a81b836abea802638c48cbf0c d2a96ed -2115148fd7869b38ad21626d7 -102d001
1163c9 -762 -25a 755
-16925780d79eca8b81c5adadf1fa043afd6ca79ed1d906086d2583361a5466593545fe613bc28833c455411b5e88e5888db9d1f811308af -44f3b9bd30 53cd64a9293e6100b1cbaa0edf20e189dfd265f4565d2faa693b87315e750c00e43f8fc80fec51c07523159a24adc859a46b2 -4381525d4f
3 9ac87d25 0 3
-1f6fbdf30ceb0481617daf1daa73ebf7d3ab76a0a0bcd5a0260b2d23af18158e491c23e1ed1b42f4538dde1bc06c7bc647690208751e0e7e224f0c83c1 552f012d9cc22a38db06d8f52cfd8e113c219ef160792758049f1b3fb7dd2b24a7060d56f90ca0f1c7deca28e40bb716 -5e79a9323ba0a5d9007a7334e6 -53c173d58d25239121b24dc81d32f12efc0c23b43eb6e2c6cd2e7e20b9150e940b7c537fc0e0e7db4e68e28f50738dfd
8f6ae556b618a4ccfc2dba7ab8adc69cfdc668fc25e3c0e72ce837b4aa9fc45571dc13cdb9d3ad14fa5d68 -5743f593271ba1fc1cc348fc2119e02f930991d622116832e26d2 -1a4b9fd42796159f57df1b27e4c3a48266 10a84cee910313034a494709a9bfa25e79cff085073ec8c5841bc
-3f3f7b376d -3a9abb6 1144 -2028515
16218498b60287de61273e24ee897483a36a251557d4fc1e63cbad524515631a77f3369297dc4532a8486a3f9 1cfad60d480e7619653ff3023b438068cebf5319a19a133cab47411ef276fefffd70e6ae4abf52457f1bf2cff65cb92b0e4d1049af665a81fc81ab59 0 16218498b60287de61273e24ee897483a36a251557d4fc1e63cbad524515631a77f3369297dc4532a8486a3f9
-222d95734e47ed245d992f41b5922c15d23d7fc884c923b203364a6693d62bc6f081b1ae7bb64e680b436b369e288e666e2 961cf258673882fce080f54a3766e9b4efedefaacfcb7ea6c76f0496efec79239a81f20613d43749b3b34ec -3a495ffed53a -5622e008bce843cafb49b389f84ea15c451100f952bc89dd0f22e6f2adc3801f0f2a43954858fa1044c0d6a
7f0e433c21deda686ae3cec3caba249cc5b94bb79f37b104d375a712fdd413e3ccc4 -2822b562967861c7a988c4222376931e8f0374ac1eb615b769a71d6a9760b89 -32a68e 1a230290759dcd7e486d08afea901386049a087b7659a77ba98dd1482c90c6
-c042bb0a02e723c77 -a1a57 1307bf6590ab5 -736f4
6c5bbd10c151ea81399e36870bb88846fd326ff8ddd6daba1dd712a9bb34c 6c21e87a34928e48ce7790d5287ed52c6f9d42710fac108b8dfe2ab300c83 1 39d4968cbf5c386b26a5b1e339b31a8d952d87ce2aca2e8fd8e7f6ba6c9
-129b91b1c3f0be82 1e6eb20a6 -9c878d8 -15e8f6272
784ff8f571d053a06ec1a72f31430f4c2420e91d7402ec6c068fc33 -9cb3567c7681fc4805a8285d26302bb2de898aedb1e060963 -c48d96 266fda9b712cef97591d1190eee6a03a995b80e3aa5e7f531
-7466af81c756d202f12f178fb6f8b46265a1 -6739aa69bceaa91e573ca17c92 120ad2247ed -2977fe1219c0591b8393f19477
3e503b09176f8f95dcea1965d0970dbe4d8eb06f91db12b96fc1fa7d1ac7b45eb7a315a74597dfdd0e65c2d9fc303f0661c3e2646a28b cbed81e60feba5ac1050bd40545855d945b8d3642d298851c905259aeae96f95899b1 4e399398c385279e0335e29543731945317c44d3 3eb3e318c1b9a1cf8c6cd85d1720a7df663a0e1278a54cc965933eecaa988c6b0f1a8
-1bfc3de32bfe8e949b37009a164db5f4b9f619bc9da5cd6420e92931a408c0f01a86fd37223f389f548 1931dcbe76d6716e23c62a9faf42fe6402195d84c747da047172431 -11c5ab18202956cf316c95dddb556 -2129247f1c552ec5b0e536362e24509a4e5107e1e3846fa9e027d2
68414dfe36163393b8612eead2e6b938a639d40984fd791b19de631337 -3fd5979e4251b66b860c7f473dd39e4608a081aef023bcd10be57 -1a21a4 c701d27ad732fa485072e519d751755dd494b2ff23a80249ec7b
-3bba439166bbce84414105faab739c531d737d2d6dfdc56e2a579fc1a0bf613f810e1 -102f72a9ef505209103a7f3d 3b0b2b9e95003b09c12fb0e2608fc383dce18a2a81ce02 -85a2ca5ef722298c162fc67
a60ac3d89ec1772658 6420fdee125de0c9ab4035fdf0460b8697a07abadbb90d852a36c6b552b53baf9477b3a0b9733af53d3a63bf3dd8679ff42a44719226a949ae0c0c43f2d85 0 a60ac3d89ec1772658
-171dcad31523952cb261dd4deb2717637dd8896cbe8fa2a001e1611e02c71 18c1d7fd1e90169e9f107d54195b598b3d19fd5330c5ad8d -ef087d5691ef7 -175755b902000099c54b9551667843a282e0c34558fa3366
bd8695bb58d1ed81125c607bd25ab89544868ba54f7c592cf59e5a303ed1d9fca58917a6d07069ddfb2519f46d41a8c300b21ad2c8e381e4 -4b8459a23905d3418c27e2002da1ca2b78f013d73c935b78d752444bb75308c206a4b2896593949e5de00 -2827c543526bebe0ced5472a8a9d 4a4e9eb3a41046b5b3dc0de29caf5ab43ece313946ebb4acc7387adaaf094b372cd52d499ea92213e5be4
-dbe363786617ce3d697ae757c77f30b619314e10c731236ec12252cc401fe19ef7f070bc0fc5ff8b7eb3 -e14db6802a90bcdbfde6a9556243ef46bc f9d8cbd49f9e0710b36899fbde7ac77775451abadc91513d86 -879e2272c46f228a0a98118cd08ef5ac4b
9f6ffb093eb33744457654c401194183d65faea 5139cda6aac6a297fe1152e3fce473f9647478dc7f9785d9db01ec66375 0 9f6ffb093eb33744457654c401194183d65faea
-2f2b52b0f80dfcfb17d 27cdb8a3c992d3477 -12f -ed5271c7934e98a4
1e1f3739ea9e737dec5f32bb3130e82e6cda063b170fdf7e5f68ced4fddc6e1eadc3b5472c781027ad8a0176d732539af8e0a438747fbbf3e -149304019ec24859b347477935b9 -176cc7f2a98d7eda645053b273f37e0fab5624757ffc16c992e3a4059a0bf07189eaeb62a87dd8464a22ff b0ba1c40ca0b1d2c136dfa2a9f7
-1ea29cd296512 -28ce535a c0315 -210a80b0
15923a7c35b857c58cdc773301b2de6454bec98b37e99f6 5e16eb98f72c 3ab0f31abaa25635bec65f699035bd71f4b 2681edcbdc12
-1ef769137518932e792081d9984e66bc7ea 3c0d36b208ad971afcad5 -84028bb349b8ad -a0bcecf75941f3199df9
2b85c28babc5b8058a3198c21179986240c2e8de31c1003782d9212843 -15bc99af0e742312748d300c156432118b78ca3b9eaf60bb947 -20093ea2 334aec1886eb0abfb02fdea62773f25cfc32598ba9eb57b755
-2c7b7826f99a072e228315fab134e1d18ef05756708c -2d65d47f484e2399ef25b88518ac fad66e0740d813be -2109849ebc3afed7b913b2995ce4
30088b340f676cb854418ecf638904f7814941a64ab35c6b8ea31ce1396db78138bc36fcfe27452f536e19662e7d813e70e77364b99163631e a9ec9d 485d6694c571dca6c233e489aa5d375e5cea61d9239f96a654b146757910c31ce3e3d7620418d0bb5a6fd557bcff3099334d8f0b0b9a 414dac
-1fac5f11afa89b4ce2a1f40dfc375c4cfc038a6bbe0cb6420 1b996d465864cd7c2b5b69b3cb50d4a638bca -125c9ecde045b -33be848a09c5bd0f5f59058edb0d700d8b52
1a0960ba3bc74a127c46fadb9a13fbe014f -20833585cc7 -cd026cfe7826f9109f10f8a7 1f4c1c8b37e
-1204f384acf5f80f2cea9fb2bf50a520a8376f133652 -3552967b9f08a393e6d7e236bc6dbb5d 56829e8edd31 -9475a8ef5b23543483279574fbd1085
ecbc10539f158ae75b9cb539872dc912b3023922a392ebe96a646c28b71394771478191dda7 1c85f6c66d56b34a270ad6805bf848bf56b4c6ea1380501d26924a4e3d9674f0f039cf81dbaca23842864 0 ecbc10539f158ae75b9cb539872dc912b3023922a392ebe96a646c28b71394771478191dda7
-7664638050b11a6 287a105d301 -2ecc8 -1c533f74cde
74b6fac272187001e375c1e53aab0 -15cb43b4a91e30ace77 -55af8fcbb5c 13b27f3fa991c7c8aec
-baaaae3ac7af053173176cb2ce9acd62279794dd04f63c7a82a8ff47ed35a838735c6db4a750ffecf6d528a957257d34 -9449d505be16e17ca4cb9938cbf58f58076f8853e9fab2bcf4eb873ff446c5a8843873 1424147b6fb4973be927c9f990c -6e09cd6273bca95ecfa9d0193a9e40749e482655ce8b6c9cbd8351e2bb74a1a7c91cd0
17a92b03e340a96b917f2858b2457e84694e1df7196b274a0e5d08d1ec78fd0 19480555cba656d55827690f8e950100534f786f6ffa710fd7c224ab795075ac9acc984c 0 17a92b03e340a96b917f2858b2457e84694e1df7196b274a0e5d08d1ec78fd0
-76b9c6b9d94c613ff9bf560425e3a5fa40acebb30d82a2a24392b94e3745b3cae dcb12f9 -89b86281a76492ad4f9d0d2ddebc4a95e80df6d4215cd61b403c5c734b -2dad2bb
14bf1a7 -23c9 -946 17b1
-1d3e031349caaf175d523b9ce8b718439d79761ad87a07938f81e2784dc1ff28d54bc502db1d7a -224de78bdbc9562554b95560a2f4ff288f43d41a9f9aa961 da393fd4686c0f66c24346c28dbdcd -3521d4bb75c9a9844fd8a87d213cb3a3c2efa8d3887ddcd
e249100c1ec1b929bcc93fbc6970807ac1e54917445c3afdba92c9ae08d5c6d1978ba9a 357195b827658e5ea265d75a9496b7f2eb96ba857500026237a9c0fbd159103b1dd5d90e6 0 e249100c1ec1b929bcc93fbc6970807ac1e54917445c3afdba92c9ae08d5c6d1978ba9a
-2570336856921988f84ed53d970f647717bfbf10a67fccfdc0d83120605ce6f0abd58dda20020b822820ebe383198f9fa 55bd5fbd752bf4b5818750b66d115f201c9dd24e078b371f -6fc8507515bf1a19abfbadc599e193e86969b542174422925 -42237ac0db0add905ea2f3d7abdfb994543a8bde8ca80b7f
250919ff82559988d308c30216c5c6c82ecea6c4211266ea027ed00fd4bb70dd62e46364a44e6e57893e7cf8791b -2823b63d800444408b0a0d7e7cf45c98e7d71ca503d82eedce56c3131f17b2d7ecc8ea7eeb58 -ec342afeb5bc30ca f4a95c191d4cfdc68ad64c2577dc008fdc51fef7330192267d4198d208877cf23d39c1245ab
-7e9 -71b 1 -ce
1 1 1 0
-ade83693fa1aee949a277cc60c14d086a67acdfd2355b33fcd76661abf96c77dbc4a2fd65734b53580ecde85a0c0a4c24636094af66f3aea3897081220ff739c 9c70ffb189280c8c8b36903dde288e029be96148d1f46337111064b4ebc7309cbf76846e7cef9728f148de425ec57d52dbd08e14101885d99a1b4289dffa07cd -1 -117736e270f2e2080ef0ec882dec42840a916cb451615008bc660165d3cf96e0fcd3ab67da451e0c8fa4004341fb276f6a657b36e656b5109e7bc58841056bcf
9d764c64ffd05aa4492c41311dbbd8ec2c422f6b6a4d2f1d368c333b100e53fd0d3f5ffd4e702e928a51e8d68efdfa6e0bf23b249e1b5dbca95b9521abe4768b -1 -9d764c64ffd05aa4492c41311dbbd8ec2c422f6b6a4d2f1d368c333b100e53fd0d3f5ffd4e702e928a51e8d68efdfa6e0bf23b249e1b5dbca95b9521abe4768b 0
-ac424cca -a1108fcf8d7f6156b9a9f64d659ef43b5317f4cf7d8d320d63b5da2c338b6e68ca912de36791cf5b865d34ad164a3e60952835f2abad797ba2a0c6d1eac0ee20 0 -ac424cca
b43ac3e6ce1024051e2c1e58724beb04ced799131f996788d8251e373fa36900 ff2939f3 b4d277badb8e4741e0946c7650a0556a4feaf7b3fa90a461da6dbddc edf6352c
-1ae378de3 8b00431b -3 -d36c492
1b0b1eaa7 -1838656c7 -1 2d2b93e0
-63451079a8180842d449acd46037f6b7f7204711f5c039ac1fe50b8f8ef8dcee0dedc93eb01571e3b52599900c73503e69d2c5f8129afbabbf636f1fdeb91369 -31a2bfeda76df0f8d963fa858f6e678beb3d3d5263225dd02434191bab128064ee0a951e60112592d8a80fa856f945e5d29e337a769b5ee0e1ed42c951cbf8c6 1 -31a2508c00aa1749fae5b24ed0c98f2c0be309bf929ddbdbfbb0f273e3e65c891fe3342050044c50dc7d89e7b57a0a589734927d9bff9ccadd762c568ced1aa3
1ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff 80000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000200000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000003 3fffffffffffffffffffffffffffffffffff 7ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff800000000000000000000000000000000001ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff400000000000000000000000000000000002
-80000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000200000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000003 10000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000001 -8 -1fffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffb
80000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000200000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000003 -1ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff 0 80000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000200000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000003
-1ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff -1ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff 1000000000000 -ffffffffffff
20000000000000000000000000000000000000000008000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000080000000000000000000000000000000000000000020000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000c000000000000000000000000000000000000000003 80000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000200000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000003 4000000000000000000000000000000000000000001 0";

const ARITHMETIC_CORPUS: &str = "\
1a932dfe77ed089c37ffc28b326 45398d16817e89d6e2f3bc8c46ffb2d839cadae07c17846ab1229eed9c295d59f3911 45398d16817e89d6e2f3bc8c46ffb2d839cadae07c321798af9a8bf638615d1c7ec37 -45398d16817e89d6e2f3bc8c46ffb2d839cadae07bfcf13cb2aab1e4fff15d97685eb 72fa4d03a67fff1d1df846f869da021b328814b5cd0dbedb176411e6bd258898155dbd34e6f79cc39a20618b1315b86 -1
-426d8d0ab2e5e354aad7be9683c1669e1ef181f2a5eb6168595aab1c12e4c348dd2cc8 b20c324aeac83ad66cf6e6e1b6c2c376dec4edb618e7db53b9ab42209db550e57ecfcbdddb98688ee4d01d4a19d25c8e12a20b805c257daa4bbc6f5937510179 b20c324aeac83ad66cf6e6e1b6c2c376dec4edb618e7db53b9ab42209d72e358741ce5fa86ed90d04e4c5be37bb36b0c1ffc201ef3cc22ff2fa98a95ee73d4b1 -b20c324aeac83ad66cf6e6e1b6c2c376dec4edb618e7db53b9ab42209df7be728982b1c13043404d7b53deb0b7f14e100547f6e1c47ed85567cf541c802e2e41 -2e335640e3072ea6914cc606c66aebdb822e61842ebbed448cd139743e93b0edd8e7dba84b3f07376bc8239ddebd999eecee5aa695e4114dfd1a63faae8a9ec8be5078d402f4517ee77725067d7d0deae8b5d3ec92fb1302ec5ef46473bfb870fef288 -1
be8ecc188c7c62b9192f2d0cdbe88373429b608145cc9d96e4d756ac09b9ed4 -325fac3d0fa4493d4cdc6691916016c826522b9918f6d753418f9ef9072f9ff 8c2f1fdb7cd8197bcc52c67b4a886cab1c4934e82cd5c643a347b7b3028a4d5 f0ee78559c20abf6660b939e6d489a3b68ed8c1a5ec374ea2666f5a510e98d3 -257f1b0fed5835a25ef8d15de54b0b1c99731a3edb5d392f33ff757658cea4c56be4d8669dba04503cf5d86b5cd3111bb73afed2733627aee3953d32e7692c 1
-20cb8c8f6065ebf0fa7a39a839ce111c2c82683b302d02258f51b4291ddc674f6aa3316435a21f093bbdd2ea97178 -c29cfd0a2bd11f9074c7 -20cb8c8f6065ebf0fa7a39a839ce111c2c82683b302d02258f51b4291ddc674f6aa3316441cbeed9de7ae4e39e63f -20cb8c8f6065ebf0fa7a39a839ce111c2c82683b302d02258f51b4291ddc674f6aa3316429784f389900c0f18fcb1 18ee5cf8c5e6259be08a9a3617eaedba4f76286a341a9e2010d5d541be14391f5069528c549fc97c6b8e5e94ba0958b89fe1cd11968a19448 -1
9a777d10085ca7a9d01e9f46bf514c3844252ad5e3792e30ddb3eeab066bac3c6deee06b38037846e0cf98b761f08b09585a44596879514f1df33b 5bf171b1c353ac8f860f8dbc 9a777d10085ca7a9d01e9f46bf514c3844252ad5e3792e30ddb3eeab066bac3c6deee06b38037846e0cf98b761f08b6549cbf61cbc25e0d52d80f7 9a777d10085ca7a9d01e9f46bf514c3844252ad5e3792e30ddb3eeab066bac3c6deee06b38037846e0cf98b761f08aad66e8929614ccc1c90e657f 377a288b6fbddbb986248a081b069280291c3d2d0218bbaca9cb481cd9f96bb30efc7f610e3d127bc2cb539e340006ea8e2337d7f39359712ad501de83ef69fcffb250bb6b1e54 1
-171179acedf1b4ea5cc181efeff272a6791bb01ee9d6dea409b21de53807c9340e6f4b79b0ca94dc96fcbb16496efb1 3c3036f83a2497c910932315a9d91193b9c40fbb4c6aaea8be32132db1b04437b9ed6e6df57a4012f89 -171179acedf178ba25c947cb5829621356060645d84324dff9f6d17a895f0b01fb4199c96c92daef288ec59c095c028 -171179acedf1f11a93b9bc1487bb83399c3159f7fb6a9868196d6a4fe6b08766219cfd29f5024eca056ab0908981f3a -56c70bf6606df240f358d3f3919ee4b92c9be9020a6bc3f9c8740624596f22d4e054c3051a9ce7a57f55e180218546edd7accabb57e728b17a6a9f4ba820e4e88a5c0b39b4d1c38140d08729607be90a9bc784db1de78c4b9 -1
56bc71c0aff9256e0ee0b22dd2679ee9c38c8c6e11d6 -5c2302eccee45c762fd2f5eea9fece5f3cb95b867 56b6af90812c3728477db4fe737cfefcdd98c0d8596f 56c233f0dec613b3d643af5d31523ed6a9805803ca3d -1f3795a2814afa37f8871d31beb97a869b94d511ea4ae597a4d956bb9b83e510b0a38567b12d2b0a8fd1a 1
-b0c19815350f097483195acf1561b380875ee59991c8c4f02b7fca5a19c66af33947fc2cd73a9a1bd70d43fefbc -1bd7e36e6e3b71e9501a63851fb0349a -b0c19815350f097483195acf1561b380875ee59991c8c4f02b7fca5a19c82871702edfe3f5cf9bc20f5f3f02456 -b0c19815350f097483195acf1561b380875ee59991c8c4f02b7fca5a19c4ad7502611875b8a598759ebb48fbb22 13397aa8df8e876711d95755f2a3748d151210f0f49c0aec3421cec95cab79a36e47dd1ad8611f363fa0b8ef6ad82d32f504a651063e511cba540686718 -1
1c8441b5d53565c14dd1e356de8804a607e369734affa0121636872a07d45fa745ae 886ac03904 1c8441b5d53565c14dd1e356de8804a607e369734affa0121636872a085cca677eb2 1c8441b5d53565c14dd1e356de8804a607e369734affa0121636872a074bf4e70caa f32271559bbb8962feb31ad0ba473950c2fc323d26d5b731b6e5d926b6c8918266d5c0ba0d4b8 1
-7c8e443f3c87f64263c56891d1db0eab869bc6f03a0ec7899176dff805820edc6e8125f8d139ebcf136d1dd46b39981f03df45ecbf1f7825 4acc31319ef55bc7e10d5ced11f1162a8387 -7c8e443f3c87f64263c56891d1db0eab869bc6f03a0ec7899176dff805820edc6e8125f8d139a102e23b7edf0f71b711a6f233fba8f4f49e -7c8e443f3c87f64263c56891d1db0eab869bc6f03a0ec7899176dff805820edc6e8125f8d13a369b449ebcc9c701792c60cc57ddd549fbac -246479080985e3263421538aea610d4e4936a2016ff0f9ff2dfaec03138b56169457e2aa336560abf7a6424a8db0dc73e532f106fcfbe365791e546a4346d64954bba6a5a4f7c8254a83 -1
3ac9a2d0c9f6b09a5e146664b37275088b46b363837e348375e915ee1f605c29c7cd58da276f639a830e8ae5697 -1895283e18de0c9a5 3ac9a2d0c9f6b09a5e146664b37275088b46b363837e348375e915ee1f605c29c7cd58da2756ce7244f5acd8cf2 3ac9a2d0c9f6b09a5e146664b37275088b46b363837e348375e915ee1f605c29c7cd58da2787f8c2c12768f203c -5a527dd1a70a0465f4c91fceed9c4c449a86803974856651d6d456f0af11b807e50d3f5495707decac4652a56e95612cc2ac97a5e53 1
-2933a -c6d1676936c2f64434a70e2a066e397cac741e30b5e141a4db14a6f39c832ea85d90c8c9b00b8291dd77bc022b8bd635ae9ef5c2dfff505193e -c6d1676936c2f64434a70e2a066e397cac741e30b5e141a4db14a6f39c832ea85d90c8c9b00b8291dd77bc022b8bd635ae9ef5c2dfff507ac78 c6d1676936c2f64434a70e2a066e397cac741e30b5e141a4db14a6f39c832ea85d90c8c9b00b8291dd77bc022b8bd635ae9ef5c2dfff5028604 1fffa18a545ce481d5efdf74f641332f4f62dfc063b3c11043f4fcc72ef1726d3fb00e7acaddf83b91227661a2e96d61ab8acc2a854c4fb9a322520c 1
25db17de6dca7150483c9491fc5e46d 1b6dcfb65d 25db17de6dca7150483c9648d959aca 25db17de6dca7150483c92db1f62e10 40e5884bf1983ba443c2a1d2938126ec586c7999 1
-4d0c8dc327beab7fe36d02ca46ffc8dd1692aec6 7914244683dc50e1adbddfd1faeb8f87fbbb8737c553418253cca08b09 7914244683dc50e1ad70d34437c3d0dc7bd81a34fb0c41b976b60ddc43 -7914244683dc50e1ae0aec5fbe134e337b9ef43a8f9a414b30e33339cf -2470fee74e162a95106a1bc75c36a992aaabdea29a3ca508e64961eae8e4885dbd49c5f42d6492d90279ce502c73cda6f6 -1
2e071ab482c5c8 -8db7ce785b6035646324c89fbf5014bda7d1bd859c59e7d5d7e91cb7f61732aa3d27b1ce7ddb901024a7c64b19d49da204b7d63d637d93b18 -8db7ce785b6035646324c89fbf5014bda7d1bd859c59e7d5d7e91cb7f61732aa3d27b1ce7ddb901024a7c64b19d49da204b4f5cbb83567550 8db7ce785b6035646324c89fbf5014bda7d1bd859c59e7d5d7e91cb7f61732aa3d27b1ce7ddb901024a7c64b19d49da204bab6af0ec5c00e0 -197af5e8de5003241ef4423edd4b4f4f8a92cfce52d713b161aedfe290655dbb001197c88edf1a7a54c3c0bc5262fb01fb9bf8c38fccb8304d49aa2ae5fa2c0 1
-108da2af682a20c421a1a1720c8feefaa7efaff5554da8e6eaf5b100069f9be8313636c4d873ee21a66cded0f36561bb5ef554df -8f0ca672297aa9cb02e2544fdffcc9eba49d47c521f2cbd7d5380a5c537648da7dda855f85d9 -108da2af682a20c421a1a1720c907e074e61d96fff18abc93f4590fcd08b408578fb58b7a44bc359b0c932473c3fdf95e454dab8 -108da2af682a20c421a1a1720c8f5fee017d867aab82a60496a5d1033cb3f74ae97114d20c9c18e99c108b5aaa8ae3e0d995cf06 93fef46d4a737770c288fd92027fabb86afafb04f3d4fc32211451d76542c36055632ed442a567c23f9ee4a4e793b55caf99a519525e8d2cff54e7ed035a178d7f831dd9996b30239f674dcd22a17186b773ed50b314ccdcc07 -1
7e0166e356f3c3a483c36674b9dcd5598f d4c9ed0866a3152dda97eddaf83fdd650605a0d91946d528062bc87b63793156938779d1469aae0a67e935d8cfbe3e157f230cd7be24ba8ba73273 d4c9ed0866a3152dda97eddaf83fdd650605a0d91946d528062bc87b63793156938779d1469aae0a67e9b3da36a1950942c7909b249974687c8c02 -d4c9ed0866a3152dda97eddaf83fdd650605a0d91946d528062bc87b63793156938779d1469aae0a67e8b7d768dae721bb7e891457b000aed1d8e4 68bc8cf97b51a65303b3e329e172743790bffe080d4d899edc360228f724676733074d446bc19f0d500b872dc004104dcc5c374f488b8b89ab60cc26d8bb3ea25d8582eddeb6d153f09e293d -1
-32150dcf9c2cccf1c22fa31c6fd20139cebb228cea413da389034bd91aa2c8e38970aeea04707255eebe384e6c3c0e11247b6 7194f29d609a83d6671aab4cdd017ef807efa9b202ff21ca9703acaa7fbc4e460 -32150dcf9c2cccf1c22fa31c6fd20139cebab0f7f7a3dd09052ce4be6f55ebe20a78a6fa5abe6f56ccf3a14abf918e54d6356 -32150dcf9c2cccf1c22fa31c6fd20139cebb9421dcde9e3e0cd9b2f3c5efa5e50868b6d9ae2275551088cf5218e68dcd72c16 -16386ebb50d3e9f534fcbcd96e6a1a305a35f75dd60936bccdbad86c4c127d6ea07147772ae73096f24d27fd94f7a74be8f71d3f179f8841b91eff7773a9459c889d2f200fc246894f3b6077f8d2d10810fc40 -1
5d540b97916b66 -69c579d080cc340fbc2ab2428ef8025d8581e316532543 -69c579d080cc340fbc2ab2428ef8025d282dd77ec1b9dd 69c579d080cc340fbc2ab2428ef8025de2d5eeade490a9 -268f76d6d3007b1d3cd7354a87851d6cf46627faba8d5b69f0c345a6d9b2 1
-84de4d95f05bd0fab3aa1aa9ce3e9d146bce74d8f0ff0d899f1fcf0c577540a4784542d8 -1591803da71b944ff -84de4d95f05bd0fab3aa1aa9ce3e9d146bce74d8f0ff0d899f1fcf0db08d447ee9fe87d7 -84de4d95f05bd0fab3aa1aa9ce3e9d146bce74d8f0ff0d899f1fcf0afe5d3cca068bfdd9 b31c0d6652376171dbc25144d17a16b7faa1affd23bc4a785f89ae7840e0bf5f955010d529ec0444d8d6f528 -1
1e7fae532e526c47ed313f489d99a7eeedf610742774eb4d4965a911aa74998ce34c0425724062459a4b0513445ef3d 9c9524d3a696a5faa2e7e4740288ee503dc15cd3fd 1e7fae532e526c47ed313f489d99a7eeedf610742774eb4d4965b2dafcc1d3f64dabae53f087a26e293008ef5a2c33a 1e7fae532e526c47ed313f489d99a7eeedf610742774eb4d49659f4858275f2378ec59f6f3f9221d0b6601372e91b40 12a792ee523d4ea7dbcb4a346dcf1737879ee1ee55904e89d17cfdb5a4586cc144db26bf26abd8e8da40fca7c288442a136ca2a975ced9c7f85320e320ccfc25e4438b649 1
-35 2d7052767503be427f079530e2b9a1237696ae275f66c19db47cae70349fd2af80d 2d7052767503be427f079530e2b9a1237696ae275f66c19db47cae70349fd2af7d8 -2d7052767503be427f079530e2b9a1237696ae275f66c19db47cae70349fd2af842 -96841128639c663c44c91e31ef06e5c578d320e26c04615a65dd01d3ae5169e55ab1 -1
5944cd258eddd33dd7aa220ad42dd81013e6d16c688cc570ad76b692d7bd1674467022ee53b0461b3b2bc352f20ab6fba65dce5c560c071dc601 -f6894120b6302a4f73e397ef1773e 5944cd258eddd33dd7aa220ad42dd81013e6d16c688cc570ad76b692d7bd1674467022ee53b0461b3b2bc3438976a4f0435b296517d2882c4ec3 5944cd258eddd33dd7aa220ad42dd81013e6d16c688cc570ad76b692d7bd1674467022ee53b0461b3b2bc3625a9ec907096073539445860f3d3f -55f7f9a9c09a812bd09c3d319185ed52d4e785ea931740b72b1cbba0dd8cbf8079cd7f5f465d79a631680eaaea89a6617a4f6f30233f89cd5f881572544918ee74dbc1ced75316b3e 1
-b75c55750882a5e14bafaff4547d892 -4004f1 -b75c55750882a5e14bafaff4587dd83 -b75c55750882a5e14bafaff4507d3a1 2dda9f6c8467f885e89a32fc3995b7c852972 -1
1ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff -80000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000200000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000003 1fffffffffffffffffffffffffffffffffff7fffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffdfffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffc 20000000000000000000000000000000000080000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000200000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000002 -100000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000400000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000005fffffffffffffffffffffffffffffffffff7fffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffdfffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffd 1
-1ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff -1ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff -3fffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffe 0 3fffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffc0000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000001 0
80000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000200000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000003 -80000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000200000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000003 0 100000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000400000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000006 -4000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000020000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000340000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000c00000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000009 1
80000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000200000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000003 0 80000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000200000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000003 80000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000200000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000003 0 1
0 -80000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000200000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000003 -80000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000200000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000003 80000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000200000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000003 0 1
0 0 0 0 0 0";
