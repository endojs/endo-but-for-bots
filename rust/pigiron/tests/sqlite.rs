#![forbid(unsafe_code)]
#![cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]

use pigiron::sqlite::{
    Change, NextHead, Output, PointKey, Publication, Reconciliation, Space, SqliteStore,
};
use pigiron::{
    program_wire::{
        compile_artifact_for_profile, install_for_profile, resolve_for_profile, ScriptProfile,
    },
    store::{StoreGroup, ASYNC_FORMAT, EXCEPTION_FORMAT, PROMISE_FORMAT},
    vm::{create_compartment, create_promise_compartment},
};
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        static SERIAL: AtomicUsize = AtomicUsize::new(0);
        loop {
            let path = std::env::temp_dir().join(format!(
                "pigiron-sqlite-{}-{}",
                std::process::id(),
                SERIAL.fetch_add(1, Ordering::Relaxed)
            ));
            match fs::create_dir(&path) {
                Ok(()) => return Self(path),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => panic!("create fixture: {e}"),
            }
        }
    }

    fn open(&self) -> SqliteStore {
        SqliteStore::open(self.0.join("fixture.sqlite")).unwrap()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn next(revision: &str) -> NextHead {
    NextHead {
        revision: revision.into(),
        format_version: "1".into(),
        consumer: vec![9],
    }
}

fn key(id: u32) -> PointKey {
    PointKey {
        space: Space::Heap,
        key: id.to_be_bytes().to_vec(),
    }
}

fn output(byte: u8) -> Output {
    Output {
        tag: 37,
        payload: vec![byte],
    }
}

// STORE-COMMIT-1, STORE-FAILURE-1, TURN-EFFECT-1
#[test]
fn rollback_one_delivery_then_reopen_with_ordered_outputs() {
    let fixture = Fixture::new();
    let store = fixture.open();
    let mut group = store.begin(None).unwrap();
    group.begin_delivery().unwrap();
    group
        .stage(&[Change::Put(key(1), vec![1])], &[output(0xaa)])
        .unwrap();
    group.finish_delivery().unwrap();
    group.begin_delivery().unwrap();
    group
        .stage(&[Change::Put(key(1), vec![2])], &[output(0xbb)])
        .unwrap();
    assert_eq!(fixture.open().snapshot().unwrap(), None);
    group.discard_delivery().unwrap();
    assert_eq!(group.read(&[key(1)]).unwrap(), [Some(vec![1])]);
    group.begin_delivery().unwrap();
    group
        .stage(&[Change::Put(key(1), vec![3])], &[output(0xcc)])
        .unwrap();
    group.finish_delivery().unwrap();
    assert!(matches!(
        group.commit(next("r1"), &[]),
        Publication::Committed(_)
    ));
    drop(store);
    let reopened = fixture.open();
    let head = reopened.snapshot().unwrap().unwrap();
    assert_eq!(head.frontier, "2");
    assert_eq!(
        reopened.read(&head, &[key(1), key(2), key(1)]).unwrap(),
        [Some(vec![3]), None, Some(vec![3])]
    );
    let batch = reopened.batch(&head, "r1").unwrap().unwrap();
    assert_eq!(
        batch
            .iter()
            .map(|r| (&r.revision, r.ordinal, r.tag, r.payload.as_slice()))
            .collect::<Vec<_>>(),
        [
            (&head.revision, 0, 37, &[0xaa][..]),
            (&head.revision, 1, 37, &[0xcc][..])
        ]
    );
    assert!(matches!(
        reopened.reconcile(None, "r1", true),
        Reconciliation::Committed(_)
    ));
    assert_eq!(
        reopened.reconcile(Some("r1"), "r2", false),
        Reconciliation::Unresolved
    );
    let group = reopened.begin(Some("r1")).unwrap();
    assert!(matches!(
        group.commit(next("r2"), &["r1".into()]),
        Publication::Committed(_)
    ));
    let head = reopened.snapshot().unwrap().unwrap();
    assert!(reopened.batch(&head, "r1").unwrap().is_none());
}

// STORE-POINT-LOOKUP-1. This lower-level fixture measures record traffic and SQLite
// statement counters. The end-to-end WAKE budget additionally covers the guest Map index.
#[test]
fn cold_sqlite_point_read_at_two_scales() {
    if let Some(path) = std::env::var_os("PIGIRON_POINT_FIXTURE") {
        let n: u32 = std::env::var("PIGIRON_RECORD_COUNT")
            .unwrap()
            .parse()
            .unwrap();
        let id: u32 = std::env::var("PIGIRON_LOOKUP_KEY")
            .unwrap()
            .parse()
            .unwrap();
        let cold = SqliteStore::open(path).unwrap();
        let snapshot = cold.snapshot().unwrap().unwrap();
        let rows = cold.read(&snapshot, &[key(id)]).unwrap();
        let value = (id < n).then(|| id.to_le_bytes().to_vec());
        assert_eq!(rows.as_slice(), std::slice::from_ref(&value));
        let mut group = cold.begin(Some(&snapshot.revision)).unwrap();
        group.begin_delivery().unwrap();
        let changes = value
            .as_ref()
            .map(|bytes| Change::Put(key(id), bytes.clone()));
        group
            .stage(changes.as_slice(), &[output(u8::from(value.is_some()))])
            .unwrap();
        group.finish_delivery().unwrap();
        let marker = id.to_string();
        assert!(matches!(
            group.commit(next(&marker), &[]),
            Publication::Committed(_)
        ));
        let head = cold.snapshot().unwrap().unwrap();
        let batch = cold.batch(&head, &marker).unwrap().unwrap();
        assert_eq!(batch[0].payload, [u8::from(value.is_some())]);
        let work = cold.work();
        assert_eq!(work.fullscan_steps, 0);
        assert!(work.read_records <= 16, "{n} records, counters {work:?}");
        assert!(work.read_bytes <= 1024, "{n} records, counters {work:?}");
        assert!(work.vm_steps < 1024, "{n} records, counters {work:?}");
        return;
    }
    for n in [1024u32, 1_000_000] {
        let fixture = Fixture::new();
        let store = fixture.open();
        let mut group = store.begin(None).unwrap();
        for start in (0..n).step_by(4096) {
            let changes = (start..(start + 4096).min(n))
                .map(|id| Change::Put(key(id), id.to_le_bytes().to_vec()))
                .collect::<Vec<_>>();
            group.stage_group(&changes).unwrap();
        }
        assert!(matches!(
            group.commit(next("seed"), &[]),
            Publication::Committed(_)
        ));
        drop(store);
        for id in [n / 3, n + 1] {
            let status = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "cold_sqlite_point_read_at_two_scales"])
                .env("PIGIRON_POINT_FIXTURE", fixture.0.join("fixture.sqlite"))
                .env("PIGIRON_RECORD_COUNT", n.to_string())
                .env("PIGIRON_LOOKUP_KEY", id.to_string())
                .status()
                .unwrap();
            assert!(status.success(), "cold lookup child failed at size {n}");
        }
    }
}

// STORE-COMPATIBILITY-1
#[test]
fn future_format_is_recognized_before_v1_schema_validation() {
    use pigiron::sqlite::StoreErrorKind;
    let fixture = Fixture::new();
    drop(fixture.open());
    let path = fixture.0.join("fixture.sqlite");
    let conn = rusqlite::Connection::open(&path).unwrap();
    conn.execute_batch(
        // Keep the hypothetical future schema beyond the supported profile revisions.
        "ALTER TABLE pigiron_meta ADD COLUMN extra INTEGER; UPDATE pigiron_meta SET version = '999'",
    )
    .unwrap();
    drop(conn);
    assert_eq!(
        SqliteStore::open(&path).err().unwrap().kind,
        StoreErrorKind::UnsupportedFormat
    );
    let conn = rusqlite::Connection::open(&path).unwrap();
    conn.execute_batch("UPDATE pigiron_meta SET version = '1'")
        .unwrap();
    drop(conn);
    assert_eq!(
        SqliteStore::open(&path).err().unwrap().kind,
        StoreErrorKind::Corrupt
    );
}

#[test]
fn promise_format_is_published_with_script_grants_and_cannot_be_downgraded() {
    let fixture = Fixture::new();
    let store = fixture.open();
    let mut group = store.begin(None).unwrap();
    let source = "new Promise(function (resolve) { resolve(1); });";
    let artifact = compile_artifact_for_profile(source, ScriptProfile::Promise).unwrap();
    create_promise_compartment(&mut group, 1, &[]).unwrap();
    install_for_profile(&mut group, 1, &artifact, ScriptProfile::Promise).unwrap();
    assert!(matches!(
        group.commit(next("bad"), &[]),
        Publication::Failed(_)
    ));
    assert_eq!(store.snapshot().unwrap(), None);

    let mut group = store.begin(None).unwrap();
    create_promise_compartment(&mut group, 1, &[]).unwrap();
    install_for_profile(&mut group, 1, &artifact, ScriptProfile::Promise).unwrap();
    let mut head = next("promise");
    head.format_version = PROMISE_FORMAT.into();
    assert!(matches!(group.commit(head, &[]), Publication::Committed(_)));
    drop(store);

    let reopened = fixture.open();
    assert_eq!(
        reopened.snapshot().unwrap().unwrap().format_version,
        PROMISE_FORMAT
    );
    let mut group = reopened.begin(Some("promise")).unwrap();
    assert!(create_compartment(&mut group, 2, &[]).is_err());
    assert!(resolve_for_profile(&mut group, 1, source, ScriptProfile::Promise).is_ok());
    assert!(matches!(
        group.commit(next("downgrade"), &[]),
        Publication::Failed(_)
    ));
    assert_eq!(reopened.snapshot().unwrap().unwrap().revision, "promise");

    let core = Fixture::new();
    let core = core.open();
    let group = core.begin(None).unwrap();
    assert!(matches!(
        group.commit(next("core"), &[]),
        Publication::Committed(_)
    ));
    let mut group = core.begin(Some("core")).unwrap();
    assert!(create_promise_compartment(&mut group, 1, &[]).is_err());
}

// SQLITE-TRANSACTIONS-1, STORE-FAILURE-1: exit without unwinding at either side of COMMIT.
#[test]
fn process_loss_on_each_side_of_publication() {
    const DATABASE: &str = "PIGIRON_CRASH_TEST_DATABASE";
    let collection = PointKey {
        space: Space::Heap,
        key: vec![3, 1],
    };
    if let Some(path) = std::env::var_os(DATABASE) {
        let store = SqliteStore::open(path).unwrap();
        let mut group = store.begin(None).unwrap();
        group.begin_delivery().unwrap();
        group
            .stage(
                &[
                    Change::Put(key(1), vec![99]),
                    Change::Put(collection, vec![98]),
                ],
                &[output(17)],
            )
            .unwrap();
        group.finish_delivery().unwrap();
        if std::env::var_os("PIGIRON_CRASH_AFTER_COMMIT").is_some() {
            assert!(matches!(
                group.commit(next("attempt"), &[]),
                Publication::Committed(_)
            ));
        }
        std::process::exit(17);
    }
    for commit in [false, true] {
        let fixture = Fixture::new();
        let mut child = std::process::Command::new(std::env::current_exe().unwrap());
        child
            .args(["--exact", "process_loss_on_each_side_of_publication"])
            .env(DATABASE, fixture.0.join("fixture.sqlite"))
            .env_remove("PIGIRON_CRASH_AFTER_COMMIT");
        if commit {
            child.env("PIGIRON_CRASH_AFTER_COMMIT", "1");
        }
        assert_eq!(child.status().unwrap().code(), Some(17));
        let store = fixture.open();
        if commit {
            let head = store.snapshot().unwrap().unwrap();
            assert_eq!(head.frontier, "1");
            assert_eq!(
                store.read(&head, &[key(1), collection.clone()]).unwrap(),
                [Some(vec![99]), Some(vec![98])]
            );
            assert_eq!(
                store.batch(&head, "attempt").unwrap().unwrap()[0].payload,
                [17]
            );
        } else {
            assert!(store.snapshot().unwrap().is_none());
            assert_eq!(
                store.reconcile(None, "attempt", true),
                Reconciliation::Unpublished
            );
            let mut group = store.begin(None).unwrap();
            assert_eq!(
                group.read(&[key(1), collection.clone()]).unwrap(),
                [None, None]
            );
        }
    }
}

#[test]
fn async_format_selection_only_applies_to_fresh_sqlite_checkpoints() {
    let fixture = Fixture::new();
    let store = fixture.open();
    let mut group = store.begin(None).unwrap();
    assert!(matches!(
        group.commit(next("core"), &[]),
        Publication::Committed(_)
    ));
    group = store.begin(Some("core")).unwrap();
    assert!(group.enable_async_format().is_err());
    drop(group);

    let fixture = Fixture::new();
    let store = fixture.open();
    let mut group = store.begin(None).unwrap();
    group.enable_promise_format().unwrap();
    let mut head = next("promise");
    head.format_version = PROMISE_FORMAT.into();
    assert!(matches!(group.commit(head, &[]), Publication::Committed(_)));
    group = store.begin(Some("promise")).unwrap();
    assert!(group.enable_async_format().is_err());

    let fixture = Fixture::new();
    let store = fixture.open();
    let mut group = store.begin(None).unwrap();
    group.enable_async_format().unwrap();
    assert!(group.enable_promise_format().is_err());
    let source = "async function f() { return await 1; }";
    let artifact = compile_artifact_for_profile(source, ScriptProfile::Async).unwrap();
    install_for_profile(&mut group, 1, &artifact, ScriptProfile::Async).unwrap();
    let mut head = next("async");
    head.format_version = ASYNC_FORMAT.into();
    assert!(matches!(group.commit(head, &[]), Publication::Committed(_)));
    drop(store);

    let reopened = fixture.open();
    assert_eq!(
        reopened.snapshot().unwrap().unwrap().format_version,
        ASYNC_FORMAT
    );
    let mut group = reopened.begin(Some("async")).unwrap();
    assert!(group.enable_exception_format().is_err());
    assert!(resolve_for_profile(&mut group, 1, source, ScriptProfile::Async).is_ok());
    assert!(resolve_for_profile(&mut group, 1, source, ScriptProfile::Promise).is_err());
    assert!(matches!(
        group.commit(next("downgrade"), &[]),
        Publication::Failed(_)
    ));
}

#[test]
fn exception_format_reopens_its_own_grants() {
    let fixture = Fixture::new();
    let store = fixture.open();
    let mut group = store.begin(None).unwrap();
    group.enable_exception_format().unwrap();
    let source = "try { throw 1; } catch (e) { e; }";
    let artifact = compile_artifact_for_profile(source, ScriptProfile::Exception).unwrap();
    install_for_profile(&mut group, 1, &artifact, ScriptProfile::Exception).unwrap();

    let older = compile_artifact_for_profile("1;", ScriptProfile::Async).unwrap();
    assert!(install_for_profile(&mut group, 1, &older, ScriptProfile::Exception).is_err());

    let mut head = next("exception");
    head.format_version = EXCEPTION_FORMAT.into();
    assert!(matches!(group.commit(head, &[]), Publication::Committed(_)));
    drop(store);

    let reopened = fixture.open();
    let head = reopened.snapshot().unwrap().unwrap();
    assert_eq!(head.format_version, EXCEPTION_FORMAT);
    let mut group = reopened.begin(Some(&head.revision)).unwrap();
    assert!(group.enable_async_format().is_err());
    assert!(resolve_for_profile(&mut group, 1, source, ScriptProfile::Exception).is_ok());
}

#[test]
fn bounded_point_reads_reject_oversized_blobs_without_copying_the_payload() {
    let fixture = Fixture::new();
    let store = fixture.open();
    let mut group = store.begin(None).unwrap();
    group
        .stage_group(&[
            Change::Put(key(1), vec![0; 4 * 1024 * 1024]),
            Change::Put(key(2), vec![]),
        ])
        .unwrap();
    assert!(matches!(
        group.commit(next("bounded"), &[]),
        Publication::Committed(_)
    ));

    let mut group = store.begin(Some("bounded")).unwrap();
    assert_eq!(group.read_bounded(&key(2), 0).unwrap(), Some(vec![]));
    assert_eq!(group.read_bounded(&key(3), 0).unwrap(), None);
    group.begin_delivery().unwrap();
    group
        .stage(&[Change::Put(key(1), vec![7, 8])], &[])
        .unwrap();
    assert_eq!(group.read_bounded(&key(1), 2).unwrap(), Some(vec![7, 8]));
    group.discard_delivery().unwrap();

    let before = store.work();
    let error = group.read_bounded(&key(1), 2).unwrap_err();
    assert_eq!(error.kind, pigiron::store::StoreErrorKind::Corrupt);
    let after = store.work();
    assert_eq!(after.read_records - before.read_records, 1);
    assert_eq!(after.read_bytes - before.read_bytes, 5, "point key only");
    assert_eq!(after.fullscan_steps, before.fullscan_steps);

    let group = store.begin(Some("bounded")).unwrap();
    group.discard().unwrap();
}

#[cfg(feature = "conformance-cli")]
#[test]
fn harden_exhaustion_and_exact_retry_survive_cold_reopen() {
    use pigiron::{
        heap::Value,
        store::BINDINGS_FORMAT,
        vm::{create_bindings_compartment, evaluate, DeliveryProgress, Evaluation},
    };

    const SETUP: &str = "var root = {}, child = {}; root.self = root; root.child = child;";
    const HARDEN: &str = "harden(root);";
    const UNFROZEN: &str = "!Object.isFrozen(root) && !Object.isFrozen(child);";
    const FROZEN: &str = "Object.isFrozen(root) && Object.isFrozen(child);";
    // Seven guest instructions, one dispatch, and ten graph credits.
    const EXACT: u64 = 18;

    let fixture = Fixture::new();
    {
        let store = fixture.open();
        let mut group = store.begin(None).unwrap();
        create_bindings_compartment(&mut group, 1, &[]).unwrap();
        for source in [SETUP, HARDEN, UNFROZEN, FROZEN] {
            let artifact = compile_artifact_for_profile(source, ScriptProfile::Bindings).unwrap();
            install_for_profile(&mut group, 1, &artifact, ScriptProfile::Bindings).unwrap();
        }
        assert!(matches!(
            evaluate(&mut group, 1, SETUP, 1_000).unwrap(),
            (
                DeliveryProgress::Quiescent { .. },
                Some(Evaluation::Completed(_))
            )
        ));
        let mut head = next("harden-retry");
        head.format_version = BINDINGS_FORMAT.into();
        assert!(matches!(group.commit(head, &[]), Publication::Committed(_)));
    }
    {
        let store = fixture.open();
        let mut group = store.begin(Some("harden-retry")).unwrap();
        assert!(matches!(
            evaluate(&mut group, 1, HARDEN, EXACT - 1).unwrap(),
            (DeliveryProgress::FuelExhausted { fuel }, None) if fuel.consumed == EXACT - 1
        ));
        assert!(matches!(
            evaluate(&mut group, 1, UNFROZEN, 1_000).unwrap().1,
            Some(Evaluation::Completed(Value::Bool(true)))
        ));
        group.discard().unwrap();
    }
    {
        let store = fixture.open();
        let mut group = store.begin(Some("harden-retry")).unwrap();
        assert!(matches!(
            evaluate(&mut group, 1, HARDEN, EXACT).unwrap(),
            (DeliveryProgress::Quiescent { fuel }, Some(Evaluation::Completed(Value::Object(_))))
                if fuel.consumed == EXACT
        ));
        assert!(matches!(
            evaluate(&mut group, 1, FROZEN, 1_000).unwrap().1,
            Some(Evaluation::Completed(Value::Bool(true)))
        ));
        group.discard().unwrap();
    }
}

#[cfg(feature = "conformance-cli")]
#[test]
fn iterator_profile_keeps_v2_intrinsic_reference_after_sqlite_reopen() {
    use pigiron::{
        heap::Value,
        store::{StoreErrorKind, ITERATORS_FORMAT},
        vm::{
            create_bindings_compartment, create_iterator_compartment, evaluate, DeliveryProgress,
            Evaluation, ITERATORS_SCHEDULE,
        },
    };

    const SETUP: &str = "var saved = Array.prototype.values;";
    const VERIFY: &str = "saved === Array.prototype[Symbol.iterator];";
    let fixture = Fixture::new();
    {
        let store = fixture.open();
        let mut group = store.begin(None).unwrap();
        create_iterator_compartment(&mut group, 1, &[]).unwrap();
        for source in [SETUP, VERIFY] {
            let artifact = compile_artifact_for_profile(source, ScriptProfile::Iterators).unwrap();
            install_for_profile(&mut group, 1, &artifact, ScriptProfile::Iterators).unwrap();
        }
        assert!(matches!(
            evaluate(&mut group, 1, SETUP, 10_000).unwrap().0,
            DeliveryProgress::Quiescent { fuel } if fuel.schedule == ITERATORS_SCHEDULE
        ));
        let mut head = next("iterators");
        head.format_version = ITERATORS_FORMAT.into();
        assert!(matches!(group.commit(head, &[]), Publication::Committed(_)));
    }
    let store = fixture.open();
    let mut group = store.begin(Some("iterators")).unwrap();
    assert_eq!(group.checkpoint_format(), ITERATORS_FORMAT);
    assert_eq!(
        create_bindings_compartment(&mut group, 2, &[])
            .unwrap_err()
            .kind,
        StoreErrorKind::UnsupportedFormat,
    );
    assert!(matches!(
        evaluate(&mut group, 1, VERIFY, 10_000).unwrap().1,
        Some(Evaluation::Completed(Value::Bool(true))),
    ));
}

// The SQLite physical marker is independent of the logical checkpoint format.
#[test]
fn incompatible_sqlite_layouts_fail_before_point_access() {
    use pigiron::sqlite::StoreErrorKind;

    for (historical, mutation, expected) in [
        (
            false,
            "PRAGMA user_version = 27",
            StoreErrorKind::UnsupportedFormat,
        ),
        (false, "PRAGMA user_version = 0", StoreErrorKind::Corrupt),
        (false, "PRAGMA user_version = 1", StoreErrorKind::Corrupt),
        (false, "PRAGMA user_version = 2", StoreErrorKind::Corrupt),
        (
            false,
            "DROP TABLE pigiron_set_mask_pack",
            StoreErrorKind::Corrupt,
        ),
        (true, "PRAGMA user_version = 1", StoreErrorKind::Corrupt),
        (
            false,
            "DROP TABLE pigiron_collection",
            StoreErrorKind::Corrupt,
        ),
        (
            true,
            "CREATE TABLE PIGIRON_COLLECTION (unexpected TEXT)",
            StoreErrorKind::Corrupt,
        ),
    ] {
        let fixture = Fixture::new();
        let path = fixture.0.join("fixture.sqlite");
        if historical {
            rusqlite::Connection::open(&path)
                .unwrap()
                .execute_batch(include_str!("support/sqlite-shared.sql"))
                .unwrap();
        } else {
            drop(fixture.open());
        }
        rusqlite::Connection::open(&path)
            .unwrap()
            .execute_batch(mutation)
            .unwrap();
        assert_eq!(
            SqliteStore::open(&path).err().unwrap().kind,
            expected,
            "{mutation}"
        );
    }
}

#[test]
fn physical_layouts_preserve_checkpoint_point_semantics_and_backup() {
    for version in [0, 1, 2, 3] {
        let fixture = Fixture::new();
        let path = fixture.0.join("fixture.sqlite");
        if version < 3 {
            rusqlite::Connection::open(&path)
                .unwrap()
                .execute_batch(match version {
                    0 => include_str!("support/sqlite-shared.sql"),
                    1 => include_str!("support/sqlite-split-map.sql"),
                    2 => include_str!("support/sqlite-split-map-set.sql"),
                    _ => unreachable!(),
                })
                .unwrap();
        }
        let mut keys = vec![
            PointKey {
                space: Space::Heap,
                key: vec![],
            },
            PointKey {
                space: Space::Code,
                key: vec![3],
            },
            PointKey {
                space: Space::Heap,
                key: vec![3],
            },
            PointKey {
                space: Space::Heap,
                key: vec![4],
            },
            PointKey {
                space: Space::Heap,
                key: vec![0x12],
            },
            PointKey {
                space: Space::Heap,
                key: vec![0x13],
            },
        ];
        keys.extend((0x18..=0x1b).map(|prefix| PointKey {
            space: Space::Heap,
            key: vec![prefix],
        }));
        let expected = keys
            .iter()
            .map(|key| Some(vec![key.space as u8, key.key.len() as u8]))
            .collect::<Vec<_>>();
        let store = fixture.open();
        let mut group = store.begin(None).unwrap();
        group
            .stage_group(
                &keys
                    .iter()
                    .zip(&expected)
                    .map(|(key, value)| Change::Put(key.clone(), value.clone().unwrap()))
                    .collect::<Vec<_>>(),
            )
            .unwrap();
        group.begin_delivery().unwrap();
        group
            .stage(
                &[
                    Change::Delete(keys[0].clone()),
                    Change::Delete(keys[2].clone()),
                    Change::Delete(keys[6].clone()),
                ],
                &[output(5)],
            )
            .unwrap();
        assert_eq!(group.read(&keys).unwrap()[0], None);
        assert_eq!(group.read_bounded(&keys[2], 2).unwrap(), None);
        assert_eq!(group.read_bounded(&keys[6], 2).unwrap(), None);
        group.discard_delivery().unwrap();
        assert_eq!(group.read(&keys).unwrap(), expected);
        assert_eq!(group.read_bounded(&keys[2], 2).unwrap(), expected[2]);
        assert!(matches!(
            group.commit(next("seed"), &[]),
            Publication::Committed(_)
        ));

        let connection = rusqlite::Connection::open(&path).unwrap();
        let marker: i64 = connection
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .unwrap();
        assert_eq!(marker, version);
        if version != 0 {
            assert!(connection
                .execute("INSERT INTO pigiron_record VALUES (1, X'0300', X'')", [],)
                .is_err());
            assert!(connection
                .execute(
                    "INSERT INTO pigiron_collection VALUES (2, X'0300', X'')",
                    [],
                )
                .is_err());
            let collection_records: i64 = connection
                .query_row("SELECT count(*) FROM pigiron_collection", [], |row| {
                    row.get(0)
                })
                .unwrap();
            assert_eq!(collection_records, if version == 1 { 3 } else { 6 });
        }
        drop(connection);
        let backup = fixture.0.join("backup.sqlite");
        store.backup(&backup).unwrap();
        let reopened = SqliteStore::open(backup).unwrap();
        let head = reopened.snapshot().unwrap().unwrap();
        assert_eq!(head.format_version, "1");
        assert_eq!(reopened.read(&head, &keys).unwrap(), expected);
        assert_eq!(reopened.batch(&head, "seed").unwrap(), None);
    }
}

#[test]
fn sqlite_tooling_objects_do_not_invalidate_a_checkpoint() {
    for historical in [false, true] {
        let fixture = Fixture::new();
        let path = fixture.0.join("fixture.sqlite");
        let connection = rusqlite::Connection::open(&path).unwrap();
        if historical {
            connection
                .execute_batch(include_str!("support/sqlite-shared.sql"))
                .unwrap();
        } else {
            drop(fixture.open());
        }
        connection.execute_batch("ANALYZE").unwrap();
        drop(connection);
        drop(fixture.open());

        let connection = rusqlite::Connection::open(&path).unwrap();
        connection.execute_batch(
            "CREATE TABLE user_notes (note TEXT); CREATE INDEX user_notes_idx ON user_notes(note)",
        ).unwrap();
        drop(connection);
        drop(fixture.open());
    }
}

#[test]
fn artifact_length_uses_one_index_lookup_and_no_payload_bytes() {
    use pigiron::store::{StoreErrorKind, CONSUMER_MESSAGE_DELIVERY_FORMAT};

    let artifact = PointKey {
        space: Space::Code,
        key: vec![0; 32],
    };
    let measure = |unrelated: u32| {
        let fixture = Fixture::new();
        let store = fixture.open();
        let mut group = store.begin(None).unwrap();
        group.enable_consumer_message_delivery_format().unwrap();
        group.enable_consumer_message_delivery_format().unwrap();
        group
            .stage_group(&[Change::Put(artifact.clone(), vec![0; 1024 * 1024])])
            .unwrap();
        assert!(group.enable_consumer_message_delivery_format().is_err());
        for index in 0..unrelated {
            let mut other = artifact.clone();
            other.key[..4].copy_from_slice(&(index + 1).to_be_bytes());
            group.stage_group(&[Change::Put(other, vec![1])]).unwrap();
        }
        let mut head = next("consumer");
        head.format_version = CONSUMER_MESSAGE_DELIVERY_FORMAT.into();
        assert!(matches!(group.commit(head, &[]), Publication::Committed(_)));
        drop(store);

        let reopened = fixture.open();
        let mut group = reopened.begin(Some("consumer")).unwrap();
        assert_eq!(group.checkpoint_format(), CONSUMER_MESSAGE_DELIVERY_FORMAT);
        assert!(group.enable_consumer_message_delivery_format().is_err());
        assert!(group.enable_exponentiation_format().is_err());
        group.begin_delivery().unwrap();
        group
            .stage(&[Change::Delete(artifact.clone())], &[])
            .unwrap();
        assert_eq!(group.read_artifact_len(&artifact, 0).unwrap(), None);
        group
            .stage(&[Change::Put(artifact.clone(), vec![])], &[])
            .unwrap();
        assert_eq!(group.read_artifact_len(&artifact, 0).unwrap(), Some(0));
        group.discard_delivery().unwrap();

        let before = reopened.work();
        assert_eq!(
            group.read_artifact_len(&artifact, 1024 * 1024).unwrap(),
            Some(1024 * 1024)
        );
        let after = reopened.work();
        assert_eq!(after.read_records - before.read_records, 1);
        assert_eq!(after.read_bytes - before.read_bytes, 33);
        assert_eq!(after.fullscan_steps, before.fullscan_steps);
        assert_eq!(
            group.read_artifact_len(&artifact, 0).unwrap_err().kind,
            StoreErrorKind::Corrupt
        );
        let mut retry = reopened.begin(Some("consumer")).unwrap();
        assert!(retry.supports_consumer_message_delivery());
        retry
            .stage_group(&[Change::Delete(artifact.clone())])
            .unwrap();
        retry.fail_group();
        retry.fail_group();
        let mut retry = reopened.begin(Some("consumer")).unwrap();
        assert_eq!(
            retry.read_artifact_len(&artifact, 1024 * 1024).unwrap(),
            Some(1024 * 1024)
        );
        after.vm_steps - before.vm_steps
    };
    assert_eq!(measure(0), measure(4096));
}

#[cfg(feature = "browser-cli")]
#[test]
fn consumer_transfer_preserves_original_heads_and_retires_only_disposed_batches() {
    use pigiron::{
        store::{transfer::LogicalCheckpoint, StoreErrorKind, CONSUMER_MESSAGE_DELIVERY_FORMAT},
        vm::{initialize_consumer, Lineage},
    };
    use serde_json::{json, Value};

    let source = Fixture::new();
    let target = Fixture::new();
    let original = source.open();
    let lineage = "19".repeat(32);
    let publish =
        |store: &SqliteStore, expected, revision: &str, byte: Option<u8>, retire: &[String]| {
            let mut group = store.begin(expected).unwrap();
            if expected.is_none() {
                initialize_consumer(&mut group, Lineage::new([0x19; 32])).unwrap();
            }
            group.begin_delivery().unwrap();
            let outputs = byte.map(output).into_iter().collect::<Vec<_>>();
            group.stage(&[], &outputs).unwrap();
            group.finish_delivery().unwrap();
            group.commit(
                NextHead {
                    revision: revision.into(),
                    format_version: CONSUMER_MESSAGE_DELIVERY_FORMAT.into(),
                    consumer: vec![revision.as_bytes()[0]],
                },
                retire,
            )
        };
    // Even schema creation rolls back when the first publication fails.
    assert!(matches!(
        publish(&original, None, "r1", Some(1), &["r1".into()]),
        Publication::Failed(_)
    ));
    assert!(original.snapshot().unwrap().is_none());
    for (expected, revision, output, retire) in [
        (None, "r1", Some(1), vec![]),
        (Some("r1"), "quiet", None, vec![]),
        (Some("quiet"), "b", Some(2), vec![]),
        (Some("b"), "current", None, vec!["r1".into()]),
    ] {
        assert!(matches!(
            publish(&original, expected, revision, output, &retire),
            Publication::Committed(_)
        ));
    }
    drop(original);
    let original = source.open();
    let image = original.export_transfer(&lineage).unwrap().to_json();
    assert_eq!(
        image["history"],
        json!([
            {
                "head": {
                    "revision": "b", "frontier": "3", "consumer": [98],
                    "formatVersion": CONSUMER_MESSAGE_DELIVERY_FORMAT,
                },
                "parent": null,
            },
            {"head": image["head"], "parent": "b"},
        ]),
    );
    assert_eq!(
        image["batches"],
        json!([["b", [{"tag": 37, "payload": [2]}]]])
    );
    assert!(matches!(
        original.export_transfer(&"18".repeat(32)),
        Err(error) if error.kind == StoreErrorKind::Conflict
    ));

    // Include history received from a backend that retained an empty publication.
    let mut browser_image = image;
    browser_image["history"][0]["parent"] = json!("older");
    browser_image["history"]
        .as_array_mut()
        .unwrap()
        .push(json!({
            "head": {
                "revision": "older", "frontier": "2", "consumer": [99],
                "formatVersion": CONSUMER_MESSAGE_DELIVERY_FORMAT,
            },
            "parent": null,
        }));
    let imported = LogicalCheckpoint::from_json(&browser_image, &lineage).unwrap();
    let destination = target.open();
    let writer = destination.begin(None).unwrap();
    assert!(matches!(
        destination.import_transfer(&imported, &lineage),
        Err(error) if error.kind == StoreErrorKind::Contention
    ));
    assert!(destination.snapshot().unwrap().is_none());
    writer.discard().unwrap();
    destination.import_transfer(&imported, &lineage).unwrap();
    drop(destination);
    let destination = target.open();
    assert_eq!(
        destination.export_transfer(&lineage).unwrap().to_json(),
        imported.to_json(),
    );
    assert!(matches!(
        destination.import_transfer(&imported, &lineage),
        Err(error) if error.kind == StoreErrorKind::Conflict
    ));
    assert!(matches!(
        publish(&destination, Some("current"), "next", None, &["b".into()]),
        Publication::Committed(_)
    ));
    let updated = destination.export_transfer(&lineage).unwrap().to_json();
    assert_eq!(updated["batches"], json!([]));
    assert_eq!(updated["history"][0]["parent"], json!("older"));
    assert_eq!(updated["history"][1]["parent"], json!("current"));
    assert_eq!(updated["history"][2]["parent"], Value::Null);
}

// OBJENUM-PROFILE-1: admit only a fresh native base lineage on layout 3.
#[test]
fn object_enumeration_sqlite_cold_resume_and_exact_format() {
    use pigiron::store::{StoreErrorKind, OBJECT_ENUMERATION_FORMAT, PROXY_FORMAT};

    const FIXTURE_ENV: &str = "PIGIRON_OBJECT_ENUMERATION_SQLITE_FIXTURE";
    if let Some(path) = std::env::var_os(FIXTURE_ENV) {
        let store = SqliteStore::open(path).unwrap();
        let head = store.snapshot().unwrap().unwrap();
        assert_eq!(head.format_version, OBJECT_ENUMERATION_FORMAT);
        assert_eq!(head.frontier, "1");
        assert_eq!(store.read(&head, &[key(1)]).unwrap(), [Some(vec![63])]);
        assert_eq!(
            store.batch(&head, "candidate").unwrap().unwrap()[0].payload,
            [63]
        );
        #[cfg(feature = "checkpoint-transfer")]
        assert_eq!(
            store.export_transfer("lineage").err().unwrap().kind,
            StoreErrorKind::UnsupportedFormat,
        );

        let mut group = store.begin(Some("candidate")).unwrap();
        assert_eq!(group.checkpoint_format(), OBJECT_ENUMERATION_FORMAT);
        assert_eq!(
            group.enable_proxy_format().unwrap_err().kind,
            StoreErrorKind::UnsupportedFormat,
        );
        let mut wrong = next("wrong-format");
        wrong.format_version = PROXY_FORMAT.into();
        assert!(matches!(group.commit(wrong, &[]), Publication::Failed(_)));

        let mut group = store.begin(Some("candidate")).unwrap();
        group.begin_delivery().unwrap();
        group
            .stage(&[Change::Put(key(1), vec![64])], &[output(64)])
            .unwrap();
        group.finish_delivery().unwrap();
        let mut resumed = next("resumed");
        resumed.format_version = OBJECT_ENUMERATION_FORMAT.into();
        assert!(matches!(
            group.commit(resumed, &["candidate".into()]),
            Publication::Committed(_),
        ));
        return;
    }

    let fixture = Fixture::new();
    let path = fixture.0.join("fixture.sqlite");
    {
        let store = fixture.open();
        let mut group = store.begin(None).unwrap();
        assert_eq!(group.checkpoint_format(), "1");
        group.enable_object_enumeration_format().unwrap();
        group.begin_delivery().unwrap();
        group
            .stage(&[Change::Put(key(1), vec![63])], &[output(63)])
            .unwrap();
        group.finish_delivery().unwrap();
        let mut initial = next("candidate");
        initial.format_version = OBJECT_ENUMERATION_FORMAT.into();
        assert!(matches!(
            group.commit(initial, &[]),
            Publication::Committed(_)
        ));
    }
    let status = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "object_enumeration_sqlite_cold_resume_and_exact_format",
        ])
        .env(FIXTURE_ENV, &path)
        .status()
        .unwrap();
    assert!(status.success(), "cold resume failed");

    let store = fixture.open();
    let head = store.snapshot().unwrap().unwrap();
    assert_eq!(head.revision, "resumed");
    assert_eq!(head.format_version, OBJECT_ENUMERATION_FORMAT);
    assert_eq!(head.frontier, "2");
    assert_eq!(store.read(&head, &[key(1)]).unwrap(), [Some(vec![64])]);
    assert!(store.batch(&head, "candidate").unwrap().is_none());
    drop(store);

    let connection = rusqlite::Connection::open(&path).unwrap();
    assert_eq!(
        connection
            .query_row("PRAGMA user_version", [], |row| row.get::<_, i64>(0))
            .unwrap(),
        3,
    );
    assert!(!connection
        .query_row(
            "SELECT EXISTS (SELECT 1 FROM sqlite_schema WHERE name = 'pigiron_retained_head')",
            [],
            |row| row.get::<_, bool>(0),
        )
        .unwrap());
    connection
        .execute_batch("UPDATE pigiron_meta SET version = '63+consumer-invoke-1'")
        .unwrap();
    assert_eq!(
        SqliteStore::open(&path).err().unwrap().kind,
        StoreErrorKind::UnsupportedFormat,
    );
    connection
        .execute_batch("UPDATE pigiron_meta SET version = '62'")
        .unwrap();
    assert_eq!(
        SqliteStore::open(&path).err().unwrap().kind,
        StoreErrorKind::Corrupt,
    );
    connection.execute_batch(
        "UPDATE pigiron_meta SET version = '63'; PRAGMA user_version = 2; DROP TABLE pigiron_set_mask_pack",
    ).unwrap();
    assert_eq!(
        SqliteStore::open(&path).err().unwrap().kind,
        StoreErrorKind::UnsupportedFormat,
    );
}

#[test]
fn object_enumeration_sqlite_refuses_existing_lineage_and_old_layout() {
    use pigiron::store::StoreErrorKind;

    let fixture = Fixture::new();
    let store = fixture.open();
    let group = store.begin(None).unwrap();
    assert!(matches!(
        group.commit(next("existing"), &[]),
        Publication::Committed(_)
    ));
    let mut group = store.begin(Some("existing")).unwrap();
    assert_eq!(
        group.enable_object_enumeration_format().unwrap_err().kind,
        StoreErrorKind::UnsupportedFormat,
    );
    assert_eq!(group.checkpoint_format(), "1");

    let old = Fixture::new();
    rusqlite::Connection::open(old.0.join("fixture.sqlite"))
        .unwrap()
        .execute_batch(include_str!("support/sqlite-split-map-set.sql"))
        .unwrap();
    let store = old.open();
    let mut group = store.begin(None).unwrap();
    assert_eq!(
        group.enable_object_enumeration_format().unwrap_err().kind,
        StoreErrorKind::UnsupportedFormat,
    );
    assert_eq!(group.checkpoint_format(), "1");
}
