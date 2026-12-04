//! Internal UTF-16 slots for persistent String Iterator objects.

use super::{
    corrupt, object_key, string_object::CHUNK_UNITS, u32_record, Heap, Object, ObjectId,
    MAX_STRING_UNITS,
};
use crate::store::{Change, PointKey, StoreError, StoreGroup};

pub(super) const CURSOR_PREFIX: u8 = 0x14;
pub(super) const SOURCE_PREFIX: u8 = 0x15;
pub(super) const MAX_CURSOR_BYTES: usize = 9;
pub(super) const OBJECT_TAG: u8 = 0x0c;

pub(super) struct Cursor {
    pub(super) length: u32,
    pub(super) offset: u32,
}

impl Cursor {
    fn encode(&self) -> Vec<u8> {
        let mut record = Vec::with_capacity(MAX_CURSOR_BYTES);
        record.push(1);
        record.extend(self.length.to_be_bytes());
        record.extend(self.offset.to_be_bytes());
        record
    }

    pub(super) fn decode(record: &[u8]) -> Result<Option<Self>, StoreError> {
        match record {
            [0] => Ok(None),
            [1, rest @ ..] if rest.len() == 8 => {
                let length = u32_record(&rest[..4])?;
                let offset = u32_record(&rest[4..])?;
                if offset > length || length as usize > MAX_STRING_UNITS {
                    return Err(corrupt("invalid String Iterator cursor range"));
                }
                Ok(Some(Self { length, offset }))
            }
            _ => Err(corrupt("invalid String Iterator cursor")),
        }
    }

    pub(super) fn first_chunk(&self) -> u32 {
        if self.offset == self.length {
            self.length.div_ceil(CHUNK_UNITS)
        } else {
            self.offset.saturating_sub(1) / CHUNK_UNITS
        }
    }
}

impl<G: StoreGroup> Heap<'_, G> {
    pub(crate) fn allocate_string_iterator(
        &mut self,
        source: &[u16],
    ) -> Result<ObjectId, StoreError> {
        if !self.script_profile().has_string_iterators() || source.len() > MAX_STRING_UNITS {
            return Err(corrupt("invalid String Iterator allocation"));
        }
        let cursor = Cursor {
            length: source.len() as u32,
            offset: 0,
        };
        self.allocate_object_with(Object::StringIterator, |id| {
            let mut changes = vec![Change::Put(object_key(id, CURSOR_PREFIX), cursor.encode())];
            changes.extend(source.chunks(CHUNK_UNITS as usize).enumerate().map(
                |(index, chunk)| {
                    Change::Put(
                        chunk_key(id, index as u32),
                        chunk.iter().flat_map(|unit| unit.to_be_bytes()).collect(),
                    )
                },
            ));
            changes
        })
    }

    /// Advance an iterator whose brand has already been checked.
    pub(crate) fn string_iterator_next(
        &mut self,
        id: ObjectId,
    ) -> Result<Option<Vec<u16>>, StoreError> {
        let key = object_key(id, CURSOR_PREFIX);
        let record = self
            .group
            .read_bounded(&key, MAX_CURSOR_BYTES)?
            .ok_or_else(|| corrupt("missing String Iterator cursor"))?;
        let Some(mut cursor) = Cursor::decode(&record)? else {
            return Ok(None);
        };
        if cursor.offset == cursor.length {
            self.stage(&[Change::Put(key, vec![0])])?;
            return Ok(None);
        }

        let first_chunk = cursor.first_chunk();
        let chunk_index = cursor.offset / CHUNK_UNITS;
        let chunk = self.string_iterator_chunk(id, cursor.length, chunk_index)?;
        let current = unit(&chunk, cursor.offset);
        // A trailing unit only requires lookbehind, while a leading unit can
        // only require lookahead. Neither branch can read a third chunk.
        if is_trailing(current) && cursor.offset > 0 {
            let previous_offset = cursor.offset - 1;
            let previous = if first_chunk == chunk_index {
                unit(&chunk, previous_offset)
            } else {
                let previous_chunk = self.string_iterator_chunk(id, cursor.length, first_chunk)?;
                unit(&previous_chunk, previous_offset)
            };
            if is_leading(previous) {
                return Err(corrupt("String Iterator cursor splits a surrogate pair"));
            }
        }

        let mut value = vec![current];
        cursor.offset += 1;
        if is_leading(current) && cursor.offset < cursor.length {
            let following = if cursor.offset / CHUNK_UNITS == chunk_index {
                unit(&chunk, cursor.offset)
            } else {
                let next_chunk = self.string_iterator_chunk(id, cursor.length, chunk_index + 1)?;
                unit(&next_chunk, cursor.offset)
            };
            if is_trailing(following) {
                value.push(following);
                cursor.offset += 1;
            }
        }

        let mut changes = vec![Change::Put(key, cursor.encode())];
        changes.extend(
            (first_chunk..cursor.first_chunk()).map(|chunk| Change::Delete(chunk_key(id, chunk))),
        );
        self.stage(&changes)?;
        Ok(Some(value))
    }

    fn string_iterator_chunk(
        &mut self,
        id: ObjectId,
        length: u32,
        chunk: u32,
    ) -> Result<Vec<u8>, StoreError> {
        let units = (length - chunk * CHUNK_UNITS).min(CHUNK_UNITS);
        let expected_bytes = units as usize * 2;
        self.group
            .read_bounded(&chunk_key(id, chunk), expected_bytes)?
            .filter(|bytes| bytes.len() == expected_bytes)
            .ok_or_else(|| corrupt("missing or malformed String Iterator source chunk"))
    }
}

pub(super) fn chunk_key(id: ObjectId, chunk: u32) -> PointKey {
    let mut key = object_key(id, SOURCE_PREFIX);
    key.key.extend(chunk.to_be_bytes());
    key
}

pub(super) fn unit(chunk: &[u8], offset: u32) -> u16 {
    let index = (offset % CHUNK_UNITS) as usize * 2;
    u16::from_be_bytes([chunk[index], chunk[index + 1]])
}

pub(super) fn is_leading(unit: u16) -> bool {
    (0xd800..=0xdbff).contains(&unit)
}

pub(super) fn is_trailing(unit: u16) -> bool {
    (0xdc00..=0xdfff).contains(&unit)
}

#[cfg(feature = "checkpoint-transfer")]
pub(crate) fn validate_transfer_point(
    key: &PointKey,
    record: &[u8],
    profile: crate::compiler::ScriptProfile,
) -> Result<(), StoreError> {
    use crate::store::Space;

    if key.space != Space::Heap {
        return Ok(());
    }
    match key.key.as_slice() {
        [1, id @ ..] if id.len() == 8 && record.first() == Some(&OBJECT_TAG) => {
            if !profile.has_string_iterators() || record != [OBJECT_TAG] {
                return Err(corrupt("invalid String Iterator metadata in transfer"));
            }
            ObjectId::read(id)?;
        }
        [CURSOR_PREFIX, id @ ..] => {
            if !profile.has_string_iterators() {
                return Err(corrupt(
                    "String Iterator cursor requires checkpoint format 9",
                ));
            }
            ObjectId::read(id)?;
            Cursor::decode(record)?;
        }
        [SOURCE_PREFIX, rest @ ..] => {
            if !profile.has_string_iterators() {
                return Err(corrupt(
                    "String Iterator source requires checkpoint format 9",
                ));
            }
            let [id @ .., a, b, c, d] = rest else {
                return Err(corrupt("invalid String Iterator source key"));
            };
            ObjectId::read(id)?;
            let index = u32::from_be_bytes([*a, *b, *c, *d]);
            if index as usize >= MAX_STRING_UNITS / CHUNK_UNITS as usize
                || record.is_empty()
                || record.len() > CHUNK_UNITS as usize * 2
                || !record.len().is_multiple_of(2)
            {
                return Err(corrupt("invalid String Iterator source chunk in transfer"));
            }
        }
        _ => {}
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        heap::ObjectKind,
        store::{MemoryStore, Store, StoreErrorKind},
    };

    fn crossing_source() -> Vec<u16> {
        let mut source = vec![0x61; 255];
        source.extend([0xd83d, 0xde00, 0xdc00]);
        source
    }

    #[test]
    fn exact_records_and_rollback_at_chunk_crossing() {
        let store = MemoryStore::new();
        let mut group = store.begin(None).unwrap();
        group.enable_string_iterators_format().unwrap();
        group.begin_delivery().unwrap();
        let mut heap = Heap::new(&mut group);
        let source = crossing_source();
        let id = heap.allocate_string_iterator(&source).unwrap();
        assert_eq!(heap.kind(id).unwrap(), ObjectKind::StringIterator);
        let raw_key = |key: &[u8]| PointKey {
            space: crate::store::Space::Heap,
            key: key.to_vec(),
        };
        let cursor_key = raw_key(&[0x14, 0, 0, 0, 0, 0, 0, 0, 1]);
        let first = raw_key(&[0x15, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0]);
        let last = raw_key(&[0x15, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 1]);
        let expected_first: Vec<_> = source[..256]
            .iter()
            .flat_map(|unit| unit.to_be_bytes())
            .collect();
        assert_eq!(
            group
                .read(&[
                    object_key(id, 1),
                    cursor_key.clone(),
                    first.clone(),
                    last.clone()
                ])
                .unwrap(),
            [
                Some(vec![0x0c]),
                Some(vec![1, 0, 0, 1, 2, 0, 0, 0, 0]),
                Some(expected_first.clone()),
                Some(vec![0xde, 0x00, 0xdc, 0x00]),
            ],
        );

        let mut heap = Heap::new(&mut group);
        for _ in 0..255 {
            assert_eq!(heap.string_iterator_next(id).unwrap(), Some(vec![0x61]));
        }
        group.finish_delivery().unwrap();
        group.begin_delivery().unwrap();
        let mut heap = Heap::new(&mut group);
        assert_eq!(
            heap.string_iterator_next(id).unwrap(),
            Some(vec![0xd83d, 0xde00])
        );
        assert_eq!(
            group.read(&[first.clone(), cursor_key.clone()]).unwrap(),
            [None, Some(vec![1, 0, 0, 1, 2, 0, 0, 1, 1]),]
        );
        group.discard_delivery().unwrap();
        group.begin_delivery().unwrap();
        assert_eq!(
            group.read(std::slice::from_ref(&first)).unwrap(),
            [Some(expected_first)]
        );
        let mut heap = Heap::new(&mut group);
        assert_eq!(
            heap.string_iterator_next(id).unwrap(),
            Some(vec![0xd83d, 0xde00])
        );
        assert_eq!(heap.string_iterator_next(id).unwrap(), Some(vec![0xdc00]));
        assert_eq!(
            group.read(&[first, last, cursor_key.clone()]).unwrap(),
            [None, None, Some(vec![1, 0, 0, 1, 2, 0, 0, 1, 2]),]
        );
        let mut heap = Heap::new(&mut group);
        assert_eq!(heap.string_iterator_next(id).unwrap(), None);
        assert_eq!(heap.string_iterator_next(id).unwrap(), None);
        assert_eq!(group.read(&[cursor_key]).unwrap(), [Some(vec![0])]);
    }

    #[test]
    fn maximum_source_uses_only_bounded_point_reads() {
        use super::super::test_trace::Traced;

        let store = MemoryStore::new();
        let mut group = store.begin(None).unwrap();
        group.enable_string_iterators_format().unwrap();
        group.begin_delivery().unwrap();
        let mut source = vec![0x61; 65_536];
        source[255..257].copy_from_slice(&[0xd83d, 0xde00]);
        // An isolated trailing surrogate at a later boundary needs lookbehind.
        source[512] = 0xdc00;
        let id = Heap::new(&mut group)
            .allocate_string_iterator(&source)
            .unwrap();
        let mut group = Traced::new(group);
        let cursor_read = (object_key(id, CURSOR_PREFIX), 9);
        let mut offset = 0usize;
        while offset < source.len() {
            group.reset();
            let value = Heap::new(&mut group).string_iterator_next(id).unwrap();
            let width = if offset == 255 { 2 } else { 1 };
            assert_eq!(value.as_deref(), Some(&source[offset..offset + width]));
            let mut expected = vec![
                cursor_read.clone(),
                (chunk_key(id, (offset / 256) as u32), 512),
            ];
            if matches!(offset, 255 | 512) {
                expected.push((chunk_key(id, 1), 512));
            }
            assert_eq!(group.reads, expected, "reads at offset {offset}");
            offset += width;
        }
        for _ in 0..2 {
            group.reset();
            assert_eq!(
                Heap::new(&mut group).string_iterator_next(id).unwrap(),
                None
            );
            assert_eq!(group.reads.as_slice(), std::slice::from_ref(&cursor_read));
        }
    }

    #[test]
    fn rejects_corrupt_required_points() {
        let id = ObjectId::from_bytes(1u64.to_be_bytes());
        let cursor = object_key(id, CURSOR_PREFIX);
        let chunk = chunk_key(id, 0);
        let set_cursor =
            |length, offset| Change::Put(cursor.clone(), Cursor { length, offset }.encode());
        for change in [
            Change::Delete(cursor.clone()),
            Change::Put(cursor.clone(), vec![0, 0]),
            Change::Put(cursor.clone(), vec![0; 10]),
            set_cursor(258, 259),
            set_cursor(65_537, 0),
            set_cursor(258, 256),
            Change::Delete(chunk.clone()),
            Change::Put(chunk.clone(), vec![0; 511]),
            Change::Put(chunk, vec![0; 513]),
        ] {
            let store = MemoryStore::new();
            let mut group = store.begin(None).unwrap();
            group.enable_string_iterators_format().unwrap();
            group.begin_delivery().unwrap();
            assert_eq!(
                Heap::new(&mut group)
                    .allocate_string_iterator(&crossing_source())
                    .unwrap(),
                id
            );
            group.stage(&[change], &[]).unwrap();
            let error = Heap::new(&mut group).string_iterator_next(id).unwrap_err();
            assert_eq!(error.kind, StoreErrorKind::Corrupt);
        }
    }

    #[test]
    fn brand_is_format_gated_and_requires_exact_metadata() {
        let store = MemoryStore::new();
        let mut group = store.begin(None).unwrap();
        group.enable_binding_patterns_format().unwrap();
        group.begin_delivery().unwrap();
        let mut heap = Heap::new(&mut group);
        assert!(heap.allocate_string_iterator(&[]).is_err());
        let id = heap.allocate(ObjectKind::Ordinary).unwrap();
        group
            .stage(&[Change::Put(object_key(id, 1), vec![0x0c])], &[])
            .unwrap();
        assert_eq!(
            Heap::new(&mut group).kind(id).unwrap_err().kind,
            StoreErrorKind::Corrupt
        );

        let store = MemoryStore::new();
        let mut group = store.begin(None).unwrap();
        group.enable_string_iterators_format().unwrap();
        group.begin_delivery().unwrap();
        let id = Heap::new(&mut group).allocate_string_iterator(&[]).unwrap();
        group
            .stage(&[Change::Put(object_key(id, 1), vec![0x0c, 0])], &[])
            .unwrap();
        assert_eq!(
            Heap::new(&mut group).kind(id).unwrap_err().kind,
            StoreErrorKind::Corrupt
        );
    }
}
