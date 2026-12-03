//! Internal slots for persistent Map Iterator objects.

use super::{corrupt, object_key, u64_record, Heap, Object, ObjectId};
use crate::store::{Change, StoreError, StoreGroup};

pub(super) const CURSOR_PREFIX: u8 = 0x13;
const MAX_CURSOR_RECORD_BYTES: usize = 17;

#[derive(Clone, Copy)]
#[repr(u8)]
pub(crate) enum MapIterationKind {
    Key = 0,
    Value = 1,
    Entry = 2,
}

impl MapIterationKind {
    pub(super) fn decode(byte: u8) -> Result<Self, StoreError> {
        match byte {
            0 => Ok(Self::Key),
            1 => Ok(Self::Value),
            2 => Ok(Self::Entry),
            _ => Err(corrupt("invalid Map Iterator kind")),
        }
    }
}

pub(crate) struct MapIteratorCursor {
    pub next: u64,
    pub map: ObjectId,
}

impl MapIteratorCursor {
    pub(super) fn decode(record: &[u8]) -> Result<Option<Self>, StoreError> {
        match record {
            [0] => Ok(None),
            [1, rest @ ..] if rest.len() == 16 => Ok(Some(Self {
                next: u64_record(&rest[..8])?,
                map: ObjectId::read(&rest[8..])?,
            })),
            _ => Err(corrupt("invalid Map Iterator cursor")),
        }
    }

    fn encode(&self) -> Vec<u8> {
        let mut record = Vec::with_capacity(MAX_CURSOR_RECORD_BYTES);
        record.push(1);
        record.extend(self.next.to_be_bytes());
        record.extend(self.map.to_bytes());
        record
    }
}

impl<G: StoreGroup> Heap<'_, G> {
    pub(crate) fn allocate_map_iterator(
        &mut self,
        kind: MapIterationKind,
        map: ObjectId,
    ) -> Result<ObjectId, StoreError> {
        if !self.is_indexed_map_format() {
            return Err(corrupt("Map Iterator requires checkpoint format 7"));
        }
        let record = MapIteratorCursor { next: 0, map }.encode();
        self.allocate_object_with(Object::MapIterator(kind), |id| {
            vec![Change::Put(object_key(id, CURSOR_PREFIX), record)]
        })
    }

    pub(crate) fn map_iterator_kind(
        &mut self,
        id: ObjectId,
    ) -> Result<Option<MapIterationKind>, StoreError> {
        Ok(match self.object(id)? {
            Object::MapIterator(kind) => Some(kind),
            _ => None,
        })
    }

    pub(crate) fn map_iterator_cursor(
        &mut self,
        id: ObjectId,
    ) -> Result<Option<MapIteratorCursor>, StoreError> {
        let record = self
            .group
            .read_bounded(&object_key(id, CURSOR_PREFIX), MAX_CURSOR_RECORD_BYTES)?
            .ok_or_else(|| corrupt("missing Map Iterator cursor"))?;
        MapIteratorCursor::decode(&record)
    }

    pub(crate) fn write_map_iterator_cursor(
        &mut self,
        id: ObjectId,
        cursor: Option<&MapIteratorCursor>,
    ) -> Result<(), StoreError> {
        self.stage(&[Change::Put(
            object_key(id, CURSOR_PREFIX),
            cursor.map_or_else(|| vec![0], MapIteratorCursor::encode),
        )])
    }
}
