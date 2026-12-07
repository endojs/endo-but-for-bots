//! Storage-specific coverage for mutable publication tuples and bounded SQL projections.
#![forbid(unsafe_code)]

mod common;

use std::path::Path;

use ironhorse_compile::{compile_atoms_goal, Goal};
use ironhorse_snapshot::machine::{
    bootstrap_mutable_publication, checkpoint_publication_to_store, resume_indexed_publication_at,
};
use ironhorse_snapshot::publication::PublicationRequest;
use ironhorse_snapshot::store::{StoreFailure, STORE_SCHEMA_VERSION};
use ironhorse_snapshot::{HeapStore, Signature, StoreError};
use ironhorse_store_sqlite::trial_map::TrialReadAccess;
use ironhorse_store_sqlite::{
    collection_publication_signature, cursor_publication_signature, indexed_publication_signature,
    mutable_publication_signature, reference_publication_signature, SqliteHeapStore,
};
use ironhorse_vm::trial_map::successor::Base;
use ironhorse_vm::trial_map::trial_map_key;
use ironhorse_vm::{parse_symbols, Interp, Kind, Payload, Slot, SlotIndex};

const PROFILE: [u8; 32] = [0xa5; 32];

fn seed_vm() -> Interp {
    initializer("lockdown(); var m = new Map(); m.set(1, 41); m.set(2, 42); m.set(3, 43);")
}

fn initializer(source: &str) -> Interp {
    let (code, names) = compile_atoms_goal(source, Goal::Script, true).unwrap();
    let mut vm = Interp::new();
    vm.set_slot_ceiling(16_000_000).unwrap();
    vm.set_chunk_ceiling(512 * 1024 * 1024).unwrap();
    vm.link_intrinsics(&parse_symbols(&names));
    let out = vm.run(&code);
    assert!(out.completed, "{:?}", out.halt);
    vm
}

fn seed_reference(path: &Path, vm: Interp) {
    let mut store = SqliteHeapStore::create_reference_publication(path, PROFILE).unwrap();
    bootstrap_mutable_publication(
        vm,
        &reference_publication_signature(PROFILE),
        &mut store,
        PROFILE,
        b"seed",
    )
    .unwrap();
    store.close().unwrap();
}

#[test]
fn reference_format_fences_hold_with_scalar_rows() {
    use std::cell::RefCell;
    use std::rc::Rc;

    let dir = common::TempDir::new("reference-format");
    let path = dir.join("reference");
    let cursor = dir.join("cursor");
    let signature = reference_publication_signature(PROFILE);
    assert_eq!(
        signature,
        Signature::new(format!("IH-M4R-1/{}", "a5".repeat(32)))
    );
    assert!(SqliteHeapStore::open_reference_publication(&path, PROFILE).is_err());
    assert!(!path.exists());
    let mut reference_store =
        SqliteHeapStore::create_reference_publication(dir.join("reserved-reference"), PROFILE)
            .unwrap();
    let mut cursor_store =
        SqliteHeapStore::create_cursor_publication(dir.join("reserved-cursor"), PROFILE).unwrap();
    for (store, wrong_signature) in [
        (&mut reference_store, cursor_publication_signature(PROFILE)),
        (&mut cursor_store, signature.clone()),
    ] {
        assert!(bootstrap_mutable_publication(
            seed_vm(),
            &wrong_signature,
            store,
            PROFILE,
            b"cross-mode",
        )
        .is_err());
        assert!(matches!(store.manifest(), Err(StoreError::Empty)));
    }
    seed_reference(&path, seed_vm());
    seed_cursor(&cursor);
    let before = std::fs::read(&path).unwrap();
    let conn = rusqlite::Connection::open(&path).unwrap();
    let application_id: i32 = conn
        .query_row("PRAGMA application_id", [], |r| r.get(0))
        .unwrap();
    assert_eq!(application_id, i32::from_be_bytes(*b"M4R1"));
    conn.close().unwrap();
    assert!(SqliteHeapStore::open_reference_publication(&path, [0; 32]).is_err());
    assert!(SqliteHeapStore::open_reference_publication(&cursor, PROFILE).is_err());
    assert!(SqliteHeapStore::create_reference_publication(&cursor, PROFILE).is_err());
    assert!(SqliteHeapStore::open_cursor_publication(&path, PROFILE).is_err());
    assert!(SqliteHeapStore::open_mutable_publication(&path, PROFILE).is_err());
    assert!(SqliteHeapStore::open_indexed_publication(&path, PROFILE).is_err());
    assert!(SqliteHeapStore::open_trial_maps(&path).is_err());
    assert!(SqliteHeapStore::open_publication(&path, PROFILE).is_err());
    assert!(SqliteHeapStore::open(&path).is_err());
    assert_eq!(std::fs::read(&path).unwrap(), before);

    let store = Rc::new(RefCell::new(
        SqliteHeapStore::open_reference_publication(&path, PROFILE).unwrap(),
    ));
    assert!(store.borrow().supports_reference_publication());
    assert!(store.borrow().supports_cursor_publication());
    assert!(store.borrow().supports_mutable_publication());
    assert!(store.borrow().supports_slot_records());
    assert_eq!(
        store.borrow().manifest().unwrap().store_schema,
        STORE_SCHEMA_VERSION,
    );
    let metadata = store.borrow().read_publication_metadata(PROFILE).unwrap();
    assert!(resume_indexed_publication_at(
        store.clone(),
        &cursor_publication_signature(PROFILE),
        &metadata
    )
    .is_err());
    resume_indexed_publication_at(store.clone(), &signature, &metadata).unwrap();
    assert_eq!(store.borrow().trial_read_counts().slot_kind_reads, 0);
}

#[test]
fn collection_format_retires_directory_without_rewriting_inventory() {
    use std::{cell::RefCell, rc::Rc};

    let dir = common::TempDir::new("collection-format");
    let path = dir.join("collection");
    let reference = dir.join("reference");
    seed_reference(&reference, seed_vm());
    assert!(SqliteHeapStore::open_collection_publication(&reference, PROFILE).is_err());

    let signature = collection_publication_signature(PROFILE);
    assert_eq!(
        signature,
        Signature::new(format!("IH-M6G-1/{}", "a5".repeat(32)))
    );
    let mut store = SqliteHeapStore::create_collection_publication(&path, PROFILE).unwrap();
    bootstrap_mutable_publication(
        initializer("lockdown(); var m = new Map([[1, {}]]); m = undefined; 0;"),
        &signature,
        &mut store,
        PROFILE,
        b"seed",
    )
    .unwrap();
    let retired = base(&store);
    let inventory = store.mutable_map_directory().unwrap().1;
    let store = Rc::new(RefCell::new(store));
    let old = store.borrow().read_publication_metadata(PROFILE).unwrap();
    let mut session = resume_indexed_publication_at(store.clone(), &signature, &old).unwrap();
    let result = session
        .run_indexed_collection(
            &*store.borrow(),
            old.head,
            ironhorse_vm::DeliveryLimits {
                fuel: 65_536,
                max_output_records: 0,
                max_output_bytes: 0,
            },
        )
        .unwrap()
        .unwrap();
    assert!(result.outputs.is_empty());
    assert_eq!(base(&store.borrow()), retired);
    assert_eq!(
        store.borrow().read_publication_metadata(PROFILE).unwrap(),
        old
    );

    session.set_cranks(1);
    checkpoint_publication_to_store(
        &mut session,
        &signature,
        &mut *store.borrow_mut(),
        &PublicationRequest {
            expected: old.head,
            profile: PROFILE,
            id: [1; 16],
            input_count: 1,
            input_digest: [0; 32],
            effects: vec![],
            transaction: b"collection".to_vec(),
        },
    )
    .unwrap();
    drop(session);
    Rc::try_unwrap(store).unwrap().into_inner().close().unwrap();

    assert!(SqliteHeapStore::open_reference_publication(&path, PROFILE).is_err());
    assert!(SqliteHeapStore::open_cursor_publication(&path, PROFILE).is_err());
    assert!(SqliteHeapStore::open(&path).is_err());

    let conn = rusqlite::Connection::open(&path).unwrap();
    let app: i32 = conn
        .query_row("PRAGMA application_id", [], |row| row.get(0))
        .unwrap();
    assert_eq!(app, i32::from_be_bytes(*b"M6G1"));
    let retained: (Option<u32>, u64, u64) = conn
        .query_row(
            "SELECT owner, namespace_watermark, (SELECT count(*) FROM mutable_map_row)
             FROM mutable_map_control WHERE id = 1",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .unwrap();
    assert_eq!(retained, (None, 1, inventory.rows));
    conn.close().unwrap();

    let store = Rc::new(RefCell::new(
        SqliteHeapStore::open_collection_publication(&path, PROFILE).unwrap(),
    ));
    assert_eq!(
        store.borrow().mutable_map_directory().unwrap(),
        (vec![], inventory)
    );
    let stale = Base {
        epoch: store.borrow().manifest().unwrap().epoch,
        header: retired.header,
    };
    assert!(store.borrow().mutable_map_at_or_after(stale, 0).is_err());
    let metadata = store.borrow().read_publication_metadata(PROFILE).unwrap();
    assert_eq!(metadata.frontier, 1);
    resume_indexed_publication_at(store.clone(), &signature, &metadata).unwrap();
}

#[test]
fn reclaiming_collection_requires_its_own_format_and_no_attached_vm() {
    use std::{cell::RefCell, rc::Rc};

    let dir = common::TempDir::new("reclaiming-collection-format");
    let collection_path = dir.join("collection");
    let reclaiming_path = dir.join("reclaiming");
    let signature = collection_publication_signature(PROFILE);
    let mut collection =
        SqliteHeapStore::create_collection_publication(&collection_path, PROFILE).unwrap();
    let mut reclaiming =
        SqliteHeapStore::create_reclaiming_collection_publication(&reclaiming_path, PROFILE)
            .unwrap();
    for store in [&mut collection, &mut reclaiming] {
        bootstrap_mutable_publication(seed_vm(), &signature, store, PROFILE, b"seed").unwrap();
    }
    let head = collection.read_publication_metadata(PROFILE).unwrap().head;
    assert!(matches!(
        collection.prune_retired_map_rows(PROFILE, head, 1),
        Err(StoreError::Unsupported(_)),
    ));
    collection.close().unwrap();
    reclaiming.close().unwrap();

    assert!(
        SqliteHeapStore::open_reclaiming_collection_publication(&collection_path, PROFILE).is_err()
    );
    assert!(SqliteHeapStore::open_collection_publication(&reclaiming_path, PROFILE).is_err());
    assert!(SqliteHeapStore::open(&reclaiming_path).is_err());
    {
        let conn = rusqlite::Connection::open(&reclaiming_path).unwrap();
        let application_id: i32 = conn
            .query_row("PRAGMA application_id", [], |row| row.get(0))
            .unwrap();
        assert_eq!(application_id, i32::from_be_bytes(*b"M6P1"));
    }

    let store = Rc::new(RefCell::new(
        SqliteHeapStore::open_reclaiming_collection_publication(&reclaiming_path, PROFILE).unwrap(),
    ));
    let metadata = store.borrow().read_publication_metadata(PROFILE).unwrap();
    let session = resume_indexed_publication_at(store.clone(), &signature, &metadata).unwrap();
    assert_eq!(
        store
            .borrow_mut()
            .prune_retired_map_rows(PROFILE, metadata.head, 1),
        Err(StoreError::Unsupported("indexed store is already attached")),
    );
    drop(session);
    assert_eq!(
        store
            .borrow_mut()
            .prune_retired_map_rows(PROFILE, metadata.head, 1)
            .unwrap(),
        0,
    );
}

fn reference_index(slot: Slot) -> u32 {
    let Payload::Reference(index) = slot.value else {
        panic!("expected reference slot, got {slot:?}");
    };
    index.0
}

fn base(store: &SqliteHeapStore) -> Base {
    Base {
        epoch: store.manifest().unwrap().epoch,
        header: store.mutable_map_directory().unwrap().0[0],
    }
}

#[test]
fn reference_seeks_validate_selected_locators_without_bodies() {
    let dir = common::TempDir::new("reference-projections");
    let path = dir.join("reference");
    seed_reference(
        &path,
        initializer("lockdown(); var k = {}; var m = new Map([[globalThis, k], [k, {}]]);"),
    );
    let store = SqliteHeapStore::open_reference_publication(&path, PROFILE).unwrap();
    let base_row = base(&store);
    let global_key =
        trial_map_key(Slot::of(Kind::Reference, Payload::Reference(SlotIndex(0)))).unwrap();
    for (tag, bits) in [
        (0, (-0.0f64).to_bits()),
        (0, 0x7ff8_0000_0000_0001),
        (1, u64::from(u32::MAX)),
        (1, 1 << 32),
        (2, 0),
    ] {
        let mut key = [tag; 9];
        key[1..].copy_from_slice(&bits.to_be_bytes());
        assert!(store.mutable_map_by_key(base_row, key).is_err(), "{key:?}");
    }
    // A canonical unregistered object identity is comparable without probing
    // its locator. The caller owns liveness of its lookup operand.
    let fresh_key = trial_map_key(Slot::of(
        Kind::Reference,
        Payload::Reference(SlotIndex(store.manifest().unwrap().slot_count)),
    ))
    .unwrap();
    assert_eq!(store.mutable_map_by_key(base_row, fresh_key).unwrap(), None);
    assert_eq!(store.trial_read_counts().slot_kind_reads, 0);
    store.start_trial_read_trace();
    let row = store
        .mutable_map_by_key(base_row, global_key)
        .unwrap()
        .unwrap();
    assert_eq!(
        row,
        store.mutable_map_at_or_after(base_row, 0).unwrap().unwrap()
    );
    assert_eq!(reference_index(row.key), 0);
    let value = reference_index(row.value);
    let counts = store.trial_read_counts();
    assert_eq!(
        (counts.slot_kind_reads, counts.slot_kind_projections),
        (4, 4)
    );
    assert_eq!(
        (counts.slot_records, counts.rows, counts.full_scan_steps),
        (0, 2, 0)
    );
    let mut trace = store.take_trial_read_trace();
    assert!(!trace
        .iter()
        .any(|event| matches!(event, TrialReadAccess::SlotRecord { .. })));
    trace.retain(|event| matches!(event, TrialReadAccess::SlotKind { .. }));
    assert_eq!(
        trace,
        [
            TrialReadAccess::SlotKind { index: 0 },
            TrialReadAccess::SlotKind { index: value }
        ]
        .repeat(2)
    );
    store.close().unwrap();

    for (name, damage, attempts, projections) in [
        (
            "free-value",
            format!("INSERT INTO trial_free_slot VALUES ({value}, 0)"),
            2,
            2,
        ),
        (
            "wrong-kind-key",
            format!(
                "UPDATE trial_slot_record SET kind = {} WHERE slot = 0",
                Kind::Integer as u8
            ),
            1,
            1,
        ),
        (
            "missing-value",
            format!("DELETE FROM trial_slot_record WHERE slot = {value}"),
            2,
            1,
        ),
        (
            "wide-key",
            "UPDATE mutable_map_row SET key = x'010000000100000000' WHERE ordinal = 0".to_string(),
            0,
            0,
        ),
        (
            "mismatched-key",
            "UPDATE mutable_map_row SET key = x'010000000000000001' WHERE ordinal = 0".to_string(),
            0,
            0,
        ),
    ] {
        let copy = dir.join(name);
        std::fs::copy(&path, &copy).unwrap();
        let conn = rusqlite::Connection::open(&copy).unwrap();
        conn.execute_batch(&damage).unwrap();
        conn.close().unwrap();
        let store = SqliteHeapStore::open_reference_publication(&copy, PROFILE).unwrap();
        let base_row = base(&store);
        assert_eq!(
            store
                .mutable_map_at_or_after(base_row, 0)
                .unwrap_err()
                .classify(),
            StoreFailure::Poisoned,
            "{name}"
        );
        if projections > 0 {
            let error = store.mutable_map_by_key(base_row, global_key).unwrap_err();
            assert_eq!(error.classify(), StoreFailure::Poisoned, "{name}");
            if name == "missing-value" {
                assert!(
                    matches!(error, StoreError::MissingRow("trial map reference", index) if index == value)
                );
            }
        }
        let multiplier = if projections > 0 { 2 } else { 1 };
        let counts = store.trial_read_counts();
        assert_eq!(counts.slot_kind_reads, attempts * multiplier, "{name}");
        assert_eq!(
            counts.slot_kind_projections,
            projections * multiplier,
            "{name}"
        );
        assert_eq!(
            (counts.slot_records, counts.full_scan_steps),
            (0, 0),
            "{name}"
        );
        store.close().unwrap();
    }
}

#[test]
fn reference_puts_validate_synchronized_slots_and_rollback() {
    use std::cell::RefCell;
    use std::rc::Rc;

    use ironhorse_snapshot::machine::checkpoint_publication_to_store;
    use ironhorse_snapshot::publication::{PublicationRequest, Reconciliation};

    let dir = common::TempDir::new("reference-candidate");
    let wrong_kind = format!(
        "UPDATE trial_slot_record SET kind = {} WHERE slot = NEW.slot",
        Kind::Integer as u8
    );
    for (name, fault, expected_class, checks, projections) in [
        ("valid", None, None, 2, 2),
        (
            "invalid",
            Some(wrong_kind.as_str()),
            Some(StoreFailure::Refused),
            1,
            1,
        ),
        (
            "missing",
            Some("DELETE FROM trial_slot_record WHERE slot = NEW.slot"),
            Some(StoreFailure::Poisoned),
            1,
            0,
        ),
    ] {
        let path = dir.join(name);
        seed_reference(&path, seed_vm());
        let conn = rusqlite::Connection::open(&path).unwrap();
        let free_before: Vec<u32> = conn
            .prepare("SELECT slot FROM trial_free_slot ORDER BY slot")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        if let Some(fault) = fault {
            // Induce a candidate validation fault after projection sync, for
            // either growth at the tail or reuse of a previously free slot.
            for action in ["INSERT", "UPDATE"] {
                conn.execute_batch(&format!(
                    "CREATE TRIGGER poison_after_{action} AFTER {action} ON trial_slot_record
                     WHEN NEW.kind = {}
                     BEGIN
                       {fault};
                     END;",
                    Kind::Instance as u8,
                ))
                .unwrap();
            }
        }
        conn.close().unwrap();

        let store = Rc::new(RefCell::new(
            SqliteHeapStore::open_reference_publication(&path, PROFILE).unwrap(),
        ));
        let signature = reference_publication_signature(PROFILE);
        let before = store.borrow().read_publication_metadata(PROFILE).unwrap();
        let manifest_before = store.borrow().manifest().unwrap();
        let base_before = base(&store.borrow());
        let mut session =
            resume_indexed_publication_at(store.clone(), &signature, &before).unwrap();
        let (code, names) = compile_atoms_goal(
            "var m; m.set({}, {marker: 73}); m.size;",
            Goal::Script,
            true,
        )
        .unwrap();
        let vm = session.machine_mut();
        let code = vm.relink_crank(&code, &parse_symbols(&names)).unwrap();
        let result = vm.run(&code);
        assert!(result.completed, "{:?}", result.halt);
        assert_eq!(result.result, "4");
        session.set_cranks(1);
        let request = PublicationRequest {
            expected: before.head,
            profile: PROFILE,
            id: [9; 16],
            input_count: 1,
            input_digest: [43; 32],
            effects: vec![],
            transaction: b"fresh-reference".to_vec(),
        };
        let counts_before = store.borrow().trial_read_counts();
        let result = checkpoint_publication_to_store(
            &mut session,
            &signature,
            &mut *store.borrow_mut(),
            &request,
        );
        let counts_after = store.borrow().trial_read_counts();
        assert_eq!(
            counts_after.slot_kind_reads - counts_before.slot_kind_reads,
            checks
        );
        assert_eq!(
            counts_after.slot_kind_projections - counts_before.slot_kind_projections,
            projections
        );
        assert_eq!(counts_after.full_scan_steps, counts_before.full_scan_steps);
        let canonical_checks = counts_after.slot_patch_records - counts_before.slot_patch_records;
        assert_eq!(
            counts_after.slot_records - counts_before.slot_records,
            canonical_checks
        );
        assert_eq!(counts_after.slot_pages, counts_before.slot_pages);
        if let Some(expected_class) = expected_class {
            assert_eq!(
                canonical_checks, 0,
                "reference admission must precede canonical writes"
            );
            let error = result.unwrap_err();
            assert_eq!(error.classify(), expected_class);
            if expected_class == StoreFailure::Refused {
                assert!(matches!(error, StoreError::BatchRejected(_)));
            } else {
                assert!(matches!(
                    error,
                    StoreError::MissingRow("trial map reference", _)
                ));
            }
            assert_eq!(store.borrow().manifest().unwrap(), manifest_before);
            assert_eq!(base(&store.borrow()), base_before);
        } else {
            result.unwrap();
        }
        drop(session);
        Rc::try_unwrap(store).unwrap().into_inner().close().unwrap();

        let store = SqliteHeapStore::open_reference_publication(&path, PROFILE).unwrap();
        let snapshot = store.read_publication(PROFILE).unwrap();
        if fault.is_some() {
            assert_eq!(snapshot.reconcile(&request, true), Reconciliation::Absent);
            assert_eq!(base(&store), base_before);
            assert_eq!(store.manifest().unwrap(), manifest_before);
            assert_eq!(store.mutable_map_at_or_after(base_before, 3).unwrap(), None);
        } else {
            assert_eq!(
                snapshot.reconcile(&request, true),
                Reconciliation::Committed
            );
            let base_after = base(&store);
            let row = store
                .mutable_map_at_or_after(base_after, 3)
                .unwrap()
                .unwrap();
            for slot in [row.key, row.value] {
                let index = reference_index(slot);
                assert!(
                    index >= manifest_before.slot_count
                        || free_before.binary_search(&index).is_ok(),
                    "fresh instance {index} was live in the old geometry"
                );
            }
            assert_eq!(
                store
                    .mutable_map_by_key(base_after, row.canonical_key)
                    .unwrap(),
                Some(row)
            );
            assert!(store.mutable_map_at_or_after(base_before, 3).is_err());
        }
        store.close().unwrap();
    }
}

fn seed(path: &Path) {
    let mut store = SqliteHeapStore::create_mutable_publication(path, PROFILE).unwrap();
    bootstrap_mutable_publication(
        seed_vm(),
        &mutable_publication_signature(PROFILE),
        &mut store,
        PROFILE,
        b"seed",
    )
    .unwrap();
    store.close().unwrap();
}

fn seed_cursor(path: &Path) {
    let mut store = SqliteHeapStore::create_cursor_publication(path, PROFILE).unwrap();
    bootstrap_mutable_publication(
        seed_vm(),
        &cursor_publication_signature(PROFILE),
        &mut store,
        PROFILE,
        b"seed",
    )
    .unwrap();
    store.close().unwrap();
}

#[test]
fn cursor_format_fences_hold_without_cursor_records() {
    use std::cell::RefCell;
    use std::rc::Rc;

    let dir = common::TempDir::new("cursor-format");
    let cursor = dir.join("cursor");
    let point = dir.join("point");
    let cursor_signature = cursor_publication_signature(PROFILE);
    assert_eq!(
        cursor_signature,
        Signature::new(format!("IH-M4C-1/{}", "a5".repeat(32)))
    );
    assert!(SqliteHeapStore::open_cursor_publication(&cursor, PROFILE).is_err());
    assert!(!cursor.exists());
    let mut reserved_cursor =
        SqliteHeapStore::create_cursor_publication(dir.join("reserved-cursor"), PROFILE).unwrap();
    let mut reserved_point =
        SqliteHeapStore::create_mutable_publication(dir.join("reserved-point"), PROFILE).unwrap();
    for (store, wrong_signature) in [
        (&mut reserved_cursor, mutable_publication_signature(PROFILE)),
        (&mut reserved_point, cursor_signature),
    ] {
        assert!(bootstrap_mutable_publication(
            seed_vm(),
            &wrong_signature,
            store,
            PROFILE,
            b"cross-mode",
        )
        .is_err());
        assert!(matches!(store.manifest(), Err(StoreError::Empty)));
    }
    seed_cursor(&cursor);
    seed(&point);
    let before = std::fs::read(&cursor).unwrap();

    assert!(SqliteHeapStore::open_cursor_publication(&cursor, [0; 32]).is_err());
    assert!(SqliteHeapStore::open_cursor_publication(&point, PROFILE).is_err());
    assert!(SqliteHeapStore::open_mutable_publication(&cursor, PROFILE).is_err());
    assert!(SqliteHeapStore::open_indexed_publication(&cursor, PROFILE).is_err());
    assert!(SqliteHeapStore::open_trial_maps(&cursor).is_err());
    assert!(SqliteHeapStore::open_publication(&cursor, PROFILE).is_err());
    assert!(SqliteHeapStore::open(&cursor).is_err());
    assert!(SqliteHeapStore::create_cursor_publication(&point, PROFILE).is_err());
    assert!(SqliteHeapStore::create_mutable_publication(&cursor, PROFILE).is_err());
    assert!(SqliteHeapStore::create_indexed_publication(&cursor, PROFILE).is_err());
    assert_eq!(std::fs::read(&cursor).unwrap(), before);

    let conn = rusqlite::Connection::open(&cursor).unwrap();
    let app_id: i32 = conn
        .query_row("PRAGMA application_id", [], |row| row.get(0))
        .unwrap();
    assert_eq!(app_id.to_be_bytes(), *b"M4C1");
    conn.close().unwrap();

    let point_store = Rc::new(RefCell::new(
        SqliteHeapStore::open_mutable_publication(&point, PROFILE).unwrap(),
    ));
    let metadata = point_store
        .borrow()
        .read_publication_metadata(PROFILE)
        .unwrap();
    assert!(resume_indexed_publication_at(
        point_store,
        &cursor_publication_signature(PROFILE),
        &metadata,
    )
    .is_err());

    let store = Rc::new(RefCell::new(
        SqliteHeapStore::open_cursor_publication(&cursor, PROFILE).unwrap(),
    ));
    assert!(store.borrow().supports_slot_records());
    assert!(store.borrow().supports_mutable_publication());
    assert!(store.borrow().supports_cursor_publication());
    assert_eq!(
        store.borrow().manifest().unwrap().store_schema,
        STORE_SCHEMA_VERSION,
    );
    assert_eq!(
        store.borrow().manifest().unwrap().signature,
        cursor_publication_signature(PROFILE),
    );
    let metadata = store.borrow().read_publication_metadata(PROFILE).unwrap();
    for signature in [
        mutable_publication_signature(PROFILE),
        indexed_publication_signature(PROFILE),
        cursor_publication_signature([0; 32]),
    ] {
        assert!(resume_indexed_publication_at(store.clone(), &signature, &metadata).is_err());
    }
    resume_indexed_publication_at(
        store.clone(),
        &cursor_publication_signature(PROFILE),
        &metadata,
    )
    .unwrap();
    let counts = store.borrow().trial_read_counts();
    assert_eq!(
        (counts.key_reads, counts.order_reads, counts.rows),
        (0, 0, 0)
    );
}

#[test]
fn cursor_seeks_have_constant_sql_work_over_sparse_and_retired_histories() {
    let dir = common::TempDir::new("cursor-sparse");
    let measure = |name, gap: u64, retired: u64| {
        let path = dir.join(name);
        seed_cursor(&path);
        let conn = rusqlite::Connection::open(&path).unwrap();
        // Seed one row per retired generation, followed by three live rows
        // with monotonic ordinals, without performing intervening deliveries.
        let first = retired;
        let middle = first + gap;
        let last = middle + gap;
        conn.execute(
            "UPDATE mutable_map_row SET generation = ?1, ordinal = ?1 + ordinal * ?2",
            [retired, gap],
        )
        .unwrap();
        conn.execute(
            "UPDATE mutable_map_header SET generation = ?1, next_ordinal = ?2",
            [retired, last + 1],
        )
        .unwrap();
        conn.execute(
            "WITH RECURSIVE ordinals(n) AS (
               SELECT 0 UNION ALL SELECT n + 1 FROM ordinals WHERE n + 1 < ?1
             )
             INSERT INTO mutable_map_row
             SELECT namespace, n, n, key, key_slot, value_slot
             FROM ordinals CROSS JOIN mutable_map_row
             WHERE namespace = 1 AND generation = ?1 AND ordinal = ?1",
            [retired],
        )
        .unwrap();
        conn.execute(
            "UPDATE mutable_map_control SET retained_rows = ?1, retained_bytes = ?1 * 65",
            [retired + 3],
        )
        .unwrap();
        conn.close().unwrap();

        let store = SqliteHeapStore::open_cursor_publication(&path, PROFILE).unwrap();
        let (headers, inventory) = store.mutable_map_directory().unwrap();
        assert_eq!(inventory.rows, retired + 3);
        let base = Base {
            epoch: store.manifest().unwrap().epoch,
            header: headers[0],
        };
        assert_eq!(base.header.scope.generation, retired);
        let before = store.trial_read_counts();
        store.start_trial_read_trace();
        let key = trial_map_key(Slot::integer(2)).unwrap();
        assert_eq!(
            store
                .mutable_map_by_key(base, key)
                .unwrap()
                .unwrap()
                .order
                .ordinal,
            middle
        );
        let missing = trial_map_key(Slot::integer(41)).unwrap();
        assert_eq!(store.mutable_map_by_key(base, missing).unwrap(), None);
        assert_eq!(
            store
                .mutable_map_at_or_after(base, first + 1)
                .unwrap()
                .unwrap()
                .order
                .ordinal,
            middle
        );
        assert_eq!(store.mutable_map_at_or_after(base, last + 1).unwrap(), None);
        assert_eq!(
            store
                .mutable_map_predecessor(base, middle)
                .unwrap()
                .unwrap()
                .ordinal,
            first
        );
        assert_eq!(
            store
                .mutable_map_successor(base, middle)
                .unwrap()
                .unwrap()
                .ordinal,
            last
        );
        assert_eq!(store.mutable_map_predecessor(base, 0).unwrap(), None);
        assert_eq!(store.mutable_map_successor(base, last).unwrap(), None);

        let counts = store.trial_read_counts();
        assert_eq!(counts.key_reads - before.key_reads, 2);
        assert_eq!(counts.order_reads - before.order_reads, 6);
        assert_eq!(counts.rows - before.rows, 2);
        assert_eq!(
            counts.mutable_order_projections - before.mutable_order_projections,
            2
        );
        assert_eq!(counts.full_scan_steps - before.full_scan_steps, 0);
        assert_eq!(
            counts.logical_bytes - before.logical_bytes,
            8 * 32 + 2 * (24 + 9 + 20 + 20) + 2 * 24
        );
        assert_eq!(store.take_trial_read_trace().len(), 12);
        counts.vm_steps - before.vm_steps
    };
    let short_steps = measure("short", 1, 1);
    let long_steps = measure("long", u64::from(u32::MAX) + 1, 4096);
    assert!(short_steps > 0);
    assert_eq!(short_steps, long_steps);
}

#[test]
fn format_gates_refuse_mixed_tuples_without_rewriting_the_file() {
    let dir = common::TempDir::new("mutable-map-format");
    let path = dir.join("mutable");
    seed(&path);
    let before = std::fs::read(&path).unwrap();
    assert!(SqliteHeapStore::create_mutable_publication(&path, PROFILE).is_err());
    assert!(SqliteHeapStore::open_mutable_publication(&path, [0; 32]).is_err());
    assert!(SqliteHeapStore::open_indexed_publication(&path, PROFILE).is_err());
    assert!(SqliteHeapStore::open_trial_maps(&path).is_err());
    assert!(SqliteHeapStore::open_publication(&path, PROFILE).is_err());
    assert!(SqliteHeapStore::open(&path).is_err());
    assert_eq!(std::fs::read(&path).unwrap(), before);

    for damage in [
        "DROP INDEX mutable_map_by_key; CREATE UNIQUE INDEX mutable_map_by_key
         ON mutable_map_row (generation, namespace, key)",
        "CREATE TABLE trial_map_header (owner INTEGER PRIMARY KEY)",
        "DELETE FROM meta WHERE key = 'native-publication:indexed-v1:generation'",
        "UPDATE mutable_map_control SET retained_bytes = retained_bytes + 1",
        "UPDATE mutable_map_header SET owner = owner - 1",
    ] {
        let copy = dir.join("damaged");
        std::fs::copy(&path, &copy).unwrap();
        let conn = rusqlite::Connection::open(&copy).unwrap();
        conn.execute_batch(damage).unwrap();
        conn.close().unwrap();
        let before = std::fs::read(&copy).unwrap();
        assert!(
            SqliteHeapStore::open_mutable_publication(&copy, PROFILE).is_err(),
            "{damage}"
        );
        assert_eq!(std::fs::read(&copy).unwrap(), before, "{damage}");
    }
}

#[test]
fn selected_range_and_neighbor_queries_preserve_wide_ordinals_and_faults() {
    let dir = common::TempDir::new("mutable-map-projections");
    let path = dir.join("mutable");
    seed(&path);
    let high = i64::MAX as u64 - 1;
    let conn = rusqlite::Connection::open(&path).unwrap();
    conn.execute(
        "UPDATE mutable_map_row SET ordinal = ?1 WHERE ordinal = 1",
        [high],
    )
    .unwrap();
    conn.execute(
        "UPDATE mutable_map_header SET next_ordinal = ?1",
        [high + 1],
    )
    .unwrap();
    // A malformed payload at a live ordinal still permits that ordinal's
    // neighbor-only projection. Point lookup must surface the codec fault.
    conn.execute(
        "UPDATE mutable_map_row SET value_slot = zeroblob(20) WHERE ordinal = 2",
        [],
    )
    .unwrap();
    conn.close().unwrap();

    let store = SqliteHeapStore::open_mutable_publication(&path, PROFILE).unwrap();
    let (headers, inventory) = store.mutable_map_directory().unwrap();
    let base = Base {
        epoch: store.manifest().unwrap().epoch,
        header: headers[0],
    };
    assert_eq!((inventory.rows, inventory.bytes), (3, 195));
    assert_eq!(
        store
            .mutable_map_successor(base, 0)
            .unwrap()
            .unwrap()
            .ordinal,
        2
    );
    assert_eq!(
        store
            .mutable_map_predecessor(base, high)
            .unwrap()
            .unwrap()
            .ordinal,
        2
    );
    let row = store.mutable_map_at_or_after(base, 3).unwrap().unwrap();
    assert_eq!(row.order.ordinal, high);
    assert_eq!(row.key, Slot::integer(2));
    assert_eq!(store.mutable_map_at_or_after(base, high + 1).unwrap(), None);
    let key = trial_map_key(Slot::integer(3)).unwrap();
    assert!(matches!(
        store.mutable_map_by_key(base, key),
        Err(StoreError::Snapshot(_))
    ));
    assert!(store
        .mutable_map_by_key(
            Base {
                epoch: base.epoch + 1,
                ..base
            },
            key
        )
        .is_err());
    assert!(store
        .mutable_map_by_key(
            Base {
                header: ironhorse_vm::trial_map::successor::Header {
                    count: 2,
                    ..base.header
                },
                ..base
            },
            key,
        )
        .is_err());
    let counts = store.trial_read_counts();
    assert_eq!(counts.mutable_order_projections, 2);
    assert_eq!(counts.rows, 2);
    assert_eq!(counts.full_scan_steps, 0);
    store.close().unwrap();
}

#[test]
fn delete_reinsert_and_generation_clear_share_the_publication_rollback_boundary() {
    use std::cell::RefCell;
    use std::rc::Rc;

    use ironhorse_snapshot::machine::{
        checkpoint_publication_to_store, resume_indexed_publication_at,
    };
    use ironhorse_snapshot::publication::{PublicationRequest, Reconciliation};

    let dir = common::TempDir::new("mutable-map-publish");
    let path = dir.join("mutable");
    seed(&path);
    let store = Rc::new(RefCell::new(
        SqliteHeapStore::open_mutable_publication(&path, PROFILE).unwrap(),
    ));
    let signature = mutable_publication_signature(PROFILE);
    let before = store.borrow().read_publication_metadata(PROFILE).unwrap();
    let mut session = resume_indexed_publication_at(store.clone(), &signature, &before).unwrap();

    let run = |session: &mut ironhorse_snapshot::machine::StoreSession, source: &str| {
        let (code, names) = compile_atoms_goal(source, Goal::Script, true).unwrap();
        let vm = session.machine_mut();
        let code = vm.relink_crank(&code, &parse_symbols(&names)).unwrap();
        let result = vm.run(&code);
        assert!(result.completed, "{:?}", result.halt);
        result.result
    };

    assert_eq!(
        run(&mut session, "var m; m.delete(1); m.set(1, 71); m.get(1);"),
        "71"
    );
    session.set_cranks(1);
    let request = PublicationRequest {
        expected: before.head,
        profile: PROFILE,
        id: [7; 16],
        input_count: 1,
        input_digest: [15; 32],
        effects: vec![],
        transaction: b"first".to_vec(),
    };
    store.borrow().arm_trial_commit_failure().unwrap();
    assert!(checkpoint_publication_to_store(
        &mut session,
        &signature,
        &mut *store.borrow_mut(),
        &request,
    )
    .is_err());

    let snapshot = store.borrow().read_publication(PROFILE).unwrap();
    assert_eq!(snapshot.reconcile(&request, true), Reconciliation::Absent);
    let (headers, inventory) = store.borrow().mutable_map_directory().unwrap();
    let base = Base {
        epoch: store.borrow().manifest().unwrap().epoch,
        header: headers[0],
    };
    let key = trial_map_key(Slot::integer(1)).unwrap();
    assert_eq!(inventory.rows, 3);
    let original = store
        .borrow()
        .mutable_map_by_key(base, key)
        .unwrap()
        .unwrap();
    assert_eq!(
        (original.order.ordinal, original.value),
        (0, Slot::integer(41))
    );

    store.borrow().disarm_trial_commit_failure().unwrap();
    checkpoint_publication_to_store(&mut session, &signature, &mut *store.borrow_mut(), &request)
        .unwrap();
    let snapshot = store.borrow().read_publication(PROFILE).unwrap();
    assert_eq!(
        snapshot.reconcile(&request, true),
        Reconciliation::Committed
    );
    assert_eq!(run(&mut session, "var m; m.clear(); m.size;"), "0");
    session.set_cranks(2);
    let next = PublicationRequest {
        expected: snapshot.head,
        id: [8; 16],
        transaction: b"second".to_vec(),
        ..request
    };
    let counts = store.borrow().trial_read_counts();
    // Both the rolled-back attempt and the retry staged one delete and one put.
    assert_eq!(counts.mutable_row_delete_attempts, 2);
    assert_eq!(counts.mutable_row_put_attempts, 2);
    assert_eq!(counts.mutable_write_payload_bytes, 2 * (24 + 65 + 32));
    checkpoint_publication_to_store(&mut session, &signature, &mut *store.borrow_mut(), &next)
        .unwrap();
    let after = store.borrow().trial_read_counts();
    assert_eq!(after.entry_update_attempts, counts.entry_update_attempts);
    assert_eq!(
        after.header_update_attempts,
        counts.header_update_attempts + 1
    );
    assert_eq!(
        after.mutable_write_payload_bytes,
        counts.mutable_write_payload_bytes + 32
    );
    assert_eq!(after.mutable_control_update_attempts, 0);
    drop(session);
    Rc::try_unwrap(store).unwrap().into_inner().close().unwrap();

    let store = SqliteHeapStore::open_mutable_publication(&path, PROFILE).unwrap();
    let (headers, inventory) = store.mutable_map_directory().unwrap();
    let header = headers[0];
    assert_eq!(
        (header.count, header.scope.generation, header.next_ordinal),
        (0, 1, 4)
    );
    assert_eq!((inventory.rows, inventory.bytes), (3, 195));
    assert_eq!(
        store
            .read_publication(PROFILE)
            .unwrap()
            .reconcile(&next, true),
        Reconciliation::Committed
    );
    store.close().unwrap();
    let conn = rusqlite::Connection::open(&path).unwrap();
    let mut stmt = conn
        .prepare("SELECT ordinal FROM mutable_map_row WHERE generation = 0 ORDER BY ordinal")
        .unwrap();
    let ordinals: Vec<i64> = stmt
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(ordinals, vec![1, 2, 3]);
}
