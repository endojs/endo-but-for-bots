//! Local records of a native-68 strong Set and its iterator.
//! A clear retains old generations in the inventory. Membership supplies a
//! strong edge only after the owner metadata and its order and mask companions
//! establish that the record belongs to the current generation.

use pigiron_map_order_index::Node;

use crate::{
    heap::{
        corrupt, decode_value_for_profile,
        promise::MAX_VALUE_BYTES,
        set::{decode_mask, SetIteratorCursor, CURSOR, MASK, MEMBER, ORDER},
        u64_record,
        value::encode_map_key,
        ObjectId, Value,
    },
    store::{PointKey, Space, StoreError},
};

use super::{Identity, PROFILE};

#[derive(Debug, Eq, PartialEq)]
pub(super) enum Role {
    Member {
        owner: ObjectId,
        generation: u64,
        ordinal: u64,
        encoded_value: Vec<u8>,
        candidate: Option<Identity>,
    },
    Order {
        owner: ObjectId,
        generation: u64,
        ordinal: u64,
        encoded_value: Vec<u8>,
    },
    Mask {
        owner: ObjectId,
        generation: u64,
        node: Node,
        mask: u16,
    },
    // An exhausted iterator has no source edge.
    Iterator {
        owner: ObjectId,
        cursor: Option<SetIteratorCursor>,
    },
}

fn decode_member_value(record: &[u8]) -> Result<Value, StoreError> {
    if record.len() > MAX_VALUE_BYTES {
        return Err(corrupt("Set Value exceeds limit"));
    }
    let value = decode_value_for_profile(record, PROFILE)?;
    if encode_map_key(&value) != record {
        return Err(corrupt("noncanonical Set Value"));
    }
    Ok(value)
}

fn decode_ordinal(bytes: &[u8], generation: u64) -> Result<u64, StoreError> {
    let ordinal = u64_record(bytes)?;
    if ordinal < generation {
        return Err(corrupt("Set ordinal precedes its generation"));
    }
    // Insertion reserves the successor before creating any record.
    if ordinal == u64::MAX {
        return Err(corrupt("unissuable Set ordinal"));
    }
    Ok(ordinal)
}

fn decode_node(record: &[u8]) -> Result<Node, StoreError> {
    let (&depth, prefix) = record
        .split_first()
        .ok_or_else(|| corrupt("missing Set mask depth"))?;
    let prefix = u64_record(prefix)?;
    if depth >= 16 || prefix >= 1 << (4 * depth) {
        return Err(corrupt("invalid Set mask address"));
    }
    Ok(Node { depth, prefix })
}

pub(super) fn decode_point(key: &PointKey, record: &[u8]) -> Result<Option<Role>, StoreError> {
    if key.space != Space::Heap {
        return Ok(None);
    }
    let Some((&prefix, key)) = key.key.split_first() else {
        return Ok(None);
    };
    if !matches!(prefix, MEMBER | ORDER | MASK | CURSOR) {
        return Ok(None);
    }
    let (owner, suffix) = key
        .split_at_checked(8)
        .ok_or_else(|| corrupt("invalid Set record owner width"))?;
    let owner = ObjectId::read(owner)?;
    if prefix == CURSOR {
        if !suffix.is_empty() {
            return Err(corrupt("invalid Set Iterator address"));
        }
        let cursor = SetIteratorCursor::decode(record)?;
        if cursor.as_ref().is_some_and(|cursor| cursor.set == owner) {
            return Err(corrupt("Set Iterator is its own source"));
        }
        return Ok(Some(Role::Iterator { owner, cursor }));
    }
    let (generation, suffix) = suffix
        .split_at_checked(8)
        .ok_or_else(|| corrupt("missing Set generation"))?;
    let generation = u64_record(generation)?;
    Ok(Some(match prefix {
        MEMBER => {
            let candidate = Identity::from_value(decode_member_value(suffix)?)?;
            Role::Member {
                owner,
                generation,
                ordinal: decode_ordinal(record, generation)?,
                encoded_value: suffix.to_vec(),
                candidate,
            }
        }
        ORDER => {
            decode_member_value(record)?;
            Role::Order {
                owner,
                generation,
                ordinal: decode_ordinal(suffix, generation)?,
                encoded_value: record.to_vec(),
            }
        }
        MASK => Role::Mask {
            owner,
            generation,
            node: decode_node(suffix)?,
            mask: decode_mask(record)?,
        },
        _ => unreachable!("recognized Set point prefix"),
    }))
}

#[cfg(test)]
mod tests;
