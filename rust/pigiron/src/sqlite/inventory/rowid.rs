//! Storage-order inventory for the private, read-only rowid fixture.

use std::{path::PathBuf, sync::Arc};

use rusqlite::{params, Connection, OptionalExtension};

use super::{
    problem, Head, InventoryBudget, InventoryWork, Meter, PointKey, Space,
    SqliteInventoryLocatorFixture, StoreError, StoreErrorKind, HEAD_LENGTH_BYTES,
};

/// Exclusive storage position in a committed fixture revision.
pub struct RowidInventoryCursor {
    path: Arc<PathBuf>,
    revision: String,
    rowid: i64,
}

/// Storage-order progress through authoritative points in the fixture.
pub enum RowidInventoryProgress {
    Deferred,
    Point {
        cursor: RowidInventoryCursor,
        key: PointKey,
        value: Vec<u8>,
    },
    Exhausted,
}

/// The storage-order step's outcome and work, including work before errors.
pub struct RowidInventoryStep {
    pub progress: Result<RowidInventoryProgress, StoreError>,
    pub work: InventoryWork,
}

const ROWID_BYTES: u64 = 8;
const LENGTH_BYTES: u64 = 16;

// The selected row contributes eight rowid bytes and one namespace byte
// in addition to its BLOB lengths. Oversize rows project only the lengths.
macro_rules! rowid_query {
    ($bound:literal) => {
        concat!(
            "SELECT octet_length(key), octet_length(value),
                CASE WHEN octet_length(key) + octet_length(value) + 9 <= ?1 THEN rowid END,
                CASE WHEN octet_length(key) + octet_length(value) + 9 <= ?1 THEN space END,
                CASE WHEN octet_length(key) + octet_length(value) + 9 <= ?1 THEN key END,
                CASE WHEN octet_length(key) + octet_length(value) + 9 <= ?1 THEN value END
            FROM pigiron_record NOT INDEXED",
            $bound,
            " ORDER BY rowid LIMIT 1"
        )
    };
}

const FIRST: &str = rowid_query!("");
const NEXT: &str = rowid_query!(" WHERE rowid > ?2");

impl SqliteInventoryLocatorFixture {
    /// Read one point in the fixture's storage order at the expected committed
    /// head. Deferral leaves the input cursor reusable. Resumption requires the
    /// same lineage, path and revision with preserved inventory IDs. The
    /// fixture's explicit integer primary key preserves these IDs across VACUUM.
    ///
    /// Three operations and 64 fixed logical bytes plus the conservative head
    /// contents and full encoded point (space, key and value) suffice.
    pub fn inventory_next_by_rowid(
        &self,
        expected: &Head,
        cursor: Option<&RowidInventoryCursor>,
        budget: InventoryBudget,
    ) -> RowidInventoryStep {
        let mut meter = Meter {
            budget,
            work: InventoryWork::default(),
        };
        let progress = if !meter.reserve_probe(HEAD_LENGTH_BYTES) {
            Ok(RowidInventoryProgress::Deferred)
        } else {
            self.0.read_transaction(|transaction| {
                self.inventory_rowid_in_snapshot(transaction, expected, cursor, &mut meter)
            })
        };
        RowidInventoryStep {
            progress,
            work: meter.work,
        }
    }

    fn inventory_rowid_in_snapshot(
        &self,
        transaction: &Connection,
        expected: &Head,
        cursor: Option<&RowidInventoryCursor>,
        meter: &mut Meter,
    ) -> Result<RowidInventoryProgress, StoreError> {
        let checkpoint = cursor.map(|cursor| (cursor.path.as_path(), cursor.revision.as_str()));
        let Some(observed) = self
            .0
            .inventory_head(transaction, expected, checkpoint, meter)?
        else {
            return Ok(RowidInventoryProgress::Deferred);
        };
        let bound_bytes = if cursor.is_some() { ROWID_BYTES } else { 0 };
        if !meter.reserve_probe(LENGTH_BYTES + bound_bytes) {
            return Ok(RowidInventoryProgress::Deferred);
        }
        let remaining = i64::try_from(meter.remaining_bytes()).unwrap_or(i64::MAX);
        let mut point_bytes = 0;
        let sql = if cursor.is_some() { NEXT } else { FIRST };
        let record = meter.query(transaction, sql, |statement| {
            let mut read = |row: &rusqlite::Row<'_>| {
                let bytes =
                    ROWID_BYTES as i64 + 1 + row.get::<_, i64>(0)? + row.get::<_, i64>(1)?;
                if bytes > remaining {
                    return Ok(None);
                }
                point_bytes = bytes as u64;
                Ok(Some((
                    row.get::<_, i64>(2)?,
                    row.get::<_, i64>(3)?,
                    row.get::<_, Vec<u8>>(4)?,
                    row.get::<_, Vec<u8>>(5)?,
                )))
            };
            match cursor {
                Some(cursor) => statement
                    .query_row(params![remaining, cursor.rowid], &mut read)
                    .optional(),
                None => statement.query_row([remaining], &mut read).optional(),
            }
        });
        meter.work.logical_bytes += point_bytes;
        let (rowid, space, key, value) = match record? {
            Some(Some(point)) => point,
            Some(None) => return Ok(RowidInventoryProgress::Deferred),
            None => return Ok(RowidInventoryProgress::Exhausted),
        };
        let space = match space {
            0 => Space::Root,
            1 => Space::Heap,
            2 => Space::Code,
            3 => Space::Execution,
            4 => Space::Allocation,
            _ => {
                return Err(problem(
                    StoreErrorKind::Corrupt,
                    "invalid SQLite inventory point namespace",
                ))
            }
        };
        Ok(RowidInventoryProgress::Point {
            cursor: RowidInventoryCursor {
                path: cursor.map_or_else(
                    || Arc::new(self.0.path.clone()),
                    |cursor| cursor.path.clone(),
                ),
                revision: observed.revision,
                rowid,
            },
            key: PointKey { space, key },
            value,
        })
    }
}
