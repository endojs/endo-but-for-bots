//! Immutable UTF-16 slots for persistent String objects.

use super::{
    array_index, corrupt, is_length, object_key, Heap, Object, ObjectId, OwnProperty, Value,
};
use crate::store::{problem, Change, PointKey, StoreError, StoreErrorKind, StoreGroup};

pub(crate) const MAX_STRING_UNITS: usize = 65_536;
pub(super) const CHUNK_UNITS: u32 = 256;
pub(super) const STRING_DATA_PREFIX: u8 = 16;

impl<G: StoreGroup> Heap<'_, G> {
    pub(crate) fn allocate_string_object(&mut self, units: &[u16]) -> Result<ObjectId, StoreError> {
        if !self.is_bindings_format() || units.len() > MAX_STRING_UNITS {
            return Err(problem(
                StoreErrorKind::Storage,
                "invalid String object allocation",
            ));
        }
        self.allocate_object_with(Object::String(units.len() as u32), |id| {
            units
                .chunks(CHUNK_UNITS as usize)
                .enumerate()
                .map(|(index, units)| {
                    Change::Put(
                        chunk_key(id, index as u32),
                        units.iter().flat_map(|unit| unit.to_be_bytes()).collect(),
                    )
                })
                .collect()
        })
    }

    pub(crate) fn string_object_length(&mut self, id: ObjectId) -> Result<Option<u32>, StoreError> {
        Ok(match self.object(id)? {
            Object::String(length) => Some(length),
            _ => None,
        })
    }

    pub(crate) fn string_object_data(
        &mut self,
        id: ObjectId,
        length: u32,
    ) -> Result<Vec<u16>, StoreError> {
        let mut units = Vec::with_capacity(length as usize);
        for index in 0..length.div_ceil(CHUNK_UNITS) {
            let bytes = self.string_chunk(id, length, index)?;
            units.extend(
                bytes
                    .chunks_exact(2)
                    .map(|word| u16::from_be_bytes([word[0], word[1]])),
            );
        }
        Ok(units)
    }

    pub(super) fn string_exotic_property(
        &mut self,
        id: ObjectId,
        length: u32,
        name: &[u16],
    ) -> Result<Option<OwnProperty>, StoreError> {
        if is_length(name) {
            return Ok(Some(string_length_descriptor(length)));
        }
        let Some(index) = string_index(name, length) else {
            return Ok(None);
        };
        let bytes = self.string_chunk(id, length, index / CHUNK_UNITS)?;
        let offset = (index % CHUNK_UNITS) as usize * 2;
        Ok(Some(string_index_descriptor(u16::from_be_bytes([
            bytes[offset],
            bytes[offset + 1],
        ]))))
    }

    fn string_chunk(
        &mut self,
        id: ObjectId,
        length: u32,
        chunk: u32,
    ) -> Result<Vec<u8>, StoreError> {
        let count = (length - chunk * CHUNK_UNITS).min(CHUNK_UNITS);
        let expected_bytes = count as usize * 2;
        self.group
            .read_bounded(&chunk_key(id, chunk), expected_bytes)?
            .filter(|bytes| bytes.len() == expected_bytes)
            .ok_or_else(|| corrupt("missing or malformed StringData chunk"))
    }
}

pub(crate) fn string_index(name: &[u16], length: u32) -> Option<u32> {
    array_index(name).filter(|index| *index < length)
}

pub(crate) fn string_length_descriptor(length: u32) -> OwnProperty {
    OwnProperty::DataDescriptor {
        value: Value::Number(f64::from(length)),
        writable: false,
        enumerable: false,
        configurable: false,
    }
}

pub(crate) fn string_index_descriptor(unit: u16) -> OwnProperty {
    OwnProperty::DataDescriptor {
        value: Value::String(vec![unit]),
        writable: false,
        enumerable: true,
        configurable: false,
    }
}

fn chunk_key(id: ObjectId, chunk: u32) -> PointKey {
    let mut point = object_key(id, STRING_DATA_PREFIX);
    point.key.extend(chunk.to_be_bytes());
    point
}
