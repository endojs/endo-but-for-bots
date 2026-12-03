#![forbid(unsafe_code)]
#![cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]

use std::{
    fs,
    path::PathBuf,
    process::Command,
    sync::atomic::{AtomicUsize, Ordering},
};

use pigiron::sqlite::{
    Change, Head, InventoryBudget, InventoryCursor, InventoryProgress, InventoryStep,
    InventoryWork, NextHead, PointKey, Publication, Space, SqliteStore, StoreErrorKind,
};
use pigiron::{
    store::CONSUMER_MESSAGE_DELIVERY_FORMAT,
    vm::{create_exponentiation_compartment, initialize_consumer, open_consumer, Lineage},
};
use rusqlite::{params, Connection};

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
