#![forbid(unsafe_code)]
#![cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]

use pigiron::{
    heap::projection::targets::ProjectionObligationStatus,
    sqlite::{
        projection::{
            ingest_next, verify_next, verify_point, ProjectionProgress,
            ProjectionVerificationBatchProgress, ProjectionVerificationProgress,
            ProjectionWorkspace,
        },
        InventoryBudget, InventorySourceId, PointKey, Space, SqliteStore, StoreErrorKind,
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

fn setup() -> (cold::Fixture, Connection, PointKey) {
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
    let key = PointKey {
        space: Space::Root,
        key: b"heap:r".to_vec(),
    };
    (fixture, database, key)
}

#[test]
fn verification_meters_derivation_and_rejects_oversized_target_without_copying_it() {
    use ProjectionVerificationProgress::{Deferred, Point};

    let (fixture, database, key) = setup();
    let source = SqliteStore::open(fixture.path()).unwrap();
    let head = source.snapshot().unwrap().unwrap();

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

#[test]
fn workspace_verification_defers_atomically_and_resumes_after_reopen() {
    use ProjectionVerificationBatchProgress::{Deferred, IngestIncomplete, Point, ScanExhausted};

    let (fixture, database, key) = setup();
    let path = fixture.path();
    let source = SqliteStore::open(&path).unwrap();
    let head = source.snapshot().unwrap().unwrap();
    let id = InventorySourceId([0x55; 32]);
    let create = |name| {
        ProjectionWorkspace::initialize(path.with_file_name(name), &path, id, &head).unwrap()
    };
    let mut reference = create("reference.sqlite");
    let mut metered = create("metered.sqlite");
    let verify = |workspace: &mut ProjectionWorkspace, budget| {
        verify_next(&source, workspace, &head, id, budget)
    };
    assert_eq!(
        verify(&mut metered, LARGE).progress.unwrap(),
        IngestIncomplete
    );
    for workspace in [&mut reference, &mut metered] {
        loop {
            match ingest_next(&source, workspace, &head, id, LARGE)
                .progress
                .unwrap()
            {
                ProjectionProgress::ScanExhausted => break,
                ProjectionProgress::Point | ProjectionProgress::RangeBoundary => {}
                ProjectionProgress::Deferred => panic!("expected ingestion progress"),
            }
        }
    }
    let baseline = verify(&mut reference, LARGE);
    assert_eq!(baseline.progress.unwrap(), Point);
    let exact = InventoryBudget {
        record_operations: baseline.work.record_operations,
        logical_bytes: baseline.work.logical_bytes,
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
        let step = verify(&mut metered, short);
        assert_eq!(step.progress.unwrap(), Deferred);
        assert!(step.work.record_operations <= short.record_operations);
        assert!(step.work.logical_bytes <= short.logical_bytes);
        assert_eq!(step.work.vm_steps, baseline.work.vm_steps);
        assert_eq!(metered.staged_verification(&key).unwrap(), None);
    }
    let retried = verify(&mut metered, exact);
    assert_eq!(retried.progress.unwrap(), Point);
    assert_eq!(retried.work, baseline.work);
    let receipt = reference.staged_verification(&key).unwrap().unwrap();
    assert_eq!(
        metered.staged_verification(&key).unwrap(),
        Some(receipt.clone())
    );

    drop(metered);
    let mut reopened =
        ProjectionWorkspace::open(path.with_file_name("metered.sqlite"), &path, id, &head).unwrap();
    assert_eq!(verify(&mut reopened, LARGE).progress.unwrap(), Point);
    assert_eq!(
        verify(&mut reopened, LARGE).progress.unwrap(),
        ScanExhausted
    );
    assert_eq!(reopened.staged_verification(&key).unwrap(), Some(receipt));

    // Model corrupt source storage under the already bound, immutable head.
    database
        .execute("DELETE FROM pigiron_record WHERE space = 1", [])
        .unwrap();
    let failure = verify(&mut reference, LARGE).progress.unwrap_err();
    assert!(matches!(
        failure,
        pigiron::sqlite::projection::ProjectionError::Store(error)
            if error.kind == StoreErrorKind::Corrupt
    ));
}
