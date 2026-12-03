use crate::store::{problem, Change, PointKey, StoreError, StoreErrorKind, StoreGroup};

use super::{
    corrupt, decode_value_for_profile, encode_value, object_change, object_key, u64_record,
};
use super::{promise::MAX_VALUE_BYTES, value::encode_map_key};
use super::{Heap, Object, ObjectId, Value};

impl<G: StoreGroup> Heap<'_, G> {
    pub fn map_get(&mut self, id: ObjectId, key: &Value) -> Result<Value, StoreError> {
        self.check_value_profile(key)?;
        if self.is_indexed_map_format() {
            return self.indexed_map_get(id, key);
        }
        let (size, next_ordinal) = self.map_metadata(id)?;
        let record = self.read_map_entry(map_entry(id, key))?;
        if let Some(record) = record {
            let (_, value) = entry_parts(&record, size, next_ordinal)?;
            decode_value_for_profile(value, self.script_profile())
        } else {
            Ok(Value::Undefined)
        }
    }

    pub fn map_has(&mut self, id: ObjectId, key: &Value) -> Result<bool, StoreError> {
        self.check_value_profile(key)?;
        if self.is_indexed_map_format() {
            return self.indexed_map_has(id, key);
        }
        let (size, next_ordinal) = self.map_metadata(id)?;
        if let Some(record) = self.read_map_entry(map_entry(id, key))? {
            entry_parts(&record, size, next_ordinal)?;
            Ok(true)
        } else {
            Ok(false)
        }
    }

    pub fn map_size(&mut self, id: ObjectId) -> Result<u64, StoreError> {
        if self.is_indexed_map_format() {
            return self.indexed_map_size(id);
        }
        self.map_metadata(id).map(|(size, _)| size)
    }

    pub fn map_set(&mut self, id: ObjectId, key: &Value, value: &Value) -> Result<(), StoreError> {
        self.check_value_profile(key)?;
        self.check_value_profile(value)?;
        if self.is_indexed_map_format() {
            return self.indexed_map_set(id, key, value);
        }
        let (size, next_ordinal) = self.map_metadata(id)?;
        let entry = map_entry(id, key);
        if let Some(old) = self.read_map_entry(entry.clone())? {
            let (ordinal, _) = entry_parts(&old, size, next_ordinal)?;
            return self.stage(&[Change::Put(entry, entry_record(ordinal, value))]);
        }
        let next = next_ordinal
            .checked_add(1)
            .ok_or_else(|| problem(StoreErrorKind::Storage, "Map positions exhausted"))?;
        let order = map_position(id, next_ordinal);
        let key_record = entry.key[9..].to_vec();
        self.stage(&[
            Change::Put(entry, entry_record(next_ordinal, value)),
            Change::Put(order, key_record),
            object_change(
                id,
                Object::Map {
                    size: size + 1,
                    next_ordinal: next,
                },
            ),
        ])
    }

    pub fn map_delete(&mut self, id: ObjectId, key: &Value) -> Result<bool, StoreError> {
        self.check_value_profile(key)?;
        if self.is_indexed_map_format() {
            return self.indexed_map_delete(id, key);
        }
        let (size, next_ordinal) = self.map_metadata(id)?;
        let entry = map_entry(id, key);
        let Some(record) = self.read_map_entry(entry.clone())? else {
            return Ok(false);
        };
        let (ordinal, _) = entry_parts(&record, size, next_ordinal)?;
        self.stage(&[
            Change::Delete(entry),
            Change::Delete(map_position(id, ordinal)),
            object_change(
                id,
                Object::Map {
                    size: size - 1,
                    next_ordinal,
                },
            ),
        ])?;
        Ok(true)
    }

    fn read_map_entry(&mut self, entry: PointKey) -> Result<Option<Vec<u8>>, StoreError> {
        if self.is_bindings_format() {
            self.group.read_bounded(&entry, 8 + MAX_VALUE_BYTES)
        } else {
            self.read(entry)
        }
    }

    fn map_metadata(&mut self, id: ObjectId) -> Result<(u64, u64), StoreError> {
        match self.object(id)? {
            Object::Map { size, next_ordinal } => Ok((size, next_ordinal)),
            _ => Err(problem(StoreErrorKind::Storage, "receiver is not a Map")),
        }
    }
}

fn map_entry(id: ObjectId, key: &Value) -> PointKey {
    let mut point = object_key(id, 3);
    point.key.extend(encode_map_key(key));
    point
}

fn map_position(id: ObjectId, ordinal: u64) -> PointKey {
    let mut point = object_key(id, 4);
    point.key.extend(ordinal.to_be_bytes());
    point
}

pub(super) fn entry_record(ordinal: u64, value: &Value) -> Vec<u8> {
    let mut record = ordinal.to_be_bytes().to_vec();
    record.extend(encode_value(value));
    record
}

fn entry_parts(record: &[u8], size: u64, next_ordinal: u64) -> Result<(u64, &[u8]), StoreError> {
    if record.len() < 9 {
        return Err(corrupt("truncated Map entry"));
    }
    let ordinal = u64_record(&record[..8])?;
    if size == 0 || ordinal >= next_ordinal {
        return Err(corrupt("invalid Map entry position"));
    }
    Ok((ordinal, &record[8..]))
}
