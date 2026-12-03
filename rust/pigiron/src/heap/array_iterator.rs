//! Internal slots for persistent Array Iterator objects.

use super::{corrupt, encode_value, object_key, Heap, Object, ObjectId, Value};
use crate::store::{Change, StoreError, StoreGroup};

pub(super) const CURSOR_PREFIX: u8 = 17;
const MAX_CURSOR_RECORD_BYTES: usize = 9 + super::value::MAX_REFERENCE_BYTES;

pub(crate) const MAX_ITERATION_LENGTH: u64 = (1 << 53) - 1;

#[derive(Clone, Copy)]
#[repr(u8)]
pub(crate) enum ArrayIterationKind {
    Key = 0,
    Value = 1,
    Entry = 2,
}

impl ArrayIterationKind {
    pub(super) fn decode(byte: u8) -> Result<Self, StoreError> {
        match byte {
            0 => Ok(Self::Key),
            1 => Ok(Self::Value),
            2 => Ok(Self::Entry),
            _ => Err(corrupt("invalid Array Iterator kind")),
        }
    }
}

pub(crate) struct ArrayIteratorCursor {
    pub receiver: Value,
    pub index: u64,
}

impl ArrayIteratorCursor {
    pub(super) fn decode(
        bytes: &[u8],
        profile: crate::compiler::ScriptProfile,
    ) -> Result<Option<Self>, StoreError> {
        match bytes {
            [0] => Ok(None),
            [1, rest @ ..] if rest.len() > 8 && bytes.len() <= MAX_CURSOR_RECORD_BYTES => {
                let index = super::u64_record(&rest[..8])?;
                if index > MAX_ITERATION_LENGTH {
                    return Err(corrupt("Array Iterator cursor exceeds LengthOfArrayLike"));
                }
                let receiver = super::decode_value_for_profile(&rest[8..], profile)?;
                if !matches!(receiver, Value::Object(_) | Value::Native(_)) {
                    return Err(corrupt("Array Iterator receiver is not an object"));
                }
                Ok(Some(Self { receiver, index }))
            }
            _ => Err(corrupt("invalid Array Iterator cursor")),
        }
    }
}

impl<G: StoreGroup> Heap<'_, G> {
    pub(crate) fn allocate_array_iterator(
        &mut self,
        kind: ArrayIterationKind,
        receiver: Value,
    ) -> Result<ObjectId, StoreError> {
        if !self.is_iterators_format() {
            return Err(corrupt("Array Iterator requires checkpoint format 6"));
        }
        let record = encode_cursor(Some(&ArrayIteratorCursor { receiver, index: 0 }));
        self.allocate_object_with(Object::ArrayIterator(kind), |id| {
            vec![Change::Put(object_key(id, CURSOR_PREFIX), record)]
        })
    }

    pub(crate) fn array_iterator_kind(
        &mut self,
        id: ObjectId,
    ) -> Result<Option<ArrayIterationKind>, StoreError> {
        Ok(match self.object(id)? {
            Object::ArrayIterator(kind) => Some(kind),
            _ => None,
        })
    }

    pub(crate) fn array_iterator_cursor(
        &mut self,
        id: ObjectId,
    ) -> Result<Option<ArrayIteratorCursor>, StoreError> {
        let bytes = self
            .group
            .read_bounded(&object_key(id, CURSOR_PREFIX), MAX_CURSOR_RECORD_BYTES)?
            .ok_or_else(|| corrupt("missing Array Iterator cursor"))?;
        ArrayIteratorCursor::decode(&bytes, self.script_profile())
    }

    pub(crate) fn write_array_iterator_cursor(
        &mut self,
        id: ObjectId,
        cursor: Option<&ArrayIteratorCursor>,
    ) -> Result<(), StoreError> {
        self.stage(&[Change::Put(
            object_key(id, CURSOR_PREFIX),
            encode_cursor(cursor),
        )])
    }
}

fn encode_cursor(cursor: Option<&ArrayIteratorCursor>) -> Vec<u8> {
    let Some(cursor) = cursor else {
        return vec![0];
    };
    let mut bytes = vec![1];
    bytes.extend(cursor.index.to_be_bytes());
    bytes.extend(encode_value(&cursor.receiver));
    bytes
}
