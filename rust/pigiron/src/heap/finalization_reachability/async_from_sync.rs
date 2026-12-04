//! FINREACH-COVERAGE-1: private records of the native async-from-sync adaptor.

use super::{async_frames, Identity, PROFILE};
use crate::{
    heap::{
        async_from_sync::{Handler, Owner, INTERNAL_CALLABLE_BIT, OBJECT_TAG, PREFIX},
        corrupt, ObjectId,
    },
    store::{PointKey, Space, StoreError},
};

pub(super) enum Role {
    HandlerHeader {
        owner: ObjectId,
    },
    HandlerCapture {
        owner: ObjectId,
        handler: Handler,
    },
    // The adaptor is a mode of the ordinary frame's iterator slot. It has
    // no separate heap object or root.
    AdaptedIterator {
        continuation: u64,
        index: u32,
        acquire_offset: u32,
        iterator: Identity,
        next: Option<Identity>,
    },
}

fn private_owner(id: &[u8]) -> Result<ObjectId, StoreError> {
    let id = ObjectId::read(id)?;
    if u64::from_be_bytes(id.to_bytes()) & INTERNAL_CALLABLE_BIT != 0 {
        return Err(corrupt(
            "async-from-sync handler identity exceeds private namespace",
        ));
    }
    Ok(id)
}

pub(super) fn decode_point(key: &PointKey, record: &[u8]) -> Result<Option<Role>, StoreError> {
    let address = key.key.as_slice();
    if key.space == Space::Heap && address.starts_with(&[1]) && record.starts_with(&[OBJECT_TAG]) {
        let owner = private_owner(&address[1..])?;
        if record != [OBJECT_TAG] {
            return Err(corrupt("invalid async-from-sync private header"));
        }
        return Ok(Some(Role::HandlerHeader { owner }));
    }
    if key.space != Space::Execution {
        return Ok(None);
    }
    if let Some(id) = address.strip_prefix(PREFIX) {
        let owner = private_owner(id)?;
        let handler = Handler::decode(record, PROFILE)?;
        if !matches!(handler.owner, Owner::Reaction(..)) {
            return Err(corrupt("runnable async-from-sync handler at quiescence"));
        }
        return Ok(Some(Role::HandlerCapture { owner, handler }));
    }
    if address.starts_with(b"script-async-for-of/") {
        let Some(async_frames::Role::Slot {
            continuation,
            index,
            slot: async_frames::Slot::ForOf(slot),
        }) = async_frames::decode_point(key, record)?
        else {
            return Err(corrupt("missing ordinary async iteration slot role"));
        };
        if slot.adapted {
            let iterator = Identity::from_value(slot.iterator)?
                .ok_or_else(|| corrupt("async-from-sync iterator has no object identity"))?;
            return Ok(Some(Role::AdaptedIterator {
                continuation: continuation.0,
                index,
                acquire_offset: slot.acquire_offset,
                iterator,
                next: Identity::from_value(slot.next)?,
            }));
        }
    }
    Ok(None)
}

#[cfg(test)]
pub(crate) mod joined;

#[cfg(test)]
mod tests;
