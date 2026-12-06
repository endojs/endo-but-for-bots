use super::*;

#[test]
fn a1_and_g2_refuse_crossed_programs_and_stores() {
    use ironhorse_snapshot::StoreError;
    assert_ne!(catalog(2, true).profile(), catalog(2, false).profile());
    for allocator in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("mode.db");
        let correct = catalog(2, allocator).profile();
        let wrong = catalog(2, !allocator).profile();
        let create = if allocator {
            SqliteHeapStore::create_allocator_collection_publication(&path, correct)
        } else {
            SqliteHeapStore::create_collection_publication(&path, correct)
        }
        .unwrap();
        assert!(matches!(
            DeliveryMachine::create_indexed(create, catalog(2, !allocator), Limits::default(), b""),
            Err(Error::Rejected("wrong Map publication mode")),
        ));
        // A rejected fresh bootstrap leaves the reserved SQLite file unstamped.
        let raw = rusqlite::Connection::open(&path).unwrap();
        assert_eq!(
            raw.query_row("PRAGMA application_id", [], |row| row.get::<_, i32>(0))
                .unwrap(),
            0
        );
        drop(raw);

        let path = dir.path().join("committed.db");
        let create = if allocator {
            SqliteHeapStore::create_allocator_collection_publication(&path, correct)
        } else {
            SqliteHeapStore::create_collection_publication(&path, correct)
        }
        .unwrap();
        let open = |profile| {
            if allocator {
                SqliteHeapStore::open_allocator_collection_publication(&path, profile)
            } else {
                SqliteHeapStore::open_collection_publication(&path, profile)
            }
        };
        let mut machine =
            DeliveryMachine::create_indexed(create, catalog(2, allocator), Limits::default(), b"")
                .unwrap();
        machine.deliver(1, "clear", FUEL).unwrap();
        let checkpoint = settle(&mut machine, 1, 1, &[]);
        machine.into_store().close().unwrap();

        assert!(matches!(
            open(wrong),
            Err(StoreError::Snapshot(
                ironhorse_snapshot::SnapshotError::SignatureMismatch { .. }
            ))
        ));
        let wrong_physical = if allocator {
            SqliteHeapStore::open_collection_publication(&path, correct)
        } else {
            SqliteHeapStore::open_allocator_collection_publication(&path, correct)
        };
        assert!(matches!(wrong_physical, Err(StoreError::Unsupported(_))));
        assert!(matches!(
            DeliveryMachine::resume_indexed(
                open(correct).unwrap(),
                catalog(2, !allocator),
                Limits::default()
            ),
            Err(Error::Rejected("wrong Map publication mode")),
        ));
        let mut machine = DeliveryMachine::resume_indexed(
            open(correct).unwrap(),
            catalog(2, allocator),
            Limits::default(),
        )
        .unwrap();
        assert_eq!(machine.committed().unwrap(), checkpoint);
        machine.deliver(2, "point", FUEL).unwrap();
        settle(&mut machine, 2, 2, &[&[41, 1]]);
        println!("allocator={allocator}: wrong create, correct format with wrong catalog, wrong physical format, and wrong Program rejected before mutation");
    }
}

#[test]
fn pruning_keeps_allocator_order_and_following_guest_receipts() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("prune.db");
    let profile = catalog(SMALL, true).profile();
    let mut machine = DeliveryMachine::create_indexed(
        SqliteHeapStore::create_allocator_collection_publication(&path, profile).unwrap(),
        catalog(SMALL, true),
        Limits::default(),
        b"",
    )
    .unwrap();
    machine.deliver(1, "clear", FUEL).unwrap();
    let stale = settle(&mut machine, 1, 1, &[]).head;
    machine.collect(2, FUEL).unwrap();
    let head = settle(&mut machine, 2, 2, &[]);
    let store = machine.into_store();
    let allocator = packed_free(&store);
    assert!(allocator.len() > FREE_SEG_ENTRIES as usize);
    let manifest = store.manifest().unwrap();
    let map = store.mutable_map_directory().unwrap();
    store.close().unwrap();
    let retained = dir.path().join("retained.db");
    let raw = rusqlite::Connection::open(&path).unwrap();
    let checkpoint: (i64, i64, i64) = raw
        .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?))
        })
        .unwrap();
    assert_eq!(checkpoint, (0, 0, 0));
    drop(raw);
    std::fs::copy(&path, &retained).unwrap();
    let mut store = open_sqlite(&path, SMALL);
    assert!(store
        .prune_retired_map_rows(catalog(SMALL, false).profile(), head.head, 1)
        .is_err());
    assert!(store.prune_retired_map_rows(profile, stale, 1).is_err());
    let slices = [1024, 1024, 1024, 1024, 1, 0];
    for removed in slices {
        assert_eq!(
            store
                .prune_retired_map_rows(profile, head.head, 1024)
                .unwrap(),
            removed
        );
        assert_eq!(store.read_publication(profile).unwrap(), head);
    }
    assert_eq!(packed_free(&store), allocator);
    assert_eq!(store.manifest().unwrap(), manifest);
    assert_eq!(store.mutable_map_directory().unwrap(), map);
    store.close().unwrap();
    let read_and_notify = |path| {
        let mut machine = DeliveryMachine::resume_indexed(
            open_sqlite(path, SMALL),
            catalog(SMALL, true),
            Limits::default(),
        )
        .unwrap();
        assert_eq!(machine.committed().unwrap(), head);
        let point = machine.deliver(3, "point", FUEL).unwrap();
        settle(&mut machine, 3, 3, &[&[41, 1]]);
        let notification = machine.notify_finalizations(4, FUEL).unwrap();
        settle(&mut machine, 4, 4, &[&[41, 1], NOTICE]);
        (point, notification)
    };
    let receipts = read_and_notify(&path);
    assert_eq!(receipts, read_and_notify(&retained));
    println!("A1 pruned {slices:?}; retained head, packed order, manifest, and live Map unchanged; point/notification receipts {receipts:?}");
}

#[test]
fn collection_requires_the_exact_host_recovery_allowance() {
    const COLLECTOR: u128 = 373_837_906_318_696;
    const ALLOCATOR: u128 = 4_311_744_512;
    let dir = tempfile::tempdir().unwrap();
    let fresh = |label: &str, max_recovery_work| {
        let path = dir.path().join(format!("{label}.db"));
        let limits = Limits {
            max_recovery_work,
            ..Limits::default()
        };
        let program = catalog(2, true);
        let profile = program.profile_for(limits);
        let store =
            SqliteHeapStore::create_allocator_collection_publication(&path, profile).unwrap();
        (
            path,
            limits,
            profile,
            DeliveryMachine::create_indexed(store, program, limits, b"quote").unwrap(),
        )
    };
    let (_, _, _, mut reference) = fresh("reference", Limits::default().max_recovery_work);
    let base = reference.usage().recovery_reserve;
    let receipt = reference.collect(1, FUEL).unwrap();
    let complete = reference.usage().recovery_reserve;
    let pre = base + COLLECTOR + ALLOCATOR;
    assert!(complete > pre);
    reference.into_store().close().unwrap();

    for (label, budget, reason, reads_body) in [
        (
            "collection-short",
            base + COLLECTOR - 1,
            "collection replay work",
            false,
        ),
        ("allocator-short", pre - 1, "allocator replay work", false),
        ("pre-exact", pre, "extended recovery work", true),
        (
            "complete-short",
            complete - 1,
            "extended recovery work",
            true,
        ),
    ] {
        let (path, limits, profile, mut machine) = fresh(label, budget);
        let predecessor = machine.committed().unwrap();
        let result = machine.collect(1, FUEL);
        assert!(
            matches!(result, Err(Error::Capacity(actual)) if actual == reason),
            "{label}: {result:?}"
        );
        assert_eq!(machine.usage().inputs, 0);
        assert_eq!(machine.committed().unwrap(), predecessor);
        let store = machine.into_store();
        assert_eq!(store.trial_read_counts().rows > 0, reads_body, "{label}");
        store.close().unwrap();
        let mut machine = DeliveryMachine::resume_indexed(
            SqliteHeapStore::open_allocator_collection_publication(&path, profile).unwrap(),
            catalog(2, true),
            limits,
        )
        .unwrap();
        assert_eq!(machine.committed().unwrap(), predecessor);
        machine.deliver(1, "point", FUEL).unwrap();
        settle(&mut machine, 1, 1, &[&[0, 2]]);
        println!("{label}: budget={budget}, refused {reason}, read_body={reads_body}, predecessor reusable");
    }
    let (_, _, _, mut exact) = fresh("complete-exact", complete);
    assert_eq!(exact.collect(1, FUEL).unwrap(), receipt);
    assert_eq!(exact.usage().recovery_reserve, complete);
    settle(&mut exact, 1, 1, &[]);
    println!("base={base} pre={pre} complete={complete} receipt={receipt:?}");
}
