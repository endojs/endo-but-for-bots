//! Live array-like traversal and strict end mutations.

use std::borrow::Cow;

use super::{
    key_units,
    native::{argument, integer_or_infinity},
    realm::PropertyKey,
    values::truthy,
    Native, ObjectKind, Stop, StoreGroup, Value, Vm, VmResult,
};

const MAX_ARRAY_LIKE_LENGTH: u64 = (1 << 53) - 1;

#[derive(Clone, Copy)]
pub(super) enum ArrayCallbackMethod {
    Every,
    Filter,
    ForEach,
    Map,
    Some,
}

#[derive(Clone, Copy)]
pub(super) enum ArraySearchMethod {
    Includes,
    IndexOf,
    LastIndexOf,
}

impl<G: StoreGroup> Vm<'_, G> {
    pub(super) fn array_is_array(&mut self, input: &Value) -> VmResult<Value> {
        Ok(Value::Bool(self.is_array(input)?))
    }

    pub(super) fn is_array(&mut self, input: &Value) -> VmResult<bool> {
        self.charge(1)?;
        self.array_brand(input)
    }

    pub(super) fn array_brand(&mut self, input: &Value) -> VmResult<bool> {
        Ok(match input {
            Value::Object(id) => {
                if self.profile.has_proxy()
                    && self.heap.proxy_brand(*id)? == Some(ObjectKind::Proxy)
                {
                    return self.with_proxy_target(*id, Self::array_brand);
                }
                self.checked_kind(*id)? == ObjectKind::Array
            }
            Value::Native(native) => {
                self.check_value_reference(input)?;
                native
                    .intrinsic_identity()
                    .is_some_and(|id| id.name() == "Array.prototype")
            }
            _ => false,
        })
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
        key: &PropertyKey,
    ) -> VmResult<bool> {
        if self.profile.has_proxy() {
            return self.guest_has_property(object, key, true);
        }
        let PropertyKey::String(units) = key else {
            unreachable!("array methods generate decimal String keys");
        };
        let mut current = Cow::Borrowed(object);
        let mut seen = Vec::new();
        loop {
            // All generated keys are canonical decimal integers within the ToLength domain.
            let (own, terminal) = self
                .heap
                .probe_own_string(&current, units, |_| Some(u32::try_from(index).ok()))?;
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

    pub(super) fn array_callback_method(
        &mut self,
        method: ArrayCallbackMethod,
        receiver: &Value,
        args: &[Value],
    ) -> VmResult<Value> {
        use ArrayCallbackMethod as Method;

        let (object, length) = self.array_method_receiver(receiver)?;
        let callback = argument(args, 0);
        let this_arg = argument(args, 1);
        self.charge(1)?;
        if !self.is_callable(callback)? {
            return Err(Stop::TYPE_ERROR);
        }
        let result = match method {
            Method::Map => self.array_species_create(&object, length)?,
            Method::Filter => self.array_species_create(&object, 0)?,
            Method::Every | Method::ForEach | Method::Some => Value::Undefined,
        };
        let mut output_index = 0u64;
        for index in 0..length {
            self.charge(1)?;
            let key = PropertyKey::String(key_units(&index.to_string()));
            if !self.has_array_method_index(&object, index, &key)? {
                continue;
            }
            let value = self.iterator_get(&object, &key)?;
            let callback_args = [value, Value::Number(index as f64), object.clone()];
            let selected = self.call(this_arg, callback, &callback_args)?;
            match method {
                Method::ForEach => {}
                Method::Map => {
                    self.charge(1)?;
                    self.define_own_data_property(&result, &key, &selected)?;
                }
                Method::Every | Method::Some | Method::Filter => {
                    self.charge(1)?;
                    match (method, truthy(&selected)) {
                        (Method::Every, false) => return Ok(Value::Bool(false)),
                        (Method::Some, true) => return Ok(Value::Bool(true)),
                        (Method::Filter, true) => {
                            self.charge(1)?;
                            let key = PropertyKey::String(key_units(&output_index.to_string()));
                            self.define_own_data_property(&result, &key, &callback_args[0])?;
                            output_index += 1;
                        }
                        _ => {}
                    }
                }
            }
        }
        Ok(match method {
            Method::Every => Value::Bool(true),
            Method::Some => Value::Bool(false),
            Method::ForEach | Method::Map | Method::Filter => result,
        })
    }

    // req: ARRRED-ENTRY-1, ARRRED-VISIT-1, ARRRED-ACCUMULATE-1, ARRRED-WORK-1, ARRRED-REPLAY-1
    pub(super) fn array_reduce(
        &mut self,
        receiver: &Value,
        args: &[Value],
        from_right: bool,
    ) -> VmResult<Value> {
        let (object, length) = self.array_method_receiver(receiver)?;
        let callback = argument(args, 0);
        self.charge(1)?;
        if !self.is_callable(callback)? {
            return Err(Stop::TYPE_ERROR);
        }
        let mut accumulator = args
            .get(1)
            .map(|seed| self.copy_library_value(seed))
            .transpose()?;
        for offset in 0..length {
            let index = if from_right {
                length - 1 - offset
            } else {
                offset
            };
            self.charge(1)?;
            let key = PropertyKey::String(key_units(&index.to_string()));
            if !self.has_array_method_index(&object, index, &key)? {
                continue;
            }
            let value = self.iterator_get(&object, &key)?;
            accumulator = Some(match accumulator {
                Some(previous) => self.call(
                    &Value::Undefined,
                    callback,
                    &[previous, value, Value::Number(index as f64), object.clone()],
                )?,
                None => value,
            });
        }
        accumulator.ok_or(Stop::TYPE_ERROR)
    }

    // req: ARRSEARCH-ENTRY-1, ARRSEARCH-START-1, ARRSEARCH-VISIT-1, ARRSEARCH-EQUAL-1, ARRSEARCH-WORK-1, ARRSEARCH-REPLAY-1, ARRSEARCH65-CALL-1, ARRSEARCH65-WORK-1
    pub(super) fn array_search(
        &mut self,
        method: ArraySearchMethod,
        receiver: &Value,
        args: &[Value],
    ) -> VmResult<Value> {
        let includes = matches!(method, ArraySearchMethod::Includes);
        let backward = matches!(method, ArraySearchMethod::LastIndexOf);
        let miss = if includes {
            Value::Bool(false)
        } else {
            Value::Number(-1.0)
        };

        let (object, length) = self.array_method_receiver(receiver)?;
        if length == 0 {
            return Ok(miss);
        }

        let start = if backward && args.get(1).is_none() {
            length - 1
        } else {
            let number = self.number(argument(args, 1))?;
            self.charge(1)?;
            let from = integer_or_infinity(number);
            let relative = if from < 0.0 {
                length as f64 + from
            } else {
                from
            };
            // Bound the start as a Number before converting to a cursor.
            // All in-range indices and lengths are exact as both f64 and u64.
            if backward {
                if relative < 0.0 {
                    return Ok(miss);
                }
                relative.min((length - 1) as f64) as u64
            } else {
                if relative >= length as f64 {
                    return Ok(miss);
                }
                relative.max(0.0) as u64
            }
        };

        let search = argument(args, 0);
        let count = if backward { start + 1 } else { length - start };
        for offset in 0..count {
            let index = if backward {
                start - offset
            } else {
                start + offset
            };
            self.charge(1)?;
            let key = PropertyKey::String(key_units(&index.to_string()));
            if !includes && !self.has_array_method_index(&object, index, &key)? {
                continue;
            }
            let value = self.iterator_get(&object, &key)?;
            self.charge(1)?;
            if self.metered_strict_equal(search, &value)?
                || (includes
                    && matches!((search, &value), (Value::Number(a), Value::Number(b)) if a.is_nan() && b.is_nan()))
            {
                return Ok(if includes {
                    Value::Bool(true)
                } else {
                    Value::Number(index as f64)
                });
            }
        }
        Ok(miss)
    }

    fn array_species_create(&mut self, object: &Value, length: u64) -> VmResult<Value> {
        if self.is_array(object)? {
            let mut constructor = self.iterator_get(object, &PropertyKey::from("constructor"))?;
            self.charge(1)?;
            if self.is_constructor(&constructor)? {
                // GetFunctionRealm can encounter a revoked Proxy. The isolate shares
                // the same intrinsic Array across all compartments.
                self.check_constructor_fallback_realm(&constructor)?;
            }
            if matches!(constructor, Value::Object(_) | Value::Native(_)) {
                constructor = self.iterator_get(&constructor, &self.well_known_key("species")?)?;
                if constructor == Value::Null {
                    constructor = Value::Undefined;
                }
            }
            if constructor != Value::Undefined {
                self.charge(1)?;
                if !self.is_constructor(&constructor)? {
                    return Err(Stop::TYPE_ERROR);
                }
                return self.construct(&constructor, &[Value::Number(length as f64)]);
            }
        }
        self.charge(1)?;
        let length = u32::try_from(length).map_err(|_| Stop::RANGE_ERROR)?;
        Ok(Value::Object(self.heap.allocate_array(length)?))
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
