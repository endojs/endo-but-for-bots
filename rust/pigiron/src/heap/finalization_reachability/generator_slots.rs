//! FINREACH-COVERAGE-1: local companions owned by suspended generators.
//!
//! An ordinary generator's object ID and an async generator's activation ID
//! are different namespaces. A slot, delegate, close completion or reverse
//! marker requires a verified owner and site. None supplies a root.

use pigiron_promise_jobs::ContinuationId;

use super::async_frames::{
    decode_close, decode_slot, open_iterator, value, Slot, SlotTable, LITERAL_OWNER, MAX_PENDING,
};
use crate::{
    heap::{
        continuation::{
            check_delegate_value_encoding, generator_delegate_payload, PendingKind, SuspendedLoop,
            SuspensionId,
        },
        corrupt,
        promise::nonzero_word,
        ObjectId, Value,
    },
    store::{PointKey, Space, StoreError},
};

const GENERATOR: &[u8] = b"script-generator-";
const ASYNC_GENERATOR: &[u8] = b"script-async-generator-";

pub(super) enum Role {
    Slot {
        owner: SuspensionId,
        index: u32,
        slot: Slot,
    },
    Delegate {
        owner: SuspensionId,
        site_offset: Option<u32>,
        adapted: bool,
        iterator: Value,
        next: Value,
    },
    IteratorClose {
        owner: SuspensionId,
        acquire_offset: u32,
        kind: PendingKind,
        value: Value,
    },
    LiteralOwner {
        target: ObjectId,
        owner: SuspensionId,
        index: u32,
    },
}

fn async_owner(bytes: &[u8]) -> Result<SuspensionId, StoreError> {
    Ok(SuspensionId::AsyncGenerator(ContinuationId(nonzero_word(
        bytes,
    )?)))
}

fn sync_delegate(id: &[u8], record: &[u8]) -> Result<Role, StoreError> {
    let owner = SuspensionId::Generator(ObjectId::read(id)?);
    let (iterator, next) = generator_delegate_payload(record)?;
    let iterator_value = value(iterator)?;
    if !matches!(iterator_value, Value::Object(_) | Value::Native(_)) {
        return Err(corrupt("generator delegate iterator is not an object"));
    }
    check_delegate_value_encoding(&iterator_value, iterator)?;
    let next_value = value(next)?;
    check_delegate_value_encoding(&next_value, next)?;
    Ok(Role::Delegate {
        owner,
        site_offset: None,
        adapted: false,
        iterator: iterator_value,
        next: next_value,
    })
}

fn async_delegate(id: &[u8], record: &[u8]) -> Result<Role, StoreError> {
    let owner = async_owner(id)?;
    let SuspendedLoop {
        acquire_offset,
        adapted,
        iterator,
        next,
    } = open_iterator(record, true, true)?;
    Ok(Role::Delegate {
        owner,
        site_offset: Some(acquire_offset),
        adapted,
        iterator,
        next,
    })
}

fn literal_owner(target: &[u8], record: &[u8]) -> Result<Option<Role>, StoreError> {
    let target = ObjectId::read(target)?;
    if record.len() == 12 {
        // The ordinary async form carries no discriminator.
        return Ok(None);
    }
    let [tag, id @ .., a, b, c, d] = record else {
        return Err(corrupt("truncated generator object-literal reverse owner"));
    };
    let owner = match tag {
        1 => SuspensionId::Generator(ObjectId::read(id)?),
        2 => async_owner(id)?,
        _ => {
            return Err(corrupt(
                "invalid generator object-literal reverse owner discriminator",
            ))
        }
    };
    let index = u32::from_be_bytes([*a, *b, *c, *d]);
    if index >= MAX_PENDING {
        return Err(corrupt(
            "generator object-literal reverse owner index exceeds bounds",
        ));
    }
    Ok(Some(Role::LiteralOwner {
        target,
        owner,
        index,
    }))
}

pub(super) fn decode_point(key: &PointKey, record: &[u8]) -> Result<Option<Role>, StoreError> {
    if key.space != Space::Execution {
        return Ok(None);
    }
    let address = key.key.as_slice();
    if let Some(target) = address.strip_prefix(LITERAL_OWNER) {
        return literal_owner(target, record);
    }
    let (table, suffix) = if let Some(suffix) = address.strip_prefix(GENERATOR) {
        if let Some(id) = suffix.strip_prefix(b"delegate/") {
            return sync_delegate(id, record).map(Some);
        }
        (SlotTable::Generator, suffix)
    } else if let Some(suffix) = address.strip_prefix(ASYNC_GENERATOR) {
        if let Some(id) = suffix.strip_prefix(b"delegate/") {
            return async_delegate(id, record).map(Some);
        }
        if let Some(id) = suffix.strip_prefix(b"close/") {
            let owner = async_owner(id)?;
            let (acquire_offset, kind, value) = decode_close(record)?;
            return Ok(Some(Role::IteratorClose {
                owner,
                acquire_offset,
                kind,
                value,
            }));
        }
        (SlotTable::AsyncGenerator, suffix)
    } else {
        return Ok(None);
    };
    Ok(
        decode_slot(table, suffix, record)?.map(|(owner, index, slot)| Role::Slot {
            owner,
            index,
            slot,
        }),
    )
}

#[cfg(test)]
mod tests;
