//! Admission and SQLite record-addressing checks for the opt-in Map pilot.
mod common;

use std::cell::RefCell;
use std::rc::Rc;

use ironhorse_snapshot::machine::{
    begin_store_session, catch_store_fault, checkpoint_to_store, full_collect,
    resume_from_store_lazy,
};
use ironhorse_snapshot::{
    decode_slot, HeapStore, Signature, SnapshotError, StoreError, SLOT_RECORD_BYTES,
};
use ironhorse_store_sqlite::trial_map::{trial_signature, TrialReadAccess};
use ironhorse_store_sqlite::SqliteHeapStore;
use ironhorse_vm::{parse_symbols, Interp, Kind, Payload};

fn seed(path: &std::path::Path, source: &str, signature: &Signature) {
    let (code, names) = ironhorse_compile::compile_atoms(source).unwrap();
    let mut vm = Interp::new();
    vm.link_intrinsics(&parse_symbols(&names));
    assert!(vm.run(&code).completed);
    let mut store = SqliteHeapStore::open(path).unwrap();
    begin_store_session(vm, signature, &mut store)
        .map_err(|(_, err)| err)
        .unwrap();
    store.close().unwrap();
}

fn number_key(n: f64) -> [u8; 9] {
    let mut key = [0; 9];
    key[1..].copy_from_slice(&n.to_bits().to_be_bytes());
    key
}

#[test]
fn conversion_is_explicit_and_records_are_addressable() {
    let dir = common::TempDir::new("m4-admission");
    let source = dir.join("source.sqlite");
    let copy = dir.join("successor.sqlite");
    let signature = Signature::new("m4-fixture-source");
    seed(
        &source,
        "globalThis.m = new Map([[1, {marker: 1009}], [2, {marker: 2003}]])",
        &signature,
    );
    assert!(matches!(
        SqliteHeapStore::open_trial_maps(&source),
        Err(StoreError::Unsupported(_)),
    ));
    std::fs::copy(&source, &copy).unwrap();
    let mut conversion = SqliteHeapStore::open(&copy).unwrap();
    assert_eq!(conversion.convert_trial_maps(&signature).unwrap(), 2);
    conversion.close().unwrap();
    assert!(matches!(
        SqliteHeapStore::open(&copy),
        Err(StoreError::Unsupported(_)),
    ));
    let legacy = SqliteHeapStore::open(&source).unwrap();
    assert_eq!(legacy.manifest().unwrap().signature, signature);

    let store = SqliteHeapStore::open_trial_maps(&copy).unwrap();
    assert_eq!(store.manifest().unwrap().signature, trial_signature());
    let headers = store.trial_map_headers().unwrap();
    assert_eq!(headers.len(), 1);
    assert_eq!(headers[0].count, 2);
    let owner = headers[0].owner;
    store.start_trial_read_trace();
    let row = store
        .trial_map_by_key(owner, number_key(2.0))
        .unwrap()
        .unwrap();
    assert_eq!(row.ordinal, 1);
    let Payload::Reference(value) = row.value.value else {
        panic!("fixture value is an object");
    };
    let body = store.read_slot_record(value.0).unwrap();
    assert_eq!(body.len(), SLOT_RECORD_BYTES);
    decode_slot(&body).unwrap();
    assert!(store
        .trial_map_by_key(owner, number_key(3.0))
        .unwrap()
        .is_none());
    let trace = store.take_trial_read_trace();
    assert!(matches!(
        trace.as_slice(),
        [TrialReadAccess::Header { .. }, TrialReadAccess::MapRow { ordinal: 1, .. },
         TrialReadAccess::SlotKind { index: kind_index },
         TrialReadAccess::SlotRecord { index, bytes: SLOT_RECORD_BYTES }, TrialReadAccess::Header { .. }]
            if *index == value.0 && *kind_index == value.0
    ));
    assert_eq!(store.trial_map_by_ordinal(owner, 1).unwrap(), row);
    let counts = store.trial_read_counts();
    assert_eq!(
        (counts.key_reads, counts.order_reads, counts.rows),
        (2, 1, 2)
    );
    assert_eq!((counts.slot_pages, counts.full_scan_steps), (0, 0));
    assert!(counts.vm_steps > 0);
    assert_eq!(store.trial_map_order_block(owner, 1, 2).unwrap(), vec![row]);
}

#[test]
fn conversion_refuses_a_historical_map_cursor() {
    let dir = common::TempDir::new("m4-cursor-admission");
    let path = dir.join("fixture.sqlite");
    let signature = Signature::new("m4-fixture-source");
    seed(
        &path,
        "globalThis.m = new Map([[1, 1009]]); globalThis.cursor = m.entries();",
        &signature,
    );
    let mut store = SqliteHeapStore::open(&path).unwrap();
    let prior = store.manifest().unwrap();
    assert!(matches!(
        store.convert_trial_maps(&signature),
        Err(StoreError::Unsupported(
            "historical collection cursor in native Map fixture"
        ))
    ));
    assert_eq!(store.manifest().unwrap(), prior);
    store.close().unwrap();
    assert!(matches!(
        SqliteHeapStore::open_trial_maps(&path),
        Err(StoreError::Unsupported(_)),
    ));
}

#[test]
fn corrupt_references_and_order_fail_at_the_adapter() {
    let dir = common::TempDir::new("m4-corrupt-order");
    let path = dir.join("fixture.sqlite");
    let signature = Signature::new("m4-fixture-source");
    seed(
        &path,
        "globalThis.m = new Map([[1, 1009], [2, { marker: 4 }]]);",
        &signature,
    );
    let mut store = SqliteHeapStore::open(&path).unwrap();
    store.convert_trial_maps(&signature).unwrap();
    let owner = store.trial_map_headers().unwrap()[0].owner;
    let entry = store.trial_map_by_ordinal(owner, 1).unwrap();
    let Payload::Reference(value) = entry.value.value else {
        panic!("fixture value is an object");
    };
    store.close().unwrap();

    let edit = rusqlite::Connection::open(&path).unwrap();
    edit.execute(
        "UPDATE trial_slot_record SET kind = 255 WHERE slot = ?1",
        [value.0],
    )
    .unwrap();
    edit.close().unwrap();
    let store = SqliteHeapStore::open_trial_maps(&path).unwrap();
    assert!(matches!(
        store.trial_map_by_key(owner, number_key(2.0)),
        Err(StoreError::Snapshot(_))
    ));
    assert!(matches!(
        store.trial_map_by_ordinal(owner, 1),
        Err(StoreError::Snapshot(_))
    ));
    assert!(matches!(
        store.visit_trial_map_order(owner, &mut |_| {}),
        Err(StoreError::Snapshot(_))
    ));
    store.close().unwrap();

    let edit = rusqlite::Connection::open(&path).unwrap();
    edit.execute(
        "UPDATE trial_slot_record SET kind = ?2 WHERE slot = ?1",
        [value.0, Kind::Instance as u32],
    )
    .unwrap();
    edit.execute(
        "INSERT INTO trial_free_slot (slot, seg) VALUES (?1, 0)",
        [value.0],
    )
    .unwrap();
    edit.close().unwrap();
    let store = SqliteHeapStore::open_trial_maps(&path).unwrap();
    assert!(matches!(
        store.trial_map_by_key(owner, number_key(2.0)),
        Err(StoreError::Snapshot(_))
    ));
    assert!(matches!(
        store.visit_trial_map_order(owner, &mut |_| {}),
        Err(StoreError::Snapshot(_))
    ));
    store.close().unwrap();

    let edit = rusqlite::Connection::open(&path).unwrap();
    edit.execute(
        "DELETE FROM trial_map_row WHERE owner = ?1 AND ordinal = 1",
        [owner],
    )
    .unwrap();
    edit.close().unwrap();
    let store = SqliteHeapStore::open_trial_maps(&path).unwrap();
    assert!(matches!(
        store.trial_map_order_block(owner, 0, 2),
        Err(StoreError::MissingRow("trial map order", 1))
    ));
    assert!(matches!(
        store.visit_trial_map_order(owner, &mut |_| {}),
        Err(StoreError::MissingRow("trial map order", 1))
    ));
}

#[test]
fn retiring_last_owner_survives_close_and_commit_failure() {
    let dir = common::TempDir::new("m4-retire");
    let path = dir.join("fixture.sqlite");
    let signature = Signature::new("m4-fixture-source");
    seed(
        &path,
        "globalThis.m = new Map([[1, 1009], [2, 2003]]);",
        &signature,
    );
    let mut fixture = SqliteHeapStore::open(&path).unwrap();
    fixture.convert_trial_maps(&signature).unwrap();
    fixture.close().unwrap();

    let signature = trial_signature();
    let store = Rc::new(RefCell::new(
        SqliteHeapStore::open_trial_maps(&path).unwrap(),
    ));
    let mut session = resume_from_store_lazy(store.clone(), &signature).unwrap();
    let (code, names) = ironhorse_compile::compile_atoms("globalThis.m = null;").unwrap();
    let code = session
        .machine_mut()
        .relink_crank(&code, &parse_symbols(&names))
        .unwrap();
    assert!(session.machine_mut().run(&code).completed);
    catch_store_fault(|| checkpoint_to_store(&mut session, &signature, &mut *store.borrow_mut()))
        .expect("commit removal of root");
    catch_store_fault(|| full_collect(&mut session, &*store.borrow()))
        .expect("collect retired owner");
    let prior = store.borrow().manifest().unwrap();
    store.borrow().arm_trial_commit_failure().unwrap();
    assert!(checkpoint_to_store(&mut session, &signature, &mut *store.borrow_mut()).is_err());
    assert_eq!(store.borrow().manifest().unwrap(), prior);
    assert_eq!(store.borrow().trial_map_headers().unwrap()[0].count, 2);
    store.borrow().disarm_trial_commit_failure().unwrap();
    checkpoint_to_store(&mut session, &signature, &mut *store.borrow_mut()).unwrap();
    assert!(store.borrow().trial_map_headers().unwrap().is_empty());
    drop(session);
    Rc::try_unwrap(store).unwrap().into_inner().close().unwrap();

    let store = SqliteHeapStore::open_trial_maps(&path).unwrap();
    assert!(store.trial_map_headers().unwrap().is_empty());
    assert_ne!(store.manifest().unwrap().token, prior.token);
}

#[test]
fn successor_checkpoint_rejects_another_boot_compatible_signature() {
    let dir = common::TempDir::new("m4-checkpoint-signature");
    let path = dir.join("fixture.sqlite");
    let original = Signature::new("m4-fixture-source");
    seed(&path, "globalThis.m = new Map([[1, 1009]]);", &original);
    let mut fixture = SqliteHeapStore::open(&path).unwrap();
    fixture.convert_trial_maps(&original).unwrap();
    fixture.close().unwrap();

    let signature = trial_signature();
    let store = Rc::new(RefCell::new(
        SqliteHeapStore::open_trial_maps(&path).unwrap(),
    ));
    let prior = store.borrow().manifest().unwrap();
    let mut session = resume_from_store_lazy(store.clone(), &signature).unwrap();
    let different = Signature::new("m4-other-worker");
    assert!(matches!(
        catch_store_fault(|| checkpoint_to_store(&mut session, &different, &mut *store.borrow_mut())),
        Err(StoreError::Snapshot(SnapshotError::SignatureMismatch { expected, found }))
            if expected == signature && found == different
    ));
    drop(session);
    Rc::try_unwrap(store).unwrap().into_inner().close().unwrap();
    let store = SqliteHeapStore::open_trial_maps(&path).unwrap();
    assert_eq!(store.manifest().unwrap(), prior);
}

#[test]
fn dirty_checkpoint_retries_without_faulting_a_cold_sibling() {
    use ironhorse_snapshot::store::derive_page_edges;
    use ironhorse_snapshot::{decode_slots, SLOTS_PER_PAGE};

    let dir = common::TempDir::new("m4-dirty-sibling");
    let path = dir.join("fixture.sqlite");
    let original = Signature::new("m4-fixture-source");
    seed(
        &path,
        "globalThis.m = new Map([[1, {marker: 1009}], [2, {marker: 2003}]])",
        &original,
    );
    let mut fixture = SqliteHeapStore::open(&path).unwrap();
    fixture.convert_trial_maps(&original).unwrap();
    let owner = fixture.trial_map_headers().unwrap()[0].owner;
    let Payload::Reference(sibling) = fixture.trial_map_by_ordinal(owner, 1).unwrap().value.value
    else {
        panic!("expected an ordinary object value");
    };
    // The own marker body is distinct from the validated instance identity.
    let sibling = decode_slot(&fixture.read_slot_record(sibling.0).unwrap())
        .unwrap()
        .next;
    let sibling_page = sibling.0 / SLOTS_PER_PAGE;
    let sibling_bytes = fixture.read_slot_record(sibling.0).unwrap();
    fixture.close().unwrap();

    let signature = trial_signature();
    let store = Rc::new(RefCell::new(
        SqliteHeapStore::open_trial_maps(&path).unwrap(),
    ));
    let mut session = resume_from_store_lazy(store.clone(), &signature).unwrap();
    let (code, names) = ironhorse_compile::compile_atoms("var m; m.get(1).marker = 1013;").unwrap();
    let code = session
        .machine_mut()
        .relink_crank(&code, &parse_symbols(&names))
        .unwrap();
    assert!(session.machine_mut().run(&code).completed);
    let slots = session.machine().slots();
    let dirty = slots.dirty_record_indices().unwrap();
    assert!(dirty
        .iter()
        .any(|index| index / SLOTS_PER_PAGE == sibling_page));
    assert!(!dirty.contains(&sibling.0));
    assert!(slots.slot_record_for_checkpoint(sibling.0).is_none());
    let attempts = slots.slot_record_residency().unwrap().source_read_attempts;

    let before = store.borrow().manifest().unwrap();
    let initial_attempts = store
        .borrow()
        .trial_read_counts()
        .slot_record_update_attempts;
    store.borrow().start_trial_read_trace();
    store.borrow().arm_trial_commit_failure().unwrap();
    assert!(catch_store_fault(|| {
        checkpoint_to_store(&mut session, &signature, &mut *store.borrow_mut())
    })
    .is_err());
    assert_eq!(store.borrow().manifest().unwrap(), before);
    assert_eq!(
        session.machine().slots().dirty_record_indices(),
        Some(dirty.clone())
    );

    store.borrow().disarm_trial_commit_failure().unwrap();
    assert_eq!(
        catch_store_fault(|| {
            checkpoint_to_store(&mut session, &signature, &mut *store.borrow_mut())
        })
        .unwrap(),
        before.epoch + 1
    );
    let slots = session.machine().slots();
    assert_eq!(slots.dirty_record_indices(), Some(vec![]));
    assert_eq!(
        slots.slot_record_residency().unwrap().source_read_attempts,
        attempts
    );
    assert!(slots.slot_record_for_checkpoint(sibling.0).is_none());

    let trace = store.borrow().take_trial_read_trace();
    assert_eq!(
        trace
            .iter()
            .filter(|event| matches!(event,
            TrialReadAccess::SlotProjections { page, .. } if *page == sibling_page))
            .count(),
        2
    );
    assert!(!trace
        .iter()
        .any(|event| matches!(event, TrialReadAccess::SlotRecord { .. })));
    assert_eq!(
        store
            .borrow()
            .trial_read_counts()
            .slot_record_update_attempts
            - initial_attempts,
        2 * dirty.len() as u64,
    );
    drop(session);
    Rc::try_unwrap(store).unwrap().into_inner().close().unwrap();

    let store = SqliteHeapStore::open_trial_maps(&path).unwrap();
    let summary = store.page_edges().unwrap();
    for page in dirty
        .iter()
        .map(|index| index / SLOTS_PER_PAGE)
        .collect::<std::collections::BTreeSet<_>>()
    {
        let bytes = store.read_slot_page(page).unwrap();
        assert_eq!(
            derive_page_edges(page, &decode_slots(&bytes).unwrap()),
            summary[page as usize]
        );
    }
    assert_eq!(store.read_slot_record(sibling.0).unwrap(), sibling_bytes);
    for index in dirty {
        let bytes = store.read_slot_page(index / SLOTS_PER_PAGE).unwrap();
        let offset = (index % SLOTS_PER_PAGE) as usize * SLOT_RECORD_BYTES;
        assert_eq!(
            store.read_slot_record(index).unwrap(),
            bytes[offset..offset + SLOT_RECORD_BYTES]
        );
    }
}
