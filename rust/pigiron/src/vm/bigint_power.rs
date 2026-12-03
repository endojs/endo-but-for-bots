//! Exact metered exponentiation of canonical BigInt operands.

use crate::{
    compiler::Binary,
    heap::{BigInt, Value},
    store::StoreGroup,
};

use super::{
    bigint::BigIntOperand,
    bigint_bits::{bounded_count, magnitude_bit_length, MAX_MAGNITUDE_BITS},
    invalid_code, Stop, Vm, VmResult,
};

impl<G: StoreGroup> Vm<'_, G> {
    // req: BIGINT-OPERATORS-POWER-1, BIGINT-OPERATORS-WORK-1
    pub(super) fn bigint_power(&mut self, base: &BigInt, exponent: &BigInt) -> VmResult<Value> {
        self.charge(1)?;
        let (sign, exponent) = exponent.split_at(1);
        if sign == [1] {
            return Err(Stop::RANGE_ERROR);
        }
        if exponent.is_empty() {
            return self.power_one();
        }

        match &base[1..] {
            [1] if base[0] == 1 && exponent[exponent.len() - 1] & 1 == 0 => {
                return self.power_one();
            }
            [] | [1] => return self.power_shared(base),
            _ => {}
        }
        if exponent == [1] {
            return self.power_shared(base);
        }

        let base_bits = magnitude_bit_length(&base[1..])?;
        let limit = (MAX_MAGNITUDE_BITS - 1) / (base_bits - 1);
        let exponent =
            bounded_count(exponent, limit).ok_or(Stop::Resource("bigint-magnitude-bytes"))?;
        let trailing_bits = exponent.ilog2();
        self.charge(u64::from(trailing_bits))?;

        let mut accumulator = base.clone();
        for bit in (0..trailing_bits).rev() {
            accumulator = self.power_product(&accumulator, &accumulator)?;
            if exponent & (1 << bit) != 0 {
                accumulator = self.power_product(&accumulator, base)?;
            }
        }
        Ok(Value::BigInt(accumulator))
    }

    fn power_one(&mut self) -> VmResult<Value> {
        self.charge(3)?;
        Ok(Value::BigInt(BigInt::from_payload(&[0, 1])?))
    }

    fn power_shared(&mut self, base: &BigInt) -> VmResult<Value> {
        self.charge_bigint_width(base)?;
        Ok(Value::BigInt(base.clone()))
    }

    fn power_product(&mut self, left: &BigInt, right: &BigInt) -> VmResult<BigInt> {
        let lower_bits = magnitude_bit_length(&left[1..])?
            .checked_add(magnitude_bit_length(&right[1..])?)
            .and_then(|sum| sum.checked_sub(1))
            .ok_or_else(|| invalid_code("BigInt power product width exceeds native bound"))?;
        if lower_bits > MAX_MAGNITUDE_BITS {
            return Err(Stop::Resource("bigint-magnitude-bytes"));
        }

        let result = self.bigint_arithmetic(left, BigIntOperand::Guest(Binary::Multiply, right))?;
        let Value::BigInt(result) = result else {
            return Err(invalid_code("BigInt multiply returned a non-BigInt result"));
        };
        Ok(result)
    }
}

#[cfg(test)]
#[path = "bigint_power/tests.rs"]
mod tests;
