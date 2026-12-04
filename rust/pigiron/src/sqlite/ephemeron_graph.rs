//! Private indexed projection for the ephemeron marking kernel.
//!
//! The caller must establish that the graph is complete and corresponds to
//! the exact immutable source identified by the snapshot. Freezing these
//! indexes preserves the supplied rows and creates no authority to clear or
//! reclaim guest state.

use pigiron_ephemeron_mark::{Ephemeron, EphemeronId, NodeId, SnapshotId};
use rusqlite::{params, Connection, OptionalExtension, Transaction};

use super::{database_error, ephemeron::EphemeronSource, mark::MarkSource, problem};
use crate::store::{StoreError, StoreErrorKind};

const SCHEMA: &str = "
    PRAGMA foreign_keys = ON;
    CREATE TABLE roots (
        node BLOB PRIMARY KEY CHECK (length(node) = 32)
    ) WITHOUT ROWID, STRICT;
    CREATE TABLE edges (
        source BLOB NOT NULL CHECK (length(source) = 32),
        target BLOB NOT NULL CHECK (length(target) = 32),
        PRIMARY KEY (source, target)
    ) WITHOUT ROWID, STRICT;
    CREATE TABLE conditionals (
        id BLOB PRIMARY KEY CHECK (length(id) = 32),
        owner BLOB NOT NULL CHECK (length(owner) = 32),
        key BLOB NOT NULL CHECK (length(key) = 32),
        value BLOB NOT NULL CHECK (length(value) = 32)
    ) WITHOUT ROWID, STRICT;
    CREATE TABLE incidence (
        guard BLOB NOT NULL CHECK (length(guard) = 32),
        id BLOB NOT NULL REFERENCES conditionals(id),
        PRIMARY KEY (guard, id)
    ) WITHOUT ROWID, STRICT;
";

const NEXT_ROOT: &str = "SELECT node FROM roots WHERE node > ?1 ORDER BY node LIMIT 1";
const NEXT_EDGE: &str =
    "SELECT target FROM edges WHERE source = ?1 AND target > ?2 ORDER BY target LIMIT 1";
const NEXT_EPHEMERON: &str = "
    SELECT incidence.id, conditionals.owner, conditionals.key, conditionals.value
    FROM incidence LEFT JOIN conditionals ON conditionals.id = incidence.id
    WHERE incidence.guard = ?1 AND incidence.id > ?2
    ORDER BY incidence.id LIMIT 1
";

/// Mutable builder for an isolated, disposable graph projection.
pub struct GraphBuilder {
    connection: Connection,
    snapshot: SnapshotId,
    invalid: Option<StoreError>,
}

impl GraphBuilder {
    pub fn new(snapshot: SnapshotId) -> Result<Self, StoreError> {
        let connection = Connection::open("").map_err(database_error)?;
        connection.execute_batch(SCHEMA).map_err(database_error)?;
        Ok(Self {
            connection,
            snapshot,
            invalid: None,
        })
    }

    fn available(&self) -> Result<(), StoreError> {
        self.invalid
            .as_ref()
            .map_or(Ok(()), |error| Err(error.clone()))
    }

    pub fn add_root(&mut self, node: NodeId) -> Result<(), StoreError> {
        self.available()?;
        self.connection
            .execute(
                "INSERT INTO roots (node) VALUES (?1) ON CONFLICT (node) DO NOTHING",
                [node.0],
            )
            .map_err(database_error)?;
        Ok(())
    }

    pub fn add_strong(&mut self, source: NodeId, target: NodeId) -> Result<(), StoreError> {
        self.available()?;
        self.connection
            .execute(
                "INSERT INTO edges (source, target) VALUES (?1, ?2)
                 ON CONFLICT (source, target) DO NOTHING",
                params![source.0, target.0],
            )
            .map_err(database_error)?;
        Ok(())
    }

    pub fn add_ephemeron(&mut self, row: Ephemeron) -> Result<(), StoreError> {
        self.available()?;
        let tx = self.connection.transaction().map_err(database_error)?;
        match insert_ephemeron(&tx, row) {
            Ok(()) => {
                if let Err(error) = tx.commit().map_err(database_error) {
                    self.invalid = Some(error.clone());
                    return Err(error);
                }
                Ok(())
            }
            Err(error) => {
                if let Err(rollback) = tx.rollback().map_err(database_error) {
                    self.invalid = Some(rollback);
                } else if error.kind == StoreErrorKind::Corrupt {
                    self.invalid = Some(error.clone());
                }
                Err(error)
            }
        }
    }

    /// Consume the sole writer. The resulting view is immutable.
    pub fn freeze(self) -> Result<FrozenGraph, StoreError> {
        self.available()?;
        self.connection
            .pragma_update(None, "query_only", true)
            .map_err(database_error)?;
        Ok(FrozenGraph {
            connection: self.connection,
            snapshot: self.snapshot,
        })
    }
}

fn insert_ephemeron(tx: &Transaction<'_>, row: Ephemeron) -> Result<(), StoreError> {
    let inserted = tx
        .execute(
            "INSERT INTO conditionals (id, owner, key, value) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT (id) DO NOTHING",
            params![row.id.0, row.owner.0, row.key.0, row.value.0],
        )
        .map_err(database_error)?;
    if inserted == 0 {
        let existing = tx
            .query_row(
                "SELECT owner, key, value FROM conditionals WHERE id = ?1",
                [row.id.0],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .map_err(database_error)?;
        if existing != (row.owner.0, row.key.0, row.value.0) {
            return Err(problem(
                StoreErrorKind::Corrupt,
                "conflicting ephemeron identifier",
            ));
        }
        return Ok(());
    }

    let mut insert = tx
        .prepare_cached("INSERT INTO incidence (guard, id) VALUES (?1, ?2)")
        .map_err(database_error)?;
    insert
        .execute(params![row.owner.0, row.id.0])
        .map_err(database_error)?;
    if row.key != row.owner {
        insert
            .execute(params![row.key.0, row.id.0])
            .map_err(database_error)?;
    }
    Ok(())
}

/// Read-only root, adjacency and conditional indexes for one caller-supplied snapshot.
pub struct FrozenGraph {
    connection: Connection,
    snapshot: SnapshotId,
}

// An empty BLOB is below every fixed-width BLOB, including the all-zero ID.
fn lower_bound(after: Option<&[u8; 32]>) -> &[u8] {
    after.map_or(&[], |id| id.as_slice())
}

impl MarkSource for &FrozenGraph {
    fn snapshot(&self) -> SnapshotId {
        self.snapshot
    }

    fn next_root(&mut self, after: Option<NodeId>) -> Result<Option<NodeId>, StoreError> {
        self.connection
            .prepare_cached(NEXT_ROOT)
            .and_then(|mut seek| {
                seek.query_row([lower_bound(after.as_ref().map(|id| &id.0))], |row| {
                    row.get(0).map(NodeId)
                })
                .optional()
            })
            .map_err(database_error)
    }

    fn next_edge(
        &mut self,
        source: NodeId,
        after: Option<NodeId>,
    ) -> Result<Option<NodeId>, StoreError> {
        self.connection
            .prepare_cached(NEXT_EDGE)
            .and_then(|mut seek| {
                seek.query_row(
                    params![source.0, lower_bound(after.as_ref().map(|id| &id.0))],
                    |row| row.get(0).map(NodeId),
                )
                .optional()
            })
            .map_err(database_error)
    }
}

impl EphemeronSource for &FrozenGraph {
    fn next_ephemeron(
        &mut self,
        guard: NodeId,
        after: Option<EphemeronId>,
    ) -> Result<Option<Ephemeron>, StoreError> {
        let row = self
            .connection
            .prepare_cached(NEXT_EPHEMERON)
            .and_then(|mut seek| {
                seek.query_row(
                    params![guard.0, lower_bound(after.as_ref().map(|id| &id.0))],
                    |row| {
                        Ok(Ephemeron {
                            id: EphemeronId(row.get(0)?),
                            owner: NodeId(row.get(1)?),
                            key: NodeId(row.get(2)?),
                            value: NodeId(row.get(3)?),
                        })
                    },
                )
                .optional()
            })
            .map_err(database_error)?;
        if row.is_some_and(|row| row.owner != guard && row.key != guard) {
            return Err(problem(
                StoreErrorKind::Corrupt,
                "ephemeron incidence has the wrong guard",
            ));
        }
        Ok(row)
    }
}

impl MarkSource for FrozenGraph {
    fn snapshot(&self) -> SnapshotId {
        self.snapshot
    }

    fn next_root(&mut self, after: Option<NodeId>) -> Result<Option<NodeId>, StoreError> {
        MarkSource::next_root(&mut &*self, after)
    }

    fn next_edge(
        &mut self,
        source: NodeId,
        after: Option<NodeId>,
    ) -> Result<Option<NodeId>, StoreError> {
        MarkSource::next_edge(&mut &*self, source, after)
    }
}

impl EphemeronSource for FrozenGraph {
    fn next_ephemeron(
        &mut self,
        guard: NodeId,
        after: Option<EphemeronId>,
    ) -> Result<Option<Ephemeron>, StoreError> {
        EphemeronSource::next_ephemeron(&mut &*self, guard, after)
    }
}

#[cfg(test)]
mod tests;
