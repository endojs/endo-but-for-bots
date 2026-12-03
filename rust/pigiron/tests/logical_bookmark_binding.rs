//! Exact path and head bytes in native logical inventory bookmark v2.
#![forbid(unsafe_code)]
#![cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]

use std::path::Path;

use pigiron::{
    sqlite::{
        InventoryBookmarkProgress, InventoryBudget, InventorySourceId, LogicalInventoryProgress,
        SqliteStore, StoreErrorKind,
    },
    store::{NextHead, Publication},
    vm::create_array_prototype_to_string_compartment,
};

#[allow(dead_code)]
#[path = "support/cold.rs"]
mod cold;

const SOURCE: InventorySourceId = InventorySourceId([0xad; 32]);
const GRANT: InventoryBudget = InventoryBudget {
    record_operations: 12,
    logical_bytes: 256 * 1024,
};
const REVISION: &str = " rev\0🦀 ";
const CONSUMER: &[u8] = &[0x80, 0, 0xff, 0x11];

// Construct inputs independently of the codec under test.
fn frame(header: &[u8], fields: &[&[u8]; 6]) -> Vec<u8> {
    let mut bytes = header.to_vec();
    for field in fields {
        bytes.extend_from_slice(&(field.len() as u64).to_be_bytes());
        bytes.extend_from_slice(field);
    }
    bytes
}

fn round_trip(path: &Path) {
    let store = SqliteStore::open(path).unwrap();
    let mut group = store.begin(None).unwrap();
    create_array_prototype_to_string_compartment(&mut group, 1, &[]).unwrap();
    let published = group.commit(
        NextHead {
            revision: REVISION.into(),
            format_version: "56".into(),
            consumer: CONSUMER.to_vec(),
        },
        &[],
    );
    assert!(
        matches!(published, Publication::Committed(_)),
        "{published:?}"
    );
    let head = store.snapshot().unwrap().unwrap();
    assert_eq!(head.revision, REVISION);
    assert_eq!(head.consumer, CONSUMER);
    let first = store.logical_inventory_next(&head, SOURCE, None, GRANT);
    let LogicalInventoryProgress::Point { cursor, key, .. } = first.progress.unwrap() else {
        panic!("expected an ordinary root point")
    };
    let saved = store.logical_inventory_bookmark(&head, SOURCE, &cursor, GRANT);
    let InventoryBookmarkProgress::Ready(bytes) = saved.progress.unwrap() else {
        panic!("capture deferred")
    };
    drop(store);

    let mut header = vec![b'P', b'I', b'B', 2, 3, 0, 1, key.space as u8];
    header.extend_from_slice(&SOURCE.0);
    let fields: [&[u8]; 6] = [
        path.as_os_str().as_encoded_bytes(),
        b"56",
        REVISION.as_bytes(),
        head.frontier.as_bytes(),
        CONSUMER,
        &key.key,
    ];
    assert_eq!(bytes, frame(&header, &fields));
    let reopened = SqliteStore::open(path).unwrap();
    let restored = reopened.restore_logical_inventory_bookmark(&head, SOURCE, &bytes, GRANT);
    let InventoryBookmarkProgress::Ready(cursor) = restored.progress.unwrap() else {
        panic!("restore deferred")
    };
    let recaptured = reopened.logical_inventory_bookmark(&head, SOURCE, &cursor, GRANT);
    assert!(
        matches!(recaptured.progress.unwrap(), InventoryBookmarkProgress::Ready(round_trip) if round_trip == bytes)
    );

    let cases: &[(usize, &[u8], StoreErrorKind)] = &[
        (0, b"relative.sqlite", StoreErrorKind::Stale),
        (0, b"/raw-\xfd.sqlite", StoreErrorKind::Stale),
        (2, b" rev\0other ", StoreErrorKind::Stale),
        (3, b"1844674407370955161600001", StoreErrorKind::Stale),
        (3, b"01", StoreErrorKind::Corrupt),
        (3, "１２".as_bytes(), StoreErrorKind::Corrupt),
        (4, &[0x80, 0, 0xff, 0x12], StoreErrorKind::Stale),
    ];
    for (index, replacement, expected) in cases {
        let mut changed = fields;
        changed[*index] = replacement;
        let bytes = frame(&header, &changed);
        let attempt = reopened.restore_logical_inventory_bookmark(&head, SOURCE, &bytes, GRANT);
        assert_eq!(
            attempt.progress.err().unwrap().kind,
            *expected,
            "field {index}"
        );
    }
}

// check: RECLAIM-BOUNDS-1, RECLAIM-RACE-1, RECLAIM-COMPAT-1
#[test]
fn preserving_opaque_bindings_distinguishes_stale_from_malformed() {
    let fixture = cold::Fixture::new();
    round_trip(&fixture.path().with_file_name("checkpoint-🦀.sqlite"));
}

// The default macOS filesystem rejects this filename before SQLite can open it.
#[cfg(target_os = "linux")]
#[test]
fn native_path_bytes_survive_a_bookmark_round_trip() {
    use std::{ffi::OsStr, os::unix::ffi::OsStrExt};

    let fixture = cold::Fixture::new();
    round_trip(
        &fixture
            .path()
            .with_file_name(OsStr::from_bytes(b"native-\xfd.sqlite")),
    );
}
