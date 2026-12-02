//! Live array-like visits and strict end mutations.

use std::borrow::Cow;

use super::{
    key_units, native::argument, realm::PropertyKey, Native, ObjectKind, Stop, StoreGroup, Value,
    Vm, VmResult,
};

const MAX_ARRAY_LIKE_LENGTH: u64 = (1 << 53) - 1;

impl<G: StoreGroup> Vm<'_, G> {
    pub(super) fn array_is_array(&mut self, input: &Value) -> VmResult<Value> {
        self.charge(1)?;
        let array = match input {
            Value::Object(id) => self.checked_kind(*id)? == ObjectKind::Array,
            Value::Native(native) => {
                self.check_value_reference(input)?;
                native
                    .intrinsic_identity()
                    .is_some_and(|id| id.name() == "Array.prototype")
            }
            _ => false,
        };
        Ok(Value::Bool(array))
    }

    fn array_method_receiver(&mut self, input: &Value) -> VmResult<(Value, u64)> {
        if matches!(input, Value::Native(Native::ByteOut { .. })) {
            self.check_value_reference(input)?;
        }
        let object = self.box_iteration_receiver(input)?;
        let length = self.iterator_get(&object, &PropertyKey::from("length"))?;
        let number = self.number(&length)?;
        self.charge(1)?;
        let length = if number.is_nan() || number <= 0.0 {
            0
        } else {
            number.min(MAX_ARRAY_LIKE_LENGTH as f64).trunc() as u64
        };
        Ok((object, length))
    }

    fn has_array_method_index(
        &mut self,
        object: &Value,
        index: u64,
        key: &[u16],
    ) -> VmResult<bool> {
        let mut current = Cow::Borrowed(object);
        let mut seen = Vec::new();
        loop {
            // All generated keys are canonical decimal integers within the ToLength domain.
            let (own, terminal) = self
                .heap
                .probe_own_string(&current, key, |_| Some(u32::try_from(index).ok()))?;
            if own.is_some() {
                return Ok(true);
            }
            if terminal {
                return Ok(false);
            }
            let next = self.next_prototype(&current, &mut seen, true)?;
            if next == Value::Null {
                return Ok(false);
            }
            current = Cow::Owned(next);
        }
    }

    pub(super) fn array_for_each(&mut self, receiver: &Value, args: &[Value]) -> VmResult<Value> {
        let (object, length) = self.array_method_receiver(receiver)?;
        let callback = argument(args, 0);
        let this_arg = argument(args, 1);
        self.charge(1)?;
        if !self.is_callable(callback)? {
            return Err(Stop::TYPE_ERROR);
        }
        for index in 0..length {
            self.charge(1)?;
            let key = key_units(&index.to_string());
            if self.has_array_method_index(&object, index, &key)? {
                let value = self.iterator_get(&object, &PropertyKey::String(key))?;
                self.call(
                    this_arg,
                    callback,
                    &[value, Value::Number(index as f64), object.clone()],
                )?;
            }
        }
        Ok(Value::Undefined)
    }

    fn set_array_method_property(
        &mut self,
        object: &Value,
        key: &PropertyKey,
        value: &Value,
    ) -> VmResult<()> {
        self.charge(1)?;
        self.set_binding_property_from(object, object, key, value)
    }

    pub(super) fn array_push(&mut self, receiver: &Value, items: &[Value]) -> VmResult<Value> {
        let (object, length) = self.array_method_receiver(receiver)?;
        self.charge(1)?;
        let end = length
            .checked_add(items.len() as u64)
            .filter(|length| *length <= MAX_ARRAY_LIKE_LENGTH)
            .ok_or(Stop::TYPE_ERROR)?;
        for (index, value) in (length..end).zip(items) {
            self.charge(1)?;
            let key = PropertyKey::String(key_units(&index.to_string()));
            self.set_array_method_property(&object, &key, value)?;
        }
        let result = Value::Number(end as f64);
        self.set_array_method_property(&object, &PropertyKey::from("length"), &result)?;
        Ok(result)
    }

    pub(super) fn array_pop(&mut self, receiver: &Value) -> VmResult<Value> {
        let (object, length) = self.array_method_receiver(receiver)?;
        let length_key = PropertyKey::from("length");
        if length == 0 {
            self.set_array_method_property(&object, &length_key, &Value::Number(0.0))?;
            return Ok(Value::Undefined);
        }
        self.charge(1)?;
        let index = length - 1;
        let key = PropertyKey::String(key_units(&index.to_string()));
        let value = self.iterator_get(&object, &key)?;
        self.charge(1)?;
        let PropertyKey::String(units) = &key else {
            unreachable!("pop generates decimal String keys");
        };
        // Heap Delete checks virtual descriptors without reading backing bytes again.
        if let Value::Object(id) = &object {
            self.delete_property(&object, units)?;
            if self.checked_kind(*id)? == ObjectKind::Array {
                self.charge(1)?;
                self.set_array_length_after_pop(*id, index, units)?;
                return Ok(value);
            }
        } else {
            self.delete_binding_property(&object, &key)?;
        }
        self.set_array_method_property(&object, &length_key, &Value::Number(index as f64))?;
        Ok(value)
    }
}
