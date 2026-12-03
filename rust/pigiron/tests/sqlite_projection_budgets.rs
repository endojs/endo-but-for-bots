#![forbid(unsafe_code)]
#![cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]

use pigiron::sqlite::{
    projection::{ingest_next, ProjectionError, ProjectionProgress, ProjectionWorkspace},
    InventoryBudget, InventorySourceId, InventoryWork, PointKey, Space, SqliteStore,
    StoreErrorKind,
};
use rusqlite::Connection;

#[allow(dead_code)]
#[path = "support/cold.rs"]
mod cold;

const SOURCE: InventorySourceId = InventorySourceId([0x91; 32]);
const FULL: InventoryBudget = InventoryBudget {
    record_operations: 64,
    logical_bytes: 65_536,
};

fn setup() -> cold::Fixture {
    let fixture = cold::Fixture::new();
    let path = fixture.path();
    let database = Connection::open(&path).unwrap();
    database
        .execute_batch(include_str!("support/sqlite-shared.sql"))
        .unwrap();
    database
        .execute_batch(
            "UPDATE pigiron_meta
             SET version = '16', revision = 'r1', frontier = '3', consumer = x'12ff';
             INSERT INTO pigiron_record VALUES(0, zeroblob(4096), zeroblob(4096));",
        )
        .unwrap();
    drop(database);
    fixture
}

#[test]
fn scratch_transition_requires_the_full_grant_in_both_dimensions() {
    let fixture = setup();
    let path = fixture.path();
    let source = SqliteStore::open(&path).unwrap();
    let head = source.snapshot().unwrap().unwrap();
    let create = |name| {
        ProjectionWorkspace::initialize(path.with_file_name(name), &path, SOURCE, &head).unwrap()
    };
    let mut reference = create("reference.sqlite");
    let mut metered = create("metered.sqlite");
    let zero = ingest_next(
        &source,
        &mut metered,
        &head,
        SOURCE,
        InventoryBudget {
            logical_bytes: 0,
            ..FULL
        },
    );
    assert_eq!(zero.progress.unwrap(), ProjectionProgress::Deferred);
    assert_eq!(zero.work, InventoryWork::default());

    let below_point = ingest_next(
        &source,
        &mut metered,
        &head,
        SOURCE,
        InventoryBudget {
            logical_bytes: 1024,
            ..FULL
        },
    );
    assert_eq!(below_point.progress.unwrap(), ProjectionProgress::Deferred);
    assert!(below_point.work.logical_bytes < 1024);
    let key = PointKey {
        space: Space::Root,
        key: vec![0; 4096],
    };
    assert_eq!(metered.staged_fact(&key).unwrap(), None);

    for expected in [
        ProjectionProgress::Point,
        ProjectionProgress::RangeBoundary,
        ProjectionProgress::RangeBoundary,
        ProjectionProgress::RangeBoundary,
        ProjectionProgress::RangeBoundary,
        ProjectionProgress::ScanExhausted,
    ] {
        let baseline = ingest_next(&source, &mut reference, &head, SOURCE, FULL);
        assert_eq!(baseline.progress.unwrap(), expected);
        let exact = InventoryBudget {
            record_operations: baseline.work.record_operations,
            logical_bytes: baseline.work.logical_bytes,
        };
        let mut deferred_work = Vec::new();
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
            let result = ingest_next(&source, &mut metered, &head, SOURCE, short);
            assert_eq!(result.progress.unwrap(), ProjectionProgress::Deferred);
            assert!(result.work.record_operations < exact.record_operations);
            assert!(result.work.logical_bytes < exact.logical_bytes);
            assert_eq!(result.work.vm_steps, baseline.work.vm_steps);
            deferred_work.push(result.work);
        }
        // Both grants got through the same native work and stopped before
        // the atomic scratch comparison and install.
        assert_eq!(deferred_work[0], deferred_work[1]);
        let install_operations = if expected == ProjectionProgress::Point {
            assert_eq!(metered.staged_fact(&key).unwrap(), None);
            4
        } else {
            2
        };
        assert_eq!(
            deferred_work[0].record_operations + install_operations,
            exact.record_operations
        );

        let installed = ingest_next(&source, &mut metered, &head, SOURCE, exact);
        assert_eq!(installed.progress.unwrap(), expected);
        assert_eq!(installed.work, baseline.work);
        if expected == ProjectionProgress::Point {
            let below_bookmark = ingest_next(
                &source,
                &mut metered,
                &head,
                SOURCE,
                InventoryBudget {
                    logical_bytes: 1024,
                    ..FULL
                },
            );
            assert_eq!(
                below_bookmark.progress.unwrap(),
                ProjectionProgress::Deferred
            );
            // The source's two head probes, scratch binding and position size.
            assert_eq!(below_bookmark.work.record_operations, 4);
            assert!(below_bookmark.work.logical_bytes < 1024);
        }
    }
    let terminal = ingest_next(&source, &mut metered, &head, SOURCE, FULL);
    assert_eq!(
        terminal.progress.unwrap(),
        ProjectionProgress::ScanExhausted
    );
    assert!(terminal.work.record_operations > 0);
    assert!(terminal.work.logical_bytes > 0);
}

#[test]
fn commit_contention_requires_reopening_but_begin_contention_allows_retry() {
    let fixture = setup();
    let path = fixture.path();
    let scratch = path.with_file_name("scratch.sqlite");
    let source = SqliteStore::open(&path).unwrap();
    let head = source.snapshot().unwrap().unwrap();
    let mut workspace = ProjectionWorkspace::initialize(&scratch, &path, SOURCE, &head).unwrap();
    let blocker = Connection::open(&scratch).unwrap();
    blocker.execute_batch("BEGIN IMMEDIATE").unwrap();
    assert!(matches!(
        ingest_next(&source, &mut workspace, &head, SOURCE, FULL).progress,
        Err(ProjectionError::Store(error)) if error.kind == StoreErrorKind::Contention
    ));
    blocker.execute_batch("ROLLBACK").unwrap();

    // A held reader in rollback journal mode lets the update run but blocks COMMIT.
    blocker
        .execute_batch("BEGIN; SELECT id FROM projection_state")
        .unwrap();
    assert!(matches!(
        ingest_next(&source, &mut workspace, &head, SOURCE, FULL).progress,
        Err(ProjectionError::OutcomeUnknown(error)) if error.kind == StoreErrorKind::Contention
    ));
    blocker.execute_batch("ROLLBACK").unwrap();
    assert!(matches!(
        ingest_next(&source, &mut workspace, &head, SOURCE, FULL).progress,
        Err(ProjectionError::OutcomeUnknown(_))
    ));
    drop(workspace);

    let mut reopened = ProjectionWorkspace::open(&scratch, &path, SOURCE, &head).unwrap();
    assert_eq!(
        ingest_next(&source, &mut reopened, &head, SOURCE, FULL)
            .progress
            .unwrap(),
        ProjectionProgress::Point
    );
}
