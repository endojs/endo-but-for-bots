//! Guest coercion and dispatch for the BigInt constructor and methods.

use super::{
    native::{argument, integer_or_infinity},
    Stop, StoreGroup, Value, Vm, VmResult,
};
use crate::heap::BigInt;

impl<G: StoreGroup> Vm<'_, G> {
    // req: BIGINT-OBJECT-CALL-1, BIGINT-OBJECT-STATIC-1
    fn coerce_primitive_to_bigint(&mut self, primitive: &Value) -> VmResult<BigInt> {
        match primitive {
            Value::BigInt(integer) => Ok(integer.clone()),
            Value::Bool(boolean) => {
                let payload: &[u8] = if *boolean { &[0, 1] } else { &[0] };
                self.charge(1 + payload.len() as u64)?;
                Ok(BigInt::from_payload(payload)?)
            }
            Value::String(text) => self.parse_bigint_string(text),
            _ => Err(Stop::TYPE_ERROR),
        }
    }

    pub(super) fn bigint_call(&mut self, value: &Value) -> VmResult<Value> {
        let primitive = self.primitive(value, false)?;
        let integer = match primitive.as_ref() {
            Value::Number(number) => self.number_to_bigint(*number)?,
            other => self.coerce_primitive_to_bigint(other)?,
        };
        Ok(Value::BigInt(integer))
    }

    // req: BIGINT-OBJECT-STATIC-1
    pub(super) fn bigint_width_call(&mut self, args: &[Value], signed: bool) -> VmResult<Value> {
        let bits = self.coerce_index(argument(args, 0))? as u64;
        let primitive = self.primitive(argument(args, 1), false)?;
        let integer = self.coerce_primitive_to_bigint(&primitive)?;
        self.bigint_resize(&integer, bits, signed)
            .map(Value::BigInt)
    }

    pub(super) fn explicit_number(&mut self, value: &Value) -> VmResult<f64> {
        let primitive = self.primitive(value, false)?;
        match primitive.as_ref() {
            Value::BigInt(integer) => self.bigint_to_number(integer),
            other => self.number(other),
        }
    }

    pub(super) fn bigint_text_call(&mut self, receiver: &Value, radix: &Value) -> VmResult<Value> {
        let integer = self.this_bigint_value(receiver)?;
        let base = if matches!(radix, Value::Undefined) {
            10
        } else {
            self.charge(1)?;
            let base = integer_or_infinity(self.number(radix)?);
            if !(2.0..=36.0).contains(&base) {
                return Err(Stop::RANGE_ERROR);
            }
            base as u8
        };
        self.bigint_radix(&integer, base).map(Value::String)
    }
}
