//! Reversible SQLite-only packing of Set-mask point keys.

use std::collections::BTreeMap;
#[cfg(feature = "checkpoint-transfer")]
use std::collections::BTreeSet;

use rusqlite::OptionalExtension;

use super::inventory::{read_plain_point, InventoryPointProgress, Meter};
use super::{database_error, params, Change, Connection, PointKey, PointTable, Space, SqliteStore};
use crate::store::{problem, StoreError, StoreErrorKind};

pub(super) const SCHEMA: &str = "CREATE TABLE pigiron_set_mask_pack (
    space INTEGER NOT NULL CHECK (space = 1),
    key BLOB NOT NULL CHECK (length(key) = 26 AND substr(key, 1, 1) = X'1A'),
    value BLOB NOT NULL CHECK (length(value) = 36),
    PRIMARY KEY (space, key)
) STRICT, WITHOUT ROWID";
pub(super) const WIDTH: usize = 36;
const PACK_RECORD: &str = "SELECT octet_length(value),
    CASE WHEN ?3 AND octet_length(value) = 36 THEN value END
    FROM pigiron_set_mask_pack WHERE space = ?1 AND key = ?2";
const CACHE_ROWS: usize = 256;
pub(super) type Key = [u8; 26];

#[derive(Clone, Copy, Default, Eq, PartialEq)]
pub(super) struct Pack {
    inline: u16,
    escaped: u16,
    values: [[u8; 2]; 16],
}

#[derive(Default)]
pub(super) struct Cache(BTreeMap<Key, Pack>);

fn corrupt(message: &str) -> StoreError {
    problem(StoreErrorKind::Corrupt, message)
}

pub(super) fn is_packed_address(point: &PointKey) -> bool {
    address(point).is_some()
}

pub(super) fn address(point: &PointKey) -> Option<(Key, usize)> {
    if point.space != Space::Heap {
        return None;
    }
    address_key(point.key.as_slice().try_into().ok()?)
}

fn address_key(mut key: Key) -> Option<(Key, usize)> {
    if key[0] != 0x1a || key[1..9] == [0; 8] {
        return None;
    }
    let depth = key[17] as usize;
    let prefix = u64::from_be_bytes(key[18..].try_into().ok()?);
    if depth > 15 || prefix >> (4 * depth) != 0 {
        return None;
    }
    if prefix == 0 {
        key[17] = 0;
        Some((key, depth))
    } else {
        let slot = key[25] & 15;
        key[25] &= !15;
        Some((key, usize::from(slot)))
    }
}

pub(super) enum Probe {
    Deferred,
    Missing,
    Present(Pack),
}

pub(super) fn probe(
    connection: &Connection,
    key: Key,
    meter: &mut Meter,
) -> Result<Probe, StoreError> {
    if !meter.reserve_probe(9 + key.len() as u64) {
        return Ok(Probe::Deferred);
    }
    let fits = meter.remaining_bytes() >= WIDTH as u64;
    let row = meter.query(connection, PACK_RECORD, |statement| {
        statement
            .query_row(params![Space::Heap as u8, key, fits], |row| {
                Ok((row.get::<_, u64>(0)?, row.get::<_, Option<[u8; WIDTH]>>(1)?))
            })
            .optional()
    })?;
    let Some((width, data)) = row else {
        return Ok(Probe::Missing);
    };
    if width != WIDTH as u64 {
        return Err(corrupt("invalid packed Set mask width"));
    }
    let Some(data) = data else {
        return Ok(Probe::Deferred);
    };
    meter.work.logical_bytes += WIDTH as u64;
    Ok(Probe::Present(Pack::decode(&key, &data)?))
}

pub(super) fn read_committed_point(
    connection: &Connection,
    point: &PointKey,
    meter: &mut Meter,
    format_cap: Option<usize>,
) -> Result<InventoryPointProgress, StoreError> {
    use InventoryPointProgress::{Deferred, Missing, Point};

    let (key, slot) = address(point).expect("caller selected the packed address");
    let pack = match probe(connection, key, meter)? {
        Probe::Deferred => return Ok(Deferred),
        Probe::Missing => return Ok(Missing),
        Probe::Present(pack) => pack,
    };
    let bit = 1 << slot;
    if pack.escaped & bit != 0 {
        return match read_plain_point(
            connection,
            PointTable::Collection,
            point,
            meter,
            format_cap,
            Some(2),
        )? {
            Missing => Err(corrupt("invalid packed Set mask escape")),
            result => Ok(result),
        };
    }
    if pack.inline & bit == 0 {
        return Ok(Missing);
    }
    if let Some(cap) = format_cap.filter(|cap| *cap < 2) {
        if meter.remaining_bytes() >= cap as u64 {
            return Err(corrupt("point record exceeds encoded length bound"));
        }
        return Ok(Deferred);
    }
    if meter.remaining_bytes() < 2 {
        return Ok(Deferred);
    }
    meter.work.logical_bytes += 2;
    Ok(Point(pack.values[slot].to_vec()))
}

#[cfg(feature = "checkpoint-transfer")]
pub(super) fn is_packable(point: &PointKey) -> bool {
    address(point).is_some()
}

fn slot_key(mut key: Key, slot: usize) -> Key {
    if key[17] == 0 {
        key[17] = slot as u8;
    } else {
        key[25] |= slot as u8;
    }
    key
}

pub(super) fn logical_key(key: Key, slot: usize) -> PointKey {
    PointKey {
        space: Space::Heap,
        key: slot_key(key, slot).to_vec(),
    }
}

pub(super) fn is_canonical(key: Key) -> bool {
    address_key(key).is_some_and(|(candidate, slot)| slot == 0 && candidate == key)
        || key[17] != 0 && key[18..] == [0; 8] && address_key(slot_key(key, 1)) == Some((key, 1))
}

impl Pack {
    pub(super) fn occupied(&self) -> u16 {
        self.inline | self.escaped
    }

    pub(super) fn is_escaped(&self, slot: usize) -> bool {
        self.escaped & (1 << slot) != 0
    }

    pub(super) fn inline_value(&self, slot: usize) -> [u8; 2] {
        self.values[slot]
    }

    pub(super) fn decode(key: &Key, data: &[u8]) -> Result<Self, StoreError> {
        let data: &[u8; WIDTH] = data
            .try_into()
            .map_err(|_| corrupt("invalid packed Set mask width"))?;
        let inline = u16::from_be_bytes([data[0], data[1]]);
        let escaped = u16::from_be_bytes([data[2], data[3]]);
        let occupied = inline | escaped;
        if inline & escaped != 0
            || occupied == 0
            || key[17] != 0 && key[18..] == [0; 8] && occupied & 1 != 0
        {
            return Err(corrupt("invalid packed Set mask slots"));
        }
        let mut values = [[0; 2]; 16];
        for (slot, value) in values.iter_mut().enumerate() {
            let offset = 4 + 2 * slot;
            *value = [data[offset], data[offset + 1]];
            if inline & (1 << slot) == 0 && *value != [0; 2] {
                return Err(corrupt("nonzero padding in a packed Set mask"));
            }
        }
        Ok(Self {
            inline,
            escaped,
            values,
        })
    }

    fn encode(self) -> [u8; WIDTH] {
        let mut data = [0; WIDTH];
        data[..2].copy_from_slice(&self.inline.to_be_bytes());
        data[2..4].copy_from_slice(&self.escaped.to_be_bytes());
        for (slot, value) in self.values.iter().enumerate() {
            let offset = 4 + 2 * slot;
            data[offset..offset + 2].copy_from_slice(value);
        }
        data
    }
}

impl Cache {
    fn insert(&mut self, key: Key, pack: Pack) {
        if self.0.len() == CACHE_ROWS && !self.0.contains_key(&key) {
            self.0.clear();
        }
        self.0.insert(key, pack);
    }

    fn get(
        &mut self,
        store: &SqliteStore,
        connection: &Connection,
        key: Key,
    ) -> Result<Pack, StoreError> {
        if let Some(pack) = self.0.get(&key) {
            return Ok(*pack);
        }
        let mut statement = connection
            .prepare_cached(
                "SELECT CASE WHEN length(value) = 36 THEN value END
            FROM pigiron_set_mask_pack WHERE space = ?1 AND key = ?2",
            )
            .map_err(database_error)?;
        let result = statement
            .query_row(params![Space::Heap as u8, key], |row| {
                row.get::<_, Option<[u8; WIDTH]>>(0)
            })
            .optional();
        store.note_statement(&statement);
        let pack = match result.map_err(database_error)? {
            Some(Some(data)) => Pack::decode(&key, &data)?,
            Some(None) => return Err(corrupt("invalid packed Set mask width")),
            None => Pack::default(),
        };
        self.insert(key, pack);
        Ok(pack)
    }

    pub(super) fn read(
        &mut self,
        store: &SqliteStore,
        connection: &Connection,
        point: &PointKey,
        max: Option<usize>,
    ) -> Result<Option<Vec<u8>>, StoreError> {
        let Some((key, slot)) = address(point) else {
            return store.read_plain_record(connection, point, max);
        };
        let pack = self.get(store, connection, key)?;
        if pack.escaped & (1 << slot) != 0 {
            return match store.read_plain_record(connection, point, max)? {
                Some(value) if value.len() != 2 => Ok(Some(value)),
                _ => Err(corrupt("invalid packed Set mask escape")),
            };
        }
        let hit = pack.inline & (1 << slot) != 0;
        let fits = max.is_none_or(|max| max >= 2);
        store.note_read_access(
            u64::from(hit),
            1 + point.key.len() + 2 * usize::from(hit && fits),
        );
        if hit && !fits {
            return Err(corrupt("point record exceeds encoded length bound"));
        }
        Ok(hit.then(|| pack.values[slot].to_vec()))
    }

    pub(super) fn stage(
        &mut self,
        store: &SqliteStore,
        connection: &Connection,
        changes: &[Change],
    ) -> Result<(), StoreError> {
        let mut dirty = BTreeMap::new();
        for change in changes {
            let (point, value) = match change {
                Change::Put(point, value) => (point, Some(value.as_slice())),
                Change::Delete(point) => (point, None),
            };
            let Some((key, slot)) = address(point) else {
                super::SqliteGroup::stage_plain(store, connection, change)?;
                continue;
            };
            if dirty.len() == CACHE_ROWS && !dirty.contains_key(&key) {
                self.flush(store, connection, std::mem::take(&mut dirty))?;
            }
            let pack = match dirty.entry(key) {
                std::collections::btree_map::Entry::Occupied(entry) => entry.into_mut(),
                std::collections::btree_map::Entry::Vacant(entry) => {
                    entry.insert(self.get(store, connection, key)?)
                }
            };
            let bit = 1 << slot;
            let occupied = (pack.inline | pack.escaped) & bit != 0;
            let escaped = pack.escaped & bit != 0;
            pack.inline &= !bit;
            pack.escaped &= !bit;
            pack.values[slot] = [0; 2];
            match value {
                Some([a, b]) => {
                    pack.inline |= bit;
                    pack.values[slot] = [*a, *b];
                    if escaped {
                        self.delete_escape(store, connection, point)?;
                    }
                }
                Some(value) => {
                    pack.escaped |= bit;
                    let mut statement = connection
                        .prepare_cached(PointTable::Collection.put())
                        .map_err(database_error)?;
                    let result = statement.execute(params![Space::Heap as u8, point.key, value]);
                    store.note_statement(&statement);
                    result.map_err(database_error)?;
                }
                None if escaped => self.delete_escape(store, connection, point)?,
                None => {}
            }
            store.note_write(
                usize::from(occupied || value.is_some()),
                (point.key.len() + value.map_or(0, <[u8]>::len)) as u64,
            );
        }
        self.flush(store, connection, dirty)
    }

    fn delete_escape(
        &self,
        store: &SqliteStore,
        connection: &Connection,
        point: &PointKey,
    ) -> Result<(), StoreError> {
        let mut statement = connection
            .prepare_cached(PointTable::Collection.delete())
            .map_err(database_error)?;
        let result = statement.execute(params![Space::Heap as u8, point.key]);
        store.note_statement(&statement);
        if result.map_err(database_error)? != 1 {
            return Err(corrupt("missing packed Set mask escape"));
        }
        Ok(())
    }

    fn flush(
        &mut self,
        store: &SqliteStore,
        connection: &Connection,
        dirty: BTreeMap<Key, Pack>,
    ) -> Result<(), StoreError> {
        for (key, pack) in dirty {
            if self.0.get(&key) == Some(&pack) {
                continue;
            }
            if pack.inline | pack.escaped == 0 {
                let mut statement = connection
                    .prepare_cached(
                        "DELETE FROM pigiron_set_mask_pack WHERE space = ?1 AND key = ?2",
                    )
                    .map_err(database_error)?;
                let result = statement.execute(params![Space::Heap as u8, key]);
                store.note_statement(&statement);
                result.map_err(database_error)?;
            } else {
                let mut statement = connection
                    .prepare_cached(
                        "INSERT INTO pigiron_set_mask_pack VALUES (?1, ?2, ?3)
                    ON CONFLICT (space, key) DO UPDATE SET value = excluded.value",
                    )
                    .map_err(database_error)?;
                let result = statement.execute(params![Space::Heap as u8, key, pack.encode()]);
                store.note_statement(&statement);
                result.map_err(database_error)?;
            }
            self.insert(key, pack);
        }
        Ok(())
    }
}

#[cfg(feature = "checkpoint-transfer")]
pub(super) fn expand(
    connection: &Connection,
    points: &mut BTreeMap<PointKey, Vec<u8>>,
) -> Result<(), StoreError> {
    let mut statement = connection
        .prepare(
            "SELECT key, CASE WHEN length(value) = 36 THEN value END
        FROM pigiron_set_mask_pack",
        )
        .map_err(database_error)?;
    let mut rows = statement.query([]).map_err(database_error)?;
    let mut escapes = BTreeSet::new();
    while let Some(row) = rows.next().map_err(database_error)? {
        let key: Key = row.get(0).map_err(database_error)?;
        let data: Option<[u8; WIDTH]> = row.get(1).map_err(database_error)?;
        let data = data.ok_or_else(|| corrupt("invalid packed Set mask width"))?;
        if !is_canonical(key) {
            return Err(corrupt("noncanonical packed Set mask key"));
        }
        let pack = Pack::decode(&key, &data)?;
        for slot in 0..16 {
            let bit = 1 << slot;
            if pack.escaped & bit != 0 {
                let point = logical_key(key, slot);
                if points.get(&point).is_none_or(|value| value.len() == 2) {
                    return Err(corrupt("invalid packed Set mask escape"));
                }
                escapes.insert(point);
            }
        }
        for slot in 0..16 {
            if pack.inline & (1 << slot) != 0 {
                let point = logical_key(key, slot);
                if points
                    .insert(point.clone(), pack.values[slot].to_vec())
                    .is_some()
                {
                    return Err(corrupt("duplicate packed Set mask"));
                }
                escapes.insert(point);
            }
        }
    }
    if points
        .keys()
        .any(|point| address(point).is_some() && !escapes.contains(point))
    {
        return Err(corrupt("orphan packed Set mask escape"));
    }
    Ok(())
}
