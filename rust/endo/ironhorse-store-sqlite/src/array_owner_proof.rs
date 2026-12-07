//! Linked occupancy for the opt-in native M4AP Array proof trial.
//!
//! The checkpoint's generation binds the directory and resource total to the
//! same SQLite transaction as the ordinary Array rows and publication head.

use ironhorse_snapshot::image::{same_stored_array_item, ArrayImage};
use ironhorse_snapshot::store::{ColdArrayMetadata, StoredArrayPoint};
use ironhorse_snapshot::{SnapshotError, StoreError, StoreManifest};
use rusqlite::{params, Connection, OptionalExtension, Transaction};

use crate::{indexed_array, indexed_publication_generation, sql_err};

type Bitmap = [u8; 32];
const EMPTY: Bitmap = [0; 32];
const OWNERS: i64 = -1;

struct Head {
    owners: Bitmap,
    charge: u64,
    references: u64,
}

fn corrupt(reason: &'static str) -> StoreError {
    StoreError::Snapshot(SnapshotError::Corrupt(reason))
}

fn bitmap(bytes: Vec<u8>) -> Result<Bitmap, StoreError> {
    bytes
        .try_into()
        .map_err(|_| corrupt("invalid Array proof bitmap"))
}

fn metered(meter: Option<&indexed_array::ReadMeter>, bytes: u64) {
    if let Some(meter) = meter {
        let mut counts = meter.get();
        counts.array.proof_queries += 1;
        counts.array.proof_rows += u64::from(bytes != 0);
        counts.array.proof_bytes += bytes;
        meter.set(counts);
    }
}

fn read_head(
    conn: &Connection,
    manifest: &StoreManifest,
    meter: Option<&indexed_array::ReadMeter>,
) -> Result<Head, StoreError> {
    let row: Option<(Vec<u8>, rusqlite::types::Value, i64)> = conn
        .query_row(
            "SELECT owners, charge, refs FROM array_proof_head WHERE single = 1 AND generation = ?1",
            params![&indexed_publication_generation(manifest)[..]],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()
        .map_err(sql_err)?;
    metered(meter, if row.is_some() { 48 } else { 0 });
    let (owners, charge, references) =
        row.ok_or_else(|| corrupt("Array proof generation mismatch"))?;
    let rusqlite::types::Value::Integer(charge) = charge else {
        return Err(corrupt("invalid Array proof charge"));
    };
    let charge = u64::try_from(charge).map_err(|_| corrupt("invalid Array proof charge"))?;
    Ok(Head {
        owners: bitmap(owners)?,
        charge,
        references: u64::try_from(references)
            .map_err(|_| corrupt("invalid Array proof reference total"))?,
    })
}

fn write_head(
    tx: &Transaction<'_>,
    manifest: &StoreManifest,
    head: &Head,
) -> Result<(), StoreError> {
    let charge = i64::try_from(head.charge).map_err(|_| corrupt("invalid Array proof charge"))?;
    let references = i64::try_from(head.references)
        .map_err(|_| corrupt("invalid Array proof reference total"))?;
    tx.execute(
        "INSERT INTO array_proof_head VALUES (1,?1,?2,?3,?4)
         ON CONFLICT(single) DO UPDATE SET
           generation = excluded.generation, owners = excluded.owners, charge = excluded.charge, refs = excluded.refs",
        params![
            &indexed_publication_generation(manifest)[..],
            &head.owners[..],
            charge, references
        ],
    )
    .map_err(sql_err)?;
    Ok(())
}

pub(crate) fn check_head(conn: &Connection, manifest: &StoreManifest) -> Result<(), StoreError> {
    read_head(conn, manifest, None).map(drop)
}

fn has(bits: &Bitmap, digit: u8) -> bool {
    bits[usize::from(digit / 8)] & (1 << (digit % 8)) != 0
}

fn set(bits: &mut Bitmap, digit: u8, present: bool) {
    let byte = &mut bits[usize::from(digit / 8)];
    let mask = 1 << (digit % 8);
    if present {
        *byte |= mask;
    } else {
        *byte &= !mask;
    }
}

fn page(
    conn: &Connection,
    domain: i64,
    depth: u8,
    prefix: u32,
    meter: Option<&indexed_array::ReadMeter>,
) -> Result<Bitmap, StoreError> {
    let raw: Option<Vec<u8>> = conn
        .query_row(
            "SELECT bits FROM array_proof_page WHERE domain = ?1 AND depth = ?2 AND prefix = ?3",
            params![domain, depth, prefix],
            |row| row.get(0),
        )
        .optional()
        .map_err(sql_err)?;
    metered(meter, raw.as_ref().map_or(0, |value| value.len() as u64));
    let bits = bitmap(raw.ok_or_else(|| corrupt("missing occupied Array proof page"))?)?;
    if bits == EMPTY {
        return Err(corrupt("empty occupied Array proof page"));
    }
    Ok(bits)
}

fn contains(
    conn: &Connection,
    domain: i64,
    root: Bitmap,
    key: u32,
    meter: &indexed_array::ReadMeter,
) -> Result<bool, StoreError> {
    let mut bits = root;
    let mut prefix = 0;
    for (depth, digit) in (1..=4).zip(key.to_be_bytes()) {
        if !has(&bits, digit) {
            return Ok(false);
        }
        prefix = (prefix << 8) | u32::from(digit);
        if depth != 4 {
            bits = page(conn, domain, depth, prefix, Some(meter))?;
        }
    }
    Ok(true)
}

fn set_membership(
    tx: &Transaction<'_>,
    domain: i64,
    root: &mut Bitmap,
    key: u32,
    present: bool,
) -> Result<(), StoreError> {
    let digits = key.to_be_bytes();
    let mut pages = [(0, EMPTY); 4];
    pages[0].1 = *root;
    for depth in 1..4 {
        let (parent, bits) = pages[depth - 1];
        let digit = digits[depth - 1];
        let prefix = (parent << 8) | u32::from(digit);
        let child = if has(&bits, digit) {
            page(tx, domain, depth as u8, prefix, None)?
        } else {
            EMPTY
        };
        pages[depth] = (prefix, child);
    }
    if has(&pages[3].1, digits[3]) == present {
        return Err(corrupt("Array proof predecessor membership disagreement"));
    }
    let mut branch = present;
    for depth in (0..4).rev() {
        let (prefix, original) = pages[depth];
        let mut updated = original;
        set(&mut updated, digits[depth], branch);
        if depth == 0 {
            *root = updated;
        } else if original != updated {
            if updated == EMPTY {
                tx.execute(
                    "DELETE FROM array_proof_page WHERE domain=?1 AND depth=?2 AND prefix=?3",
                    params![domain, depth, prefix],
                )
                .map_err(sql_err)?;
            } else {
                tx.execute(
                    "INSERT INTO array_proof_page VALUES (?1,?2,?3,?4)
                     ON CONFLICT(domain,depth,prefix) DO UPDATE SET bits=excluded.bits",
                    params![domain, depth, prefix, &updated[..]],
                )
                .map_err(sql_err)?;
            }
        }
        branch = updated != EMPTY;
    }
    Ok(())
}

fn item_root(
    conn: &Connection,
    owner: u32,
    meter: Option<&indexed_array::ReadMeter>,
) -> Result<Bitmap, StoreError> {
    let bits: Option<Vec<u8>> = conn
        .query_row(
            "SELECT bits FROM array_proof_item_root WHERE owner=?1",
            params![owner],
            |row| row.get(0),
        )
        .optional()
        .map_err(sql_err)?;
    metered(meter, bits.as_ref().map_or(0, |value| value.len() as u64));
    bitmap(bits.ok_or_else(|| corrupt("missing occupied Array proof owner"))?)
}

fn write_item_root(tx: &Transaction<'_>, owner: u32, bits: &Bitmap) -> Result<(), StoreError> {
    tx.execute(
        "INSERT INTO array_proof_item_root VALUES (?1,?2)
         ON CONFLICT(owner) DO UPDATE SET bits=excluded.bits",
        params![owner, &bits[..]],
    )
    .map_err(sql_err)?;
    Ok(())
}

fn adjust_refs(
    tx: &Transaction<'_>,
    head: &mut Head,
    before: &[(u32, ironhorse_vm::Slot)],
    after: &[(u32, ironhorse_vm::Slot)],
) -> Result<(), StoreError> {
    let mut changes = std::collections::BTreeMap::<u32, i64>::new();
    for (items, direction) in [(before, -1), (after, 1)] {
        for &(_, slot) in items {
            slot.each_ref_slot(|target| {
                if !target.is_null() {
                    *changes
                        .entry(target.0 / ironhorse_vm::SLOTS_PER_PAGE)
                        .or_default() += direction;
                }
            });
        }
    }
    let total_delta = changes.values().sum::<i64>();
    head.references = head
        .references
        .checked_add_signed(total_delta)
        .ok_or_else(|| corrupt("invalid Array proof reference total"))?;
    for (page, delta) in changes.into_iter().filter(|&(_, delta)| delta != 0) {
        let before: u32 = tx
            .query_row(
                "SELECT refs FROM array_proof_ref WHERE page=?1",
                params![page],
                |row| row.get(0),
            )
            .optional()
            .map_err(sql_err)?
            .unwrap_or(0);
        let after = u32::try_from(i64::from(before) + delta)
            .map_err(|_| corrupt("invalid Array proof page reference total"))?;
        if after == 0 {
            tx.execute("DELETE FROM array_proof_ref WHERE page=?1", params![page])
                .map_err(sql_err)?;
        } else {
            tx.execute(
                "INSERT INTO array_proof_ref VALUES (?1,?2)
                 ON CONFLICT(page) DO UPDATE SET refs=excluded.refs",
                params![page, after],
            )
            .map_err(sql_err)?;
        }
    }
    Ok(())
}

pub(crate) fn read_attachment(
    conn: &Connection,
    manifest: &StoreManifest,
    meter: &indexed_array::ReadMeter,
) -> Result<ColdArrayMetadata, StoreError> {
    let head = read_head(conn, manifest, Some(meter))?;
    let mut refs = conn
        .prepare_cached("SELECT page,refs FROM array_proof_ref ORDER BY page")
        .map_err(sql_err)?;
    let mut rows = refs.query([]).map_err(sql_err)?;
    let mut reference_pages = Vec::new();
    let mut references = 0u64;
    let page_count = manifest.slot_count.div_ceil(ironhorse_vm::SLOTS_PER_PAGE);
    while let Some(row) = rows.next().map_err(sql_err)? {
        let page: u32 = row.get(0).map_err(sql_err)?;
        let refs: u32 = row.get(1).map_err(sql_err)?;
        if page >= page_count || refs == 0 {
            return Err(corrupt("invalid Array proof reference page"));
        }
        references += u64::from(refs);
        reference_pages.push((page, refs));
    }
    if references != head.references {
        return Err(corrupt("Array proof reference summary disagrees with head"));
    }
    let mut counts = meter.get();
    counts.array.proof_summary_rows += reference_pages.len() as u64;
    counts.array.proof_summary_bytes += 8 * reference_pages.len() as u64;
    meter.set(counts);
    Ok(ColdArrayMetadata {
        charge: head.charge,
        reference_pages,
    })
}

fn insert(tx: &Transaction<'_>, head: &mut Head, row: &ArrayImage) -> Result<(), StoreError> {
    set_membership(tx, OWNERS, &mut head.owners, row.owner, true)?;
    let mut items = EMPTY;
    for &(index, _) in &row.items {
        set_membership(tx, i64::from(row.owner), &mut items, index, true)?;
    }
    write_item_root(tx, row.owner, &items)?;
    adjust_refs(tx, head, &[], &row.items)?;
    head.charge = charge_delta(head.charge, 0, charge(row)?)?;
    Ok(())
}

fn charge(row: &ArrayImage) -> Result<u64, StoreError> {
    let count =
        u32::try_from(row.items.len()).map_err(|_| corrupt("invalid Array proof item count"))?;
    Ok(ironhorse_vm::array_publication_item_charge(count))
}

fn charge_delta(total: u64, removed: u64, added: u64) -> Result<u64, StoreError> {
    total
        .checked_sub(removed)
        .and_then(|n| n.checked_add(added))
        .filter(|&n| i64::try_from(n).is_ok())
        .ok_or_else(|| corrupt("invalid Array proof charge"))
}

fn remove(tx: &Transaction<'_>, head: &mut Head, row: &ArrayImage) -> Result<(), StoreError> {
    set_membership(tx, OWNERS, &mut head.owners, row.owner, false)?;
    tx.execute(
        "DELETE FROM array_proof_page WHERE domain=?1",
        params![row.owner],
    )
    .map_err(sql_err)?;
    tx.execute(
        "DELETE FROM array_proof_item_root WHERE owner=?1",
        params![row.owner],
    )
    .map_err(sql_err)?;
    adjust_refs(tx, head, &row.items, &[])?;
    head.charge = charge_delta(head.charge, charge(row)?, 0)?;
    Ok(())
}

fn edit(
    tx: &Transaction<'_>,
    head: &mut Head,
    before: &ArrayImage,
    after: &ArrayImage,
) -> Result<(), StoreError> {
    if before.items.len() == after.items.len()
        && before
            .items
            .iter()
            .zip(&after.items)
            .all(|((a, x), (b, y))| a == b && same_stored_array_item(x, y))
    {
        return Ok(());
    }
    adjust_refs(tx, head, &before.items, &after.items)?;
    let old = before.items.iter().map(|&(key, _)| key);
    let new = after.items.iter().map(|&(key, _)| key);
    if old.clone().eq(new.clone()) {
        return Ok(());
    }
    let key = after.owner;
    let mut root = item_root(tx, key, None)?;
    let (mut old, mut new) = (old.peekable(), new.peekable());
    while let (Some(&a), Some(&b)) = (old.peek(), new.peek()) {
        match a.cmp(&b) {
            std::cmp::Ordering::Less => {
                set_membership(tx, i64::from(key), &mut root, a, false)?;
                old.next();
            }
            std::cmp::Ordering::Greater => {
                set_membership(tx, i64::from(key), &mut root, b, true)?;
                new.next();
            }
            std::cmp::Ordering::Equal => {
                old.next();
                new.next();
            }
        }
    }
    for key_index in old {
        set_membership(tx, i64::from(key), &mut root, key_index, false)?;
    }
    for key_index in new {
        set_membership(tx, i64::from(key), &mut root, key_index, true)?;
    }
    write_item_root(tx, key, &root)?;
    head.charge = charge_delta(head.charge, charge(before)?, charge(after)?)?;
    Ok(())
}

pub(crate) fn bootstrap(
    tx: &Transaction<'_>,
    rows: &[ArrayImage],
    manifest: &StoreManifest,
) -> Result<(), StoreError> {
    tx.execute_batch(
        "CREATE TABLE array_proof_head (single INTEGER PRIMARY KEY CHECK(single=1),
           generation BLOB NOT NULL, owners BLOB NOT NULL,
           charge INTEGER NOT NULL, refs INTEGER NOT NULL);
         CREATE TABLE array_proof_item_root (owner INTEGER PRIMARY KEY, bits BLOB NOT NULL);
         CREATE TABLE array_proof_ref (page INTEGER PRIMARY KEY, refs INTEGER NOT NULL);
         CREATE TABLE array_proof_page (
           domain INTEGER NOT NULL, depth INTEGER NOT NULL,
           prefix INTEGER NOT NULL, bits BLOB NOT NULL,
           PRIMARY KEY(domain,depth,prefix)
         ) WITHOUT ROWID;",
    )
    .map_err(sql_err)?;
    let mut head = Head {
        owners: EMPTY,
        charge: 0,
        references: 0,
    };
    for row in rows {
        insert(tx, &mut head, row)?;
    }
    write_head(tx, manifest, &head)
}

pub(crate) fn update(
    tx: &Transaction<'_>,
    previous: &[ArrayImage],
    next: &[ArrayImage],
    before: &StoreManifest,
    after: &StoreManifest,
) -> Result<(), StoreError> {
    let mut head = read_head(tx, before, None)?;
    let (mut old, mut new) = (previous.iter().peekable(), next.iter().peekable());
    while let (Some(a), Some(b)) = (old.peek(), new.peek()) {
        match a.owner.cmp(&b.owner) {
            std::cmp::Ordering::Less => remove(tx, &mut head, old.next().unwrap())?,
            std::cmp::Ordering::Greater => insert(tx, &mut head, new.next().unwrap())?,
            std::cmp::Ordering::Equal => {
                edit(tx, &mut head, old.next().unwrap(), new.next().unwrap())?
            }
        }
    }
    for row in old {
        remove(tx, &mut head, row)?;
    }
    for row in new {
        insert(tx, &mut head, row)?;
    }
    write_head(tx, after, &head)
}

pub(crate) fn header(
    conn: &Connection,
    meter: &indexed_array::ReadMeter,
    manifest: &StoreManifest,
    owner: u32,
) -> Result<Option<ironhorse_snapshot::store::StoredArrayHeader>, StoreError> {
    let head = read_head(conn, manifest, Some(meter))?;
    if contains(conn, OWNERS, head.owners, owner, meter)? {
        indexed_array::read_header(conn, meter, owner)?
            .map(Some)
            .ok_or_else(|| corrupt("missing occupied Array header"))
    } else {
        Ok(None)
    }
}

pub(crate) fn check_complete_headers(
    conn: &Connection,
    meter: &indexed_array::ReadMeter,
    manifest: &StoreManifest,
    headers: &[ironhorse_vm::indexed_array::IndexedArrayHeader],
) -> Result<(), StoreError> {
    let head = read_head(conn, manifest, Some(meter))?;
    check_complete_keys(
        conn,
        meter,
        OWNERS,
        head.owners,
        headers.iter().map(|header| header.owner),
    )?;
    let mut charge = 0;
    let mut refs_by_page = std::collections::BTreeMap::<_, u32>::new();
    for header in headers {
        charge = charge_delta(
            charge,
            0,
            ironhorse_vm::array_publication_item_charge(header.item_count),
        )?;
        for &(page, refs) in &header.refs_by_page {
            let count = refs_by_page.entry(page).or_default();
            *count = count
                .checked_add(refs)
                .ok_or_else(|| corrupt("invalid Array page reference total"))?;
        }
    }
    let summary = read_attachment(conn, manifest, meter)?;
    if charge != head.charge || !refs_by_page.into_iter().eq(summary.reference_pages) {
        return Err(corrupt(
            "complete Array directory accounting disagrees with head",
        ));
    }
    let orphan: bool = conn.query_row(
        "SELECT EXISTS(
            SELECT 1 FROM indexed_array_item i
            WHERE NOT EXISTS(SELECT 1 FROM indexed_array_header h WHERE h.owner=i.owner)
            UNION ALL
            SELECT 1 FROM indexed_array_ref r
            WHERE NOT EXISTS(SELECT 1 FROM indexed_array_header h WHERE h.owner=r.owner)
            UNION ALL
            SELECT 1 FROM array_proof_item_root r
            WHERE NOT EXISTS(SELECT 1 FROM indexed_array_header h WHERE h.owner=r.owner)
            UNION ALL
            SELECT 1 FROM array_proof_page p
            WHERE p.domain != -1 AND NOT EXISTS(SELECT 1 FROM indexed_array_header h WHERE h.owner=p.domain)
        )",
        [], |row| row.get(0),
    ).map_err(sql_err)?;
    if orphan {
        return Err(corrupt("orphan Array projection or proof row"));
    }

    Ok(())
}

pub(crate) fn check_complete_items(
    conn: &Connection,
    meter: &indexed_array::ReadMeter,
    owner: u32,
    items: &[(u32, ironhorse_vm::Slot)],
) -> Result<(), StoreError> {
    let root = item_root(conn, owner, Some(meter))?;
    check_complete_keys(
        conn,
        meter,
        i64::from(owner),
        root,
        items.iter().map(|item| item.0),
    )
}

fn check_complete_keys(
    conn: &Connection,
    meter: &indexed_array::ReadMeter,
    domain: i64,
    persisted_root: Bitmap,
    keys: impl Iterator<Item = u32>,
) -> Result<(), StoreError> {
    let mut expected = std::collections::BTreeMap::new();
    let mut root = EMPTY;
    for index in keys {
        let mut prefix = 0;
        for (depth, digit) in index.to_be_bytes().into_iter().enumerate() {
            if depth == 0 {
                set(&mut root, digit, true);
            } else {
                set(
                    expected.entry((depth as u8, prefix)).or_insert(EMPTY),
                    digit,
                    true,
                );
            }
            prefix = (prefix << 8) | u32::from(digit);
        }
    }
    if persisted_root != root {
        return Err(corrupt("complete Array proof root disagrees with rows"));
    }
    let mut statement = conn
        .prepare_cached("SELECT depth,prefix,bits FROM array_proof_page WHERE domain=?1")
        .map_err(sql_err)?;
    let mut rows = statement.query(params![domain]).map_err(sql_err)?;
    let mut returned = 0;
    while let Some(row) = rows.next().map_err(sql_err)? {
        let address = (row.get(0).map_err(sql_err)?, row.get(1).map_err(sql_err)?);
        let bits = bitmap(row.get(2).map_err(sql_err)?)?;
        returned += 1;
        if expected.remove(&address) != Some(bits) {
            return Err(corrupt("complete Array occupancy disagrees with rows"));
        }
    }
    let mut counts = meter.get();
    counts.array.proof_queries += 1;
    counts.array.proof_rows += returned;
    counts.array.proof_bytes += 37 * returned;
    meter.set(counts);
    if !expected.is_empty() {
        return Err(corrupt("missing complete Array occupancy page"));
    }
    Ok(())
}

pub(crate) fn point(
    conn: &Connection,
    meter: &indexed_array::ReadMeter,
    manifest: &StoreManifest,
    owner: u32,
    index: u32,
) -> Result<StoredArrayPoint, StoreError> {
    let head = read_head(conn, manifest, Some(meter))?;
    if !contains(conn, OWNERS, head.owners, owner, meter)? {
        return Ok(StoredArrayPoint::AbsentOwner);
    }
    let root = item_root(conn, owner, Some(meter))?;
    let present = contains(conn, i64::from(owner), root, index, meter)?;
    let value = indexed_array::read_point(conn, meter, owner, index)?;
    match (present, value) {
        (true, StoredArrayPoint::Present(_))
        | (false, StoredArrayPoint::OutsideLength | StoredArrayPoint::Hole) => Ok(value),
        _ => Err(corrupt("Array proof disagrees with owner or item presence")),
    }
}

#[cfg(test)]
#[path = "../tests/common/mod.rs"]
mod common;

#[cfg(test)]
mod tests {
    use super::*;
    use ironhorse_snapshot::machine::bootstrap_mutable_publication;
    use ironhorse_snapshot::HeapStore;
    use ironhorse_vm::{parse_symbols, Interp};

    use crate::{
        array_owner_proof_publication_signature, array_publication_signature, SqliteHeapStore,
    };

    #[test]
    fn invalid_ordinary_array_charge_totals_fail_closed() {
        let limit = i64::MAX as u64;
        assert_eq!(charge_delta(limit, 256, 256).unwrap(), limit);
        assert!(matches!(
            charge_delta(limit, 0, 1),
            Err(StoreError::Snapshot(SnapshotError::Corrupt(
                "invalid Array proof charge"
            )))
        ));
        assert!(matches!(
            charge_delta(0, 1, 0),
            Err(StoreError::Snapshot(SnapshotError::Corrupt(
                "invalid Array proof charge"
            )))
        ));
        assert_eq!(
            ironhorse_vm::array_publication_item_charge(u32::MAX),
            1 << 37
        );
    }

    #[test]
    fn cold_array_sole_edge_survives_collection_until_the_item_is_removed() {
        use std::{cell::RefCell, rc::Rc};

        use ironhorse_snapshot::machine::{
            checkpoint_publication_to_store, resume_indexed_publication_at, StoreSession,
        };
        use ironhorse_snapshot::publication::PublicationRequest;
        use ironhorse_vm::{DeliveryLimits, Payload};

        let dir = common::TempDir::new("array-proof-cold-collection");
        let path = dir.join("proof.sqlite");
        let profile = [0x43; 32];
        let signature = array_owner_proof_publication_signature(profile);
        let (code, names) = ironhorse_compile::compile_atoms(
            "lockdown(); var m = new Map(); m.set(1, 41);
             var junk = 'temporary' + ' allocation';
             var kept = [{marker: 17, text: 'edge ' + 'through cold array'}];
             junk = undefined;",
        )
        .unwrap();
        let mut machine = Interp::new();
        machine.link_intrinsics(&parse_symbols(&names));
        assert!(machine.run(&code).completed);
        let Payload::Reference(target) = machine
            .arrays_snapshot()
            .into_iter()
            .find(|row| row.1 == 1 && row.2[0].1.kind == ironhorse_vm::Kind::Reference)
            .unwrap()
            .2[0]
            .1
            .value
        else {
            panic!("expected sole Array edge")
        };

        let mut store =
            SqliteHeapStore::create_array_owner_proof_publication(&path, profile).unwrap();
        bootstrap_mutable_publication(machine, &signature, &mut store, profile, b"seed").unwrap();
        store.close().unwrap();

        let broken = dir.join("missing-reference-summary");
        std::fs::copy(&path, &broken).unwrap();
        let conn = Connection::open(&broken).unwrap();
        assert_eq!(conn.execute("DELETE FROM array_proof_ref", []).unwrap(), 1);
        drop(conn);
        let broken = Rc::new(RefCell::new(
            SqliteHeapStore::open_array_owner_proof_publication(&broken, profile).unwrap(),
        ));
        let metadata = broken.borrow().read_publication_metadata(profile).unwrap();
        assert!(matches!(
            resume_indexed_publication_at(broken, &signature, &metadata),
            Err(StoreError::Snapshot(SnapshotError::Corrupt(
                "Array proof reference summary disagrees with head"
            )))
        ));

        let run = |session: &mut StoreSession, source: &str| {
            let (code, names) = ironhorse_compile::compile_atoms(source).unwrap();
            let machine = session.machine_mut();
            let code = machine.relink_crank(&code, &parse_symbols(&names)).unwrap();
            let result = machine.run(&code);
            assert!(result.completed, "{:?}", result.halt);
            result.result
        };

        for frontier in 1..=3 {
            let store = Rc::new(RefCell::new(
                SqliteHeapStore::open_array_owner_proof_publication(&path, profile).unwrap(),
            ));
            let metadata = store.borrow().read_publication_metadata(profile).unwrap();
            let mut session =
                resume_indexed_publication_at(store.clone(), &signature, &metadata).unwrap();
            assert_eq!(
                store.borrow().trial_read_counts().array.directory_queries,
                0
            );
            if frontier == 2 {
                assert_eq!(
                    run(
                        &mut session,
                        "var kept; kept[0].marker + ':' + kept[0].text;"
                    ),
                    "17:edge through cold array"
                );
                run(&mut session, "var kept; delete kept[0];");
            } else {
                session
                    .run_indexed_collection(
                        &*store.borrow(),
                        metadata.head,
                        DeliveryLimits {
                            fuel: 100_000,
                            max_output_records: 0,
                            max_output_bytes: 0,
                        },
                    )
                    .unwrap()
                    .unwrap();
                assert_eq!(
                    session.machine().slots().is_free_index(target),
                    frontier == 3
                );
            }
            let (reserved, recomputed) = session.machine().side_storage_parity();
            assert_eq!(reserved, recomputed);
            session.set_cranks(frontier);
            checkpoint_publication_to_store(
                &mut session,
                &signature,
                &mut *store.borrow_mut(),
                &PublicationRequest {
                    expected: metadata.head,
                    profile,
                    id: [frontier as u8; 16],
                    input_count: 1,
                    input_digest: [0x44; 32],
                    effects: Vec::new(),
                    transaction: b"cold edge".to_vec(),
                },
            )
            .unwrap();
            assert_eq!(
                store
                    .borrow()
                    .read_publication_metadata(profile)
                    .unwrap()
                    .frontier,
                frontier
            );
            drop(session);
            Rc::try_unwrap(store).unwrap().into_inner().close().unwrap();
        }
    }

    #[test]
    fn reopened_proof_tracks_canonical_charge_and_owner_reuse() {
        use ironhorse_snapshot::machine::{
            checkpoint_publication_to_store, resume_indexed_publication_at,
        };
        use ironhorse_snapshot::publication::PublicationRequest;
        use ironhorse_snapshot::SmallState;
        use ironhorse_vm::{DeliveryControl, DeliveryLimits, Slot};
        use std::{cell::RefCell, rc::Rc};

        let dir = common::TempDir::new("reopened-array-charge");
        let path = dir.join("history.sqlite");
        let profile = [0x42; 32];
        let (code, names) = ironhorse_compile::compile_atoms(
            "lockdown(); var m = new Map([[1, 41]]); var a = [17]; var pool = [];
             for (var i = 0; i < 40; i++) { pool[i] = [19]; }",
        )
        .unwrap();
        let mut machine = Interp::new();
        machine.link_intrinsics(&parse_symbols(&names));
        assert!(machine.run(&code).completed);
        let retired: Vec<_> = machine
            .arrays_snapshot()
            .into_iter()
            .filter(|row| row.2 == [(0, Slot::integer(19))])
            .map(|row| row.0)
            .collect();
        assert_eq!(retired.len(), 40);
        let owner = machine
            .arrays_snapshot()
            .into_iter()
            .find(|row| row.2 == [(0, Slot::integer(17))])
            .unwrap()
            .0;
        let mut store =
            SqliteHeapStore::create_array_owner_proof_publication(&path, profile).unwrap();
        bootstrap_mutable_publication(
            machine,
            &array_owner_proof_publication_signature(profile),
            &mut store,
            profile,
            b"seed",
        )
        .unwrap();
        store.close().unwrap();

        // Read back the seed, edit, publication-only successor, collection,
        // and reallocation from five independently opened stores.
        for step in 0..=4u8 {
            let store =
                SqliteHeapStore::open_array_owner_proof_publication(&path, profile).unwrap();
            let manifest = store.manifest().unwrap();
            let state = SmallState::decode(&store.read_small_state().unwrap()).unwrap();
            let expected_charge: u64 = state
                .arrays
                .iter()
                .filter(|row| !row.items.is_empty() && !state.arguments_brands.contains(&row.owner))
                .map(|row| (row.items.len() as u64).max(4).next_power_of_two() * 32)
                .sum();
            let (generation, charge): (Vec<u8>, u64) = store
                .conn
                .query_row(
                    "SELECT generation, charge FROM array_proof_head WHERE single=1",
                    [],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .unwrap();
            assert_eq!(charge, expected_charge, "step {step}");
            assert_eq!(manifest.epoch, 1 + u64::from(step));
            assert_eq!(&generation[..8], manifest.epoch.to_be_bytes());
            assert_eq!(&generation[8..], manifest.token.0);
            let owner = if step == 4 {
                state
                    .arrays
                    .iter()
                    .find(|row| {
                        retired.contains(&row.owner) && row.items == [(256, Slot::integer(42))]
                    })
                    .map(|row| row.owner)
                    .expect("expected a freed owner to be reused")
            } else {
                owner
            };
            let expected_count = [Some(1), Some(5), Some(5), None, Some(1)][usize::from(step)];
            assert_eq!(
                store
                    .indexed_array_header(owner)
                    .unwrap()
                    .map(|h| h.item_count),
                expected_count
            );
            if step == 3 {
                for &retired_owner in &retired {
                    assert!(store.indexed_array_header(retired_owner).unwrap().is_none());
                }
                let retained: (u32, u32) = store
                    .conn
                    .query_row(
                        "SELECT (SELECT count(*) FROM array_proof_item_root WHERE owner=?1),
                            (SELECT count(*) FROM array_proof_page WHERE domain=?1)",
                        [owner],
                        |row| Ok((row.get(0)?, row.get(1)?)),
                    )
                    .unwrap();
                assert_eq!(retained, (0, 0));
            }
            if step == 4 {
                assert_eq!(
                    store.indexed_array_point(owner, 0).unwrap(),
                    StoredArrayPoint::Hole
                );
                assert_eq!(
                    store.indexed_array_point(owner, 256).unwrap(),
                    StoredArrayPoint::Present(Slot::integer(42))
                );
                break;
            }
            let metadata = store.read_publication_metadata(profile).unwrap();
            let store = Rc::new(RefCell::new(store));
            let signature = array_owner_proof_publication_signature(profile);
            let mut session =
                resume_indexed_publication_at(store.clone(), &signature, &metadata).unwrap();
            let limits = DeliveryLimits {
                fuel: 2_000_000,
                max_output_records: 0,
                max_output_bytes: 0,
            };
            if step == 2 {
                session
                    .run_indexed_collection(&*store.borrow(), metadata.head, limits)
                    .unwrap()
                    .unwrap();
            } else if step != 1 {
                let script = if step == 0 {
                    "'use strict'; for (var i = 1; i < 5; i++) { a[i] = 17; }
                     a = undefined; pool.length = 0; 0;"
                } else {
                    "'use strict'; for (var i = 0; i < 256; i++) {
                         var b = []; b[256] = 42; pool[i] = b;
                     } 0;"
                };
                let (code, names) = ironhorse_compile::compile_atoms(script).unwrap();
                session
                    .run_indexed_delivery(
                        &code,
                        &parse_symbols(&names),
                        limits,
                        DeliveryControl::default(),
                    )
                    .unwrap()
                    .unwrap();
            }
            session.set_cranks(metadata.frontier + 1);
            checkpoint_publication_to_store(
                &mut session,
                &signature,
                &mut *store.borrow_mut(),
                &PublicationRequest {
                    expected: metadata.head,
                    profile,
                    id: [step + 1; 16],
                    input_count: 1,
                    input_digest: [0; 32],
                    effects: vec![],
                    transaction: vec![],
                },
            )
            .unwrap();
            drop(session);
            Rc::try_unwrap(store).unwrap().into_inner().close().unwrap();
        }
    }

    #[test]
    fn ordinary_edit_preserves_unrelated_arguments_across_rollback_and_reopen() {
        use ironhorse_snapshot::machine::{
            checkpoint_publication_to_store, resume_indexed_publication_at,
        };
        use ironhorse_snapshot::publication::PublicationRequest;
        use ironhorse_snapshot::store_sections::{split_small_state, SmallSection};
        use std::{cell::RefCell, rc::Rc};

        let dir = common::TempDir::new("mixed-arguments");
        let profile = [0x52; 32];
        let signature = array_owner_proof_publication_signature(profile);
        let run = |vm: &mut Interp, source: &str| {
            let (code, names) = ironhorse_compile::compile_atoms(source).unwrap();
            let code = vm.relink_crank(&code, &parse_symbols(&names)).unwrap();
            let result = vm.run(&code);
            assert!(result.completed, "{:?}", result.halt);
            result.result
        };
        for count in [2, 64] {
            let path = dir.join(&format!("{count}.sqlite"));
            let mut store =
                SqliteHeapStore::create_array_owner_proof_publication(&path, profile).unwrap();
            let seed = format!(
                "lockdown(); var m = new Map(); m.set(1,1); var edited = [17], kept = [];
                function capture(a,b,c,d) {{ return arguments; }}
                for (let i = 0; i < {count}; i++) kept[i] = capture(i,2,3,4);"
            );
            let setup = || {
                let (code, names) = ironhorse_compile::compile_atoms(&seed).unwrap();
                let mut vm = Interp::new();
                vm.link_intrinsics(&parse_symbols(&names));
                let result = vm.run(&code);
                assert!(result.completed, "{:?}", result.halt);
                assert!(vm.arguments_brands_snapshot().len() >= count);
                vm
            };
            let mut resident = setup();
            bootstrap_mutable_publication(setup(), &signature, &mut store, profile, b"seed")
                .unwrap();
            store.close().unwrap();
            for (step, (source, expected)) in [
                (
                    "var edited; var copy = {...{x:19}}; edited[0] = copy.x;",
                    "19",
                ),
                ("var kept; kept[0][1] = 77; kept[0][1];", "77"),
                ("var kept; delete kept[0][1]; 1 in kept[0];", "false"),
                (
                    "var kept; kept[0] = (function(x){ return arguments; })(53); kept[0][0];",
                    "53",
                ),
            ]
            .into_iter()
            .enumerate()
            {
                let store = Rc::new(RefCell::new(
                    SqliteHeapStore::open_array_owner_proof_publication(&path, profile).unwrap(),
                ));
                let metadata = store.borrow().read_publication_metadata(profile).unwrap();
                let mut session =
                    resume_indexed_publication_at(store.clone(), &signature, &metadata).unwrap();
                assert_eq!(run(session.machine_mut(), source), expected);
                assert_eq!(run(&mut resident, source), expected);
                let frontier = step as u64 + 1;
                session.set_cranks(frontier);
                let request = PublicationRequest {
                    expected: metadata.head,
                    profile,
                    id: [frontier as u8; 16],
                    input_count: 1,
                    input_digest: [0x44; 32],
                    effects: vec![],
                    transaction: b"mixed".to_vec(),
                };
                if step == 1 {
                    let old = store.borrow().read_small_state().unwrap();
                    store.borrow().conn.execute_batch("CREATE TEMP TRIGGER abort_mixed BEFORE UPDATE ON array_proof_head BEGIN SELECT RAISE(ABORT, 'mixed rollback'); END;").unwrap();
                    assert!(checkpoint_publication_to_store(
                        &mut session,
                        &signature,
                        &mut *store.borrow_mut(),
                        &request
                    )
                    .is_err());
                    assert_eq!(old, store.borrow().read_small_state().unwrap());
                    store
                        .borrow()
                        .conn
                        .execute_batch("DROP TRIGGER abort_mixed")
                        .unwrap();
                }
                let directory_reads = store.borrow().trial_read_counts().array.directory_queries;
                checkpoint_publication_to_store(
                    &mut session,
                    &signature,
                    &mut *store.borrow_mut(),
                    &request,
                )
                .unwrap();
                assert_eq!(
                    store.borrow().trial_read_counts().array.directory_queries,
                    directory_reads
                );
                let frame = store.borrow().read_small_state().unwrap();
                let sections = split_small_state(&frame).unwrap();
                let arrays = resident
                    .arrays_snapshot()
                    .into_iter()
                    .map(|(owner, length, items)| ArrayImage {
                        owner,
                        length,
                        items,
                    })
                    .collect::<Vec<_>>();
                assert_eq!(
                    sections[SmallSection::Arrays.id() as usize],
                    ironhorse_snapshot::image::encode_arrays(&arrays)
                );
                drop(session);
                Rc::try_unwrap(store).unwrap().into_inner().close().unwrap();
            }
        }
    }

    #[test]
    fn sparse_array_successor_preserves_every_canonical_row_across_restarts() {
        use std::{cell::RefCell, rc::Rc};

        use ironhorse_snapshot::machine::{
            checkpoint_publication_to_store, resume_indexed_publication_at,
        };
        use ironhorse_snapshot::publication::PublicationRequest;
        use ironhorse_snapshot::store_sections::{split_small_state, SmallSection};

        let dir = common::TempDir::new("sparse-array-successor");
        let profile = [0x75; 32];
        let signature = array_owner_proof_publication_signature(profile);
        let (quiet, quiet_names) =
            ironhorse_compile::compile_atoms("var edited; edited[0];").unwrap();
        let (edit, edit_names) =
            ironhorse_compile::compile_atoms("var edited; edited[1] = 68;").unwrap();
        let run = |vm: &mut Interp, code, names| {
            let code = vm.relink_crank(code, &parse_symbols(names)).unwrap();
            let result = vm.run(&code);
            assert!(result.completed, "{:?}", result.halt);
            result.result
        };
        let export = |store: &SqliteHeapStore| {
            let frame = store.read_small_state().unwrap();
            split_small_state(&frame).unwrap()[SmallSection::Arrays.id() as usize].to_vec()
        };
        let reference = |vm: &Interp| {
            let rows = vm
                .arrays_snapshot()
                .into_iter()
                .map(|(owner, length, items)| ArrayImage {
                    owner,
                    length,
                    items,
                })
                .collect::<Vec<_>>();
            ironhorse_snapshot::image::encode_arrays(&rows)
        };

        let mut work = Vec::new();
        for size in [1_024, 40_256] {
            let path = dir.join(&format!("{size}.sqlite"));
            let source = format!(
                "lockdown(); var kept = new Map(); var edited = [1, 2];
                 for (let n = 0; n < {size};) {{
                   let a = {{mark:n}}, b = {{mark:n+1}}, c = {{mark:n+2}}, d = {{mark:n+3}},
                       e = {{mark:n+4}}, f = {{mark:n+5}}, g = {{mark:n+6}}, h = {{mark:n+7}};
                   kept.set(n++, a); kept.set(n++, b); kept.set(n++, c); kept.set(n++, d);
                   kept.set(n++, e); kept.set(n++, f); kept.set(n++, g); kept.set(n++, h);
                   [a,b,c,d,e,f,g,h];
                 }}"
            );
            let (seed, names) = ironhorse_compile::compile_atoms(&source).unwrap();
            let setup = || {
                let mut vm = Interp::new();
                vm.link_intrinsics(&parse_symbols(&names));
                let result = vm.run(&seed);
                assert!(result.completed, "{:?}", result.halt);
                vm
            };
            let mut resident = setup();
            let mut store =
                SqliteHeapStore::create_array_owner_proof_publication(&path, profile).unwrap();
            bootstrap_mutable_publication(setup(), &signature, &mut store, profile, b"seed")
                .unwrap();
            assert_eq!(export(&store), reference(&resident));
            store.close().unwrap();

            for frontier in 1..=2 {
                let store = Rc::new(RefCell::new(
                    SqliteHeapStore::open_array_owner_proof_publication(&path, profile).unwrap(),
                ));
                let metadata = store.borrow().read_publication_metadata(profile).unwrap();
                let mut session =
                    resume_indexed_publication_at(store.clone(), &signature, &metadata).unwrap();
                store
                    .borrow()
                    .conn
                    .execute_batch(
                        "CREATE TEMP TABLE array_writes (kind TEXT, owner INTEGER, item INTEGER);
                     CREATE TEMP TRIGGER item_write AFTER UPDATE ON indexed_array_item
                     BEGIN INSERT INTO array_writes VALUES ('item', NEW.owner, NEW.idx); END;
                     CREATE TEMP TRIGGER item_add AFTER INSERT ON indexed_array_item
                     BEGIN INSERT INTO array_writes VALUES ('item', NEW.owner, NEW.idx); END;
                     CREATE TEMP TRIGGER item_remove AFTER DELETE ON indexed_array_item
                     BEGIN INSERT INTO array_writes VALUES ('item', OLD.owner, OLD.idx); END;
                     CREATE TEMP TRIGGER frame_write AFTER UPDATE ON small_sections WHEN NEW.id=6
                     BEGIN INSERT INTO array_writes VALUES ('frame', 0, 0); END;",
                    )
                    .unwrap();
                if frontier == 2 {
                    assert_eq!(run(session.machine_mut(), &edit, &edit_names), "68");
                    assert_eq!(run(&mut resident, &edit, &edit_names), "68");
                } else {
                    assert_eq!(run(session.machine_mut(), &quiet, &quiet_names), "1");
                    assert_eq!(run(&mut resident, &quiet, &quiet_names), "1");
                }
                session.set_cranks(frontier);
                let request = PublicationRequest {
                    expected: metadata.head,
                    profile,
                    id: [frontier as u8; 16],
                    input_count: 1,
                    input_digest: [0x51; 32],
                    effects: Vec::new(),
                    transaction: b"sparse arrays".to_vec(),
                };
                if frontier == 2 && size == 1_024 {
                    let old = export(&store.borrow());
                    store
                        .borrow()
                        .conn
                        .execute_batch(
                            "CREATE TEMP TRIGGER array_abort BEFORE UPDATE ON array_proof_head
                         BEGIN SELECT RAISE(ABORT, 'array rollback control'); END;",
                        )
                        .unwrap();
                    assert!(checkpoint_publication_to_store(
                        &mut session,
                        &signature,
                        &mut *store.borrow_mut(),
                        &request,
                    )
                    .is_err());
                    assert_eq!(export(&store.borrow()), old);
                    assert_eq!(
                        store
                            .borrow()
                            .read_publication_metadata(profile)
                            .unwrap()
                            .head,
                        metadata.head
                    );
                    store
                        .borrow()
                        .conn
                        .execute_batch("DROP TRIGGER array_abort")
                        .unwrap();
                }
                let before = store.borrow().trial_read_counts().array;
                store.borrow().start_trial_read_trace();
                checkpoint_publication_to_store(
                    &mut session,
                    &signature,
                    &mut *store.borrow_mut(),
                    &request,
                )
                .unwrap();
                let after = store.borrow().trial_read_counts().array;
                let access = store.borrow().take_trial_read_trace();
                assert!(access.iter().all(|event| !matches!(event,
                    crate::trial_map::TrialReadAccess::SmallSection { id, .. }
                    if *id == SmallSection::Arrays.id()
                )));
                assert_eq!(after.directory_queries - before.directory_queries, 0);
                let reads = (
                    after.header_rows - before.header_rows,
                    after.item_rows - before.item_rows,
                    after.reference_rows - before.reference_rows,
                    after.proof_rows - before.proof_rows,
                    after.logical_bytes - before.logical_bytes,
                );
                eprintln!("Array successor size={size} frontier={frontier} reads={reads:?}");
                if frontier == 1 {
                    assert_eq!(reads, (0, 0, 0, 0, 0));
                } else {
                    assert_eq!(reads, (3, 3, 0, 8, 96));
                }
                let (writes, frames): (u32, u32) = store
                    .borrow()
                    .conn
                    .query_row(
                        "SELECT count(*), count(*) FILTER (WHERE kind='frame') FROM array_writes",
                        [],
                        |row| Ok((row.get(0)?, row.get(1)?)),
                    )
                    .unwrap();
                assert_eq!((writes, frames), (u32::from(frontier == 2), 0));
                eprintln!("Array successor size={size} frontier={frontier} item_writes={writes} frame_writes={frames}");
                work.push(reads);
                assert!(checkpoint_publication_to_store(
                    &mut session,
                    &signature,
                    &mut *store.borrow_mut(),
                    &request,
                )
                .is_err());
                drop(session);
                assert_eq!(export(&store.borrow()), reference(&resident));
                assert_eq!(
                    store
                        .borrow()
                        .read_publication_metadata(profile)
                        .unwrap()
                        .frontier,
                    frontier
                );
                Rc::try_unwrap(store).unwrap().into_inner().close().unwrap();
            }
        }
        assert_eq!(work[..2], work[2..]);
    }

    #[test]
    fn keyed_owner_proofs_require_the_new_layout_and_distinguish_deleted_pages() {
        let dir = common::TempDir::new("array-owner-proof-mode");
        let (code, names) = ironhorse_compile::compile_atoms(
            "lockdown(); var m = new Map(); m.set(1, 41); var empty = []; var one = [17];",
        )
        .unwrap();
        let seed = || {
            let mut machine = Interp::new();
            machine.link_intrinsics(&parse_symbols(&names));
            assert!(machine.run(&code).completed);
            machine
        };
        let profile = [0x42; 32];
        let proof = dir.join("proof.sqlite");
        let legacy = dir.join("legacy.sqlite");
        let machine = seed();
        let arrays = machine.arrays_snapshot();
        let one = arrays
            .iter()
            .find(|row| row.2 == [(0, ironhorse_vm::Slot::integer(17))])
            .unwrap()
            .0;
        let empty = arrays.iter().find(|row| row.1 == 0).unwrap().0;
        let mut store =
            SqliteHeapStore::create_array_owner_proof_publication(&proof, profile).unwrap();
        bootstrap_mutable_publication(
            machine,
            &array_owner_proof_publication_signature(profile),
            &mut store,
            profile,
            b"proof",
        )
        .unwrap();
        assert_eq!(
            store
                .indexed_array_header(empty)
                .unwrap()
                .unwrap()
                .item_count,
            0
        );
        assert_eq!(
            store.indexed_array_point(one, 0).unwrap(),
            StoredArrayPoint::Present(ironhorse_vm::Slot::integer(17))
        );
        store.close().unwrap();
        assert!(SqliteHeapStore::open_array_publication(&proof, profile).is_err());

        let orphan = dir.join("orphan.sqlite");
        std::fs::copy(&proof, &orphan).unwrap();
        let conn = Connection::open(&orphan).unwrap();
        conn.execute(
            "INSERT INTO array_proof_item_root VALUES (?1,?2)",
            params![u32::MAX - 1, &EMPTY[..]],
        )
        .unwrap();
        drop(conn);
        let store = SqliteHeapStore::open_array_owner_proof_publication(&orphan, profile).unwrap();
        assert_eq!(
            store.indexed_array_point(one, 0).unwrap(),
            StoredArrayPoint::Present(ironhorse_vm::Slot::integer(17))
        );
        assert!(matches!(
            store.read_small_state(),
            Err(StoreError::Snapshot(SnapshotError::Corrupt(
                "orphan Array projection or proof row"
            )))
        ));
        store.close().unwrap();

        let mut store = SqliteHeapStore::create_array_publication(&legacy, profile).unwrap();
        bootstrap_mutable_publication(
            seed(),
            &array_publication_signature(profile),
            &mut store,
            profile,
            b"legacy",
        )
        .unwrap();
        store.close().unwrap();
        assert!(SqliteHeapStore::open_array_owner_proof_publication(&legacy, profile).is_err());

        let store = SqliteHeapStore::open_array_owner_proof_publication(&proof, profile).unwrap();
        let snapshot = store.read_publication(profile).unwrap();
        store.close().unwrap();
        let raw = Connection::open(&proof).unwrap();
        assert_eq!(
            raw.execute(
                "DELETE FROM array_proof_page WHERE domain=?1 AND depth=3 AND prefix=0",
                params![one]
            )
            .unwrap(),
            1,
        );
        raw.close().unwrap();
        let store = SqliteHeapStore::open_array_owner_proof_publication(&proof, profile).unwrap();
        assert!(matches!(
            store.indexed_array_point(one, 0),
            Err(StoreError::Snapshot(SnapshotError::Corrupt(
                "missing occupied Array proof page"
            )))
        ));
        assert_eq!(store.read_publication(profile).unwrap(), snapshot);
    }
}
