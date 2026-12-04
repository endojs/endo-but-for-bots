//! FINREACH-COVERAGE-1: local roles for native indexed Map companions.

use pigiron_map_order_index::Node;

use super::{Identity, PROFILE};
use crate::{
    heap::{
        corrupt, decode_value_for_profile,
        indexed_map::{
            decode_entry_fields, decode_indexed_key, decode_map_mask, ENTRY_PREFIX, MASK_PREFIX,
            ORDER_PREFIX,
        },
        map_iterator::{MapIteratorCursor, CURSOR_PREFIX},
        promise::MAX_VALUE_BYTES,
        u64_record, ObjectId, Value,
    },
    store::{PointKey, Space, StoreError},
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Cursor {
    pub(super) map: ObjectId,
    pub(super) next: u64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) enum Role {
    // An entry contributes strong key and value edges only after verification
    // against the owner's active generation, exact order companion and mask path.
    EntryCandidate {
        owner: ObjectId,
        generation: u64,
        ordinal: u64,
        key_bytes: Vec<u8>,
        key: Option<Identity>,
        value: Option<Identity>,
    },
    // The encoded key is for matching the entry. Order and historical rows do
    // not supply their own reachability edges.
    Order {
        owner: ObjectId,
        generation: u64,
        ordinal: u64,
        key_bytes: Vec<u8>,
    },
    Mask {
        owner: ObjectId,
        generation: u64,
        node: Node,
        bits: u16,
    },
    IteratorCursor {
        owner: ObjectId,
        cursor: Option<Cursor>,
    },
}

fn key_value(bytes: &[u8]) -> Result<Value, StoreError> {
    if bytes.len() > MAX_VALUE_BYTES {
        return Err(corrupt("indexed Map key exceeds Value bounds"));
    }
    decode_indexed_key(bytes, PROFILE)
}

fn check_ordinal(generation: u64, ordinal: u64) -> Result<(), StoreError> {
    // Insertion allocates a successor frontier before writing an entry.
    if ordinal < generation || ordinal == u64::MAX {
        return Err(corrupt("ordinal outside indexed Map generation bounds"));
    }
    Ok(())
}

fn generation_role(
    prefix: u8,
    owner: ObjectId,
    generation: u64,
    suffix: &[u8],
    record: &[u8],
) -> Result<Role, StoreError> {
    match prefix {
        ENTRY_PREFIX => {
            let (ordinal, value) = decode_entry_fields(record)?;
            check_ordinal(generation, ordinal)?;
            if value.len() > MAX_VALUE_BYTES {
                return Err(corrupt("indexed Map value exceeds Value bounds"));
            }
            Ok(Role::EntryCandidate {
                owner,
                generation,
                ordinal,
                key: Identity::from_value(key_value(suffix)?)?,
                key_bytes: suffix.to_vec(),
                value: Identity::from_value(decode_value_for_profile(value, PROFILE)?)?,
            })
        }
        ORDER_PREFIX => {
            let ordinal = u64_record(suffix)?;
            check_ordinal(generation, ordinal)?;
            key_value(record)?;
            Ok(Role::Order {
                owner,
                generation,
                ordinal,
                key_bytes: record.to_vec(),
            })
        }
        MASK_PREFIX => {
            let (&depth, prefix) = suffix
                .split_first()
                .ok_or_else(|| corrupt("missing indexed Map mask depth"))?;
            let prefix = u64_record(prefix)?;
            if depth >= 16 || prefix >= 1u64 << (4 * depth) {
                return Err(corrupt("invalid indexed Map mask coordinate"));
            }
            let bits = decode_map_mask(record)?;
            if bits == 0 {
                return Err(corrupt("empty indexed Map mask"));
            }
            Ok(Role::Mask {
                owner,
                generation,
                node: Node { depth, prefix },
                bits,
            })
        }
        _ => unreachable!("checked indexed Map companion prefix"),
    }
}

/// A local role supplies verification data. Classifying a row alone establishes
/// neither its owner's brand nor an active membership edge.
pub(super) fn decode_point(key: &PointKey, record: &[u8]) -> Result<Option<Role>, StoreError> {
    if key.space != Space::Heap {
        return Ok(None);
    }
    let Some((&prefix, address)) = key.key.split_first() else {
        return Ok(None);
    };
    if !matches!(
        prefix,
        ENTRY_PREFIX | ORDER_PREFIX | MASK_PREFIX | CURSOR_PREFIX
    ) {
        return Ok(None);
    }
    if prefix == CURSOR_PREFIX {
        let owner = ObjectId::read(address)?;
        let cursor = MapIteratorCursor::decode(record)?.map(|cursor| Cursor {
            map: cursor.map,
            next: cursor.next,
        });
        return Ok(Some(Role::IteratorCursor { owner, cursor }));
    }
    let (owner, generation_and_suffix) = address
        .split_at_checked(8)
        .ok_or_else(|| corrupt("truncated indexed Map owner"))?;
    let (generation, suffix) = generation_and_suffix
        .split_at_checked(8)
        .ok_or_else(|| corrupt("truncated indexed Map generation"))?;
    generation_role(
        prefix,
        ObjectId::read(owner)?,
        u64_record(generation)?,
        suffix,
        record,
    )
    .map(Some)
}

#[cfg(test)]
mod tests;
