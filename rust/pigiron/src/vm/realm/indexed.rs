//! Array and integer-indexed exotic definitions.

use std::cmp::Reverse;

use crate::heap::{array_index, OwnKey};
use crate::vm::native::byte;

use super::*;

#[derive(Default)]
pub(super) struct IndexedDescriptor<'v> {
    pub(super) value: Option<&'v Value>,
    pub(super) writable: Option<bool>,
    pub(super) enumerable: Option<bool>,
    pub(super) configurable: Option<bool>,
    pub(super) accessor: bool,
}

impl<G: StoreGroup> Vm<'_, G> {
    pub(super) fn define_indexed_property(
        &mut self,
        input: &Value,
        key: &PropertyKey,
        desc: IndexedDescriptor<'_>,
    ) -> VmResult<bool> {
        match self.try_define_indexed_property(input, key, desc, Self::number, |_| Ok(()))? {
            None => Ok(false),
            Some(true) => Ok(true),
            Some(false) => Err(Stop::TYPE_ERROR),
        }
    }

    pub(super) fn try_define_indexed_property(
        &mut self,
        input: &Value,
        key: &PropertyKey,
        desc: IndexedDescriptor<'_>,
        number: impl FnMut(&mut Self, &Value) -> VmResult<f64>,
        prepare_byte_write: impl FnOnce(&mut Self) -> VmResult<()>,
    ) -> VmResult<Option<bool>> {
        let (Value::Object(object), PropertyKey::String(key)) = (input, key) else {
            return Ok(None);
        };
        match self.checked_kind(*object)? {
            ObjectKind::Array if is_key(key, "length") => self
                .try_define_array_length(*object, desc, number)
                .map(Some),
            ObjectKind::Uint8Array => {
                let Some(index) = index_key_for_profile(key, self.profile) else {
                    return Ok(None);
                };
                self.try_define_uint8_index(*object, index, desc, number, prepare_byte_write)
                    .map(Some)
            }
            _ => Ok(None),
        }
    }

    pub(super) fn set_uint8_element(
        &mut self,
        object: ObjectId,
        index: Option<u32>,
        value: &Value,
    ) -> VmResult<()> {
        let byte = byte(self.number(value)?);
        if let Some(index) = index {
            self.heap.uint8_set(object, index, byte)?;
        }
        Ok(())
    }

    pub(super) fn define_uint8_index(
        &mut self,
        object: ObjectId,
        index: Option<u32>,
        desc: IndexedDescriptor<'_>,
    ) -> VmResult<()> {
        if self.try_define_uint8_index(object, index, desc, Self::number, |_| Ok(()))? {
            Ok(())
        } else {
            Err(Stop::TYPE_ERROR)
        }
    }

    fn try_define_uint8_index(
        &mut self,
        object: ObjectId,
        index: Option<u32>,
        desc: IndexedDescriptor<'_>,
        mut number: impl FnMut(&mut Self, &Value) -> VmResult<f64>,
        prepare_byte_write: impl FnOnce(&mut Self) -> VmResult<()>,
    ) -> VmResult<bool> {
        let Some(index) = index else {
            return Ok(false);
        };
        if index >= self.heap.uint8_length(object)?
            || desc.accessor
            || desc.configurable == Some(false)
            || desc.enumerable == Some(false)
            || desc.writable == Some(false)
        {
            return Ok(false);
        }
        if let Some(value) = desc.value {
            let byte = byte(number(self, value)?);
            prepare_byte_write(self)?;
            self.heap.uint8_set(object, index, byte)?;
        }
        Ok(true)
    }

    pub(in crate::vm) fn set_array_length_after_pop(
        &mut self,
        object: ObjectId,
        index: u64,
        key: &[u16],
    ) -> VmResult<()> {
        let Some(OwnProperty::DataDescriptor {
            value: Value::Number(old),
            writable,
            ..
        }) = self.heap.own_property(object, &key_units("length"))?
        else {
            return Err(invalid_code("missing Array length descriptor"));
        };
        if !writable {
            return Err(Stop::TYPE_ERROR);
        }

        let old = old as u32;
        if u64::from(old) == index + 1 {
            // DeletePropertyOrThrow already succeeded for exactly this key.
            // The length and own absence prove no other index can be trimmed.
            if self
                .heap
                .own_string_enumerable(&Value::Object(object), key, |_| None)?
                .is_some()
            {
                return Err(invalid_code("popped Array index remains present"));
            }
            self.heap
                .write_array_length(object, old, index as u32, true)?;
            return Ok(());
        }

        self.define_array_length(
            object,
            IndexedDescriptor {
                value: Some(&Value::Number(index as f64)),
                ..Default::default()
            },
        )
    }

    pub(super) fn define_array_length(
        &mut self,
        object: ObjectId,
        desc: IndexedDescriptor<'_>,
    ) -> VmResult<()> {
        if self.try_define_array_length(object, desc, Self::number)? {
            Ok(())
        } else {
            Err(Stop::TYPE_ERROR)
        }
    }

    fn try_define_array_length(
        &mut self,
        object: ObjectId,
        desc: IndexedDescriptor<'_>,
        mut number: impl FnMut(&mut Self, &Value) -> VmResult<f64>,
    ) -> VmResult<bool> {
        let requested = if let Some(value) = desc.value {
            let uint32_input = number(self, value)?;
            let length = if uint32_input.is_finite() {
                uint32_input.trunc().rem_euclid(4_294_967_296.0) as u32
            } else {
                0
            };
            if f64::from(length) != number(self, value)? {
                return Err(Stop::RANGE_ERROR);
            }
            Some(length)
        } else {
            None
        };
        let Some(OwnProperty::DataDescriptor {
            value: Value::Number(old),
            writable: old_writable,
            ..
        }) = self.heap.own_property(object, &key_units("length"))?
        else {
            return Err(invalid_code("missing Array length descriptor"));
        };
        let old = old as u32;
        let requested = requested.unwrap_or(old);
        let writable = desc.writable.unwrap_or(old_writable);
        if desc.accessor
            || desc.configurable == Some(true)
            || desc.enumerable == Some(true)
            || !old_writable && (writable || requested != old)
        {
            return Ok(false);
        }

        let mut length = requested;
        if requested < old {
            let mut indices = self
                .binding_own_keys(object)?
                .into_iter()
                .filter_map(|key| match key {
                    OwnKey::String(key) => array_index(&key)
                        .filter(|index| *index >= requested)
                        .map(|index| (index, key)),
                    OwnKey::Symbol(_) | OwnKey::DynamicSymbol(_) => None,
                })
                .collect::<Vec<_>>();
            indices.sort_unstable_by_key(|(index, _)| Reverse(*index));
            for (index, key) in indices {
                self.charge(1)?;
                if !self.heap.delete_property(object, &key)? {
                    length = index + 1;
                    break;
                }
            }
        }
        if old_writable {
            self.heap
                .write_array_length(object, old, length, writable)?;
        }
        Ok(length == requested)
    }
}
