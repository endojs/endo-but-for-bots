//! Bounded spill audits and the physical successor walk over Set mask packs.

use rusqlite::{params, OptionalExtension, Row};

use super::corrupt;
use crate::sqlite::{
    inventory::{read_plain_point, CommittedRead, InventoryPointProgress},
    mask_pack::{self, Key, Pack, Probe, WIDTH},
    PointKey, PointTable, Space, StoreError,
};

const KEY_BYTES: u64 = std::mem::size_of::<Key>() as u64;

macro_rules! successor {
    ($bound:literal) => {
        concat!(
            "SELECT space, octet_length(key), octet_length(value),
                CASE WHEN octet_length(key) = 26 AND ?1 >= 26 THEN key END,
                CASE WHEN octet_length(key) = 26 AND octet_length(value) = 36 AND ?1 >= 62
                     THEN value END
             FROM pigiron_set_mask_pack ",
            $bound,
            " ORDER BY space, key LIMIT 1"
        )
    };
}

const FIRST: &str = successor!("WHERE space >= ?2");
const AFTER: &str = successor!("WHERE (space, key) > (?2, ?3)");
const SPILL_WIDTH: &str =
    "SELECT octet_length(value) FROM pigiron_collection WHERE space = ?1 AND key = ?2";

pub(super) enum Position {
    Start,
    AfterRow(Key),
    Within { representative: Key, after_slot: u8 },
}

pub(super) enum PackStep {
    Deferred,
    Exhausted,
    Point {
        position: Position,
        key: PointKey,
        value: Vec<u8>,
    },
}

/// Audit a potential spill selected by the collection key-only successor.
/// The collection body is intentionally never read here.
pub(super) fn validate_spill(
    read: &mut CommittedRead<'_>,
    key: &PointKey,
    width: u64,
) -> Result<bool, StoreError> {
    let (representative, slot) =
        mask_pack::address(key).ok_or_else(|| corrupt("invalid packed Set mask spill address"))?;
    let pack = match mask_pack::probe(read.connection, representative, read.meter)? {
        Probe::Deferred => return Ok(false),
        Probe::Missing => return Err(corrupt("orphan packed Set mask spill")),
        Probe::Present(pack) => pack,
    };
    if pack.occupied() & (1 << slot) == 0 {
        return Err(corrupt("orphan packed Set mask spill"));
    }
    if !pack.is_escaped(slot) {
        return Err(corrupt("inline packed Set mask collides with spill"));
    }
    if width == 2 {
        return Err(corrupt("packed Set mask spill has inline width"));
    }
    Ok(true)
}

enum Representative {
    Deferred,
    Exhausted,
    Present(Key, Pack),
}

fn seek(read: &mut CommittedRead<'_>, after: Option<&Key>) -> Result<Representative, StoreError> {
    if !read.reserve(1, 17 + after.map_or(0, |_| KEY_BYTES)) {
        return Ok(Representative::Deferred);
    }
    let sql = if after.is_some() { AFTER } else { FIRST };
    let grant = i64::try_from(read.meter.remaining_bytes()).unwrap_or(i64::MAX);
    let row = read.meter.query(read.connection, sql, |statement| {
        let record = |row: &Row<'_>| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, u64>(1)?,
                row.get::<_, u64>(2)?,
                row.get::<_, Option<Key>>(3)?,
                row.get::<_, Option<[u8; WIDTH]>>(4)?,
            ))
        };
        match after {
            Some(key) => statement.query_row(params![grant, Space::Heap as u8, key], record),
            None => statement.query_row(params![grant, i64::MIN], record),
        }
        .optional()
    })?;
    let Some((space, key_width, body_width, key, body)) = row else {
        return Ok(Representative::Exhausted);
    };
    // SQL guarded both fields against a single combined byte grant.
    read.meter.work.logical_bytes +=
        KEY_BYTES * u64::from(key.is_some()) + WIDTH as u64 * u64::from(body.is_some());
    if space != Space::Heap as i64 || key_width != KEY_BYTES || body_width != WIDTH as u64 {
        return Err(corrupt("invalid packed Set mask row framing"));
    }
    let Some(key) = key else {
        return Ok(Representative::Deferred);
    };
    if !mask_pack::is_canonical(key) {
        return Err(corrupt("noncanonical packed Set mask key"));
    }
    let Some(body) = body else {
        return Ok(Representative::Deferred);
    };
    Ok(Representative::Present(key, Pack::decode(&key, &body)?))
}

pub(super) fn next(
    read: &mut CommittedRead<'_>,
    position: &Position,
) -> Result<PackStep, StoreError> {
    let (representative, pack, occupied) = match position {
        Position::Within {
            representative,
            after_slot,
        } => {
            if *after_slot >= 16 {
                return Err(corrupt("invalid packed Set mask continuation slot"));
            }
            let pack = match mask_pack::probe(read.connection, *representative, read.meter)? {
                Probe::Deferred => return Ok(PackStep::Deferred),
                Probe::Missing => return Err(corrupt("missing packed Set mask continuation row")),
                Probe::Present(pack) => pack,
            };
            let occupied = pack.occupied();
            let after = u16::MAX
                .checked_shl(u32::from(*after_slot) + 1)
                .unwrap_or(0);
            if !mask_pack::is_canonical(*representative)
                || occupied & (1 << *after_slot) == 0
                || occupied & after == 0
            {
                return Err(corrupt("inconsistent packed Set mask continuation"));
            }
            (*representative, pack, occupied & after)
        }
        Position::Start | Position::AfterRow(_) => {
            let after = match position {
                Position::AfterRow(key) => Some(key),
                _ => None,
            };
            match seek(read, after)? {
                Representative::Deferred => return Ok(PackStep::Deferred),
                Representative::Exhausted => return Ok(PackStep::Exhausted),
                Representative::Present(key, pack) => (key, pack, pack.occupied()),
            }
        }
    };

    // Account for the derived key and independent cursor before the body guard.
    if !read.reserve(0, (1 + KEY_BYTES) + (3 + KEY_BYTES)) {
        return Ok(PackStep::Deferred);
    }
    let slot = occupied.trailing_zeros() as usize;
    let key = mask_pack::logical_key(representative, slot);
    let position = if occupied.count_ones() == 1 {
        Position::AfterRow(representative)
    } else {
        Position::Within {
            representative,
            after_slot: slot as u8,
        }
    };
    let value = if pack.is_escaped(slot) {
        match read_plain_point(
            read.connection,
            PointTable::Collection,
            &key,
            read.meter,
            None,
            Some(2),
        )? {
            InventoryPointProgress::Deferred => return Ok(PackStep::Deferred),
            InventoryPointProgress::Missing => {
                return Err(corrupt("missing packed Set mask spill"))
            }
            InventoryPointProgress::Point(value) => value,
        }
    } else {
        if !read.reserve(1, 9 + KEY_BYTES) {
            return Ok(PackStep::Deferred);
        }
        let duplicate = read
            .meter
            .query(read.connection, SPILL_WIDTH, |statement| {
                statement
                    .query_row(params![Space::Heap as u8, key.key], |row| {
                        row.get::<_, u64>(0)
                    })
                    .optional()
            })?;
        if duplicate.is_some() {
            return Err(corrupt("inline packed Set mask collides with spill"));
        }
        if !read.reserve(0, 2) {
            return Ok(PackStep::Deferred);
        }
        pack.inline_value(slot).to_vec()
    };
    Ok(PackStep::Point {
        position,
        key,
        value,
    })
}

#[cfg(test)]
mod tests;
