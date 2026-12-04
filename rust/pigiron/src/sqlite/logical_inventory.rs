//! Bounded logical inventory of admitted native layout-3 checkpoints.

use std::{
    io::ErrorKind,
    path::{Path, PathBuf},
    sync::Arc,
};

use rusqlite::{params, OptionalExtension};

use super::{
    incompatible_format,
    inventory::{read_plain_point, CommittedRead},
    mask_pack, problem, Head, InventoryBudget, InventoryPointProgress, InventorySourceId,
    InventoryWork, Layout, PointKey, PointTable, Space, SqliteStore, StoreError, StoreErrorKind,
    ARRAY_PROTOTYPE_TO_STRING_CONSUMER_MESSAGE_DELIVERY_FORMAT, ARRAY_PROTOTYPE_TO_STRING_FORMAT,
    BIGINT_COMPARISONS_CONSUMER_MESSAGE_DELIVERY_FORMAT,
    BIGINT_OBJECTS_CONSUMER_MESSAGE_DELIVERY_FORMAT, BIGINT_OBJECTS_FORMAT,
    JSON_CONSUMER_MESSAGE_DELIVERY_FORMAT, PACKED_SET_LAYOUT,
};

mod bookmark;
mod pack;

/// An exclusive live position bound to one committed source and its complete head.
pub struct LogicalInventoryCursor {
    binding: Arc<Binding>,
    position: Position,
}

/// Progress in physical traversal order. Exhaustion covers the suffix of the input position.
pub enum LogicalInventoryProgress {
    Deferred,
    Point {
        cursor: LogicalInventoryCursor,
        key: PointKey,
        value: Vec<u8>,
    },
    Advanced(LogicalInventoryCursor),
    Exhausted,
}

/// One outcome and all metered work, including attempts that defer or fail.
pub struct LogicalInventoryStep {
    pub progress: Result<LogicalInventoryProgress, StoreError>,
    pub work: InventoryWork,
}

struct Binding {
    source: InventorySourceId,
    path: PathBuf,
    head: Head,
}

impl Binding {
    fn matches(&self, source: InventorySourceId, path: &Path, head: &Head) -> bool {
        self.source == source
            && self.path.as_os_str().as_encoded_bytes() == path.as_os_str().as_encoded_bytes()
            && self.head == *head
    }
}

enum Position {
    Record(Option<PointKey>),
    Collection(Option<PointKey>),
    Pack(pack::Position),
}

impl Position {
    fn width(&self) -> u64 {
        // Phase, position variant and namespace or slot.
        3 + match self {
            Self::Record(Some(key)) | Self::Collection(Some(key)) => key.key.len() as u64,
            Self::Pack(pack::Position::AfterRow(_) | pack::Position::Within { .. }) => 26,
            _ => 0,
        }
    }
}

enum Progress {
    Deferred,
    Point {
        position: Position,
        key: PointKey,
        value: Vec<u8>,
    },
    Advanced(Position),
    Exhausted,
}

fn corrupt(message: &str) -> StoreError {
    problem(StoreErrorKind::Corrupt, message)
}

fn stale() -> StoreError {
    problem(
        StoreErrorKind::Stale,
        "logical inventory source or head changed",
    )
}

impl SqliteStore {
    /// Walk the committed logical point inventory of native layout 3 profiles 56 and
    /// 57 and their consumer tuples, plus the profile 58 and 61 consumer tuples.
    /// The caller assigns a new source token on path replacement.
    ///
    /// Keep the previous cursor to retry a deferred step. No cursor holds a SQLite
    /// transaction. A complete walk requires retaining an unbroken chain from the start.
    pub fn logical_inventory_next(
        &self,
        expected: &Head,
        source: InventorySourceId,
        cursor: Option<&LogicalInventoryCursor>,
        budget: InventoryBudget,
    ) -> LogicalInventoryStep {
        self.inventory_next_checked(expected, source, cursor, budget, |_, _| Ok(()))
    }

    /// Check a plain successor's funded key and declared width before opening its body.
    pub(super) fn inventory_next_checked(
        &self,
        expected: &Head,
        source: InventorySourceId,
        cursor: Option<&LogicalInventoryCursor>,
        budget: InventoryBudget,
        check_width: fn(&PointKey, u64) -> Result<(), StoreError>,
    ) -> LogicalInventoryStep {
        if self.layout.has_weak_partitions() {
            return LogicalInventoryStep {
                progress: Err(incompatible_format()),
                work: InventoryWork::default(),
            };
        }
        let (progress, work) = self.with_committed_read(expected, budget, |read| {
            if !self.check_logical_inventory_layout(expected, cursor.is_some(), read)? {
                return Ok(LogicalInventoryProgress::Deferred);
            }
            let position = cursor.map_or(&Position::Record(None), |cursor| &cursor.position);
            let width = binding_width(&self.path, expected, position)?;
            if !read.reserve(1, width) {
                return Ok(LogicalInventoryProgress::Deferred);
            }
            if let Some(cursor) = cursor {
                if !cursor.binding.matches(source, &self.path, expected) {
                    return Err(stale());
                }
            }
            check_path(&self.path)?;

            let progress = match position {
                Position::Record(after) => {
                    plain_next(read, PointTable::Record, after.as_ref(), check_width)?
                }
                Position::Collection(after) => {
                    plain_next(read, PointTable::Collection, after.as_ref(), check_width)?
                }
                Position::Pack(position) => match pack::next(read, position)? {
                    pack::PackStep::Deferred => Progress::Deferred,
                    pack::PackStep::Exhausted => Progress::Exhausted,
                    pack::PackStep::Point {
                        position,
                        key,
                        value,
                    } => Progress::Point {
                        position: Position::Pack(position),
                        key,
                        value,
                    },
                },
            };
            let new_cursor = |position| LogicalInventoryCursor {
                binding: cursor.map_or_else(
                    || {
                        Arc::new(Binding {
                            source,
                            path: self.path.clone(),
                            head: expected.clone(),
                        })
                    },
                    |cursor| Arc::clone(&cursor.binding),
                ),
                position,
            };
            Ok(match progress {
                Progress::Deferred => LogicalInventoryProgress::Deferred,
                Progress::Exhausted => LogicalInventoryProgress::Exhausted,
                Progress::Advanced(position) => {
                    LogicalInventoryProgress::Advanced(new_cursor(position))
                }
                Progress::Point {
                    position,
                    key,
                    value,
                } => LogicalInventoryProgress::Point {
                    cursor: new_cursor(position),
                    key,
                    value,
                },
            })
        });
        LogicalInventoryStep {
            progress: progress
                .map(|progress| progress.unwrap_or(LogicalInventoryProgress::Deferred)),
            work,
        }
    }

    pub(super) fn check_logical_inventory_layout(
        &self,
        expected: &Head,
        resumed: bool,
        read: &mut CommittedRead<'_>,
    ) -> Result<bool, StoreError> {
        if !matches!(self.layout, Layout::PackedSet)
            || !matches_current_format(&expected.format_version)
        {
            return Err(if resumed {
                stale()
            } else {
                incompatible_format()
            });
        }
        if !read.reserve(1, 8) {
            return Ok(false);
        }
        let physical: i64 =
            read.meter
                .query(read.connection, "PRAGMA user_version", |statement| {
                    statement.query_row([], |row| row.get(0))
                })?;
        if physical != PACKED_SET_LAYOUT {
            return Err(stale());
        }
        Ok(true)
    }
}

fn matches_current_format(format: &str) -> bool {
    matches!(
        format,
        ARRAY_PROTOTYPE_TO_STRING_FORMAT
            | ARRAY_PROTOTYPE_TO_STRING_CONSUMER_MESSAGE_DELIVERY_FORMAT
            | BIGINT_OBJECTS_FORMAT
            | BIGINT_OBJECTS_CONSUMER_MESSAGE_DELIVERY_FORMAT
            | BIGINT_COMPARISONS_CONSUMER_MESSAGE_DELIVERY_FORMAT
            | JSON_CONSUMER_MESSAGE_DELIVERY_FORMAT
    )
}

fn decode_space(space: i64) -> Option<Space> {
    Some(match space {
        0 => Space::Root,
        1 => Space::Heap,
        2 => Space::Code,
        3 => Space::Execution,
        4 => Space::Allocation,
        _ => return None,
    })
}

fn check_path(path: &Path) -> Result<(), StoreError> {
    match std::fs::metadata(path) {
        Ok(metadata) if metadata.is_file() => Ok(()),
        Ok(_) => Err(stale()),
        Err(error) if error.kind() == ErrorKind::NotFound => Err(stale()),
        Err(error) => Err(problem(StoreErrorKind::Storage, error.to_string())),
    }
}

fn binding_width(path: &Path, expected: &Head, position: &Position) -> Result<u64, StoreError> {
    // Source token, physical layout byte, and six length fields before variable
    // path, head, and position bytes. The transferred position is charged below.
    let base = 32 + 1 + 6 * 8 + position.width();
    [
        path.as_os_str().as_encoded_bytes().len(),
        expected.format_version.len(),
        expected.revision.len(),
        expected.frontier.len(),
        expected.consumer.len(),
    ]
    .into_iter()
    .try_fold(base, |total, width| total.checked_add(width as u64))
    .ok_or_else(|| corrupt("logical inventory binding exceeds address space"))
}

macro_rules! successor {
    ($table:literal, $bound:literal) => {
        concat!(
            "SELECT space, octet_length(value),
                    CASE WHEN octet_length(key) <= ?1 THEN key END FROM ",
            $table,
            " WHERE ",
            $bound,
            " ORDER BY space, key LIMIT 1"
        )
    };
}

fn successor_query(table: PointTable, after: bool) -> &'static str {
    match (table, after) {
        (PointTable::Record, false) => successor!("pigiron_record", "space >= ?2"),
        (PointTable::Record, true) => successor!("pigiron_record", "(space, key) > (?2, ?3)"),
        (PointTable::Collection, false) => successor!("pigiron_collection", "space >= ?2"),
        (PointTable::Collection, true) => {
            successor!("pigiron_collection", "(space, key) > (?2, ?3)")
        }
        (
            PointTable::WeakMembership
            | PointTable::WeakValue
            | PointTable::FinalizationCell
            | PointTable::FinalizationHeld,
            _,
        ) => {
            unreachable!("layout-3 logical inventory cannot enumerate weak collection tables")
        }
    }
}

fn plain_next(
    read: &mut CommittedRead<'_>,
    table: PointTable,
    after: Option<&PointKey>,
    check_width: fn(&PointKey, u64) -> Result<(), StoreError>,
) -> Result<Progress, StoreError> {
    if !read.reserve(1, 17 + after.map_or(0, |key| key.key.len() as u64)) {
        return Ok(Progress::Deferred);
    }
    let remaining = i64::try_from(read.meter.remaining_bytes()).unwrap_or(i64::MAX);
    let row = read.meter.query(
        read.connection,
        successor_query(table, after.is_some()),
        |statement| {
            let row = |row: &rusqlite::Row<'_>| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, u64>(1)?,
                    row.get::<_, Option<Vec<u8>>>(2)?,
                ))
            };
            match after {
                Some(key) => statement.query_row(params![remaining, key.space as u8, key.key], row),
                None => statement.query_row(params![remaining, i64::MIN], row),
            }
            .optional()
        },
    )?;
    let Some((space, width, key)) = row else {
        if !read.reserve(0, 3) {
            return Ok(Progress::Deferred);
        }
        return Ok(Progress::Advanced(match table {
            PointTable::Record => Position::Collection(None),
            PointTable::Collection => Position::Pack(pack::Position::Start),
            PointTable::WeakMembership
            | PointTable::WeakValue
            | PointTable::FinalizationCell
            | PointTable::FinalizationHeld => {
                unreachable!("layout-3 logical inventory cannot enumerate weak collection tables")
            }
        }));
    };
    // SQL guards the returned key against the remaining grant. Count it even
    // when the selected row has an invalid namespace.
    read.meter.work.logical_bytes += key.as_ref().map_or(0, |key| key.len() as u64);
    let space =
        decode_space(space).ok_or_else(|| corrupt("invalid logical inventory namespace"))?;
    let Some(key) = key else {
        return Ok(Progress::Deferred);
    };
    let key = PointKey { space, key };
    if !matches!(
        (table, Layout::PackedSet.table(&key)),
        (PointTable::Record, PointTable::Record) | (PointTable::Collection, PointTable::Collection)
    ) {
        return Err(corrupt("logical inventory point is in the wrong table"));
    }
    check_width(&key, width)?;
    if mask_pack::is_packed_address(&key) {
        return if pack::validate_spill(read, &key, width)? && read.reserve(0, 3) {
            Ok(Progress::Advanced(Position::Collection(Some(key))))
        } else {
            Ok(Progress::Deferred)
        };
    }
    let key_width = key.key.len() as u64;
    let position_width = 3 + key_width;
    // The successor returned the body width without reading its contents.
    // Leave room for the exact probe and the copied exclusive position.
    if width
        .checked_add(9 + key_width)
        .and_then(|bytes| bytes.checked_add(position_width))
        .is_none_or(|required| required > read.meter.remaining_bytes())
    {
        return Ok(Progress::Deferred);
    }
    match read_plain_point(read.connection, table, &key, read.meter, None, None)? {
        InventoryPointProgress::Deferred => Ok(Progress::Deferred),
        InventoryPointProgress::Missing => Err(corrupt("logical inventory successor disappeared")),
        InventoryPointProgress::Point(value) => {
            if !read.reserve(0, position_width) {
                return Ok(Progress::Deferred);
            }
            let position = match table {
                PointTable::Record => Position::Record(Some(key.clone())),
                PointTable::Collection => Position::Collection(Some(key.clone())),
                PointTable::WeakMembership
                | PointTable::WeakValue
                | PointTable::FinalizationCell
                | PointTable::FinalizationHeld => {
                    unreachable!(
                        "layout-3 logical inventory cannot enumerate weak collection tables"
                    )
                }
            };
            Ok(Progress::Point {
                position,
                key,
                value,
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn logical_record_and_collection_successors_seek_both_index_columns() {
        let connection = rusqlite::Connection::open_in_memory().unwrap();
        let (records, collection) = super::super::MAP_AND_SET_TABLES;
        connection.execute_batch(records).unwrap();
        connection.execute_batch(collection).unwrap();
        for table in [PointTable::Record, PointTable::Collection] {
            for after in [false, true] {
                let sql = format!("EXPLAIN {}", successor_query(table, after));
                let mut statement = connection.prepare(&sql).unwrap();
                let row = |row: &rusqlite::Row<'_>| {
                    Ok((row.get::<_, String>(1)?, row.get::<_, Option<String>>(5)?))
                };
                let opcodes = if after {
                    statement.query_map(params![100, Space::Heap as u8, b"cursor"], row)
                } else {
                    statement.query_map(params![100, i64::MIN], row)
                }
                .unwrap()
                .collect::<rusqlite::Result<Vec<_>>>()
                .unwrap();
                let width = if after { "2" } else { "1" };
                assert!(
                    opcodes.iter().any(|(opcode, seek_width)| {
                        matches!(opcode.as_str(), "SeekGE" | "SeekGT")
                            && seek_width.as_deref() == Some(width)
                    }),
                    "{opcodes:?}"
                );
                assert!(
                    opcodes.iter().all(|(opcode, _)| {
                        !matches!(
                            opcode.as_str(),
                            "Rewind" | "Sort" | "SorterOpen" | "OpenAutoindex"
                        )
                    }),
                    "{opcodes:?}"
                );
            }
        }
    }
}
