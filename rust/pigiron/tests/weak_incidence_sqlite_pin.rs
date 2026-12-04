//! Native SQLite qualification for the exact-view source pin.
#![forbid(unsafe_code)]
#![cfg(all(
    feature = "native-sqlite",
    feature = "conformance-cli",
    not(target_arch = "wasm32")
))]

use pigiron::{
    heap::ObjectId,
    sqlite::{
        weak_incidence_pin::{
            Binding, Budget, PinError, PinProgress, SnapshotId, SourcePin, PIN_HEAD_LENGTH_PROBE,
        },
        InventoryPointProgress, SqliteStore,
    },
    store::{
        Change, Head, NextHead, PointKey, Publication, Space, StoreGroup, NUMERIC_GLOBALS_FORMAT,
        WEAK_COLLECTIONS_FORMAT,
    },
};
use rusqlite::Connection;

#[allow(dead_code)]
#[path = "support/cold.rs"]
mod cold;

const FULL: Budget = Budget {
    record_operations: 256,
    logical_bytes: 1_048_576,
};
const NO_WORK: Budget = Budget {
    record_operations: 0,
    logical_bytes: 0,
};
const FIRST: Binding = Binding {
    source: SnapshotId([1; 32]),
    scratch: SnapshotId([2; 32]),
};
const SECOND: Binding = Binding {
    source: SnapshotId([3; 32]),
    scratch: SnapshotId([4; 32]),
};
const OTHER_SCRATCH: Binding = Binding {
    source: FIRST.source,
    scratch: SECOND.scratch,
};

fn publish(
    db: &SqliteStore,
    previous: Option<&str>,
    revision: &str,
    consumer: Vec<u8>,
    edits: &[Change],
) -> Head {
    let mut group = db.begin(previous).unwrap();
    if previous.is_none() {
        group.enable_weak_collections_format().unwrap();
    }
    group.stage_group(edits).unwrap();
    let publication = group.commit(
        NextHead {
            revision: revision.into(),
            format_version: WEAK_COLLECTIONS_FORMAT.into(),
            consumer,
        },
        &[],
    );
    assert!(
        matches!(publication, Publication::Committed(_)),
        "{publication:?}"
    );
    db.snapshot().unwrap().unwrap()
}

fn weak_point(prefix: u8) -> PointKey {
    let mut suffix = vec![6];
    suffix.extend_from_slice(&2_u64.to_be_bytes());
    PointKey {
        space: Space::Heap,
        key: cold::heap_key(prefix, ObjectId::from_bytes(1_u64.to_be_bytes()), &suffix),
    }
}

fn reference(id: u64) -> Vec<u8> {
    [&[6], id.to_be_bytes().as_slice()].concat()
}

fn weak_map() -> Vec<Change> {
    let mut edits = vec![Change::Put(
        PointKey {
            space: Space::Allocation,
            key: b"object".to_vec(),
        },
        5_u64.to_be_bytes().to_vec(),
    )];
    edits.extend((1_u64..=4).map(|id| {
        Change::Put(
            PointKey {
                space: Space::Heap,
                key: cold::heap_key(1, ObjectId::from_bytes(id.to_be_bytes()), &[]),
            },
            vec![if id == 1 { 0x25 } else { 1 }],
        )
    }));
    edits.extend([
        Change::Put(weak_point(0x1c), 9_u32.to_be_bytes().to_vec()),
        Change::Put(weak_point(0x1d), reference(3)),
    ]);
    edits
}

fn assert_point(pin: &SourcePin<'_>, binding: Binding, target: u64) {
    let (membership, _) = pin.read_point(binding, &weak_point(0x1c), 4, FULL);
    assert_eq!(
        membership.unwrap(),
        InventoryPointProgress::Point(9_u32.to_be_bytes().to_vec())
    );
    let (companion, _) = pin.read_point(binding, &weak_point(0x1d), 9, FULL);
    assert_eq!(
        companion.unwrap(),
        InventoryPointProgress::Point(reference(target))
    );
}

// WEAKINC-BIND-1, WEAKINC-HEAD-1 (W11, retained exact view and ABA).
#[test]
fn publication_keeps_the_live_transaction_and_equal_head_cannot_revive_it() {
    let fixture = cold::Fixture::new();
    let db = SqliteStore::open_weak_collections(fixture.path()).unwrap();
    let a = publish(&db, None, "A", vec![0], &weak_map());
    let mut old = SourcePin::new(&db, FIRST, a.clone());
    assert!(matches!(
        old.establish_pin(FIRST, FULL).0,
        Ok(PinProgress::Pinned)
    ));
    assert_point(&old, FIRST, 3);

    // A separate writer commits while the read transaction remains open.
    let writer = SqliteStore::open_weak_collections(fixture.path()).unwrap();
    let b = publish(
        &writer,
        Some("A"),
        "B",
        vec![0],
        &[Change::Put(weak_point(0x1d), reference(4))],
    );
    let (progress, work) = old.establish_pin(FIRST, FULL);
    assert!(matches!(progress, Ok(PinProgress::Pinned)));
    assert_eq!(work, NO_WORK);
    assert_point(&old, FIRST, 3);

    old.release();
    let again_a = publish(&writer, Some(&b.revision), "A", vec![0], &[]);
    assert_eq!(again_a, a);
    assert!(matches!(
        old.establish_pin(FIRST, FULL).0,
        Err(PinError::Stale)
    ));
    assert!(matches!(
        old.read_point(FIRST, &weak_point(0x1d), 9, FULL).0,
        Err(PinError::Stale)
    ));

    let reopened = SqliteStore::open_weak_collections(fixture.path()).unwrap();
    let mut fresh = SourcePin::new(&reopened, SECOND, again_a);
    assert!(matches!(
        fresh.establish_pin(FIRST, FULL).0,
        Err(PinError::Stale)
    ));
    assert!(matches!(
        fresh.establish_pin(SECOND, FULL).0,
        Ok(PinProgress::Pinned)
    ));
    assert!(matches!(
        fresh.read_point(FIRST, &weak_point(0x1d), 9, FULL).0,
        Err(PinError::Stale)
    ));
    assert_point(&fresh, SECOND, 4);
}

fn head_width(head: &Head, utf16: bool) -> u64 {
    let text_width = |value: &str| {
        if utf16 {
            2 * value.encode_utf16().count()
        } else {
            value.len()
        }
    };
    (text_width(&head.format_version)
        + text_width(&head.revision)
        + text_width(&head.frontier)
        + head.consumer.len()) as u64
}

// WEAKINC-HEAD-1, WEAKINC-BUDGET-1 (W12 and the setup part of W19).
#[test]
fn short_head_grant_retains_the_tentative_utf8_or_utf16_view() {
    for (encoding, utf16) in [("UTF-8", false), ("UTF-16le", true)] {
        let fixture = cold::Fixture::new();
        let path = fixture.path();
        let setup = Connection::open(&path).unwrap();
        setup.pragma_update(None, "encoding", encoding).unwrap();
        // Persist the selected encoding before the store creates its own tables.
        setup
            .execute_batch("CREATE TABLE encoding_seed (id); DROP TABLE encoding_seed;")
            .unwrap();
        drop(setup);
        let db = SqliteStore::open_weak_collections(&path).unwrap();
        let actual_encoding: String = Connection::open(&path)
            .unwrap()
            .pragma_query_value(None, "encoding", |row| row.get(0))
            .unwrap();
        assert_eq!(actual_encoding, encoding);

        let mut consumer = vec![0xa9; 262_144];
        consumer[262_143] = 0;
        let a = publish(&db, None, "A雪😀é", consumer.clone(), &weak_map());
        assert_eq!(a.revision, "A雪😀é");
        assert_eq!(a.consumer, consumer);
        let mut pin = SourcePin::new(&db, FIRST, a.clone());

        for grant in [
            NO_WORK,
            Budget {
                record_operations: 0,
                logical_bytes: 1,
            },
            Budget {
                record_operations: 1,
                logical_bytes: 0,
            },
        ] {
            let (progress, work) = pin.establish_pin(FIRST, grant);
            assert!(matches!(progress, Ok(PinProgress::Deferred)));
            assert_eq!(work, NO_WORK, "{encoding}");
        }
        let (progress, work) = pin.establish_pin(
            FIRST,
            Budget {
                logical_bytes: PIN_HEAD_LENGTH_PROBE.logical_bytes + head_width(&a, utf16) - 1,
                ..FULL
            },
        );
        assert!(
            matches!(progress, Ok(PinProgress::Deferred)),
            "{encoding}: {progress:?}"
        );
        assert_eq!(work, PIN_HEAD_LENGTH_PROBE, "{encoding}");
        let (point, work) = pin.read_point(FIRST, &weak_point(0x1d), 9, FULL);
        assert!(matches!(point, Err(PinError::Stale)), "{encoding}");
        assert_eq!(work, NO_WORK, "{encoding}");
        let (progress, work) = pin.establish_pin(OTHER_SCRATCH, FULL);
        assert!(matches!(progress, Err(PinError::Stale)));
        assert_eq!(work, NO_WORK);

        let b = publish(
            &db,
            Some(&a.revision),
            "B",
            vec![0xff],
            &[Change::Put(weak_point(0x1d), reference(4))],
        );
        assert_ne!(a, b);
        let (progress, work) = pin.establish_pin(FIRST, FULL);
        assert!(
            matches!(progress, Ok(PinProgress::Pinned)),
            "{encoding}: {progress:?}"
        );
        assert!(work.logical_bytes >= head_width(&a, utf16), "{encoding}");
        assert_point(&pin, FIRST, 3);
    }
}

// WEAKINC-HEAD-1 (all opaque consumer bytes participate in authentication).
#[test]
fn last_consumer_byte_is_compared_only_after_the_body_is_funded() {
    let fixture = cold::Fixture::new();
    let db = SqliteStore::open_weak_collections(fixture.path()).unwrap();
    let mut expected = publish(&db, None, "A", vec![0x5b; 262_144], &[]);
    expected.consumer[262_143] ^= 1;
    let body = head_width(&expected, false);
    let mut pin = SourcePin::new(&db, FIRST, expected);
    let (progress, work) = pin.establish_pin(
        FIRST,
        Budget {
            logical_bytes: PIN_HEAD_LENGTH_PROBE.logical_bytes + body - 1,
            ..FULL
        },
    );
    assert!(matches!(progress, Ok(PinProgress::Deferred)));
    assert_eq!(work, PIN_HEAD_LENGTH_PROBE);
    let (progress, work) = pin.establish_pin(FIRST, FULL);
    assert!(matches!(progress, Err(PinError::Stale)));
    assert!(work.logical_bytes >= body);
}

// WEAKINC-HEAD-1 (the pin authenticates the current view's RegExp proof).
#[test]
fn source_pin_rejects_a_missing_seal_or_dirty_range() {
    for change in [
        "DELETE FROM pigiron_regexp_dirty WHERE kind = 4",
        "INSERT INTO pigiron_regexp_dirty VALUES (0, X'', NULL)",
    ] {
        let fixture = cold::Fixture::new();
        let path = fixture.path();
        let db = SqliteStore::open_weak_collections(&path).unwrap();
        let head = publish(&db, None, "A", vec![], &[]);
        // Damage the proof after the ordinary store handle has been opened.
        // The head is unchanged, so a head-only pin would accept the fixture.
        Connection::open(&path)
            .unwrap()
            .execute_batch(change)
            .unwrap();
        let mut pin = SourcePin::new(&db, FIRST, head);
        let (progress, work) = pin.establish_pin(FIRST, FULL);
        assert!(
            matches!(progress, Err(PinError::Corrupt)),
            "{change}: {progress:?}"
        );
        assert!(work.record_operations > PIN_HEAD_LENGTH_PROBE.record_operations);
    }
}

// WEAKINC-BIND-1 and WEAKINC-HEAD-1 (retain even the earliest tentative view).
#[test]
fn first_funded_probe_selects_the_view_before_metadata_transfer() {
    let fixture = cold::Fixture::new();
    let db = SqliteStore::open_weak_collections(fixture.path()).unwrap();
    let head = publish(&db, None, "A", vec![0], &weak_map());
    let first_probe = Budget {
        record_operations: 2,
        logical_bytes: 8,
    };
    let mut retained = SourcePin::new(&db, FIRST, head.clone());
    let mut released = SourcePin::new(&db, SECOND, head);
    for (pin, binding) in [(&mut retained, FIRST), (&mut released, SECOND)] {
        let (progress, work) = pin.establish_pin(binding, first_probe);
        assert!(matches!(progress, Ok(PinProgress::Deferred)));
        assert_eq!(work, first_probe);
    }
    released.release();

    let later = publish(
        &db,
        Some("A"),
        "B",
        vec![0],
        &[Change::Put(weak_point(0x1d), reference(4))],
    );
    assert!(matches!(
        retained.establish_pin(FIRST, FULL).0,
        Ok(PinProgress::Pinned)
    ));
    assert_point(&retained, FIRST, 3);
    publish(&db, Some(&later.revision), "A", vec![0], &[]);
    let (progress, work) = released.establish_pin(SECOND, FULL);
    assert!(matches!(progress, Err(PinError::Stale)));
    assert_eq!(work, NO_WORK);
}

// WEAKINC-HEAD-1 (a real profile-66/layout-3 source is outside admission).
#[test]
fn a_layout_three_source_and_a_non_67_expected_head_are_unsupported() {
    let layout_three = cold::Fixture::new();
    let old = SqliteStore::open(layout_three.path()).unwrap();
    let mut group = old.begin(None).unwrap();
    group.enable_numeric_globals_format().unwrap();
    assert!(matches!(
        group.commit(
            NextHead {
                revision: "old".into(),
                format_version: NUMERIC_GLOBALS_FORMAT.into(),
                consumer: vec![],
            },
            &[]
        ),
        Publication::Committed(_)
    ));
    let mut measured_as_67 = old.snapshot().unwrap().unwrap();
    measured_as_67.format_version = WEAK_COLLECTIONS_FORMAT.into();
    let mut wrong_layout = SourcePin::new(&old, FIRST, measured_as_67);
    assert!(matches!(
        wrong_layout.establish_pin(FIRST, FULL).0,
        Err(PinError::Unsupported)
    ));

    let layout_four = cold::Fixture::new();
    let current = SqliteStore::open_weak_collections(layout_four.path()).unwrap();
    let mut measured_as_66 = publish(&current, None, "A", vec![], &[]);
    measured_as_66.format_version = NUMERIC_GLOBALS_FORMAT.into();
    let mut wrong_tuple = SourcePin::new(&current, SECOND, measured_as_66);
    assert!(matches!(
        wrong_tuple.establish_pin(SECOND, FULL).0,
        Err(PinError::Unsupported)
    ));
}
