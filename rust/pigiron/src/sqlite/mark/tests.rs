use std::{
    fs,
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};

use rusqlite::StatementStatus;

use super::*;

const SNAPSHOT: SnapshotId = SnapshotId([1; 32]);
const REPLACEMENT: SnapshotId = SnapshotId([2; 32]);
const NODE: NodeId = NodeId([3; 32]);

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        loop {
            let path = std::env::temp_dir().join(format!(
                "pigiron-mark-scratch-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed),
            ));
            match fs::create_dir(&path) {
                Ok(()) => return Self(path),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(error) => panic!("create scratch fixture: {error}"),
            }
        }
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

struct Source {
    snapshot: SnapshotId,
    stale_on_seek: bool,
}

impl MarkSource for Source {
    fn snapshot(&self) -> SnapshotId {
        self.snapshot
    }

    fn next_root(&mut self, after: Option<NodeId>) -> Result<Option<NodeId>, StoreError> {
        if self.stale_on_seek {
            self.snapshot = REPLACEMENT;
        }
        Ok(after.is_none().then_some(NODE))
    }

    fn next_edge(&mut self, _: NodeId, _: Option<NodeId>) -> Result<Option<NodeId>, StoreError> {
        Ok(None)
    }
}

#[test]
fn interrupted_install_rolls_back_cursor_and_both_sets() {
    let scratch = Scratch::new();
    let path = scratch.0.join("mark.sqlite");
    let mut workspace = MarkWorkspace::initialize(&path, SNAPSHOT).unwrap();
    workspace
        .connection
        .execute_batch(
            "CREATE TEMP TRIGGER interrupt BEFORE INSERT ON main.pending
             BEGIN SELECT RAISE(FAIL, 'interrupt after cursor and mark writes'); END",
        )
        .unwrap();
    let mut source = Source {
        snapshot: SNAPSHOT,
        stale_on_seek: false,
    };
    let step = workspace
        .step(SNAPSHOT, &mut source, ADVANCING_BUDGET)
        .unwrap();
    let Err(MarkError::Source(error)) = step.progress else {
        panic!("expected install error: {step:?}");
    };
    assert!(error
        .diagnostic
        .contains("interrupt after cursor and mark writes"));
    assert_eq!(
        step.work,
        Work {
            record_operations: 8,
            logical_bytes: 421
        }
    );
    drop(workspace);

    let mut reopened = MarkWorkspace::open(&path, SNAPSHOT).unwrap();
    assert_eq!(read_cursor(&reopened.connection).unwrap(), None);
    assert!(!reopened.is_marked(SNAPSHOT, NODE).unwrap());
    assert_eq!(
        reopened
            .connection
            .query_row("SELECT count(*) FROM pending", [], |row| row
                .get::<_, u64>(0))
            .unwrap(),
        0
    );
    let retry = reopened
        .step(SNAPSHOT, &mut source, ADVANCING_BUDGET)
        .unwrap();
    assert_eq!(retry.progress, Ok(Progress::More));
    assert_eq!(retry.work, step.work);
    assert!(reopened.is_marked(SNAPSHOT, NODE).unwrap());
}

#[test]
fn stale_and_deferred_calls_leave_a_fresh_workspace() {
    let scratch = Scratch::new();
    let path = scratch.0.join("mark.sqlite");
    let mut workspace = MarkWorkspace::initialize(&path, SNAPSHOT).unwrap();
    let mut source = Source {
        snapshot: SNAPSHOT,
        stale_on_seek: true,
    };
    let blocker = writer(&path).unwrap();
    blocker.execute_batch("BEGIN IMMEDIATE").unwrap();
    for budget in [
        Budget {
            record_operations: 7,
            logical_bytes: 453,
        },
        Budget {
            record_operations: 8,
            logical_bytes: 452,
        },
    ] {
        let step = workspace.step(SNAPSHOT, &mut source, budget).unwrap();
        assert_eq!(step.progress, Ok(Progress::Deferred));
        assert_eq!(step.work, Work::default());
        assert_eq!(source.snapshot, SNAPSHOT);
    }
    let step = workspace
        .step(SNAPSHOT, &mut source, ADVANCING_BUDGET)
        .unwrap();
    assert!(
        matches!(step.progress, Err(MarkError::Source(error)) if error.kind == StoreErrorKind::Contention)
    );
    blocker.execute_batch("ROLLBACK").unwrap();

    let step = workspace
        .step(SNAPSHOT, &mut source, ADVANCING_BUDGET)
        .unwrap();
    assert_eq!(step.progress, Err(MarkError::Stale));
    assert_eq!(
        step.work,
        Work {
            record_operations: 8,
            logical_bytes: 421
        }
    );
    let step = workspace
        .step(SNAPSHOT, &mut source, ADVANCING_BUDGET)
        .unwrap();
    assert_eq!(step.progress, Err(MarkError::Stale));
    assert_eq!(
        step.work,
        Work {
            record_operations: 1,
            logical_bytes: 64
        }
    );
    drop(workspace);

    let reopened = MarkWorkspace::open(&path, SNAPSHOT).unwrap();
    assert_eq!(read_cursor(&reopened.connection).unwrap(), None);
    assert!(!reopened.is_marked(SNAPSHOT, NODE).unwrap());
    assert_eq!(
        reopened.is_marked(REPLACEMENT, NODE).unwrap_err().kind,
        StoreErrorKind::Stale
    );
    let Err(error) = MarkWorkspace::open(&path, REPLACEMENT) else {
        panic!("accepted stale workspace binding");
    };
    assert_eq!(error.kind, StoreErrorKind::Stale);
}

#[test]
fn existing_checkpoint_and_unrelated_schema_are_unchanged() {
    let scratch = Scratch::new();
    let path = scratch.0.join("source.sqlite");
    drop(super::super::SqliteStore::open(&path).unwrap());
    let before = fs::read(&path).unwrap();
    let Err(error) = MarkWorkspace::initialize(&path, SNAPSHOT) else {
        panic!("initialized over a checkpoint");
    };
    assert_eq!(error.kind, StoreErrorKind::Conflict);
    let Err(error) = MarkWorkspace::open(&path, SNAPSHOT) else {
        panic!("opened authoritative checkpoint as scratch");
    };
    assert_eq!(error.kind, StoreErrorKind::UnsupportedFormat);
    assert_eq!(fs::read(&path).unwrap(), before);

    let path = scratch.0.join("wrong-schema.sqlite");
    let workspace = MarkWorkspace::initialize(&path, SNAPSHOT).unwrap();
    workspace
        .connection
        .execute_batch("CREATE TABLE extra (id INTEGER)")
        .unwrap();
    drop(workspace);
    let before = fs::read(&path).unwrap();
    let Err(error) = MarkWorkspace::open(&path, SNAPSHOT) else {
        panic!("accepted incompatible schema");
    };
    assert_eq!(error.kind, StoreErrorKind::UnsupportedFormat);
    assert_eq!(fs::read(&path).unwrap(), before);
}

#[test]
fn indexed_mark_and_pending_steps_do_not_scan_rows() {
    let scratch = Scratch::new();
    let path = scratch.0.join("mark.sqlite");
    let mut workspace = MarkWorkspace::initialize(&path, SNAPSHOT).unwrap();
    let measure = |connection: &Connection| {
        let mut lookup = connection.prepare(MARK_LOOKUP).unwrap();
        let mut pending = connection.prepare(FIRST_PENDING).unwrap();
        assert!(lookup
            .query_row([NODE.0], |row| row.get::<_, bool>(0))
            .unwrap());
        assert_eq!(
            pending
                .query_row([], |row| row.get::<_, [u8; 32]>(0))
                .unwrap(),
            NODE.0
        );
        for statement in [&lookup, &pending] {
            assert_eq!(statement.get_status(StatementStatus::FullscanStep), 0);
            assert_eq!(statement.get_status(StatementStatus::Sort), 0);
            assert_eq!(statement.get_status(StatementStatus::AutoIndex), 0);
        }
        (
            lookup.get_status(StatementStatus::VmStep),
            pending.get_status(StatementStatus::VmStep),
        )
    };
    let mut source = Source {
        snapshot: SNAPSHOT,
        stale_on_seek: false,
    };
    assert_eq!(
        workspace
            .step(SNAPSHOT, &mut source, ADVANCING_BUDGET)
            .unwrap()
            .progress,
        Ok(Progress::More)
    );
    let small = measure(&workspace.connection);
    let tx = workspace.connection.transaction().unwrap();
    for number in 0..4_096u32 {
        let mut key = [4; 32];
        key[28..].copy_from_slice(&number.to_be_bytes());
        tx.execute("INSERT INTO marked VALUES (?1)", [key]).unwrap();
        tx.execute("INSERT INTO pending VALUES (?1)", [key])
            .unwrap();
    }
    tx.commit().unwrap();
    assert_eq!(measure(&workspace.connection), small);
    eprintln!("mark seek and pending head VM steps, at 1 and 4097 rows: {small:?}");
}

#[test]
fn abandoned_private_initialization_cannot_block_the_destination() {
    let scratch = Scratch::new();
    let path = scratch.0.join("mark.sqlite");
    let abandoned = StagedWorkspace::new(&path).unwrap();
    fs::write(abandoned.file(), b"unfinished SQLite workspace").unwrap();
    assert!(!path.exists());

    let workspace = MarkWorkspace::initialize(&path, SNAPSHOT).unwrap();
    assert!(!workspace.is_marked(SNAPSHOT, NODE).unwrap());
    assert_eq!(
        fs::read(abandoned.file()).unwrap(),
        b"unfinished SQLite workspace"
    );
    assert_eq!(read_cursor(&workspace.connection).unwrap(), None);
}

#[test]
fn commit_blocked_by_reader_reports_rollback_and_is_retryable() {
    let scratch = Scratch::new();
    let path = scratch.0.join("mark.sqlite");
    let mut workspace = MarkWorkspace::initialize(&path, SNAPSHOT).unwrap();
    let reader = writer(&path).unwrap();
    let read = reader.unchecked_transaction().unwrap();
    assert_eq!(read_snapshot(&read).unwrap(), SNAPSHOT);
    let mut source = Source {
        snapshot: SNAPSHOT,
        stale_on_seek: false,
    };
    let step = workspace
        .step(SNAPSHOT, &mut source, ADVANCING_BUDGET)
        .unwrap();
    assert!(
        matches!(step.progress, Err(MarkError::Source(error)) if error.kind == StoreErrorKind::Contention)
    );
    assert_eq!(
        step.work,
        Work {
            record_operations: 8,
            logical_bytes: 421
        }
    );
    assert_eq!(read_cursor(&read).unwrap(), None);
    assert!(!read_mark(&read, NODE).unwrap());
    read.commit().unwrap();
    drop(workspace);

    let mut reopened = MarkWorkspace::open(&path, SNAPSHOT).unwrap();
    assert_eq!(
        reopened
            .step(SNAPSHOT, &mut source, ADVANCING_BUDGET)
            .unwrap()
            .progress,
        Ok(Progress::More)
    );
    assert!(reopened.is_marked(SNAPSHOT, NODE).unwrap());
}

#[test]
fn reported_commit_error_checks_installed_cursor_and_fences_an_unexpected_state() {
    let scratch = Scratch::new();
    let path = scratch.0.join("mark.sqlite");
    let mut workspace = MarkWorkspace::initialize(&path, SNAPSHOT).unwrap();
    let mut source = Source {
        snapshot: SNAPSHOT,
        stale_on_seek: false,
    };
    let mut step = workspace
        .step(SNAPSHOT, &mut source, ADVANCING_BUDGET)
        .unwrap();
    let error = problem(StoreErrorKind::Storage, "simulated commit error");
    // Model a storage error reported after the atomic update became durable.
    workspace
        .reconcile_commit_error(
            None,
            Cursor::Roots { after: Some(NODE) },
            error.clone(),
            &mut step,
        )
        .unwrap();
    assert_eq!(step.progress, Ok(Progress::More));
    assert!(workspace.is_marked(SNAPSHOT, NODE).unwrap());

    let uncertain = workspace
        .reconcile_commit_error(None, Cursor::Complete, error, &mut step)
        .unwrap_err();
    assert!(uncertain.cause.diagnostic.contains("unexpected cursor"));
    assert!(workspace
        .step(SNAPSHOT, &mut source, ADVANCING_BUDGET)
        .is_err());
    assert!(workspace.is_marked(SNAPSHOT, NODE).is_err());
    drop(workspace);
    assert!(MarkWorkspace::open(&path, SNAPSHOT)
        .unwrap()
        .is_marked(SNAPSHOT, NODE)
        .unwrap());
}

#[test]
fn interrupted_process_recovers_a_hot_scratch_journal() {
    const CHILD_PATH: &str = "PIGIRON_MARK_CRASH_FIXTURE";
    if let Some(path) = std::env::var_os(CHILD_PATH) {
        let workspace = MarkWorkspace::open(path, SNAPSHOT).unwrap();
        // Spill transactional pages before exiting so reopening must recover
        // a hot journal, rather than simply ignoring in-memory changes.
        workspace
            .connection
            .execute_batch(
                "PRAGMA cache_size = 4;
             BEGIN IMMEDIATE;
             UPDATE mark_state SET cursor = X'03';
             WITH RECURSIVE ids(i) AS (
                 VALUES (0) UNION ALL SELECT i + 1 FROM ids WHERE i < 4095
             )
             INSERT INTO marked SELECT CAST(printf('%032d', i) AS BLOB) FROM ids;",
            )
            .unwrap();
        std::process::exit(71);
    }

    let scratch = Scratch::new();
    let path = scratch.0.join("mark.sqlite");
    let mut workspace = MarkWorkspace::initialize(&path, SNAPSHOT).unwrap();
    let mut source = Source {
        snapshot: SNAPSHOT,
        stale_on_seek: false,
    };
    assert_eq!(
        workspace
            .step(SNAPSHOT, &mut source, ADVANCING_BUDGET)
            .unwrap()
            .progress,
        Ok(Progress::More)
    );
    drop(workspace);

    let status = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "sqlite::mark::tests::interrupted_process_recovers_a_hot_scratch_journal",
        ])
        .env(CHILD_PATH, &path)
        .status()
        .unwrap();
    assert_eq!(status.code(), Some(71));
    let mut journal = File::open(scratch.0.join("mark.sqlite-journal")).unwrap();
    let mut magic = [0; 8];
    journal.read_exact(&mut magic).unwrap();
    assert_eq!(magic, [0xd9, 0xd5, 0x05, 0xf9, 0x20, 0xa1, 0x63, 0xd7]);
    drop(journal);

    let workspace = MarkWorkspace::open(&path, SNAPSHOT).unwrap();
    assert_eq!(
        read_cursor(&workspace.connection).unwrap(),
        Some(Cursor::Roots { after: Some(NODE) })
    );
    assert!(workspace.is_marked(SNAPSHOT, NODE).unwrap());
    assert!(!workspace.is_marked(SNAPSHOT, NodeId([b'0'; 32])).unwrap());
}

#[test]
fn reopen_suppresses_oversized_snapshots_and_cursors() {
    let scratch = Scratch::new();
    let path = scratch.0.join("mark.sqlite");
    drop(MarkWorkspace::initialize(&path, SNAPSHOT).unwrap());
    let connection = Connection::open(&path).unwrap();
    connection
        .execute_batch(
            "PRAGMA ignore_check_constraints = ON;
             UPDATE mark_state SET cursor = zeroblob(1048576) WHERE id = 1;",
        )
        .unwrap();
    assert_eq!(
        connection
            .query_row(READ_CURSOR, [], |row| {
                Ok((row.get::<_, bool>(0)?, row.get::<_, Option<Vec<u8>>>(1)?))
            })
            .unwrap(),
        (false, None),
    );
    assert!(matches!(
        MarkWorkspace::open(&path, SNAPSHOT),
        Err(error) if error.kind == StoreErrorKind::Corrupt
    ));

    connection
        .execute_batch(
            "UPDATE mark_state SET cursor = NULL, snapshot = zeroblob(1048576) WHERE id = 1;",
        )
        .unwrap();
    assert_eq!(
        connection
            .query_row(READ_SNAPSHOT, [], |row| row.get::<_, Option<Vec<u8>>>(0))
            .unwrap(),
        None,
    );
    assert!(matches!(
        MarkWorkspace::open(&path, SNAPSHOT),
        Err(error) if error.kind == StoreErrorKind::Corrupt
    ));
}

#[test]
fn malformed_pending_body_fails_instead_of_appearing_exhausted() {
    let scratch = Scratch::new();
    let path = scratch.0.join("mark.sqlite");
    drop(MarkWorkspace::initialize(&path, SNAPSHOT).unwrap());
    let connection = Connection::open(&path).unwrap();
    connection
        .execute_batch(
            "PRAGMA ignore_check_constraints = ON;
             UPDATE mark_state SET cursor = X'01' WHERE id = 1;
             INSERT INTO pending VALUES (zeroblob(1048576));",
        )
        .unwrap();
    assert_eq!(
        connection
            .query_row(FIRST_PENDING, [], |row| row.get::<_, Option<Vec<u8>>>(0))
            .optional()
            .unwrap(),
        Some(None),
    );
    let mut workspace = MarkWorkspace::open(&path, SNAPSHOT).unwrap();
    let mut source = Source {
        snapshot: SNAPSHOT,
        stale_on_seek: false,
    };
    let step = workspace
        .step(SNAPSHOT, &mut source, ADVANCING_BUDGET)
        .unwrap();
    assert!(matches!(
        step.progress,
        Err(MarkError::Source(error)) if error.kind == StoreErrorKind::Corrupt
    ));
    assert_eq!(
        read_cursor(&workspace.connection).unwrap(),
        Some(Cursor::Select)
    );
}

#[test]
fn catalog_suppresses_oversized_declarations_and_rejects_conflicting_entries() {
    let scratch = Scratch::new();
    let path = scratch.0.join("mark.sqlite");
    drop(MarkWorkspace::initialize(&path, SNAPSHOT).unwrap());
    let connection = Connection::open(&path).unwrap();
    let padding = "x".repeat(1024 * 1024);
    connection
        .execute_batch(&format!("CREATE TABLE extra (/*{padding}*/ id INTEGER);"))
        .unwrap();
    let rejected: (Option<usize>, Option<i64>) = connection
        .query_row(
            &format!("SELECT * FROM ({SCHEMA_CATALOG}) WHERE declaration IS NULL"),
            [STATE, MARKED, PENDING],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert!(rejected.0.is_none());
    assert!(rejected.1.is_some());
    assert!(matches!(
        MarkWorkspace::open(&path, SNAPSHOT),
        Err(error) if error.kind == StoreErrorKind::UnsupportedFormat
    ));
    connection
        .execute_batch(
            "DROP TABLE extra;
             PRAGMA writable_schema = ON;
             UPDATE sqlite_schema
                SET rootpage = (SELECT rootpage FROM sqlite_schema WHERE name = 'marked')
                WHERE name = 'pending';",
        )
        .unwrap();
    assert_eq!(
        connection
            .query_row(
                "SELECT sql FROM sqlite_schema WHERE name = 'pending'",
                [],
                |row| row.get::<_, String>(0)
            )
            .unwrap(),
        PENDING,
    );
    assert!(matches!(
        MarkWorkspace::open(&path, SNAPSHOT),
        Err(error) if matches!(error.kind, StoreErrorKind::UnsupportedFormat | StoreErrorKind::Corrupt)
    ));
}

#[test]
fn fixed_width_text_is_rejected_by_blob_selectors() {
    let connection = Connection::open_in_memory().unwrap();
    connection
        .execute_batch(
            "CREATE TABLE mark_state (id INTEGER PRIMARY KEY, snapshot, cursor);
             CREATE TABLE pending (node PRIMARY KEY) WITHOUT ROWID;
             INSERT INTO mark_state VALUES (1, printf('%032d', 0), '0');
             INSERT INTO pending VALUES (printf('%032d', 0));",
        )
        .unwrap();
    assert_eq!(
        read_snapshot(&connection).unwrap_err().kind,
        StoreErrorKind::Corrupt
    );
    assert_eq!(
        read_cursor(&connection).unwrap_err().kind,
        StoreErrorKind::Corrupt
    );
    let selected = connection
        .query_row(FIRST_PENDING, [], |row| row.get::<_, Option<[u8; 32]>>(0))
        .optional()
        .unwrap();
    assert_eq!(selected, Some(None));
}
