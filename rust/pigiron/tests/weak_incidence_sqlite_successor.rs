//! Native SQLite qualification for the bounded weak-range successor and pair reads.
#![forbid(unsafe_code)]
#![cfg(all(
    feature = "native-sqlite",
    feature = "conformance-cli",
    not(target_arch = "wasm32")
))]

use pigiron::{
    sqlite::{
        weak_incidence_pin::{
            Binding, Budget, PinError, PinProgress, SnapshotId, SourcePin, WeakPointProgress,
            WeakPrefix, Work,
        },
        SqliteStore,
    },
    store::{
        Change, Head, NextHead, PointKey, Publication, Space, StoreGroup, WEAK_COLLECTIONS_FORMAT,
    },
};
use rusqlite::{params, Connection};

#[allow(dead_code)]
#[path = "support/cold.rs"]
mod cold;

const BINDING: Binding = Binding {
    source: SnapshotId([1; 32]),
    scratch: SnapshotId([2; 32]),
};
const FULL: Budget = Budget {
    record_operations: 64,
    logical_bytes: 1_048_576,
};

fn heap(key: Vec<u8>, body: Vec<u8>) -> Change {
    Change::Put(
        PointKey {
            space: Space::Heap,
            key,
        },
        body,
    )
}

fn object_key(prefix: u8, owner: u64, object: u64) -> Vec<u8> {
    [
        &[prefix][..],
        &owner.to_be_bytes(),
        &[6],
        &object.to_be_bytes(),
    ]
    .concat()
}

fn pair(owner: u64, object: u64, value: Vec<u8>) -> [Change; 2] {
    [
        heap(
            object_key(0x1c, owner, object),
            u32::try_from(value.len()).unwrap().to_be_bytes().to_vec(),
        ),
        heap(object_key(0x1d, owner, object), value),
    ]
}

fn publish(db: &SqliteStore, mut changes: Vec<Change>) -> Head {
    changes.push(Change::Put(
        PointKey {
            space: Space::Allocation,
            key: b"object".to_vec(),
        },
        4096_u64.to_be_bytes().to_vec(),
    ));
    changes.extend(
        [1_u64, 2, 3, 4, 255, 256, 4095, 4096]
            .into_iter()
            .map(|id| {
                heap(
                    [&[1][..], &id.to_be_bytes()].concat(),
                    vec![match id {
                        1 => 0x25,
                        2 => 0x26,
                        _ => 1,
                    }],
                )
            }),
    );
    let mut group = db.begin(None).unwrap();
    group.enable_weak_collections_format().unwrap();
    group.stage_group(&changes).unwrap();
    let publication = group.commit(
        NextHead {
            revision: "source".into(),
            format_version: WEAK_COLLECTIONS_FORMAT.into(),
            consumer: vec![0x17],
        },
        &[],
    );
    assert!(
        matches!(publication, Publication::Committed(_)),
        "{publication:?}"
    );
    db.snapshot().unwrap().unwrap()
}

// Normal publication rejects these malformed records. Seed them through
// SQLite with the exact authenticated schema and all partition checks active.
fn seed_in_partition(fixture: &cold::Fixture, edits: Vec<Change>) {
    let connection = Connection::open(fixture.path()).unwrap();
    for edit in edits {
        let Change::Put(point, body) = edit else {
            panic!("fixture edits must be puts");
        };
        assert_eq!(point.space, Space::Heap);
        let sql = match point.key[0] {
            0x1c | 0x1e => {
                "INSERT INTO pigiron_weak_membership (space, key, value) VALUES (1, ?1, ?2)"
            }
            0x1d => "INSERT INTO pigiron_weak_value (space, key, value) VALUES (1, ?1, ?2)",
            _ => panic!("only weak points belong in the fixture"),
        };
        connection.execute(sql, params![point.key, body]).unwrap();
    }
}

fn establish<'a>(db: &'a SqliteStore, head: Head) -> SourcePin<'a> {
    let mut pin = SourcePin::new(db, BINDING, head);
    assert_eq!(pin.establish_pin(BINDING, FULL).0, Ok(PinProgress::Pinned));
    pin
}

fn read(
    pin: &SourcePin<'_>,
    prefix: WeakPrefix,
    after: Option<&[u8]>,
    key: &[u8],
    value: Option<&[u8]>,
) -> Work {
    let (progress, work) = pin.next_weak_point(BINDING, prefix, after, FULL);
    let WeakPointProgress::Point(point) = progress.unwrap() else {
        panic!("expected point at {key:?}");
    };
    assert_eq!(point.key, key);
    assert_eq!(point.map_value.as_deref(), value);
    work
}

// WEAKINC-SCAN-1 and WEAKINC-PAIR-1. The upper bounds exclude the
// adjacent ranges even when both are present in the same physical table.
#[test]
fn successors_use_full_unsigned_keys_and_do_not_wrap() {
    let fixture = cold::Fixture::new();
    let db = SqliteStore::open_weak_collections(fixture.path()).unwrap();
    let mut changes = vec![heap(object_key(0x1e, 2, 3), vec![1])];
    changes.extend(pair(1, 256, vec![0]));
    changes.extend(pair(1, 255, [&[6][..], &3_u64.to_be_bytes()].concat()));
    let pin = establish(&db, publish(&db, changes));

    for (prefix, tag) in [
        (WeakPrefix::MapMembership, 0x1c),
        (WeakPrefix::MapValue, 0x1d),
    ] {
        let first = object_key(tag, 1, 255);
        let second = object_key(tag, 1, 256);
        let reference = [&[6][..], &3_u64.to_be_bytes()].concat();
        let forward = tag == 0x1c;
        read(
            &pin,
            prefix,
            None,
            &first,
            forward.then_some(reference.as_slice()),
        );
        read(&pin, prefix, Some(&first), &second, forward.then_some(&[0]));
        assert!(matches!(
            pin.next_weak_point(BINDING, prefix, Some(&second), FULL).0,
            Ok(WeakPointProgress::End)
        ));
    }

    let set = object_key(0x1e, 2, 3);
    read(&pin, WeakPrefix::SetMembership, None, &set, None);
    assert!(matches!(
        pin.next_weak_point(BINDING, WeakPrefix::SetMembership, Some(&set), FULL)
            .0,
        Ok(WeakPointProgress::End)
    ));
}

// WEAKINC-SCAN-1 and WEAKINC-BUDGET-1 (W4 and W17).
#[test]
fn least_malformed_key_is_selected_and_its_large_body_is_not_read() {
    for malformed in [vec![0x1e], {
        let mut key = vec![0; 140];
        key[0] = 0x1e;
        key
    }] {
        let fixture = cold::Fixture::new();
        let db = SqliteStore::open_weak_collections(fixture.path()).unwrap();
        let valid = object_key(0x1e, 2, 3);
        let head = publish(&db, vec![heap(valid, vec![1])]);
        seed_in_partition(&fixture, vec![heap(malformed, vec![0; 131_073])]);
        let pin = establish(&db, head);
        let (progress, work) = pin.next_weak_point(
            BINDING,
            WeakPrefix::SetMembership,
            None,
            Budget {
                record_operations: 1,
                logical_bytes: 64,
            },
        );
        assert!(matches!(progress, Err(PinError::Corrupt)), "{progress:?}");
        assert_eq!(work.record_operations, 1);
        assert!(work.logical_bytes < 140);
    }
}

// WEAKINC-SCAN-1 (W17). The ordinary writer routes raw points, and the
// physical membership table itself rejects a misrouted WeakMap Value.
#[test]
fn layout_four_tables_enforce_the_production_partition() {
    let fixture = cold::Fixture::new();
    let db = SqliteStore::open_weak_collections(fixture.path()).unwrap();
    publish(&db, pair(1, 3, vec![0]).into());
    let connection = Connection::open(fixture.path()).unwrap();
    let value = object_key(0x1d, 1, 3);
    let inserted = connection.execute(
        "INSERT INTO pigiron_weak_membership (space, key, value) VALUES (1, ?1, ?2)",
        params![&value, &[0_u8][..]],
    );
    assert_eq!(
        inserted.unwrap_err().sqlite_error_code(),
        Some(rusqlite::ErrorCode::ConstraintViolation)
    );
    for (table, key, expected) in [
        ("pigiron_weak_value", value, vec![0]),
        (
            "pigiron_weak_membership",
            object_key(0x1c, 1, 3),
            vec![0, 0, 0, 1],
        ),
    ] {
        let body: Vec<u8> = connection
            .query_row(
                &format!("SELECT value FROM {table} WHERE space = 1 AND key = ?1"),
                [key],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(body, expected);
    }
}

fn largest_value() -> Vec<u8> {
    let mut value = vec![0; 131_073];
    value[0] = 5;
    value
}

// WEAKINC-PAIR-1 and WEAKINC-BUDGET-1 (W8). The reverse pass validates the
// width with no Value transfer, and a short forward grant can be retried.
#[test]
fn widest_legal_value_is_preflighted_and_retry_stays_on_the_same_key() {
    let fixture = cold::Fixture::new();
    let db = SqliteStore::open_weak_collections(fixture.path()).unwrap();
    let value = largest_value();
    let mut changes = Vec::from(pair(1, 3, vec![0]));
    changes.extend(pair(1, 4, value.clone()));
    let head = publish(&db, changes);
    let pin = establish(&db, head.clone());
    let previous = object_key(0x1c, 1, 3);
    let key = object_key(0x1c, 1, 4);
    let forward = WeakPrefix::MapMembership;
    let transferred = read(&pin, forward, Some(&previous), &key, Some(&value));

    for (budget, no_work) in [
        (
            Budget {
                record_operations: 0,
                logical_bytes: 1,
            },
            true,
        ),
        (
            Budget {
                record_operations: 1,
                logical_bytes: 0,
            },
            true,
        ),
        (
            Budget {
                logical_bytes: transferred.logical_bytes - 1,
                ..FULL
            },
            false,
        ),
    ] {
        let (progress, work) = pin.next_weak_point(BINDING, forward, Some(&previous), budget);
        assert!(
            matches!(progress, Ok(WeakPointProgress::Deferred)),
            "{progress:?}"
        );
        if no_work {
            assert_eq!(work, Work::default());
        } else {
            assert!(work.record_operations >= 2, "{work:?}");
            assert!(work.logical_bytes < 131_073, "{work:?}");
        }
    }
    assert_eq!(
        read(&pin, forward, Some(&previous), &key, Some(&value)),
        transferred
    );
    let reverse = read(
        &pin,
        WeakPrefix::MapValue,
        Some(&object_key(0x1d, 1, 3)),
        &object_key(0x1d, 1, 4),
        None,
    );
    assert!(reverse.logical_bytes < 131_073, "{reverse:?}");
    assert_eq!(db.snapshot().unwrap().unwrap(), head);
}

// WEAKINC-PAIR-1 (W3 and W10). A non-reference Value must still be canonical.
#[test]
fn invalid_width_or_payload_is_rejected_at_the_affected_pair() {
    enum Fault {
        MissingValue,
        MissingMembership,
        WidthMismatch,
        OversizedValue,
        NoncanonicalValue,
    }
    for fault in [
        Fault::MissingValue,
        Fault::MissingMembership,
        Fault::WidthMismatch,
        Fault::OversizedValue,
        Fault::NoncanonicalValue,
    ] {
        let fixture = cold::Fixture::new();
        let db = SqliteStore::open_weak_collections(fixture.path()).unwrap();
        let key = object_key(0x1c, 1, 3);
        let value_key = object_key(0x1d, 1, 3);
        let forward = WeakPrefix::MapMembership;
        let (prefix, changes) = match fault {
            Fault::MissingValue => (forward, vec![heap(key, vec![0, 0, 0, 1])]),
            Fault::MissingMembership => (WeakPrefix::MapValue, vec![heap(value_key, vec![0])]),
            Fault::WidthMismatch => (
                forward,
                vec![
                    heap(key, vec![0, 0, 0, 1]),
                    heap(value_key, largest_value()),
                ],
            ),
            Fault::OversizedValue => (forward, pair(1, 3, vec![0; 131_074]).into()),
            Fault::NoncanonicalValue => (forward, pair(1, 3, vec![5, 0]).into()),
        };
        let head = publish(&db, vec![]);
        seed_in_partition(&fixture, changes);
        let pin = establish(&db, head);
        let (progress, work) = pin.next_weak_point(
            BINDING,
            prefix,
            None,
            Budget {
                logical_bytes: 1024,
                ..FULL
            },
        );
        assert!(matches!(progress, Err(PinError::Corrupt)), "{progress:?}");
        assert!(work.logical_bytes < 1024);
    }
}

// WEAKINC-BIND-1. Cursor reuse requires the same live source and scratch
// binding and never reopens the transaction on a released handle.
#[test]
fn successor_rejects_a_changed_binding_and_a_released_pin() {
    let fixture = cold::Fixture::new();
    let db = SqliteStore::open_weak_collections(fixture.path()).unwrap();
    let mut pin = establish(&db, publish(&db, pair(1, 3, vec![0]).into()));
    let prefix = WeakPrefix::MapMembership;
    let previous = object_key(0x1c, 1, 3);
    read(&pin, prefix, None, &previous, Some(&[0]));
    let different = Binding {
        scratch: SnapshotId([3; 32]),
        ..BINDING
    };
    for (binding, release) in [(different, false), (BINDING, true)] {
        if release {
            pin.release();
        }
        let (progress, work) = pin.next_weak_point(binding, prefix, Some(&previous), FULL);
        assert!(matches!(progress, Err(PinError::Stale)), "{progress:?}");
        assert_eq!(work, Work::default());
    }
}

// WEAKINC-SCAN-1 and WEAKINC-BUDGET-1. Grants for the selected pair are
// independent of preceding candidates and of large Values outside the pair.
#[test]
fn resumed_pair_work_is_independent_of_unrelated_ranges_and_preceding_rows() {
    let previous = object_key(0x1c, 1, 4095);
    let selected = object_key(0x1c, 1, 4096);
    let measure = |populated| {
        let fixture = cold::Fixture::new();
        let db = SqliteStore::open_weak_collections(fixture.path()).unwrap();
        let mut changes = Vec::from(pair(1, 4096, vec![0]));
        changes.extend(pair(1, 4095, vec![0]));
        if populated {
            for object in 5_u64..=1027 {
                changes.push(heap([&[1][..], &object.to_be_bytes()].concat(), vec![1]));
                let value = if object == 1027 {
                    largest_value()
                } else {
                    vec![0]
                };
                changes.extend(pair(1, object, value));
            }
            changes.push(heap(object_key(0x1e, 2, 3), vec![1]));
        }
        let pin = establish(&db, publish(&db, changes));
        read(
            &pin,
            WeakPrefix::MapMembership,
            Some(&previous),
            &selected,
            Some(&[0]),
        )
    };

    assert_eq!(measure(false), measure(true));
}
