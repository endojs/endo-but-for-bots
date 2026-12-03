#![forbid(unsafe_code)]
#![cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]

use std::{fs, path::Path, process::Command};

use pigiron::sqlite::{
    Head, InventoryBookmarkProgress, InventoryBookmarkStep, InventoryBudget, InventoryCursor,
    InventoryProgress, InventorySourceId, PointKey, Space, SqliteStore, StoreErrorKind,
};
use rusqlite::{params, Connection};

#[allow(dead_code)]
#[path = "support/cold.rs"]
mod cold;

const SOURCE: InventorySourceId = InventorySourceId([0x83; 32]);
const OTHER: InventorySourceId = InventorySourceId([0x98; 32]);
const FULL: InventoryBudget = InventoryBudget {
    record_operations: 4,
    logical_bytes: 1_048_576,
};

const SCHEMAS: [Option<&str>; 4] = [
    Some(include_str!("support/sqlite-shared.sql")),
    Some(include_str!("support/sqlite-split-map.sql")),
    Some(include_str!("support/sqlite-split-map-set.sql")),
    None,
];

fn seed(path: &Path, layout: usize) {
    if let Some(ddl) = SCHEMAS[layout] {
        Connection::open(path).unwrap().execute_batch(ddl).unwrap();
    }
    drop(SqliteStore::open(path).unwrap());
    let db = Connection::open(path).unwrap();
    db.execute_batch(
        "UPDATE pigiron_meta SET version = '16', revision = 'original', frontier = '3', consumer = x'12ff';
         INSERT INTO pigiron_record VALUES(0, x'', x'00'), (0, x'01', x'01');",
    ).unwrap();
    let table = if layout == 0 {
        "pigiron_record"
    } else {
        "pigiron_collection"
    };
    let mut key = vec![0xf6u8; 128 * 1024];
    key[0] = 3;
    db.execute(
        &format!("INSERT INTO {table} VALUES (1, ?1, x'73')"),
        params![key],
    )
    .unwrap();
}

#[derive(Debug, Eq, PartialEq)]
enum Seen {
    Point(PointKey, Vec<u8>),
    Boundary,
}

fn ready<T>(step: InventoryBookmarkStep<T>) -> T {
    assert!(step.work.record_operations <= 3);
    assert!(step.work.logical_bytes <= FULL.logical_bytes);
    assert_eq!(step.work.fullscan_steps, 0);
    assert_eq!(step.work.sorts, 0);
    match step.progress.unwrap() {
        InventoryBookmarkProgress::Ready(value) => value,
        InventoryBookmarkProgress::Deferred => panic!("unexpected bookmark deferral"),
    }
}

fn scan(
    store: &SqliteStore,
    head: &Head,
    mut cursor: Option<InventoryCursor>,
) -> Vec<(Seen, Vec<u8>)> {
    let mut seen = Vec::new();
    loop {
        let (entry, next) = match store
            .inventory_next(head, cursor.as_ref(), FULL)
            .progress
            .unwrap()
        {
            InventoryProgress::Point { cursor, value } => {
                (Seen::Point(cursor.key().unwrap().clone(), value), cursor)
            }
            InventoryProgress::RangeBoundary(cursor) => (Seen::Boundary, cursor),
            InventoryProgress::Exhausted => break,
            InventoryProgress::Deferred => panic!("fixture inventory deferred"),
        };
        let bookmark = ready(store.inventory_bookmark(head, SOURCE, &next, FULL));
        seen.push((entry, bookmark));
        cursor = Some(next);
    }
    seen
}

#[test]
#[ignore = "fresh process entry for inventory bookmark tests"]
fn bookmark_child() {
    let database = std::env::var_os("PIGIRON_BOOKMARK_DATABASE").unwrap();
    let bookmarks = std::env::var_os("PIGIRON_BOOKMARK_DIRECTORY").unwrap();
    let bookmarks = Path::new(&bookmarks);
    let store = SqliteStore::open(database).unwrap();
    let head = store.snapshot().unwrap().unwrap();
    let full = scan(&store, &head, None);
    assert_eq!(fs::read_dir(bookmarks).unwrap().count(), full.len());
    for (index, (seen, expected)) in full.iter().enumerate() {
        let bytes = fs::read(bookmarks.join(index.to_string())).unwrap();
        assert_eq!(&bytes, expected);
        // Replaying the same position is read-only and returns the same suffix.
        for _ in 0..2 {
            let cursor = ready(store.restore_inventory_bookmark(&head, SOURCE, &bytes, FULL));
            assert_eq!(
                cursor.key(),
                match seen {
                    Seen::Point(key, _) => Some(key),
                    Seen::Boundary => None,
                }
            );
            assert_eq!(scan(&store, &head, Some(cursor)), full[index + 1..]);
        }
    }
}

#[test]
fn fresh_process_resumes_points_and_empty_ranges_in_every_layout() {
    for (layout, _) in SCHEMAS.into_iter().enumerate() {
        let fixture = cold::Fixture::new();
        let path = fixture.path();
        #[cfg(unix)]
        let path = if layout == 2 {
            use std::os::unix::ffi::OsStrExt;
            let candidate =
                path.with_file_name(std::ffi::OsStr::from_bytes(b"not-utf8-\xff.sqlite"));
            // Some filesystems require UTF-8 even though the host OS can
            // represent other path bytes.
            if fs::File::create(&candidate).is_ok() {
                candidate
            } else {
                path
            }
        } else {
            path
        };
        seed(&path, layout);
        let store = SqliteStore::open(&path).unwrap();
        let head = store.snapshot().unwrap().unwrap();
        let bookmarks = path.with_file_name("bookmarks");
        fs::create_dir(&bookmarks).unwrap();
        let full = scan(&store, &head, None);
        assert_eq!(full.len(), if layout == 0 { 7 } else { 8 });
        assert!(matches!(&full[0].0, Seen::Point(key, _) if key.key.is_empty()));
        assert_eq!(
            &full[0].1[..8],
            &[b'P', b'I', b'B', 1, layout as u8, 0, Space::Root as u8, 1]
        );
        let last = &full.last().unwrap().1;
        if layout != 0 {
            assert_eq!(&last[4..8], &[layout as u8, 1, Space::Heap as u8, 1]);
            assert_eq!(
                &full[full.len() - 2].1[4..8],
                &[layout as u8, 1, Space::Heap as u8, 0]
            );
        }
        for (index, (_, bytes)) in full.into_iter().enumerate() {
            fs::write(bookmarks.join(index.to_string()), bytes).unwrap();
        }
        drop(store);
        let child = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "bookmark_child", "--ignored"])
            .env("PIGIRON_BOOKMARK_DATABASE", path)
            .env("PIGIRON_BOOKMARK_DIRECTORY", bookmarks)
            .output()
            .unwrap();
        assert!(
            child.status.success(),
            "{}\n{}",
            String::from_utf8_lossy(&child.stdout),
            String::from_utf8_lossy(&child.stderr)
        );
    }
}

fn rejected<T>(step: InventoryBookmarkStep<T>, kind: StoreErrorKind) {
    let Err(error) = step.progress else {
        panic!("expected bookmark rejection for {kind:?}");
    };
    assert_eq!(error.kind, kind);
}

#[test]
fn bookmark_rejects_bad_bindings_stale_head_and_malformed_positions() {
    let fixture = cold::Fixture::new();
    let path = fixture.path();
    seed(&path, 0);
    let store = SqliteStore::open(&path).unwrap();
    let head = store.snapshot().unwrap().unwrap();
    let records = scan(&store, &head, None);
    let bytes = &records[0].1;
    rejected(
        store.restore_inventory_bookmark(&head, OTHER, bytes, FULL),
        StoreErrorKind::Stale,
    );
    for end in 0..bytes.len() {
        rejected(
            store.restore_inventory_bookmark(&head, SOURCE, &bytes[..end], FULL),
            StoreErrorKind::Corrupt,
        );
    }
    let mut bad = bytes.clone();
    bad.push(0);
    rejected(
        store.restore_inventory_bookmark(&head, SOURCE, &bad, FULL),
        StoreErrorKind::Corrupt,
    );
    bad = bytes.clone();
    bad[40..48].fill(255);
    rejected(
        store.restore_inventory_bookmark(&head, SOURCE, &bad, FULL),
        StoreErrorKind::Corrupt,
    );
    for (offset, tag) in [(3, 2), (4, 9), (5, 1), (6, 9), (7, 0)] {
        bad = bytes.clone();
        bad[offset] = tag;
        rejected(
            store.restore_inventory_bookmark(&head, SOURCE, &bad, FULL),
            StoreErrorKind::Corrupt,
        );
    }

    let mut wrong_layout = bytes.clone();
    wrong_layout[4] = 1;
    rejected(
        store.restore_inventory_bookmark(&head, SOURCE, &wrong_layout, FULL),
        StoreErrorKind::Stale,
    );

    let other = path.with_file_name("other.sqlite");
    seed(&other, 0);
    let other = SqliteStore::open(other).unwrap();
    assert_eq!(other.snapshot().unwrap().unwrap(), head);
    rejected(
        other.restore_inventory_bookmark(&head, SOURCE, bytes, FULL),
        StoreErrorKind::Stale,
    );
    let other_layout = path.with_file_name("other-layout.sqlite");
    seed(&other_layout, 1);
    let other_layout = SqliteStore::open(other_layout).unwrap();
    rejected(
        other_layout.restore_inventory_bookmark(&head, SOURCE, bytes, FULL),
        StoreErrorKind::Stale,
    );

    let resumed = ready(store.restore_inventory_bookmark(&head, SOURCE, bytes, FULL));
    let short = InventoryBudget {
        record_operations: 3,
        logical_bytes: 80,
    };
    let wrong_cursor = other.inventory_bookmark(&head, SOURCE, &resumed, short);
    assert!(matches!(
        wrong_cursor.progress,
        Ok(InventoryBookmarkProgress::Deferred)
    ));
    assert_eq!(wrong_cursor.work, Default::default());
    rejected(
        other.inventory_bookmark(&head, SOURCE, &resumed, FULL),
        StoreErrorKind::Stale,
    );

    let writer = Connection::open(&path).unwrap();
    writer
        .execute("UPDATE pigiron_meta SET consumer = x'01'", [])
        .unwrap();
    let updated = store.snapshot().unwrap().unwrap();
    assert_eq!(updated.revision, head.revision);
    rejected(
        store.inventory_bookmark(&head, SOURCE, &resumed, FULL),
        StoreErrorKind::Stale,
    );
    rejected(
        store.restore_inventory_bookmark(&head, SOURCE, bytes, FULL),
        StoreErrorKind::Stale,
    );
    rejected(
        store.restore_inventory_bookmark(&updated, SOURCE, bytes, FULL),
        StoreErrorKind::Stale,
    );
}

#[test]
fn bookmark_budget_preflights_width_and_replays_after_deferral() {
    let fixture = cold::Fixture::new();
    let path = fixture.path();
    seed(&path, 3);
    let store = SqliteStore::open(&path).unwrap();
    let head = store.snapshot().unwrap().unwrap();
    let records = scan(&store, &head, None);
    let (_, bytes) = records.last().unwrap();
    let width = bytes.len() as u64;
    let short = InventoryBudget {
        record_operations: 3,
        logical_bytes: width - 1,
    };
    let restore = store.restore_inventory_bookmark(&head, SOURCE, bytes, short);
    assert!(matches!(
        restore.progress,
        Ok(InventoryBookmarkProgress::Deferred)
    ));
    assert_eq!(restore.work, Default::default());

    let cursor = ready(store.restore_inventory_bookmark(&head, SOURCE, bytes, FULL));
    let capture = store.inventory_bookmark(&head, SOURCE, &cursor, short);
    assert!(matches!(
        capture.progress,
        Ok(InventoryBookmarkProgress::Deferred)
    ));
    assert_eq!(capture.work, Default::default());

    let exact = InventoryBudget {
        record_operations: 3,
        logical_bytes: width
            + 33
            + 2 * (head.format_version.len() + head.revision.len() + head.frontier.len()) as u64
            + head.consumer.len() as u64,
    };
    assert_eq!(
        ready(store.inventory_bookmark(&head, SOURCE, &cursor, exact)),
        *bytes
    );
    assert!(
        ready(store.restore_inventory_bookmark(&head, SOURCE, bytes, exact))
            .key()
            .is_some()
    );
}

#[cfg(unix)]
#[test]
fn an_open_store_with_a_removed_path_cannot_restore_a_bookmark() {
    let fixture = cold::Fixture::new();
    let path = fixture.path();
    seed(&path, 0);
    let store = SqliteStore::open(&path).unwrap();
    let head = store.snapshot().unwrap().unwrap();
    let records = scan(&store, &head, None);
    fs::rename(&path, path.with_file_name("detached.sqlite")).unwrap();
    rejected(
        store.restore_inventory_bookmark(&head, SOURCE, &records[0].1, FULL),
        StoreErrorKind::Stale,
    );
}
