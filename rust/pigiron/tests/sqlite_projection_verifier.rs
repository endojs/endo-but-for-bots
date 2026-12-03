#![forbid(unsafe_code)]
#![cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]

use pigiron::{
    heap::projection::targets::ProjectionObligationStatus,
    sqlite::{
        projection::{verify_point, ProjectionVerificationProgress},
        InventoryBudget, PointKey, Space, SqliteStore, StoreErrorKind,
    },
};
use rusqlite::Connection;

#[allow(dead_code)]
#[path = "support/cold.rs"]
mod cold;

const LARGE: InventoryBudget = InventoryBudget {
    record_operations: 100,
    logical_bytes: 100_000,
};

#[test]
fn verification_meters_derivation_and_rejects_oversized_target_without_copying_it() {
    use ProjectionVerificationProgress::{Deferred, Point};

    let fixture = cold::Fixture::new();
    let path = fixture.path();
    let database = Connection::open(&path).unwrap();
    database
        .execute_batch(include_str!("support/sqlite-shared.sql"))
        .unwrap();
    database
        .execute_batch(
            "UPDATE pigiron_meta SET version = '16', revision = 'r1', frontier = '3';
             INSERT INTO pigiron_record VALUES(0, x'686561703a72', x'060000000000000002');
             INSERT INTO pigiron_record VALUES(1, x'010000000000000002', x'01');",
        )
        .unwrap();
    let source = SqliteStore::open(&path).unwrap();
    let head = source.snapshot().unwrap().unwrap();
    let key = PointKey {
        space: Space::Root,
        key: b"heap:r".to_vec(),
    };

    let complete = verify_point(&source, &head, &key, LARGE);
    let Point {
        outcomes,
        coverage_gaps,
        ..
    } = complete.progress.unwrap()
    else {
        panic!("expected verified root point");
    };
    assert_eq!(outcomes.len(), 1);
    assert_eq!(outcomes[0].1, ProjectionObligationStatus::HeaderPresent);
    assert!(coverage_gaps.is_empty());
    assert_eq!(complete.work.fullscan_steps, 0);
    assert_eq!(complete.work.sorts, 0);

    let exact = InventoryBudget {
        record_operations: complete.work.record_operations,
        logical_bytes: complete.work.logical_bytes,
    };
    for short in [
        InventoryBudget {
            record_operations: exact.record_operations - 1,
            ..exact
        },
        InventoryBudget {
            logical_bytes: exact.logical_bytes - 1,
            ..exact
        },
    ] {
        let first = verify_point(&source, &head, &key, short);
        let retry = verify_point(&source, &head, &key, short);
        assert_eq!(first.progress.unwrap(), Deferred);
        assert_eq!(retry.progress.unwrap(), Deferred);
        assert_eq!(first.work, retry.work);
        assert!(first.work.record_operations <= short.record_operations);
        assert!(first.work.logical_bytes <= short.logical_bytes);
    }
    let retried = verify_point(&source, &head, &key, exact);
    assert!(matches!(retried.progress.unwrap(), Point { .. }));
    assert_eq!(retried.work, complete.work);

    database
        .execute_batch(
            "UPDATE pigiron_meta SET revision = 'r2';
             UPDATE pigiron_record SET value = zeroblob(8192) WHERE space = 1;",
        )
        .unwrap();
    let stale = verify_point(&source, &head, &key, LARGE);
    assert_eq!(stale.progress.unwrap_err().kind, StoreErrorKind::Stale);

    let head = source.snapshot().unwrap().unwrap();
    let oversized = verify_point(&source, &head, &key, LARGE);
    assert_eq!(
        oversized.progress.unwrap_err().kind,
        StoreErrorKind::Corrupt
    );
    assert_eq!(
        oversized.work.record_operations + 1,
        exact.record_operations
    );
    assert_eq!(oversized.work.logical_bytes + 12, exact.logical_bytes);

    let short = verify_point(&source, &head, &key, exact);
    assert_eq!(short.progress.unwrap(), Deferred);
}
