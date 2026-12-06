//! Ordered collection and finalization through native delivery and publication.
#![cfg(feature = "native-delivery")]
#![forbid(unsafe_code)]

use endo::ironhorse_delivery::{DeliveryMachine, Error, Limits, Program};
use ironhorse_snapshot::store::{HeapStore, MemoryStore};
use ironhorse_store_sqlite::SqliteHeapStore;

const FUEL: u64 = 1_000_000_000;
const TAG: u32 = 7;
const INIT: &str = r#"
    globalThis.map = new Map();
    globalThis.alias = map;
    globalThis.box = {
        registry: new FinalizationRegistry(held => {
            emit(new Uint8Array([held]));
            Promise.resolve().then(() => emit(new Uint8Array([held + 100])));
        })
    };
    globalThis.unregisterToken = {};
    globalThis.deadBox = {
        registry: new FinalizationRegistry(held => emit(new Uint8Array([held])))
    };
    (() => {
        const old = { label: 11 };
        const current = { label: 22 };
        const key = { label: 33 };
        const deleted = { label: 44 };
        key.cycle = { back: key };
        const obsolete = { label: 55 };
        map.set(9, obsolete);
        globalThis.obsoleteRef = new WeakRef(obsolete);
        globalThis.refs = [old, current, key, deleted].map(value => new WeakRef(value));
        box.registry.register(old, 11);
        box.registry.register(old, 77, unregisterToken);
        box.registry.register(current, 22);
        box.registry.register(key, 33);
        box.registry.register(deleted, 44);
        box.registry.register(obsolete, 55);
        deadBox.registry.register(deleted, 99);
        globalThis.mapRef = new WeakRef(map);
    })();
    0;
"#;
const SCRIPTS: &[(&str, &str)] = &[
    (
        "seed",
        r#"
        (() => {
            const [old, current, key, deleted] = refs.map(ref => ref.deref());
            map.clear();
            map.set(1, old);
            map.set(2, current);
            map.set(key, current);
            map.set(3, deleted);
        })();
        0;
        "#,
    ),
    (
        "edit",
        r#"
        (() => {
            const current = alias.get(2);
            if (alias.set(1, current) !== map || !map.delete(3)) throw 1;
            deadBox = undefined;
        })();
        0;
        "#,
    ),
    (
        "read",
        r#"
        (() => {
            const values = refs.map(ref => ref.deref());
            if (map !== undefined) {
                if (alias !== map || alias.get(1) !== values[1] || alias.get(2) !== values[1] ||
                    alias.get(values[2]) !== values[1] || values[2].cycle.back !== values[2]) throw 2;
            }
            emit(new Uint8Array([
                ...values.map(value => value === undefined ? 0 : value.label),
                mapRef.deref() !== undefined,
                obsoleteRef.deref() !== undefined
            ]));
            if (values[0] === undefined && map !== undefined) {
                if (!box.registry.unregister(unregisterToken)) throw 5;
            }
        })();
        0;
        "#,
    ),
    ("drop", "map = undefined; alias = undefined; 0;"),
    (
        "reuse",
        r#"
        (() => {
            const targets = [];
            for (let i = 0; i < 256; i++) targets.push(Object.create(null));
            globalThis.reusedRefs = targets.map(value => new WeakRef(value));
        })();
        0;
        "#,
    ),
    (
        "check_reuse",
        r#"
        if (reusedRefs.some(ref => ref.deref() !== undefined)) throw 3;
        if (mapRef.deref() !== undefined || obsoleteRef.deref() !== undefined) throw 4;
        emit(new Uint8Array([1]));
        0;
        "#,
    ),
];

fn program() -> Program {
    Program::compile_collection(SCRIPTS, TAG, INIT).unwrap()
}

fn create<S: HeapStore + 'static>(store: S) -> DeliveryMachine<S> {
    DeliveryMachine::create_indexed(store, program(), Limits::default(), b"seed").unwrap()
}

fn resume<S: HeapStore + 'static>(store: S) -> DeliveryMachine<S> {
    DeliveryMachine::resume_indexed(store, program(), Limits::default()).unwrap()
}

fn outputs<S: HeapStore>(machine: &DeliveryMachine<S>) -> Vec<Vec<u8>> {
    machine
        .committed()
        .unwrap()
        .pending
        .into_iter()
        .flat_map(|batch| batch.effects)
        .map(|effect| {
            assert_eq!(effect.tag, TAG);
            effect.bytes
        })
        .collect()
}

fn assert_notification<S: HeapStore>(
    machine: &DeliveryMachine<S>,
    preceding_effects: usize,
    expected: &[u8],
) {
    let effects = outputs(machine);
    let mut actual: Vec<u8> = effects[preceding_effects..]
        .iter()
        .map(|effect| {
            assert_eq!(effect.len(), 1);
            effect[0]
        })
        .collect();
    actual.sort_unstable();
    assert_eq!(actual, expected);
}

fn collection_history<S: HeapStore + 'static>(
    store: S,
    reopen: impl Fn(S) -> S,
) -> (u64, u64, Vec<Vec<u8>>) {
    let mut machine = create(store);
    machine.deliver(1, "seed", FUEL).unwrap();
    machine.publish([1; 16], b"clear and reseed").unwrap();
    machine.deliver(2, "edit", FUEL).unwrap();
    assert!(matches!(machine.collect(3, FUEL), Err(Error::Rejected(_))));
    assert_eq!(machine.usage().inputs, 1);
    machine.publish([2; 16], b"replace and delete").unwrap();
    let edited = machine.committed().unwrap();

    machine.collect(3, FUEL).unwrap();
    assert_eq!(machine.usage().inputs, 1);
    assert_eq!(machine.usage().output_records, 0);
    assert_eq!(machine.committed().unwrap(), edited);
    machine.abort().unwrap();

    let mut machine = resume(reopen(machine.into_store()));
    assert_eq!(machine.committed().unwrap(), edited);
    machine.deliver(3, "read", FUEL).unwrap();
    machine.publish([3; 16], b"read before collection").unwrap();
    assert_eq!(outputs(&machine), [vec![11, 22, 33, 44, 1, 1]]);
    let before_collection = machine.committed().unwrap();

    let collection = machine.collect(4, FUEL).unwrap();
    machine.abort().unwrap();
    assert!(collection.whole > 0);
    assert!(matches!(
        machine.collect(4, collection.whole - 1),
        Err(Error::Fuel {
            attempted_raw: Some(raw),
            attempted_whole: Some(whole),
            last_settled_raw,
            remaining: 0,
        }) if raw == collection.raw
            && whole == collection.whole
            && last_settled_raw == raw - 65_536
    ));
    assert_eq!(machine.usage().inputs, 0);
    assert_eq!(machine.committed().unwrap(), before_collection);
    let exact = machine.collect(4, collection.whole).unwrap();
    assert_eq!((exact.raw, exact.remaining), (collection.raw, 0));
    assert_eq!(u128::from(exact.raw), u128::from(exact.whole) * 65_536);
    assert!(machine.usage().recovery_reserve > u128::from(exact.whole));
    assert!(matches!(
        machine.deliver(5, "read", 1),
        Err(Error::Fuel { .. })
    ));
    assert_eq!(machine.usage().inputs, 1);
    assert_eq!(machine.usage().replay_executions, 1);
    assert_eq!(machine.committed().unwrap(), before_collection);
    machine.publish([4; 16], b"collection").unwrap();
    assert_eq!(machine.committed().unwrap().frontier, 4);
    assert_eq!(outputs(&machine), [vec![11, 22, 33, 44, 1, 1]]);

    let store = reopen(machine.into_store());
    // One entry unit, one unit per survivor, and three live indexed rows.
    assert_eq!(
        collection.whole,
        1 + u64::from(store.manifest().unwrap().slot_live) + 3
    );
    let mut machine = resume(store);
    machine.deliver(5, "read", FUEL).unwrap();
    machine.publish([5; 16], b"intervening delivery").unwrap();
    assert_eq!(
        outputs(&machine),
        [vec![11, 22, 33, 44, 1, 1], vec![0, 22, 33, 0, 1, 0]]
    );
    let before_notification = machine.committed().unwrap();
    let notification = machine.notify_finalizations(6, FUEL).unwrap();
    assert_eq!(machine.committed().unwrap(), before_notification);
    machine.abort().unwrap();

    let mut machine = resume(reopen(machine.into_store()));
    assert_eq!(machine.committed().unwrap(), before_notification);
    assert_eq!(machine.notify_finalizations(6, FUEL).unwrap(), notification);
    assert!(matches!(
        machine.deliver(7, "read", 1),
        Err(Error::Fuel { .. })
    ));
    assert_eq!(machine.usage().replay_executions, 1);
    assert_eq!(machine.usage().output_records, 6);
    assert_eq!(machine.committed().unwrap(), before_notification);
    machine.publish([6; 16], b"notify").unwrap();
    assert_notification(&machine, 2, &[11, 44, 55, 111, 144, 155]);

    let mut machine = resume(reopen(machine.into_store()));
    machine.notify_finalizations(7, FUEL).unwrap();
    machine
        .publish([7; 16], b"no duplicate notifications")
        .unwrap();
    assert_notification(&machine, 2, &[11, 44, 55, 111, 144, 155]);

    machine.deliver(8, "drop", FUEL).unwrap();
    machine.publish([8; 16], b"drop map owner").unwrap();
    let dropped = machine.collect(9, FUEL).unwrap();
    machine.publish([9; 16], b"collect dropped map").unwrap();

    let store = reopen(machine.into_store());
    assert_eq!(
        dropped.whole,
        1 + u64::from(store.manifest().unwrap().slot_live)
    );
    let mut machine = resume(store);
    machine.deliver(10, "read", FUEL).unwrap();
    machine
        .publish([10; 16], b"read after owner death")
        .unwrap();
    assert_eq!(outputs(&machine).last(), Some(&vec![0, 0, 0, 0, 0, 0]));
    machine.notify_finalizations(11, FUEL).unwrap();
    machine
        .publish([11; 16], b"notify after owner death")
        .unwrap();
    assert_notification(&machine, 9, &[22, 33, 122, 133]);
    machine.collect(12, FUEL).unwrap();
    machine
        .publish([12; 16], b"collect callback allocations")
        .unwrap();

    let store = reopen(machine.into_store());
    let quiescent = store.manifest().unwrap();
    let mut machine = resume(store);
    machine.collect(13, FUEL).unwrap();
    machine.publish([13; 16], b"empty collection").unwrap();
    assert_eq!(machine.committed().unwrap().frontier, 13);
    assert_notification(&machine, 9, &[22, 33, 122, 133]);
    let ordered_outputs = outputs(&machine);
    let collected = reopen(machine.into_store()).manifest().unwrap();
    assert_eq!(
        (collected.slot_count, collected.free_len),
        (quiescent.slot_count, quiescent.free_len)
    );
    (collection.whole, notification.whole, ordered_outputs)
}

#[test]
fn collection_and_notification_are_distinct_published_inputs_across_reopen() {
    let memory = collection_history(MemoryStore::new_collection_publication(), |store| store);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("collection.db");
    let profile = program().profile();
    let sqlite = collection_history(
        SqliteHeapStore::create_collection_publication(&path, profile).unwrap(),
        |store| {
            drop(store);
            SqliteHeapStore::open_collection_publication(&path, profile).unwrap()
        },
    );
    assert_eq!(memory, sqlite);
}

#[test]
fn collection_requires_its_own_program_and_store_profile() {
    let legacy = Program::compile_reference(SCRIPTS, TAG, INIT).unwrap();
    assert_ne!(program().profile(), legacy.profile());
    assert!(DeliveryMachine::create_indexed(
        MemoryStore::new_collection_publication(),
        legacy,
        Limits::default(),
        b"seed"
    )
    .is_err());
    assert!(DeliveryMachine::create_indexed(
        MemoryStore::new_reference_publication(),
        program(),
        Limits::default(),
        b"seed"
    )
    .is_err());

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("profile.db");
    let profile = program().profile();
    drop(create(
        SqliteHeapStore::create_collection_publication(&path, profile).unwrap(),
    ));
    assert!(SqliteHeapStore::open_reference_publication(&path, profile).is_err());
}

#[test]
fn collection_reserves_reconstruction_before_admission() {
    let limits = Limits {
        max_recovery_work: 1 << 35,
        ..Limits::default()
    };
    let mut machine = DeliveryMachine::create_indexed(
        MemoryStore::new_collection_publication(),
        program(),
        limits,
        b"seed",
    )
    .unwrap();
    let before = machine.committed().unwrap();
    assert!(matches!(
        machine.collect(1, FUEL),
        Err(Error::Capacity("collection replay work"))
    ));
    assert_eq!(machine.usage().inputs, 0);
    assert_eq!(machine.usage().recovery_attempts, 0);
    assert_eq!(machine.committed().unwrap(), before);
    machine.deliver(1, "seed", FUEL).unwrap();
    machine.publish([1; 16], b"ordinary input").unwrap();
    assert_eq!(machine.committed().unwrap().frontier, 1);
}

#[cfg(feature = "publication-test-hooks")]
#[test]
fn owner_retirement_and_slot_reuse_survive_writer_failures() {
    use ironhorse_snapshot::{
        decode_slot, publication::Reconciliation, store::free_seg_count, StoreError,
        SLOTS_PER_PAGE, SLOT_RECORD_BYTES,
    };
    use ironhorse_store_sqlite::set_publication_test_hook;
    use ironhorse_vm::{Kind, Payload, Slot, SlotIndex};
    use rusqlite::{Connection, OpenFlags};
    use std::{path::Path, process::Command};

    const PATH: &str = "IH_M6G1_FAULT_DB";
    const MODE: &str = "IH_M6G1_FAULT_MODE";

    fn inject(committed: bool) -> Result<(), StoreError> {
        match (std::env::var(MODE).unwrap().as_str(), committed) {
            ("exit-before", false) | ("exit-after", true) => std::process::exit(73),
            ("fail", false) | ("lost" | "lost-group", true) => {
                Err(StoreError::Io("collection writer fault".into()))
            }
            _ => Ok(()),
        }
    }

    fn open(path: &Path) -> SqliteHeapStore {
        SqliteHeapStore::open_collection_publication(path, program().profile()).unwrap()
    }

    fn read_db(path: &Path) -> Connection {
        Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap()
    }

    fn free_slots(store: &SqliteHeapStore) -> Vec<u32> {
        let manifest = store.manifest().unwrap();
        (0..free_seg_count(manifest.free_len))
            .flat_map(|segment| {
                store
                    .read_free_seg(segment)
                    .unwrap()
                    .chunks_exact(4)
                    .map(|chunk| u32::from_be_bytes(chunk.try_into().unwrap()))
                    .collect::<Vec<_>>()
            })
            .collect()
    }

    fn slot(store: &SqliteHeapStore, index: u32) -> Slot {
        let page = store.read_slot_page(index / SLOTS_PER_PAGE).unwrap();
        let start = (index % SLOTS_PER_PAGE) as usize * SLOT_RECORD_BYTES;
        decode_slot(&page[start..start + SLOT_RECORD_BYTES]).unwrap()
    }

    if let Some(path) = std::env::var_os(PATH) {
        let mut machine = resume(open(path.as_ref()));
        let predecessor = machine.committed().unwrap();
        machine.collect(4, FUEL).unwrap();
        let mode = std::env::var(MODE).unwrap();
        let frontier = if mode == "lost-group" {
            machine.deliver(5, "reuse", FUEL).unwrap();
            5
        } else {
            4
        };
        set_publication_test_hook(inject);
        let result = machine.publish([4; 16], b"retire directory");
        match mode.as_str() {
            "fail" => {
                assert!(matches!(result, Err(Error::Store(StoreError::Io(_)))));
                assert_eq!(machine.committed().unwrap(), predecessor);
            }
            "lost" | "lost-group" => {
                assert!(matches!(result, Err(Error::Unresolved)));
                assert!(matches!(
                    machine.deliver(frontier + 1, "reuse", FUEL),
                    Err(Error::Unresolved)
                ));
                assert_eq!(machine.reconcile(true).unwrap(), Reconciliation::Committed);
                assert_eq!(machine.committed().unwrap().frontier, frontier);
            }
            mode => panic!("missed transaction hook for {mode}"),
        }
        return;
    }

    for mode in ["fail", "lost", "lost-group", "exit-before", "exit-after"] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("reuse.db");
        let mut machine = create(
            SqliteHeapStore::create_collection_publication(&path, program().profile()).unwrap(),
        );
        for (input, script) in [(1, "seed"), (2, "edit"), (3, "drop")] {
            machine.deliver(input, script, FUEL).unwrap();
            machine.publish([input as u8; 16], b"prepare").unwrap();
        }
        let predecessor = machine.committed().unwrap();
        drop(machine);
        let db = read_db(&path);
        let owner: u32 = db
            .query_row("SELECT owner FROM mutable_map_header", [], |row| row.get(0))
            .unwrap();
        let mut rows = db
            .prepare("SELECT value_slot FROM mutable_map_row")
            .unwrap();
        let retained: Vec<_> = rows
            .query_map([], |row| row.get::<_, Vec<u8>>(0))
            .unwrap()
            .map(|bytes| match decode_slot(&bytes.unwrap()).unwrap().value {
                Payload::Reference(reference) => reference.0,
                value => panic!("expected object value in retained row, got {value:?}"),
            })
            .collect();
        assert!(retained.len() > 3);
        drop(rows);
        drop(db);
        let old_owner = slot(&open(&path), owner);

        let child = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "owner_retirement_and_slot_reuse_survive_writer_failures",
            ])
            .env(PATH, &path)
            .env(MODE, mode)
            .output()
            .unwrap();
        assert_eq!(
            child.status.code(),
            Some(if mode.starts_with("exit") { 73 } else { 0 }),
            "{mode} {} {}",
            String::from_utf8_lossy(&child.stdout),
            String::from_utf8_lossy(&child.stderr)
        );

        if matches!(mode, "fail" | "exit-before") {
            let store = open(&path);
            assert!(!free_slots(&store).contains(&owner));
            assert_eq!(store.mutable_map_directory().unwrap().0.len(), 1);
            let mut machine = resume(store);
            assert_eq!(machine.committed().unwrap(), predecessor);
            machine.collect(4, FUEL).unwrap();
            machine.publish([4; 16], b"retire directory").unwrap();
        }

        let persisted_rows: u32 = read_db(&path)
            .query_row("SELECT count(*) FROM mutable_map_row", [], |row| row.get(0))
            .unwrap();
        assert_eq!(persisted_rows as usize, retained.len());
        let store = open(&path);
        assert!(store.mutable_map_directory().unwrap().0.is_empty());
        let store = if mode == "lost-group" {
            store
        } else {
            assert!(free_slots(&store).contains(&owner));
            let mut machine = resume(store);
            assert_eq!(machine.committed().unwrap().frontier, 4);
            machine.deliver(5, "reuse", FUEL).unwrap();
            machine.abort().unwrap();
            drop(machine);

            let store = open(&path);
            assert!(free_slots(&store).contains(&owner));
            let mut machine = resume(store);
            machine.deliver(5, "reuse", FUEL).unwrap();
            machine.publish([5; 16], b"reuse free slots").unwrap();
            drop(machine);
            open(&path)
        };
        assert!(!free_slots(&store).contains(&owner));
        let reused_owner = slot(&store, owner);
        assert_eq!(reused_owner.kind, Kind::Instance);
        assert_ne!(reused_owner.value, old_owner.value);
        let reused_targets: Vec<_> = retained
            .iter()
            .copied()
            .filter(|&index| slot(&store, index) == Slot::instance(SlotIndex::NULL))
            .collect();
        assert!(!reused_targets.is_empty());
        let mut machine = resume(store);
        machine.collect(6, FUEL).unwrap();
        machine.publish([6; 16], b"collect reused slots").unwrap();
        drop(machine);
        let store = open(&path);
        let free = free_slots(&store);
        assert!(reused_targets.iter().all(|index| free.contains(index)));
        let mut machine = resume(store);
        machine.deliver(7, "check_reuse", FUEL).unwrap();
        machine.publish([7; 16], b"check reused slots").unwrap();
        assert_eq!(outputs(&machine), [vec![1]]);
    }
}

#[test]
fn collection_that_exceeds_the_page_write_limit_keeps_the_predecessor() {
    const LARGE: &str = r#"
        globalThis.map = new Map([[1, 1]]);
        globalThis.retained = [];
        (() => {
            // Surviving string properties require remapped slot records after
            // the unreferenced intermediate strings are compacted away.
            for (var i = 0; i < 130 * 128; i++) {
                retained.push({ label: String(i) + " retained" });
            }
        })();
        0;
    "#;
    const READ: &[(&str, &str)] = &[(
        "read",
        "emit(new Uint8Array([map.get(1), retained.length === 130 * 128, retained[16639].label === '16639 retained']));",
    )];
    fn check<S: HeapStore + 'static>(store: S) {
        let program = Program::compile_collection(READ, TAG, LARGE).unwrap();
        let mut machine =
            DeliveryMachine::create_indexed(store, program, Limits::default(), b"seed").unwrap();
        let before = machine.committed().unwrap();
        machine.collect(1, FUEL).unwrap();
        let publication = machine.publish([1; 16], b"too many changed pages");
        assert!(
            matches!(
                publication,
                Err(Error::Store(ironhorse_snapshot::StoreError::Unsupported(
                    "mutable publication write set limit"
                )))
            ),
            "{publication:?}"
        );
        assert_eq!(machine.committed().unwrap(), before);
        assert_eq!(machine.usage().inputs, 0);
        machine.deliver(1, "read", FUEL).unwrap();
        machine.publish([2; 16], b"read predecessor").unwrap();
        assert_eq!(outputs(&machine), [vec![1, 1, 1]]);
    }
    check(MemoryStore::new_collection_publication());
    let dir = tempfile::tempdir().unwrap();
    let profile = Program::compile_collection(READ, TAG, LARGE)
        .unwrap()
        .profile();
    check(
        SqliteHeapStore::create_collection_publication(dir.path().join("limit.db"), profile)
            .unwrap(),
    );
}

#[test]
fn indexed_row_read_failure_leaves_collection_unpublished() {
    use ironhorse_snapshot::{SnapshotError, StoreError, SLOT_RECORD_BYTES};
    use rusqlite::{params, Connection};

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("row-fault.db");
    let profile = program().profile();
    let mut machine =
        create(SqliteHeapStore::create_collection_publication(&path, profile).unwrap());
    machine.deliver(1, "seed", FUEL).unwrap();
    machine.publish([1; 16], b"prepare").unwrap();
    let before = machine.committed().unwrap();
    drop(machine);

    let db = Connection::open(&path).unwrap();
    let (namespace, generation, ordinal, original): (u64, u64, u64, Vec<u8>) = db
        .query_row(
            "SELECT row.namespace, row.generation, row.ordinal, row.value_slot
             FROM mutable_map_row row JOIN mutable_map_header header
             ON row.namespace = header.namespace AND row.generation = header.generation
             ORDER BY row.ordinal DESC LIMIT 1",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
        .unwrap();
    let update = "UPDATE mutable_map_row SET value_slot = ?1
                  WHERE namespace = ?2 AND generation = ?3 AND ordinal = ?4";
    assert_eq!(
        db.execute(
            update,
            params![
                vec![u8::MAX; SLOT_RECORD_BYTES],
                namespace,
                generation,
                ordinal
            ],
        )
        .unwrap(),
        1
    );
    drop(db);

    let store = SqliteHeapStore::open_collection_publication(&path, profile).unwrap();
    let mut machine = resume(store);
    let outcome = machine.collect(2, FUEL);
    assert!(
        matches!(
            outcome,
            Err(Error::Store(StoreError::Snapshot(SnapshotError::Corrupt(
                "sqlite: invalid mutable Map row or header"
            ))))
        ),
        "{outcome:?}"
    );
    assert_eq!(machine.usage().inputs, 0);
    assert_eq!(machine.committed().unwrap(), before);
    drop(machine);

    let db = Connection::open(&path).unwrap();
    assert_eq!(
        db.execute(update, params![original, namespace, generation, ordinal])
            .unwrap(),
        1
    );
    drop(db);
    let store = SqliteHeapStore::open_collection_publication(&path, profile).unwrap();
    let mut machine = resume(store);
    assert_eq!(machine.committed().unwrap(), before);
    machine.collect(2, FUEL).unwrap();
    machine.publish([2; 16], b"retry collection").unwrap();
    assert_eq!(machine.committed().unwrap().frontier, 2);
}
