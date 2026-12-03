//! Private durable staging for one source's plain format 16 inventory.

use std::path::{Path, PathBuf};

use rusqlite::{params, types::ValueRef, Connection, OptionalExtension, TransactionBehavior};

use crate::compiler::ScriptProfile;
use crate::heap::projection::{
    projection_async_frame_slot, projection_named_root_name, projection_property_key,
    ProjectionDescriptorKind, ProjectionEdge, ProjectionFact, MAX_PROJECTION_EDGES,
    MAX_PROJECTION_REFERENCE_BYTES,
};
use crate::heap::{decode_value_for_profile, encode_value, encoded_value_width, ObjectId, Value};
use crate::store::OBJECT_METHODS_FORMAT;

use super::ProjectionError;

use super::super::{
    database_error, mark, problem, Head, InventorySourceId, PointKey, Space, StoreError,
    StoreErrorKind,
};

const APPLICATION: u32 = 0x5049_4750; // PIGP
const VERSION: u32 = 2;
const ASYNC_FRAME_SLOT: u8 = 9;
const STATE: &str = "CREATE TABLE projection_state (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    source_path BLOB NOT NULL,
    source BLOB NOT NULL CHECK (length(source) = 32),
    version TEXT NOT NULL CHECK (version = '16'),
    revision TEXT NOT NULL CHECK (revision <> ''),
    frontier TEXT NOT NULL,
    consumer BLOB NOT NULL,
    phase INTEGER NOT NULL DEFAULT 0 CHECK (phase BETWEEN 0 AND 2),
    bookmark BLOB,
    CHECK ((phase = 1) = (bookmark IS NOT NULL)),
    CHECK (length(bookmark) > 0)
) STRICT";
const FACTS: &str = "CREATE TABLE projection_fact (
    space INTEGER NOT NULL CHECK (space BETWEEN 0 AND 4),
    key BLOB NOT NULL,
    kind INTEGER NOT NULL CHECK (kind BETWEEN 0 AND 9),
    owner BLOB CHECK (length(owner) = 8),
    edge0 BLOB,
    edge1 BLOB,
    edge2 BLOB,
    record BLOB,
    PRIMARY KEY (space, key),
    CHECK ((kind BETWEEN 2 AND 8) = (owner IS NOT NULL)),
    CHECK ((kind = 9) = (record IS NOT NULL)),
    CHECK (kind NOT IN (0, 2, 9) OR edge0 IS NULL),
    CHECK (edge1 IS NULL OR edge0 IS NOT NULL),
    CHECK (edge2 IS NULL OR edge1 IS NOT NULL)
) WITHOUT ROWID, STRICT";
const BLOCKERS: &str =
    "CREATE INDEX projection_blocker ON projection_fact (space, key) WHERE kind IN (0, 9)";

/// The persisted exclusive inventory position, independent of semantic coverage.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ProjectionPosition {
    Start,
    Bookmark(Vec<u8>),
    Complete,
}

impl ProjectionPosition {
    fn fields(&self) -> (u8, Option<&[u8]>) {
        match self {
            Self::Start => (0, None),
            Self::Bookmark(bytes) => (1, Some(bytes)),
            Self::Complete => (2, None),
        }
    }

    pub(super) fn logical_bytes(&self) -> usize {
        let (_, bookmark) = self.fields();
        1 + bookmark.map_or(0, <[u8]>::len)
    }
}

/// Dedicated SQLite scratch database with a binding to one committed native head.
///
/// Keep its path stable while open and use the same source path and lineage
/// token as the native inventory. The workspace never writes that source.
pub struct ProjectionWorkspace {
    connection: Connection,
    source_path: PathBuf,
    source: InventorySourceId,
    head: Head,
    uncertain: bool,
}

impl ProjectionWorkspace {
    /// Make a private workspace at a new path. An existing file is preserved.
    pub fn initialize(
        path: impl AsRef<Path>,
        source_path: impl AsRef<Path>,
        source: InventorySourceId,
        head: &Head,
    ) -> Result<Self, StoreError> {
        let path = path.as_ref();
        let source_path = absolute_source_path(source_path)?;
        check_format(head)?;
        mark::initialize_workspace(path, APPLICATION, VERSION, |tx| {
            for definition in [STATE, FACTS, BLOCKERS] {
                tx.execute_batch(definition).map_err(database_error)?;
            }
            tx.execute(
                "INSERT INTO projection_state (id, source_path, source, version, revision, frontier, consumer)
                 VALUES (1, ?1, ?2, ?3, ?4, ?5, ?6)",
                params![
                    source_path.as_os_str().as_encoded_bytes(),
                    source.0,
                    head.format_version,
                    head.revision,
                    head.frontier,
                    head.consumer,
                ],
            )
            .map_err(database_error)?;
            Ok(())
        })?;
        Self::open(path, source_path, source, head)
    }

    /// Reopen an exact workspace schema and binding, without scanning its facts.
    pub fn open(
        path: impl AsRef<Path>,
        source_path: impl AsRef<Path>,
        source: InventorySourceId,
        head: &Head,
    ) -> Result<Self, StoreError> {
        let path = path.as_ref();
        let source_path = absolute_source_path(source_path)?;
        check_format(head)?;
        if !mark::has_application(path, APPLICATION)? {
            return Err(wrong_schema());
        }
        let connection = mark::writer(path)?;
        let tx = connection.unchecked_transaction().map_err(database_error)?;
        check_schema(&tx)?;
        let matches: bool = tx
            .query_row(
                "SELECT source_path = ?1 AND source = ?2 AND version = ?3 AND revision = ?4
                        AND frontier = ?5 AND consumer = ?6
                 FROM projection_state WHERE id = 1",
                params![
                    source_path.as_os_str().as_encoded_bytes(),
                    source.0,
                    head.format_version,
                    head.revision,
                    head.frontier,
                    head.consumer,
                ],
                |row| row.get(0),
            )
            .optional()
            .map_err(database_error)?
            .ok_or_else(corrupt)?;
        if !matches {
            return Err(stale());
        }
        tx.commit().map_err(database_error)?;
        Ok(Self {
            connection,
            source_path,
            source,
            head: head.clone(),
            uncertain: false,
        })
    }

    pub(super) fn check_binding(
        &self,
        source_path: &Path,
        source: InventorySourceId,
        head: &Head,
    ) -> Result<(), ProjectionError> {
        self.check_installable()?;
        if self.source_path.as_os_str() != source_path.as_os_str()
            || self.source != source
            || self.head != *head
        {
            return Err(stale().into());
        }
        Ok(())
    }

    pub(super) fn position_size(&self) -> Result<usize, StoreError> {
        self.check_usable()?;
        self.connection
            .query_row(
                "SELECT 1 + coalesce(length(bookmark), 0) FROM projection_state WHERE id = 1",
                [],
                |row| row.get(0),
            )
            .optional()
            .map_err(database_error)?
            .ok_or_else(corrupt)
    }

    pub(super) fn position(
        &self,
        max_bytes: usize,
    ) -> Result<Option<ProjectionPosition>, StoreError> {
        self.check_usable()?;
        let max_bytes = i64::try_from(max_bytes).unwrap_or(i64::MAX);
        let raw_position: Option<(u8, Option<Vec<u8>>)> = self
            .connection
            .query_row(
                "SELECT phase, bookmark FROM projection_state
                 WHERE id = 1 AND 1 + coalesce(length(bookmark), 0) <= ?1",
                [max_bytes],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()
            .map_err(database_error)?;
        match raw_position {
            None => Ok(None),
            Some((0, None)) => Ok(Some(ProjectionPosition::Start)),
            Some((1, Some(bytes))) if !bytes.is_empty() => {
                Ok(Some(ProjectionPosition::Bookmark(bytes)))
            }
            Some((2, None)) => Ok(Some(ProjectionPosition::Complete)),
            _ => Err(corrupt()),
        }
    }

    pub(super) fn install(
        &mut self,
        old: &ProjectionPosition,
        next: &ProjectionPosition,
        point: Option<(&PointKey, &ProjectionFact)>,
    ) -> Result<(), ProjectionError> {
        self.check_installable()?;
        if old == next
            || *old == ProjectionPosition::Complete
            || *next == ProjectionPosition::Start
            || (point.is_some() && *next == ProjectionPosition::Complete)
        {
            return Err(corrupt().into());
        }
        let (old_phase, old_bookmark) = old.fields();
        let (next_phase, next_bookmark) = next.fields();
        let tx = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(database_error)?;
        let update = (|| {
            let changed = tx
                .execute(
                    "UPDATE projection_state SET phase = ?1, bookmark = ?2
                     WHERE id = 1 AND phase = ?3
                       AND CASE WHEN length(bookmark) IS length(?4)
                                THEN bookmark IS ?4 ELSE 0 END",
                    params![next_phase, next_bookmark, old_phase, old_bookmark],
                )
                .map_err(database_error)?;
            if changed != 1 {
                return Err(problem(
                    StoreErrorKind::Conflict,
                    "projection position has advanced",
                ));
            }
            if let Some((key, fact)) = point {
                write_fact(&tx, key, fact)?;
            }
            Ok(())
        })();
        if let Err(error) = update {
            if !tx.is_autocommit() {
                if let Err(rollback) = tx.rollback() {
                    self.uncertain = true;
                    return Err(ProjectionError::OutcomeUnknown(database_error(rollback)));
                }
            }
            return Err(error.into());
        }

        // Drop/rollback can settle an interrupted transaction. A reported commit
        // error still requires reopening to establish the durable position.
        if let Err(error) = tx.commit() {
            self.uncertain = true;
            return Err(ProjectionError::OutcomeUnknown(database_error(error)));
        }
        Ok(())
    }

    /// Read the fact keyed by its original namespace and key, if it has been staged.
    pub fn staged_fact(&self, point: &PointKey) -> Result<Option<ProjectionFact>, StoreError> {
        self.check_usable()?;
        let mut statement = self
            .connection
            .prepare(
                "SELECT kind, owner, edge0, edge1, edge2, record
             FROM projection_fact WHERE space = ?1 AND key = ?2",
            )
            .map_err(database_error)?;
        let mut rows = statement
            .query(params![point.space as u8, point.key])
            .map_err(database_error)?;
        rows.next()
            .map_err(database_error)?
            .map(|row| read_fact(row, point))
            .transpose()
    }

    /// Read the first recorded coverage blocker in original typed-key order.
    pub fn first_blocker(&self) -> Result<Option<PointKey>, StoreError> {
        self.check_usable()?;
        let row: Option<(u8, Vec<u8>)> = self
            .connection
            .query_row(
                "SELECT space, key FROM projection_fact WHERE kind IN (0, 9) ORDER BY space, key LIMIT 1",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()
            .map_err(database_error)?;
        row.map(|(space, key)| {
            let space = match space {
                0 => Space::Root,
                1 => Space::Heap,
                2 => Space::Code,
                3 => Space::Execution,
                4 => Space::Allocation,
                _ => return Err(corrupt()),
            };
            Ok(PointKey { space, key })
        })
        .transpose()
    }

    fn check_installable(&self) -> Result<(), ProjectionError> {
        self.check_usable().map_err(ProjectionError::OutcomeUnknown)
    }

    fn check_usable(&self) -> Result<(), StoreError> {
        if self.uncertain || !self.connection.is_autocommit() {
            return Err(problem(
                StoreErrorKind::Storage,
                "reopen projection workspace to verify its position",
            ));
        }
        Ok(())
    }
}

pub(super) fn install_bytes(
    old: &ProjectionPosition,
    next: &ProjectionPosition,
    point: Option<(&PointKey, &ProjectionFact)>,
) -> usize {
    let point_bytes = point.map_or(0, |(key, fact)| {
        let (_, owner, edges) = fact_fields(fact);
        // Charge the typed key for the uniqueness lookup and the insertion.
        4 + 2 * key.key.len()
            + owner.map_or(0, |owner| owner.len())
            + slot_record(fact).map_or(0, <[u8]>::len)
            + edges
                .iter()
                .map(|edge| encoded_value_width(&edge_value(edge)))
                .sum::<usize>()
    });
    old.logical_bytes() + next.logical_bytes() + point_bytes
}

fn edge_value(edge: &ProjectionEdge) -> Value {
    match *edge {
        ProjectionEdge::Object(identity) => Value::Object(identity),
        ProjectionEdge::Endowment { identity, tag } => {
            Value::Native(crate::heap::Native::ByteOut { identity, tag })
        }
        ProjectionEdge::Intrinsic(native) => Value::Native(native),
        ProjectionEdge::WellKnownSymbol(symbol) => Value::Symbol(symbol),
    }
}

fn fact_fields(fact: &ProjectionFact) -> (u8, Option<[u8; 8]>, &[ProjectionEdge]) {
    match fact {
        ProjectionFact::CoverageBlocker => (0, None, &[]),
        ProjectionFact::NamedRoot { edges, .. } => (1, None, edges),
        ProjectionFact::OrdinaryObject { owner } => (2, Some(owner.to_bytes()), &[]),
        ProjectionFact::AsyncFrameSlot { .. } => (ASYNC_FRAME_SLOT, None, &[]),
        ProjectionFact::Prototype { owner, edges } => (3, Some(owner.to_bytes()), edges),
        ProjectionFact::Property {
            owner, kind, edges, ..
        } => {
            let kind = match kind {
                ProjectionDescriptorKind::Data => 4,
                ProjectionDescriptorKind::Accessor { getter, setter } => {
                    5 + 2 * u8::from(*getter) + u8::from(*setter)
                }
            };
            (kind, Some(owner.to_bytes()), edges)
        }
    }
}

fn slot_record(fact: &ProjectionFact) -> Option<&[u8]> {
    match fact {
        ProjectionFact::AsyncFrameSlot { record, .. } => Some(record),
        _ => None,
    }
}

fn write_fact(
    connection: &Connection,
    point: &PointKey,
    fact: &ProjectionFact,
) -> Result<(), StoreError> {
    let (kind, owner, edges) = fact_fields(fact);
    if edges.len() > MAX_PROJECTION_EDGES {
        return Err(corrupt());
    }
    let encoded_edge = |index: usize| edges.get(index).map(|edge| encode_value(&edge_value(edge)));
    connection
        .execute(
            "INSERT INTO projection_fact (space, key, kind, owner, edge0, edge1, edge2, record)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                point.space as u8,
                point.key,
                kind,
                owner,
                encoded_edge(0),
                encoded_edge(1),
                encoded_edge(2),
                slot_record(fact),
            ],
        )
        .map_err(database_error)?;
    Ok(())
}

fn read_fact(row: &rusqlite::Row<'_>, point: &PointKey) -> Result<ProjectionFact, StoreError> {
    let kind: u8 = row.get(0).map_err(database_error)?;
    if kind == ASYNC_FRAME_SLOT {
        let ValueRef::Blob(record) = row.get_ref(5).map_err(database_error)? else {
            return Err(corrupt());
        };
        return projection_async_frame_slot(point, record)?.ok_or_else(corrupt);
    }
    let read_owner = || {
        let owner: [u8; 8] = row.get(1).map_err(database_error)?;
        ObjectId::read(&owner)
    };
    let mut edges = Vec::new();
    for column in 2..2 + MAX_PROJECTION_EDGES {
        let encoded = match row.get_ref(column).map_err(database_error)? {
            ValueRef::Null => break,
            ValueRef::Blob(encoded) if encoded.len() <= MAX_PROJECTION_REFERENCE_BYTES => encoded,
            _ => return Err(corrupt()),
        };
        let edge = match decode_value_for_profile(encoded, ScriptProfile::ObjectMethods)? {
            Value::Object(identity) => ProjectionEdge::Object(identity),
            Value::Native(crate::heap::Native::ByteOut { identity, tag }) => {
                ProjectionEdge::Endowment { identity, tag }
            }
            Value::Native(native) => ProjectionEdge::Intrinsic(native),
            Value::Symbol(symbol) => ProjectionEdge::WellKnownSymbol(symbol),
            _ => return Err(corrupt()),
        };
        edges.push(edge);
    }
    Ok(match kind {
        0 if edges.is_empty() => ProjectionFact::CoverageBlocker,
        1 => ProjectionFact::NamedRoot {
            name: projection_named_root_name(point)?,
            edges,
        },
        2 if edges.is_empty() => ProjectionFact::OrdinaryObject {
            owner: read_owner()?,
        },
        3 => ProjectionFact::Prototype {
            owner: read_owner()?,
            edges,
        },
        4..=8 => {
            let key = projection_property_key(point)?;
            let kind = if kind == 4 {
                ProjectionDescriptorKind::Data
            } else {
                let roles = kind - 5;
                ProjectionDescriptorKind::Accessor {
                    getter: roles & 2 != 0,
                    setter: roles & 1 != 0,
                }
            };
            ProjectionFact::Property {
                owner: read_owner()?,
                key,
                kind,
                edges,
            }
        }
        _ => return Err(corrupt()),
    })
}

fn absolute_source_path(path: impl AsRef<Path>) -> Result<PathBuf, StoreError> {
    std::path::absolute(path).map_err(|error| problem(StoreErrorKind::Storage, error.to_string()))
}

fn check_format(head: &Head) -> Result<(), StoreError> {
    if head.format_version != OBJECT_METHODS_FORMAT {
        return Err(wrong_schema());
    }
    Ok(())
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
    if application == APPLICATION && version == 1 {
        return Err(problem(
            StoreErrorKind::UnsupportedFormat,
            "native projection workspace version 1 requires rebuilding from the start",
        ));
    }
    if application != APPLICATION || version != VERSION || journal != "delete" {
        return Err(wrong_schema());
    }
    let mut catalog = connection
        .prepare("SELECT type, name, sql FROM sqlite_schema LIMIT 4")
        .map_err(database_error)?;
    let mut rows = catalog.query([]).map_err(database_error)?;
    let mut count = 0;
    while let Some(row) = rows.next().map_err(database_error)? {
        let kind: String = row.get(0).map_err(database_error)?;
        let name: String = row.get(1).map_err(database_error)?;
        let sql: Option<String> = row.get(2).map_err(database_error)?;
        let expected = match (kind.as_str(), name.as_str()) {
            ("table", "projection_state") => STATE,
            ("table", "projection_fact") => FACTS,
            ("index", "projection_blocker") => BLOCKERS,
            _ => return Err(wrong_schema()),
        };
        if sql.as_deref() != Some(expected) {
            return Err(wrong_schema());
        }
        count += 1;
    }
    if count != 3 {
        return Err(wrong_schema());
    }
    Ok(())
}

fn wrong_schema() -> StoreError {
    problem(
        StoreErrorKind::UnsupportedFormat,
        "incompatible native projection workspace schema",
    )
}
fn stale() -> StoreError {
    problem(
        StoreErrorKind::Stale,
        "source disagrees with native projection workspace binding",
    )
}
fn corrupt() -> StoreError {
    problem(
        StoreErrorKind::Corrupt,
        "invalid native projection workspace state",
    )
}
#[cfg(test)]
mod tests;
