//! Storage-specific coverage for the M4P2 tuple and bounded SQL projections.
#![forbid(unsafe_code)]

mod common;

use std::path::Path;

use ironhorse_compile::{compile_atoms_goal, Goal};
use ironhorse_snapshot::machine::bootstrap_mutable_publication;
use ironhorse_snapshot::{HeapStore, StoreError};
use ironhorse_store_sqlite::{mutable_publication_signature, SqliteHeapStore};
use ironhorse_vm::trial_map::successor::Base;
use ironhorse_vm::trial_map::trial_map_key;
use ironhorse_vm::{parse_symbols, Interp, Slot};

const PROFILE: [u8; 32] = [0xa5; 32];

fn seed(path: &Path) {
    let (code, names) = compile_atoms_goal(
        "lockdown(); var m = new Map(); m.set(1, 41); m.set(2, 42); m.set(3, 43);",
        Goal::Script,
        true,
    )
    .unwrap();
    let mut vm = Interp::new();
    vm.set_slot_ceiling(16_000_000).unwrap();
    vm.set_chunk_ceiling(512 * 1024 * 1024).unwrap();
    vm.link_intrinsics(&parse_symbols(&names));
    let out = vm.run(&code);
    assert!(out.completed, "{:?}", out.halt);
    let mut store = SqliteHeapStore::create_mutable_publication(path, PROFILE).unwrap();
    bootstrap_mutable_publication(
        vm,
        &mutable_publication_signature(PROFILE),
        &mut store,
        PROFILE,
        b"seed",
    )
    .unwrap();
    store.close().unwrap();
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
