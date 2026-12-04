//! Private, disposable SQLite index for graph-bearing WeakMap incidences.
//!
//! This module supplies storage and bounded seeks for a future exhaustive
//! projection builder. It has no path to create a certified source seal.

use std::sync::Arc;

use pigiron_strong_mark::NodeId;
use rusqlite::{params, Connection, Error, ErrorCode, OptionalExtension, Row};

use super::{
    database_error,
    inventory::Meter,
    weak_incidence_pin::{new_meter, work, Binding, Budget, SourcePin, Work},
    StoreError, StoreErrorKind,
};

const SCHEMA: &str = "
CREATE TABLE ephemeron (
    ordinal BLOB PRIMARY KEY CHECK (length(ordinal) = 32),
    owner BLOB NOT NULL CHECK (length(owner) = 32),
    weak_key BLOB NOT NULL CHECK (length(weak_key) = 32),
    target BLOB NOT NULL CHECK (length(target) = 32),
    UNIQUE (owner, weak_key)
) STRICT, WITHOUT ROWID;
CREATE TABLE incidence (
    guard BLOB NOT NULL CHECK (length(guard) = 32),
    ordinal BLOB NOT NULL CHECK (length(ordinal) = 32),
    owner BLOB NOT NULL CHECK (length(owner) = 32),
    weak_key BLOB NOT NULL CHECK (length(weak_key) = 32),
    target BLOB NOT NULL CHECK (length(target) = 32),
    PRIMARY KEY (guard, ordinal),
    CHECK (guard = owner OR guard = weak_key)
) STRICT, WITHOUT ROWID";

const SEEK_FIRST: &str = "SELECT ordinal, owner, weak_key, target FROM incidence
    WHERE guard = ?1 ORDER BY ordinal LIMIT 1";
const SEEK_AFTER: &str = "SELECT ordinal, owner, weak_key, target FROM incidence
    WHERE guard = ?1 AND ordinal > ?2 ORDER BY ordinal LIMIT 1";

const BIND_BYTES: u64 = 65;
const SEEK_BYTES: u64 = 193;
const SEEK_BUDGET: Budget = Budget {
    record_operations: 2,
    logical_bytes: BIND_BYTES + SEEK_BYTES,
};

/// Unsigned ordering is the lexicographic order of the full big-endian bytes.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
struct Ordinal([u8; 32]);

impl Ordinal {
    fn checked_next(mut self) -> Option<Self> {
        for byte in self.0.iter_mut().rev() {
            let (next, carry) = byte.overflowing_add(1);
            *byte = next;
            if !carry {
                return Some(self);
            }
        }
        None
    }

    #[cfg(test)]
    fn from_u64(value: u64) -> Self {
        let mut bytes = [0; 32];
        bytes[24..].copy_from_slice(&value.to_be_bytes());
        Self(bytes)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct IncidenceRow {
    ordinal: Ordinal,
    owner: NodeId,
    key: NodeId,
    target: NodeId,
}

impl IncidenceRow {
    fn read(row: &Row<'_>) -> rusqlite::Result<Self> {
        Ok(Self {
            ordinal: Ordinal(row.get(0)?),
            owner: NodeId(row.get(1)?),
            key: NodeId(row.get(2)?),
            target: NodeId(row.get(3)?),
        })
    }

    fn guards(self) -> impl Iterator<Item = NodeId> {
        std::iter::once(self.owner).chain((self.key != self.owner).then_some(self.key))
    }
}

#[derive(Debug, Eq, PartialEq)]
enum IndexError {
    Stale,
    Unsealed,
    Corrupt,
    Indeterminate,
    Source(StoreError),
}

impl From<StoreError> for IndexError {
    fn from(error: StoreError) -> Self {
        match error.kind {
            StoreErrorKind::Corrupt => Self::Corrupt,
            _ => Self::Source(error),
        }
    }
}

#[derive(Debug, Eq, PartialEq)]
enum IncidenceProgress {
    Deferred,
    Ready(Option<IncidenceRow>),
}

// The exhaustive builder must construct this only after authenticating all
// source ranges, role checks, and the corresponding staged records.
struct Seal;

struct GuardIndex {
    connection: Connection,
    binding: Binding,
    source_instance: Arc<()>,
    seal: Option<Seal>,
    indeterminate: bool,
}

impl GuardIndex {
    fn new(binding: Binding, source: &SourcePin<'_>) -> Result<Self, IndexError> {
        // An empty filename opens a private temporary database that can spill
        // to disk and is deleted when the connection closes.
        let connection = Connection::open("").map_err(database_error)?;
        Self::with_connection(binding, source, connection)
    }

    /// Initialize scratch on a fresh, exclusively owned SQLite connection.
    fn with_connection(
        binding: Binding,
        source: &SourcePin<'_>,
        mut connection: Connection,
    ) -> Result<Self, IndexError> {
        let transaction = connection.transaction().map_err(database_error)?;
        transaction.execute_batch(SCHEMA).map_err(database_error)?;
        transaction.commit().map_err(database_error)?;
        Ok(Self {
            connection,
            binding,
            source_instance: Arc::clone(source.instance()),
            seal: None,
            indeterminate: false,
        })
    }

    /// Stage one graph-bearing row and its distinct guard entries together.
    /// An exact retry performs bounded point checks before accepting the row.
    fn stage(&mut self, row: IncidenceRow) -> Result<(), IndexError> {
        if self.indeterminate {
            return Err(IndexError::Indeterminate);
        }
        if self.seal.is_some() {
            return Err(IndexError::Stale);
        }

        let transaction = self.connection.transaction().map_err(database_error)?;
        let result = Self::stage_row(&transaction, row);
        let finish = if result.is_ok() {
            transaction.commit()
        } else {
            transaction.rollback()
        };
        if finish.is_err() {
            self.indeterminate = true;
            return Err(IndexError::Indeterminate);
        }
        result
    }

    fn stage_row(connection: &Connection, row: IncidenceRow) -> Result<(), IndexError> {
        let ordinal = row.ordinal.0;
        let previous = connection
            .query_row(
                "SELECT ordinal, owner, weak_key, target FROM ephemeron WHERE ordinal = ?1",
                [&ordinal],
                IncidenceRow::read,
            )
            .optional()
            .map_err(database_error)?;
        if let Some(previous) = previous {
            if previous != row {
                return Err(IndexError::Corrupt);
            }
            for guard in row.guards() {
                let copy = connection
                    .query_row(
                        "SELECT ordinal, owner, weak_key, target FROM incidence
                         WHERE guard = ?1 AND ordinal = ?2",
                        params![guard.0, ordinal],
                        IncidenceRow::read,
                    )
                    .optional()
                    .map_err(database_error)?;
                if copy != Some(row) {
                    return Err(IndexError::Corrupt);
                }
            }
            return Ok(());
        }

        connection
            .execute(
                "INSERT INTO ephemeron (ordinal, owner, weak_key, target) VALUES (?1, ?2, ?3, ?4)",
                params![ordinal, row.owner.0, row.key.0, row.target.0],
            )
            .map_err(stage_error)?;
        for guard in row.guards() {
            connection
                .execute(
                    "INSERT INTO incidence (guard, ordinal, owner, weak_key, target)
                     VALUES (?1, ?2, ?3, ?4, ?5)",
                    params![guard.0, ordinal, row.owner.0, row.key.0, row.target.0],
                )
                .map_err(stage_error)?;
        }
        Ok(())
    }

    fn next_incidence(
        &self,
        source: &SourcePin<'_>,
        expected: Binding,
        guard: NodeId,
        after: Option<Ordinal>,
        budget: Budget,
    ) -> (Result<IncidenceProgress, IndexError>, Work) {
        let mut meter = new_meter(budget);
        let result = self.next_incidence_measured(source, expected, guard, after, &mut meter);
        (result, work(&meter))
    }

    fn next_incidence_measured(
        &self,
        source: &SourcePin<'_>,
        expected: Binding,
        guard: NodeId,
        after: Option<Ordinal>,
        meter: &mut Meter,
    ) -> Result<IncidenceProgress, IndexError> {
        let remaining_operations = meter.budget.record_operations - meter.work.record_operations;
        let remaining_bytes = meter.remaining_bytes();
        if remaining_operations == 0 || remaining_bytes == 0 {
            return Ok(IncidenceProgress::Deferred);
        }
        if self.indeterminate {
            return Err(IndexError::Indeterminate);
        }
        if remaining_operations < SEEK_BUDGET.record_operations
            || remaining_bytes < SEEK_BUDGET.logical_bytes
        {
            return Ok(IncidenceProgress::Deferred);
        }

        meter.reserve_probe(BIND_BYTES);
        if expected != self.binding
            || !Arc::ptr_eq(&self.source_instance, source.instance())
            || !source.is_live(expected)
        {
            return Err(IndexError::Stale);
        }
        if self.seal.is_none() {
            return Err(IndexError::Unsealed);
        }

        meter.reserve_probe(SEEK_BYTES);
        self.seek_measured(guard, after, meter)
            .map(IncidenceProgress::Ready)
    }

    fn seek(
        &self,
        guard: NodeId,
        after: Option<Ordinal>,
    ) -> Result<Option<IncidenceRow>, IndexError> {
        let mut meter = new_meter(SEEK_BUDGET);
        self.seek_measured(guard, after, &mut meter)
    }

    fn seek_measured(
        &self,
        guard: NodeId,
        after: Option<Ordinal>,
        meter: &mut Meter,
    ) -> Result<Option<IncidenceRow>, IndexError> {
        let row = match after {
            None => meter.query(&self.connection, SEEK_FIRST, |statement| {
                statement
                    .query_row([guard.0], IncidenceRow::read)
                    .optional()
            })?,
            Some(ordinal) => meter.query(&self.connection, SEEK_AFTER, |statement| {
                statement
                    .query_row(params![guard.0, ordinal.0], IncidenceRow::read)
                    .optional()
            })?,
        };
        if row.is_some_and(|row| guard != row.owner && guard != row.key) {
            return Err(IndexError::Corrupt);
        }
        Ok(row)
    }
}

fn stage_error(error: Error) -> IndexError {
    match error.sqlite_error_code() {
        Some(ErrorCode::ConstraintViolation) => IndexError::Corrupt,
        _ => database_error(error).into(),
    }
}

#[cfg(test)]
mod tests;
