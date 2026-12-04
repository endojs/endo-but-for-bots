//! Bounded inventory of authoritative native checkpoint points.

use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use rusqlite::{params, Connection, OptionalExtension, Statement, StatementStatus};

use super::{
    database_error, incompatible_format, problem, Head, Layout, PointKey, PointTable, Space,
    SqliteStore, StoreError, StoreErrorKind, OBJECT_METHODS_FORMAT,
};

pub(super) mod bookmark;
pub use bookmark::{InventoryBookmarkProgress, InventoryBookmarkStep, InventorySourceId};

#[cfg(feature = "conformance-cli")]
mod rowid;
#[cfg(feature = "conformance-cli")]
pub use rowid::{RowidInventoryCursor, RowidInventoryProgress, RowidInventoryStep};

/// The two independent limits on a single inventory step.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct InventoryBudget {
    pub record_operations: u64,
    pub logical_bytes: u64,
}

/// Work observed during one inventory step, including unsuccessful probes.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct InventoryWork {
    pub record_operations: u64,
    pub logical_bytes: u64,
    pub vm_steps: u64,
    pub fullscan_steps: u64,
    /// Full-scan steps in SQLite catalog admission checks only.
    pub schema_fullscan_steps: u64,
    pub sorts: u64,
    pub autoindex_rows: u64,
}

/// Exclusive position in the inventory of one committed database revision.
pub struct InventoryCursor {
    path: Arc<PathBuf>,
    revision: String,
    layout: Option<bookmark::BookmarkLayout>,
    table: PointTable,
    space: Space,
    after: Option<PointKey>,
}

impl InventoryCursor {
    /// The point consumed by this step, if the step returned a point.
    pub fn key(&self) -> Option<&PointKey> {
        self.after.as_ref()
    }
}

/// Progress through point storage only. Exhaustion conveys no liveness proof.
pub enum InventoryProgress {
    Deferred,
    Point {
        cursor: InventoryCursor,
        value: Vec<u8>,
    },
    RangeBoundary(InventoryCursor),
    Exhausted,
}

/// The step's outcome and its work, including work before errors.
pub struct InventoryStep {
    pub progress: Result<InventoryProgress, StoreError>,
    pub work: InventoryWork,
}

/// Outcome of a bounded exact lookup in the committed point inventory.
#[derive(Debug, Eq, PartialEq)]
pub enum InventoryPointProgress {
    Deferred,
    Missing,
    Point(Vec<u8>),
}

/// The exact lookup's outcome and its work, including work before errors.
pub struct InventoryPointStep {
    pub progress: Result<InventoryPointProgress, StoreError>,
    pub work: InventoryWork,
}

/// Progress for a supplied logical point independent of storage or frame membership.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum AsyncFrameSlotProgress {
    Deferred,
    OtherPoint,
    Candidate(super::AsyncFrameSlotCandidate),
}

/// The classification outcome and work, including work before any error.
pub struct AsyncFrameSlotStep {
    pub progress: Result<AsyncFrameSlotProgress, StoreError>,
    pub work: InventoryWork,
}

/// Inspect the bytes of one supplied point for async scope or value slot metadata.
///
/// The grant must cover one operation and the namespace, key and body bytes.
/// The caller accounts separately for acquiring those bytes. Candidate edges
/// require ownership, layout and target checks before they can be followed.
pub fn classify_async_frame_slot(
    format: &str,
    key: &PointKey,
    record: &[u8],
    budget: InventoryBudget,
) -> AsyncFrameSlotStep {
    let mut meter = Meter {
        budget,
        work: InventoryWork::default(),
    };
    let bytes = 1 + key.key.len() as u64 + record.len() as u64;
    let progress = if meter.reserve_probe(bytes) {
        crate::heap::inventory::classify_scope_or_value_slot(format, key, record).map(|candidate| {
            candidate.map_or(
                AsyncFrameSlotProgress::OtherPoint,
                AsyncFrameSlotProgress::Candidate,
            )
        })
    } else {
        Ok(AsyncFrameSlotProgress::Deferred)
    };
    AsyncFrameSlotStep {
        progress,
        work: meter.work,
    }
}

/// Read-only handle for the private format 16 rowid inventory fixture.
#[cfg(feature = "conformance-cli")]
pub struct SqliteInventoryLocatorFixture(pub(super) SqliteStore);

#[cfg(feature = "conformance-cli")]
impl SqliteInventoryLocatorFixture {
    /// Read the committed head for this fixture.
    pub fn snapshot(&self) -> Result<Option<Head>, StoreError> {
        self.0.snapshot()
    }

    /// Read the next point using the fixture's key index and rowid table.
    /// The same grant as for ordinary inventory suffices with eight more
    /// logical bytes for the possible rowid lookup.
    pub fn inventory_next(
        &self,
        expected: &Head,
        cursor: Option<&InventoryCursor>,
        budget: InventoryBudget,
    ) -> InventoryStep {
        self.0.inventory_next(expected, cursor, budget)
    }
}

pub(super) struct Meter {
    pub(super) budget: InventoryBudget,
    pub(super) work: InventoryWork,
}

impl Meter {
    pub(super) fn reserve_probe(&mut self, bytes: u64) -> bool {
        self.reserve_probes(1, bytes)
    }

    pub(super) fn reserve_probes(&mut self, operations: u64, bytes: u64) -> bool {
        if operations > self.budget.record_operations - self.work.record_operations
            || bytes > self.remaining_bytes()
        {
            return false;
        }
        self.work.record_operations += operations;
        self.work.logical_bytes += bytes;
        true
    }

    pub(super) fn remaining_bytes(&self) -> u64 {
        self.budget.logical_bytes - self.work.logical_bytes
    }

    fn observe(&mut self, statement: &Statement<'_>) {
        let counter = |status| statement.reset_status(status) as u32 as u64;
        self.work.vm_steps += counter(StatementStatus::VmStep);
        self.work.fullscan_steps += counter(StatementStatus::FullscanStep);
        self.work.sorts += counter(StatementStatus::Sort);
        self.work.autoindex_rows += counter(StatementStatus::AutoIndex);
    }

    pub(super) fn query<T>(
        &mut self,
        connection: &Connection,
        sql: &str,
        query: impl FnOnce(&mut Statement<'_>) -> rusqlite::Result<T>,
    ) -> Result<T, StoreError> {
        let mut statement = connection.prepare_cached(sql).map_err(database_error)?;
        let result = query(&mut statement);
        self.observe(&statement);
        result.map_err(database_error)
    }

    pub(super) fn query_schema<T>(
        &mut self,
        connection: &Connection,
        sql: &str,
        query: impl FnOnce(&mut Statement<'_>) -> rusqlite::Result<T>,
    ) -> Result<T, StoreError> {
        let fullscan_steps = self.work.fullscan_steps;
        let result = self.query(connection, sql, query);
        self.work.schema_fullscan_steps += self.work.fullscan_steps - fullscan_steps;
        self.work.fullscan_steps = fullscan_steps;
        result
    }
}

const HEAD_LENGTH_BYTES: u64 = 32;
const HEAD_LENGTH: &str = "SELECT octet_length(version),
    coalesce(octet_length(revision), 0), octet_length(frontier), length(consumer)
    FROM pigiron_meta WHERE id = 1";

const PACKED_MASK_EXISTS: &str = "SELECT EXISTS(SELECT 1 FROM pigiron_set_mask_pack)";

// Charge two eight-byte lengths for a seek. The point contributes its own
// space byte and the key and value bytes only when the whole point fits.
macro_rules! point_query {
    ($table:literal, $range:literal) => {
        concat!(
            "SELECT octet_length(key), octet_length(value),
                CASE WHEN octet_length(key) + octet_length(value) + 1 <= ?1 THEN key END,
                CASE WHEN octet_length(key) + octet_length(value) + 1 <= ?1 THEN value END
            FROM ",
            $table,
            $range,
            " ORDER BY key LIMIT 1"
        )
    };
}

fn seek_query(table: PointTable, has_lower_bound: bool) -> &'static str {
    match (table, has_lower_bound) {
        (PointTable::Record, false) => point_query!("pigiron_record", " WHERE space = ?2"),
        (PointTable::Record, true) => {
            point_query!("pigiron_record", " WHERE space = ?2 AND key > ?3")
        }
        (PointTable::Collection, false) => {
            point_query!("pigiron_collection", " WHERE space = ?2")
        }
        (PointTable::Collection, true) => {
            point_query!("pigiron_collection", " WHERE space = ?2 AND key > ?3")
        }
        (
            PointTable::WeakMembership
            | PointTable::WeakValue
            | PointTable::FinalizationCell
            | PointTable::FinalizationHeld,
            _,
        ) => {
            unreachable!("legacy inventory does not enumerate weak collection tables")
        }
    }
}

fn locator_query(has_lower_bound: bool) -> &'static str {
    if has_lower_bound {
        point_query!(
            "pigiron_record INDEXED BY sqlite_autoindex_pigiron_record_1",
            " WHERE space = ?2 AND key > ?3"
        )
    } else {
        point_query!(
            "pigiron_record INDEXED BY sqlite_autoindex_pigiron_record_1",
            " WHERE space = ?2"
        )
    }
}

fn next_record_space(space: Space) -> Option<Space> {
    match space {
        Space::Root => Some(Space::Heap),
        Space::Heap => Some(Space::Code),
        Space::Code => Some(Space::Execution),
        Space::Execution => Some(Space::Allocation),
        Space::Allocation => None,
    }
}

pub(super) fn read_plain_point(
    transaction: &Connection,
    table: PointTable,
    point: &PointKey,
    meter: &mut Meter,
    format_cap: Option<usize>,
    forbidden_length: Option<usize>,
) -> Result<InventoryPointProgress, StoreError> {
    if !meter.reserve_probe(9 + point.key.len() as u64) {
        return Ok(InventoryPointProgress::Deferred);
    }
    let remaining = i64::try_from(meter.remaining_bytes()).unwrap_or(i64::MAX);
    let cap = format_cap.map(|cap| i64::try_from(cap).unwrap_or(i64::MAX));
    let limit = cap.map_or(remaining, |cap| remaining.min(cap));
    let value = if let Some(forbidden) = forbidden_length {
        let sql = match table {
            PointTable::Collection => {
                "SELECT length(value), CASE
                WHEN length(value) <= ?3 AND length(value) <> ?4 THEN value END
                FROM pigiron_collection WHERE space = ?1 AND key = ?2"
            }
            _ => unreachable!("only collection points can escape a pack"),
        };
        let selected = meter.query(transaction, sql, |statement| {
            statement
                .query_row(
                    params![point.space as u8, point.key, limit, forbidden],
                    |row| Ok((row.get::<_, usize>(0)?, row.get::<_, Option<Vec<u8>>>(1)?)),
                )
                .optional()
        })?;
        if selected
            .as_ref()
            .is_some_and(|(length, _)| *length == forbidden)
        {
            return Err(problem(
                StoreErrorKind::Corrupt,
                "invalid escape point length",
            ));
        }
        selected.map(|(_, value)| value)
    } else {
        meter.query(transaction, table.bounded(), |statement| {
            statement
                .query_row(params![point.space as u8, point.key, limit], |row| {
                    row.get(0)
                })
                .optional()
        })?
    };
    Ok(match value {
        Some(Some(value)) => {
            meter.work.logical_bytes += value.len() as u64;
            InventoryPointProgress::Point(value)
        }
        Some(None) if cap.is_some_and(|cap| cap <= remaining) => {
            return Err(problem(
                StoreErrorKind::Corrupt,
                "point record exceeds encoded length bound",
            ));
        }
        Some(None) => InventoryPointProgress::Deferred,
        None => InventoryPointProgress::Missing,
    })
}

/// A private view of an admitted checkpoint in a bounded read transaction.
pub(super) struct CommittedRead<'a> {
    pub(super) connection: &'a Connection,
    pub(super) layout: Layout,
    pub(super) meter: &'a mut Meter,
}

impl CommittedRead<'_> {
    pub(super) fn reserve(&mut self, operations: u64, bytes: u64) -> bool {
        self.meter.reserve_probes(operations, bytes)
    }

    pub(super) fn read_point(
        &mut self,
        point: &PointKey,
        format_cap: Option<usize>,
    ) -> Result<InventoryPointProgress, StoreError> {
        if self.layout.has_packed_masks() && super::mask_pack::is_packed_address(point) {
            return super::mask_pack::read_committed_point(
                self.connection,
                point,
                self.meter,
                format_cap,
            );
        }
        read_plain_point(
            self.connection,
            self.layout.table(point),
            point,
            self.meter,
            format_cap,
            None,
        )
    }
}

impl SqliteStore {
    /// Read the authoritative logical point under the full expected committed head.
    ///
    /// Head, native proof and selected point probes share the two allowances.
    /// A stale head stops before issuing a point probe. This method does not
    /// enumerate points or certify coverage of any record family.
    pub fn read_committed_point(
        &self,
        expected: &Head,
        point: &PointKey,
        budget: InventoryBudget,
    ) -> InventoryPointStep {
        self.read_committed_point_bounded(expected, point, budget, None)
    }

    pub(super) fn read_committed_point_bounded(
        &self,
        expected: &Head,
        point: &PointKey,
        budget: InventoryBudget,
        format_cap: Option<usize>,
    ) -> InventoryPointStep {
        let (progress, work) = self.with_committed_read(expected, budget, |session| {
            session.read_point(point, format_cap)
        });
        InventoryPointStep {
            progress: progress.map(|progress| progress.unwrap_or(InventoryPointProgress::Deferred)),
            work,
        }
    }

    /// Run a bounded operation in one validated snapshot. Admission defers
    /// before calling `read` if the grant cannot cover the exact head and proof.
    pub(super) fn with_committed_read<T>(
        &self,
        expected: &Head,
        budget: InventoryBudget,
        read: impl FnOnce(&mut CommittedRead<'_>) -> Result<T, StoreError>,
    ) -> (Result<Option<T>, StoreError>, InventoryWork) {
        let mut meter = Meter {
            budget,
            work: InventoryWork::default(),
        };
        let progress = if !meter.reserve_probe(HEAD_LENGTH_BYTES) {
            Ok(None)
        } else {
            self.read_transaction(|connection| {
                let Some(observed) = self.exact_head(connection, expected, None, &mut meter)?
                else {
                    return Ok(None);
                };
                if !self.check_regexp_proof_bounded(connection, &observed, &mut meter)? {
                    return Ok(None);
                }
                read(&mut CommittedRead {
                    connection,
                    layout: self.layout,
                    meter: &mut meter,
                })
                .map(Some)
            })
        };
        (progress, meter.work)
    }

    /// Read one exact point in the expected committed snapshot under a logical byte budget.
    /// Layouts 4 and 5 admit raw point diagnostics. Full inventory enumeration requires
    /// a separately qualified layout.
    ///
    /// Four operations and 42 fixed logical bytes plus the conservative head
    /// contents, input key and full value suffice. An absent point still
    /// charges its probe, including the supplied key. If the allowance covers
    /// the probe but the value is too large, the lookup defers without copying
    /// the value.
    pub fn inventory_read_point(
        &self,
        expected: &Head,
        point: &PointKey,
        budget: InventoryBudget,
    ) -> InventoryPointStep {
        self.inventory_read_point_bounded(expected, point, budget, None)
    }

    // Use the same exact lookup with an additional wire-format cap. A guarded
    // result is conclusive corruption when the grant itself covers that cap.
    pub(super) fn inventory_read_point_bounded(
        &self,
        expected: &Head,
        point: &PointKey,
        budget: InventoryBudget,
        format_cap: Option<usize>,
    ) -> InventoryPointStep {
        if self.layout.has_weak_partitions() {
            return self.read_committed_point_bounded(expected, point, budget, format_cap);
        }
        let mut meter = Meter {
            budget,
            work: InventoryWork::default(),
        };
        let progress = if !meter.reserve_probe(HEAD_LENGTH_BYTES) {
            Ok(InventoryPointProgress::Deferred)
        } else {
            self.read_transaction(|transaction| {
                if self
                    .inventory_head(transaction, expected, None, &mut meter)?
                    .is_none()
                    || !self.check_inventory_layout(transaction, &mut meter)?
                {
                    return Ok(InventoryPointProgress::Deferred);
                }
                read_plain_point(
                    transaction,
                    self.layout.table(point),
                    point,
                    &mut meter,
                    format_cap,
                    None,
                )
            })
        };
        InventoryPointStep {
            progress,
            work: meter.work,
        }
    }

    /// Read one point or advance across an inventory range boundary in the expected
    /// committed snapshot. Resumption assumes the path still names the same
    /// lineage, whose publisher must use distinct revisions for distinct heads.
    ///
    /// Logical accounting includes empty probes and retries. A sufficiently
    /// large allowance is four operations and bytes for 50 fixed bytes, the
    /// head's encoded fields (twice the text byte lengths for UTF-16 SQLite
    /// databases), the lower-bound key, and the next point.
    pub fn inventory_next(
        &self,
        expected: &Head,
        cursor: Option<&InventoryCursor>,
        budget: InventoryBudget,
    ) -> InventoryStep {
        if self.layout.has_weak_partitions() {
            return InventoryStep {
                progress: Err(incompatible_format()),
                work: InventoryWork::default(),
            };
        }
        let mut meter = Meter {
            budget,
            work: InventoryWork::default(),
        };
        let progress = if !meter.reserve_probe(HEAD_LENGTH_BYTES) {
            Ok(InventoryProgress::Deferred)
        } else {
            self.read_transaction(|transaction| {
                self.inventory_in_snapshot(transaction, expected, cursor, &mut meter)
            })
        };
        InventoryStep {
            progress,
            work: meter.work,
        }
    }

    fn inventory_head(
        &self,
        transaction: &Connection,
        expected: &Head,
        cursor: Option<(&Path, &str)>,
        meter: &mut Meter,
    ) -> Result<Option<Head>, StoreError> {
        let observed = self.exact_head(transaction, expected, cursor, meter)?;
        if observed
            .as_ref()
            .is_some_and(|head| head.format_version != OBJECT_METHODS_FORMAT)
        {
            return Err(incompatible_format());
        }
        Ok(observed)
    }

    fn exact_head(
        &self,
        transaction: &Connection,
        expected: &Head,
        cursor: Option<(&Path, &str)>,
        meter: &mut Meter,
    ) -> Result<Option<Head>, StoreError> {
        let (version, revision, frontier, consumer): (u64, u64, u64, u64) =
            meter.query(transaction, HEAD_LENGTH, |statement| {
                statement.query_row([], |row| {
                    Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
                })
            })?;
        // UTF-8 is the native schema default. Allow for native databases with
        // UTF-16 storage, where UTF-8 conversion can expand up to 3/2 times.
        let maximum_head_bytes = 2 * (version + revision + frontier) + consumer;
        if meter.remaining_bytes() < maximum_head_bytes || !meter.reserve_probe(0) {
            return Ok(None);
        }
        let head = meter.query(transaction, super::READ_HEAD, |statement| {
            statement.query_row([], super::head_row)
        });
        meter.work.logical_bytes += head
            .as_ref()
            .map_or(maximum_head_bytes, |head| super::head_bytes(head) as u64);
        let observed = super::decode_head(head?)?;
        let Some(observed) = observed.filter(|observed| observed == expected) else {
            return Err(problem(
                StoreErrorKind::Stale,
                "snapshot revision is no longer current",
            ));
        };
        if let Some((path, revision)) = cursor {
            if path != self.path || revision != observed.revision {
                return Err(problem(
                    StoreErrorKind::Stale,
                    "inventory cursor belongs to a different database path or revision",
                ));
            }
        }
        self.layout.check_profile(&observed.format_version)?;
        Ok(Some(observed))
    }

    // An unissued layout probe defers before any point access.
    fn check_inventory_layout(
        &self,
        transaction: &Connection,
        meter: &mut Meter,
    ) -> Result<bool, StoreError> {
        if matches!(self.layout, Layout::PackedSet) {
            if !meter.reserve_probe(1) {
                return Ok(false);
            }
            let packed: bool = meter.query(transaction, PACKED_MASK_EXISTS, |statement| {
                statement.query_row([], |row| row.get(0))
            })?;
            if packed {
                return Err(incompatible_format());
            }
        }
        Ok(true)
    }

    fn inventory_in_snapshot(
        &self,
        transaction: &Connection,
        expected: &Head,
        cursor: Option<&InventoryCursor>,
        meter: &mut Meter,
    ) -> Result<InventoryProgress, StoreError> {
        let checkpoint = cursor.map(|cursor| (cursor.path.as_path(), cursor.revision.as_str()));
        let Some(observed) = self.inventory_head(transaction, expected, checkpoint, meter)? else {
            return Ok(InventoryProgress::Deferred);
        };
        if !self.check_inventory_layout(transaction, meter)? {
            return Ok(InventoryProgress::Deferred);
        }

        let table = cursor.map_or(PointTable::Record, |cursor| cursor.table);
        let space = cursor.map_or(Space::Root, |cursor| cursor.space);
        let after = cursor.and_then(InventoryCursor::key);
        let bound_bytes = 1 + after.map_or(0, |key| key.key.len() as u64);
        // The fixture's primary-key index gets the successor's rowid without
        // comparing value payloads. SQLite then reads the table row by rowid
        // to get the encoded value length. Reserve one lookup and its native
        // eight-byte argument before running the statement, even when the
        // range might be empty.
        let rowid_bytes = if self.inventory_locator_fixture { 8 } else { 0 };
        if self.inventory_locator_fixture
            && (meter.budget.record_operations - meter.work.record_operations < 2
                || meter.remaining_bytes() < 16 + bound_bytes + rowid_bytes)
        {
            return Ok(InventoryProgress::Deferred);
        }
        if !meter.reserve_probe(16 + bound_bytes) {
            return Ok(InventoryProgress::Deferred);
        }
        let sql = if self.inventory_locator_fixture {
            locator_query(after.is_some())
        } else {
            seek_query(table, after.is_some())
        };
        let remaining = i64::try_from(meter.remaining_bytes() - rowid_bytes).unwrap_or(i64::MAX);
        let mut point_bytes = 0;
        let record = meter.query(transaction, sql, |statement| {
            let mut row = |row: &rusqlite::Row<'_>| {
                let bytes = 1 + row.get::<_, i64>(0)? + row.get::<_, i64>(1)?;
                if bytes > remaining {
                    return Ok(None);
                }
                point_bytes = bytes as u64;
                Ok(Some((row.get::<_, Vec<u8>>(2)?, row.get::<_, Vec<u8>>(3)?)))
            };
            match after {
                Some(after) => statement
                    .query_row(params![remaining, space as u8, after.key], &mut row)
                    .optional(),
                None => statement
                    .query_row(params![remaining, space as u8], &mut row)
                    .optional(),
            }
        });
        if self.inventory_locator_fixture && !matches!(record, Ok(None)) {
            meter.work.record_operations += 1;
            meter.work.logical_bytes += rowid_bytes;
        }
        meter.work.logical_bytes += point_bytes;

        let next_cursor = |table, space, after| InventoryCursor {
            path: cursor.map_or_else(|| Arc::new(self.path.clone()), |cursor| cursor.path.clone()),
            revision: observed.revision,
            layout: self.bookmark_layout(),
            table,
            space,
            after,
        };
        match record? {
            Some(Some((key, value))) => Ok(InventoryProgress::Point {
                cursor: next_cursor(table, space, Some(PointKey { space, key })),
                value,
            }),
            Some(None) => Ok(InventoryProgress::Deferred),
            None if matches!(table, PointTable::Record) => {
                if let Some(space) = next_record_space(space) {
                    return Ok(InventoryProgress::RangeBoundary(next_cursor(
                        table, space, None,
                    )));
                }
                if matches!(self.layout, Layout::Shared) {
                    return Ok(InventoryProgress::Exhausted);
                }
                Ok(InventoryProgress::RangeBoundary(next_cursor(
                    PointTable::Collection,
                    Space::Heap,
                    None,
                )))
            }
            None => Ok(InventoryProgress::Exhausted),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locator_continuation_seeks_key_before_reading_rowid() {
        let connection = Connection::open_in_memory().unwrap();
        connection
            .execute_batch(super::super::INVENTORY_FIXTURE_RECORDS)
            .unwrap();
        let sql = format!("EXPLAIN {}", locator_query(true));
        let mut statement = connection.prepare(&sql).unwrap();
        let opcodes = statement
            .query_map(params![256, Space::Heap as u8, b"cursor"], |row| {
                Ok((row.get::<_, String>(1)?, row.get::<_, Option<String>>(5)?))
            })
            .unwrap()
            .collect::<rusqlite::Result<Vec<_>>>()
            .unwrap();
        let position = |name, fields: Option<&str>| {
            opcodes.iter().position(|(opcode, operand)| {
                opcode == name && fields.is_none_or(|fields| operand.as_deref() == Some(fields))
            })
        };
        let key_seek = position("SeekGT", Some("2")).expect("two-column locator seek");
        let rowid_seek = position("DeferredSeek", None).expect("rowid table seek");
        assert!(key_seek < rowid_seek, "{opcodes:?}");
        for opcode in ["NotFound", "Rewind", "Sort", "OpenAutoindex", "SorterOpen"] {
            assert!(position(opcode, None).is_none(), "{opcodes:?}");
        }
    }

    #[test]
    fn inventory_continuation_uses_both_columns_of_primary_key() {
        let connection = Connection::open_in_memory().unwrap();
        connection
            .execute_batch(super::super::MAP_AND_SET_TABLES.0)
            .unwrap();
        connection
            .execute_batch(super::super::MAP_AND_SET_TABLES.1)
            .unwrap();
        for table in [PointTable::Record, PointTable::Collection] {
            let sql = format!("EXPLAIN {}", seek_query(table, true));
            let mut statement = connection.prepare(&sql).unwrap();
            let opcodes = statement
                .query_map(params![0, Space::Heap as u8, b"cursor"], |row| {
                    Ok((row.get::<_, String>(1)?, row.get::<_, Option<String>>(5)?))
                })
                .unwrap()
                .collect::<rusqlite::Result<Vec<_>>>()
                .unwrap();
            assert!(
                opcodes.iter().any(|(opcode, fields)| {
                    opcode == "SeekGT" && fields.as_deref() == Some("2")
                }),
                "{opcodes:?}"
            );
            assert!(
                opcodes.iter().all(|(opcode, _)| {
                    !matches!(
                        opcode.as_str(),
                        "Rewind" | "Sort" | "OpenAutoindex" | "SorterOpen"
                    )
                }),
                "{opcodes:?}"
            );
        }
    }

    #[test]
    fn inventory_exact_lookup_searches_both_columns_of_primary_key() {
        let connection = Connection::open_in_memory().unwrap();
        connection
            .execute_batch(super::super::MAP_AND_SET_TABLES.0)
            .unwrap();
        connection
            .execute_batch(super::super::MAP_AND_SET_TABLES.1)
            .unwrap();
        for table in [PointTable::Record, PointTable::Collection] {
            let sql = format!("EXPLAIN QUERY PLAN {}", table.bounded());
            let detail = connection
                .prepare(&sql)
                .unwrap()
                .query_row(params![Space::Heap as u8, b"point", 0], |row| {
                    row.get::<_, String>(3)
                })
                .unwrap();
            assert!(
                detail.starts_with("SEARCH ")
                    && detail.ends_with("USING PRIMARY KEY (space=? AND key=?)"),
                "{detail}"
            );
        }
    }
}
