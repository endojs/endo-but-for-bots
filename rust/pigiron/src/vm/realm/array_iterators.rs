//! Native Array Iterator execution and the shared Iterator prototype setters.

use super::{is_object, Native, ObjectKind, PropertyKey, Stop, StoreGroup, Value, Vm, VmResult};
use crate::{
    heap::{ArrayIterationKind, ArrayIteratorCursor, MAX_ITERATION_LENGTH},
    vm::{invalid_code, iterators::is_guest_throw},
};

impl<G: StoreGroup> Vm<'_, G> {
    pub(super) fn create_array_iterator(
        &mut self,
        receiver: &Value,
        kind: ArrayIterationKind,
    ) -> VmResult<Value> {
        self.charge(1)?;
        let receiver = self.box_iteration_receiver(receiver)?;
        self.charge(1)?;
        Ok(Value::Object(
            self.heap.allocate_array_iterator(kind, receiver)?,
        ))
    }

    pub(super) fn array_iterator_next(&mut self, receiver: &Value) -> VmResult<Value> {
        self.charge(1)?;
        let Value::Object(id) = receiver else {
            return Err(Stop::TYPE_ERROR);
        };
        let kind = self
            .heap
            .array_iterator_kind(*id)?
            .ok_or(Stop::TYPE_ERROR)?;
        if self.active_array_iterators.contains(id) {
            return Err(Stop::TYPE_ERROR);
        }
        let Some(mut cursor) = self.heap.array_iterator_cursor(*id)? else {
            return self.iterator_result(Value::Undefined, true);
        };

        self.active_array_iterators.push(*id);
        let step = self.array_iterator_step(&cursor, kind);
        self.active_array_iterators.pop();

        match step {
            Ok(Some(value)) => {
                cursor.index += 1;
                self.heap.write_array_iterator_cursor(*id, Some(&cursor))?;
                self.iterator_result(value, false)
            }
            Ok(None) => {
                self.heap.write_array_iterator_cursor(*id, None)?;
                self.iterator_result(Value::Undefined, true)
            }
            Err(stop) => {
                if is_guest_throw(&stop) {
                    self.heap.write_array_iterator_cursor(*id, None)?;
                }
                Err(stop)
            }
        }
    }

    fn array_iterator_step(
        &mut self,
        cursor: &ArrayIteratorCursor,
        kind: ArrayIterationKind,
    ) -> VmResult<Option<Value>> {
        let typed_length = match cursor.receiver {
            Value::Object(id) if self.checked_kind(id)? == ObjectKind::Uint8Array => {
                self.charge(1)?;
                Some(self.heap.uint8_length(id)?)
            }
            Value::Native(Native::ByteOut { identity, tag }) => {
                self.endowment_home(identity, tag)?;
                None
            }
            _ => None,
        };
        let length = if let Some(length) = typed_length {
            u64::from(length)
        } else {
            let length = self.iterator_get(&cursor.receiver, &PropertyKey::from("length"))?;
            let length = self.number(&length)?;
            if length.is_nan() {
                0
            } else {
                length.trunc().clamp(0.0, MAX_ITERATION_LENGTH as f64) as u64
            }
        };
        if cursor.index >= length {
            return Ok(None);
        }

        let key = Value::Number(cursor.index as f64);
        if matches!(kind, ArrayIterationKind::Key) {
            return Ok(Some(key));
        }
        let value = self.iterator_get(
            &cursor.receiver,
            &PropertyKey::from(cursor.index.to_string().as_str()),
        )?;
        if matches!(kind, ArrayIterationKind::Value) {
            return Ok(Some(value));
        }
        Ok(Some(self.iterator_pair(&key, &value)?))
    }

    pub(super) fn set_iterator_prototype_property(
        &mut self,
        receiver: &Value,
        key: &PropertyKey,
        value: &Value,
    ) -> VmResult<Value> {
        if !is_object(receiver) || *receiver == self.realm_intrinsic("Iterator.prototype") {
            return Err(Stop::TYPE_ERROR);
        }
        self.charge(1)?;
        if self.binding_own_property(receiver, key)?.is_some() {
            self.set_binding_property(receiver, key, value)?;
        } else {
            let Value::Object(id) = receiver else {
                return Err(Stop::TYPE_ERROR);
            };
            if !self.heap.is_extensible(*id)? {
                return Err(Stop::TYPE_ERROR);
            }
            let accepted = match key {
                PropertyKey::String(name) => self
                    .heap
                    .define_data_property(*id, name, value, true, true, true)?,
                _ => {
                    self.validate_dynamic_key(key)?;
                    self.heap.define_symbol_data_property(
                        *id,
                        key.symbol_key().unwrap(),
                        value,
                        true,
                        true,
                        true,
                    )?
                }
            };
            if !accepted {
                return Err(invalid_code(
                    "could not create Iterator prototype setter property",
                ));
            }
        }
        Ok(Value::Undefined)
    }
}
