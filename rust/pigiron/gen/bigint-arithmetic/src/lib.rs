#![forbid(unsafe_code)]
#![no_std]

use core::cmp::Ordering;

// req-none: BIGINT-ARITH-CHECK-1 — Native qualification is performed by the independent checks.

// req: BIGINT-ARITH-EXACT-1
pub struct Int<'a> {
    negative: bool,
    limbs: &'a [u32],
}

impl<'a> Int<'a> {
    pub fn is_negative(&self) -> bool {
        self.negative
    }

    pub fn limbs(&self) -> &'a [u32] {
        self.limbs
    }
}

pub enum Request<'a> {
    Negate(Int<'a>),
    Binary {
        op: BinaryOp,
        left: Int<'a>,
        right: Int<'a>,
    },
}

pub enum BinaryOp {
    Compare,
    Add,
    Subtract,
    Multiply,
    DivRem,
}

pub enum Shape {
    Negate {
        limbs: u64,
    },
    Binary {
        op: BinaryOp,
        left: u64,
        right: u64,
        same_sign: bool,
    },
}

pub enum LayoutError {
    UnrepresentableWorkspace,
}

pub enum ArithmeticError {
    DivisionByZero,
    Workspace,
    Fuel,
}

pub enum Outcome<'a> {
    Integer(Int<'a>),
    Order(Ordering),
    DivRem {
        quotient: Int<'a>,
        remainder: Int<'a>,
    },
}

// req: BIGINT-ARITH-EXACT-1
pub fn view(negative: bool, limbs: &[u32]) -> Option<Int<'_>> {
    match limbs.last() {
        Some(&top) if top != 0 => Some(Int { negative, limbs }),
        None if !negative => Some(Int { negative, limbs }),
        _ => None,
    }
}

#[derive(Clone, Copy)]
enum Work {
    DivisionByZero,
    Empty,
    Compare(u64),
    Copy(u64),
    Sum(u64),
    Product(u64, u64),
    Division(u64, u64),
}

impl Work {
    // req: BIGINT-ARITH-BOUNDS-1, BIGINT-ARITH-WORK-1
    fn workspace(self) -> Option<u64> {
        match self {
            Self::DivisionByZero | Self::Empty | Self::Compare(_) => Some(0),
            Self::Copy(words) => Some(words),
            Self::Sum(width) => width.checked_add(1),
            Self::Product(m, n) => m.checked_add(n),
            Self::Division(m, n) => m.checked_add(n)?.checked_add(1),
        }
    }

    // req: BIGINT-ARITH-WORK-1
    fn credits(self, words: u64) -> Option<u64> {
        match self {
            Self::DivisionByZero | Self::Empty => Some(0),
            Self::Compare(width) => Some(width),
            Self::Copy(width) => width.checked_mul(2),
            Self::Sum(_) => words.checked_mul(4),
            Self::Product(m, n) => words.checked_mul(3)?.checked_add(m.checked_mul(n)?),
            Self::Division(m, n) => {
                let per_bit = n.checked_add(1)?.checked_mul(3)?.checked_add(2)?;
                words
                    .checked_mul(2)?
                    .checked_add(m.checked_mul(32)?.checked_mul(per_bit)?)
            }
        }
    }
}

// req: BIGINT-ARITH-BOUNDS-1, BIGINT-ARITH-WORK-1
fn classify_binary(op: &BinaryOp, m: u64, n: u64, same_sign: bool) -> Work {
    let width = m.max(n);
    match op {
        BinaryOp::Compare if same_sign && m == n => Work::Compare(m),
        BinaryOp::Compare => Work::Empty,
        BinaryOp::Add | BinaryOp::Subtract if width == 0 => Work::Empty,
        BinaryOp::Add | BinaryOp::Subtract if m.min(n) == 0 => Work::Copy(width),
        BinaryOp::Add | BinaryOp::Subtract => Work::Sum(width),
        BinaryOp::Multiply if m.min(n) == 0 => Work::Empty,
        BinaryOp::Multiply => Work::Product(m, n),
        BinaryOp::DivRem if n == 0 => Work::DivisionByZero,
        BinaryOp::DivRem if m == 0 => Work::Empty,
        BinaryOp::DivRem if m < n => Work::Copy(m),
        BinaryOp::DivRem => Work::Division(m, n),
    }
}

// req: BIGINT-ARITH-BOUNDS-1, BIGINT-ARITH-WORK-1
fn classify_request(request: &Request<'_>) -> Option<Work> {
    let length = |integer: &Int<'_>| u64::try_from(integer.limbs.len()).ok();
    match request {
        Request::Negate(integer) => Some(Work::Copy(length(integer)?)),
        Request::Binary { op, right, .. }
            if matches!(op, BinaryOp::DivRem) && right.limbs.is_empty() =>
        {
            Some(Work::DivisionByZero)
        }
        Request::Binary { op, left, right } => Some(classify_binary(
            op,
            length(left)?,
            length(right)?,
            left.negative == right.negative,
        )),
    }
}

// req: BIGINT-ARITH-WORK-1, BIGINT-ARITH-BOUNDS-1, BIGINT-ARITH-DIV-1
fn precharge(
    classify: impl FnOnce() -> Option<Work>,
    available_words: u64,
    fuel_remaining: &mut u64,
) -> Result<u64, ArithmeticError> {
    *fuel_remaining = fuel_remaining.checked_sub(1).ok_or(ArithmeticError::Fuel)?;
    let work = classify().ok_or(ArithmeticError::Workspace)?;
    if matches!(work, Work::DivisionByZero) {
        return Err(ArithmeticError::DivisionByZero);
    }
    let words = work.workspace().ok_or(ArithmeticError::Workspace)?;
    if words > available_words {
        return Err(ArithmeticError::Workspace);
    }
    let credits = work.credits(words).ok_or(ArithmeticError::Fuel)?;
    *fuel_remaining = fuel_remaining
        .checked_sub(credits)
        .ok_or(ArithmeticError::Fuel)?;
    Ok(words)
}

// req: BIGINT-ARITH-WORK-1, BIGINT-ARITH-BOUNDS-1
pub fn preflight(
    shape: Shape,
    available_words: u64,
    fuel_remaining: &mut u64,
) -> Result<u64, ArithmeticError> {
    precharge(
        || {
            Some(match shape {
                Shape::Negate { limbs } => Work::Copy(limbs),
                Shape::Binary {
                    op,
                    left,
                    right,
                    same_sign,
                } => classify_binary(&op, left, right, same_sign),
            })
        },
        available_words,
        fuel_remaining,
    )
}

// req: BIGINT-ARITH-BOUNDS-1
pub fn workspace_limbs(request: &Request<'_>) -> Result<u64, LayoutError> {
    classify_request(request)
        .and_then(Work::workspace)
        .ok_or(LayoutError::UnrepresentableWorkspace)
}

// req: BIGINT-ARITH-WORK-1, BIGINT-ARITH-BOUNDS-1, BIGINT-ARITH-DIV-1
pub fn execute<'a>(
    request: Request<'_>,
    workspace: &'a mut [u32],
    fuel_remaining: &mut u64,
) -> Result<Outcome<'a>, ArithmeticError> {
    let available_words = u64::try_from(workspace.len()).unwrap_or(u64::MAX);
    let words = precharge(
        || classify_request(&request),
        available_words,
        fuel_remaining,
    )?;
    // The paid length is bounded by the length of the supplied slice.
    let prefix = &mut workspace[..words as usize];

    Ok(match request {
        Request::Negate(integer) => {
            prefix.copy_from_slice(integer.limbs);
            Outcome::Integer(signed(!integer.negative, prefix))
        }
        Request::Binary { op, left, right } => match op {
            BinaryOp::Compare => Outcome::Order(compare(&left, &right)),
            BinaryOp::Add => Outcome::Integer(sum(left, right, prefix)),
            BinaryOp::Subtract => {
                let mut right = right;
                right.negative = !right.negative && !right.limbs.is_empty();
                Outcome::Integer(sum(left, right, prefix))
            }
            BinaryOp::Multiply => Outcome::Integer(product(&left, &right, prefix)),
            BinaryOp::DivRem => divide(&left, &right, prefix),
        },
    })
}

// req: BIGINT-ARITH-EXACT-1, BIGINT-ARITH-DIV-1
fn signed(negative: bool, limbs: &[u32]) -> Int<'_> {
    let length = limbs
        .iter()
        .rposition(|&word| word != 0)
        .map_or(0, |i| i + 1);
    Int {
        negative: negative && length != 0,
        limbs: &limbs[..length],
    }
}

// req: BIGINT-ARITH-EXACT-1
fn magnitude_order(left: &[u32], right: &[u32]) -> Ordering {
    left.len()
        .cmp(&right.len())
        .then_with(|| left.iter().rev().cmp(right.iter().rev()))
}

// req: BIGINT-ARITH-EXACT-1
fn compare(left: &Int<'_>, right: &Int<'_>) -> Ordering {
    if left.negative != right.negative {
        return right.negative.cmp(&left.negative);
    }
    let order = magnitude_order(left.limbs, right.limbs);
    if left.negative {
        order.reverse()
    } else {
        order
    }
}

// req: BIGINT-ARITH-EXACT-1, BIGINT-ARITH-BOUNDS-1
fn sum<'a>(left: Int<'_>, right: Int<'_>, output: &'a mut [u32]) -> Int<'a> {
    if left.limbs.is_empty() {
        output.copy_from_slice(right.limbs);
        return signed(right.negative, output);
    }
    if right.limbs.is_empty() {
        output.copy_from_slice(left.limbs);
        return signed(left.negative, output);
    }
    if left.negative == right.negative {
        let mut carry = 0;
        for (i, word) in output.iter_mut().enumerate() {
            let total = u64::from(left.limbs.get(i).copied().unwrap_or(0))
                + u64::from(right.limbs.get(i).copied().unwrap_or(0))
                + carry;
            *word = total as u32;
            carry = total >> u32::BITS;
        }
        return signed(left.negative, output);
    }

    let (larger, smaller) = match magnitude_order(left.limbs, right.limbs) {
        Ordering::Less => (right, left),
        Ordering::Equal | Ordering::Greater => (left, right),
    };
    let mut borrow = false;
    for (i, word) in output.iter_mut().enumerate() {
        (*word, borrow) = subtract_word(
            larger.limbs.get(i).copied().unwrap_or(0),
            smaller.limbs.get(i).copied().unwrap_or(0),
            borrow,
        );
    }
    signed(larger.negative, output)
}

// req: BIGINT-ARITH-EXACT-1, BIGINT-ARITH-BOUNDS-1, BIGINT-ARITH-DIV-1
fn subtract_word(left: u32, right: u32, borrow: bool) -> (u32, bool) {
    let (difference, borrow_right) = left.overflowing_sub(right);
    let (word, borrow_in) = difference.overflowing_sub(u32::from(borrow));
    (word, borrow_right || borrow_in)
}

// req: BIGINT-ARITH-EXACT-1, BIGINT-ARITH-BOUNDS-1
fn product<'a>(left: &Int<'_>, right: &Int<'_>, output: &'a mut [u32]) -> Int<'a> {
    if output.is_empty() {
        return signed(false, output);
    }
    output.fill(0);
    for (i, &left_word) in left.limbs.iter().enumerate() {
        let mut carry = 0;
        for (column, &right_word) in output[i..].iter_mut().zip(right.limbs) {
            let total = u64::from(left_word) * u64::from(right_word) + u64::from(*column) + carry;
            *column = total as u32;
            carry = total >> u32::BITS;
        }
        output[i + right.limbs.len()] = carry as u32;
    }
    signed(left.negative != right.negative, output)
}

// req: BIGINT-ARITH-DIV-1, BIGINT-ARITH-BOUNDS-1
fn divide<'a>(left: &Int<'_>, right: &Int<'_>, output: &'a mut [u32]) -> Outcome<'a> {
    if left.limbs.len() < right.limbs.len() {
        output.copy_from_slice(left.limbs);
        let (quotient, remainder) = output.split_at(0);
        return Outcome::DivRem {
            quotient: signed(false, quotient),
            remainder: signed(left.negative, remainder),
        };
    }

    output.fill(0);
    let (quotient, remainder) = output.split_at_mut(left.limbs.len());
    let divisor = right.limbs;
    for (&word, quotient_word) in left.limbs.iter().zip(quotient.iter_mut()).rev() {
        for bit in (0..u32::BITS).rev() {
            let mut incoming = (word >> bit) & 1;
            for digit in remainder.iter_mut() {
                let outgoing = *digit >> (u32::BITS - 1);
                *digit = (*digit << 1) | incoming;
                incoming = outgoing;
            }

            let padded_divisor = divisor.iter().copied().chain(core::iter::once(0));
            if remainder
                .iter()
                .copied()
                .rev()
                .cmp(padded_divisor.clone().rev())
                != Ordering::Less
            {
                let mut borrow = false;
                for (digit, divisor_word) in remainder.iter_mut().zip(padded_divisor) {
                    (*digit, borrow) = subtract_word(*digit, divisor_word, borrow);
                }
                *quotient_word |= 1 << bit;
            }
        }
    }

    Outcome::DivRem {
        quotient: signed(left.negative != right.negative, quotient),
        remainder: signed(left.negative, remainder),
    }
}
