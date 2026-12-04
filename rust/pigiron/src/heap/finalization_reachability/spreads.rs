//! Local spread roles for FINREACH-COVERAGE-1. The body of an entry is
//! retained only by its containing builder. The header's reverse address
//! supplies no path back to an activation.

use super::{Identity, PROFILE};
use crate::{
    heap::{
        corrupt,
        promise::nonzero_word,
        spread::{
            decode_spread_value, SpreadHeader, SpreadOwner, MAX_SPREAD_ENTRIES,
            MAX_SPREAD_VALUE_BYTES, SPREAD_BUILDER_PREFIX, SPREAD_CALLEE_PREFIX,
            SPREAD_ENTRY_PREFIX, SPREAD_RECEIVER_PREFIX,
        },
        u32_record,
    },
    store::{PointKey, Space, StoreError},
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Part {
    Callee,
    Receiver,
    Entry { dense: u32, logical: u32 },
}

#[derive(Clone, Copy)]
pub(super) enum Role {
    Header {
        id: u64,
        header: SpreadHeader,
    },
    Value {
        id: u64,
        part: Part,
        width: u32,
        value: Option<Identity>,
    },
}

pub(super) fn decode_point(key: &PointKey, record: &[u8]) -> Result<Option<Role>, StoreError> {
    if key.space != Space::Execution {
        return Ok(None);
    }
    let address = key.key.as_slice();
    if let Some(id) = address.strip_prefix(SPREAD_BUILDER_PREFIX) {
        let id = nonzero_word(id)?;
        let header = SpreadHeader::decode(record)?;
        if header.owner == SpreadOwner::Active {
            return Err(corrupt("executing spread at quiescence"));
        }
        return Ok(Some(Role::Header { id, header }));
    }
    let (id, part, body) = if let Some(id) = address.strip_prefix(SPREAD_CALLEE_PREFIX) {
        (id, Part::Callee, record)
    } else if let Some(id) = address.strip_prefix(SPREAD_RECEIVER_PREFIX) {
        (id, Part::Receiver, record)
    } else if let Some(suffix) = address.strip_prefix(SPREAD_ENTRY_PREFIX) {
        let (id, index) = suffix
            .split_at_checked(8)
            .ok_or_else(|| corrupt("short spread entry key"))?;
        let (logical, body) = record
            .split_at_checked(4)
            .ok_or_else(|| corrupt("missing spread entry position"))?;
        let dense = u32_record(index)?;
        let logical = u32_record(logical)?;
        if dense >= MAX_SPREAD_ENTRIES || logical == u32::MAX || logical < dense {
            return Err(corrupt("invalid spread entry position"));
        }
        (id, Part::Entry { dense, logical }, body)
    } else {
        return Ok(None);
    };
    if body.len() > MAX_SPREAD_VALUE_BYTES {
        return Err(corrupt("oversized saved spread value"));
    }
    Ok(Some(Role::Value {
        id: nonzero_word(id)?,
        part,
        width: body.len() as u32,
        value: Identity::from_value(decode_spread_value(body, PROFILE)?)?,
    }))
}

#[cfg(test)]
pub(crate) mod joined;
