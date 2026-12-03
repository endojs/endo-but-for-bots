//! Bounded committed reads during native WAL staging, process exit and replay.
#![forbid(unsafe_code)]
#![cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]

use std::process::Command;

use pigiron::{
    heap::{encode_value, Value},
    sqlite::{InventoryBudget, InventoryPointProgress, SqliteGroup, SqliteStore},
    store::{
        Change, Head, NextHead, OutboundRecord, Output, PointKey, Publication, Space,
        StoreErrorKind, STRING_FROM_CODE_POINT_FORMAT,
    },
    vm::create_string_from_code_point_compartment,
};

#[allow(dead_code)]
#[path = "support/cold.rs"]
mod cold;

const GRANT: InventoryBudget = InventoryBudget {
    record_operations: 32,
    logical_bytes: 128 * 1024,
};

fn keys() -> [PointKey; 3] {
    // Two logical slots share the same 36-byte physical Set pack.
    let mask = |depth| PointKey {
        space: Space::Heap,
        key: [
            &[0x1a][..],
            &1000u64.to_be_bytes(),
            &71u64.to_be_bytes(),
            &[depth],
            &0u64.to_be_bytes(),
        ]
        .concat(),
    };
    [
        PointKey {
            space: Space::Root,
            key: b"heap:wal-probe".to_vec(),
        },
        mask(0),
        mask(1),
    ]
}

fn values(published: bool) -> [Option<Vec<u8>>; 3] {
    if published {
        [
            Some(encode_value(&Value::Bool(true))),
            Some(vec![0xa7; 4096]),
            Some(vec![11, 7]),
        ]
    } else {
        [
            Some(encode_value(&Value::Bool(false))),
            Some(vec![9, 3]),
            None,
        ]
    }
}

fn changes(published: bool) -> Vec<Change> {
    keys()
        .into_iter()
        .zip(values(published))
        .filter_map(|(key, v)| v.map(|v| Change::Put(key, v)))
        .collect()
}

fn check(store: &SqliteStore, head: &Head, published: bool) {
    let expected = values(published);
    assert_eq!(store.read(head, &keys()).unwrap(), expected);
    for (key, value) in keys().into_iter().zip(expected) {
        let step = store.read_committed_point(head, &key, GRANT);
        assert!(step.work.record_operations <= GRANT.record_operations);
        assert!(step.work.logical_bytes <= GRANT.logical_bytes);
        assert_eq!(
            step.progress.unwrap(),
            value.map_or(
                InventoryPointProgress::Missing,
                InventoryPointProgress::Point
            )
        );
    }
    assert_eq!(
        store.batch(head, "replayed").unwrap(),
        published.then(|| vec![OutboundRecord {
            revision: "replayed".into(),
            ordinal: 0,
            tag: 17,
            payload: vec![55],
        }])
    );
}

fn stage(store: &SqliteStore) -> SqliteGroup<'_> {
    let mut group = store.begin(Some("seed")).unwrap();
    group.begin_delivery().unwrap();
    group
        .stage(
            &changes(true),
            &[Output {
                tag: 17,
                payload: vec![55],
            }],
        )
        .unwrap();
    group.finish_delivery().unwrap();
    group
}

#[test]
#[ignore = "subprocess entry for WAL recovery"]
fn exit_after_staging() {
    let path = std::env::var_os("PIGIRON_COMMITTED_POINT_DB").unwrap();
    let store = SqliteStore::open(&path).unwrap();
    let head = store.snapshot().unwrap().unwrap();
    let reader = SqliteStore::open(&path).unwrap();
    let _write_transaction = stage(&store);
    check(&reader, &head, false);
    // Exit after the delivery reaches its boundary, before the embedding publishes it.
    std::process::exit(0);
}

#[test]
fn reader_observes_only_a_published_head_across_crash_and_replay() {
    let fixture = cold::Fixture::new();
    let path = fixture.path();
    let db = SqliteStore::open(&path).unwrap();
    let mut seed = db.begin(None).unwrap();
    create_string_from_code_point_compartment(&mut seed, 1, &[]).unwrap();
    seed.stage_group(&changes(false)).unwrap();
    let head = |revision: &str| NextHead {
        revision: revision.into(),
        format_version: STRING_FROM_CODE_POINT_FORMAT.into(),
        consumer: vec![5, 5],
    };
    assert!(matches!(
        seed.commit(head("seed"), &[]),
        Publication::Committed(_)
    ));
    let old = db.snapshot().unwrap().unwrap();
    check(&db, &old, false);
    let child = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "exit_after_staging", "--ignored", "--nocapture"])
        .env("PIGIRON_COMMITTED_POINT_DB", &path)
        .output()
        .unwrap();
    assert!(
        child.status.success(),
        "{}",
        String::from_utf8_lossy(&child.stderr)
    );
    drop(db);

    let reopened = SqliteStore::open(&path).unwrap();
    assert_eq!(reopened.snapshot().unwrap(), Some(old.clone()));
    check(&reopened, &old, false);
    let pending = stage(&reopened);
    check(&reopened, &old, false);
    assert!(matches!(
        pending.commit(head("replayed"), &[]),
        Publication::Committed(_)
    ));
    let replayed = reopened.snapshot().unwrap().unwrap();
    assert_eq!(replayed.frontier, "1");
    for key in keys() {
        assert_eq!(
            reopened
                .read_committed_point(&old, &key, GRANT)
                .progress
                .unwrap_err()
                .kind,
            StoreErrorKind::Stale
        );
    }
    check(&reopened, &replayed, true);
}
