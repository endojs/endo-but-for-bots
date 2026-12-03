//! Bounded bytewise BigInt bitwise operations and signed shifts.

use crate::{
    compiler::{bigint_literal::MAX_BIGINT_PAYLOAD, Binary},
    heap::{BigInt, Value},
    store::{problem, StoreErrorKind, StoreGroup},
};

use super::{invalid_code, Stop, Vm, VmResult};

pub(super) const MAX_MAGNITUDE_BYTES: usize = MAX_BIGINT_PAYLOAD - 1;
pub(super) const MAX_MAGNITUDE_BITS: u64 = MAX_MAGNITUDE_BYTES as u64 * 8;
const MAGNITUDE_LIMIT: Stop = Stop::Resource("bigint-magnitude-bytes");

impl<G: StoreGroup> Vm<'_, G> {
    pub(super) fn bigint_bitwise(
        &mut self,
        left: &BigInt,
        op: Option<(Binary, &BigInt)>,
    ) -> VmResult<Value> {
        bitwise(left, op, |work| self.charge(work))
    }

    pub(super) fn bigint_shift(
        &mut self,
        left: &BigInt,
        count: &BigInt,
        left_shift: bool,
    ) -> VmResult<Value> {
        shift(left, count, left_shift, |work| self.charge(work))
    }
}

pub(super) fn magnitude_bit_length(magnitude: &[u8]) -> VmResult<u64> {
    let Some(&first) = magnitude.first() else {
        return Ok(0);
    };
    (magnitude.len() as u64)
        .checked_mul(8)
        .and_then(|bits| bits.checked_sub(u64::from(first.leading_zeros())))
        .ok_or(Stop::Fuel)
}

/// The threshold is at most the largest bit width, so matching it by byte
/// width first limits the decode to three bytes even for a maximum-size count.
pub(super) fn bounded_count(magnitude: &[u8], limit: u64) -> Option<u64> {
    debug_assert!(limit <= MAX_MAGNITUDE_BITS);
    let limit_width = (u64::BITS - limit.leading_zeros()).div_ceil(8) as usize;
    if magnitude.len() > limit_width {
        return None;
    }
    let count = magnitude
        .iter()
        .fold(0u64, |count, byte| (count << 8) | u64::from(*byte));
    (count <= limit).then_some(count)
}

fn reserve(bytes: usize) -> VmResult<Vec<u8>> {
    let mut buffer = Vec::new();
    buffer.try_reserve_exact(bytes).map_err(|_| {
        problem(
            StoreErrorKind::Storage,
            "BigInt bit operation allocation failed",
        )
    })?;
    Ok(buffer)
}

/// Stream least-significant first, leaving magnitude padding virtual.
struct TwosBytes<'a> {
    magnitude: std::iter::Rev<std::slice::Iter<'a, u8>>,
    negative: bool,
    carry: bool,
}

impl<'a> TwosBytes<'a> {
    fn new(value: &'a BigInt) -> Self {
        let negative = value[0] != 0;
        Self {
            magnitude: value[1..].iter().rev(),
            negative,
            carry: negative,
        }
    }

    fn next(&mut self) -> u8 {
        let byte = self.magnitude.next().copied().unwrap_or(0);
        if self.negative {
            let (complement, carry) = (!byte).overflowing_add(u8::from(self.carry));
            self.carry = carry;
            complement
        } else {
            byte
        }
    }
}

fn result_charge(
    magnitude_bytes: usize,
    debit: &mut impl FnMut(u64) -> VmResult<()>,
) -> VmResult<()> {
    if magnitude_bytes > MAX_MAGNITUDE_BYTES {
        return Err(MAGNITUDE_LIMIT);
    }
    debit((magnitude_bytes as u64).checked_add(2).ok_or(Stop::Fuel)?)
}

fn finish(
    mut scratch: Vec<u8>,
    negative: bool,
    debit: &mut impl FnMut(u64) -> VmResult<()>,
) -> VmResult<Value> {
    let width = scratch
        .iter()
        .rposition(|&byte| byte != 0)
        .map_or(0, |index| index + 1);
    result_charge(width, debit)?;
    scratch.truncate(width);
    scratch.try_reserve_exact(1).map_err(|_| {
        problem(
            StoreErrorKind::Storage,
            "BigInt bit operation allocation failed",
        )
    })?;
    scratch.push(u8::from(negative && width != 0));
    scratch.reverse();
    Ok(Value::BigInt(BigInt::from_shared(scratch.into())?))
}

// req: BIGINT-OPERATORS-BITWISE-1, BIGINT-OPERATORS-WORK-1
fn bitwise(
    left: &BigInt,
    op: Option<(Binary, &BigInt)>,
    mut debit: impl FnMut(u64) -> VmResult<()>,
) -> VmResult<Value> {
    debit(1)?;
    let width = op.map_or(left.len(), |(_, right)| left.len().max(right.len()));
    let streams = if op.is_some() { 2 } else { 1 };
    debit((width as u64).checked_mul(streams + 3).ok_or(Stop::Fuel)?)?;

    let mut left = TwosBytes::new(left);
    let mut scratch = reserve(width)?;
    match op {
        None => scratch.extend((0..width).map(|_| !left.next())),
        Some((operator, right)) => {
            let apply: fn(u8, u8) -> u8 = match operator {
                Binary::BitAnd => |a: u8, b: u8| a & b,
                Binary::BitOr => |a, b| a | b,
                Binary::BitXor => |a, b| a ^ b,
                _ => return Err(invalid_code("invalid BigInt bitwise operation")),
            };
            let mut right = TwosBytes::new(right);
            scratch.extend((0..width).map(|_| apply(left.next(), right.next())));
        }
    }
    let negative = scratch[width - 1] & 0x80 != 0;
    if negative {
        let mut carry = true;
        for byte in &mut scratch {
            let (magnitude, next_carry) = (!*byte).overflowing_add(u8::from(carry));
            *byte = magnitude;
            carry = next_carry;
        }
    }
    finish(scratch, negative, &mut debit)
}

// req: BIGINT-OPERATORS-SHIFT-1, BIGINT-OPERATORS-WORK-1
fn shift(
    left: &BigInt,
    count: &BigInt,
    left_shift: bool,
    mut debit: impl FnMut(u64) -> VmResult<()>,
) -> VmResult<Value> {
    debit(1)?;
    let negative = left[0] != 0;
    let effective_left = left_shift != (count[0] != 0);
    let magnitude = &left[1..];
    let count = &count[1..];
    if magnitude.is_empty() || count.is_empty() {
        result_charge(magnitude.len(), &mut debit)?;
        return Ok(Value::BigInt(left.clone()));
    }

    let bits = magnitude_bit_length(magnitude)?;
    let distance = if effective_left {
        bounded_count(count, MAX_MAGNITUDE_BITS - bits).ok_or(MAGNITUDE_LIMIT)?
    } else if let Some(distance) = bounded_count(count, bits - 1) {
        distance
    } else {
        // Counts beyond the last magnitude bit all have the same result.
        let saturated: &[u8] = if negative { &[1, 1] } else { &[0] };
        result_charge(saturated.len() - 1, &mut debit)?;
        return Ok(Value::BigInt(BigInt::from_payload(saturated)?));
    };

    let output_bits = if effective_left {
        bits.checked_add(distance)
    } else {
        bits.checked_sub(distance)
            .and_then(|remaining| remaining.checked_add(u64::from(negative)))
    }
    .ok_or(Stop::Fuel)?;
    let width = output_bits.div_ceil(8);
    let work = width
        .checked_mul(2)
        .and_then(|bulk| bulk.checked_add(magnitude.len() as u64))
        .ok_or(Stop::Fuel)?;
    debit(work)?;
    let width = usize::try_from(width).map_err(|_| Stop::Fuel)?;
    let whole = usize::try_from(distance / 8).map_err(|_| Stop::Fuel)?;
    let partial = (distance % 8) as u32;
    let mut scratch = reserve(width)?;
    scratch.resize(width, 0);
    if effective_left {
        shift_left(magnitude, whole, partial, &mut scratch);
    } else {
        shift_right(magnitude, whole, partial, negative, &mut scratch);
    }
    finish(scratch, negative, &mut debit)
}

fn shift_left(magnitude: &[u8], whole: usize, partial: u32, scratch: &mut [u8]) {
    let mut carry = 0u16;
    for (byte, output) in magnitude.iter().rev().zip(&mut scratch[whole..]) {
        let bits = (u16::from(*byte) << partial) | carry;
        *output = bits as u8;
        carry = bits >> 8;
    }
    if carry != 0 {
        scratch[whole + magnitude.len()] = carry as u8;
    }
}

fn shift_right(magnitude: &[u8], whole: usize, partial: u32, negative: bool, scratch: &mut [u8]) {
    let (retained, discarded) = magnitude.split_at(magnitude.len() - whole);
    let mut carry = 0u8;
    for (index, &byte) in retained.iter().enumerate() {
        let shifted = (byte >> partial) | carry;
        let target = retained.len() - 1 - index;
        if let Some(output) = scratch.get_mut(target) {
            *output = shifted;
        } else {
            debug_assert_eq!(shifted, 0);
        }
        carry = if partial == 0 {
            0
        } else {
            byte << (8 - partial)
        };
    }
    if negative && (carry != 0 || discarded.iter().any(|&byte| byte != 0)) {
        for byte in scratch {
            let (incremented, overflow) = byte.overflowing_add(1);
            *byte = incremented;
            if !overflow {
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests;
