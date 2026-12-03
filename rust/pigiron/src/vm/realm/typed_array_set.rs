//! Live and paged Uint8Array set through the locked TypedArray method.

use super::{key_units, ObjectKind, PropertyKey, Stop, StoreGroup, Value, Vm, VmResult};
use crate::vm::native::{argument, byte, integer_or_infinity};

const MAX_ARRAY_LIKE_LENGTH: f64 = 9_007_199_254_740_991.0;

impl<G: StoreGroup> Vm<'_, G> {
    pub(super) fn typed_array_set(&mut self, receiver: &Value, args: &[Value]) -> VmResult<Value> {
        let Value::Object(target) = receiver else {
            return Err(Stop::TYPE_ERROR);
        };
        if self.checked_kind(*target)? != ObjectKind::Uint8Array {
            return Err(Stop::TYPE_ERROR);
        }

        let offset = self.number(argument(args, 1))?;
        self.charge(1)?;
        let offset = integer_or_infinity(offset);
        if offset < 0.0 {
            return Err(Stop::RANGE_ERROR);
        }

        let target = self.heap.uint8_view(*target)?;
        let input = argument(args, 0);
        if let Value::Object(id) = input {
            if let Some(source) = self.heap.uint8_view_if_branded(*id)? {
                let (offset, _) = fitting_range(target.length, offset, f64::from(source.length))?;
                self.charge_units(source.length as usize)?;
                self.heap.copy_uint8_range(target, offset, source)?;
                return Ok(Value::Undefined);
            }
        }

        let source = if matches!(input, Value::BigInt(_)) && !self.profile.has_bigint_objects() {
            // BigInt's wrapper is unobservable here: the locked graph supplies
            // no length and the operation never exposes its internal data slot.
            self.charge(1)?;
            Value::Object(self.heap.allocate(ObjectKind::Ordinary)?)
        } else {
            self.box_iteration_receiver(input)?
        };
        let length = self.iterator_get(&source, &PropertyKey::from("length"))?;
        let length = self.number(&length)?;
        self.charge(1)?;
        let length = integer_or_infinity(length).clamp(0.0, MAX_ARRAY_LIKE_LENGTH);
        let (offset, length) = fitting_range(target.length, offset, length)?;
        for index in 0..length {
            self.charge(1)?;
            let key = PropertyKey::String(key_units(&index.to_string()));
            let value = self.iterator_get(&source, &key)?;
            let byte = byte(self.number(&value)?);
            self.heap
                .set_uint8_view_byte(target, offset + index, byte)?;
        }
        Ok(Value::Undefined)
    }
}

fn fitting_range(target_length: u32, offset: f64, source_length: f64) -> VmResult<(u32, u32)> {
    if source_length > f64::from(target_length) - offset {
        return Err(Stop::RANGE_ERROR);
    }
    Ok((offset as u32, source_length as u32))
}
