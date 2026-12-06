#![cfg(feature = "native-delivery")]
#![forbid(unsafe_code)]

use endo::ironhorse_delivery::{DeliveryMachine, Error, Limits, Program};
use ironhorse_snapshot::publication::PublicationSnapshot;
use ironhorse_snapshot::store::{
    HeapStore, MemoryStore, SmallState, ALLOCATOR_PUBLICATION_FOREGROUND_MEMBERSHIPS,
    FREE_SEG_ENTRIES,
};
use ironhorse_store_sqlite::SqliteHeapStore;
use ironhorse_vm::{DeliveryReceipt, Payload};
use std::path::{Path, PathBuf};

const FUEL: u64 = 8_000_000;
const SMALL: usize = 4_097;
const MILLION: usize = 1_000_000;
const TAG: u32 = 19;
const MARKER: &[u8] = &[27];
const PROBE: &[u8] = &[7, 1];
const NOTICE: &[u8] = &[93, 94];

const SCRIPTS: &[(&str, &str)] = &[
    ("point", "emit(new Uint8Array([m.get(-1), m.size]));"),
    ("clear", "m.clear(); m.set(-1, 41);"),
    ("drop", "globalThis.m = null;"),
    ("intervene", "emit(marker);"),
    ("fail", "0;"),
    (
        "reuse",
        r#"
        globalThis.probe = new Map();
        probe.set(1, 7);
        emit(new Uint8Array([probe.get(1), weak.deref() === undefined]));
    "#,
    ),
];

fn allocator_initializer(size: usize) -> String {
    // Allocate the indexed owner last so even the million-entry test can
    // reuse its physical slot without filling the entire free inventory.
    format!(
        r#"
        globalThis.registry = new FinalizationRegistry(held => {{
            if (held !== hold) throw 91;
            Promise.resolve().then(() => emit(new Uint8Array([held.token, 94])));
        }});
        globalThis.hold = {{token: 93}};
        globalThis.marker = new Uint8Array([27]);
        (() => {{
            const target = {{temporary: true}};
            globalThis.weak = new WeakRef(target);
            registry.register(target, hold);
        }})();
        (() => {{
            let head = null;
            for (let i = 0; i < {size}; i++) {{
                head = {{next: head, ordinal: i, marked: false}};
            }}
            globalThis.m = new Map();
            while (head !== null) {{
                m.set(head, head.ordinal);
                head = head.next;
            }}
        }})();
        0;
    "#
    )
}

fn catalog(size: usize, allocator: bool) -> Program {
    let initializer = allocator_initializer(size);
    if allocator {
        Program::compile_allocator_collection(SCRIPTS, TAG, &initializer).unwrap()
    } else {
        Program::compile_large_collection(SCRIPTS, TAG, &initializer).unwrap()
    }
}

fn settle<S: HeapStore + 'static>(
    machine: &mut DeliveryMachine<S>,
    id: u8,
    frontier: u64,
    expected: &[&[u8]],
) -> PublicationSnapshot {
    machine
        .publish([id; 16], &[id])
        .unwrap_or_else(|error| panic!("publication {id} at frontier {frontier}: {error:?}"));
    let committed = machine.committed().unwrap();
    assert_eq!(committed.frontier, frontier);
    let actual: Vec<_> = committed
        .pending
        .iter()
        .flat_map(|batch| &batch.effects)
        .map(|effect| {
            assert_eq!(effect.tag, TAG);
            effect.bytes.as_slice()
        })
        .collect();
    assert_eq!(actual, expected);
    committed
}

fn packed_free<S: HeapStore>(store: &S) -> Vec<u32> {
    let manifest = store.manifest().unwrap();
    let mut result = Vec::with_capacity(manifest.free_len as usize);
    for index in 0..manifest.free_len.div_ceil(FREE_SEG_ENTRIES) {
        let bytes = store.read_free_seg(index).unwrap();
        let expected = (manifest.free_len - index * FREE_SEG_ENTRIES).min(FREE_SEG_ENTRIES);
        assert_eq!(bytes.len(), expected as usize * 4);
        result.extend(
            bytes
                .chunks_exact(4)
                .map(|word| u32::from_be_bytes(word.try_into().unwrap())),
        );
    }
    assert_eq!(result.len(), manifest.free_len as usize);
    assert_eq!(manifest.slot_count, manifest.slot_live + manifest.free_len);
    let mut seen = vec![false; manifest.slot_count as usize];
    for &index in &result {
        assert!(!std::mem::replace(&mut seen[index as usize], true));
    }
    result
}

fn probe_owner<S: HeapStore>(store: &S) -> u32 {
    let small = SmallState::decode(&store.read_small_state().unwrap()).unwrap();
    let owners = small
        .collections
        .iter()
        .filter(|row| {
            matches!(row.entries.as_slice(), [(key, value)]
            if key.value == Payload::Integer(1) && value.value == Payload::Integer(7))
        })
        .map(|row| row.owner)
        .collect::<Vec<_>>();
    assert_eq!(owners.len(), 1);
    owners[0]
}

fn wal(path: &Path) -> u64 {
    let mut sidecar = path.as_os_str().to_os_string();
    sidecar.push("-wal");
    std::fs::metadata(PathBuf::from(sidecar)).map_or(0, |meta| meta.len())
}

fn open_sqlite(path: &Path, size: usize) -> SqliteHeapStore {
    SqliteHeapStore::open_allocator_collection_publication(path, catalog(size, true).profile())
        .unwrap()
}

#[derive(Debug, PartialEq, Eq)]
struct Outcome {
    receipts: [DeliveryReceipt; 5],
    checkpoint_free: Vec<u32>,
    next_free: Vec<u32>,
    probe_owner: u32,
    reused_old_owner: bool,
}

fn exercise<S: HeapStore + 'static>(
    store: S,
    size: usize,
    dead: bool,
    reopen: impl Fn(S, &str) -> S,
    observe: impl Fn(&S, &str),
    before_publish: impl Fn(),
) -> Outcome {
    let fresh = || catalog(size, true);
    let machine =
        DeliveryMachine::create_indexed(store, fresh(), Limits::default(), b"allocator seed")
            .unwrap();
    let store = machine.into_store();
    let old_owner = store.mutable_map_directory().unwrap().0[0];
    assert_eq!(old_owner.count as usize, size);
    let mut machine =
        DeliveryMachine::resume_indexed(reopen(store, "bootstrap"), fresh(), Limits::default())
            .unwrap();

    let first = machine
        .deliver(1, if dead { "drop" } else { "clear" }, FUEL)
        .unwrap();
    let predecessor = settle(&mut machine, 1, 1, &[]);
    machine = DeliveryMachine::resume_indexed(
        reopen(machine.into_store(), "retirement input"),
        fresh(),
        Limits::default(),
    )
    .unwrap();
    let funded = machine.collect(2, FUEL).unwrap();
    let store = machine.into_store();
    observe(
        &store,
        "funded mark/sweep then discard unpublished attachment",
    );
    assert_eq!(
        store.read_publication(fresh().profile()).unwrap(),
        predecessor
    );
    machine = DeliveryMachine::resume_indexed(
        reopen(store, "after calibration"),
        fresh(),
        Limits::default(),
    )
    .unwrap();

    assert!(matches!(machine.collect(2, funded.whole - 1),
        Err(Error::Fuel { attempted_raw: Some(raw), remaining: 0, .. }) if raw == funded.raw));
    assert_eq!(machine.committed().unwrap(), predecessor);
    let exact = machine.collect(2, funded.whole).unwrap();
    assert_eq!(
        (exact.raw, exact.whole, exact.remaining),
        (funded.raw, funded.whole, 0)
    );
    assert!(matches!(
        machine.deliver(3, "fail", 0),
        Err(Error::Fuel { .. })
    ));
    let replay = machine.usage();
    assert_eq!(
        (
            replay.inputs,
            replay.output_records,
            replay.replay_executions
        ),
        (1, 0, 1)
    );
    assert_eq!(replay.replay_raw, u128::from(exact.raw));
    let middle = machine.deliver(3, "intervene", FUEL).unwrap();
    assert_eq!(machine.usage().inputs, 2);
    assert_eq!(machine.committed().unwrap(), predecessor);
    before_publish();
    let collected = settle(&mut machine, 2, 3, &[MARKER]);
    let store = machine.into_store();
    observe(&store, "collection + ordinary input published");
    let manifest = store.manifest().unwrap();
    assert_eq!((manifest.collections, manifest.cranks), (1, 3));
    assert!(manifest.free_len >= 4 * size as u32);
    let directory = store.mutable_map_directory().unwrap().0;
    if dead {
        assert!(directory.is_empty());
    } else {
        assert_eq!(directory.len(), 1);
        assert_eq!(
            (directory[0].count, directory[0].owner),
            (1, old_owner.owner)
        );
    }
    let checkpoint_free = packed_free(&store);
    assert_eq!(checkpoint_free.contains(&old_owner.owner), dead);
    println!("size={size} dead={dead} collection={exact:?} free={} bytes={} segments={} old-owner={} next={:?}",
        checkpoint_free.len(), 4 * checkpoint_free.len(),
        manifest.free_len.div_ceil(FREE_SEG_ENTRIES), old_owner.owner, checkpoint_free.last());

    machine = DeliveryMachine::resume_indexed(
        reopen(store, "detach after free-list audit"),
        fresh(),
        Limits::default(),
    )
    .unwrap();
    assert_eq!(machine.committed().unwrap(), collected);
    if !dead {
        // Isolate an indexed point from the later free-list tail edit.
        let point = machine.deliver(4, "point", FUEL).unwrap();
        println!("cold isolated point: {point:?}");
        let store = machine.into_store();
        observe(&store, "cold point, then discard");
        assert_eq!(
            store.read_publication(fresh().profile()).unwrap(),
            collected
        );
        machine = DeliveryMachine::resume_indexed(
            reopen(store, "detach after cold point"),
            fresh(),
            Limits::default(),
        )
        .unwrap();
    }
    let reuse = machine.deliver(4, "reuse", FUEL).unwrap();
    settle(&mut machine, 3, 4, &[MARKER, PROBE]);
    let store = machine.into_store();
    observe(&store, "cold foreground tail edit and publish");
    assert_eq!(store.manifest().unwrap().slot_count, manifest.slot_count);
    let next_free = packed_free(&store);
    assert!(next_free.len() < checkpoint_free.len());
    assert!(next_free.len() + FREE_SEG_ENTRIES as usize > checkpoint_free.len());
    assert_eq!(next_free, checkpoint_free[..next_free.len()]);
    let owner = probe_owner(&store);
    let used = &checkpoint_free[next_free.len()..];
    assert_eq!(
        Some(&owner),
        checkpoint_free.last(),
        "new Map took the exact LIFO head"
    );
    let reused_old_owner = used.contains(&old_owner.owner);
    println!("probe owner={owner} popped={used:?}");
    if dead {
        assert_eq!(
            owner, old_owner.owner,
            "new Map must occupy the retired indexed owner's slot"
        );
    }

    machine = DeliveryMachine::resume_indexed(
        reopen(store, "detach after tail audit"),
        fresh(),
        Limits::default(),
    )
    .unwrap();
    let notify = machine.notify_finalizations(5, FUEL).unwrap();
    settle(&mut machine, 4, 5, &[MARKER, PROBE, NOTICE]);
    machine.notify_finalizations(6, FUEL).unwrap();
    settle(&mut machine, 5, 6, &[MARKER, PROBE, NOTICE]);
    observe(&machine.into_store(), "separate notifications");
    Outcome {
        receipts: [first, exact, middle, reuse, notify],
        checkpoint_free,
        next_free,
        probe_owner: owner,
        reused_old_owner,
    }
}

fn sqlite(size: usize, dead: bool) -> Outcome {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("allocator.db");
    let profile = catalog(size, true).profile();
    let store = SqliteHeapStore::create_allocator_collection_publication(&path, profile).unwrap();
    let collected_free_len = std::cell::Cell::new(0);
    let observe = |store: &SqliteHeapStore, phase: &str| {
        let counts = store.trial_read_counts();
        if phase == "cold point, then discard" {
            assert_eq!(counts.rows, 1);
            assert_eq!(
                (
                    counts.free_membership_rows_deleted,
                    counts.free_membership_rows_inserted
                ),
                (0, 0)
            );
        }
        if phase == "cold foreground tail edit and publish" {
            let old = collected_free_len.get();
            let new = store.manifest().unwrap().free_len;
            assert!(new < old);
            let retained = new / FREE_SEG_ENTRIES * FREE_SEG_ENTRIES;
            assert_eq!(
                counts.free_membership_rows_deleted,
                u64::from(old - retained)
            );
            assert_eq!(
                counts.free_membership_rows_inserted,
                u64::from(new - retained)
            );
            assert!(
                counts.free_membership_rows_deleted + counts.free_membership_rows_inserted
                    <= u64::from(ALLOCATOR_PUBLICATION_FOREGROUND_MEMBERSHIPS)
            );
        }
        if phase == "collection + ordinary input published" {
            let count = store.manifest().unwrap().free_len;
            collected_free_len.set(count);
            assert_eq!(counts.free_membership_rows_deleted, 0);
            assert_eq!(counts.free_membership_rows_inserted, u64::from(count));
        }
        println!("SQLite {phase}: {counts:?} wal_bytes={}", wal(&path));
    };
    exercise(
        store,
        size,
        dead,
        |store, phase| {
            observe(&store, phase);
            store.close().unwrap();
            let store = open_sqlite(&path, size);
            observe(&store, "cold open before attach");
            store
        },
        observe,
        || println!("SQLite before collection publish wal_bytes={}", wal(&path)),
    )
}

#[test]
fn allocator_collection_parity_and_lifo_reuse() {
    for dead in [false, true] {
        let memory = exercise(
            MemoryStore::new_allocator_collection_publication(),
            SMALL,
            dead,
            |store, _| store,
            |_, _| {},
            || {},
        );
        let sqlite = sqlite(SMALL, dead);
        assert_eq!(memory, sqlite);
    }
}

#[test]
fn allocator_collection_g2_legacy_wide_write_remains_rejected() {
    let profile = catalog(SMALL, false).profile();
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("legacy.db");
    let mut machine = DeliveryMachine::create_indexed(
        SqliteHeapStore::create_collection_publication(&path, profile).unwrap(),
        catalog(SMALL, false),
        Limits::default(),
        b"legacy seed",
    )
    .unwrap();
    machine.deliver(1, "clear", FUEL).unwrap();
    let predecessor = settle(&mut machine, 1, 1, &[]);
    machine.collect(2, FUEL).unwrap();
    machine.deliver(3, "intervene", FUEL).unwrap();
    assert!(matches!(
        machine.publish([2; 16], &[2]),
        Err(Error::Store(ironhorse_snapshot::StoreError::Unsupported(
            "mutable publication control or geometry limit"
        )))
    ));
    assert_eq!(machine.committed().unwrap(), predecessor);
    machine.into_store().close().unwrap();
    let mut machine = DeliveryMachine::resume_indexed(
        SqliteHeapStore::open_collection_publication(&path, profile).unwrap(),
        catalog(SMALL, false),
        Limits::default(),
    )
    .unwrap();
    assert_eq!(machine.committed().unwrap(), predecessor);
    machine.deliver(2, "point", FUEL).unwrap();
    settle(&mut machine, 2, 2, &[&[41, 1]]);
}

#[test]
#[ignore = "explicit million-entry allocator publication workload, use a release build"]
fn allocator_collection_million_cleared_map() {
    assert!(million_parity(false).checkpoint_free.len() * 4 > 8 * 1024 * 1024);
}

#[test]
#[ignore = "explicit million-entry allocator publication workload, use a release build"]
fn allocator_collection_million_dead_owner() {
    let observation = million_parity(true);
    assert!(observation.checkpoint_free.len() * 4 > 8 * 1024 * 1024);
    assert!(observation.reused_old_owner);
}

fn million_parity(dead: bool) -> Outcome {
    let memory = exercise(
        MemoryStore::new_allocator_collection_publication(),
        MILLION,
        dead,
        |store, _| store,
        |_, _| {},
        || {},
    );
    let sqlite = sqlite(MILLION, dead);
    assert_eq!(memory, sqlite);
    sqlite
}

#[cfg(feature = "publication-test-hooks")]
#[test]
fn allocator_collection_in_process_writer_faults() {
    use ironhorse_snapshot::StoreError;
    use ironhorse_store_sqlite::set_publication_test_hook;
    use std::cell::Cell;

    thread_local! {
        static FAULT: Cell<Option<bool>> = const { Cell::new(None) };
    }
    fn fault(committed: bool) -> Result<(), StoreError> {
        if FAULT.get() != Some(committed) {
            return Ok(());
        }
        FAULT.set(None);
        if committed {
            Err(StoreError::PublicationUncertain(
                "allocator lost reply".into(),
            ))
        } else {
            Err(StoreError::Io("allocator before commit".into()))
        }
    }

    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("writer-fault.db");
    let fresh = || catalog(SMALL, true);
    let store =
        SqliteHeapStore::create_allocator_collection_publication(&path, fresh().profile()).unwrap();
    let mut machine =
        DeliveryMachine::create_indexed(store, fresh(), Limits::default(), b"seed").unwrap();
    machine.deliver(1, "clear", FUEL).unwrap();
    let predecessor = settle(&mut machine, 1, 1, &[]);
    let collect = machine.collect(2, FUEL).unwrap();
    let suffix = machine.deliver(3, "intervene", FUEL).unwrap();

    set_publication_test_hook(fault);
    FAULT.set(Some(false));
    assert!(matches!(machine.publish([2; 16], &[2]),
        Err(Error::Store(StoreError::Io(message))) if message == "allocator before commit"));
    assert_eq!(FAULT.get(), None);
    assert_eq!(machine.committed().unwrap(), predecessor);
    let store = machine.into_store();
    let old_free = packed_free(&store);
    assert!(old_free.len() <= 4_096);
    store.close().unwrap();
    let mut machine =
        DeliveryMachine::resume_indexed(open_sqlite(&path, SMALL), fresh(), Limits::default())
            .unwrap();
    assert_eq!(machine.committed().unwrap(), predecessor);
    assert_eq!(machine.collect(2, FUEL).unwrap(), collect);
    assert_eq!(machine.deliver(3, "intervene", FUEL).unwrap(), suffix);

    FAULT.set(Some(true));
    assert!(matches!(
        machine.publish([3; 16], &[3]),
        Err(Error::Unresolved)
    ));
    assert_eq!(FAULT.get(), None);
    assert!(matches!(machine.committed(), Err(Error::Unresolved)));
    machine.into_store().close().unwrap();
    let store = open_sqlite(&path, SMALL);
    let recovered = store.read_publication(fresh().profile()).unwrap();
    assert_eq!(recovered.frontier, 3);
    assert_ne!(recovered.head.heap, predecessor.head.heap);
    assert_eq!(recovered.pending.len(), predecessor.pending.len() + 1);
    let batch = recovered.pending.last().unwrap();
    assert_eq!(batch.proof.expected, predecessor.head);
    assert_eq!(batch.proof.id, [3; 16]);
    assert_eq!(batch.effects.len(), 1);
    assert_eq!(
        (batch.effects[0].tag, batch.effects[0].bytes.as_slice()),
        (TAG, MARKER)
    );
    assert!(packed_free(&store).len() > 4_096);

    let mut machine = DeliveryMachine::resume_indexed(store, fresh(), Limits::default()).unwrap();
    machine.deliver(4, "point", FUEL).unwrap();
    settle(&mut machine, 4, 4, &[MARKER, &[41, 1]]);
}

#[path = "ironhorse_allocator_collection/policy.rs"]
mod policy;

#[path = "ironhorse_allocator_collection/selective.rs"]
mod selective;
