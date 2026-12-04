//! Native for-in cursors retain their current object after the suspension,
//! allocation and scalar companion records have been joined.

use crate::{
    heap::{
        corrupt,
        for_in::{
            legal_name, ForInCursor, ForInOwner, CURSOR, MAX_KEYS, MAX_LEVELS, SEEN, SNAPSHOT,
            VISIT,
        },
        promise::nonzero_word,
        u32_record,
    },
    store::{PointKey, Space, StoreError},
};

use super::PROFILE;

pub(super) enum Role<'a> {
    Cursor {
        cursor: ForInCursor,
        owner: ForInOwner,
    },
    Snapshot {
        id: u64,
        level: u32,
        index: u32,
        name: &'a [u8],
    },
    Visit {
        id: u64,
        index: u32,
        name: &'a [u8],
    },
    Seen {
        id: u64,
        index: u32,
        name: &'a [u8],
    },
}

pub(super) fn decode_point<'a>(
    key: &'a PointKey,
    record: &'a [u8],
) -> Result<Option<Role<'a>>, StoreError> {
    if key.space != Space::Execution {
        return Ok(None);
    }
    for prefix in [CURSOR, SNAPSHOT, VISIT, SEEN] {
        let Some(suffix) = key.key.strip_prefix(prefix) else {
            continue;
        };
        let (raw_id, suffix) = suffix
            .split_at_checked(8)
            .ok_or_else(|| corrupt("short for-in enumeration key"))?;
        let id = nonzero_word(raw_id)?;
        let role = match prefix {
            CURSOR if suffix.is_empty() => {
                let (cursor, owner) = ForInCursor::decode(id, record, PROFILE)?;
                if owner == ForInOwner::Active {
                    return Err(corrupt("active for-in cursor at quiescence"));
                }
                Role::Cursor { cursor, owner }
            }
            SNAPSHOT if suffix.len() == 8 => {
                let level = u32_record(&suffix[..4])?;
                if level == 0 || level > MAX_LEVELS {
                    return Err(corrupt("invalid for-in snapshot level"));
                }
                legal_name(record)?;
                Role::Snapshot {
                    id,
                    level,
                    index: list_index(&suffix[4..])?,
                    name: record,
                }
            }
            VISIT => {
                legal_name(record)?;
                Role::Visit {
                    id,
                    index: list_index(suffix)?,
                    name: record,
                }
            }
            SEEN => {
                legal_name(suffix)?;
                Role::Seen {
                    id,
                    index: list_index(record)?,
                    name: suffix,
                }
            }
            _ => return Err(corrupt("invalid for-in enumeration key")),
        };
        return Ok(Some(role));
    }
    Ok(None)
}

fn list_index(raw: &[u8]) -> Result<u32, StoreError> {
    let index = u32_record(raw)?;
    if index >= MAX_KEYS {
        return Err(corrupt("invalid for-in name index"));
    }
    Ok(index)
}

#[cfg(test)]
pub(crate) mod joined;
