//! Development-only source pin for inspecting the exact layout-4 read view.
//!
//! A trusted embedding owns the source path, passes a fresh binding for each
//! new handle, and retains the handle for the lifetime of that binding.

use rusqlite::{params, types::ValueRef, Connection, OpenFlags};

pub use pigiron_strong_mark::{Binding, Budget, SnapshotId, Work};

use super::{
    connect, database_error,
    inventory::{CommittedRead, Meter},
    mask_pack, Head, InventoryBudget, InventoryPointProgress, Layout, PointKey, SqliteStore,
    StoreError, StoreErrorKind, APPLICATION, META, OUTBOX, WEAK_COLLECTIONS_FORMAT,
    WEAK_COLLECTIONS_LAYOUT, WEAK_MEMBERSHIP, WEAK_TABLES, WEAK_VALUE,
};
use crate::store::is_canonical_frontier;

const HEAD_LENGTHS: &str = "SELECT
    CASE WHEN typeof(version) = 'text' THEN octet_length(version) END,
    CASE WHEN typeof(revision) = 'text' THEN octet_length(revision)
         WHEN revision IS NULL THEN 0 END,
    CASE WHEN typeof(frontier) = 'text' THEN octet_length(frontier) END,
    CASE WHEN typeof(consumer) = 'blob' THEN octet_length(consumer) END
    FROM pigiron_meta WHERE id = 1";
const HEAD_BLOBS: &str = "SELECT CAST(version AS BLOB), CAST(revision AS BLOB),
    CAST(frontier AS BLOB), consumer FROM pigiron_meta WHERE id = 1";
const TABLES: [(&str, &str); 6] = [
    ("pigiron_outbox", OUTBOX),
    ("pigiron_record", WEAK_TABLES.0),
    ("pigiron_collection", WEAK_TABLES.1),
    ("pigiron_set_mask_pack", mask_pack::SCHEMA),
    ("pigiron_weak_membership", WEAK_MEMBERSHIP),
    ("pigiron_weak_value", WEAK_VALUE),
];

/// Exact allowance to open a fresh view and read the encoded head lengths.
pub const PIN_HEAD_LENGTH_PROBE: Budget = Budget {
    record_operations: 6,
    logical_bytes: 3 * 8 + table_probe_bytes("pigiron_meta", META) + 32,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PinProgress {
    Deferred,
    Pinned,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PinError {
    Unsupported,
    Stale,
    Corrupt,
    Source(StoreError),
}

impl From<StoreError> for PinError {
    fn from(error: StoreError) -> Self {
        match error.kind {
            StoreErrorKind::UnsupportedFormat => Self::Unsupported,
            StoreErrorKind::Stale => Self::Stale,
            StoreErrorKind::Corrupt => Self::Corrupt,
            _ => Self::Source(error),
        }
    }
}

enum State {
    Unstarted,
    Tentative(Connection),
    Established(Connection),
    Lost,
}

/// One layout-4 read capability. Dropping the connection ends its transaction.
pub struct SourcePin<'a> {
    source: &'a SqliteStore,
    expected: Head,
    binding: Binding,
    state: State,
}

impl<'a> SourcePin<'a> {
    /// Create an unstarted handle for a fresh embedding-owned binding.
    pub fn new(source: &'a SqliteStore, binding: Binding, expected: Head) -> Self {
        Self {
            source,
            expected,
            binding,
            state: State::Unstarted,
        }
    }

    /// Permanently release this handle and its read transaction.
    pub fn release(&mut self) {
        self.state = State::Lost;
    }

    /// Authenticate the exact checkpoint metadata and existing RegExp proof.
    ///
    /// A fresh attempt can use 19 operations: the length probe prefix, the
    /// encoded head, six remaining table checks, and six RegExp proof probes.
    /// The byte allowance is the length-probe prefix plus the sum of the
    /// four encoded field widths, all remaining schema probes, and the seal
    /// and dirty-range probes. A schema probe costs one byte plus twice the
    /// sum of its schema kind, name and DDL UTF-8 widths. The seal and
    /// dirty-range probes together cost four bytes plus twice the UTF-8
    /// widths of the format, revision and one-byte delimiter. A tentative
    /// retry needs no open.
    pub fn establish_pin(
        &mut self,
        expected: Binding,
        budget: Budget,
    ) -> (Result<PinProgress, PinError>, Work) {
        let mut meter = new_meter(budget);
        let result = self.establish(expected, budget, &mut meter);
        (result, work(&meter))
    }

    fn establish(
        &mut self,
        expected: Binding,
        budget: Budget,
        meter: &mut Meter,
    ) -> Result<PinProgress, PinError> {
        if zero(budget) {
            return Ok(PinProgress::Deferred);
        }
        if expected != self.binding {
            return Err(PinError::Stale);
        }
        match &self.state {
            State::Lost => return Err(PinError::Stale),
            State::Established(connection) => {
                if connection.is_autocommit() {
                    self.release();
                    return Err(PinError::Stale);
                }
                return Ok(PinProgress::Pinned);
            }
            State::Unstarted | State::Tentative(_) => {}
        }
        if self.expected.format_version != WEAK_COLLECTIONS_FORMAT
            || !matches!(self.source.layout, Layout::WeakCollections)
        {
            return Err(PinError::Unsupported);
        }

        if matches!(self.state, State::Unstarted) {
            // Do not retain a deferred transaction before the first SQLite
            // read has selected its snapshot.
            if budget.record_operations < 2 || budget.logical_bytes < 8 {
                return Ok(PinProgress::Deferred);
            }
            assert!(meter.reserve_probe(0));
            let connection = connect(&self.source.path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
            connection.execute_batch("BEGIN").map_err(database_error)?;
            self.state = State::Tentative(connection);
        }
        let State::Tentative(connection) = &self.state else {
            unreachable!("unstarted pin opens a tentative connection");
        };
        if connection.is_autocommit() {
            self.release();
            return Err(PinError::Stale);
        }
        match self.authenticate(connection, meter) {
            Ok(false) => Ok(PinProgress::Deferred),
            Ok(true) => {
                let State::Tentative(connection) = std::mem::replace(&mut self.state, State::Lost)
                else {
                    unreachable!("authentication borrows the tentative connection");
                };
                self.state = State::Established(connection);
                Ok(PinProgress::Pinned)
            }
            Err(error) => {
                self.release();
                Err(error)
            }
        }
    }

    fn authenticate(&self, connection: &Connection, meter: &mut Meter) -> Result<bool, PinError> {
        let Some(application) = read_pragma::<i64>(connection, meter, "PRAGMA application_id")?
        else {
            return Ok(false);
        };
        if application != APPLICATION {
            return Err(PinError::Corrupt);
        }
        let Some(layout) = read_pragma::<i64>(connection, meter, "PRAGMA user_version")? else {
            return Ok(false);
        };
        if layout != WEAK_COLLECTIONS_LAYOUT {
            return Err(PinError::Unsupported);
        }
        if !check_table(connection, meter, "pigiron_meta", META)? {
            return Ok(false);
        }
        let Some(encoding) = read_pragma::<String>(connection, meter, "PRAGMA encoding")? else {
            return Ok(false);
        };
        let encoding = match encoding.as_str() {
            "UTF-8" => Encoding::Utf8,
            "UTF-16le" => Encoding::Utf16(u16::from_le_bytes),
            "UTF-16be" => Encoding::Utf16(u16::from_be_bytes),
            _ => return Err(PinError::Unsupported),
        };
        if !meter.reserve_probe(32) {
            return Ok(false);
        }
        let widths: [Option<u64>; 4] = meter.query(connection, HEAD_LENGTHS, |statement| {
            statement.query_row([], |row| {
                Ok([row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?])
            })
        })?;
        let width = widths
            .into_iter()
            .try_fold(0_u64, |total, width| total.checked_add(width?))
            .ok_or(PinError::Corrupt)?;
        if !meter.reserve_probe(width) {
            return Ok(false);
        }
        self.compare_head(connection, meter, encoding)?;
        for (name, ddl) in TABLES {
            if !check_table(connection, meter, name, ddl)? {
                return Ok(false);
            }
        }
        self.source
            .check_regexp_proof_bounded(connection, &self.expected, meter)
            .map_err(Into::into)
    }

    fn compare_head(
        &self,
        connection: &Connection,
        meter: &mut Meter,
        encoding: Encoding,
    ) -> Result<(), PinError> {
        meter.query(connection, HEAD_BLOBS, |statement| {
            statement.query_row([], |row| {
                let version = row.get_ref(0)?.as_blob()?;
                let revision = row.get_ref(1)?;
                let frontier = row.get_ref(2)?.as_blob()?;
                let consumer = row.get_ref(3)?.as_blob()?;
                if version.is_empty() {
                    return Ok(Err(PinError::Corrupt));
                }
                if !encoding.matches(version, WEAK_COLLECTIONS_FORMAT) {
                    return Ok(Err(PinError::Unsupported));
                }
                let ValueRef::Blob(revision) = revision else {
                    return Ok(Err(PinError::Stale));
                };
                if revision.is_empty() {
                    return Ok(Err(PinError::Corrupt));
                }
                if !encoding.matches(revision, &self.expected.revision)
                    || !encoding.matches(frontier, &self.expected.frontier)
                    || consumer != self.expected.consumer
                {
                    return Ok(Err(PinError::Stale));
                }
                if !is_canonical_frontier(&self.expected.frontier) {
                    return Ok(Err(PinError::Corrupt));
                }
                Ok(Ok(()))
            })
        })?
    }

    /// Read one raw point from the live authenticated view with a body cap.
    pub fn read_point(
        &self,
        expected: Binding,
        point: &PointKey,
        max_bytes: usize,
        budget: Budget,
    ) -> (Result<InventoryPointProgress, PinError>, Work) {
        let mut meter = new_meter(budget);
        let result = if zero(budget) {
            Ok(InventoryPointProgress::Deferred)
        } else {
            self.live_connection(expected).and_then(|connection| {
                CommittedRead {
                    connection,
                    layout: Layout::WeakCollections,
                    meter: &mut meter,
                }
                .read_point(point, Some(max_bytes))
                .map_err(Into::into)
            })
        };
        (result, work(&meter))
    }

    fn live_connection(&self, expected: Binding) -> Result<&Connection, PinError> {
        match &self.state {
            State::Established(connection)
                if expected == self.binding && !connection.is_autocommit() =>
            {
                Ok(connection)
            }
            _ => Err(PinError::Stale),
        }
    }
}

enum Encoding {
    Utf8,
    Utf16(fn([u8; 2]) -> u16),
}

impl Encoding {
    fn matches(&self, bytes: &[u8], expected: &str) -> bool {
        match self {
            Self::Utf8 => bytes == expected.as_bytes(),
            Self::Utf16(unit) => {
                let chunks = bytes.chunks_exact(2);
                chunks.remainder().is_empty()
                    && chunks
                        .map(|pair| unit([pair[0], pair[1]]))
                        .eq(expected.encode_utf16())
            }
        }
    }
}

fn zero(budget: Budget) -> bool {
    budget.record_operations == 0 || budget.logical_bytes == 0
}

fn new_meter(budget: Budget) -> Meter {
    Meter {
        budget: InventoryBudget {
            record_operations: budget.record_operations,
            logical_bytes: budget.logical_bytes,
        },
        work: Default::default(),
    }
}

fn work(meter: &Meter) -> Work {
    Work {
        record_operations: meter.work.record_operations,
        logical_bytes: meter.work.logical_bytes,
    }
}

fn read_pragma<T: rusqlite::types::FromSql>(
    connection: &Connection,
    meter: &mut Meter,
    sql: &str,
) -> Result<Option<T>, StoreError> {
    if !meter.reserve_probe(8) {
        return Ok(None);
    }
    meter
        .query(connection, sql, |statement| {
            statement.query_row([], |row| row.get(0))
        })
        .map(Some)
}

const fn table_probe_bytes(name: &str, ddl: &str) -> u64 {
    1 + 2 * ("table".len() + name.len() + ddl.len()) as u64
}

fn check_table(
    connection: &Connection,
    meter: &mut Meter,
    name: &str,
    ddl: &str,
) -> Result<bool, PinError> {
    if !meter.reserve_probe(table_probe_bytes(name, ddl)) {
        return Ok(false);
    }
    let matches: bool = meter.query_schema(
        connection,
        "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE type = 'table' AND name = ?1
            AND CASE WHEN octet_length(sql) = octet_length(?2) THEN sql = ?2 END)",
        |statement| statement.query_row(params![name, ddl], |row| row.get(0)),
    )?;
    if !matches {
        return Err(PinError::Corrupt);
    }
    Ok(true)
}
