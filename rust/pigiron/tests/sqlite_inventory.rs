#![forbid(unsafe_code)]
#![cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]

use std::{
    fs,
    path::PathBuf,
    process::Command,
    sync::atomic::{AtomicUsize, Ordering},
};

use pigiron::sqlite::{
    Change, Head, InventoryBudget, InventoryCursor, InventoryPointProgress, InventoryProgress,
    InventoryStep, InventoryWork, NextHead, PointKey, Publication, Space, SqliteStore,
    StoreErrorKind,
};
use pigiron::{
    store::CONSUMER_MESSAGE_DELIVERY_FORMAT,
    vm::{create_exponentiation_compartment, initialize_consumer, open_consumer, Lineage},
};
use rusqlite::{params, Connection};

#[cfg(feature = "conformance-cli")]
#[path = "support/inventory_fixture.rs"]
mod inventory_fixture;

const FULL: InventoryBudget = InventoryBudget {
    record_operations: 4,
    logical_bytes: u64::MAX,
};
const LARGE: usize = 1024 * 1024;

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "pigiron-inventory-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }

    fn path(&self) -> PathBuf {
        self.0.join("checkpoint.sqlite")
    }

    fn create(&self, schema: Option<&str>) -> Connection {
        let path = self.path();
        if let Some(schema) = schema {
            let connection = Connection::open(&path).unwrap();
            connection.execute_batch(schema).unwrap();
        }
        drop(SqliteStore::open(&path).unwrap());
        let connection = Connection::open(path).unwrap();
        connection
            .execute_batch("UPDATE pigiron_meta SET version = '16', revision = 'r1'")
            .unwrap();
        connection
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

fn step(
    store: &SqliteStore,
    head: &Head,
    cursor: Option<&InventoryCursor>,
    budget: InventoryBudget,
) -> InventoryStep {
    let step = store.inventory_next(head, cursor, budget);
    assert!(step.work.record_operations <= budget.record_operations);
    assert!(step.work.logical_bytes <= budget.logical_bytes);
    assert!(step.work.vm_steps <= 200, "{:?}", step.work);
    assert_eq!(step.work.fullscan_steps, 0);
    assert_eq!(step.work.sorts, 0);
    assert_eq!(step.work.autoindex_rows, 0);
    step
}

fn point(step: InventoryStep) -> (InventoryCursor, Vec<u8>) {
    let InventoryProgress::Point { cursor, value } = step.progress.unwrap() else {
        panic!("expected a point");
    };
    (cursor, value)
}

#[test]
fn native_inventory_exact_lookup_reserves_key_and_value_across_layouts() {
    use InventoryPointProgress::{Deferred, Missing, Point};

    for (schema, table, packed) in [
        (
            Some(include_str!("support/sqlite-shared.sql")),
            "pigiron_record",
            false,
        ),
        (
            Some(include_str!("support/sqlite-split-map.sql")),
            "pigiron_collection",
            false,
        ),
        (
            Some(include_str!("support/sqlite-split-map-set.sql")),
            "pigiron_collection",
            false,
        ),
        (None, "pigiron_collection", true),
    ] {
        let fixture = Fixture::new();
        let connection = fixture.create(schema);
        connection
            .execute_batch(&format!(
                "INSERT INTO {table} VALUES(1, x'0300', zeroblob({LARGE}));
                 INSERT INTO {table} VALUES(1, x'0301', x'');"
            ))
            .unwrap();
        let store = SqliteStore::open(fixture.path()).unwrap();
        let head = store.snapshot().unwrap().unwrap();
        let fixed = 32 + 5 + u64::from(packed) + 9 + 2;
        let read = |selector, record_operations, logical_bytes| {
            let key = PointKey {
                space: Space::Heap,
                key: vec![3, selector],
            };
            let budget = InventoryBudget {
                record_operations,
                logical_bytes,
            };
            let step = store.inventory_read_point(&head, &key, budget);
            assert!(step.work.record_operations <= record_operations);
            assert!(step.work.logical_bytes <= logical_bytes);
            assert!(step.work.vm_steps <= 200, "{:?}", step.work);
            assert_eq!(step.work.fullscan_steps, 0);
            assert_eq!(step.work.sorts, 0);
            assert_eq!(step.work.autoindex_rows, 0);
            (step.progress.unwrap(), step.work)
        };
        for (operations, bytes) in [(0, u64::MAX), (4, 0)] {
            assert_eq!(
                read(0, operations, bytes),
                (Deferred, InventoryWork::default())
            );
        }
        let (progress, work) = read(2, 4, fixed - 1);
        assert_eq!(progress, Deferred);
        assert_eq!(work.record_operations, 2 + u64::from(packed));
        assert_eq!(work.logical_bytes, fixed - 11);
        let (progress, work) = read(2, 4, fixed);
        assert_eq!(progress, Missing);
        assert_eq!(work.record_operations, 3 + u64::from(packed));
        assert_eq!(work.logical_bytes, fixed);
        assert_eq!(read(1, 4, fixed).0, Point(Vec::new()));

        let (progress, work) = read(0, 4, fixed + LARGE as u64 - 1);
        assert_eq!(progress, Deferred);
        assert_eq!(work.logical_bytes, fixed);
        let (progress, work) = read(0, 4, fixed + LARGE as u64);
        assert!(matches!(progress, Point(value) if value.len() == LARGE));
        assert_eq!(work.logical_bytes, fixed + LARGE as u64);

        // Format 16 uses the same physical routing in the new reader, but its
        // admission check is for the absence of the future RegExp journal.
        let key = PointKey {
            space: Space::Heap,
            key: vec![3, 0],
        };
        let exact = InventoryBudget {
            record_operations: 4,
            logical_bytes: 32 + 5 + 41 + 9 + 2 + LARGE as u64,
        };
        let current = store.read_committed_point(&head, &key, exact);
        assert!(matches!(current.progress, Ok(Point(value)) if value.len() == LARGE));
        assert_eq!(current.work.logical_bytes, exact.logical_bytes);
        assert_eq!(current.work.record_operations, exact.record_operations);
        assert_eq!(current.work.fullscan_steps, 0);
        assert_eq!(current.work.sorts, 0);
        assert_eq!(current.work.autoindex_rows, 0);
    }
}

#[test]
fn native_inventory_zero_and_empty_across_supported_layouts() {
    for (schema, packed, split) in [
        (
            Some(include_str!("support/sqlite-shared.sql")),
            false,
            false,
        ),
        (
            Some(include_str!("support/sqlite-split-map.sql")),
            false,
            true,
        ),
        (
            Some(include_str!("support/sqlite-split-map-set.sql")),
            false,
            true,
        ),
        (None, true, true),
    ] {
        let fixture = Fixture::new();
        drop(fixture.create(schema));
        let store = SqliteStore::open(fixture.path()).unwrap();
        let head = store.snapshot().unwrap().unwrap();
        for budget in [
            InventoryBudget {
                record_operations: 0,
                logical_bytes: 1000,
            },
            InventoryBudget {
                record_operations: 4,
                logical_bytes: 0,
            },
            InventoryBudget {
                record_operations: 4,
                logical_bytes: 31,
            },
        ] {
            let reply = step(&store, &head, None, budget);
            assert!(matches!(reply.progress, Ok(InventoryProgress::Deferred)));
            assert_eq!(reply.work, InventoryWork::default());
        }

        let mut cursor = None;
        let ranges = 5 + usize::from(split);
        for range in 0..ranges {
            let reply = step(&store, &head, cursor.as_ref(), FULL);
            assert_eq!(reply.work.record_operations, 3 + u64::from(packed));
            // Four head lengths, "16", "r1", "0", optional pack bit, namespace,
            // and two seek lengths.
            assert_eq!(reply.work.logical_bytes, 54 + u64::from(packed));
            if range + 1 == ranges {
                assert!(matches!(reply.progress, Ok(InventoryProgress::Exhausted)));
            } else {
                let InventoryProgress::RangeBoundary(next) = reply.progress.unwrap() else {
                    panic!("expected range boundary");
                };
                assert!(next.key().is_none());
                cursor = Some(next);
            }
        }
        assert_eq!(store.snapshot().unwrap().unwrap(), head);
    }
}

#[test]
fn native_inventory_resumes_exclusively_and_does_not_copy_oversized_bytes() {
    let fixture = Fixture::new();
    let connection = fixture.create(None);
    connection
        .execute_batch(&format!(
            "INSERT INTO pigiron_record VALUES(0, x'', x'aa');
         INSERT INTO pigiron_record VALUES(0, x'00', zeroblob({LARGE}));
         INSERT INTO pigiron_record VALUES(0, CAST(x'01' || zeroblob({LARGE}) AS BLOB), x'');
         INSERT INTO pigiron_record VALUES(4, x'', x'cc');
         INSERT INTO pigiron_collection VALUES(1, x'0300', x'bb');
         INSERT INTO pigiron_outbox VALUES('r1', 0, 1, x'ff');"
        ))
        .unwrap();
    let store = SqliteStore::open(fixture.path()).unwrap();
    let head = store.snapshot().unwrap().unwrap();
    let (first, value) = point(step(&store, &head, None, FULL));
    assert!(first.key().unwrap().key.is_empty());
    assert_eq!(value, [0xaa]);

    let short_operations = step(
        &store,
        &head,
        Some(&first),
        InventoryBudget {
            record_operations: 3,
            logical_bytes: u64::MAX,
        },
    );
    assert_eq!(short_operations.work.record_operations, 3);
    assert_eq!(short_operations.work.logical_bytes, 38);
    assert!(matches!(
        short_operations.progress,
        Ok(InventoryProgress::Deferred)
    ));

    let first_large_quantum = 55 + 1 + 1 + LARGE as u64;
    for _ in 0..2 {
        let reply = step(
            &store,
            &head,
            Some(&first),
            InventoryBudget {
                record_operations: 4,
                logical_bytes: first_large_quantum - 1,
            },
        );
        assert_eq!(reply.work.record_operations, 4);
        assert_eq!(reply.work.logical_bytes, 55);
        assert!(matches!(reply.progress, Ok(InventoryProgress::Deferred)));
    }
    drop(store);
    let reopened = SqliteStore::open(fixture.path()).unwrap();
    let reply = step(
        &reopened,
        &head,
        Some(&first),
        InventoryBudget {
            record_operations: 4,
            logical_bytes: first_large_quantum,
        },
    );
    assert_eq!(reply.work.logical_bytes, first_large_quantum);
    let (second, value) = point(reply);
    assert_eq!(second.key().unwrap().key, [0]);
    assert_eq!(value.len(), LARGE);

    let reply = step(
        &reopened,
        &head,
        Some(&second),
        InventoryBudget {
            record_operations: 4,
            logical_bytes: 1000,
        },
    );
    assert_eq!(reply.work.logical_bytes, 56);
    assert!(matches!(reply.progress, Ok(InventoryProgress::Deferred)));
    let (third, value) = point(step(&reopened, &head, Some(&second), FULL));
    assert_eq!(third.key().unwrap().key.len(), LARGE + 1);
    assert!(value.is_empty());

    let reply = step(
        &reopened,
        &head,
        Some(&third),
        InventoryBudget {
            record_operations: 4,
            logical_bytes: 1000,
        },
    );
    // The large lower bound itself needs a grant before issuing the next seek.
    assert_eq!(reply.work.logical_bytes, 38);
    assert!(matches!(reply.progress, Ok(InventoryProgress::Deferred)));

    let mut cursor = third;
    for _ in 0..4 {
        let reply = step(&reopened, &head, Some(&cursor), FULL);
        let InventoryProgress::RangeBoundary(boundary) = reply.progress.unwrap() else {
            panic!("expected namespace boundary");
        };
        cursor = boundary;
    }
    let (fourth, value) = point(step(&reopened, &head, Some(&cursor), FULL));
    assert_eq!(value, [0xcc]);
    let reply = step(&reopened, &head, Some(&fourth), FULL);
    let InventoryProgress::RangeBoundary(boundary) = reply.progress.unwrap() else {
        panic!("expected table boundary");
    };
    let (fifth, value) = point(step(&reopened, &head, Some(&boundary), FULL));
    assert_eq!(fifth.key().unwrap().key, [3, 0]);
    assert_eq!(value, [0xbb]);
    assert!(matches!(
        step(&reopened, &head, Some(&fifth), FULL).progress,
        Ok(InventoryProgress::Exhausted)
    ));
    assert_eq!(
        reopened.batch(&head, "r1").unwrap().unwrap()[0].payload,
        [0xff]
    );
    assert_eq!(reopened.snapshot().unwrap().unwrap(), head);
}

#[test]
fn native_inventory_bounds_head_bytes_and_rejects_stale_or_nonplain_state() {
    let fixture = Fixture::new();
    let connection = fixture.create(None);
    connection
        .execute("UPDATE pigiron_meta SET consumer = zeroblob(?1)", [LARGE])
        .unwrap();
    connection
        .execute_batch("INSERT INTO pigiron_record VALUES(0, x'', x'')")
        .unwrap();
    let store = SqliteStore::open(fixture.path()).unwrap();
    let head = store.snapshot().unwrap().unwrap();
    let reply = step(
        &store,
        &head,
        None,
        InventoryBudget {
            record_operations: 4,
            logical_bytes: 1000,
        },
    );
    assert_eq!(reply.work.record_operations, 1);
    assert_eq!(reply.work.logical_bytes, 32);
    assert!(matches!(reply.progress, Ok(InventoryProgress::Deferred)));

    let (cursor, _) = point(step(&store, &head, None, FULL));
    let mut writer = store.begin(Some(&head.revision)).unwrap();
    writer
        .stage_group(&[Change::Put(
            PointKey {
                space: Space::Root,
                key: Vec::new(),
            },
            vec![0xdd],
        )])
        .unwrap();
    let (same, value) = point(step(&store, &head, None, FULL));
    assert_eq!(same.key(), cursor.key());
    assert!(value.is_empty());
    assert_eq!(
        store
            .inventory_read_point(&head, same.key().unwrap(), FULL)
            .progress
            .unwrap(),
        InventoryPointProgress::Point(Vec::new())
    );
    assert!(matches!(
        writer.commit(
            NextHead {
                revision: "r2".into(),
                format_version: head.format_version.clone(),
                consumer: head.consumer.clone(),
            },
            &[],
        ),
        Publication::Committed(_)
    ));
    let current = store.snapshot().unwrap().unwrap();
    let (_, value) = point(step(&store, &current, None, FULL));
    assert_eq!(value, [0xdd]);
    let read = store.inventory_read_point(&head, same.key().unwrap(), FULL);
    assert_eq!(read.work.record_operations, 2);
    assert!(matches!(read.progress, Err(error) if error.kind == StoreErrorKind::Stale));
    assert_eq!(
        store
            .inventory_read_point(&current, same.key().unwrap(), FULL)
            .progress
            .unwrap(),
        InventoryPointProgress::Point(vec![0xdd])
    );
    let wrong_head = Head {
        consumer: Vec::new(),
        ..current.clone()
    };
    for (expected, resume) in [
        (&head, None),
        (&wrong_head, None),
        (&current, Some(&cursor)),
    ] {
        let reply = step(&store, expected, resume, FULL);
        assert_eq!(reply.work.record_operations, 2);
        assert!(matches!(reply.progress, Err(error) if error.kind == StoreErrorKind::Stale));
    }

    connection.execute(
        "INSERT INTO pigiron_set_mask_pack VALUES(1, CAST(x'1a' || zeroblob(25) AS BLOB), zeroblob(36))",
        [],
    ).unwrap();
    let reply = step(&store, &current, None, FULL);
    assert_eq!(reply.work.record_operations, 3);
    assert!(
        matches!(reply.progress, Err(error) if error.kind == StoreErrorKind::UnsupportedFormat)
    );
    let read = store.inventory_read_point(&current, same.key().unwrap(), FULL);
    assert_eq!(read.work.record_operations, 3);
    assert!(matches!(read.progress, Err(error) if error.kind == StoreErrorKind::UnsupportedFormat));
    connection
        .execute_batch(
            "DELETE FROM pigiron_set_mask_pack;
        UPDATE pigiron_meta SET revision = 'r3', version = '15'",
        )
        .unwrap();
    let other = store.snapshot().unwrap().unwrap();
    let reply = step(&store, &other, None, FULL);
    assert_eq!(reply.work.record_operations, 2);
    assert!(
        matches!(reply.progress, Err(error) if error.kind == StoreErrorKind::UnsupportedFormat)
    );
    let read = store.inventory_read_point(&other, same.key().unwrap(), FULL);
    assert_eq!(read.work.record_operations, 2);
    assert!(matches!(read.progress, Err(error) if error.kind == StoreErrorKind::UnsupportedFormat));
    assert_eq!(store.snapshot().unwrap().unwrap(), other);
}

#[test]
fn native_inventory_declines_a_committed_consumer_checkpoint() {
    let fixture = Fixture::new();
    let store = SqliteStore::open(fixture.path()).unwrap();
    let mut group = store.begin(None).unwrap();
    let lineage = Lineage::new([0x18; 32]);
    initialize_consumer(&mut group, lineage).unwrap();
    create_exponentiation_compartment(&mut group, 1, &[]).unwrap();
    assert!(matches!(
        group.commit(
            NextHead {
                revision: "consumer".into(),
                format_version: CONSUMER_MESSAGE_DELIVERY_FORMAT.into(),
                consumer: vec![7],
            },
            &[],
        ),
        Publication::Committed(_)
    ));
    let head = store.snapshot().unwrap().unwrap();
    let reply = step(&store, &head, None, FULL);
    assert_eq!(reply.work.record_operations, 2);
    assert!(
        matches!(reply.progress, Err(error) if error.kind == StoreErrorKind::UnsupportedFormat)
    );
    open_consumer(&store, &head, lineage)
        .unwrap()
        .discard()
        .unwrap();
    assert_eq!(store.snapshot().unwrap().unwrap(), head);
}

#[test]
#[ignore = "fresh process entry point"]
fn inventory_child() {
    let Some(path) = std::env::var_os("PIGIRON_INVENTORY_CHILD") else {
        return;
    };
    let store = SqliteStore::open(path).unwrap();
    let head = store.snapshot().unwrap().unwrap();
    let (first, value) = point(step(&store, &head, None, FULL));
    assert_eq!(first.key().unwrap().key, [1]);
    assert_eq!(value, [0x11]);
    let (next, value) = point(step(&store, &head, Some(&first), FULL));
    assert_eq!(next.key().unwrap().key, [2]);
    assert_eq!(value, [0x22]);
}

#[test]
fn native_inventory_restarts_after_process_loses_cursor() {
    let fixture = Fixture::new();
    let connection = fixture.create(Some(include_str!("support/sqlite-shared.sql")));
    for (key, value) in [(1_u8, 0x11_u8), (2, 0x22)] {
        connection
            .execute(
                "INSERT INTO pigiron_record VALUES(0, ?1, ?2)",
                params![[key], [value]],
            )
            .unwrap();
    }
    drop(connection);
    let store = SqliteStore::open(fixture.path()).unwrap();
    let head = store.snapshot().unwrap().unwrap();
    let (cursor, _) = point(step(&store, &head, None, FULL));
    assert_eq!(cursor.key().unwrap().key, [1]);
    drop(cursor);
    drop(store);
    let child = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "inventory_child", "--ignored"])
        .env("PIGIRON_INVENTORY_CHILD", fixture.path())
        .output()
        .unwrap();
    assert!(
        child.status.success(),
        "{}",
        String::from_utf8_lossy(&child.stdout)
    );
}

#[cfg(feature = "conformance-cli")]
#[test]
fn locator_fixture_observes_only_the_committed_revision() {
    let fixture = Fixture::new();
    let path = fixture.path();
    let mut writer = Connection::open(&path).unwrap();
    writer
        .execute_batch(&inventory_fixture::schema(true))
        .unwrap();
    writer
        .execute_batch(
            "PRAGMA journal_mode=WAL;
             UPDATE pigiron_meta SET version='16', revision='r1';
             INSERT INTO pigiron_record (space, key, value)
             VALUES (0, x'01', x'11'), (0, x'03', x'33');",
        )
        .unwrap();
    let reader = SqliteStore::open_inventory_locator_fixture(&path).unwrap();
    let head = reader.snapshot().unwrap().unwrap();
    let (first, value) = point(reader.inventory_next(&head, None, FULL));
    assert_eq!(value, [0x11]);
    assert_eq!(first.key().unwrap().key, [1]);
    let amend = "DELETE FROM pigiron_record WHERE space=0 AND key=x'03';
                 INSERT INTO pigiron_record (space, key, value) VALUES (0, x'02', x'22');
                 UPDATE pigiron_meta SET revision='r2';";
    let tx = writer.transaction().unwrap();
    tx.execute_batch(amend).unwrap();
    let (third, value) = point(reader.inventory_next(&head, Some(&first), FULL));
    assert_eq!(third.key().unwrap().key, [3]);
    assert_eq!(value, [0x33]);
    tx.rollback().unwrap();
    drop(reader);

    let reopened = SqliteStore::open_inventory_locator_fixture(&path).unwrap();
    let (third_again, value) = point(reopened.inventory_next(&head, Some(&first), FULL));
    assert_eq!(third_again.key(), third.key());
    assert_eq!(value, [0x33]);
    let tx = writer.transaction().unwrap();
    tx.execute_batch(amend).unwrap();
    tx.commit().unwrap();
    let current = reopened.snapshot().unwrap().unwrap();
    for stale in [&head, &current] {
        let result = reopened.inventory_next(stale, Some(&first), FULL);
        assert!(matches!(result.progress, Err(err) if err.kind == StoreErrorKind::Stale));
        assert_eq!(result.work.record_operations, 2);
    }
    let (first_new, _) = point(reopened.inventory_next(&current, None, FULL));
    let (second, value) = point(reopened.inventory_next(&current, Some(&first_new), FULL));
    assert_eq!(second.key().unwrap().key, [2]);
    assert_eq!(value, [0x22]);
    let end = reopened.inventory_next(&current, Some(&second), FULL);
    assert!(matches!(
        end.progress,
        Ok(InventoryProgress::RangeBoundary(_))
    ));
    // The empty locator seek performs no rowid fetch.
    assert_eq!(end.work.record_operations, 3);
}

#[cfg(feature = "conformance-cli")]
#[test]
fn locator_experiment_requires_the_existing_private_layout_and_plain_tuple() {
    let fixture = Fixture::new();
    let path = fixture.path();
    assert!(SqliteStore::open_inventory_locator_fixture(&path).is_err());
    assert!(!path.exists());
    let connection = Connection::open(&path).unwrap();
    connection
        .execute_batch(&inventory_fixture::schema(true))
        .unwrap();
    assert!(SqliteStore::open_inventory_locator_fixture(&path).is_err());
    connection
        .execute_batch("UPDATE pigiron_meta SET version='15', revision='r1'")
        .unwrap();
    assert!(SqliteStore::open_inventory_locator_fixture(&path).is_err());
    connection
        .execute_batch("UPDATE pigiron_meta SET version='16'")
        .unwrap();
    assert!(SqliteStore::open_inventory_locator_fixture(&path).is_ok());
    assert!(SqliteStore::open(&path).is_err());

    let historical = Fixture::new();
    drop(historical.create(Some(include_str!("support/sqlite-shared.sql"))));
    assert!(SqliteStore::open_inventory_locator_fixture(historical.path()).is_err());
    assert!(SqliteStore::open(historical.path()).is_ok());
}

#[cfg(feature = "conformance-cli")]
mod storage_order {
    use super::*;
    use pigiron::sqlite::{RowidInventoryProgress, SqliteInventoryLocatorFixture};

    fn create(fixture: &Fixture) -> (Connection, SqliteInventoryLocatorFixture) {
        let path = fixture.path();
        let writer = Connection::open(&path).unwrap();
        writer
            .execute_batch(&inventory_fixture::schema(true))
            .unwrap();
        writer
            .execute_batch(
                "PRAGMA journal_mode=WAL;
                 UPDATE pigiron_meta SET version='16', revision='r1', consumer=x'aabb';",
            )
            .unwrap();
        let reader = SqliteStore::open_inventory_locator_fixture(path).unwrap();
        (writer, reader)
    }

    #[test]
    fn signed_rowid_traversal_matches_key_order_inventory() {
        let fixture = Fixture::new();
        let (writer, reader) = create(&fixture);
        let large = vec![0x84; 512];
        let rows = [
            (i64::MIN, Space::Root, &b""[..], &b""[..]),
            (-1, Space::Heap, &b"same"[..], large.as_slice()),
            (0, Space::Root, &b"same"[..], &b"root"[..]),
            (7, Space::Code, &b"z"[..], &b"code"[..]),
            (i64::MAX, Space::Heap, &b""[..], &b"last"[..]),
        ];
        for index in [3, 4, 1, 0, 2] {
            let (rowid, space, key, value) = rows[index];
            writer
                .execute(
                    "INSERT INTO pigiron_record(rowid, space, key, value) VALUES(?1, ?2, ?3, ?4)",
                    params![rowid, space as u8, key, value],
                )
                .unwrap();
        }
        let head = reader.snapshot().unwrap().unwrap();
        let mut cursor = None;
        let mut actual = Vec::new();
        for (rowid, space, bytes, content) in rows {
            let RowidInventoryProgress::Point {
                cursor: next,
                key,
                value,
            } = reader
                .inventory_next_by_rowid(&head, cursor.as_ref(), FULL)
                .progress
                .unwrap()
            else {
                panic!("expected the next point in signed rowid order");
            };
            assert_eq!(key.space, space);
            assert_eq!(key.key, bytes);
            assert_eq!(value, content);
            actual.push((key, value));
            cursor = Some(next);
            if rowid == i64::MIN {
                writer.execute_batch("VACUUM").unwrap();
                assert_eq!(reader.snapshot().unwrap().unwrap(), head);
            }
        }
        for _ in 0..2 {
            let end = reader.inventory_next_by_rowid(&head, cursor.as_ref(), FULL);
            assert!(matches!(
                end.progress,
                Ok(RowidInventoryProgress::Exhausted)
            ));
        }

        let mut by_key = Vec::new();
        let mut cursor = None;
        // The five points and the five namespace endings exhaust this shared layout.
        for _ in 0..10 {
            match reader
                .inventory_next(&head, cursor.as_ref(), FULL)
                .progress
                .unwrap()
            {
                InventoryProgress::Point {
                    cursor: next,
                    value,
                } => {
                    by_key.push((next.key().unwrap().clone(), value));
                    cursor = Some(next);
                }
                InventoryProgress::RangeBoundary(next) => cursor = Some(next),
                InventoryProgress::Exhausted => {
                    actual.sort();
                    assert_eq!(actual, by_key);
                    assert_eq!(reader.snapshot().unwrap().unwrap(), head);
                    return;
                }
                InventoryProgress::Deferred => panic!("unexpected key-order deferral"),
            }
        }
        panic!("key-order inventory did not exhaust");
    }

    #[test]
    fn storage_order_cursor_reuses_committed_revision_after_short_grants_and_rollback() {
        let fixture = Fixture::new();
        let (mut writer, reader) = create(&fixture);
        writer
            .execute_batch(
                "INSERT INTO pigiron_record(rowid, space, key, value)
                 VALUES (-1, 0, x'01', x'fa'), (5, 1, x'02', zeroblob(512));",
            )
            .unwrap();
        let head = reader.snapshot().unwrap().unwrap();
        let RowidInventoryProgress::Point { cursor, key, value } = reader
            .inventory_next_by_rowid(&head, None, FULL)
            .progress
            .unwrap()
        else {
            panic!("expected first point");
        };
        assert_eq!(key.key, [1]);
        assert_eq!(value, [0xfa]);

        for budget in [
            InventoryBudget {
                record_operations: 0,
                logical_bytes: 256,
            },
            InventoryBudget {
                record_operations: 4,
                logical_bytes: 0,
            },
        ] {
            let reply = reader.inventory_next_by_rowid(&head, Some(&cursor), budget);
            assert!(matches!(
                reply.progress,
                Ok(RowidInventoryProgress::Deferred)
            ));
            assert_eq!(reply.work, InventoryWork::default());
        }
        let short = InventoryBudget {
            record_operations: 4,
            logical_bytes: 256,
        };
        for _ in 0..2 {
            let reply = reader.inventory_next_by_rowid(&head, Some(&cursor), short);
            assert!(matches!(
                reply.progress,
                Ok(RowidInventoryProgress::Deferred)
            ));
            assert!(reply.work.record_operations <= short.record_operations);
            assert!(reply.work.logical_bytes <= short.logical_bytes);
        }
        let other_fixture = Fixture::new();
        let (_other_writer, other_reader) = create(&other_fixture);
        assert_eq!(other_reader.snapshot().unwrap().unwrap(), head);
        let foreign = other_reader.inventory_next_by_rowid(&head, Some(&cursor), FULL);
        assert!(matches!(foreign.progress, Err(err) if err.kind == StoreErrorKind::Stale));

        let clear = "DELETE FROM pigiron_record;
                     UPDATE pigiron_meta SET revision='r2';";
        let tx = writer.transaction().unwrap();
        tx.execute_batch(clear).unwrap();
        let during_write = reader.inventory_next_by_rowid(&head, Some(&cursor), FULL);
        assert!(matches!(
            during_write.progress,
            Ok(RowidInventoryProgress::Point { key, value, .. })
                if key.key == [2] && value == vec![0; 512]
        ));
        tx.rollback().unwrap();
        drop(reader);
        let reader = SqliteStore::open_inventory_locator_fixture(fixture.path()).unwrap();

        let wrong_consumer = Head {
            consumer: vec![0xaa, 0xbc],
            ..head.clone()
        };
        for resume in [None, Some(&cursor)] {
            let reply = reader.inventory_next_by_rowid(&wrong_consumer, resume, FULL);
            assert!(matches!(reply.progress, Err(err) if err.kind == StoreErrorKind::Stale));
        }
        let after_rollback = reader.inventory_next_by_rowid(&head, Some(&cursor), FULL);
        assert!(matches!(
            after_rollback.progress,
            Ok(RowidInventoryProgress::Point { key, value, .. })
                if key.key == [2] && value == vec![0; 512]
        ));

        let tx = writer.transaction().unwrap();
        tx.execute_batch(clear).unwrap();
        tx.commit().unwrap();
        let empty = reader.snapshot().unwrap().unwrap();
        assert_eq!(empty.revision, "r2");
        for stale in [&head, &empty] {
            let reply = reader.inventory_next_by_rowid(stale, Some(&cursor), FULL);
            assert!(matches!(reply.progress, Err(err) if err.kind == StoreErrorKind::Stale));
        }
        assert!(matches!(
            reader.inventory_next_by_rowid(&empty, None, FULL).progress,
            Ok(RowidInventoryProgress::Exhausted)
        ));
    }
}
