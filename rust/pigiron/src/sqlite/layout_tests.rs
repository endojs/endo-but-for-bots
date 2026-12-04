//! Physical layout admission and point routing independent of guest codecs.

use std::fs;
use std::sync::atomic::{AtomicUsize, Ordering};

use super::*;

pub(super) struct Fixture(PathBuf);

impl Fixture {
    pub(super) fn new() -> Self {
        static SERIAL: AtomicUsize = AtomicUsize::new(0);
        loop {
            let path = std::env::temp_dir().join(format!(
                "pigiron-sqlite-layout-{}-{}",
                std::process::id(),
                SERIAL.fetch_add(1, Ordering::Relaxed)
            ));
            match fs::create_dir(&path) {
                Ok(()) => return Self(path),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => panic!("create fixture: {error}"),
            }
        }
    }

    pub(super) fn database(&self) -> PathBuf {
        self.0.join("source.sqlite")
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn point(space: Space, prefix: u8) -> PointKey {
    PointKey {
        space,
        key: vec![prefix],
    }
}

fn next(format: &str) -> NextHead {
    NextHead {
        revision: "first".into(),
        format_version: format.into(),
        consumer: vec![],
    }
}

#[test]
fn weak_layout_is_explicit_and_cannot_publish_core() {
    let historical = Fixture::new();
    let store = SqliteStore::open(historical.database()).unwrap();
    assert_eq!(physical_version(&store.reader).unwrap(), PACKED_SET_LAYOUT);
    let mut group = store.begin(None).unwrap();
    assert_eq!(
        group.enable_weak_collections_format().unwrap_err().kind,
        StoreErrorKind::UnsupportedFormat
    );
    let opaque = point(Space::Heap, 0x1c);
    group
        .stage_group(&[Change::Put(opaque.clone(), vec![7])])
        .unwrap();
    assert!(matches!(
        group.commit(next(FORMAT), &[]),
        Publication::Committed(_)
    ));
    let ordinary = store.snapshot().unwrap().unwrap();
    assert_eq!(
        store.read(&ordinary, &[opaque]).unwrap(),
        vec![Some(vec![7])]
    );
    assert!(matches!(
        SqliteStore::open_weak_collections(historical.database()),
        Err(StoreError {
            kind: StoreErrorKind::UnsupportedFormat,
            ..
        })
    ));

    let candidate = Fixture::new();
    let store = SqliteStore::open_weak_collections(candidate.database()).unwrap();
    assert_eq!(
        physical_version(&store.reader).unwrap(),
        WEAK_COLLECTIONS_LAYOUT
    );
    let mut group = store.begin(None).unwrap();
    assert_eq!(
        group.enable_numeric_globals_format().unwrap_err().kind,
        StoreErrorKind::UnsupportedFormat
    );
    assert!(!group.supports_consumer_message_delivery());
    assert_eq!(
        group.begin_delivery().unwrap_err().kind,
        StoreErrorKind::UnsupportedFormat
    );
    assert_eq!(
        group
            .stage_group(&[Change::Put(point(Space::Heap, 0x1c), vec![1])])
            .unwrap_err()
            .kind,
        StoreErrorKind::UnsupportedFormat
    );
    assert!(matches!(
        group.commit(next(FORMAT), &[]),
        Publication::Failed(StoreError {
            kind: StoreErrorKind::UnsupportedFormat,
            ..
        })
    ));
    assert_eq!(store.snapshot().unwrap(), None);

    let store = SqliteStore::open(candidate.database()).unwrap();
    let mut group = store.begin(None).unwrap();
    group.enable_weak_collections_format().unwrap();
    assert!(matches!(
        group.commit(next(WEAK_COLLECTIONS_FORMAT), &[]),
        Publication::Committed(_)
    ));
    let store = SqliteStore::open_weak_collections(candidate.database()).unwrap();
    assert_eq!(
        store.snapshot().unwrap().unwrap().format_version,
        WEAK_COLLECTIONS_FORMAT
    );
}

#[test]
fn weak_layout_routes_prefixes_and_keeps_savepoint_and_backup_semantics() {
    let fixture = Fixture::new();
    let store = SqliteStore::open_weak_collections(fixture.database()).unwrap();
    // These keys deliberately omit suffix framing to exercise physical routing
    // separately from profile publication validation.
    let mut mask = vec![0x1a];
    mask.extend(1u64.to_be_bytes());
    mask.extend([0; 17]); // Generation, depth and prefix.
    let keys = [
        point(Space::Heap, 0x1c),
        point(Space::Heap, 0x1d),
        point(Space::Heap, 0x1e),
        point(Space::Root, 0x1c),
        PointKey {
            space: Space::Heap,
            key: mask,
        },
    ];
    let values = [vec![1], vec![2; 8192], vec![3], vec![4], vec![0, 1]];
    let edits: Vec<_> = keys
        .iter()
        .cloned()
        .zip(values.iter().cloned())
        .map(|(key, value)| Change::Put(key, value))
        .collect();
    let mut group = store.begin(None).unwrap();
    group.enable_weak_collections_format().unwrap();
    group
        .apply_masks(|connection, cache| {
            SqliteGroup::stage_records(&store, connection, &edits, cache)
        })
        .unwrap();
    for (key, value) in keys.iter().zip(&values) {
        assert_eq!(
            group.read_bounded(key, value.len()).unwrap().as_ref(),
            Some(value)
        );
    }

    group.begin_delivery().unwrap();
    group
        .stage(
            &[
                Change::Delete(keys[0].clone()),
                Change::Delete(keys[1].clone()),
            ],
            &[],
        )
        .unwrap();
    assert_eq!(group.read(&keys[..2]).unwrap(), vec![None, None]);
    group.discard_delivery().unwrap();
    assert!(matches!(
        group.commit(next(WEAK_COLLECTIONS_FORMAT), &[]),
        Publication::Committed(_)
    ));

    for (table, count) in [
        ("pigiron_record", 1),
        ("pigiron_weak_membership", 2),
        ("pigiron_weak_value", 1),
        ("pigiron_set_mask_pack", 1),
        ("pigiron_collection", 0),
    ] {
        assert_eq!(
            store
                .reader
                .query_row(&format!("SELECT count(*) FROM {table}"), [], |row| row
                    .get::<_, i64>(0))
                .unwrap(),
            count
        );
    }
    let mut group = store.begin(Some("first")).unwrap();
    assert_eq!(
        group
            .read_bounded(&keys[1], values[1].len() - 1)
            .unwrap_err()
            .kind,
        StoreErrorKind::Corrupt
    );
    drop(group);

    let backup = fixture.0.join("backup.sqlite");
    store.backup(&backup).unwrap();
    let restored = SqliteStore::open(backup).unwrap();
    let head = restored.snapshot().unwrap().unwrap();
    assert_eq!(
        restored.read(&head, &keys).unwrap(),
        values.iter().cloned().map(Some).collect::<Vec<_>>()
    );
    let budget = InventoryBudget {
        record_operations: 100,
        logical_bytes: 65536,
    };
    assert!(matches!(
        restored.inventory_read_point(&head, &keys[1], budget).progress,
        Ok(InventoryPointProgress::Point(value)) if value == values[1]
    ));
    let projected = projection::verify_point(&restored, &head, &keys[1], budget);
    assert_eq!(
        projected.progress.unwrap_err().kind,
        StoreErrorKind::UnsupportedFormat
    );
    assert_eq!(projected.work, InventoryWork::default());
    #[cfg(feature = "checkpoint-transfer")]
    assert_eq!(
        restored.export_transfer("unused").unwrap_err().kind,
        StoreErrorKind::UnsupportedFormat
    );
    assert!(matches!(
        restored
            .logical_inventory_next(&head, InventorySourceId([0; 32]), None, budget)
            .progress,
        Err(StoreError {
            kind: StoreErrorKind::UnsupportedFormat,
            ..
        })
    ));
}

#[test]
fn weak_layout_rejects_mixed_discriminators_and_nonempty_provisioning() {
    let fixture = Fixture::new();
    let path = fixture.database();
    let store = SqliteStore::open_weak_collections(&path).unwrap();
    store
        .reader
        .execute(
            "INSERT INTO pigiron_weak_value VALUES (1, X'1D', X'00')",
            [],
        )
        .unwrap();
    assert!(matches!(
        SqliteStore::open(&path),
        Err(StoreError {
            kind: StoreErrorKind::Corrupt,
            ..
        })
    ));
    store
        .reader
        .execute("DELETE FROM pigiron_weak_value", [])
        .unwrap();
    store
        .reader
        .pragma_update(None, "user_version", PACKED_SET_LAYOUT)
        .unwrap();
    assert!(matches!(
        SqliteStore::open(&path),
        Err(StoreError {
            kind: StoreErrorKind::Corrupt,
            ..
        })
    ));
    store
        .reader
        .pragma_update(None, "user_version", WEAK_COLLECTIONS_LAYOUT)
        .unwrap();
    store
        .reader
        .execute(
            "UPDATE pigiron_meta SET revision = 'first' WHERE id = 1",
            [],
        )
        .unwrap();
    assert!(matches!(
        SqliteStore::open(&path),
        Err(StoreError {
            kind: StoreErrorKind::UnsupportedFormat,
            ..
        })
    ));

    let fixture = Fixture::new();
    let store = SqliteStore::open(fixture.database()).unwrap();
    store
        .reader
        .execute(
            "UPDATE pigiron_meta SET revision = 'first', version = ?1 WHERE id = 1",
            [WEAK_COLLECTIONS_FORMAT],
        )
        .unwrap();
    assert!(matches!(
        SqliteStore::open(fixture.database()),
        Err(StoreError {
            kind: StoreErrorKind::UnsupportedFormat,
            ..
        })
    ));
}
