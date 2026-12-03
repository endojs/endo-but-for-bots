//! Runtime operations for the bounded BigInt primitive.

use pigiron_bigint_arithmetic::{
    self as arithmetic, ArithmeticError, BinaryOp, Outcome, Request, Shape,
};
use pigiron_bigint_representation::{self as representation, Payload};

use crate::{
    compiler::{bigint_literal::MAX_BIGINT_PAYLOAD, Binary},
    heap::{BigInt, Value, BIGINT_TAG},
    store::{problem, PointKey, PrecopyPoint, PrecopyRead, StoreError, StoreErrorKind, StoreGroup},
};

use super::{invalid_code, Cell, Stop, Vm, VmResult, MAX_STRING_UNITS};

const SCRATCH_WORDS: u64 = 65_537;
static UNIT_WORDS: [u32; 1] = [1];

pub(super) enum Numeric {
    Number(f64),
    BigInt(BigInt),
}

pub(super) enum BigIntOperand<'a> {
    Negate,
    Guest(Binary, &'a BigInt),
    Unit { increment: bool },
}

fn leaf_binary_op(operator: Binary) -> VmResult<BinaryOp> {
    Ok(match operator {
        Binary::Add => BinaryOp::Add,
        Binary::Subtract => BinaryOp::Subtract,
        Binary::Multiply => BinaryOp::Multiply,
        Binary::Divide | Binary::Remainder => BinaryOp::DivRem,
        _ => return Err(invalid_code("invalid BigInt arithmetic operator")),
    })
}

fn payload_view(value: &BigInt) -> VmResult<Payload<'_>> {
    representation::view_payload(value)
        .map_err(|_| invalid_code("noncanonical BigInt arithmetic operand"))
}

fn arithmetic_buffer<T: Copy>(len: u64, fill: T) -> VmResult<Vec<T>> {
    let len = usize::try_from(len)
        .map_err(|_| invalid_code("prepaid BigInt arithmetic length exceeds native index"))?;
    let mut buffer = Vec::new();
    buffer.try_reserve_exact(len).map_err(|_| {
        problem(
            StoreErrorKind::Storage,
            "BigInt arithmetic allocation failed",
        )
    })?;
    buffer.resize(len, fill);
    Ok(buffer)
}

fn import_payload(payload: &Payload<'_>, words: &mut [u32]) -> VmResult<()> {
    payload
        .import_window(0, words)
        .map_err(|_| invalid_code("invalid prepaid BigInt import window"))
}

impl<G: StoreGroup> Vm<'_, G> {
    pub(super) fn numeric_value(&mut self, value: &Value) -> VmResult<Numeric> {
        let primitive = self.primitive(value, false)?;
        match primitive.as_ref() {
            Value::BigInt(integer) => Ok(Numeric::BigInt(integer.clone())),
            value => self.number(value).map(Numeric::Number),
        }
    }

    // req: BIGINT-OPS-EXACT-1, BIGINT-OPS-WORK-1
    pub(super) fn bigint_arithmetic(
        &mut self,
        left: &BigInt,
        operand: BigIntOperand<'_>,
    ) -> VmResult<Value> {
        let left = payload_view(left)?;
        let (operator, right, unit) = match operand {
            BigIntOperand::Negate => (None, None, false),
            BigIntOperand::Guest(operator, right) => {
                (Some(operator), Some(payload_view(right)?), false)
            }
            BigIntOperand::Unit { increment } => {
                let operator = if increment {
                    Binary::Add
                } else {
                    Binary::Subtract
                };
                (Some(operator), None, true)
            }
        };
        let left_words = left.limb_count();
        let right_import_words = right.as_ref().map_or(0, Payload::limb_count);
        let right_negative = right.as_ref().is_some_and(Payload::is_negative);
        let shape = match operator {
            None => Shape::Negate { limbs: left_words },
            Some(operator) => Shape::Binary {
                op: leaf_binary_op(operator)?,
                left: left_words,
                right: if unit { 1 } else { right_import_words },
                same_sign: left.is_negative() == right_negative,
            },
        };

        // Preflight makes only scalar checks. Replay its dispatch and bulk
        // debits separately against the delivery before touching any limbs.
        let opening = self.fuel.remaining;
        let mut projected = opening;
        let plan = arithmetic::preflight(shape, SCRATCH_WORDS, &mut projected);
        self.charge(1)?; // BigInt arithmetic dispatch
        let scratch_words = match plan {
            Ok(words) => words,
            Err(ArithmeticError::DivisionByZero) => return Err(Stop::RANGE_ERROR),
            Err(ArithmeticError::Workspace) => {
                return Err(Stop::Resource("bigint-arithmetic-workspace"))
            }
            Err(ArithmeticError::Fuel) => return Err(Stop::Fuel),
        };
        self.charge(self.fuel.remaining - projected)?; // BigInt arithmetic bulk

        let import_words = left_words
            .checked_add(right_import_words)
            .ok_or(Stop::Fuel)?;
        self.charge(import_words.checked_mul(4).ok_or(Stop::Fuel)?)?; // BigInt arithmetic import

        let mut imported = arithmetic_buffer(import_words, 0u32)?;
        let left_len = usize::try_from(left_words)
            .map_err(|_| invalid_code("prepaid BigInt operand exceeds native index"))?;
        let (left_storage, right_storage) = imported.split_at_mut(left_len);
        import_payload(&left, left_storage)?;
        if let Some(right) = right {
            import_payload(&right, right_storage)?;
        }
        let left = arithmetic::view(left.is_negative(), left_storage)
            .ok_or_else(|| invalid_code("noncanonical prepaid BigInt operand"))?;
        let request = match operator {
            None => Request::Negate(left),
            Some(operator) => {
                let right_words = if unit { &UNIT_WORDS[..] } else { right_storage };
                let right = arithmetic::view(right_negative, right_words)
                    .ok_or_else(|| invalid_code("noncanonical prepaid BigInt operand"))?;
                Request::Binary {
                    op: leaf_binary_op(operator)?,
                    left,
                    right,
                }
            }
        };
        if arithmetic::workspace_limbs(&request).ok() != Some(scratch_words) {
            return Err(invalid_code(
                "BigInt execution layout disagrees with preflight",
            ));
        }
        let mut scratch = arithmetic_buffer(scratch_words, 0u32)?;
        let mut reserved = opening - projected;
        let outcome = arithmetic::execute(request, &mut scratch, &mut reserved)
            .map_err(|_| invalid_code("BigInt execution disagrees with preflight"))?;
        if reserved != 0 {
            return Err(invalid_code(
                "BigInt execution spent a different bulk debit",
            ));
        }
        let selected = match (operator, outcome) {
            (Some(Binary::Divide), Outcome::DivRem { quotient, .. }) => quotient,
            (Some(Binary::Remainder), Outcome::DivRem { remainder, .. }) => remainder,
            (
                None | Some(Binary::Add | Binary::Subtract | Binary::Multiply),
                Outcome::Integer(result),
            ) => result,
            _ => {
                return Err(invalid_code(
                    "BigInt execution returned a different outcome",
                ))
            }
        };

        let canonical = representation::view_limbs(selected.is_negative(), selected.limbs())
            .map_err(|_| invalid_code("noncanonical BigInt arithmetic result"))?;
        let payload_len = canonical.payload_len();
        if payload_len > MAX_BIGINT_PAYLOAD as u64 {
            return Err(Stop::Resource("bigint-magnitude-bytes")); // BigInt arithmetic result limit
        }
        self.charge(payload_len.checked_add(1).ok_or(Stop::Fuel)?)?; // BigInt arithmetic result
        let mut payload = arithmetic_buffer(payload_len, 0u8)?;
        canonical
            .export_window(0, &mut payload)
            .map_err(|_| invalid_code("invalid prepaid BigInt export window"))?;
        Ok(Value::BigInt(BigInt::from_shared(payload.into())?))
    }

    pub(super) fn read_bigint_value_point(
        &mut self,
        key: &PointKey,
        max: usize,
        offset: usize,
    ) -> VmResult<Option<Vec<u8>>> {
        self.read_bigint_record(key, max, |body| {
            let width = body.len().saturating_sub(offset);
            bigint_value_width(body, offset, width)
        })
    }

    pub(super) fn read_bigint_record(
        &mut self,
        key: &PointKey,
        max: usize,
        bigint_width: impl Fn(&mut dyn PrecopyPoint) -> Result<usize, StoreError>,
    ) -> VmResult<Option<Vec<u8>>> {
        if !self.profile.supports_bigint_primitive() {
            return Ok(self.heap.group().read_bounded(key, max)?);
        }
        let fuel = &mut self.fuel;
        match self
            .heap
            .group()
            .read_bounded_with_probe(key, max, &mut |body| {
                let width = bigint_width(body)?;
                Ok(width == 0
                    || Self::debit(fuel, body.len() as u64).is_ok()
                        && Self::debit(fuel, width as u64).is_ok())
            })? {
            PrecopyRead::Missing => Ok(None),
            PrecopyRead::Refused => Err(Stop::Fuel),
            PrecopyRead::Present(bytes) => Ok(Some(bytes)),
        }
    }

    pub(super) fn meter_bigint_tombstone<'v>(
        &mut self,
        key: &PointKey,
        values: impl IntoIterator<Item = &'v Value>,
    ) -> VmResult<()> {
        if values
            .into_iter()
            .any(|value| matches!(value, Value::BigInt(_)))
        {
            self.charge(key.key.len() as u64)?;
        }
        Ok(())
    }

    pub(super) fn meter_bigint_iterator_write(
        &mut self,
        key: &PointKey,
        iterator: &super::iterators::IteratorRecord,
        framing: usize,
    ) -> VmResult<()> {
        let values = [&iterator.iterator, &iterator.next];
        let bigint = values
            .iter()
            .map(|value| match value {
                Value::BigInt(payload) => 1 + payload.len(),
                _ => 0,
            })
            .sum::<usize>();
        if bigint != 0 {
            let body = framing
                + values
                    .into_iter()
                    .map(crate::heap::encoded_value_width)
                    .sum::<usize>();
            // Charge retention, encoding and the complete staged point.
            self.charge((2 * bigint + key.key.len() + body) as u64)?;
        }
        Ok(())
    }

    pub(super) fn meter_bigint_point_write(
        &mut self,
        key: &PointKey,
        value: &Value,
        framing: usize,
    ) -> VmResult<()> {
        if let Value::BigInt(payload) = value {
            let width = 1 + payload.len();
            self.charge((key.key.len() + framing + 2 * width) as u64)?;
        }
        Ok(())
    }

    pub(super) fn meter_cell_write(&mut self, key: &PointKey, cell: &Cell) -> VmResult<()> {
        if let Some(Value::BigInt(payload)) = &cell.value {
            let width = 1 + payload.len();
            self.charge((key.key.len() + 1 + 2 * width) as u64)?;
        }
        Ok(())
    }

    pub(super) fn meter_retained_value(&mut self, value: &Value) -> VmResult<()> {
        if let Value::BigInt(payload) = value {
            self.charge_bigint_width(payload)?;
        }
        Ok(())
    }

    pub(super) fn charge_bigint_width(&mut self, payload: &[u8]) -> VmResult<()> {
        self.charge((1 + payload.len()) as u64)
    }

    pub(super) fn charge_bigint_equality(&mut self, left: &Value, right: &Value) -> VmResult<()> {
        if let (Value::BigInt(left), Value::BigInt(right)) = (left, right) {
            self.charge((2 + left.len() + right.len()) as u64)?;
        }
        Ok(())
    }

    /// ToNumeric needs to distinguish both numeric types after ordinary
    /// primitive conversion. A missing Number denotes a BigInt.
    pub(super) fn numeric(&mut self, value: &Value, metered: bool) -> VmResult<Option<f64>> {
        if metered {
            self.charge(1)?;
        }
        let primitive = self.primitive(value, false)?;
        match primitive.as_ref() {
            Value::BigInt(_) => Ok(None),
            value => self.number(value).map(Some),
        }
    }

    pub(super) fn numeric_number(&mut self, value: &Value, metered: bool) -> VmResult<f64> {
        self.numeric(value, metered)?.ok_or(Stop::UNSUPPORTED)
    }

    pub(super) fn numeric_pair(
        &mut self,
        left: &Value,
        right: &Value,
        metered: bool,
        unsigned_shift: bool,
    ) -> VmResult<(f64, f64)> {
        let left = self.numeric(left, metered)?;
        let right = self.numeric(right, metered)?;
        match (left, right) {
            (Some(left), Some(right)) => Ok((left, right)),
            (None, None) if !unsigned_shift => Err(Stop::UNSUPPORTED),
            _ => Err(Stop::TYPE_ERROR),
        }
    }

    pub(super) fn bigint_decimal(&mut self, bytes: &[u8]) -> VmResult<Vec<u16>> {
        self.bigint_decimal_with_limit(bytes, false)
    }

    pub(super) fn json_bigint_decimal(&mut self, bytes: &[u8]) -> VmResult<Vec<u16>> {
        self.bigint_decimal_with_limit(bytes, true)
    }

    fn bigint_decimal_with_limit(&mut self, bytes: &[u8], json: bool) -> VmResult<Vec<u16>> {
        let payload = pigiron_bigint_representation::view_payload(bytes)
            .map_err(|_| invalid_code("noncanonical BigInt decimal operand"))?;
        let limbs = payload.limb_count();
        if limbs == 0 {
            if json {
                self.json_usage.reserve_bytes(3)?;
            }
            self.charge(2)?;
            return Ok(vec![u16::from(b'0')]);
        }
        let magnitude_bytes = 4 * limbs as usize;
        if json {
            self.json_usage.reserve_bytes(magnitude_bytes)?;
        }
        self.charge(limbs * 4)?;
        let mut magnitude = vec![0u32; limbs as usize];
        payload
            .import_window(0, &mut magnitude)
            .map_err(|_| invalid_code("invalid BigInt magnitude window"))?;
        let mut chunks = Vec::new();
        while !magnitude.is_empty() {
            self.charge(limbs)?;
            let mut carry = 0u64;
            for word in magnitude.iter_mut().rev() {
                let dividend = (carry << 32) | u64::from(*word);
                *word = (dividend / 1_000_000_000) as u32;
                carry = dividend % 1_000_000_000;
            }
            if json {
                if chunks.len() == MAX_STRING_UNITS.div_ceil(9) {
                    return Err(Stop::Resource("string-code-units"));
                }
                self.json_usage.reserve_bytes(4)?;
            }
            self.charge(4)?;
            chunks.push(carry as u32);
            if magnitude.last() == Some(&0) {
                magnitude.pop();
            }
            if chunks.len() > MAX_STRING_UNITS.div_ceil(9) {
                return Err(Stop::Resource("string-code-units"));
            }
        }
        let top = chunks.pop().expect("nonzero magnitude");
        let leading_digits = 1 + top.ilog10() as usize;
        let width = usize::from(payload.is_negative()) + leading_digits + 9 * chunks.len();
        if width > MAX_STRING_UNITS {
            return Err(Stop::Resource("string-code-units"));
        }
        if json {
            self.json_usage.reserve_bytes(1 + 2 * width)?;
        }
        self.charge((2 * width) as u64)?;
        let mut result = Vec::with_capacity(width);
        if payload.is_negative() {
            result.push(u16::from(b'-'));
        }
        append_decimal_digits(&mut result, top, leading_digits);
        let chunk_bytes = 4 * (1 + chunks.len());
        for chunk in chunks.into_iter().rev() {
            append_decimal_digits(&mut result, chunk, 9);
        }
        if json {
            self.json_usage.release_bytes(magnitude_bytes + chunk_bytes);
        }
        Ok(result)
    }
}

pub(super) fn bigint_iterator_width(
    point: &mut dyn PrecopyPoint,
    prefix: usize,
) -> Result<usize, StoreError> {
    let total = point.len().saturating_sub(prefix);
    if total < 4 {
        return Ok(0);
    }
    let mut length = [0; 4];
    for (index, digit) in length.iter_mut().enumerate() {
        *digit = point
            .byte(prefix + index)?
            .ok_or_else(|| problem(StoreErrorKind::Corrupt, "point lost its delegate length"))?;
    }
    let first = u32::from_be_bytes(length) as usize;
    if !crate::heap::continuation::valid_delegate_lengths(total, first) {
        return Ok(0);
    }
    let iterator = bigint_value_width(point, prefix + 4, first)?;
    let next = bigint_value_width(point, prefix + 4 + first, total - 4 - first)?;
    Ok(iterator + next)
}

fn bigint_value_width(
    point: &mut dyn PrecopyPoint,
    offset: usize,
    width: usize,
) -> Result<usize, StoreError> {
    Ok(if width != 0 && point.byte(offset)? == Some(BIGINT_TAG) {
        width
    } else {
        0
    })
}

fn append_decimal_digits(output: &mut Vec<u16>, mut number: u32, count: usize) {
    let start = output.len();
    output.resize(start + count, u16::from(b'0'));
    for digit in output[start..].iter_mut().rev() {
        *digit += (number % 10) as u16;
        number /= 10;
    }
}
