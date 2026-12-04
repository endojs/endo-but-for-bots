//! SQLite scratch workspace for an immutable ordered ephemeron projection.

use std::path::Path;

use pigiron_ephemeron_mark::{mark_step, Binding, Cursor, Edit, EphemeronStore, Install, Update};
pub use pigiron_ephemeron_mark::{
    Budget, Ephemeron, EphemeronId, MarkError, NodeId, Progress, SnapshotId, Step, Work,
    ADVANCING_BUDGET,
};
use rusqlite::{params, Connection, OptionalExtension, Transaction, TransactionBehavior};

use super::mark::{has_application, initialize_workspace, writer};
pub use super::mark::{MarkOutcomeUnknown, MarkSource};
use super::{database_error, problem, StoreError, StoreErrorKind};
pub use crate::store::ephemeron::EphemeronSource;

const APPLICATION: u32 = 0x5049_4745; // PIGE
const VERSION: u32 = 1;
const STATE: &str = "CREATE TABLE ephemeron_state (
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
    AND octet_length(snapshot) = 32 THEN snapshot END FROM ephemeron_state WHERE id = 1";
const READ_CURSOR: &str = "SELECT typeof(cursor) = 'null',
    CASE WHEN typeof(cursor) = 'blob' AND octet_length(cursor) IN (1, 33, 34, 66)
        THEN cursor END FROM ephemeron_state WHERE id = 1";

const SCHEMA_CATALOG: &str = "SELECT
    CASE WHEN typeof(type) = 'text' AND octet_length(type) = octet_length('table')
        AND typeof(name) = 'text' AND octet_length(name) <= octet_length('ephemeron_state')
        AND typeof(tbl_name) = 'text' AND octet_length(tbl_name) = octet_length(name)
        AND typeof(sql) = 'text'
        AND typeof(rootpage) = 'integer' AND rootpage > 1
        THEN CASE WHEN type = 'table' AND tbl_name = name THEN CASE name
            WHEN 'ephemeron_state' THEN CASE WHEN octet_length(sql) = octet_length(?1)
                THEN CASE WHEN sql = ?1 THEN 1 END END
            WHEN 'marked' THEN CASE WHEN octet_length(sql) = octet_length(?2)
                THEN CASE WHEN sql = ?2 THEN 2 END END
            WHEN 'pending' THEN CASE WHEN octet_length(sql) = octet_length(?3)
                THEN CASE WHEN sql = ?3 THEN 3 END END
        END END
    END AS declaration,
    CASE WHEN typeof(rootpage) = 'integer' THEN rootpage END
    FROM sqlite_schema LIMIT 4";

/// Dedicated host-owned scratch database. Keep its path stable while open and
/// give each active call exclusive access to the scratch space and its source.
pub struct Workspace {
    connection: Connection,
    snapshot: SnapshotId,
    uncertain: bool,
}

impl Workspace {
    /// Explicitly create a workspace at a previously nonexistent path.
    pub fn initialize(path: impl AsRef<Path>, snapshot: SnapshotId) -> Result<Self, StoreError> {
        let path = path.as_ref();
        initialize_workspace(path, APPLICATION, VERSION, |tx| {
            for table in [STATE, MARKED, PENDING] {
                tx.execute_batch(table).map_err(database_error)?;
            }
            tx.execute(
                "INSERT INTO ephemeron_state (id, snapshot) VALUES (1, ?1)",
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

    /// Run one atomic transition. Work counts ephemeron-interface operations.
    pub fn step(
        &mut self,
        expected: SnapshotId,
        source: &mut impl EphemeronSource,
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
        let observed = (|| {
            let tx = self
                .connection
                .unchecked_transaction()
                .map_err(database_error)?;
            check_snapshot(&tx, self.snapshot)?;
            let cursor = read_cursor(&tx)?;
            tx.commit().map_err(database_error)?;
            Ok::<_, StoreError>(cursor)
        })();
        match observed {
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

    /// Read membership only once the matching workspace has completed.
    pub fn membership(
        &self,
        expected: SnapshotId,
        node: NodeId,
    ) -> Result<Option<bool>, StoreError> {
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
        let marked = if read_cursor(&tx)? == Some(Cursor::Complete) {
            if first_pending(&tx)?.is_some() {
                return Err(corrupt());
            }
            Some(read_mark(&tx, node)?)
        } else {
            None
        };
        tx.commit().map_err(database_error)?;
        Ok(marked)
    }
}

fn wrong_schema() -> StoreError {
    problem(
        StoreErrorKind::UnsupportedFormat,
        "incompatible ephemeron workspace schema",
    )
}
fn stale() -> StoreError {
    problem(
        StoreErrorKind::Stale,
        "ephemeron snapshot disagrees with workspace",
    )
}
fn corrupt() -> StoreError {
    problem(StoreErrorKind::Corrupt, "invalid ephemeron workspace state")
}
fn reopen_required() -> StoreError {
    problem(
        StoreErrorKind::Storage,
        "reopen ephemeron workspace to verify its state",
    )
}
fn step_error(error: StoreError) -> Step<StoreError> {
    Step {
        progress: Err(MarkError::Source(error)),
        work: Work::default(),
    }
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
        .query_row(READ_SNAPSHOT, [], |row| row.get::<_, Option<[u8; 32]>>(0))
        .optional()
        .map_err(database_error)?
        .flatten()
        .map(SnapshotId)
        .ok_or_else(corrupt)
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

fn first_pending(connection: &Connection) -> Result<Option<NodeId>, StoreError> {
    connection
        .query_row(FIRST_PENDING, [], |row| row.get::<_, Option<[u8; 32]>>(0))
        .optional()
        .map_err(database_error)?
        .map(|row| row.map(NodeId).ok_or_else(corrupt))
        .transpose()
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
        [3, 0, guard @ ..] => Ok(Cursor::Ephemerons {
            guard: node(guard)?,
            after: None,
        }),
        [3, 1, refs @ ..] if refs.len() == 64 => Ok(Cursor::Ephemerons {
            guard: node(&refs[..32])?,
            after: Some(EphemeronId(refs[32..].try_into().map_err(|_| corrupt())?)),
        }),
        [4] => Ok(Cursor::Complete),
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
        Cursor::Ephemerons { guard, after: None } => [&[3, 0][..], &guard.0].concat(),
        Cursor::Ephemerons {
            guard,
            after: Some(after),
        } => [&[3, 1][..], &guard.0, &after.0].concat(),
        Cursor::Complete => vec![4],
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

impl<S: EphemeronSource> EphemeronStore for Adapter<'_, '_, S> {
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
    fn next_ephemeron(
        &mut self,
        guard: NodeId,
        after: Option<EphemeronId>,
    ) -> Result<Option<Ephemeron>, StoreError> {
        self.source.next_ephemeron(guard, after)
    }
    fn is_marked(&mut self, node: NodeId) -> Result<bool, StoreError> {
        read_mark(self.tx, node)
    }
    fn first_pending(&mut self) -> Result<Option<NodeId>, StoreError> {
        first_pending(self.tx)
    }
    fn install(&mut self, expected: SnapshotId, update: Update) -> Result<Install, StoreError> {
        if expected != self.snapshot
            || self.source.snapshot() != expected
            || read_snapshot(self.tx)? != expected
        {
            return Ok(Install::Stale);
        }
        let changed = self
            .tx
            .execute(
                "UPDATE ephemeron_state SET cursor = ?1
                 WHERE id = 1 AND cursor IS ?2 AND snapshot = ?3",
                params![
                    encode_cursor(update.cursor),
                    self.before.map(encode_cursor),
                    expected.0
                ],
            )
            .map_err(database_error)?;
        if changed != 1 {
            return Ok(Install::Stale);
        }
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
