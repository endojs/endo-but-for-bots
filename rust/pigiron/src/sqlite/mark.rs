//! SQLite scratch workspace for one immutable strong-reference projection.

use std::{
    fs::{self, DirBuilder, File, OpenOptions},
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

use pigiron_strong_mark::{mark_step, Cursor, Edit, Install, MarkStore, Update};
pub use pigiron_strong_mark::{
    Binding, Budget, MarkError, NodeId, Progress, SnapshotId, Step, Work, ADVANCING_BUDGET,
};
use rusqlite::{
    params, Connection, OpenFlags, OptionalExtension, Transaction, TransactionBehavior,
};

use super::{connect, database_error, problem, StoreError, StoreErrorKind};

const APPLICATION: u32 = 0x5049_474d; // PIGM
const VERSION: u32 = 1;
const STATE: &str = "CREATE TABLE mark_state (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    snapshot BLOB NOT NULL CHECK (length(snapshot) = 32),
    cursor BLOB CHECK (length(cursor) BETWEEN 1 AND 66)
) STRICT";
const MARKED: &str = "CREATE TABLE marked (
    node BLOB PRIMARY KEY CHECK (length(node) = 32)
) WITHOUT ROWID, STRICT";
const PENDING: &str = "CREATE TABLE pending (
    node BLOB PRIMARY KEY CHECK (length(node) = 32)
) WITHOUT ROWID, STRICT";

const MARK_LOOKUP: &str = "SELECT EXISTS (SELECT 1 FROM marked WHERE node = ?1)";
const FIRST_PENDING: &str = "SELECT CASE WHEN typeof(node) = 'blob'
    AND octet_length(node) = 32 THEN node END FROM pending ORDER BY node LIMIT 1";

const READ_SNAPSHOT: &str = "SELECT CASE WHEN typeof(snapshot) = 'blob'
    AND octet_length(snapshot) = 32 THEN snapshot END FROM mark_state WHERE id = 1";
const READ_CURSOR: &str = "SELECT typeof(cursor) = 'null',
    CASE WHEN typeof(cursor) = 'blob' AND octet_length(cursor) IN (1, 33, 34, 66)
        THEN cursor END FROM mark_state WHERE id = 1";

const SCHEMA_CATALOG: &str = "SELECT
    CASE WHEN typeof(type) = 'text' AND octet_length(type) = octet_length('table')
        AND typeof(name) = 'text' AND octet_length(name) <= octet_length('mark_state')
        AND typeof(tbl_name) = 'text' AND octet_length(tbl_name) = octet_length(name)
        AND typeof(sql) = 'text'
        AND typeof(rootpage) = 'integer' AND rootpage > 1
        THEN CASE WHEN type = 'table' AND tbl_name = name THEN CASE name
            WHEN 'mark_state' THEN CASE WHEN octet_length(sql) = octet_length(?1)
                THEN CASE WHEN sql = ?1 THEN 1 END END
            WHEN 'marked' THEN CASE WHEN octet_length(sql) = octet_length(?2)
                THEN CASE WHEN sql = ?2 THEN 2 END END
            WHEN 'pending' THEN CASE WHEN octet_length(sql) = octet_length(?3)
                THEN CASE WHEN sql = ?3 THEN 3 END END
        END END
    END AS declaration,
    CASE WHEN typeof(rootpage) = 'integer' THEN rootpage END
    FROM sqlite_schema LIMIT 4";

/// Trusted ordered projection of one immutable source snapshot.
///
/// Identifiers must be injective. Successor methods return the least identifier
/// strictly greater than the bound, or the first identifier when it is absent.
/// Exhaustion is exact. The token must uniquely name the lineage and exact head.
pub trait MarkSource {
    fn snapshot(&self) -> SnapshotId;
    fn next_root(&mut self, after: Option<NodeId>) -> Result<Option<NodeId>, StoreError>;
    fn next_edge(
        &mut self,
        source: NodeId,
        after: Option<NodeId>,
    ) -> Result<Option<NodeId>, StoreError>;
}

/// Storage prevented settling or verifying the last scratch transaction.
/// Discard the handle and reopen the workspace before retrying.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MarkOutcomeUnknown {
    pub cause: StoreError,
}

impl std::fmt::Display for MarkOutcomeUnknown {
    fn fmt(&self, output: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            output,
            "strong mark outcome unavailable; reopen workspace: {}",
            self.cause
        )
    }
}

impl std::error::Error for MarkOutcomeUnknown {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.cause)
    }
}

/// Dedicated host-owned scratch database. Keep its path stable while open and
/// give each active call exclusive access to the scratch space and its source.
pub struct MarkWorkspace {
    connection: Connection,
    snapshot: SnapshotId,
    uncertain: bool,
}

impl MarkWorkspace {
    /// Explicitly create a workspace at a previously nonexistent path.
    pub fn initialize(path: impl AsRef<Path>, snapshot: SnapshotId) -> Result<Self, StoreError> {
        let path = path.as_ref();
        initialize_workspace(path, APPLICATION, VERSION, |tx| {
            for table in [STATE, MARKED, PENDING] {
                tx.execute_batch(table).map_err(database_error)?;
            }
            tx.execute(
                "INSERT INTO mark_state (id, snapshot) VALUES (1, ?1)",
                [&snapshot.0[..]],
            )
            .map_err(database_error)?;
            Ok(())
        })?;
        Self::open(path, snapshot)
    }

    /// Reopen only an exact scratch schema for the given snapshot.
    pub fn open(path: impl AsRef<Path>, snapshot: SnapshotId) -> Result<Self, StoreError> {
        let path = path.as_ref();
        if !has_application(path, APPLICATION)? {
            return Err(wrong_schema());
        }
        let connection = writer(path)?;
        let tx = connection.unchecked_transaction().map_err(database_error)?;
        check_schema(&tx)?;
        check_snapshot(&tx, snapshot)?;
        read_cursor(&tx)?;
        tx.commit().map_err(database_error)?;
        Ok(Self {
            connection,
            snapshot,
            uncertain: false,
        })
    }

    /// Run one atomic transition. Work counts mark-interface operations.
    pub fn step(
        &mut self,
        expected: SnapshotId,
        source: &mut impl MarkSource,
        budget: Budget,
    ) -> Result<Step<StoreError>, MarkOutcomeUnknown> {
        if budget.record_operations < ADVANCING_BUDGET.record_operations
            || budget.logical_bytes < ADVANCING_BUDGET.logical_bytes
        {
            return Ok(Step {
                progress: Ok(Progress::Deferred),
                work: Work::default(),
            });
        }
        if self.uncertain {
            return Err(MarkOutcomeUnknown {
                cause: reopen_required(),
            });
        }
        let tx = match self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
        {
            Ok(tx) => tx,
            Err(error) => return Ok(step_error(database_error(error))),
        };
        let (mut step, before, installed) = {
            let mut adapter = Adapter {
                source,
                tx: &tx,
                snapshot: self.snapshot,
                before: None,
                installed: None,
            };
            let step = mark_step(expected, &mut adapter, budget);
            (step, adapter.before, adapter.installed)
        };
        let Some(after) = installed else {
            let rollback = tx.rollback().map_err(database_error);
            if !self.connection.is_autocommit() {
                self.uncertain = true;
                return Err(MarkOutcomeUnknown {
                    cause: rollback.err().unwrap_or_else(reopen_required),
                });
            }
            return Ok(step);
        };
        let commit = tx.execute_batch("COMMIT").map_err(database_error);
        let rollback = if tx.is_autocommit() {
            drop(tx);
            Ok(())
        } else {
            tx.rollback().map_err(database_error)
        };
        if let Err(error) = commit {
            if !self.connection.is_autocommit() {
                self.uncertain = true;
                return Err(MarkOutcomeUnknown {
                    cause: rollback.err().unwrap_or(error),
                });
            }
            self.reconcile_commit_error(before, after, error, &mut step)?;
        }
        Ok(step)
    }

    fn reconcile_commit_error(
        &mut self,
        before: Option<Cursor>,
        after: Cursor,
        error: StoreError,
        step: &mut Step<StoreError>,
    ) -> Result<(), MarkOutcomeUnknown> {
        match read_cursor(&self.connection) {
            Ok(persisted) if persisted == Some(after) => Ok(()),
            Ok(persisted) if persisted == before => {
                step.progress = Err(MarkError::Source(error));
                Ok(())
            }
            observation => {
                self.uncertain = true;
                let cause = match observation {
                    Err(observation) => problem(
                        observation.kind,
                        format!("{error}; cursor verification failed: {observation}"),
                    ),
                    Ok(_) => problem(
                        StoreErrorKind::Corrupt,
                        format!("{error}; unexpected cursor"),
                    ),
                };
                Err(MarkOutcomeUnknown { cause })
            }
        }
    }

    /// Query positive membership under the matching workspace snapshot.
    pub fn is_marked(&self, expected: SnapshotId, node: NodeId) -> Result<bool, StoreError> {
        if self.uncertain {
            return Err(reopen_required());
        }
        if expected != self.snapshot {
            return Err(stale());
        }
        let tx = self
            .connection
            .unchecked_transaction()
            .map_err(database_error)?;
        check_snapshot(&tx, expected)?;
        let marked = read_mark(&tx, node)?;
        tx.commit().map_err(database_error)?;
        Ok(marked)
    }
}

pub(super) fn initialize_workspace(
    path: &Path,
    application: u32,
    version: u32,
    create: impl FnOnce(&Transaction<'_>) -> Result<(), StoreError>,
) -> Result<(), StoreError> {
    let staged = StagedWorkspace::new(path)?;
    let private_path = staged.file();
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(&private_path).map_err(file_error)?;
    let mut connection = writer(&private_path)?;
    let tx = connection
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(database_error)?;
    tx.pragma_update(None, "application_id", application)
        .map_err(database_error)?;
    tx.pragma_update(None, "user_version", version)
        .map_err(database_error)?;
    create(&tx)?;
    tx.commit().map_err(database_error)?;
    connection
        .close()
        .map_err(|(_, error)| database_error(error))?;
    fs::hard_link(private_path, path).map_err(file_error)?;
    #[cfg(unix)]
    File::open(staged.0.parent().expect("staging directory has a parent"))
        .and_then(|directory| directory.sync_all())
        .map_err(file_error)?;
    Ok(())
}

pub(super) fn has_application(path: &Path, expected: u32) -> Result<bool, StoreError> {
    let mut file = File::open(path).map_err(file_error)?;
    let mut magic = [0; 16];
    file.read_exact(&mut magic).map_err(file_error)?;
    file.seek(SeekFrom::Start(68)).map_err(file_error)?;
    let mut application = [0; 4];
    file.read_exact(&mut application).map_err(file_error)?;
    Ok(magic == *b"SQLite format 3\0" && u32::from_be_bytes(application) == expected)
}

/// Build a complete database off-path before the atomic no-clobber install.
struct StagedWorkspace(PathBuf);

impl StagedWorkspace {
    fn new(destination: &Path) -> Result<Self, StoreError> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let parent = destination
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        let mut builder = DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        loop {
            let directory = parent.join(format!(
                ".pigiron-workspace-{}-{}.tmp",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            match builder.create(&directory) {
                Ok(()) => return Ok(Self(directory)),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(error) => return Err(file_error(error)),
            }
        }
    }

    fn file(&self) -> PathBuf {
        self.0.join("workspace.sqlite")
    }
}

impl Drop for StagedWorkspace {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn file_error(error: std::io::Error) -> StoreError {
    let kind = if error.kind() == std::io::ErrorKind::AlreadyExists {
        StoreErrorKind::Conflict
    } else {
        StoreErrorKind::Storage
    };
    problem(kind, error.to_string())
}
fn wrong_schema() -> StoreError {
    problem(
        StoreErrorKind::UnsupportedFormat,
        "incompatible strong mark workspace schema",
    )
}
fn stale() -> StoreError {
    problem(
        StoreErrorKind::Stale,
        "strong mark snapshot disagrees with workspace",
    )
}
fn corrupt() -> StoreError {
    problem(
        StoreErrorKind::Corrupt,
        "invalid strong mark workspace state",
    )
}
fn reopen_required() -> StoreError {
    problem(
        StoreErrorKind::Storage,
        "reopen strong mark workspace to verify its state",
    )
}
fn step_error(error: StoreError) -> Step<StoreError> {
    Step {
        progress: Err(MarkError::Source(error)),
        work: Work::default(),
    }
}

pub(super) fn writer(path: &Path) -> Result<Connection, StoreError> {
    let connection = connect(path, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
    connection
        .pragma_update(None, "synchronous", "FULL")
        .map_err(database_error)?;
    Ok(connection)
}

fn check_schema(connection: &Connection) -> Result<(), StoreError> {
    let application: u32 = connection
        .pragma_query_value(None, "application_id", |row| row.get(0))
        .map_err(database_error)?;
    let version: u32 = connection
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .map_err(database_error)?;
    let journal: String = connection
        .pragma_query_value(None, "journal_mode", |row| row.get(0))
        .map_err(database_error)?;
    if application != APPLICATION || version != VERSION || journal != "delete" {
        return Err(wrong_schema());
    }
    let mut catalog = connection.prepare(SCHEMA_CATALOG).map_err(database_error)?;
    let mut rows = catalog
        .query([STATE, MARKED, PENDING])
        .map_err(database_error)?;
    let mut root_pages = [0; 3];
    while let Some(row) = rows.next().map_err(database_error)? {
        let number: Option<usize> = row.get(0).map_err(database_error)?;
        let root_page: Option<i64> = row.get(1).map_err(database_error)?;
        let (Some(number), Some(root_page)) = (number, root_page) else {
            return Err(wrong_schema());
        };
        if root_pages[number - 1] != 0 || root_pages.contains(&root_page) {
            return Err(wrong_schema());
        }
        root_pages[number - 1] = root_page;
    }
    if root_pages.contains(&0) {
        return Err(wrong_schema());
    }
    Ok(())
}

fn read_snapshot(connection: &Connection) -> Result<SnapshotId, StoreError> {
    connection
        .query_row(READ_SNAPSHOT, [], |row| row.get(0).map(SnapshotId))
        .map_err(database_error)
}
fn check_snapshot(connection: &Connection, expected: SnapshotId) -> Result<(), StoreError> {
    if read_snapshot(connection)? == expected {
        Ok(())
    } else {
        Err(stale())
    }
}

fn read_mark(connection: &Connection, node: NodeId) -> Result<bool, StoreError> {
    connection
        .query_row(MARK_LOOKUP, [&node.0[..]], |row| row.get(0))
        .map_err(database_error)
}

fn read_cursor(connection: &Connection) -> Result<Option<Cursor>, StoreError> {
    connection
        .query_row(READ_CURSOR, [], |row| {
            let absent: bool = row.get(0)?;
            if absent {
                return Ok(Ok(None));
            }
            let rusqlite::types::ValueRef::Blob(bytes) = row.get_ref(1)? else {
                return Ok(Err(corrupt()));
            };
            Ok(decode_cursor(bytes).map(Some))
        })
        .map_err(database_error)?
}

fn decode_cursor(bytes: &[u8]) -> Result<Cursor, StoreError> {
    let node = |bytes: &[u8]| bytes.try_into().map(NodeId).map_err(|_| corrupt());
    match bytes {
        [0, after @ ..] => Ok(Cursor::Roots {
            after: Some(node(after)?),
        }),
        [1] => Ok(Cursor::Select),
        [2, 0, source @ ..] => Ok(Cursor::Edges {
            source: node(source)?,
            after: None,
        }),
        [2, 1, refs @ ..] if refs.len() == 64 => Ok(Cursor::Edges {
            source: node(&refs[..32])?,
            after: Some(node(&refs[32..])?),
        }),
        [3] => Ok(Cursor::Complete),
        _ => Err(corrupt()),
    }
}

fn encode_cursor(cursor: Cursor) -> Vec<u8> {
    match cursor {
        Cursor::Roots { after: Some(after) } => [&[0][..], &after.0].concat(),
        Cursor::Select => vec![1],
        Cursor::Edges {
            source,
            after: None,
        } => [&[2, 0][..], &source.0].concat(),
        Cursor::Edges {
            source,
            after: Some(after),
        } => [&[2, 1][..], &source.0, &after.0].concat(),
        Cursor::Complete => vec![3],
        Cursor::Roots { after: None } => unreachable!("initial cursor is absent"),
    }
}

struct Adapter<'a, 'b, S> {
    source: &'a mut S,
    tx: &'a Transaction<'b>,
    snapshot: SnapshotId,
    before: Option<Cursor>,
    installed: Option<Cursor>,
}

impl<S: MarkSource> MarkStore for Adapter<'_, '_, S> {
    type Error = StoreError;

    fn binding(&mut self) -> Result<Binding, StoreError> {
        let stored = read_snapshot(self.tx)?;
        let source = if stored == self.snapshot {
            self.source.snapshot()
        } else {
            // Distinct bindings also reject replacing the scratch binding
            // behind a handle when the expected token names the replacement.
            self.snapshot
        };
        Ok(Binding {
            source,
            scratch: stored,
        })
    }
    fn cursor(&mut self) -> Result<Option<Cursor>, StoreError> {
        self.before = read_cursor(self.tx)?;
        Ok(self.before)
    }
    fn next_root(&mut self, after: Option<NodeId>) -> Result<Option<NodeId>, StoreError> {
        self.source.next_root(after)
    }
    fn next_edge(
        &mut self,
        source: NodeId,
        after: Option<NodeId>,
    ) -> Result<Option<NodeId>, StoreError> {
        self.source.next_edge(source, after)
    }
    fn is_marked(&mut self, node: NodeId) -> Result<bool, StoreError> {
        read_mark(self.tx, node)
    }
    fn first_pending(&mut self) -> Result<Option<NodeId>, StoreError> {
        self.tx
            .query_row(FIRST_PENDING, [], |row| row.get(0).map(NodeId))
            .optional()
            .map_err(database_error)
    }
    fn install(&mut self, expected: SnapshotId, update: Update) -> Result<Install, StoreError> {
        if expected != self.snapshot
            || self.source.snapshot() != expected
            || read_snapshot(self.tx)? != expected
        {
            return Ok(Install::Stale);
        }
        self.tx
            .execute(
                "UPDATE mark_state SET cursor = ?1 WHERE id = 1",
                [encode_cursor(update.cursor)],
            )
            .map_err(database_error)?;
        match update.edit {
            Edit::None => {}
            Edit::Discover(node) => {
                self.tx
                    .execute("INSERT INTO marked (node) VALUES (?1)", params![node.0])
                    .map_err(database_error)?;
                self.tx
                    .execute("INSERT INTO pending (node) VALUES (?1)", params![node.0])
                    .map_err(database_error)?;
            }
            Edit::RemovePending(node) => {
                let changed = self
                    .tx
                    .execute("DELETE FROM pending WHERE node = ?1", params![node.0])
                    .map_err(database_error)?;
                if changed != 1 {
                    return Err(corrupt());
                }
            }
        }
        self.installed = Some(update.cursor);
        Ok(Install::Applied)
    }
}

#[cfg(test)]
mod tests;
