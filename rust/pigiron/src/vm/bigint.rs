//! Runtime operations for the bounded BigInt primitive.

use crate::{
    heap::{Value, BIGINT_TAG},
    store::{PointKey, PrecopyRead, StoreGroup},
};

use super::{invalid_code, Cell, Stop, Vm, VmResult, MAX_STRING_UNITS};

impl<G: StoreGroup> Vm<'_, G> {
    pub(super) fn read_bigint_value_point(
        &mut self,
        key: &PointKey,
        max: usize,
        offset: usize,
    ) -> VmResult<Option<Vec<u8>>> {
        self.read_bigint_record(key, max, |body| {
            body.get(offset..).map_or(0, bigint_value_width)
        })
    }

    pub(super) fn read_bigint_record(
        &mut self,
        key: &PointKey,
        max: usize,
        bigint_width: impl Fn(&[u8]) -> usize,
    ) -> VmResult<Option<Vec<u8>>> {
        if !self.profile.supports_bigint_primitive() {
            return Ok(self.heap.group().read_bounded(key, max)?);
        }
        let fuel = &mut self.fuel;
        match self.heap.group().read_bounded_with(key, max, &mut |body| {
            let width = bigint_width(body);
            width == 0
                || Self::debit(fuel, body.len() as u64).is_ok()
                    && Self::debit(fuel, width as u64).is_ok()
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
        let payload = pigiron_bigint_representation::view_payload(bytes)
            .map_err(|_| invalid_code("noncanonical BigInt decimal operand"))?;
        let limbs = payload.limb_count();
        if limbs == 0 {
            self.charge(2)?;
            return Ok(vec![u16::from(b'0')]);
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
        self.charge((2 * width) as u64)?;
        let mut result = Vec::with_capacity(width);
        if payload.is_negative() {
            result.push(u16::from(b'-'));
        }
        append_decimal_digits(&mut result, top, leading_digits);
        for chunk in chunks.into_iter().rev() {
            append_decimal_digits(&mut result, chunk, 9);
        }
        Ok(result)
    }
}

pub(super) fn bigint_iterator_width(record: &[u8], prefix: usize) -> usize {
    record
        .get(prefix..)
        .and_then(|bytes| crate::heap::continuation::generator_delegate_payload(bytes).ok())
        .map_or(0, |(iterator, next)| {
            bigint_value_width(iterator) + bigint_value_width(next)
        })
}

pub(super) fn bigint_value_width(record: &[u8]) -> usize {
    if record.first() == Some(&BIGINT_TAG) {
        record.len()
    } else {
        0
    }
}

fn append_decimal_digits(output: &mut Vec<u16>, mut number: u32, count: usize) {
    let start = output.len();
    output.resize(start + count, u16::from(b'0'));
    for digit in output[start..].iter_mut().rev() {
        *digit += (number % 10) as u16;
        number /= 10;
    }
}
