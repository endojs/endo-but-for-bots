#![cfg(all(feature = "native-delivery", feature = "publication-test-hooks"))]
#![forbid(unsafe_code)]

use endo::ironhorse_delivery::{DeliveryMachine, Limits, Program};
use ironhorse_snapshot::publication::Effect;
use ironhorse_snapshot::store::{HeapStore, StoreError};
use ironhorse_store_sqlite::{set_publication_test_hook, SqliteHeapStore};
use rusqlite::{Connection, OpenFlags};
use sha2::{Digest, Sha256};
use std::path::Path;
use std::process::Command;

const DATABASE: &str = "IH_ALLOCATOR_CRASH_DATABASE";
const BOUNDARY: &str = "IH_ALLOCATOR_CRASH_BOUNDARY";
const FUEL: u64 = 1_000_000;

fn program(population: usize) -> Program {
    Program::compile_allocator_collection(
        &[
            ("clear", "m.clear(); 0;"),
            (
                "report",
                "emit(new Uint8Array([m.size, weak.deref() === undefined]));",
            ),
        ],
        7,
        &format!(
            "globalThis.m = new Map();
         for (let i = 0; i < {population}; ++i) m.set({{k:i}}, {{v:i}});
         globalThis.registry = new FinalizationRegistry(value => emit(new Uint8Array([value])));
         (() => {{ const target = {{}}; registry.register(target, 73);
                   globalThis.weak = new WeakRef(target); }})(); 0;"
        ),
    )
    .unwrap()
}

fn reopen(path: &Path, population: usize) -> DeliveryMachine<SqliteHeapStore> {
    let program = program(population);
    let store =
        SqliteHeapStore::open_allocator_collection_publication(path, program.profile()).unwrap();
    assert!(store
        .has_verified_free_inventory(&store.manifest().unwrap())
        .unwrap());
    DeliveryMachine::resume_indexed(store, program, Limits::default()).unwrap()
}

#[derive(Debug, PartialEq, Eq)]
struct AllocatorState {
    entries: u32,
    order_digest: [u8; 32],
}

// Compare every membership row against its ordered packed segment and keep a digest
// of the complete LIFO sequence. The verifier retains only one segment at a time.
fn allocator(path: &Path) -> AllocatorState {
    let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    let mut packed = db
        .prepare("SELECT seg, bytes FROM free_segs ORDER BY seg")
        .unwrap();
    let mut indexed = db
        .prepare("SELECT slot FROM trial_free_slot WHERE seg = ?1 ORDER BY slot")
        .unwrap();
    let rows = packed
        .query_map([], |r| Ok((r.get::<_, u32>(0)?, r.get::<_, Vec<u8>>(1)?)))
        .unwrap();
    let mut order = Sha256::new();
    let mut count = 0;
    for (expected, row) in rows.enumerate() {
        let (seg, bytes) = row.unwrap();
        assert_eq!(seg as usize, expected);
        let entries = bytes.chunks_exact(4);
        assert!(entries.remainder().is_empty());
        count += entries.len() as u32;
        order.update(&bytes);
        let mut expected: Vec<_> = entries
            .map(|entry| u32::from_be_bytes(entry.try_into().unwrap()))
            .collect();
        expected.sort_unstable();
        let actual = indexed
            .query_map([seg], |r| r.get::<_, u32>(0))
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap();
        assert_eq!(expected, actual);
    }
    let indexed_count: u32 = db
        .query_row("SELECT count(*) FROM trial_free_slot", [], |r| r.get(0))
        .unwrap();
    assert_eq!(count, indexed_count);
    AllocatorState {
        entries: count,
        order_digest: order.finalize().into(),
    }
}

fn exit_at_boundary(committed: bool) -> Result<(), StoreError> {
    let after = std::env::var(BOUNDARY).unwrap() == "after";
    if after == committed {
        // Skip all Rust destructors, including rollback and normal store shutdown.
        std::process::exit(if after { 83 } else { 82 });
    }
    Ok(())
}

fn stage(machine: &mut DeliveryMachine<SqliteHeapStore>) {
    machine.collect(2, FUEL).unwrap();
    machine.deliver(3, "report", FUEL).unwrap();
}

#[test]
fn allocator_publication_survives_writer_exit() {
    crash_comparison(4097, "allocator_publication_survives_writer_exit");
}

#[test]
#[ignore = "release-scale writer crash on two copies of a million-entry heap"]
fn allocator_million_publication_survives_writer_exit() {
    crash_comparison(
        1_000_000,
        "allocator_million_publication_survives_writer_exit",
    );
}

fn crash_comparison(population: usize, test_name: &str) {
    if let Some(database) = std::env::var_os(DATABASE) {
        let mut machine = reopen(Path::new(&database), population);
        stage(&mut machine);
        set_publication_test_hook(exit_at_boundary);
        machine.publish([2; 16], b"collected").unwrap();
        panic!("writer passed the selected publication boundary");
    }

    let dir = tempfile::tempdir().unwrap();
    let base = dir.path().join("base.db");
    let catalog = program(population);
    let store =
        SqliteHeapStore::create_allocator_collection_publication(&base, catalog.profile()).unwrap();
    let mut machine =
        DeliveryMachine::create_indexed(store, catalog, Limits::default(), b"initial").unwrap();
    machine.deliver(1, "clear", FUEL).unwrap();
    machine.publish([1; 16], b"cleared").unwrap();
    let before = machine.committed().unwrap();
    machine.into_store().close().unwrap();
    let old = allocator(&base);

    let mut outcomes = Vec::new();
    for (boundary, code) in [("before", 82), ("after", 83)] {
        let path = dir.path().join(format!("{boundary}.db"));
        std::fs::copy(&base, &path).unwrap();
        let status = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", test_name, "--include-ignored"])
            .env(DATABASE, &path)
            .env(BOUNDARY, boundary)
            .stdout(std::process::Stdio::null())
            .status()
            .unwrap();
        assert_eq!(status.code(), Some(code));

        let recovered_order = allocator(&path);
        let mut machine = reopen(&path, population);
        if boundary == "before" {
            assert_eq!(machine.committed().unwrap(), before);
            assert_eq!(recovered_order, old);
            stage(&mut machine);
            machine.publish([2; 16], b"collected").unwrap();
        } else {
            assert!(recovered_order.entries as usize >= population);
        }
        let published = machine.committed().unwrap();
        assert_eq!(published.frontier, 3);
        assert_eq!(published.transaction, b"collected");
        let proof = published.last_proof.unwrap();
        assert_eq!(proof.expected, before.head);
        assert_eq!(proof.committed, published.head);
        assert_eq!(proof.id, [2; 16]);
        assert_eq!(published.pending.len(), 1);
        assert_eq!(published.pending[0].proof, proof);
        assert_eq!(
            published.pending[0].effects,
            [Effect {
                tag: 7,
                bytes: vec![0, 1]
            }]
        );
        machine.into_store().close().unwrap();
        let order = allocator(&path);
        assert!(order.entries as usize >= population);

        let mut machine = reopen(&path, population);
        let receipt = machine.notify_finalizations(4, FUEL).unwrap();
        machine.publish([3; 16], b"notified").unwrap();
        let state = machine.committed().unwrap();
        assert_eq!(state.pending.len(), 2);
        assert_eq!(
            state.pending[1].effects,
            [Effect {
                tag: 7,
                bytes: vec![73]
            }]
        );
        machine.into_store().close().unwrap();
        let following = allocator(&path);
        println!("population={population} boundary={boundary} exit={code} free={} after_notification={} notification_raw={}", order.entries, following.entries, receipt.raw);
        outcomes.push((order, receipt, following));
    }
    assert_eq!(outcomes[0], outcomes[1]);
}
