//! Development-only queries for exact layout-4 read views.
//!
//! For a committed pin, a trusted embedding owns the source path, passes a
//! fresh binding for each handle, and retains it for the lifetime of that
//! binding. Staged queries borrow a live writer group.

use std::sync::Arc;

use rusqlite::{params, types::ValueRef, Connection, OpenFlags, OptionalExtension};

pub use crate::store::gc_queries::{
    Binding, Budget, PinError, PinProgress, SnapshotId, WeakPoint, WeakPointProgress, WeakPrefix,
    Work,
};

use crate::store::gc_queries::{
    check_cursor, check_framed_point, check_widths, decode_weak_key, zero, WeakPointSource,
    MAX_WEAK_KEY, MIN_WEAK_KEY,
};

use super::{
    connect, database_error,
    inventory::{CommittedRead, Meter},
    mask_pack, Head, InventoryBudget, InventoryPointProgress, InventoryWork, Layout, PointKey,
    SqliteGroup, SqliteStore, StoreError, APPLICATION, META, OUTBOX, WEAK_COLLECTIONS_FORMAT,
    WEAK_COLLECTIONS_LAYOUT, WEAK_MEMBERSHIP, WEAK_TABLES, WEAK_VALUE,
};
use crate::{heap::weak, store::is_canonical_frontier};

mod roles;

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
    instance: Arc<()>,
}

impl<'a> SourcePin<'a> {
    /// Create an unstarted handle for a fresh embedding-owned binding.
    pub fn new(source: &'a SqliteStore, binding: Binding, expected: Head) -> Self {
        Self {
            source,
            expected,
            binding,
            state: State::Unstarted,
            instance: Arc::new(()),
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
            self.live_connection(expected)
                .and_then(|connection| read_point(connection, point, max_bytes, &mut meter))
        };
        (result, work(&meter))
    }

    /// Check the least weak point in this range strictly after a full key.
    ///
    /// The caller retains its position until the point and any subsequent
    /// owner and identity probes succeed. This checks encodings and
    /// reciprocal frames, without authenticating referents or their roles.
    ///
    /// A grant of two operations and 131,380 bytes covers the largest valid
    /// point: two seek lengths, the candidate key and frame, a companion
    /// length and address, and the maximum payload.
    pub fn next_weak_point(
        &self,
        expected: Binding,
        prefix: WeakPrefix,
        after: Option<&[u8]>,
        budget: Budget,
    ) -> (Result<WeakPointProgress, PinError>, Work) {
        let (result, measured) = self.next_weak_point_measured(expected, prefix, after, budget);
        (
            result,
            Work {
                record_operations: measured.record_operations,
                logical_bytes: measured.logical_bytes,
            },
        )
    }

    /// The same bounded seek with SQLite statement counters from the pin's
    /// connection. These observe VM work, not pager reads or page visits.
    pub fn next_weak_point_measured(
        &self,
        expected: Binding,
        prefix: WeakPrefix,
        after: Option<&[u8]>,
        budget: Budget,
    ) -> (Result<WeakPointProgress, PinError>, InventoryWork) {
        let mut meter = new_meter(budget);
        let result = if zero(budget) {
            Ok(WeakPointProgress::Deferred)
        } else {
            self.live_connection(expected).and_then(|connection| {
                next_weak_point(connection, prefix, after, &mut meter, false)
            })
        };
        (result, meter.work)
    }

    pub(super) fn instance(&self) -> &Arc<()> {
        &self.instance
    }

    pub(super) fn is_live(&self, expected: Binding) -> bool {
        self.live_connection(expected).is_ok()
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

/// A read-only borrow of one quiescent layout-4 writer group, including its
/// private staged records. The group cannot be changed while this view or
/// a range borrowed from it is in use.
pub struct StagedWeakRead<'group> {
    connection: &'group Connection,
}

impl SqliteGroup<'_> {
    /// Query the group's exact pre-delivery state on its existing transaction.
    /// Opening requires the weak-collections format and a live group between
    /// deliveries.
    pub fn staged_weak_read(&self) -> Result<StagedWeakRead<'_>, PinError> {
        if self.format != WEAK_COLLECTIONS_FORMAT
            || !matches!(self.store.layout, Layout::WeakCollections)
        {
            return Err(PinError::Unsupported);
        }
        if self.delivery.is_some() {
            return Err(PinError::Stale);
        }
        let connection = live_staged_connection(self.connection.as_ref().ok_or(PinError::Stale)?)?;
        Ok(StagedWeakRead { connection })
    }
}

impl StagedWeakRead<'_> {
    /// Start an indexed scan of one weak range in this view.
    pub fn weak_range(&self, prefix: WeakPrefix) -> StagedWeakRange<'_> {
        StagedWeakRange {
            connection: self.connection,
            prefix,
            after: None,
        }
    }

    /// Read one raw point from the staged view with a body cap.
    pub fn read_point(
        &self,
        point: &PointKey,
        max_bytes: usize,
        budget: Budget,
    ) -> (Result<InventoryPointProgress, PinError>, Work) {
        let mut meter = new_meter(budget);
        let result = if zero(budget) {
            Ok(InventoryPointProgress::Deferred)
        } else {
            live_staged_connection(self.connection)
                .and_then(|connection| read_point(connection, point, max_bytes, &mut meter))
        };
        (result, work(&meter))
    }
}

/// An indexed scan with a private resume position tied to this view and prefix.
pub struct StagedWeakRange<'view> {
    connection: &'view Connection,
    prefix: WeakPrefix,
    after: Option<Vec<u8>>,
}

impl StagedWeakRange<'_> {
    /// Return the least remaining weak point and advance on a successful point.
    /// Deferred or failed probes retain the previous position.
    #[allow(clippy::should_implement_trait)]
    pub fn next(&mut self, budget: Budget) -> (Result<WeakPointProgress, PinError>, Work) {
        let (result, measured) = self.next_measured(budget);
        (
            result,
            Work {
                record_operations: measured.record_operations,
                logical_bytes: measured.logical_bytes,
            },
        )
    }

    /// The same bounded seek with SQLite statement counters.
    pub fn next_measured(
        &mut self,
        budget: Budget,
    ) -> (Result<WeakPointProgress, PinError>, InventoryWork) {
        let mut meter = new_meter(budget);
        let result = if zero(budget) {
            Ok(WeakPointProgress::Deferred)
        } else {
            live_staged_connection(self.connection).and_then(|connection| {
                next_weak_point(
                    connection,
                    self.prefix,
                    self.after.as_deref(),
                    &mut meter,
                    false,
                )
            })
        };
        if let Ok(WeakPointProgress::Point(point)) = &result {
            self.after = Some(point.key.clone());
        }
        (result, meter.work)
    }
}

fn live_staged_connection(connection: &Connection) -> Result<&Connection, PinError> {
    if connection.is_autocommit() {
        return Err(PinError::Stale);
    }
    Ok(connection)
}

fn read_point(
    connection: &Connection,
    point: &PointKey,
    max_bytes: usize,
    meter: &mut Meter,
) -> Result<InventoryPointProgress, PinError> {
    CommittedRead {
        connection,
        layout: Layout::WeakCollections,
        meter,
    }
    .read_point(point, Some(max_bytes))
    .map_err(Into::into)
}

impl WeakPointSource for SourcePin<'_> {
    fn establish_pin(
        &mut self,
        expected: Binding,
        budget: Budget,
    ) -> (Result<PinProgress, PinError>, Work) {
        SourcePin::establish_pin(self, expected, budget)
    }

    fn next_weak_point(
        &self,
        expected: Binding,
        prefix: WeakPrefix,
        after: Option<&[u8]>,
        budget: Budget,
    ) -> (Result<WeakPointProgress, PinError>, Work) {
        SourcePin::next_weak_point(self, expected, prefix, after, budget)
    }

    fn release(&mut self) {
        SourcePin::release(self);
    }
}

// The seek selects the least row even if its lengths are out of range.
// Guarding the projected columns keeps unfunded or malformed fields out of
// the application. On the reverse pass its payload column is always NULL.
macro_rules! weak_seek {
    ($table:literal, $lower_bound:literal) => {
        concat!(
            "SELECT octet_length(key), octet_length(value),
                    CASE WHEN ",
            weak_transfer_guard!(),
            " THEN key END,
                    CASE WHEN ?6 AND ",
            weak_transfer_guard!(),
            " THEN value END
             FROM ",
            $table,
            " WHERE space = 1 AND key ",
            $lower_bound,
            " ?1 AND key < ?2 ORDER BY key LIMIT 1"
        )
    };
}

macro_rules! weak_transfer_guard {
    () => {
        "octet_length(key) BETWEEN ?7 AND ?8
         AND octet_length(value) BETWEEN ?3 AND ?4
         AND octet_length(key) + CASE WHEN ?6 THEN octet_length(value) ELSE 0 END <= ?5"
    };
}

fn weak_seek_sql(prefix: WeakPrefix, resuming: bool) -> &'static str {
    match (prefix, resuming) {
        (WeakPrefix::MapValue, false) => weak_seek!("pigiron_weak_value", ">="),
        (WeakPrefix::MapValue, true) => weak_seek!("pigiron_weak_value", ">"),
        (_, false) => weak_seek!("pigiron_weak_membership", ">="),
        (_, true) => weak_seek!("pigiron_weak_membership", ">"),
    }
}

type Candidate = (usize, usize, Option<Vec<u8>>, Option<Vec<u8>>);

fn next_weak_point(
    connection: &Connection,
    prefix: WeakPrefix,
    after: Option<&[u8]>,
    meter: &mut Meter,
    verify_roles: bool,
) -> Result<WeakPointProgress, PinError> {
    let lower = [prefix.byte()];
    let upper = [prefix.byte() + 1];
    check_cursor(prefix, after)?;
    if !meter.reserve_probe(16) {
        return Ok(WeakPointProgress::Deferred);
    }
    // The validated cursor itself supplies the stricter lower bound when
    // resuming. SQLite can seek directly past it using the primary key.
    let (minimum, maximum) = prefix.body_bounds();
    let transfer_body = prefix != WeakPrefix::MapValue;
    let remaining = i64::try_from(meter.remaining_bytes()).unwrap_or(i64::MAX);
    let selected: Option<Candidate> = meter.query(
        connection,
        weak_seek_sql(prefix, after.is_some()),
        |statement| {
            statement
                .query_row(
                    params![
                        after.unwrap_or(&lower),
                        upper.as_slice(),
                        minimum,
                        maximum,
                        remaining,
                        transfer_body,
                        MIN_WEAK_KEY,
                        MAX_WEAK_KEY,
                    ],
                    |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
                )
                .optional()
        },
    )?;
    let Some((key_width, body_width, key, body)) = selected else {
        return Ok(WeakPointProgress::End);
    };
    check_widths(prefix, key_width, body_width)?;
    let Some(key) = key else {
        return Ok(WeakPointProgress::Deferred);
    };
    meter.work.logical_bytes += key_width as u64 + body.as_ref().map_or(0, |v| v.len() as u64);
    let (owner, identity) = decode_weak_key(&key)?;
    if verify_roles && !roles::check_key(connection, prefix, owner, identity, meter)? {
        return Ok(WeakPointProgress::Deferred);
    }
    let (progress, value) =
        check_framed_point(prefix, key, body_width, body.as_deref(), |key, width| {
            exact_companion(connection, key, width, meter)
        })?;
    if let Some(value) = value {
        if verify_roles && !roles::check_payload(connection, value, meter)? {
            return Ok(WeakPointProgress::Deferred);
        }
    }
    Ok(progress)
}

fn exact_companion(
    connection: &Connection,
    key: &[u8],
    width: usize,
    meter: &mut Meter,
) -> Result<Option<Vec<u8>>, PinError> {
    if !meter.reserve_probe(9 + key.len() as u64) {
        return Ok(None);
    }
    const COMPANION: (&str, &str) = (
        "SELECT octet_length(value),
                CASE WHEN octet_length(value) = ?2 AND ?3 THEN value END
         FROM pigiron_weak_membership WHERE space = 1 AND key = ?1",
        "SELECT octet_length(value),
                CASE WHEN octet_length(value) = ?2 AND ?3 THEN value END
         FROM pigiron_weak_value WHERE space = 1 AND key = ?1",
    );
    let sql = match key[0] {
        weak::MAP_MEMBERSHIP => COMPANION.0,
        weak::MAP_VALUE => COMPANION.1,
        _ => unreachable!("only WeakMap entries have a companion"),
    };
    let funded = width as u64 <= meter.remaining_bytes();
    let selected: Option<(usize, Option<Vec<u8>>)> = meter.query(connection, sql, |statement| {
        statement
            .query_row(params![key, width, funded], |row| {
                Ok((row.get(0)?, row.get(1)?))
            })
            .optional()
    })?;
    match selected {
        Some((actual, body)) if actual == width => {
            if let Some(body) = &body {
                meter.work.logical_bytes += body.len() as u64;
            }
            Ok(body)
        }
        _ => Err(PinError::Corrupt),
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

pub(super) fn new_meter(budget: Budget) -> Meter {
    Meter {
        budget: InventoryBudget {
            record_operations: budget.record_operations,
            logical_bytes: budget.logical_bytes,
        },
        work: Default::default(),
    }
}

pub(super) fn work(meter: &Meter) -> Work {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn weak_ranges_seek_both_primary_key_columns() {
        let connection = Connection::open_in_memory().unwrap();
        connection.execute_batch(WEAK_MEMBERSHIP).unwrap();
        connection.execute_batch(WEAK_VALUE).unwrap();
        for prefix in [
            WeakPrefix::MapMembership,
            WeakPrefix::MapValue,
            WeakPrefix::SetMembership,
        ] {
            for (resuming, seek) in [(false, "SeekGE"), (true, "SeekGT")] {
                let sql = format!("EXPLAIN {}", weak_seek_sql(prefix, resuming));
                let (minimum, maximum) = prefix.body_bounds();
                let lower = [prefix.byte()];
                let upper = [prefix.byte() + 1];
                let mut statement = connection.prepare(&sql).unwrap();
                let opcodes = statement
                    .query_map(
                        params![
                            lower.as_slice(),
                            upper.as_slice(),
                            minimum,
                            maximum,
                            1024,
                            prefix != WeakPrefix::MapValue,
                            MIN_WEAK_KEY,
                            MAX_WEAK_KEY,
                        ],
                        |row| Ok((row.get::<_, String>(1)?, row.get::<_, Option<String>>(5)?)),
                    )
                    .unwrap()
                    .collect::<rusqlite::Result<Vec<_>>>()
                    .unwrap();
                for expected in [seek, "IdxGE"] {
                    assert!(
                        opcodes.iter().any(|(opcode, fields)| {
                            opcode == expected && fields.as_deref() == Some("2")
                        }),
                        "{opcodes:?}"
                    );
                }
                assert!(
                    opcodes.iter().all(|(opcode, _)| !matches!(
                        opcode.as_str(),
                        "Rewind" | "Sort" | "OpenAutoindex" | "SorterOpen"
                    )),
                    "{opcodes:?}"
                );
            }
        }
    }
}
