use super::*;
use crate::sqlite::layout_tests::Fixture;

const SNAPSHOT: SnapshotId = SnapshotId([1; 32]);
const ROOT: NodeId = NodeId([2; 32]);

struct Source;

impl MarkSource for Source {
    fn snapshot(&self) -> SnapshotId {
        SNAPSHOT
    }

    fn next_root(&mut self, after: Option<NodeId>) -> Result<Option<NodeId>, StoreError> {
        Ok(after.is_none().then_some(ROOT))
    }

    fn next_edge(&mut self, _: NodeId, _: Option<NodeId>) -> Result<Option<NodeId>, StoreError> {
        Ok(None)
    }
}

impl EphemeronSource for Source {
    fn next_ephemeron(
        &mut self,
        _: NodeId,
        _: Option<EphemeronId>,
    ) -> Result<Option<Ephemeron>, StoreError> {
        Ok(None)
    }
}

#[test]
fn failed_pending_write_rolls_back_mark_and_cursor() {
    let fixture = Fixture::new();
    let mut workspace = Workspace::initialize(fixture.database(), SNAPSHOT).unwrap();
    workspace
        .connection
        .execute_batch(
            "CREATE TEMP TRIGGER fail_pending BEFORE INSERT ON main.pending
         BEGIN SELECT RAISE(ABORT, 'pending edit failed'); END;",
        )
        .unwrap();
    let step = workspace
        .step(SNAPSHOT, &mut Source, ADVANCING_BUDGET)
        .unwrap();
    let Err(MarkError::Source(error)) = step.progress else {
        panic!("expected pending write failure: {step:?}");
    };
    assert!(error.diagnostic.contains("pending edit failed"), "{error}");
    assert_eq!(read_cursor(&workspace.connection).unwrap(), None);
    assert!(!read_mark(&workspace.connection, ROOT).unwrap());
    assert_eq!(first_pending(&workspace.connection).unwrap(), None);
    assert_eq!(workspace.membership(SNAPSHOT, ROOT).unwrap(), None);

    workspace
        .connection
        .execute_batch("DROP TRIGGER fail_pending")
        .unwrap();
    let step = workspace
        .step(SNAPSHOT, &mut Source, ADVANCING_BUDGET)
        .unwrap();
    assert_eq!(step.progress, Ok(Progress::More));
    assert_eq!(
        read_cursor(&workspace.connection).unwrap(),
        Some(Cursor::Roots { after: Some(ROOT) })
    );
    assert!(read_mark(&workspace.connection, ROOT).unwrap());
    assert_eq!(first_pending(&workspace.connection).unwrap(), Some(ROOT));
}

#[test]
fn already_changed_cursor_compares_stale_without_writing_a_mark() {
    let fixture = Fixture::new();
    let mut workspace = Workspace::initialize(fixture.database(), SNAPSHOT).unwrap();
    let tx = workspace.connection.transaction().unwrap();
    let mut adapter = Adapter {
        source: &mut Source,
        tx: &tx,
        snapshot: SNAPSHOT,
        before: None,
        installed: None,
    };
    assert_eq!(adapter.cursor().unwrap(), None);
    tx.execute(
        "UPDATE ephemeron_state SET cursor = ?1 WHERE id = 1",
        [encode_cursor(Cursor::Select)],
    )
    .unwrap();

    let result = adapter
        .install(
            SNAPSHOT,
            Update {
                cursor: Cursor::Roots { after: Some(ROOT) },
                edit: Edit::Discover(ROOT),
            },
        )
        .unwrap();
    assert_eq!(result, Install::Stale);
    assert_eq!(adapter.installed, None);
    assert_eq!(read_cursor(&tx).unwrap(), Some(Cursor::Select));
    assert!(!read_mark(&tx, ROOT).unwrap());
    assert_eq!(first_pending(&tx).unwrap(), None);
    tx.rollback().unwrap();
}

#[test]
fn ambiguous_commit_rechecks_binding_and_before_or_after_cursor() {
    let fixture = Fixture::new();
    let mut workspace = Workspace::initialize(fixture.database(), SNAPSHOT).unwrap();
    let before = None;
    let after = Cursor::Roots { after: Some(ROOT) };
    let error = || {
        problem(
            StoreErrorKind::Storage,
            "commit acknowledgement unavailable",
        )
    };
    let mut step = Step {
        progress: Ok(Progress::More),
        work: Work::default(),
    };

    workspace
        .reconcile_commit_error(before, after, error(), &mut step)
        .unwrap();
    assert_eq!(step.progress, Err(MarkError::Source(error())));
    assert!(!workspace.uncertain);

    assert_eq!(
        workspace
            .step(SNAPSHOT, &mut Source, ADVANCING_BUDGET)
            .unwrap()
            .progress,
        Ok(Progress::More)
    );
    step.progress = Ok(Progress::More);
    workspace
        .reconcile_commit_error(before, after, error(), &mut step)
        .unwrap();
    assert_eq!(step.progress, Ok(Progress::More));
    assert!(!workspace.uncertain);

    workspace
        .connection
        .execute(
            "UPDATE ephemeron_state SET snapshot = zeroblob(32) WHERE id = 1",
            [],
        )
        .unwrap();
    assert!(workspace
        .reconcile_commit_error(before, after, error(), &mut step)
        .is_err());
    assert!(workspace.uncertain);
    assert!(workspace.membership(SNAPSHOT, ROOT).is_err());
}

#[test]
fn reader_blocks_commit_and_reopen_retries_the_same_transition() {
    let fixture = Fixture::new();
    let path = fixture.database();
    let mut workspace = Workspace::initialize(&path, SNAPSHOT).unwrap();
    let reader = writer(&path).unwrap();
    let read = reader.unchecked_transaction().unwrap();
    assert_eq!(read_snapshot(&read).unwrap(), SNAPSHOT);
    let step = workspace
        .step(SNAPSHOT, &mut Source, ADVANCING_BUDGET)
        .unwrap();
    assert!(matches!(
        step.progress,
        Err(MarkError::Source(error)) if error.kind == StoreErrorKind::Contention
    ));
    assert_eq!(
        step.work,
        Work {
            record_operations: 8,
            logical_bytes: 421,
        }
    );
    assert_eq!(read_cursor(&read).unwrap(), None);
    assert!(!read_mark(&read, ROOT).unwrap());
    assert_eq!(first_pending(&read).unwrap(), None);
    read.commit().unwrap();
    drop(workspace);

    let mut workspace = Workspace::open(path, SNAPSHOT).unwrap();
    assert_eq!(
        workspace
            .step(SNAPSHOT, &mut Source, ADVANCING_BUDGET)
            .unwrap()
            .progress,
        Ok(Progress::More)
    );
    assert!(read_mark(&workspace.connection, ROOT).unwrap());
    assert_eq!(first_pending(&workspace.connection).unwrap(), Some(ROOT));
}
