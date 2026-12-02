use crate::{
    heap::{Native, ObjectKind, Value},
    store::{Output, StoreGroup},
};

use super::{
    global_identity_key, immutable_global, key_units, read_point, values::number_string, Stop, Vm,
    VmResult,
};

const MAX_VIEW_BYTES: u32 = 65_536;
const MAX_OUTPUT_BYTES: u32 = 65_536;
const MAX_OUTPUT_RECORDS: u32 = 1_024;
const MAX_INITIALIZER_STRING_UNITS: usize = 1 << 20;

fn is_key(key: &[u16], name: &str) -> bool {
    name.encode_utf16().eq(key.iter().copied())
}

fn index_key(key: &[u16]) -> Option<Option<u32>> {
    let text = String::from_utf16(key).ok()?;
    if text == "-0" {
        return Some(None);
    }
    let number = match text.as_str() {
        "NaN" => f64::NAN,
        "Infinity" => f64::INFINITY,
        "-Infinity" => f64::NEG_INFINITY,
        _ => text.parse::<f64>().ok()?,
    };
    if number_string(number) != text {
        return None;
    }
    Some(
        (number >= 0.0 && number <= f64::from(u32::MAX) && number.fract() == 0.0)
            .then_some(number as u32),
    )
}

fn argument(args: &[Value], index: usize) -> &Value {
    args.get(index).unwrap_or(&Value::Undefined)
}

fn integer_or_infinity(number: f64) -> f64 {
    if number.is_nan() {
        0.0
    } else {
        number.trunc()
    }
}

fn relative_index(number: f64, length: u32) -> u32 {
    let number = integer_or_infinity(number);
    let length = f64::from(length);
    if number < 0.0 {
        (length + number).max(0.0) as u32
    } else {
        number.min(length) as u32
    }
}

fn byte(number: f64) -> u8 {
    if number.is_finite() {
        number.trunc().rem_euclid(256.0) as u8
    } else {
        0
    }
}

impl<G: StoreGroup> Vm<'_, G> {
    pub(super) fn get_property(&mut self, receiver: &Value, key: &[u16]) -> VmResult<Value> {
        let Value::Object(id) = receiver else {
            return Ok(match receiver {
                Value::Undefined | Value::Null => return Err(Stop::TYPE_ERROR),
                Value::String(units) if is_key(key, "length") => Value::Number(units.len() as f64),
                Value::Native(_) if is_key(key, "toString") => {
                    Value::Native(Native::ObjectToString)
                }
                Value::Native(_) if is_key(key, "valueOf") => Value::Native(Native::ObjectValueOf),
                Value::String(units) => index_key(key)
                    .flatten()
                    .and_then(|index| units.get(index as usize))
                    .map_or(Value::Undefined, |unit| Value::String(vec![*unit])),
                _ => Value::Undefined,
            });
        };
        let kind = self.heap.kind(*id)?;
        if kind == ObjectKind::Uint8Array {
            if let Some(index) = index_key(key) {
                let Some(index) = index else {
                    return Ok(Value::Undefined);
                };
                return Ok(self
                    .heap
                    .uint8_get(*id, index)?
                    .map_or(Value::Undefined, |byte| Value::Number(f64::from(byte))));
            }
        }
        if self.heap.has_property(*id, key)? {
            return Ok(self.heap.get_property(*id, key)?);
        }
        match kind {
            _ if is_key(key, "toString") => Ok(Value::Native(Native::ObjectToString)),
            _ if is_key(key, "valueOf") => Ok(Value::Native(Native::ObjectValueOf)),
            ObjectKind::Map if is_key(key, "size") => {
                Ok(Value::Number(self.heap.map_size(*id)? as f64))
            }
            ObjectKind::Map if is_key(key, "get") => Ok(Value::Native(Native::MapGet)),
            ObjectKind::Map if is_key(key, "has") => Ok(Value::Native(Native::MapHas)),
            ObjectKind::Map if is_key(key, "set") => Ok(Value::Native(Native::MapSet)),
            ObjectKind::Map if is_key(key, "delete") => Ok(Value::Native(Native::MapDelete)),
            ObjectKind::Uint8Array if is_key(key, "subarray") => {
                Ok(Value::Native(Native::Uint8ArraySubarray))
            }
            ObjectKind::Uint8Array => {
                let view = self.heap.uint8_view(*id)?;
                Ok(if is_key(key, "length") || is_key(key, "byteLength") {
                    Value::Number(f64::from(view.length))
                } else if is_key(key, "byteOffset") {
                    Value::Number(f64::from(view.offset))
                } else if is_key(key, "buffer") {
                    Value::Object(view.buffer)
                } else {
                    Value::Undefined
                })
            }
            ObjectKind::ArrayBuffer if is_key(key, "byteLength") => {
                Ok(Value::Number(f64::from(self.heap.buffer_length(*id)?)))
            }
            _ => Ok(Value::Undefined),
        }
    }

    pub(super) fn set_property(
        &mut self,
        receiver: &Value,
        key: &[u16],
        value: &Value,
    ) -> VmResult<()> {
        let Value::Object(id) = receiver else {
            return Err(Stop::TYPE_ERROR);
        };
        if immutable_global(key)
            && read_point(self.heap.group(), global_identity_key(*id))?.is_some()
        {
            return Err(Stop::TYPE_ERROR);
        }
        match self.heap.kind(*id)? {
            ObjectKind::Map if is_key(key, "size") => Err(Stop::TYPE_ERROR),
            ObjectKind::Uint8Array => {
                if let Some(index) = index_key(key) {
                    let byte = byte(self.number(value)?);
                    if let Some(index) = index {
                        self.heap.uint8_set(*id, index, byte)?;
                    }
                    return Ok(());
                }
                if ["length", "byteLength", "byteOffset", "buffer"]
                    .iter()
                    .any(|name| is_key(key, name))
                {
                    return Err(Stop::TYPE_ERROR);
                }
                Ok(self.heap.set_property(*id, key, value)?)
            }
            ObjectKind::Array if is_key(key, "length") => {
                let length = self.number(value)?;
                if length < 0.0 || length > f64::from(u32::MAX) || length.fract() != 0.0 {
                    return Err(Stop::RANGE_ERROR);
                }
                let old = self.heap.get_property(*id, key)?;
                if matches!(old, Value::Number(old) if old > length) {
                    return Err(Stop::UNSUPPORTED);
                }
                Ok(self.heap.set_property(*id, key, &Value::Number(length))?)
            }
            _ => Ok(self.heap.set_property(*id, key, value)?),
        }
    }

    pub(super) fn call(
        &mut self,
        receiver: &Value,
        callee: &Value,
        args: &[Value],
    ) -> VmResult<Value> {
        if let Value::Object(id) = callee {
            if self.heap.kind(*id)? == ObjectKind::Function {
                return self.call_function(*id, receiver, args);
            }
        }
        let Value::Native(native) = callee else {
            return Err(Stop::TYPE_ERROR);
        };
        self.charge(1)?;
        match native {
            Native::ObjectToString => self.object_to_string(receiver),
            Native::ObjectValueOf => match receiver {
                Value::Object(_) | Value::Native(_) => Ok(receiver.clone()),
                Value::Null | Value::Undefined => Err(Stop::TYPE_ERROR),
                _ => Err(Stop::UNSUPPORTED),
            },
            Native::Map | Native::Uint8Array => Err(Stop::TYPE_ERROR),
            Native::MapGet | Native::MapHas | Native::MapSet | Native::MapDelete => {
                let Value::Object(id) = receiver else {
                    return Err(Stop::TYPE_ERROR);
                };
                if self.heap.kind(*id)? != ObjectKind::Map {
                    return Err(Stop::TYPE_ERROR);
                }
                let key = argument(args, 0);
                if let Value::String(units) = key {
                    self.charge_units(units.len())?;
                }
                match native {
                    Native::MapGet => Ok(self.heap.map_get(*id, key)?),
                    Native::MapHas => Ok(Value::Bool(self.heap.map_has(*id, key)?)),
                    Native::MapSet => {
                        self.heap.map_set(*id, key, argument(args, 1))?;
                        Ok(receiver.clone())
                    }
                    Native::MapDelete => Ok(Value::Bool(self.heap.map_delete(*id, key)?)),
                    _ => unreachable!(),
                }
            }
            Native::Uint8ArraySubarray => {
                let Value::Object(id) = receiver else {
                    return Err(Stop::TYPE_ERROR);
                };
                if self.heap.kind(*id)? != ObjectKind::Uint8Array {
                    return Err(Stop::TYPE_ERROR);
                }
                let length = self.heap.uint8_length(*id)?;
                let start = relative_index(self.number(argument(args, 0))?, length);
                let end = match argument(args, 1) {
                    Value::Undefined => length,
                    value => relative_index(self.number(value)?, length),
                }
                .max(start);
                Ok(Value::Object(self.heap.uint8_subarray(*id, start, end)?))
            }
            Native::ByteOut { tag, .. } => {
                let [Value::Object(id)] = args else {
                    return Err(Stop::TYPE_ERROR);
                };
                if self.heap.kind(*id)? != ObjectKind::Uint8Array {
                    return Err(Stop::TYPE_ERROR);
                }
                let length = self.heap.uint8_length(*id)?;
                let Some(total_bytes) = self.output_bytes.checked_add(length) else {
                    return Err(Stop::Resource("output-bytes"));
                };
                if total_bytes > MAX_OUTPUT_BYTES {
                    return Err(Stop::Resource("output-bytes"));
                }
                if self.output_records == MAX_OUTPUT_RECORDS {
                    return Err(Stop::Resource("output-records"));
                }
                self.charge_units(length as usize)?;
                let payload = self.heap.uint8_bytes(*id)?;
                self.heap
                    .group()
                    .stage(&[], &[Output { tag: *tag, payload }])?;
                self.output_bytes = total_bytes;
                self.output_records += 1;
                Ok(Value::Undefined)
            }
        }
    }

    fn object_to_string(&mut self, receiver: &Value) -> VmResult<Value> {
        let text = match receiver {
            Value::Undefined => "[object Undefined]",
            Value::Null => "[object Null]",
            Value::Bool(_) => "[object Boolean]",
            Value::Number(_) => "[object Number]",
            Value::String(_) => "[object String]",
            Value::Native(_) => return Err(Stop::UNSUPPORTED),
            Value::Object(id) => match self.heap.kind(*id)? {
                ObjectKind::Ordinary => "[object Object]",
                ObjectKind::Map => "[object Map]",
                ObjectKind::ArrayBuffer => "[object ArrayBuffer]",
                ObjectKind::Array | ObjectKind::Uint8Array | ObjectKind::Function => {
                    return Err(Stop::UNSUPPORTED)
                }
            },
        };
        Ok(Value::from(text))
    }

    pub(super) fn construct(&mut self, callee: &Value, args: &[Value]) -> VmResult<Value> {
        let Value::Native(native) = callee else {
            return Err(Stop::TYPE_ERROR);
        };
        self.charge(1)?;
        match native {
            Native::Map => {
                let map = self.heap.allocate(ObjectKind::Map)?;
                match argument(args, 0) {
                    Value::Undefined | Value::Null => {}
                    Value::Object(array) if self.heap.kind(*array)? == ObjectKind::Array => {
                        let Value::Number(length) =
                            self.heap.get_property(*array, &key_units("length"))?
                        else {
                            return Err(super::invalid_code("invalid array length"));
                        };
                        for index in 0..length as u32 {
                            self.charge(1)?;
                            let entry = self.get_property(
                                &Value::Object(*array),
                                &key_units(&index.to_string()),
                            )?;
                            if !matches!(entry, Value::Object(_) | Value::Native(_)) {
                                return Err(Stop::TYPE_ERROR);
                            }
                            let key = self.get_property(&entry, &key_units("0"))?;
                            let value = self.get_property(&entry, &key_units("1"))?;
                            if let Value::String(units) = &key {
                                self.charge_units(units.len())?;
                            }
                            self.heap.map_set(map, &key, &value)?;
                        }
                    }
                    _ => return Err(Stop::TYPE_ERROR),
                }
                Ok(Value::Object(map))
            }
            Native::Uint8Array => self.construct_bytes(argument(args, 0)),
            _ => Err(Stop::TYPE_ERROR),
        }
    }

    fn construct_bytes(&mut self, argument: &Value) -> VmResult<Value> {
        if let Value::Object(source) = argument {
            let length = match self.heap.kind(*source)? {
                ObjectKind::Uint8Array => {
                    let length = self.heap.uint8_length(*source)?;
                    self.charge_byte_allocation(length)?;
                    let bytes = self.heap.uint8_bytes(*source)?;
                    let id = self.heap.allocate_uint8_bytes(&bytes)?;
                    return Ok(Value::Object(id));
                }
                ObjectKind::Array => {
                    let Value::Number(length) =
                        self.heap.get_property(*source, &key_units("length"))?
                    else {
                        return Err(super::invalid_code("invalid array length"));
                    };
                    length as u32
                }
                _ => return Err(Stop::UNSUPPORTED),
            };
            self.charge_byte_allocation(length)?;
            self.charge(u64::from(length))?;
            let mut values = Vec::with_capacity(length as usize);
            let mut string_units = 0;
            for index in 0..length {
                let key = key_units(&index.to_string());
                let value = self.get_property(argument, &key)?;
                if let Value::String(units) = &value {
                    string_units += units.len();
                    if string_units > MAX_INITIALIZER_STRING_UNITS {
                        return Err(Stop::Resource("initializer-string-code-units"));
                    }
                }
                values.push(value);
            }
            let bytes: Vec<_> = values
                .iter()
                .map(|value| self.number(value).map(byte))
                .collect::<VmResult<_>>()?;
            let id = self.heap.allocate_uint8_bytes(&bytes)?;
            return Ok(Value::Object(id));
        }
        let length = integer_or_infinity(self.number(argument)?);
        // ECMAScript ToIndex rejects values outside its integer index domain.
        if !(0.0..=9_007_199_254_740_991.0).contains(&length) {
            return Err(Stop::RANGE_ERROR);
        }
        if length > f64::from(MAX_VIEW_BYTES) {
            return Err(Stop::Resource("view-bytes"));
        }
        let length = length as u32;
        self.charge_byte_allocation(length)?;
        Ok(Value::Object(self.heap.allocate_uint8_array(length)?))
    }

    fn charge_byte_allocation(&mut self, length: u32) -> VmResult<()> {
        if length > MAX_VIEW_BYTES {
            return Err(Stop::Resource("view-bytes"));
        }
        self.charge_units(length as usize)
    }
}
