//! Native Boolean and Number constructors and methods.

use super::{
    invalid_code, is_object, truthy, Id, PropertyKey, Stop, StoreGroup, Value, Vm, VmResult,
};
use crate::{heap::BoxedScalarData, realm_manifest::ScalarSlot, vm::native::integer_or_infinity};
use pigiron_number_radix_text::number_radix_text;

const CANONICAL_NAN: u64 = 0x7ff8_0000_0000_0000;

impl<G: StoreGroup> Vm<'_, G> {
    pub(in crate::vm) fn box_scalar(&mut self, primitive: &Value) -> VmResult<Value> {
        self.charge(1)?;
        let object = match primitive {
            Value::Bool(value) => self.heap.allocate_boolean_object(*value)?,
            Value::Number(value) => self.heap.allocate_number_object(*value)?,
            _ => return Err(invalid_code("invalid scalar boxing operand")),
        };
        Ok(Value::Object(object))
    }

    pub(super) fn scalar_constructor_value(&mut self, id: Id, args: &[Value]) -> VmResult<Value> {
        self.charge(1)?;
        Ok(match id.name() {
            "Boolean" => Value::Bool(args.first().is_some_and(truthy)),
            "Number" => Value::Number(match args.first() {
                Some(value) => {
                    let number = if self.profile.has_bigint_objects() {
                        self.explicit_number(value)?
                    } else {
                        self.numeric_number(value, false)?
                    };
                    if number.is_nan() {
                        f64::from_bits(CANONICAL_NAN)
                    } else {
                        number
                    }
                }
                None => 0.0,
            }),
            _ => return Err(invalid_code("invalid scalar constructor")),
        })
    }

    pub(super) fn construct_scalar(
        &mut self,
        id: Id,
        new_target: &Value,
        args: &[Value],
    ) -> VmResult<Value> {
        let id_name = id.name();
        let primitive = self.scalar_constructor_value(id, args)?;
        self.charge(1)?;
        let prototype =
            self.get_binding_property(new_target, &PropertyKey::from("prototype"), true)?;
        let object = self.box_scalar(&primitive)?;
        let default = self.realm_intrinsic(match primitive {
            Value::Bool(_) => "Boolean.prototype",
            _ => "Number.prototype",
        });
        if is_object(&prototype) && prototype != default {
            let Value::Object(id) = object else {
                unreachable!();
            };
            if self.distinct_native_target(&self.realm_intrinsic(id_name), new_target) {
                self.charge(1)?;
            }
            self.write_binding_prototype(id, &prototype)?;
        }
        Ok(object)
    }

    pub(in crate::vm) fn intrinsic_scalar_data(&self, receiver: &Value) -> Option<BoxedScalarData> {
        let Value::Native(native) = receiver else {
            return None;
        };
        let id = native.manifest_id()?;
        self.profile
            .manifest()
            .scalar_slot(id)
            .map(|slot| match slot {
                ScalarSlot::BooleanData(value) => BoxedScalarData::Boolean(value),
                ScalarSlot::NumberData(bits) => BoxedScalarData::Number(f64::from_bits(bits)),
            })
    }

    fn scalar_receiver_data(&mut self, receiver: &Value) -> VmResult<Option<BoxedScalarData>> {
        self.charge(1)?;
        Ok(match receiver {
            Value::Bool(value) => Some(BoxedScalarData::Boolean(*value)),
            Value::Number(value) => Some(BoxedScalarData::Number(*value)),
            Value::Object(id) => self.heap.boxed_scalar_data(*id)?,
            _ => self.intrinsic_scalar_data(receiver),
        })
    }

    pub(super) fn this_boolean_value(&mut self, receiver: &Value) -> VmResult<bool> {
        match self.scalar_receiver_data(receiver)? {
            Some(BoxedScalarData::Boolean(value)) => Ok(value),
            _ => Err(Stop::TYPE_ERROR),
        }
    }

    pub(super) fn this_number_value(&mut self, receiver: &Value) -> VmResult<f64> {
        match self.scalar_receiver_data(receiver)? {
            Some(BoxedScalarData::Number(value)) => Ok(value),
            _ => Err(Stop::TYPE_ERROR),
        }
    }

    pub(super) fn number_predicate(&mut self, id: Id, input: &Value) -> VmResult<Value> {
        self.charge(1)?;
        let Value::Number(number) = input else {
            return Ok(Value::Bool(false));
        };
        Ok(Value::Bool(match id.name() {
            "Number.isFinite" => number.is_finite(),
            "Number.isInteger" => number.is_finite() && number.fract() == 0.0,
            "Number.isNaN" => number.is_nan(),
            "Number.isSafeInteger" => {
                number.abs() <= 9_007_199_254_740_991.0 && number.fract() == 0.0
            }
            _ => return Err(invalid_code("invalid Number predicate")),
        }))
    }

    pub(super) fn number_to_string(&mut self, receiver: &Value, radix: &Value) -> VmResult<Value> {
        let number = self.this_number_value(receiver)?;
        let radix = if *radix == Value::Undefined {
            10
        } else {
            self.charge(1)?;
            let integer = integer_or_infinity(self.number(radix)?);
            if !(2.0..=36.0).contains(&integer) {
                return Err(Stop::RANGE_ERROR);
            }
            integer as u8
        };
        let bits = if number.is_nan() {
            CANONICAL_NAN
        } else {
            number.to_bits()
        };
        self.charge(radix_work(number, radix))?;
        let text = number_radix_text(bits, radix)
            .ok_or_else(|| invalid_code("invalid Number formatter operands"))?;
        self.charge_units(text.len())?;
        Ok(Value::from(text.as_str()))
    }
}

fn radix_work(number: f64, radix: u8) -> u64 {
    if radix == 10 || !number.is_finite() || number == 0.0 {
        return 1;
    }
    let bits = number.abs().to_bits();
    let biased_exponent = (bits >> 52) as i32;
    let exponent = if biased_exponent == 0 {
        63 - bits.leading_zeros() as i32 - 1074
    } else {
        biased_exponent - 1023
    };
    1 + u64::from(56 + exponent.unsigned_abs()).div_ceil(64)
}
