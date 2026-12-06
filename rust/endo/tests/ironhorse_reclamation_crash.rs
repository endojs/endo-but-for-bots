//! A SQLite maintenance slice interrupted on either side of COMMIT.
#![cfg(all(feature = "native-delivery", feature = "publication-test-hooks"))]
#![forbid(unsafe_code)]

use endo::ironhorse_delivery::{DeliveryMachine, Limits, Program};
use ironhorse_snapshot::{store::HeapStore, StoreError};
use ironhorse_store_sqlite::{set_publication_test_hook, SqliteHeapStore};
use rusqlite::{Connection, OpenFlags};
use std::{env, path::Path, process::Command};

const INPUTS: &[(&str, &str)] = &[
    (
        "clear",
        "m.clear(); m.set(11, 42); emit(new Uint8Array([1]));",
    ),
    ("read", "emit(new Uint8Array([m.get(11), m.size]));"),
];
const DATABASE: &str = "IH_M6P1_SLICE_DB";
const PHASE: &str = "IH_M6P1_SLICE_EXIT";

fn program() -> Program {
    Program::compile_collection(
        INPUTS,
        19,
        "globalThis.m = new Map([[1, 1], [2, 2], [3, 3]]);",
    )
    .unwrap()
}

fn open(path: &Path) -> SqliteHeapStore {
    SqliteHeapStore::open_reclaiming_collection_publication(path, program().profile()).unwrap()
}

fn row_keys(path: &Path) -> Vec<(u64, u64, u64)> {
    let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    let mut stmt = db.prepare("SELECT namespace, generation, ordinal FROM mutable_map_row ORDER BY namespace, generation, ordinal").unwrap();
    stmt.query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

fn exit_at_commit(committed: bool) -> Result<(), StoreError> {
    if committed == (env::var(PHASE).unwrap() == "after") {
        std::process::exit(74);
    }
    Ok(())
}

#[test]
fn maintenance_process_exit_preserves_publication_and_recovers_whole_slices() {
    let profile = program().profile();
    if let Some(path) = env::var_os(DATABASE) {
        let mut store = open(Path::new(&path));
        let head = store.read_publication_metadata(profile).unwrap().head;
        set_publication_test_hook(exit_at_commit);
        store.prune_retired_map_rows(profile, head, 2).unwrap();
        panic!("maintenance transaction did not reach requested exit point");
    }

    let temp = tempfile::tempdir().unwrap();
    let original = temp.path().join("published.db");
    let store =
        SqliteHeapStore::create_reclaiming_collection_publication(&original, profile).unwrap();
    let mut machine =
        DeliveryMachine::create_indexed(store, program(), Limits::default(), b"seed").unwrap();
    machine.deliver(1, "clear", 100_000).unwrap();
    machine.publish([1; 16], b"published").unwrap();
    let published = machine.committed().unwrap();
    assert_eq!(published.pending[0].effects[0].bytes, [1]);
    let store = machine.into_store();
    let manifest = store.manifest().unwrap();
    let directory = store.mutable_map_directory().unwrap();
    drop(store);
    let original_rows = row_keys(&original);
    assert_eq!(original_rows.len(), 4);
    let live = *original_rows.last().unwrap();
    assert!(original_rows[..3].iter().all(|row| row.1 < live.1));

    for phase in ["before", "after"] {
        let copy = temp.path().join(format!("{phase}.db"));
        std::fs::copy(&original, &copy).unwrap();
        let child = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "maintenance_process_exit_preserves_publication_and_recovers_whole_slices",
            ])
            .env(DATABASE, &copy)
            .env(PHASE, phase)
            .output()
            .unwrap();
        assert_eq!(
            child.status.code(),
            Some(74),
            "{}",
            String::from_utf8_lossy(&child.stdout)
        );

        let store = open(&copy);
        assert_eq!(store.read_publication(profile).unwrap(), published);
        assert_eq!(store.manifest().unwrap(), manifest);
        assert_eq!(store.mutable_map_directory().unwrap(), directory);
        drop(store);
        let recovered_rows = row_keys(&copy);
        let remaining = if phase == "before" { 3 } else { 1 };
        assert_eq!(recovered_rows.len(), remaining + 1);
        assert!(recovered_rows.contains(&live));
        assert!(recovered_rows.iter().all(|row| original_rows.contains(row)));

        let mut store = open(&copy);
        assert_eq!(
            store
                .prune_retired_map_rows(profile, published.head, 3)
                .unwrap(),
            remaining as u32
        );
        assert_eq!(
            store
                .prune_retired_map_rows(profile, published.head, 1)
                .unwrap(),
            0
        );
        assert_eq!(store.read_publication(profile).unwrap(), published);
        assert_eq!(store.mutable_map_directory().unwrap(), directory);
        drop(store);
        assert_eq!(row_keys(&copy), [live]);
        let mut machine =
            DeliveryMachine::resume_indexed(open(&copy), program(), Limits::default()).unwrap();
        machine.deliver(2, "read", 100_000).unwrap();
        machine.publish([2; 16], b"read").unwrap();
        let after = machine.committed().unwrap();
        assert_eq!(after.pending.last().unwrap().effects[0].bytes, [42, 1]);
    }
}
