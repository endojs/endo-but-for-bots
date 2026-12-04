//! Local native-68 iterator, scalar wrapper, and RegExp roles.
//!
//! Cursor records carry only the references explicitly saved by the runtime.
//! String iterators copy UTF-16; neither their cursor nor their source
//! chunks reference the value from which those bytes were captured. These
//! roles leave owner brands, chunk extents, and RegExp validation to joins.

use super::{Identity, PROFILE};
use crate::{
    heap::{
        array_iterator::{self, ArrayIteratorCursor},
        boxed_scalar::{self, BoxedScalarData},
        corrupt, decode_admitted_object, regexp, string_iterator,
        string_object::{self, CHUNK_UNITS},
        u32_record, Object, ObjectId, MAX_STRING_UNITS,
    },
    store::{PointKey, Space, StoreError},
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct ArrayCursor {
    pub(super) receiver: Identity,
    pub(super) index: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct StringCursor {
    pub(super) length: u32,
    pub(super) offset: u32,
    pub(super) first_chunk: u32,
}

#[derive(Debug, Eq, PartialEq)]
pub(super) enum Role {
    ArrayCursor {
        owner: ObjectId,
        cursor: Option<ArrayCursor>,
    },
    StringCursor {
        owner: ObjectId,
        cursor: Option<StringCursor>,
    },
    StringSource {
        owner: ObjectId,
        index: u32,
        units: usize,
    },
    StringDataHeader {
        owner: ObjectId,
        length: u32,
    },
    StringData {
        owner: ObjectId,
        index: u32,
        units: usize,
    },
    BoxedBoolean {
        owner: ObjectId,
        value: bool,
    },
    BoxedNumber {
        owner: ObjectId,
        bits: u64,
    },
    RegExpHeader {
        owner: ObjectId,
        body_units: usize,
        flags: Vec<u8>,
    },
    RegExpSource {
        owner: ObjectId,
        units: usize,
    },
}

fn utf16_width(record: &[u8], max_units: usize) -> Result<usize, StoreError> {
    if record.len() > 2 * max_units || !record.len().is_multiple_of(2) {
        return Err(corrupt("invalid UTF-16 point width"));
    }
    Ok(record.len() / 2)
}

fn chunk(address: &[u8], record: &[u8]) -> Result<(ObjectId, u32, usize), StoreError> {
    let (owner, index) = address
        .split_at_checked(8)
        .ok_or_else(|| corrupt("short UTF-16 chunk address"))?;
    let owner = ObjectId::read(owner)?;
    let index = u32_record(index)?;
    let units = utf16_width(record, CHUNK_UNITS as usize)?;
    if units == 0 || index as usize >= MAX_STRING_UNITS.div_ceil(CHUNK_UNITS as usize) {
        return Err(corrupt("invalid UTF-16 chunk extent"));
    }
    Ok((owner, index, units))
}

fn array_cursor(record: &[u8]) -> Result<Option<ArrayCursor>, StoreError> {
    ArrayIteratorCursor::decode(record, PROFILE)?
        .map(|cursor| {
            Ok(ArrayCursor {
                receiver: Identity::from_value(cursor.receiver)?
                    .ok_or_else(|| corrupt("Array Iterator receiver lacks an identity"))?,
                index: cursor.index,
            })
        })
        .transpose()
}

pub(super) fn decode_point(key: &PointKey, record: &[u8]) -> Result<Option<Role>, StoreError> {
    if key.space != Space::Heap {
        return Ok(None);
    }
    let key = key.key.as_slice();
    if let Some(address) = key.strip_prefix(regexp::HEADER_PREFIX) {
        let owner = ObjectId::read(address)?;
        let (body_units, flags) = regexp::decode_reachability_header(record)?;
        return Ok(Some(Role::RegExpHeader {
            owner,
            body_units,
            flags,
        }));
    }
    if let Some(address) = key.strip_prefix(regexp::SOURCE_PREFIX) {
        return Ok(Some(Role::RegExpSource {
            owner: ObjectId::read(address)?,
            units: utf16_width(record, MAX_STRING_UNITS)?,
        }));
    }
    let role = match key {
        [array_iterator::CURSOR_PREFIX, address @ ..] => Role::ArrayCursor {
            owner: ObjectId::read(address)?,
            cursor: array_cursor(record)?,
        },
        [string_iterator::CURSOR_PREFIX, address @ ..] => Role::StringCursor {
            owner: ObjectId::read(address)?,
            cursor: string_iterator::Cursor::decode(record)?.map(|cursor| StringCursor {
                length: cursor.length,
                offset: cursor.offset,
                first_chunk: cursor.first_chunk(),
            }),
        },
        [string_iterator::SOURCE_PREFIX, address @ ..] => {
            let (owner, index, units) = chunk(address, record)?;
            Role::StringSource {
                owner,
                index,
                units,
            }
        }
        [string_object::STRING_DATA_PREFIX, address @ ..] => {
            let (owner, index, units) = chunk(address, record)?;
            Role::StringData {
                owner,
                index,
                units,
            }
        }
        [1, address @ ..]
            if matches!(
                record.first(),
                Some(&9 | &boxed_scalar::BOOLEAN_TAG | &boxed_scalar::NUMBER_TAG)
            ) =>
        {
            let owner = ObjectId::read(address)?;
            match decode_admitted_object(record, PROFILE)? {
                Object::String(length) => Role::StringDataHeader { owner, length },
                Object::BoxedScalar(BoxedScalarData::Boolean(value)) => {
                    Role::BoxedBoolean { owner, value }
                }
                Object::BoxedScalar(BoxedScalarData::Number(value)) => Role::BoxedNumber {
                    owner,
                    bits: value.to_bits(),
                },
                _ => unreachable!("matched a scalar wrapper header"),
            }
        }
        _ => return Ok(None),
    };
    Ok(Some(role))
}

#[cfg(test)]
mod tests;
