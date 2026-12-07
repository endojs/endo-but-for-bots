//! Transaction-scoped sparse Array rows for the indexed publication trial.
//!
//! Callers select the format and own the publication transaction. The array
//! layout has no open-time inventory or implicit schema conversion.

use std::{cell::Cell, cmp::Ordering, collections::BTreeMap};

use ironhorse_snapshot::image::{same_stored_array_item, ArrayImage};
use ironhorse_snapshot::store::{StoredArrayHeader as Header, StoredArrayPoint as Point};
use ironhorse_snapshot::{decode_slot, encode_slot, SnapshotError, StoreError, SLOT_RECORD_BYTES};
use ironhorse_vm::{
    indexed_array::IndexedArrayHeader, value::SLOTS_PER_PAGE, Kind, Payload, Slot, SlotIndex,
};
use rusqlite::{
    params, types::ValueRef, Connection, OptionalExtension, Statement, StatementStatus, Transaction,
};

use super::{
    sql_err,
    trial_map::{ArrayReadCounts, TrialReadCounts},
};

pub(crate) type ReadMeter = Cell<TrialReadCounts>;

fn record(meter: &ReadMeter, change: impl FnOnce(&mut ArrayReadCounts)) {
    let mut counts = meter.get();
    change(&mut counts.array);
    meter.set(counts);
}

fn measured<T>(
    meter: &ReadMeter,
    statement: &mut Statement<'_>,
    query: impl FnOnce(&mut Statement<'_>) -> Result<T, StoreError>,
) -> Result<T, StoreError> {
    // Cached statements retain these counters across queries.
    statement.reset_status(StatementStatus::VmStep);
    statement.reset_status(StatementStatus::FullscanStep);
    let result = query(statement);
    record(meter, |counts| {
        counts.vm_steps += statement.get_status(StatementStatus::VmStep) as u64;
        counts.full_scan_steps += statement.get_status(StatementStatus::FullscanStep) as u64;
    });
    result
}

const VERSION_KEY: &str = "native-publication:indexed-arrays:version";
const VERSION: &[u8] = &[1];
const _: () = assert!(SLOT_RECORD_BYTES == 20 && SLOTS_PER_PAGE == 256);
const HEADERS: &str = "CREATE TABLE indexed_array_header (
    owner INTEGER PRIMARY KEY CHECK(owner >= 0 AND owner < 4294967295),
    length INTEGER NOT NULL CHECK(length BETWEEN 0 AND 4294967295),
    item_count INTEGER NOT NULL CHECK(item_count BETWEEN 0 AND length),
    attributed_count INTEGER NOT NULL CHECK(attributed_count BETWEEN 0 AND item_count)
)";
const ITEMS: &str = "CREATE TABLE indexed_array_item (
    owner INTEGER NOT NULL REFERENCES indexed_array_header(owner),
    idx INTEGER NOT NULL CHECK(idx >= 0 AND idx < 4294967295),
    record BLOB NOT NULL CHECK(typeof(record) = 'blob' AND length(record) = 20),
    attributed INTEGER NOT NULL CHECK(attributed IN (0, 1)),
    target_page INTEGER CHECK(target_page >= 0 AND target_page < 16777216),
    PRIMARY KEY(owner, idx)
) WITHOUT ROWID";
const TARGETS: &str = "CREATE TABLE indexed_array_ref (
    owner INTEGER NOT NULL REFERENCES indexed_array_header(owner),
    target_page INTEGER NOT NULL CHECK(target_page >= 0 AND target_page < 16777216),
    refs INTEGER NOT NULL CHECK(refs BETWEEN 1 AND 4294967295),
    PRIMARY KEY(owner, target_page)
) WITHOUT ROWID";

fn corrupt(reason: &'static str) -> StoreError {
    StoreError::Snapshot(SnapshotError::Corrupt(reason))
}

pub(crate) fn install(tx: &Transaction<'_>) -> Result<(), StoreError> {
    tx.execute_batch(&format!("{HEADERS}; {ITEMS}; {TARGETS};"))
        .map_err(sql_err)?;
    tx.execute(
        "INSERT INTO meta (key, value) VALUES (?1, ?2)",
        params![VERSION_KEY, VERSION],
    )
    .map_err(sql_err)?;
    Ok(())
}

pub(crate) fn check_layout(conn: &Connection) -> Result<(), StoreError> {
    let version_ok: bool = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM meta WHERE key = ?1 AND value = ?2)",
            params![VERSION_KEY, VERSION],
            |row| row.get(0),
        )
        .map_err(sql_err)?;
    if !version_ok {
        return Err(StoreError::Unsupported("indexed Array version"));
    }
    for (name, sql) in [
        ("indexed_array_header", HEADERS),
        ("indexed_array_item", ITEMS),
        ("indexed_array_ref", TARGETS),
    ] {
        let exists: bool = conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE name = ?1 AND sql = ?2)",
                params![name, sql],
                |row| row.get(0),
            )
            .map_err(sql_err)?;
        if !exists {
            return Err(StoreError::Unsupported("indexed Array layout"));
        }
    }
    Ok(())
}

/// Maintain the projection from an admitted canonical ARRY transition.
/// The caller excludes arguments-object owners and owns the transaction.
pub(crate) fn apply_delta(
    tx: &Transaction<'_>,
    meter: &ReadMeter,
    previous: &[ArrayImage],
    next: &[ArrayImage],
) -> Result<(), StoreError> {
    check_order(previous)?;
    check_order(next)?;

    let (mut old, mut new) = (previous.iter().peekable(), next.iter().peekable());
    while let (Some(before), Some(after)) = (old.peek(), new.peek()) {
        match before.owner.cmp(&after.owner) {
            Ordering::Less => delete_owner(tx, old.next().unwrap().owner)?,
            Ordering::Greater => insert_array(tx, meter, new.next().unwrap())?,
            Ordering::Equal => update_array(tx, meter, old.next().unwrap(), new.next().unwrap())?,
        }
    }
    for before in old {
        delete_owner(tx, before.owner)?;
    }
    for after in new {
        insert_array(tx, meter, after)?;
    }
    Ok(())
}

fn check_order(arrays: &[ArrayImage]) -> Result<(), StoreError> {
    if arrays.windows(2).any(|pair| pair[0].owner >= pair[1].owner) {
        return Err(corrupt("indexed Array owner order"));
    }
    for array in arrays {
        if array.items.windows(2).any(|pair| pair[0].0 >= pair[1].0) {
            return Err(corrupt("indexed Array item order"));
        }
        if array
            .items
            .last()
            .is_some_and(|(index, _)| *index >= array.length)
        {
            return Err(corrupt("indexed Array item index"));
        }
    }
    Ok(())
}

fn insert_array(
    tx: &Transaction<'_>,
    meter: &ReadMeter,
    array: &ArrayImage,
) -> Result<(), StoreError> {
    insert_owner(tx, array.owner, array.length)?;
    for &(index, slot) in &array.items {
        put_item(tx, meter, array.owner, index, slot)?;
    }
    Ok(())
}

fn update_array(
    tx: &Transaction<'_>,
    meter: &ReadMeter,
    previous: &ArrayImage,
    next: &ArrayImage,
) -> Result<(), StoreError> {
    let owner = next.owner;
    if previous.length != next.length {
        resize(tx, meter, owner, next.length)?;
    }
    let previous = previous
        .items
        .iter()
        .take_while(|(idx, _)| *idx < next.length);
    let (mut old, mut new) = (previous.peekable(), next.items.iter().peekable());
    while let (Some((before_index, before)), Some((after_index, after))) = (old.peek(), new.peek())
    {
        match before_index.cmp(after_index) {
            Ordering::Less => {
                delete_item(tx, meter, owner, *before_index)?;
                old.next();
            }
            Ordering::Greater => {
                put_item(tx, meter, owner, *after_index, *after)?;
                new.next();
            }
            Ordering::Equal => {
                if !same_stored_array_item(before, after) {
                    put_item(tx, meter, owner, *after_index, *after)?;
                }
                old.next();
                new.next();
            }
        }
    }
    for &(index, _) in old {
        delete_item(tx, meter, owner, index)?;
    }
    for &(index, slot) in new {
        put_item(tx, meter, owner, index, slot)?;
    }
    Ok(())
}

/// Fixed-width scalar lookup. The variable-size GC summary is separate.
pub(crate) fn read_header(
    conn: &Connection,
    meter: &ReadMeter,
    owner: u32,
) -> Result<Option<Header>, StoreError> {
    let mut statement = conn.prepare_cached(HEADER_QUERY).map_err(sql_err)?;
    record(meter, |counts| counts.scalar_queries += 1);
    measured(meter, &mut statement, |stmt| {
        query_header(stmt, meter, owner)
    })
}

const HEADER_QUERY: &str =
    "SELECT length, item_count, attributed_count FROM indexed_array_header WHERE owner = ?1";

fn query_header(
    statement: &mut rusqlite::Statement<'_>,
    meter: &ReadMeter,
    owner: u32,
) -> Result<Option<Header>, StoreError> {
    statement
        .query_row([owner], |row| {
            record(meter, |counts| {
                counts.header_rows += 1;
                counts.logical_bytes += 12;
            });
            Ok(Header {
                owner,
                length: row.get(0)?,
                item_count: row.get(1)?,
                attributed_count: row.get(2)?,
            })
        })
        .optional()
        .map_err(sql_err)
}

const POINT_QUERY: &str = "SELECT h.length, i.record
    FROM indexed_array_header h
    LEFT JOIN indexed_array_item i ON i.owner = h.owner AND i.idx = ?2 AND i.idx < h.length
    WHERE h.owner = ?1";

pub(crate) fn read_point(
    conn: &Connection,
    meter: &ReadMeter,
    owner: u32,
    index: u32,
) -> Result<Point, StoreError> {
    let mut statement = conn.prepare_cached(POINT_QUERY).map_err(sql_err)?;
    record(meter, |counts| counts.scalar_queries += 1);
    measured(meter, &mut statement, |stmt| {
        query_point(stmt, meter, owner, index)
    })
}

fn query_point(
    statement: &mut rusqlite::Statement<'_>,
    meter: &ReadMeter,
    owner: u32,
    index: u32,
) -> Result<Point, StoreError> {
    let mut rows = statement.query(params![owner, index]).map_err(sql_err)?;
    let Some(row) = rows.next().map_err(sql_err)? else {
        return Ok(Point::AbsentOwner);
    };
    record(meter, |counts| {
        counts.header_rows += 1;
        counts.logical_bytes += 4;
    });
    let length: u32 = row.get(0).map_err(sql_err)?;
    if index >= length {
        return Ok(Point::OutsideLength);
    }
    match row.get_ref(1).map_err(sql_err)? {
        ValueRef::Null => Ok(Point::Hole),
        value => {
            record(meter, |counts| {
                counts.item_rows += 1;
                counts.logical_bytes += value.as_blob().map_or(0, |bytes| bytes.len() as u64);
            });
            Ok(Point::Present(decode_record(value)?))
        }
    }
}

fn decode_record(value: ValueRef<'_>) -> Result<Slot, StoreError> {
    let bytes = value.as_blob().map_err(|_| corrupt("indexed Array item"))?;
    if bytes.len() != SLOT_RECORD_BYTES {
        return Err(corrupt("indexed Array item width"));
    }
    let slot = decode_slot(bytes).map_err(|_| corrupt("indexed Array item"))?;
    validate_item(slot)?;
    Ok(slot)
}

fn validate_item(slot: Slot) -> Result<(), StoreError> {
    let value_shape = match (slot.kind, slot.value) {
        (Kind::Undefined | Kind::Null, Payload::None)
        | (Kind::Boolean, Payload::Boolean(_))
        | (Kind::Integer, Payload::Integer(_))
        | (Kind::Number, Payload::Number(_))
        | (Kind::String, Payload::String(_))
        | (Kind::BigInt, Payload::BigInt(_)) => true,
        (Kind::Reference | Kind::Symbol, Payload::Reference(target)) => target != SlotIndex::NULL,
        _ => false,
    };
    if !value_shape || slot.id != 0 || slot.next != SlotIndex::NULL {
        return Err(corrupt("indexed Array compact item shape"));
    }
    Ok(())
}

pub(crate) fn read_items(
    conn: &Connection,
    meter: &ReadMeter,
    owner: u32,
) -> Result<Option<Vec<(u32, Slot)>>, StoreError> {
    let Some(header) = read_header(conn, meter, owner)? else {
        return Ok(None);
    };
    let mut statement = conn
        .prepare_cached("SELECT idx, record FROM indexed_array_item WHERE owner = ?1 ORDER BY idx")
        .map_err(sql_err)?;
    let mut items = Vec::new();
    let mut attributed_count = 0;
    let mut refs_by_page = BTreeMap::<u32, u32>::new();
    record(meter, |counts| counts.owner_queries += 1);
    measured(meter, &mut statement, |statement| {
        let mut rows = statement.query([owner]).map_err(sql_err)?;
        while let Some(row) = rows.next().map_err(sql_err)? {
            let value = row.get_ref(1).map_err(sql_err)?;
            record(meter, |counts| {
                counts.item_rows += 1;
                counts.logical_bytes += 4 + value.as_blob().map_or(0, |bytes| bytes.len() as u64);
            });
            let index: u32 = row.get(0).map_err(sql_err)?;
            if index >= header.length || items.len() == header.item_count as usize {
                return Err(corrupt("indexed Array inventory"));
            }
            let slot = decode_record(value)?;
            attributed_count += u32::from(slot.flag != 0);
            if let Some(page) = reference_page(slot) {
                *refs_by_page.entry(page).or_default() += 1;
            }
            items.push((index, slot));
        }
        Ok(())
    })?;
    if items.len() != header.item_count as usize || attributed_count != header.attributed_count {
        return Err(corrupt("indexed Array inventory"));
    }
    if refs_by_page
        .into_iter()
        .ne(read_refs_by_page(conn, meter, owner)?)
    {
        return Err(corrupt("indexed Array reference summary"));
    }
    Ok(Some(items))
}

pub(crate) fn read_refs_by_page(
    conn: &Connection,
    meter: &ReadMeter,
    owner: u32,
) -> Result<Vec<(u32, u32)>, StoreError> {
    let mut statement = conn
        .prepare_cached(
            "SELECT target_page, refs FROM indexed_array_ref
             WHERE owner = ?1 ORDER BY target_page",
        )
        .map_err(sql_err)?;
    record(meter, |counts| counts.owner_queries += 1);
    measured(meter, &mut statement, |statement| {
        let targets = statement
            .query_map([owner], |row| {
                record(meter, |counts| {
                    counts.reference_rows += 1;
                    counts.logical_bytes += 8;
                });
                Ok((row.get(0)?, row.get(1)?))
            })
            .map_err(sql_err)?
            .collect::<Result<_, _>>()
            .map_err(sql_err)?;
        Ok(targets)
    })
}

/// Restore the VM's current owner directory with two ordered metadata scans.
/// The scalar point path does not call this or visit any other owner.
pub(crate) fn restore_headers(
    conn: &Connection,
    meter: &ReadMeter,
) -> Result<Vec<IndexedArrayHeader>, StoreError> {
    let mut headers = conn
        .prepare_cached(
            "SELECT owner, length, item_count, attributed_count
             FROM indexed_array_header ORDER BY owner",
        )
        .map_err(sql_err)?;
    let mut references = conn
        .prepare_cached(
            "SELECT owner, target_page, refs FROM indexed_array_ref ORDER BY owner, target_page",
        )
        .map_err(sql_err)?;
    record(meter, |counts| counts.directory_queries += 2);
    measured(meter, &mut headers, |headers| {
        measured(meter, &mut references, |references| {
            let mut headers = headers.query([]).map_err(sql_err)?;
            let mut references = references.query([]).map_err(sql_err)?;
            let mut next_reference = || -> Result<Option<(u32, u32, u32)>, StoreError> {
                let Some(row) = references.next().map_err(sql_err)? else {
                    return Ok(None);
                };
                record(meter, |counts| {
                    counts.reference_rows += 1;
                    counts.logical_bytes += 12;
                });
                Ok(Some((
                    row.get(0).map_err(sql_err)?,
                    row.get(1).map_err(sql_err)?,
                    row.get(2).map_err(sql_err)?,
                )))
            };
            let mut reference = next_reference()?;
            let mut result = Vec::new();
            while let Some(row) = headers.next().map_err(sql_err)? {
                record(meter, |counts| {
                    counts.header_rows += 1;
                    counts.logical_bytes += 16;
                });
                let owner = row.get(0).map_err(sql_err)?;
                let length = row.get(1).map_err(sql_err)?;
                let item_count = row.get(2).map_err(sql_err)?;
                let attributed_count = row.get(3).map_err(sql_err)?;
                let mut refs_by_page = Vec::new();
                let mut ref_count = 0_u32;
                while let Some((edge_owner, page, count)) = reference {
                    match edge_owner.cmp(&owner) {
                        Ordering::Less => return Err(corrupt("indexed Array reference owner")),
                        Ordering::Equal => {
                            ref_count = ref_count
                                .checked_add(count)
                                .filter(|&total| total <= item_count)
                                .ok_or_else(|| corrupt("indexed Array reference count"))?;
                            refs_by_page.push((page, count));
                            reference = next_reference()?;
                        }
                        Ordering::Greater => break,
                    }
                }
                result.push(IndexedArrayHeader {
                    owner,
                    length,
                    item_count,
                    attributed_count,
                    refs_by_page,
                });
            }
            if reference.is_some() {
                return Err(corrupt("indexed Array reference owner"));
            }
            Ok(result)
        })
    })
}

pub(crate) fn insert_owner(
    tx: &Transaction<'_>,
    owner: u32,
    length: u32,
) -> Result<(), StoreError> {
    tx.execute(
        "INSERT INTO indexed_array_header (owner, length, item_count, attributed_count)
         VALUES (?1, ?2, 0, 0)",
        params![owner, length],
    )
    .map_err(sql_err)?;
    Ok(())
}

pub(crate) fn put_item(
    tx: &Transaction<'_>,
    meter: &ReadMeter,
    owner: u32,
    index: u32,
    slot: Slot,
) -> Result<(), StoreError> {
    validate_item(slot)?;
    let previous = match read_point(tx, meter, owner, index)? {
        Point::Present(old) => Some(old),
        Point::Hole => None,
        Point::AbsentOwner => return Err(StoreError::MissingRow("indexed Array owner", owner)),
        Point::OutsideLength => return Err(corrupt("indexed Array item index")),
    };
    let mut bytes = Vec::with_capacity(SLOT_RECORD_BYTES);
    encode_slot(&slot, &mut bytes);
    let target = reference_page(slot);
    let attributed = i32::from(slot.flag != 0);
    tx.execute(
        "INSERT INTO indexed_array_item (owner, idx, record, attributed, target_page)
         VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT(owner, idx) DO UPDATE SET
           record = excluded.record, attributed = excluded.attributed,
           target_page = excluded.target_page",
        params![owner, index, bytes, attributed, target],
    )
    .map_err(sql_err)?;
    change_counts(
        tx,
        owner,
        i64::from(previous.is_none()),
        i64::from(attributed) - i64::from(previous.is_some_and(|old| old.flag != 0)),
    )?;
    let previous_target = previous.and_then(reference_page);
    if previous_target != target {
        if let Some(page) = previous_target {
            remove_refs(tx, owner, page, 1)?;
        }
        if let Some(page) = target {
            tx.execute(
                "INSERT INTO indexed_array_ref (owner, target_page, refs) VALUES (?1, ?2, 1)
                 ON CONFLICT(owner, target_page) DO UPDATE SET refs = refs + 1",
                params![owner, page],
            )
            .map_err(sql_err)?;
        }
    }
    Ok(())
}

/// Incremental mutation, available to a publication write set.
pub(crate) fn delete_item(
    tx: &Transaction<'_>,
    meter: &ReadMeter,
    owner: u32,
    index: u32,
) -> Result<(), StoreError> {
    let previous = match read_point(tx, meter, owner, index)? {
        Point::Present(old) => old,
        Point::Hole | Point::OutsideLength => return Ok(()),
        Point::AbsentOwner => return Err(StoreError::MissingRow("indexed Array owner", owner)),
    };
    tx.execute(
        "DELETE FROM indexed_array_item WHERE owner = ?1 AND idx = ?2",
        params![owner, index],
    )
    .map_err(sql_err)?;
    change_counts(tx, owner, -1, -i64::from(previous.flag != 0))?;
    if let Some(page) = reference_page(previous) {
        remove_refs(tx, owner, page, 1)?;
    }
    Ok(())
}

fn reference_page(slot: Slot) -> Option<u32> {
    let mut page = None;
    slot.each_ref_slot(|reference| page = Some(reference.0 / SLOTS_PER_PAGE));
    page
}

fn remove_refs(tx: &Transaction<'_>, owner: u32, page: u32, count: u32) -> Result<(), StoreError> {
    if tx
        .execute(
            "UPDATE indexed_array_ref SET refs = refs - ?3
             WHERE owner = ?1 AND target_page = ?2 AND refs > ?3",
            params![owner, page, count],
        )
        .map_err(sql_err)?
        == 0
        && tx
            .execute(
                "DELETE FROM indexed_array_ref
                 WHERE owner = ?1 AND target_page = ?2 AND refs = ?3",
                params![owner, page, count],
            )
            .map_err(sql_err)?
            == 0
    {
        return Err(corrupt("indexed Array reference count"));
    }
    Ok(())
}

fn change_counts(
    tx: &Transaction<'_>,
    owner: u32,
    item_delta: i64,
    attributed_delta: i64,
) -> Result<(), StoreError> {
    if item_delta == 0 && attributed_delta == 0 {
        return Ok(());
    }
    tx.execute(
        "UPDATE indexed_array_header SET
           item_count = item_count + ?2, attributed_count = attributed_count + ?3
         WHERE owner = ?1",
        params![owner, item_delta, attributed_delta],
    )
    .map_err(sql_err)?;
    Ok(())
}

/// Apply an admitted length change. JS descriptor checks belong to the
/// caller's verifier; all discarded sparse rows are removed in its transaction.
pub(crate) fn resize(
    tx: &Transaction<'_>,
    meter: &ReadMeter,
    owner: u32,
    length: u32,
) -> Result<(), StoreError> {
    let old = read_header(tx, meter, owner)?
        .ok_or(StoreError::MissingRow("indexed Array owner", owner))?;
    let (removed, attributed) = if length < old.length {
        let mut count_items = tx
            .prepare_cached(
                "SELECT count(*), coalesce(sum(attributed), 0) FROM indexed_array_item
             WHERE owner = ?1 AND idx >= ?2",
            )
            .map_err(sql_err)?;
        record(meter, |counts| counts.aggregate_queries += 1);
        let counts: (i64, i64) = measured(meter, &mut count_items, |statement| {
            let counts: (u32, i64) = statement
                .query_row(params![owner, length], |row| Ok((row.get(0)?, row.get(1)?)))
                .map_err(sql_err)?;
            record(meter, |metrics| {
                metrics.aggregate_items += u64::from(counts.0)
            });
            Ok((i64::from(counts.0), counts.1))
        })?;
        let mut statement = tx
            .prepare_cached(
                "SELECT target_page, count(*) FROM indexed_array_item
                 WHERE owner = ?1 AND idx >= ?2 AND target_page IS NOT NULL
                 GROUP BY target_page",
            )
            .map_err(sql_err)?;
        record(meter, |counts| counts.aggregate_queries += 1);
        measured(meter, &mut statement, |statement| {
            let targets = statement
                .query_map(params![owner, length], |row| Ok((row.get(0)?, row.get(1)?)))
                .map_err(sql_err)?;
            for target in targets {
                let (page, count) = target.map_err(sql_err)?;
                record(meter, |metrics| metrics.aggregate_items += u64::from(count));
                remove_refs(tx, owner, page, count)?;
            }
            Ok(())
        })?;
        tx.execute(
            "DELETE FROM indexed_array_item WHERE owner = ?1 AND idx >= ?2",
            params![owner, length],
        )
        .map_err(sql_err)?;
        counts
    } else {
        (0, 0)
    };
    tx.execute(
        "UPDATE indexed_array_header SET length = ?2,
           item_count = item_count - ?3, attributed_count = attributed_count - ?4
         WHERE owner = ?1",
        params![owner, length, removed, attributed],
    )
    .map_err(sql_err)?;
    Ok(())
}

/// Remove an admitted owner and all of its sparse state atomically.
pub(crate) fn delete_owner(tx: &Transaction<'_>, owner: u32) -> Result<(), StoreError> {
    tx.execute("DELETE FROM indexed_array_item WHERE owner = ?1", [owner])
        .map_err(sql_err)?;
    tx.execute("DELETE FROM indexed_array_ref WHERE owner = ?1", [owner])
        .map_err(sql_err)?;
    tx.execute("DELETE FROM indexed_array_header WHERE owner = ?1", [owner])
        .map_err(sql_err)?;
    Ok(())
}

#[cfg(test)]
#[path = "../tests/common/mod.rs"]
mod common;

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::StatementStatus;

    fn connection(path: &std::path::Path) -> Connection {
        let conn = Connection::open(path).unwrap();
        conn.execute_batch("PRAGMA foreign_keys=ON;").unwrap();
        conn
    }

    fn fresh(path: &std::path::Path) -> Connection {
        let mut conn = connection(path);
        let tx = conn.transaction().unwrap();
        crate::SqliteHeapStore::create_heap_layout(&tx).unwrap();
        install(&tx).unwrap();
        tx.commit().unwrap();
        conn
    }

    fn reference(index: u32) -> Slot {
        Slot::of(Kind::Reference, Payload::Reference(SlotIndex(index)))
    }

    #[test]
    fn exact_slot_batch_preserves_scalar_order_repeats_and_missing_records() {
        use crate::{array_publication_signature, SqliteHeapStore};
        use ironhorse_snapshot::machine::{begin_store_session, bootstrap_mutable_publication};
        use ironhorse_snapshot::store::MemoryStore;
        use ironhorse_snapshot::HeapStore;
        use ironhorse_vm::{parse_symbols, value::RESTORE_SLOT_BATCH, Interp};

        let scratch = common::TempDir::new("exact-slot-batch-contract");
        let profile = [0x77; 32];
        let signature = array_publication_signature(profile);
        let (code, names) = ironhorse_compile::compile_atoms(
            "lockdown(); var m = new Map(); m.set(1, 41); var retained = [19];",
        )
        .unwrap();
        let seed = || {
            let mut vm = Interp::new();
            vm.link_intrinsics(&parse_symbols(&names));
            assert!(vm.run(&code).completed);
            vm
        };
        let mut sqlite =
            SqliteHeapStore::create_array_publication(&scratch.join("array.sqlite"), profile)
                .unwrap();
        bootstrap_mutable_publication(seed(), &signature, &mut sqlite, profile, b"initial")
            .unwrap();
        let mut memory = MemoryStore::new();
        begin_store_session(seed(), &signature, &mut memory)
            .map_err(|(_, error)| error)
            .unwrap();
        let end = memory.manifest().unwrap().slot_count;
        assert_eq!(sqlite.manifest().unwrap().slot_count, end);
        assert!(end as usize > RESTORE_SLOT_BATCH);
        let oversized: Vec<_> = (0..=RESTORE_SLOT_BATCH as u32).collect();
        for request in [
            &[][..],
            &[0],
            &[0, 2, 4],
            &[4, 0, 2],
            &[4, 4, 5],
            oversized.as_slice(),
        ] {
            assert_eq!(
                sqlite.read_slot_records(request).unwrap(),
                memory.read_slot_records(request).unwrap(),
                "{request:?}",
            );
        }
        for (request, first_missing) in [
            ([0, end, end + 1], end),
            ([end + 1, end, 0], end + 1),
            ([0, end, end], end),
        ] {
            for store in [&sqlite as &dyn HeapStore, &memory] {
                assert!(matches!(
                    store.read_slot_records(&request),
                    Err(StoreError::MissingRow("slot record", index)) if index == first_missing
                ));
            }
        }
    }

    #[test]
    fn fresh_array_owner_registration_batches_exact_slot_body_reads() {
        use std::{cell::RefCell, rc::Rc};

        use crate::{array_publication_signature, SqliteHeapStore};
        use ironhorse_snapshot::machine::{
            bootstrap_mutable_publication, checkpoint_publication_to_store,
            resume_indexed_publication_at,
        };
        use ironhorse_snapshot::publication::PublicationRequest;
        use ironhorse_snapshot::{HeapStore, SmallState};
        use ironhorse_vm::{parse_symbols, Interp};

        let scratch = common::TempDir::new("array-owner-registration");
        let profile = [0x71; 32];
        let signature = array_publication_signature(profile);
        for (owners, items) in [(8, 1), (8, 257), (257, 1)] {
            let path = scratch.join(&format!("owners-{owners}-items-{items}"));
            let source = format!(
                "lockdown(); var m = new Map(); m.set(1, 41);
                 var selected = []; var inventory = null;
                 var ordinary = {{marker: 19}};
                 for (let i = 0; i < {owners}; ++i) inventory = {{head: [], tail: inventory}};
                 for (let i = 0; i < {items}; ++i) selected[i] = i;
                 var branded = (function () {{ return arguments; }})(17);"
            );
            let (code, names) = ironhorse_compile::compile_atoms(&source).unwrap();
            let mut vm = Interp::new();
            vm.link_intrinsics(&parse_symbols(&names));
            assert!(vm.run(&code).completed);
            let brands = vm.arguments_brands_snapshot();
            assert_eq!(brands.len(), 1);

            let mut store = SqliteHeapStore::create_array_publication(&path, profile).unwrap();
            bootstrap_mutable_publication(vm, &signature, &mut store, profile, b"initial").unwrap();
            let before_state = SmallState::decode(&store.read_small_state().unwrap()).unwrap();
            let selected = before_state
                .arrays
                .iter()
                .find(|row| {
                    row.length == items
                        && row
                            .items
                            .first()
                            .is_some_and(|(_, item)| *item == Slot::integer(0))
                })
                .unwrap()
                .owner;
            let tracked_owner_count = before_state.arrays.len() - brands.len();
            assert!(tracked_owner_count >= owners as usize + 1);
            store.close().unwrap();

            let store = Rc::new(RefCell::new(
                SqliteHeapStore::open_array_publication(&path, profile).unwrap(),
            ));
            let metadata = store.borrow().read_publication_metadata(profile).unwrap();
            let initial = store.borrow().trial_read_counts();
            store.borrow().start_trial_read_trace();
            let mut session =
                resume_indexed_publication_at(store.clone(), &signature, &metadata).unwrap();
            let attached = store.borrow().trial_read_counts();
            let mut slots = ironhorse_vm::sha256::Sha256::new();
            let mut ids: Vec<_> = store
                .borrow()
                .take_trial_read_trace()
                .into_iter()
                .filter_map(|access| match access {
                    crate::trial_map::TrialReadAccess::SlotRecord { index, .. } => Some(index),
                    _ => None,
                })
                .collect();
            ids.sort_unstable();
            for id in ids {
                slots.update(&id.to_be_bytes());
            }
            let digest = ironhorse_vm::sha256::hex(&slots.finalize());
            let records = attached.slot_records - initial.slot_records;
            let queries = attached.slot_record_queries - initial.slot_record_queries;
            assert_eq!(attached.array.header_rows, tracked_owner_count as u64);
            assert_eq!(attached.array.item_rows, 0);
            assert_eq!(attached.slot_pages, initial.slot_pages);
            assert_eq!(attached.full_scan_steps, initial.full_scan_steps);
            let charge = session.machine().side_storage_bytes();
            let (expected_records, expected_charge, expected_digest) = match (owners, items) {
                (8, 1) => (
                    1051,
                    256,
                    "830eed2edfa2100f455bdf36857c2f35a847341a2fa328670c8f3fe969cb9df8",
                ),
                (8, 257) => (
                    1051,
                    16512,
                    "830eed2edfa2100f455bdf36857c2f35a847341a2fa328670c8f3fe969cb9df8",
                ),
                (257, 1) => (
                    1300,
                    256,
                    "c29bb20b9273fec01114d99560688e65706335c41d0894b8ecf3a40c2216e146",
                ),
                _ => unreachable!(),
            };
            assert_eq!(
                (records, charge, digest.as_str()),
                (expected_records, expected_charge, expected_digest)
            );
            let vm_steps = attached.slot_record_vm_steps - initial.slot_record_vm_steps;
            let batch_queries =
                attached.slot_record_batch_queries - initial.slot_record_batch_queries;
            let batch_rows = attached.slot_record_batch_rows - initial.slot_record_batch_rows;
            let key_bytes =
                attached.slot_record_batch_key_bytes - initial.slot_record_batch_key_bytes;
            assert_eq!(
                batch_queries,
                tracked_owner_count.div_ceil(ironhorse_vm::value::RESTORE_SLOT_BATCH) as u64
            );
            assert_eq!(batch_rows, tracked_owner_count as u64);
            assert_eq!(key_bytes, 4 * batch_rows);
            assert!(vm_steps < records * 8);
            println!("array owner restore owners={owners} items={items} ordinary={tracked_owner_count} slot_records={records} slot_queries={queries} slot_bytes={} slot_vm_steps={vm_steps} batch_queries={batch_queries} batch_rows={batch_rows} batch_key_bytes={key_bytes} side_charge={charge} slot_digest={digest}", records * SLOT_RECORD_BYTES as u64);
            if owners == 257 {
                assert!(
                    queries + 240 <= records,
                    "uncached owner reads were not batched"
                );
            }

            assert_eq!(session.machine().side_storage_parity(), (charge, charge));
            let (code, names) = ironhorse_compile::compile_atoms(
                "var selected, inventory, ordinary, branded;
                 selected[0] = 47; branded[0] = 21;
                 Array.isArray(selected) && Array.isArray(inventory.head)
                    && !Array.isArray(branded) && !Array.isArray(ordinary)
                    && selected[0] + branded[0] + ordinary.marker;",
            )
            .unwrap();
            let vm = session.machine_mut();
            let code = vm.relink_crank(&code, &parse_symbols(&names)).unwrap();
            assert_eq!(vm.run(&code).result, "87");
            assert_eq!(vm.side_storage_parity(), (charge, charge));
            session.set_cranks(1);
            checkpoint_publication_to_store(
                &mut session,
                &signature,
                &mut *store.borrow_mut(),
                &PublicationRequest {
                    expected: metadata.head,
                    profile,
                    id: [0x72; 16],
                    input_count: 1,
                    input_digest: [0x73; 32],
                    effects: Vec::new(),
                    transaction: b"edit".to_vec(),
                },
            )
            .unwrap();
            drop(session);
            drop(store);

            let store = SqliteHeapStore::open_array_publication(&path, profile).unwrap();
            let snapshot = store.read_publication(profile).unwrap();
            assert_eq!(snapshot.frontier, 1);
            assert_eq!(snapshot.transaction, b"edit");
            let after_state = SmallState::decode(&store.read_small_state().unwrap()).unwrap();
            assert_eq!(after_state.arguments_brands, brands);
            assert_eq!(after_state.arrays.len(), before_state.arrays.len());
            for (before, after) in before_state.arrays.iter().zip(after_state.arrays) {
                assert_eq!((after.owner, after.length), (before.owner, before.length));
                let mut expected = before.items.clone();
                if before.owner == selected {
                    expected[0].1 = Slot::integer(47);
                } else if before.owner == brands[0] {
                    expected[0].1 = Slot::integer(21);
                }
                assert_eq!(after.items, expected);
            }
            store.close().unwrap();
            if owners == 257 {
                let cold = before_state
                    .arrays
                    .iter()
                    .rev()
                    .find(|row| row.length == 0 && row.owner != brands[0])
                    .unwrap()
                    .owner;
                for (label, sql) in [
                    ("missing", "DELETE FROM trial_slot_record WHERE slot = ?1"),
                    (
                        "malformed",
                        "UPDATE trial_slot_record
                        SET bytes = CAST(substr(bytes, 1, 8) || x'ff' || substr(bytes, 10) AS BLOB)
                        WHERE slot = ?1",
                    ),
                    (
                        "wrong-kind",
                        "UPDATE trial_slot_record
                        SET bytes = CAST(x'02' || substr(bytes, 2) AS BLOB)
                        WHERE slot = ?1",
                    ),
                ] {
                    let copy = scratch.join(label);
                    std::fs::copy(&path, &copy).unwrap();
                    let conn = Connection::open(&copy).unwrap();
                    assert_eq!(conn.execute(sql, [cold]).unwrap(), 1);
                    conn.close().unwrap();
                    let stored = Rc::new(RefCell::new(
                        SqliteHeapStore::open_array_publication(&copy, profile).unwrap(),
                    ));
                    let metadata = stored.borrow().read_publication_metadata(profile).unwrap();
                    let result =
                        resume_indexed_publication_at(stored.clone(), &signature, &metadata);
                    let error = match result {
                        Ok(_) => panic!("accepted {label} Array owner"),
                        Err(error) => error,
                    };
                    match label {
                        "missing" => assert!(
                            matches!(error, StoreError::MissingRow("slot record", index) if index == cold)
                        ),
                        "malformed" => assert!(matches!(
                            error,
                            StoreError::Snapshot(SnapshotError::Corrupt("invalid indexed slot"))
                        )),
                        _ => assert!(matches!(
                            error,
                            StoreError::Snapshot(SnapshotError::Corrupt(
                                "invalid indexed array header"
                            ))
                        )),
                    }
                    assert!(
                        stored
                            .borrow()
                            .trial_read_counts()
                            .slot_record_batch_queries
                            > 0
                    );
                    assert_eq!(stored.borrow().read_publication(profile).unwrap(), snapshot);
                }
            }
        }
    }

    #[test]
    fn mixed_arguments_and_arrays_survive_projected_publication() {
        use std::{cell::RefCell, rc::Rc};

        use crate::{
            array_owner_proof_publication_signature, array_publication_signature, SqliteHeapStore,
        };
        use ironhorse_snapshot::machine::{
            bootstrap_mutable_publication, checkpoint_publication_to_store,
            resume_indexed_publication_at,
        };
        use ironhorse_snapshot::publication::PublicationRequest;
        use ironhorse_snapshot::store_sections::SmallSection;
        use ironhorse_snapshot::{HeapStore, SmallState};
        use ironhorse_vm::{parse_symbols, Interp};

        for proof in [false, true] {
            let scratch = common::TempDir::new("mixed-arguments-array-publication");
            let path = scratch.join("history");
            let profile = [0x73; 32];
            let (signature, store) = if proof {
                (
                    array_owner_proof_publication_signature(profile),
                    SqliteHeapStore::create_array_owner_proof_publication(&path, profile).unwrap(),
                )
            } else {
                (
                    array_publication_signature(profile),
                    SqliteHeapStore::create_array_publication(&path, profile).unwrap(),
                )
            };
            let open = || {
                if proof {
                    SqliteHeapStore::open_array_owner_proof_publication(&path, profile)
                } else {
                    SqliteHeapStore::open_array_publication(&path, profile)
                }
                .unwrap()
            };
            let mut vm = Interp::new();
            let (code, names) = ironhorse_compile::compile_atoms(
                "lockdown(); var m = new Map(); m.set(1, 41);
             var ordinary = [7];
             var branded = (function () { return arguments; })(17);",
            )
            .unwrap();
            vm.link_intrinsics(&parse_symbols(&names));
            assert!(vm.run(&code).completed);
            let brands = vm.arguments_brands_snapshot();
            assert_eq!(brands.len(), 1);
            let branded = brands[0];
            let arrays = vm.arrays_snapshot();
            let ordinary = arrays
                .iter()
                .find(|row| row.2 == [(0, Slot::integer(7))])
                .unwrap()
                .0;

            let inspect = |store: &SqliteHeapStore, arg, item| {
                let small = SmallState::decode(&store.read_small_state().unwrap()).unwrap();
                assert_eq!(small.arguments_brands, vec![branded]);
                for (owner, item) in [(ordinary, item), (branded, arg)] {
                    let row = small.arrays.iter().find(|row| row.owner == owner).unwrap();
                    assert_eq!(row.length, 1);
                    assert_eq!(row.items, vec![(0, Slot::integer(item))]);
                }
                assert!(store.indexed_array_header(branded).unwrap().is_none());
                match store.indexed_array_point(ordinary, 0).unwrap() {
                    Point::Present(slot) => assert_eq!(slot, Slot::integer(item)),
                    other => panic!("missing ordinary Array item: {other:?}"),
                }
            };

            let mut store = store;
            bootstrap_mutable_publication(vm, &signature, &mut store, profile, b"initial").unwrap();
            inspect(&store, 17, 7);
            store.close().unwrap();

            let store = Rc::new(RefCell::new(open()));
            let metadata = store.borrow().read_publication_metadata(profile).unwrap();
            store.borrow().start_trial_read_trace();
            let mut session =
                resume_indexed_publication_at(store.clone(), &signature, &metadata).unwrap();
            let fetched_arry = store.borrow().take_trial_read_trace().iter().any(|access| {
                matches!(access, crate::trial_map::TrialReadAccess::SmallSection { id, .. }
                if *id == SmallSection::Arrays.id())
            });
            assert_eq!(fetched_arry, !proof);
            let (code, names) = ironhorse_compile::compile_atoms(
                "var ordinary; var branded; ordinary[0] = 8; branded[0] = 18;",
            )
            .unwrap();
            let vm = session.machine_mut();
            let code = vm.relink_crank(&code, &parse_symbols(&names)).unwrap();
            assert!(vm.run(&code).completed);
            session.set_cranks(1);
            let request = PublicationRequest {
                expected: metadata.head,
                profile,
                id: [0x74; 16],
                input_count: 1,
                input_digest: [0x78; 32],
                effects: Vec::new(),
                transaction: b"next".to_vec(),
            };
            store.borrow().start_trial_read_trace();
            checkpoint_publication_to_store(
                &mut session,
                &signature,
                &mut *store.borrow_mut(),
                &request,
            )
            .unwrap();
            assert!(
                !store.borrow().take_trial_read_trace().iter().any(|access| {
                    matches!(access, crate::trial_map::TrialReadAccess::SmallSection { id, .. }
                if *id == SmallSection::Arrays.id())
                })
            );
            drop(session);
            drop(store);
            let store = open();
            inspect(&store, 18, 8);
        }
    }

    #[test]
    fn sparse_reads_and_layout_gate_are_independent_of_other_owners() {
        let scratch = common::TempDir::new("indexed-array-point");
        let path = scratch.join("heap.sqlite");
        let mut conn = fresh(&path);
        const OWNER: u32 = u32::MAX - 1;
        const LAST: u32 = u32::MAX - 1;
        const SELECTED: i32 = 41;
        const WRONG: u32 = 2;
        {
            let tx = conn.transaction().unwrap();
            apply_delta(
                &tx,
                &ReadMeter::default(),
                &[],
                &[ArrayImage {
                    owner: OWNER,
                    length: u32::MAX,
                    items: vec![(0, Slot::undefined()), (LAST, Slot::integer(SELECTED))],
                }],
            )
            .unwrap();
            tx.commit().unwrap();
        }

        fn measures(conn: &Connection) -> [i32; 2] {
            check_layout(conn).unwrap();
            let mut header = conn.prepare(HEADER_QUERY).unwrap();
            let mut point = conn.prepare(POINT_QUERY).unwrap();
            assert_eq!(
                query_header(&mut header, &ReadMeter::default(), OWNER).unwrap(),
                Some(Header {
                    owner: OWNER,
                    length: u32::MAX,
                    item_count: 2,
                    attributed_count: 0,
                }),
            );
            assert_eq!(
                query_point(&mut point, &ReadMeter::default(), OWNER, LAST).unwrap(),
                Point::Present(Slot::integer(SELECTED)),
            );
            assert_eq!(header.get_status(StatementStatus::FullscanStep), 0);
            assert_eq!(point.get_status(StatementStatus::FullscanStep), 0);
            assert_eq!(point.get_status(StatementStatus::Sort), 0);
            [
                header.get_status(StatementStatus::VmStep),
                point.get_status(StatementStatus::VmStep),
            ]
        }

        let small = measures(&conn);
        let tx = conn.transaction().unwrap();
        tx.execute_batch(
            "WITH RECURSIVE owners(id) AS (
               SELECT 1 UNION ALL SELECT id + 1 FROM owners WHERE id < 50000
             ) INSERT INTO indexed_array_header SELECT id, 1, 1, 0 FROM owners;
             INSERT INTO indexed_array_item
               SELECT owner, 0, zeroblob(20), 0, NULL FROM indexed_array_header
               WHERE owner <= 50000;",
        )
        .unwrap();
        // Many distinct summary pages on the selected owner must not make a
        // scalar header or item query do accounting work.
        tx.execute_batch(
            "WITH RECURSIVE pages(id) AS (
               SELECT 0 UNION ALL SELECT id + 1 FROM pages WHERE id < 4095
             ) INSERT INTO indexed_array_ref SELECT 4294967294, id, 1 FROM pages;",
        )
        .unwrap();
        tx.commit().unwrap();
        conn.close().unwrap();

        let conn = connection(&path);
        let large = measures(&conn);
        assert_eq!(large, small);
        assert!(large.iter().all(|steps| (1..100).contains(steps)));
        let plan: Vec<String> = conn
            .prepare(&format!("EXPLAIN QUERY PLAN {POINT_QUERY}"))
            .unwrap()
            .query_map(params![OWNER, LAST], |row| row.get(3))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        assert_eq!(plan.len(), 2, "{plan:?}");
        assert!(
            plan[0].contains("SEARCH h USING INTEGER PRIMARY KEY"),
            "{plan:?}"
        );
        assert!(plan[1].contains("SEARCH i USING PRIMARY KEY"), "{plan:?}");
        assert_eq!(
            read_point(&conn, &ReadMeter::default(), OWNER, 0).unwrap(),
            Point::Present(Slot::undefined())
        );
        assert_eq!(
            read_point(&conn, &ReadMeter::default(), OWNER, 1).unwrap(),
            Point::Hole
        );
        assert_eq!(
            read_point(&conn, &ReadMeter::default(), OWNER, u32::MAX).unwrap(),
            Point::OutsideLength
        );
        assert_eq!(
            read_point(&conn, &ReadMeter::default(), 0, 0).unwrap(),
            Point::AbsentOwner
        );
        assert!(matches!(
            read_point(&conn, &ReadMeter::default(), WRONG, 0),
            Err(StoreError::Snapshot(SnapshotError::Corrupt(
                "indexed Array compact item shape"
            )))
        ));
        assert_eq!(
            read_refs_by_page(&conn, &ReadMeter::default(), OWNER)
                .unwrap()
                .len(),
            4096
        );
        assert!(matches!(
            read_items(&conn, &ReadMeter::default(), OWNER),
            Err(StoreError::Snapshot(SnapshotError::Corrupt(
                "indexed Array reference summary"
            )))
        ));
        conn.execute(
            "UPDATE meta SET value = X'02' WHERE key = ?1",
            [VERSION_KEY],
        )
        .unwrap();
        assert_eq!(
            check_layout(&conn),
            Err(StoreError::Unsupported("indexed Array version"))
        );
        assert_eq!(
            conn.query_row(
                "SELECT value FROM meta WHERE key = ?1",
                [VERSION_KEY],
                |row| row.get::<_, Vec<u8>>(0)
            )
            .unwrap(),
            [2],
        );
    }

    #[test]
    fn discard_and_commit_keep_sparse_items_and_owner_summaries_atomic() {
        let scratch = common::TempDir::new("indexed-array-atomic");
        let path = scratch.join("heap.sqlite");
        let mut conn = fresh(&path);
        let mut attributed = reference(777);
        attributed.flag = 1;
        let tx = conn.transaction().unwrap();
        apply_delta(
            &tx,
            &ReadMeter::default(),
            &[],
            &[
                ArrayImage {
                    owner: 10,
                    length: 99,
                    items: vec![(2, reference(771)), (81, attributed)],
                },
                ArrayImage {
                    owner: 11,
                    length: 3,
                    items: vec![(1, Slot::integer(91))],
                },
            ],
        )
        .unwrap();
        tx.commit().unwrap();

        fn read(conn: &Connection) -> (Header, Vec<(u32, Slot)>, Vec<(u32, u32)>) {
            (
                read_header(conn, &ReadMeter::default(), 10)
                    .unwrap()
                    .unwrap(),
                read_items(conn, &ReadMeter::default(), 10)
                    .unwrap()
                    .unwrap(),
                read_refs_by_page(conn, &ReadMeter::default(), 10).unwrap(),
            )
        }
        let before = read(&conn);
        assert_eq!(before.0.attributed_count, 1);
        assert_eq!(before.2, vec![(3, 2)]);

        let refused = (|| {
            let tx = conn.transaction().map_err(sql_err)?;
            put_item(&tx, &ReadMeter::default(), 10, 2, Slot::integer(13))?;
            resize(&tx, &ReadMeter::default(), 10, 3)?;
            delete_owner(&tx, 11)?;
            tx.execute("INSERT INTO meta VALUES ('test-publication', X'01')", [])
                .map_err(sql_err)?;
            put_item(&tx, &ReadMeter::default(), 10, 3, reference(1024))?;
            tx.commit().map_err(sql_err)
        })();
        assert_eq!(refused, Err(corrupt("indexed Array item index")));
        assert_eq!(read(&conn), before);
        assert_eq!(
            read_point(&conn, &ReadMeter::default(), 11, 1).unwrap(),
            Point::Present(Slot::integer(91))
        );
        assert!(!conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM meta WHERE key = 'test-publication')",
                [],
                |row| row.get::<_, bool>(0)
            )
            .unwrap());

        let tx = conn.transaction().unwrap();
        put_item(&tx, &ReadMeter::default(), 10, 2, reference(1024)).unwrap();
        resize(&tx, &ReadMeter::default(), 10, 3).unwrap();
        resize(&tx, &ReadMeter::default(), 10, 99).unwrap();
        put_item(&tx, &ReadMeter::default(), 10, 5, reference(1026)).unwrap();
        delete_item(&tx, &ReadMeter::default(), 10, 2).unwrap();
        delete_owner(&tx, 11).unwrap();
        insert_owner(&tx, 11, 2).unwrap();
        tx.execute("INSERT INTO meta VALUES ('test-publication', X'02')", [])
            .unwrap();
        tx.commit().unwrap();
        conn.close().unwrap();

        let conn = connection(&path);
        check_layout(&conn).unwrap();
        let (header, items, targets) = read(&conn);
        assert_eq!(
            (header.length, header.item_count, header.attributed_count),
            (99, 1, 0)
        );
        assert_eq!(items, vec![(5, reference(1026))]);
        assert_eq!(targets, vec![(4, 1)]);
        let directory = restore_headers(&conn, &ReadMeter::default()).unwrap();
        assert_eq!(
            directory,
            [
                IndexedArrayHeader {
                    owner: 10,
                    length: 99,
                    item_count: 1,
                    attributed_count: 0,
                    refs_by_page: vec![(4, 1)],
                },
                IndexedArrayHeader {
                    owner: 11,
                    length: 2,
                    item_count: 0,
                    attributed_count: 0,
                    refs_by_page: vec![],
                },
            ],
        );
        assert_eq!(
            read_point(&conn, &ReadMeter::default(), 10, 81).unwrap(),
            Point::Hole
        );
        assert_eq!(
            read_point(&conn, &ReadMeter::default(), 11, 1).unwrap(),
            Point::Hole
        );
        assert_eq!(
            conn.query_row(
                "SELECT value FROM meta WHERE key = 'test-publication'",
                [],
                |row| row.get::<_, Vec<u8>>(0)
            )
            .unwrap(),
            [2],
        );
    }

    #[test]
    fn canonical_delta_writes_only_changed_slot_records() {
        let scratch = common::TempDir::new("indexed-array-delta");
        let path = scratch.join("heap.sqlite");
        let mut conn = fresh(&path);
        let before = [
            ArrayImage {
                owner: 11,
                length: 3,
                items: vec![(0, Slot::number(-0.0)), (2, Slot::number(f64::NAN))],
            },
            ArrayImage {
                owner: 12,
                length: 5,
                items: vec![(3, reference(777))],
            },
        ];
        let mut after = before.clone();
        after[0].items[0].1 = Slot::number(0.0);
        let tx = conn.transaction().unwrap();
        apply_delta(&tx, &ReadMeter::default(), &[], &before).unwrap();
        tx.commit().unwrap();

        let total_changes = |conn: &Connection| {
            conn.query_row("SELECT total_changes()", [], |row| row.get::<_, i64>(0))
                .unwrap()
        };
        let changes = total_changes(&conn);
        let tx = conn.transaction().unwrap();
        apply_delta(&tx, &ReadMeter::default(), &before, &after).unwrap();
        tx.commit().unwrap();
        assert_eq!(total_changes(&conn) - changes, 1);
        let Point::Present(zero) = read_point(&conn, &ReadMeter::default(), 11, 0).unwrap() else {
            panic!("expected changed zero value")
        };
        let Payload::Number(zero) = zero.value else {
            panic!("expected number")
        };
        assert_eq!(zero.to_bits(), 0);
        let Point::Present(nan) = read_point(&conn, &ReadMeter::default(), 11, 2).unwrap() else {
            panic!("expected unchanged NaN value")
        };
        assert!(nan.as_number().unwrap().is_nan());
        assert_eq!(
            read_refs_by_page(&conn, &ReadMeter::default(), 12).unwrap(),
            [(3, 1)]
        );
    }
}
