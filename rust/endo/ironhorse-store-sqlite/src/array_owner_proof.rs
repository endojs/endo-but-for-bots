//! Linked occupancy for the opt-in native M4AP Array proof trial.
//!
//! The checkpoint's generation binds the directory and resource total to the
//! same SQLite transaction as the ordinary Array rows and publication head.

use ironhorse_snapshot::image::ArrayImage;
use ironhorse_snapshot::store::StoredArrayPoint;
use ironhorse_snapshot::{SnapshotError, StoreError, StoreManifest};
use rusqlite::{params, Connection, OptionalExtension, Transaction};

use crate::{indexed_array, indexed_publication_generation, sql_err};

type Bitmap = [u8; 32];
const EMPTY: Bitmap = [0; 32];
const OWNERS: i64 = -1;

struct Head {
    owners: Bitmap,
    charge: u64,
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
    let row: Option<(Vec<u8>, rusqlite::types::Value)> = conn
        .query_row(
            "SELECT owners, charge FROM array_proof_head WHERE single = 1 AND generation = ?1",
            params![&indexed_publication_generation(manifest)[..]],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .map_err(sql_err)?;
    metered(meter, if row.is_some() { 40 } else { 0 });
    let (owners, charge) = row.ok_or_else(|| corrupt("Array proof generation mismatch"))?;
    let rusqlite::types::Value::Integer(charge) = charge else {
        return Err(corrupt("invalid Array proof charge"));
    };
    let charge = u64::try_from(charge).map_err(|_| corrupt("invalid Array proof charge"))?;
    Ok(Head {
        owners: bitmap(owners)?,
        charge,
    })
}

fn write_head(
    tx: &Transaction<'_>,
    manifest: &StoreManifest,
    head: &Head,
) -> Result<(), StoreError> {
    let charge = i64::try_from(head.charge).map_err(|_| corrupt("invalid Array proof charge"))?;
    tx.execute(
        "INSERT INTO array_proof_head VALUES (1,?1,?2,?3)
         ON CONFLICT(single) DO UPDATE SET
           generation = excluded.generation, owners = excluded.owners, charge = excluded.charge",
        params![
            &indexed_publication_generation(manifest)[..],
            &head.owners[..],
            charge
        ],
    )
    .map_err(sql_err)?;
    Ok(())
}

pub(crate) fn check_head(conn: &Connection, manifest: &StoreManifest) -> Result<(), StoreError> {
    read_head(conn, manifest, None).map(drop)
}

pub(crate) fn read_charge(
    conn: &Connection,
    manifest: &StoreManifest,
    meter: &indexed_array::ReadMeter,
) -> Result<u64, StoreError> {
    Ok(read_head(conn, manifest, Some(meter))?.charge)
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

fn insert(tx: &Transaction<'_>, head: &mut Head, row: &ArrayImage) -> Result<(), StoreError> {
    set_membership(tx, OWNERS, &mut head.owners, row.owner, true)?;
    let mut items = EMPTY;
    for &(index, _) in &row.items {
        set_membership(tx, i64::from(row.owner), &mut items, index, true)?;
    }
    write_item_root(tx, row.owner, &items)?;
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
    head.charge = charge_delta(head.charge, charge(row)?, 0)?;
    Ok(())
}

fn edit(
    tx: &Transaction<'_>,
    head: &mut Head,
    before: &ArrayImage,
    after: &ArrayImage,
) -> Result<(), StoreError> {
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
           generation BLOB NOT NULL, owners BLOB NOT NULL, charge INTEGER NOT NULL);
         CREATE TABLE array_proof_item_root (owner INTEGER PRIMARY KEY, bits BLOB NOT NULL);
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
