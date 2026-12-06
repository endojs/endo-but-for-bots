//! Native checkpoint storage for one lineage on a durable local filesystem.
//!
//! Keep the database and its WAL together when reopening. Use [SqliteStore::backup]
//! to copy a live database. The embedding owns the database path and its lineage.

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::time::Duration;

use rusqlite::backup::{Backup, StepResult};
use rusqlite::{
    params, Connection, Error, ErrorCode, OpenFlags, OptionalExtension, StatementStatus,
};

pub use crate::store::{
    Change, Checkpoint, Head, NextHead, OutboundRecord, Output, PointKey, Publication,
    Reconciliation, Space, StoreError, StoreErrorKind,
};

use crate::store::{
    add_frontier, bounded_artifact_len, consumer_format, incompatible_format,
    is_canonical_frontier, problem, selected_format, validate_artifact_key, ConsumerEnrollment,
    Store, StoreGroup, AGGREGATE_ERROR_CONSUMER_MESSAGE_DELIVERY_FORMAT, AGGREGATE_ERROR_FORMAT,
    ARGUMENTS_OBJECT_CONSUMER_MESSAGE_DELIVERY_FORMAT, ARGUMENTS_OBJECT_FORMAT,
    ARRAY_CALLBACK_METHODS_CONSUMER_MESSAGE_DELIVERY_FORMAT, ARRAY_CALLBACK_METHODS_FORMAT,
    ARRAY_METHODS_FORMAT, ARRAY_PROTOTYPE_TO_STRING_CONSUMER_MESSAGE_DELIVERY_FORMAT,
    ARRAY_PROTOTYPE_TO_STRING_FORMAT, ARRAY_REDUCTION_CONSUMER_MESSAGE_DELIVERY_FORMAT,
    ARRAY_REDUCTION_FORMAT, ASSIGNMENT_PATTERNS_CONSUMER_MESSAGE_DELIVERY_FORMAT,
    ASSIGNMENT_PATTERNS_FORMAT, ASYNC_FORMAT, ASYNC_GENERATORS_CONSUMER_MESSAGE_DELIVERY_FORMAT,
    ASYNC_GENERATORS_FORMAT, ASYNC_ITERATION_CONSUMER_MESSAGE_DELIVERY_FORMAT,
    ASYNC_ITERATION_FORMAT, BASE_CLASSES_CONSUMER_MESSAGE_DELIVERY_FORMAT, BASE_CLASSES_FORMAT,
    BIGINT_ARITHMETIC_CONSUMER_MESSAGE_DELIVERY_FORMAT, BIGINT_ARITHMETIC_FORMAT,
    BIGINT_COMPARISONS_CONSUMER_MESSAGE_DELIVERY_FORMAT, BIGINT_COMPARISONS_FORMAT,
    BIGINT_OBJECTS_CONSUMER_MESSAGE_DELIVERY_FORMAT, BIGINT_OBJECTS_FORMAT,
    BIGINT_OPERATORS_CONSUMER_MESSAGE_DELIVERY_FORMAT, BIGINT_OPERATORS_FORMAT,
    BIGINT_PRIMITIVE_CONSUMER_MESSAGE_DELIVERY_FORMAT, BIGINT_PRIMITIVE_FORMAT, BINDINGS_FORMAT,
    BINDING_PATTERNS_FORMAT, BITWISE_CONSUMER_MESSAGE_DELIVERY_FORMAT, BITWISE_FORMAT,
    BOUND_FUNCTIONS_FORMAT, BOXED_SCALARS_CONSUMER_MESSAGE_DELIVERY_FORMAT, BOXED_SCALARS_FORMAT,
    COALESCING_FORMAT, CONSUMER_MESSAGE_DELIVERY_FORMAT,
    DERIVED_CLASSES_CONSUMER_MESSAGE_DELIVERY_FORMAT, DERIVED_CLASSES_FORMAT,
    DURABLE_SET_CONSUMER_MESSAGE_DELIVERY_FORMAT, DURABLE_SET_FORMAT, EXACT_MATH_FORMAT,
    EXCEPTION_FORMAT, EXPONENTIATION_FORMAT, FINALIZATION_CELLS_FORMAT,
    FINALIZATION_CLEANUP_FORMAT, FORMAT, FOR_IN_FORMAT,
    GENERATORS_CONSUMER_MESSAGE_DELIVERY_FORMAT, GENERATORS_FORMAT, GUEST_SYMBOLS_FORMAT,
    ITERATORS_FORMAT, JSON_CONSUMER_MESSAGE_DELIVERY_FORMAT, JSON_FORMAT,
    LARGE_BYTE_VIEWS_CONSUMER_MESSAGE_DELIVERY_FORMAT, LARGE_BYTE_VIEWS_FORMAT,
    MAP_ITERATION_FORMAT, NAMED_ASYNC_FUNCTIONS_CONSUMER_MESSAGE_DELIVERY_FORMAT,
    NAMED_ASYNC_FUNCTIONS_FORMAT, NATIVE_ERRORS_CONSUMER_MESSAGE_DELIVERY_FORMAT,
    NATIVE_ERRORS_FORMAT, NEW_TARGET_CONSUMER_MESSAGE_DELIVERY_FORMAT, NEW_TARGET_FORMAT,
    OBJECT_DESCRIPTORS_CONSUMER_MESSAGE_DELIVERY_FORMAT, OBJECT_DESCRIPTORS_FORMAT,
    OBJECT_ENUMERATION_FORMAT, OBJECT_METHODS_FORMAT, OBJECT_REST_SPREAD_FORMAT,
    OPTIONAL_CHAINS_AND_LOGICAL_ASSIGNMENT_CONSUMER_MESSAGE_DELIVERY_FORMAT,
    OPTIONAL_CHAINS_AND_LOGICAL_ASSIGNMENT_FORMAT,
    PRIVATE_CLASS_ELEMENTS_CONSUMER_MESSAGE_DELIVERY_FORMAT, PRIVATE_CLASS_ELEMENTS_FORMAT,
    PROMISE_COMBINATORS_CONSUMER_MESSAGE_DELIVERY_FORMAT, PROMISE_COMBINATORS_FORMAT,
    PROMISE_FORMAT, PROMISE_METHODS_FORMAT, PROXY_CONSUMER_MESSAGE_DELIVERY_FORMAT, PROXY_FORMAT,
    PUBLIC_CLASS_ELEMENTS_CONSUMER_MESSAGE_DELIVERY_FORMAT, PUBLIC_CLASS_ELEMENTS_FORMAT,
    REFLECTION_KEYS_FORMAT, REFLECT_CALL_CONSUMER_MESSAGE_DELIVERY_FORMAT, REFLECT_CALL_FORMAT,
    REGEXP_CONSUMER_MESSAGE_DELIVERY_FORMAT, REGEXP_FORMAT,
    REGEXP_LOOKAHEAD_CONSUMER_MESSAGE_DELIVERY_FORMAT, REGEXP_LOOKAHEAD_FORMAT,
    REGEXP_PROPERTIES_CONSUMER_MESSAGE_DELIVERY_FORMAT, REGEXP_PROPERTIES_FORMAT,
    SET_COMPOSITION_CONSUMER_MESSAGE_DELIVERY_FORMAT, SET_COMPOSITION_FORMAT, SPREAD_FORMAT,
    STRING_CHAR_CODE_AT_CONSUMER_MESSAGE_DELIVERY_FORMAT, STRING_CHAR_CODE_AT_FORMAT,
    STRING_CODE_UNITS_CONSUMER_MESSAGE_DELIVERY_FORMAT, STRING_CODE_UNITS_FORMAT,
    STRING_FROM_CODE_POINT_CONSUMER_MESSAGE_DELIVERY_FORMAT, STRING_FROM_CODE_POINT_FORMAT,
    STRING_ITERATORS_FORMAT, TEMPLATE_LITERALS_CONSUMER_MESSAGE_DELIVERY_FORMAT,
    TEMPLATE_LITERALS_FORMAT, TYPED_ARRAY_SET_CONSUMER_MESSAGE_DELIVERY_FORMAT,
    TYPED_ARRAY_SET_FORMAT, UINT8ARRAY_ITERATION_CONSUMER_MESSAGE_DELIVERY_FORMAT,
    UINT8ARRAY_ITERATION_FORMAT, WEAK_COLLECTIONS_FORMAT,
};

pub use crate::heap::inventory::{
    classify_point, classify_reachability, AsyncFrameSlotCandidate, AsyncFrameSlotKind,
    AsyncFrameValueEncoding, PointEdge, PointOwner, PointRole, Reachability,
};

#[cfg(feature = "gc-queries")]
pub(crate) mod collection_edits;
#[cfg(feature = "gc-queries")]
pub(crate) mod eligibility_history;
#[cfg(all(feature = "gc-queries", any(test, feature = "native-finalization")))]
pub(crate) use eligibility_history::CleanupIndex;
#[cfg(feature = "gc-queries")]
pub mod ephemeron;
#[cfg(feature = "gc-queries")]
pub mod ephemeron_graph;
mod finalization;
#[cfg(feature = "gc-queries")]
pub mod finalization_eligibility;
#[cfg(feature = "gc-queries")]
pub use finalization_inventory::SqliteFinalizationInventory;
#[cfg(test)]
mod finalization_layout_tests;
#[cfg(all(test, feature = "gc-queries"))]
mod finalization_trace_tests;
mod inventory;
#[cfg(test)]
pub(crate) mod layout_tests;
mod logical_inventory;
pub mod mark;
mod mask_pack;
pub mod positive;
mod profile_publication;
pub mod projection;
mod regexp;
mod transfer;
#[cfg(feature = "gc-queries")]
// The private scratch has no production projection builder yet.
#[allow(dead_code)]
mod weak_incidence_index;
#[cfg(feature = "gc-queries")]
pub mod weak_incidence_pin;

#[cfg(feature = "gc-queries")]
pub use finalization::{SqliteFinalizationSource, SqliteStagedFinalizationSource};
pub use inventory::{
    classify_async_frame_slot, AsyncFrameSlotProgress, AsyncFrameSlotStep,
    InventoryBookmarkProgress, InventoryBookmarkStep, InventoryBudget, InventoryCursor,
    InventoryPointProgress, InventoryPointStep, InventoryProgress, InventorySourceId,
    InventoryStep, InventoryWork,
};
#[cfg(feature = "conformance-cli")]
pub use inventory::{
    RowidInventoryCursor, RowidInventoryProgress, RowidInventoryStep, SqliteInventoryLocatorFixture,
};

pub use logical_inventory::{
    LogicalInventoryCursor, LogicalInventoryProgress, LogicalInventoryStep,
};

const APPLICATION: i64 = 0x50494749; // PIGI
const SHARED_LAYOUT: i64 = 0;
const MAP_LAYOUT: i64 = 1;
const MAP_AND_SET_LAYOUT: i64 = 2;
const PACKED_SET_LAYOUT: i64 = 3;
const WEAK_COLLECTIONS_LAYOUT: i64 = 4;
const FINALIZATION_CELLS_LAYOUT: i64 = 5;
const FINALIZATION_CLEANUP_LAYOUT: i64 = 6;
#[cfg(all(test, feature = "gc-queries"))]
mod cleanup_layout_tests;

const META: &str = "CREATE TABLE pigiron_meta (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    version TEXT NOT NULL,
    revision TEXT CHECK (revision IS NULL OR revision <> ''),
    frontier TEXT NOT NULL,
    consumer BLOB NOT NULL
) STRICT";
const RECORDS: &str = "CREATE TABLE pigiron_record (
    space INTEGER NOT NULL CHECK (space BETWEEN 0 AND 4),
    key BLOB NOT NULL,
    value BLOB NOT NULL,
    PRIMARY KEY (space, key)
) STRICT, WITHOUT ROWID";
const INVENTORY_FIXTURE_RECORDS: &str = "CREATE TABLE pigiron_record (
    inventory_id INTEGER PRIMARY KEY,
    space INTEGER NOT NULL CHECK (space BETWEEN 0 AND 4),
    key BLOB NOT NULL,
    value BLOB NOT NULL,
    UNIQUE (space, key)
) STRICT";
// SQLite records the exact DDL in its schema. Keep the version 1 spelling stable.
macro_rules! split_tables {
    ($families:literal $(, $record_exclusions:literal)?) => {
        (
            concat!(
                "CREATE TABLE pigiron_record (
    space INTEGER NOT NULL CHECK (space BETWEEN 0 AND 4),
    key BLOB NOT NULL,
    value BLOB NOT NULL,
    CHECK (space <> 1 OR substr(key, 1, 1) NOT IN (",
                $families,
                $($record_exclusions,)?
                ")),
    PRIMARY KEY (space, key)
) STRICT, WITHOUT ROWID"
            ),
            concat!(
                "CREATE TABLE pigiron_collection (
    space INTEGER NOT NULL CHECK (space BETWEEN 0 AND 4),
    key BLOB NOT NULL,
    value BLOB NOT NULL,
    CHECK (space = 1 AND substr(key, 1, 1) IN (",
                $families,
                ")),
    PRIMARY KEY (space, key)
) STRICT, WITHOUT ROWID"
            ),
        )
    };
}
const MAP_TABLES: (&str, &str) = split_tables!("X'03', X'04', X'12'");
const MAP_AND_SET_TABLES: (&str, &str) = split_tables!("X'03', X'04', X'12', X'18', X'19', X'1A'");
const WEAK_TABLES: (&str, &str) = split_tables!(
    "X'03', X'04', X'12', X'18', X'19', X'1A'",
    ", X'1C', X'1D', X'1E'"
);
const FINALIZATION_TABLES: (&str, &str) = split_tables!(
    "X'03', X'04', X'12', X'18', X'19', X'1A'",
    ", X'1C', X'1D', X'1E', X'1F', X'20', X'21', X'22'"
);
const CLEANUP_TABLES: (&str, &str) = split_tables!(
    "X'03', X'04', X'12', X'18', X'19', X'1A'",
    ", X'1C', X'1D', X'1E', X'1F', X'20', X'21', X'22', X'23', X'24'"
);
// Keep payload BLOBs out of the composite indexes. SQLite can seek either
// index without comparing overflow records from neighboring payload rows.
// The longest cell-table key is the token index: prefix (1), owner (8),
// token width (1), token suffix (up to 130) and cell ordinal (8).
// The held key has only the prefix, owner and cell ordinal.
macro_rules! cell_table {
    ($prefixes:literal) => {
        concat!(
            "CREATE TABLE pigiron_finalization_cell (
    space INTEGER NOT NULL CHECK (space BETWEEN 0 AND 4),
    key BLOB NOT NULL CHECK (length(key) <= 148),
    value BLOB NOT NULL,
    CHECK (space = 1 AND substr(key, 1, 1) IN (",
            $prefixes,
            ")),
    PRIMARY KEY (space, key)
) STRICT"
        )
    };
}
const FINALIZATION_CELL: &str = cell_table!("X'1F', X'20', X'22'");
const CLEANUP_CELL: &str = cell_table!("X'1F', X'20', X'22', X'23', X'24'");
const FINALIZATION_HELD: &str = "CREATE TABLE pigiron_finalization_held (
    space INTEGER NOT NULL CHECK (space BETWEEN 0 AND 4),
    key BLOB NOT NULL CHECK (length(key) <= 17),
    value BLOB NOT NULL,
    CHECK (space = 1 AND substr(key, 1, 1) = X'21'),
    PRIMARY KEY (space, key)
) STRICT";
const WEAK_MEMBERSHIP: &str = "CREATE TABLE pigiron_weak_membership (
    space INTEGER NOT NULL CHECK (space BETWEEN 0 AND 4),
    key BLOB NOT NULL,
    value BLOB NOT NULL,
    CHECK (space = 1 AND substr(key, 1, 1) IN (X'1C', X'1E')),
    PRIMARY KEY (space, key)
) STRICT, WITHOUT ROWID";
const WEAK_VALUE: &str = "CREATE TABLE pigiron_weak_value (
    space INTEGER NOT NULL CHECK (space BETWEEN 0 AND 4),
    key BLOB NOT NULL,
    value BLOB NOT NULL,
    CHECK (space = 1 AND substr(key, 1, 1) = X'1D'),
    PRIMARY KEY (space, key)
) STRICT, WITHOUT ROWID";
const OUTBOX: &str = "CREATE TABLE pigiron_outbox (
    revision TEXT NOT NULL CHECK (revision <> ''),
    ordinal INTEGER NOT NULL CHECK (ordinal >= 0),
    tag INTEGER NOT NULL CHECK (tag BETWEEN 0 AND 4294967295),
    payload BLOB NOT NULL,
    PRIMARY KEY (revision, ordinal)
) STRICT, WITHOUT ROWID";
const PENDING: &str = "CREATE TEMP TABLE pending_output (
    ordinal INTEGER PRIMARY KEY,
    tag INTEGER NOT NULL,
    payload BLOB NOT NULL
) STRICT";

// SQLITE-LAYOUT-1, SQLITE-POINT-LOOKUP-1: the record and outbox tables are their
// primary indexes. The caller encodes collection entries as individual keys;
// the adapter performs no application-level indexing or cache population.

#[derive(Clone, Copy)]
enum Layout {
    Shared,
    Map,
    MapAndSet,
    PackedSet,
    WeakCollections,
    FinalizationCells,
    FinalizationCleanup,
}

#[derive(Clone, Copy)]
enum PointTable {
    Record,
    Collection,
    WeakMembership,
    WeakValue,
    FinalizationCell,
    FinalizationHeld,
}

macro_rules! point_sql {
    ($table:expr, $before:literal, $after:literal) => {
        match $table {
            PointTable::Record => concat!($before, "pigiron_record", $after),
            PointTable::Collection => concat!($before, "pigiron_collection", $after),
            PointTable::WeakMembership => concat!($before, "pigiron_weak_membership", $after),
            PointTable::WeakValue => concat!($before, "pigiron_weak_value", $after),
            PointTable::FinalizationCell => concat!($before, "pigiron_finalization_cell", $after),
            PointTable::FinalizationHeld => concat!($before, "pigiron_finalization_held", $after),
        }
    };
}

#[cfg(feature = "gc-queries")]
mod finalization_inventory;

impl PointTable {
    fn bounded(self) -> &'static str {
        point_sql!(
            self,
            "SELECT CASE WHEN length(value) <= ?3 THEN value END FROM ",
            " WHERE space = ?1 AND key = ?2"
        )
    }

    fn length(self) -> &'static str {
        point_sql!(
            self,
            "SELECT length(value) FROM ",
            " WHERE space = ?1 AND key = ?2"
        )
    }

    fn read(self) -> &'static str {
        point_sql!(self, "SELECT value FROM ", " WHERE space = ?1 AND key = ?2")
    }

    fn put(self) -> &'static str {
        point_sql!(
            self,
            "INSERT INTO ",
            " VALUES (?1, ?2, ?3) ON CONFLICT (space, key) DO UPDATE SET value = excluded.value"
        )
    }

    fn delete(self) -> &'static str {
        point_sql!(self, "DELETE FROM ", " WHERE space = ?1 AND key = ?2")
    }
}

impl Layout {
    fn table(self, key: &PointKey) -> PointTable {
        self.table_for(key.space, key.key.first().copied())
    }

    fn table_for(self, space: Space, prefix: Option<u8>) -> PointTable {
        if space != Space::Heap {
            return PointTable::Record;
        }
        if matches!(self, Self::FinalizationCleanup) {
            return match prefix {
                Some(0x23 | 0x24) => PointTable::FinalizationCell,
                _ => Self::FinalizationCells.table_for(space, prefix),
            };
        }
        match (self, prefix) {
            (
                Self::Map
                | Self::MapAndSet
                | Self::PackedSet
                | Self::WeakCollections
                | Self::FinalizationCells,
                Some(3 | 4 | 0x12),
            )
            | (
                Self::MapAndSet | Self::PackedSet | Self::WeakCollections | Self::FinalizationCells,
                Some(0x18..=0x1a),
            ) => PointTable::Collection,
            (Self::WeakCollections | Self::FinalizationCells, Some(0x1c | 0x1e)) => {
                PointTable::WeakMembership
            }
            (Self::WeakCollections | Self::FinalizationCells, Some(0x1d)) => PointTable::WeakValue,
            (Self::FinalizationCells, Some(0x1f | 0x20 | 0x22)) => PointTable::FinalizationCell,
            (Self::FinalizationCells, Some(0x21)) => PointTable::FinalizationHeld,
            _ => PointTable::Record,
        }
    }

    fn check(connection: &Connection, inventory_locator_fixture: bool) -> Result<Self, StoreError> {
        let physical = physical_version(connection)?;
        #[cfg(not(feature = "gc-queries"))]
        if physical == FINALIZATION_CLEANUP_LAYOUT {
            return Err(incompatible_format());
        }
        if inventory_locator_fixture && physical != SHARED_LAYOUT {
            return Err(incompatible_format());
        }
        if physical <= MAP_AND_SET_LAYOUT {
            let mixed: bool = connection
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM sqlite_schema
                    WHERE name = 'pigiron_set_mask_pack' COLLATE NOCASE)",
                    [],
                    |row| row.get(0),
                )
                .map_err(database_error)?;
            if mixed {
                return Err(problem(
                    StoreErrorKind::Corrupt,
                    "mixed SQLite point layouts",
                ));
            }
        }
        if physical <= PACKED_SET_LAYOUT {
            let mixed: bool = connection
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM sqlite_schema
                    WHERE name COLLATE NOCASE IN ('pigiron_weak_membership', 'pigiron_weak_value'))",
                    [],
                    |row| row.get(0),
                )
                .map_err(database_error)?;
            if mixed {
                return Err(problem(
                    StoreErrorKind::Corrupt,
                    "mixed SQLite point layouts",
                ));
            }
        }
        if physical <= WEAK_COLLECTIONS_LAYOUT {
            let mixed: bool = connection
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM sqlite_schema
                    WHERE name COLLATE NOCASE IN ('pigiron_finalization_cell', 'pigiron_finalization_held'))",
                    [],
                    |row| row.get(0),
                )
                .map_err(database_error)?;
            if mixed {
                return Err(problem(
                    StoreErrorKind::Corrupt,
                    "mixed SQLite point layouts",
                ));
            }
        }
        match physical {
            SHARED_LAYOUT => {
                let shared_records = if inventory_locator_fixture {
                    INVENTORY_FIXTURE_RECORDS
                } else {
                    RECORDS
                };
                check_schema(connection, "pigiron_record", shared_records)?;
                let mixed: bool = connection
                    .query_row(
                        "SELECT EXISTS(SELECT 1 FROM sqlite_schema
                            WHERE name = 'pigiron_collection' COLLATE NOCASE)",
                        [],
                        |row| row.get(0),
                    )
                    .map_err(database_error)?;
                if mixed {
                    return Err(problem(
                        StoreErrorKind::Corrupt,
                        "mixed SQLite point layouts",
                    ));
                }
                Ok(Self::Shared)
            }
            version @ (MAP_LAYOUT
            | MAP_AND_SET_LAYOUT
            | PACKED_SET_LAYOUT
            | WEAK_COLLECTIONS_LAYOUT
            | FINALIZATION_CELLS_LAYOUT
            | FINALIZATION_CLEANUP_LAYOUT) => {
                let (layout, (records, collection)) = match version {
                    MAP_LAYOUT => (Self::Map, MAP_TABLES),
                    MAP_AND_SET_LAYOUT => (Self::MapAndSet, MAP_AND_SET_TABLES),
                    PACKED_SET_LAYOUT => (Self::PackedSet, MAP_AND_SET_TABLES),
                    WEAK_COLLECTIONS_LAYOUT => (Self::WeakCollections, WEAK_TABLES),
                    FINALIZATION_CELLS_LAYOUT => (Self::FinalizationCells, FINALIZATION_TABLES),
                    _ => (Self::FinalizationCleanup, CLEANUP_TABLES),
                };
                if layout.has_weak_partitions() {
                    check_schema(connection, "pigiron_weak_membership", WEAK_MEMBERSHIP)?;
                    check_schema(connection, "pigiron_weak_value", WEAK_VALUE)?;
                }
                if matches!(layout, Self::FinalizationCells | Self::FinalizationCleanup) {
                    let cell = if matches!(layout, Self::FinalizationCleanup) {
                        #[cfg(feature = "gc-queries")]
                        eligibility_history::check_schema(connection)?;
                        CLEANUP_CELL
                    } else {
                        FINALIZATION_CELL
                    };
                    check_schema(connection, "pigiron_finalization_cell", cell)?;
                    check_schema(connection, "pigiron_finalization_held", FINALIZATION_HELD)?;
                }
                if layout.has_packed_masks() {
                    check_schema(connection, "pigiron_set_mask_pack", mask_pack::SCHEMA)?;
                }
                check_schema(connection, "pigiron_record", records)?;
                check_schema(connection, "pigiron_collection", collection)?;
                Ok(layout)
            }
            version => Err(problem(
                StoreErrorKind::UnsupportedFormat,
                format!("SQLite physical layout {version}"),
            )),
        }
    }

    fn has_packed_masks(self) -> bool {
        matches!(self, Self::PackedSet) || self.has_weak_partitions()
    }

    fn has_weak_partitions(self) -> bool {
        matches!(
            self,
            Self::WeakCollections | Self::FinalizationCells | Self::FinalizationCleanup
        )
    }

    fn check_profile(self, format: &str) -> Result<(), StoreError> {
        let compatible = match self {
            Self::WeakCollections => format == WEAK_COLLECTIONS_FORMAT,
            Self::FinalizationCells => format == FINALIZATION_CELLS_FORMAT,
            Self::FinalizationCleanup => format == FINALIZATION_CLEANUP_FORMAT,
            _ => !matches!(
                format,
                WEAK_COLLECTIONS_FORMAT | FINALIZATION_CELLS_FORMAT | FINALIZATION_CLEANUP_FORMAT
            ),
        };
        if compatible {
            Ok(())
        } else {
            Err(incompatible_format())
        }
    }

    fn require_packed_set_layout(self) -> Result<(), StoreError> {
        if matches!(self, Self::PackedSet) {
            Ok(())
        } else {
            Err(problem(
                StoreErrorKind::UnsupportedFormat,
                "This native development profile requires SQLite layout 3",
            ))
        }
    }

    fn occupied(self, connection: &Connection) -> Result<bool, StoreError> {
        let sql = match self {
            Self::Shared => "SELECT EXISTS(SELECT 1 FROM pigiron_record)",
            Self::PackedSet => {
                "SELECT EXISTS(SELECT 1 FROM pigiron_record)
                OR EXISTS(SELECT 1 FROM pigiron_collection)
                OR EXISTS(SELECT 1 FROM pigiron_set_mask_pack)"
            }
            Self::WeakCollections => {
                "SELECT EXISTS(SELECT 1 FROM pigiron_record)
                OR EXISTS(SELECT 1 FROM pigiron_collection)
                OR EXISTS(SELECT 1 FROM pigiron_set_mask_pack)
                OR EXISTS(SELECT 1 FROM pigiron_weak_membership)
                OR EXISTS(SELECT 1 FROM pigiron_weak_value)"
            }
            Self::FinalizationCleanup => {
                if Self::FinalizationCells.occupied(connection)? {
                    return Ok(true);
                }
                "SELECT EXISTS(SELECT 1 FROM pigiron_gc_clock)
                OR EXISTS(SELECT 1 FROM pigiron_gc_pending)
                OR EXISTS(SELECT 1 FROM pigiron_gc_delta)"
            }
            Self::FinalizationCells => {
                "SELECT EXISTS(SELECT 1 FROM pigiron_record)
                OR EXISTS(SELECT 1 FROM pigiron_collection)
                OR EXISTS(SELECT 1 FROM pigiron_set_mask_pack)
                OR EXISTS(SELECT 1 FROM pigiron_weak_membership)
                OR EXISTS(SELECT 1 FROM pigiron_weak_value)
                OR EXISTS(SELECT 1 FROM pigiron_finalization_cell)
                OR EXISTS(SELECT 1 FROM pigiron_finalization_held)"
            }
            Self::Map | Self::MapAndSet => {
                "SELECT EXISTS(SELECT 1 FROM pigiron_record)
                OR EXISTS(SELECT 1 FROM pigiron_collection)"
            }
        };
        connection
            .query_row(sql, [], |row| row.get(0))
            .map_err(database_error)
    }
}

/// Cumulative record-boundary observations for this handle.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct SqliteWork {
    pub read_records: u64,
    pub read_bytes: u64,
    pub written_records: u64,
    pub written_bytes: u64,
    /// Includes the steps separately reported by `regexp_schema_work`.
    pub vm_steps: u64,
    /// Excludes full scans of SQLite's schema catalog during RegExp validation.
    pub fullscan_steps: u64,
}

/// Work spent inspecting the SQLite schema for native RegExp validation.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct SqliteRegexpSchemaWork {
    pub statements: u64,
    pub vm_steps: u64,
    /// SQLite full-scan steps over the schema catalog only.
    pub fullscan_steps: u64,
}

/// A native SQLite store with revision-token snapshots. Each read starts a
/// transaction and returns stale if SQLite observes a different head.
pub struct SqliteStore {
    path: PathBuf,
    reader: Connection,
    layout: Layout,
    inventory_locator_fixture: bool,
    #[cfg(feature = "native-finalization")]
    finalization_registry: bool,
    work: Cell<SqliteWork>,
    regexp_schema_work: Cell<SqliteRegexpSchemaWork>,
}

/// A private writer. Dropping a live group closes its connection and rolls it back.
pub struct SqliteGroup<'a> {
    connection: Option<Connection>,
    store: &'a SqliteStore,
    expected: Option<Head>,
    format: &'static str,
    consumer_lineage: Option<[u8; 32]>,
    staged: bool,
    delivery: Option<Delivery>,
    completed: u64,
    output_count: i64,
    output_bytes: u64,
    mask_cache: mask_pack::Cache,
    profile_checks: profile_publication::PublicationChecks,
    #[cfg(all(feature = "gc-queries", any(test, feature = "native-finalization")))]
    cleanup_history: Option<std::rc::Rc<()>>,
}

struct Delivery {
    first_output: i64,
    prior_output_bytes: u64,
}

// SQLITE-ERRORS-1: SQLite extended codes and the original error text survive
// classification. Type failures at the record boundary are malformed storage.
pub(crate) fn database_error(error: Error) -> StoreError {
    let (kind, extended) = match &error {
        Error::SqliteFailure(cause, _) | Error::SqlInputError { error: cause, .. } => {
            let kind = match cause.code {
                ErrorCode::DatabaseBusy | ErrorCode::DatabaseLocked => StoreErrorKind::Contention,
                ErrorCode::DatabaseCorrupt | ErrorCode::NotADatabase => StoreErrorKind::Corrupt,
                _ => StoreErrorKind::Storage,
            };
            (kind, Some(cause.extended_code))
        }
        Error::InvalidColumnType(..)
        | Error::IntegralValueOutOfRange(..)
        | Error::FromSqlConversionFailure(..)
        | Error::Utf8Error(..)
        | Error::QueryReturnedNoRows => (StoreErrorKind::Corrupt, None),
        _ => (StoreErrorKind::Storage, None),
    };
    match extended {
        Some(code) => problem(kind, format!("SQLite extended code {code}: {error}")),
        None => problem(kind, error.to_string()),
    }
}

fn connect(path: &Path, flags: OpenFlags) -> Result<Connection, StoreError> {
    let connection = Connection::open_with_flags(path, flags | OpenFlags::SQLITE_OPEN_NO_MUTEX)
        .map_err(database_error)?;
    connection
        .busy_timeout(Duration::ZERO)
        .map_err(database_error)?;
    connection
        .pragma_update(None, "trusted_schema", false)
        .map_err(database_error)?;
    Ok(connection)
}

// SQLITE-DURABILITY-1: verify both pragmas. synchronous is per connection.
fn configure_writer(connection: &Connection, enable_wal: bool) -> Result<(), StoreError> {
    let mut mode: String = connection
        .pragma_query_value(None, "journal_mode", |row| row.get(0))
        .map_err(database_error)?;
    if mode != "wal" && enable_wal {
        mode = connection
            .query_row("PRAGMA journal_mode = WAL", [], |row| row.get(0))
            .map_err(database_error)?;
    }
    connection
        .pragma_update(None, "synchronous", "FULL")
        .map_err(database_error)?;
    let synchronous: i64 = connection
        .pragma_query_value(None, "synchronous", |row| row.get(0))
        .map_err(database_error)?;
    if mode != "wal" || synchronous != 2 {
        return Err(problem(
            StoreErrorKind::Storage,
            "SQLite requires WAL and synchronous=FULL",
        ));
    }
    // SQLite 3.45 can race when a connection checkpoints while another writes.
    // Allow exclusive last-connection cleanup; the host can arrange maintenance
    // only while it excludes publishers for the entire lineage.
    connection
        .pragma_update(None, "wal_autocheckpoint", 0)
        .map_err(database_error)?;
    Ok(())
}

fn application(connection: &Connection) -> Result<i64, StoreError> {
    connection
        .pragma_query_value(None, "application_id", |row| row.get(0))
        .map_err(database_error)
}

fn schema_empty(connection: &Connection) -> Result<bool, StoreError> {
    connection
        .query_row(
            "SELECT NOT EXISTS(SELECT 1 FROM sqlite_schema)",
            [],
            |row| row.get(0),
        )
        .map_err(database_error)
}

fn physical_version(connection: &Connection) -> Result<i64, StoreError> {
    connection
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .map_err(database_error)
}

fn uninitialized(connection: &Connection) -> Result<bool, StoreError> {
    Ok(schema_empty(connection)?
        && application(connection)? == 0
        && physical_version(connection)? == SHARED_LAYOUT)
}

// STORE-COMPATIBILITY-1: id and version are the stable format discriminator.
// Read them before making any assumptions about the remainder of the schema.
fn check_format(connection: &Connection, allow_cleanup: bool) -> Result<(), StoreError> {
    let version: String = connection
        .query_row("SELECT version FROM pigiron_meta WHERE id = 1", [], |row| {
            row.get(0)
        })
        .map_err(|error| match &error {
            Error::SqliteFailure(cause, _) | Error::SqlInputError { error: cause, .. }
                if cause.code == ErrorCode::Unknown =>
            {
                problem(
                    StoreErrorKind::Corrupt,
                    format!("invalid format discriminator: {error}"),
                )
            }
            _ => database_error(error),
        })?;
    if version == FINALIZATION_CLEANUP_FORMAT && !allow_cleanup {
        return Err(incompatible_format());
    }
    validate_format(&version)
}

fn validate_format(version: &str) -> Result<(), StoreError> {
    match version {
        FORMAT
        | PROMISE_FORMAT
        | ASYNC_FORMAT
        | EXCEPTION_FORMAT
        | BINDINGS_FORMAT
        | ITERATORS_FORMAT
        | MAP_ITERATION_FORMAT
        | BOUND_FUNCTIONS_FORMAT
        | SPREAD_FORMAT
        | OBJECT_REST_SPREAD_FORMAT
        | OBJECT_METHODS_FORMAT
        | EXACT_MATH_FORMAT
        | ARRAY_METHODS_FORMAT
        | COALESCING_FORMAT
        | EXPONENTIATION_FORMAT
        | BITWISE_FORMAT
        | BOXED_SCALARS_FORMAT
        | DURABLE_SET_FORMAT
        | SET_COMPOSITION_FORMAT
        | NATIVE_ERRORS_FORMAT
        | AGGREGATE_ERROR_FORMAT
        | GENERATORS_FORMAT
        | PROMISE_COMBINATORS_FORMAT
        | TEMPLATE_LITERALS_FORMAT
        | UINT8ARRAY_ITERATION_FORMAT
        | BASE_CLASSES_FORMAT
        | NEW_TARGET_FORMAT
        | DERIVED_CLASSES_FORMAT
        | REFLECT_CALL_FORMAT
        | ARGUMENTS_OBJECT_FORMAT
        | PUBLIC_CLASS_ELEMENTS_FORMAT
        | PRIVATE_CLASS_ELEMENTS_FORMAT
        | OPTIONAL_CHAINS_AND_LOGICAL_ASSIGNMENT_FORMAT
        | ASYNC_ITERATION_FORMAT
        | ASYNC_GENERATORS_FORMAT
        | ASSIGNMENT_PATTERNS_FORMAT
        | REGEXP_FORMAT
        | REGEXP_LOOKAHEAD_FORMAT
        | STRING_CODE_UNITS_FORMAT
        | BIGINT_PRIMITIVE_FORMAT
        | BIGINT_ARITHMETIC_FORMAT
        | STRING_CHAR_CODE_AT_FORMAT
        | ARRAY_CALLBACK_METHODS_FORMAT
        | LARGE_BYTE_VIEWS_FORMAT
        | TYPED_ARRAY_SET_FORMAT
        | NAMED_ASYNC_FUNCTIONS_FORMAT
        | ARRAY_REDUCTION_FORMAT
        | REGEXP_PROPERTIES_FORMAT
        | STRING_FROM_CODE_POINT_FORMAT
        | ARRAY_PROTOTYPE_TO_STRING_FORMAT
        | BIGINT_OBJECTS_FORMAT
        | BIGINT_COMPARISONS_FORMAT
        | BIGINT_OPERATORS_FORMAT
        | OBJECT_DESCRIPTORS_FORMAT
        | JSON_FORMAT
        | PROXY_FORMAT
        | OBJECT_ENUMERATION_FORMAT
        | crate::store::REGEXP_MODIFIERS_FORMAT
        | crate::store::ARRAY_SEARCH_FORMAT
        | crate::store::NUMERIC_GLOBALS_FORMAT
        | FINALIZATION_CELLS_FORMAT
        | WEAK_COLLECTIONS_FORMAT
        | GUEST_SYMBOLS_FORMAT
        | REFLECTION_KEYS_FORMAT
        | FOR_IN_FORMAT
        | PROMISE_METHODS_FORMAT
        | STRING_ITERATORS_FORMAT
        | BINDING_PATTERNS_FORMAT => Ok(()),
        #[cfg(all(feature = "gc-queries", any(test, feature = "native-finalization")))]
        FINALIZATION_CLEANUP_FORMAT => Ok(()),
        "" => Err(problem(StoreErrorKind::Corrupt, "empty format version")),
        version if consumer_format(version).is_some() => Ok(()),
        _ => Err(problem(
            StoreErrorKind::UnsupportedFormat,
            format!("format {version:?}"),
        )),
    }
}

fn check_schema(connection: &Connection, name: &str, expected: &str) -> Result<(), StoreError> {
    let sql: String = connection
        .query_row(
            "SELECT sql FROM sqlite_schema WHERE type = 'table' AND name = ?1",
            [name],
            |row| row.get(0),
        )
        .map_err(database_error)?;
    if sql != expected {
        return Err(problem(
            StoreErrorKind::Corrupt,
            format!("unexpected SQLite schema for {name}"),
        ));
    }
    Ok(())
}

fn revision(head: Option<&Head>) -> Option<&str> {
    head.map(|head| head.revision.as_str())
}

const READ_HEAD: &str =
    "SELECT version, revision, frontier, consumer FROM pigiron_meta WHERE id = 1";

type HeadRow = (String, Option<String>, String, Vec<u8>);

fn head_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<HeadRow> {
    Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
}

fn head_bytes((version, revision, frontier, consumer): &HeadRow) -> usize {
    version.len() + revision.as_ref().map_or(0, String::len) + frontier.len() + consumer.len()
}

fn decode_head(
    (format_version, revision, frontier, consumer): HeadRow,
) -> Result<Option<Head>, StoreError> {
    validate_format(&format_version)?;
    if !is_canonical_frontier(&frontier) {
        return Err(problem(StoreErrorKind::Corrupt, "invalid input frontier"));
    }
    match revision {
        None if format_version == FORMAT && frontier == "0" && consumer.is_empty() => Ok(None),
        Some(revision) if !revision.is_empty() => Ok(Some(Head {
            revision,
            format_version,
            frontier,
            consumer,
        })),
        _ => Err(problem(
            StoreErrorKind::Corrupt,
            "invalid checkpoint revision",
        )),
    }
}

impl SqliteStore {
    /// Validate layout and initialize a database only when its schema is empty.
    pub fn open(path: impl AsRef<Path>) -> Result<Self, StoreError> {
        Self::open_layout(path.as_ref(), None)
    }

    /// Provision storage for the explicit weak-collections profile, or reopen
    /// an existing store provisioned for that profile.
    pub fn open_weak_collections(path: impl AsRef<Path>) -> Result<Self, StoreError> {
        Self::open_layout(path.as_ref(), Some(WEAK_COLLECTIONS_LAYOUT))
    }

    /// Provision SQLite storage for the explicit native finalization-cell trial.
    /// Guest execution requires explicit provisioning of the matching native profile.
    pub fn open_finalization_cells(path: impl AsRef<Path>) -> Result<Self, StoreError> {
        Self::open_layout(path.as_ref(), Some(FINALIZATION_CELLS_LAYOUT))
    }

    /// Open or initialize the opt-in native finalization registry layout.
    /// Use the matching VM provisioning entry point on an empty database.
    #[cfg(feature = "native-finalization")]
    pub fn open_finalization_registry(path: impl AsRef<Path>) -> Result<Self, StoreError> {
        let mut store = Self::open_layout(path.as_ref(), Some(FINALIZATION_CLEANUP_LAYOUT))?;
        store.finalization_registry = true;
        Ok(store)
    }

    #[cfg(all(test, feature = "gc-queries"))]
    pub(crate) fn open_cleanup_trial(path: impl AsRef<Path>) -> Result<Self, StoreError> {
        Self::open_layout(path.as_ref(), Some(FINALIZATION_CLEANUP_LAYOUT))
    }

    fn open_layout(path: &Path, required_layout: Option<i64>) -> Result<Self, StoreError> {
        let path = std::path::absolute(path)
            .map_err(|error| problem(StoreErrorKind::Storage, error.to_string()))?;
        let connection = connect(
            &path,
            OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_CREATE,
        )?;
        let fresh = uninitialized(&connection)?;
        #[cfg(not(feature = "gc-queries"))]
        if required_layout == Some(FINALIZATION_CLEANUP_LAYOUT) {
            return Err(incompatible_format());
        }
        if !fresh && application(&connection)? != APPLICATION {
            return Err(problem(
                StoreErrorKind::Corrupt,
                "missing PigIron SQLite application ID",
            ));
        }
        if !fresh {
            check_format(
                &connection,
                required_layout == Some(FINALIZATION_CLEANUP_LAYOUT),
            )?;
            // Reject a crossed layout before changing the journal mode.
            let physical = physical_version(&connection)?;
            if required_layout.is_some_and(|required| physical != required)
                || (physical == FINALIZATION_CLEANUP_LAYOUT && required_layout.is_none())
            {
                return Err(incompatible_format());
            }
        }
        configure_writer(&connection, true)?;
        if fresh {
            connection
                .execute_batch("BEGIN IMMEDIATE")
                .map_err(database_error)?;
            if uninitialized(&connection)? {
                connection
                    .pragma_update(None, "application_id", APPLICATION)
                    .map_err(database_error)?;
                let physical = required_layout.unwrap_or(PACKED_SET_LAYOUT);
                connection
                    .pragma_update(None, "user_version", physical)
                    .map_err(database_error)?;
                let (records, collection) = match physical {
                    WEAK_COLLECTIONS_LAYOUT => WEAK_TABLES,
                    FINALIZATION_CELLS_LAYOUT => FINALIZATION_TABLES,
                    FINALIZATION_CLEANUP_LAYOUT => CLEANUP_TABLES,
                    _ => MAP_AND_SET_TABLES,
                };
                for ddl in [META, records, collection, OUTBOX, mask_pack::SCHEMA] {
                    connection.execute_batch(ddl).map_err(database_error)?;
                }
                if matches!(
                    physical,
                    WEAK_COLLECTIONS_LAYOUT
                        | FINALIZATION_CELLS_LAYOUT
                        | FINALIZATION_CLEANUP_LAYOUT
                ) {
                    for ddl in [WEAK_MEMBERSHIP, WEAK_VALUE] {
                        connection.execute_batch(ddl).map_err(database_error)?;
                    }
                }
                if matches!(
                    physical,
                    FINALIZATION_CELLS_LAYOUT | FINALIZATION_CLEANUP_LAYOUT
                ) {
                    let cell = if physical == FINALIZATION_CLEANUP_LAYOUT {
                        #[cfg(feature = "gc-queries")]
                        eligibility_history::create(&connection)?;
                        CLEANUP_CELL
                    } else {
                        FINALIZATION_CELL
                    };
                    for ddl in [cell, FINALIZATION_HELD] {
                        connection.execute_batch(ddl).map_err(database_error)?;
                    }
                }
                connection
                    .execute(
                        "INSERT INTO pigiron_meta VALUES (1, ?1, NULL, '0', X'')",
                        [FORMAT],
                    )
                    .map_err(database_error)?;
            }
            connection.execute_batch("COMMIT").map_err(database_error)?;
        }
        Self::validate_open(path, connection, false, required_layout)
    }

    /// Open an already provisioned shared-layout rowid fixture for native inventory
    /// measurements. The point table has an explicit rowid alias and a unique
    /// index over the shared point key.
    #[cfg(feature = "conformance-cli")]
    pub fn open_inventory_locator_fixture(
        path: impl AsRef<Path>,
    ) -> Result<SqliteInventoryLocatorFixture, StoreError> {
        let path = std::path::absolute(path)
            .map_err(|error| problem(StoreErrorKind::Storage, error.to_string()))?;
        let connection = connect(&path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        Self::validate_open(path, connection, true, None).map(SqliteInventoryLocatorFixture)
    }

    fn validate_open(
        path: PathBuf,
        connection: Connection,
        inventory_locator_fixture: bool,
        required_layout: Option<i64>,
    ) -> Result<Self, StoreError> {
        let mut store = Self {
            path,
            reader: connection,
            layout: Layout::Shared,
            inventory_locator_fixture,
            #[cfg(feature = "native-finalization")]
            finalization_registry: false,
            work: Cell::default(),
            regexp_schema_work: Cell::default(),
        };
        store.layout = store.read_transaction(|transaction| {
            if application(transaction)? != APPLICATION {
                return Err(problem(
                    StoreErrorKind::Corrupt,
                    "missing PigIron SQLite application ID",
                ));
            }
            check_format(
                transaction,
                required_layout == Some(FINALIZATION_CLEANUP_LAYOUT),
            )?;
            check_schema(transaction, "pigiron_meta", META)?;
            if let Some(required) = required_layout {
                if physical_version(transaction)? != required {
                    return Err(incompatible_format());
                }
            }
            check_schema(transaction, "pigiron_outbox", OUTBOX)?;
            let layout = Layout::check(transaction, inventory_locator_fixture)?;
            // Recheck inside the transaction in case another opener won the
            // race to initialize the empty file.
            if matches!(layout, Layout::FinalizationCleanup) && required_layout.is_none() {
                return Err(incompatible_format());
            }
            let head = store.read_head_unchecked(transaction)?;
            if let Some(head) = &head {
                layout.check_profile(&head.format_version)?;
                #[cfg(all(feature = "gc-queries", any(test, feature = "native-finalization")))]
                if matches!(layout, Layout::FinalizationCleanup) {
                    store.check_cleanup_clock(transaction)?;
                }
            } else if layout.has_weak_partitions()
                && (layout.occupied(transaction)?
                    || transaction
                        .query_row("SELECT EXISTS(SELECT 1 FROM pigiron_outbox)", [], |row| {
                            row.get::<_, bool>(0)
                        })
                        .map_err(database_error)?)
            {
                return Err(problem(
                    StoreErrorKind::Corrupt,
                    match layout {
                        Layout::FinalizationCells | Layout::FinalizationCleanup => {
                            "unpublished finalization cell store contains records"
                        }
                        _ => "unpublished weak collections store contains records",
                    },
                ));
            }
            store.check_regexp_proof(transaction, head.as_ref())?;
            if store.inventory_locator_fixture
                && head
                    .as_ref()
                    .is_none_or(|head| head.format_version != OBJECT_METHODS_FORMAT)
            {
                return Err(incompatible_format());
            }
            if head
                .as_ref()
                .is_some_and(|head| transfer::supports_format(&head.format_version))
            {
                transfer::check_history_schema(transaction)?;
            }
            if head.as_ref().is_some_and(|head| {
                matches!(
                    head.format_version.as_str(),
                    OBJECT_ENUMERATION_FORMAT
                        | crate::store::REGEXP_MODIFIERS_FORMAT
                        | crate::store::ARRAY_SEARCH_FORMAT
                        | crate::store::NUMERIC_GLOBALS_FORMAT
                )
            }) {
                layout.require_packed_set_layout()?;
            }
            Ok(layout)
        })?;
        Ok(store)
    }

    #[cfg(all(feature = "gc-queries", any(test, feature = "native-finalization")))]
    fn check_cleanup_clock(&self, connection: &Connection) -> Result<(), StoreError> {
        // Allocation points use the record table in every supported layout.
        let clock = self.read_plain_bounded_record(
            connection,
            &crate::store::finalization_eligibility::collection_key(),
            8,
        )?;
        if clock
            .as_deref()
            .map(crate::heap::finalization_cells::decode_cell_id)
            .transpose()?
            != eligibility_history::collection(connection)?
        {
            return Err(problem(
                StoreErrorKind::Corrupt,
                "eligibility history clock mismatch",
            ));
        }
        Ok(())
    }

    fn read_transaction<T>(
        &self,
        read: impl FnOnce(&Connection) -> Result<T, StoreError>,
    ) -> Result<T, StoreError> {
        // The reader is private and no read transaction escapes this call.
        let transaction = self
            .reader
            .unchecked_transaction()
            .map_err(database_error)?;
        read(&transaction)
    }

    fn read_head(&self, connection: &Connection) -> Result<Option<Head>, StoreError> {
        let head = self.read_head_unchecked(connection)?;
        if let Some(head) = &head {
            self.layout.check_profile(&head.format_version)?;
        }
        self.check_regexp_proof(connection, head.as_ref())?;
        Ok(head)
    }

    // The publishing writer has already checked its original head and may
    // have a dirty journal inside its own uncommitted transaction.
    fn read_head_unchecked(&self, connection: &Connection) -> Result<Option<Head>, StoreError> {
        let mut statement = connection
            .prepare_cached(READ_HEAD)
            .map_err(database_error)?;
        let result = statement.query_row([], head_row);
        self.note_statement(&statement);
        let head = result.map_err(database_error)?;
        self.note_read(head_bytes(&head));
        decode_head(head)
    }

    pub fn snapshot(&self) -> Result<Option<Head>, StoreError> {
        self.read_transaction(|transaction| self.read_head(transaction))
    }

    // SQLITE-TRANSACTIONS-1: head and requested records come from one read
    // transaction independently of the open write transaction.
    fn in_snapshot<T>(
        &self,
        snapshot: &Head,
        read: impl FnOnce(&Connection) -> Result<T, StoreError>,
    ) -> Result<T, StoreError> {
        self.read_transaction(|transaction| {
            let observed = self.read_head(transaction)?;
            if observed.as_ref() != Some(snapshot) {
                return Err(problem(
                    StoreErrorKind::Stale,
                    "snapshot revision is no longer current",
                ));
            }
            read(transaction)
        })
    }

    pub fn read(
        &self,
        snapshot: &Head,
        keys: &[PointKey],
    ) -> Result<Vec<Option<Vec<u8>>>, StoreError> {
        self.in_snapshot(snapshot, |transaction| {
            self.read_records(transaction, keys, &mut mask_pack::Cache::default())
        })
    }

    pub fn batch(
        &self,
        snapshot: &Head,
        revision: &str,
    ) -> Result<Option<Vec<OutboundRecord>>, StoreError> {
        self.in_snapshot(snapshot, |transaction| {
            let mut statement = transaction.prepare(
                "SELECT ordinal, tag, payload FROM pigiron_outbox WHERE revision = ?1 ORDER BY ordinal"
            ).map_err(database_error)?;
            let result = {
                let mut rows = statement.query([revision]).map_err(database_error)?;
                let mut records = Vec::new();
                while let Some(row) = rows.next().map_err(database_error)? {
                    let ordinal: u64 = row.get(0).map_err(database_error)?;
                    if ordinal != records.len() as u64 {
                        return Err(problem(StoreErrorKind::Corrupt, "noncontiguous outbound batch"));
                    }
                    let tag = row.get(1).map_err(database_error)?;
                    let payload: Vec<u8> = row.get(2).map_err(database_error)?;
                    self.note_read(revision.len() + 12 + payload.len());
                    records.push(OutboundRecord { revision: revision.into(), ordinal, tag, payload });
                }
                Ok((!records.is_empty()).then_some(records))
            };
            self.note_statement(&statement);
            result
        })
    }

    pub fn begin(&self, expected: Option<&str>) -> Result<SqliteGroup<'_>, StoreError> {
        let connection = connect(&self.path, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
        configure_writer(&connection, false)?;
        connection.execute_batch(PENDING).map_err(database_error)?;
        connection
            .execute_batch("BEGIN IMMEDIATE")
            .map_err(database_error)?;
        let head = self.read_head(&connection)?;
        if revision(head.as_ref()) != expected {
            return Err(problem(
                StoreErrorKind::Conflict,
                "begin expected a different checkpoint",
            ));
        }
        let group = SqliteGroup {
            connection: Some(connection),
            store: self,
            format: selected_format(head.as_ref()),
            consumer_lineage: None,
            staged: false,
            expected: head,
            delivery: None,
            completed: 0,
            output_count: 0,
            output_bytes: 0,
            mask_cache: mask_pack::Cache::default(),
            profile_checks: profile_publication::PublicationChecks::default(),
            #[cfg(all(feature = "gc-queries", any(test, feature = "native-finalization")))]
            cleanup_history: None,
        };
        #[cfg(feature = "native-finalization")]
        let group = {
            let mut group = group;
            if self.finalization_registry && group.expected.is_some() {
                group.bind_cleanup_history()?;
            }
            group
        };
        Ok(group)
    }

    /// A synchronous commit has closed its writer when this method is called.
    /// Across a process or async integration, establish settlement before passing
    /// `settled = true`.
    pub fn reconcile(
        &self,
        expected: Option<&str>,
        attempt: &str,
        settled: bool,
    ) -> Reconciliation {
        Store::reconcile(self, expected, attempt, settled)
    }

    /// Create a coherent backup at a separate, caller-controlled destination.
    pub fn backup(&self, destination: impl AsRef<Path>) -> Result<(), StoreError> {
        let destination = destination.as_ref();
        // Refuse to overwrite the live database, including aliases, or any
        // caller file. A failed backup can leave the new file incomplete.
        std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(destination)
            .map_err(|error| problem(StoreErrorKind::Storage, error.to_string()))?;
        let mut target = connect(destination, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
        target
            .pragma_update(None, "synchronous", "FULL")
            .map_err(database_error)?;
        let backup = Backup::new(&self.reader, &mut target).map_err(database_error)?;
        match backup.step(-1).map_err(database_error)? {
            StepResult::Done => Ok(()),
            StepResult::Busy | StepResult::Locked => Err(problem(
                StoreErrorKind::Contention,
                "SQLite backup busy or locked",
            )),
            _ => Err(problem(
                StoreErrorKind::Storage,
                "SQLite backup did not finish",
            )),
        }
    }

    pub fn work(&self) -> SqliteWork {
        self.work.get()
    }

    pub fn regexp_schema_work(&self) -> SqliteRegexpSchemaWork {
        self.regexp_schema_work.get()
    }

    fn note_read(&self, bytes: usize) {
        self.note_read_access(1, bytes);
    }

    fn note_read_access(&self, records: u64, bytes: usize) {
        let mut work = self.work.get();
        work.read_records += records;
        work.read_bytes += bytes as u64;
        self.work.set(work);
    }

    fn note_write(&self, records: usize, bytes: u64) {
        let mut work = self.work.get();
        work.written_records = work.written_records.saturating_add(records as u64);
        work.written_bytes = work.written_bytes.saturating_add(bytes);
        self.work.set(work);
    }

    fn note_statement(&self, statement: &rusqlite::Statement<'_>) {
        let mut work = self.work.get();
        work.vm_steps += statement.reset_status(StatementStatus::VmStep) as u32 as u64;
        work.fullscan_steps += statement.reset_status(StatementStatus::FullscanStep) as u32 as u64;
        self.work.set(work);
    }

    fn note_regexp_schema_statement(&self, statement: &rusqlite::Statement<'_>) {
        let vm_steps = statement.reset_status(StatementStatus::VmStep) as u32 as u64;
        let fullscan_steps = statement.reset_status(StatementStatus::FullscanStep) as u32 as u64;
        let mut schema = self.regexp_schema_work.get();
        schema.statements += 1;
        schema.vm_steps += vm_steps;
        schema.fullscan_steps += fullscan_steps;
        self.regexp_schema_work.set(schema);
        let mut work = self.work.get();
        work.vm_steps += vm_steps;
        self.work.set(work);
    }

    fn read_plain_bounded_record(
        &self,
        connection: &Connection,
        key: &PointKey,
        max_bytes: usize,
    ) -> Result<Option<Vec<u8>>, StoreError> {
        // SQLite can obtain the length of a BLOB from its record header.
        // CASE prevents returning the BLOB column for an oversized value.
        let mut statement = connection
            .prepare_cached(self.layout.table(key).bounded())
            .map_err(database_error)?;
        let max_bytes = i64::try_from(max_bytes).unwrap_or(i64::MAX);
        let result = statement
            .query_row(params![key.space as u8, key.key, max_bytes], |row| {
                row.get::<_, Option<Vec<u8>>>(0)
            })
            .optional();
        self.note_statement(&statement);
        let hit = result.map_err(database_error)?;
        self.note_read_access(
            u64::from(hit.is_some()),
            1 + key.key.len() + hit.as_ref().and_then(Option::as_ref).map_or(0, Vec::len),
        );
        match hit {
            Some(None) => Err(problem(
                StoreErrorKind::Corrupt,
                "point record exceeds encoded length bound",
            )),
            hit => Ok(hit.flatten()),
        }
    }

    fn read_plain_bounded_with(
        &self,
        connection: &Connection,
        key: &PointKey,
        max_bytes: usize,
        approve: &mut dyn FnMut(&[u8]) -> bool,
    ) -> Result<crate::store::PrecopyRead, StoreError> {
        use crate::store::PrecopyRead;
        use rusqlite::types::ValueRef;

        let mut statement = connection
            .prepare_cached(self.layout.table(key).bounded())
            .map_err(database_error)?;
        let max_bytes = i64::try_from(max_bytes).unwrap_or(i64::MAX);
        let selected = statement
            .query_row(params![key.space as u8, key.key, max_bytes], |row| {
                let result = match row.get_ref(0)? {
                    ValueRef::Null => None,
                    ValueRef::Blob(bytes) if approve(bytes) => {
                        Some(PrecopyRead::Present(bytes.to_vec()))
                    }
                    ValueRef::Blob(_) => Some(PrecopyRead::Refused),
                    _ => return Err(rusqlite::Error::InvalidQuery),
                };
                Ok(result)
            })
            .optional();
        self.note_statement(&statement);
        let hit = selected.map_err(database_error)?;
        let copied = match &hit {
            Some(Some(PrecopyRead::Present(bytes))) => bytes.len(),
            _ => 0,
        };
        self.note_read_access(u64::from(hit.is_some()), 1 + key.key.len() + copied);
        match hit {
            None => Ok(PrecopyRead::Missing),
            Some(Some(hit)) => Ok(hit),
            Some(None) => Err(problem(
                StoreErrorKind::Corrupt,
                "point record exceeds encoded length bound",
            )),
        }
    }

    fn read_point_length(
        &self,
        connection: &Connection,
        key: &PointKey,
    ) -> Result<Option<usize>, StoreError> {
        let mut statement = connection
            .prepare_cached(self.layout.table(key).length())
            .map_err(database_error)?;
        let result = statement
            .query_row(params![key.space as u8, key.key], |row| {
                row.get::<_, i64>(0)
            })
            .optional();
        self.note_statement(&statement);
        let hit = result.map_err(database_error)?;
        self.note_read_access(u64::from(hit.is_some()), 1 + key.key.len());
        hit.map(usize::try_from)
            .transpose()
            .map_err(|_| problem(StoreErrorKind::Corrupt, "invalid point length"))
    }

    fn read_artifact_length(
        &self,
        connection: &Connection,
        key: &PointKey,
        max_bytes: usize,
    ) -> Result<Option<usize>, StoreError> {
        validate_artifact_key(key)?;
        // Code lives in the record table in both layouts. SQLite obtains the
        // BLOB length from its record header without reading overflow payload.
        let mut statement = connection
            .prepare_cached(
                "SELECT length(value) FROM pigiron_record WHERE space = ?1 AND key = ?2",
            )
            .map_err(database_error)?;
        let result = statement
            .query_row(params![Space::Code as u8, key.key], |row| {
                row.get::<_, i64>(0)
            })
            .optional();
        self.note_statement(&statement);
        let hit = result.map_err(database_error)?;
        self.note_read_access(u64::from(hit.is_some()), 1 + key.key.len());
        let len = hit
            .map(usize::try_from)
            .transpose()
            .map_err(|_| problem(StoreErrorKind::Corrupt, "invalid code artifact length"))?;
        bounded_artifact_len(len, max_bytes)
    }

    fn read_plain_record(
        &self,
        connection: &Connection,
        key: &PointKey,
        max: Option<usize>,
    ) -> Result<Option<Vec<u8>>, StoreError> {
        if let Some(max) = max {
            return self.read_plain_bounded_record(connection, key, max);
        }
        let mut statement = connection
            .prepare_cached(self.layout.table(key).read())
            .map_err(database_error)?;
        let result = statement
            .query_row(params![key.space as u8, key.key], |row| {
                row.get::<_, Vec<u8>>(0)
            })
            .optional();
        self.note_statement(&statement);
        let value = result.map_err(database_error)?;
        self.note_read_access(
            u64::from(value.is_some()),
            1 + key.key.len() + value.as_ref().map_or(0, Vec::len),
        );
        Ok(value)
    }

    fn read_records(
        &self,
        connection: &Connection,
        keys: &[PointKey],
        mask_cache: &mut mask_pack::Cache,
    ) -> Result<Vec<Option<Vec<u8>>>, StoreError> {
        if self.layout.has_packed_masks() {
            return keys
                .iter()
                .map(|key| mask_cache.read(self, connection, key, None))
                .collect();
        }
        keys.iter()
            .map(|key| self.read_plain_record(connection, key, None))
            .collect()
    }
}

impl SqliteGroup<'_> {
    #[cfg(all(test, feature = "gc-queries"))]
    pub(crate) fn select_cleanup_trial(&mut self) -> Result<(), StoreError> {
        self.select_format(FINALIZATION_CLEANUP_FORMAT)
    }

    #[cfg(all(feature = "gc-queries", any(test, feature = "native-finalization")))]
    fn bind_cleanup_history(&mut self) -> Result<(), StoreError> {
        let store = self.store;
        self.apply(|connection| {
            if physical_version(connection)? != FINALIZATION_CLEANUP_LAYOUT {
                return Err(incompatible_format());
            }
            eligibility_history::check_schema(connection)?;
            store.check_cleanup_clock(connection)?;
            eligibility_history::track_pending_edits(connection)
        })?;
        self.cleanup_history = Some(std::rc::Rc::new(()));
        Ok(())
    }

    fn select_format(&mut self, format: &'static str) -> Result<(), StoreError> {
        assert!(self.delivery.is_none(), "delivery is active");
        self.store.layout.check_profile(format)?;
        if self.format == format {
            return Ok(());
        }
        if self.format != FORMAT || self.expected.is_some() || self.staged || self.completed != 0 {
            return Err(incompatible_format());
        }
        let layout = self.store.layout;
        let occupied = self.apply(|connection| layout.occupied(connection))?;
        if occupied {
            return Err(incompatible_format());
        }
        if regexp::profile(format).is_some() {
            self.apply(regexp::install)?;
        }
        self.format = format;
        Ok(())
    }

    fn apply<T>(
        &mut self,
        operation: impl FnOnce(&Connection) -> Result<T, StoreError>,
    ) -> Result<T, StoreError> {
        let connection = self.connection.as_ref().expect("group is closed");
        let result = operation(connection);
        if result.is_err() {
            self.fail_group();
        }
        result
    }

    fn apply_masks<T>(
        &mut self,
        operation: impl FnOnce(&Connection, &mut mask_pack::Cache) -> Result<T, StoreError>,
    ) -> Result<T, StoreError> {
        let mut cache = std::mem::take(&mut self.mask_cache);
        let result = self.apply(|connection| operation(connection, &mut cache));
        if result.is_ok() {
            self.mask_cache = cache;
        }
        result
    }

    fn stage_records(
        store: &SqliteStore,
        connection: &Connection,
        changes: &[Change],
        mask_cache: &mut mask_pack::Cache,
    ) -> Result<(), StoreError> {
        if store.layout.has_packed_masks() {
            return mask_cache.stage(store, connection, changes);
        }
        for change in changes {
            Self::stage_plain(store, connection, change)?;
        }
        Ok(())
    }

    fn stage_plain(
        store: &SqliteStore,
        connection: &Connection,
        change: &Change,
    ) -> Result<(), StoreError> {
        let (result, bytes) = match change {
            Change::Put(key, value) => {
                let mut put = connection
                    .prepare_cached(store.layout.table(key).put())
                    .map_err(database_error)?;
                let result = put.execute(params![key.space as u8, key.key, value]);
                store.note_statement(&put);
                (result, key.key.len() + value.len())
            }
            Change::Delete(key) => {
                let mut delete = connection
                    .prepare_cached(store.layout.table(key).delete())
                    .map_err(database_error)?;
                let result = delete.execute(params![key.space as u8, key.key]);
                store.note_statement(&delete);
                (result, key.key.len())
            }
        };
        let records = result.map_err(database_error)?;
        store.note_write(records, bytes as u64);
        Ok(())
    }

    pub fn stage_group(&mut self, changes: &[Change]) -> Result<(), StoreError> {
        assert!(self.delivery.is_none(), "delivery is active");
        let store = self.store;
        store.layout.check_profile(self.format)?;
        self.apply_masks(|connection, cache| {
            Self::stage_records(store, connection, changes, cache)
        })?;
        if let Some(profile) = crate::program_wire::execution_profile_for_format(self.format) {
            self.profile_checks.stage(profile, changes, false);
        }
        self.staged |= !changes.is_empty();
        Ok(())
    }

    pub fn begin_delivery(&mut self) -> Result<(), StoreError> {
        assert!(self.delivery.is_none(), "delivery is active");
        self.store.layout.check_profile(self.format)?;
        self.apply(|connection| {
            connection
                .execute_batch("SAVEPOINT delivery")
                .map_err(database_error)
        })?;
        self.delivery = Some(Delivery {
            first_output: self.output_count,
            prior_output_bytes: self.output_bytes,
        });
        Ok(())
    }

    pub fn stage(&mut self, changes: &[Change], outputs: &[Output]) -> Result<(), StoreError> {
        assert!(self.delivery.is_some(), "no active delivery");
        let mut count = self.output_count;
        let mut bytes = self.output_bytes;
        let store = self.store;
        self.apply_masks(|connection, cache| {
            Self::stage_records(store, connection, changes, cache)?;
            let mut statement = connection
                .prepare_cached("INSERT INTO pending_output VALUES (?1, ?2, ?3)")
                .map_err(database_error)?;
            for output in outputs {
                let ordinal = count;
                count = count.checked_add(1).ok_or_else(|| {
                    problem(StoreErrorKind::Storage, "outbound batch is too large")
                })?;
                let result = statement.execute(params![ordinal, output.tag, output.payload]);
                store.note_statement(&statement);
                let output_size = 12 + output.payload.len() as u64;
                store.note_write(result.map_err(database_error)?, output_size);
                bytes = bytes.checked_add(output_size).ok_or_else(|| {
                    problem(
                        StoreErrorKind::Storage,
                        "outbound batch byte count overflow",
                    )
                })?;
            }
            Ok(())
        })?;
        if let Some(profile) = crate::program_wire::execution_profile_for_format(self.format) {
            self.profile_checks.stage(profile, changes, true);
        }
        self.output_count = count;
        self.output_bytes = bytes;
        Ok(())
    }

    pub fn read(&mut self, keys: &[PointKey]) -> Result<Vec<Option<Vec<u8>>>, StoreError> {
        let store = self.store;
        self.apply_masks(|connection, cache| store.read_records(connection, keys, cache))
    }

    pub fn finish_delivery(&mut self) -> Result<(), StoreError> {
        assert!(self.delivery.is_some(), "no active delivery");
        let completed = self.completed;
        self.completed = self.apply(|connection| {
            let next = completed
                .checked_add(1)
                .ok_or_else(|| problem(StoreErrorKind::Storage, "group has too many deliveries"))?;
            connection
                .execute_batch("RELEASE delivery")
                .map_err(database_error)?;
            Ok(next)
        })?;
        self.delivery = None;
        self.profile_checks.finish_delivery();
        Ok(())
    }

    pub fn discard_delivery(&mut self) -> Result<(), StoreError> {
        let delivery = self.delivery.take().expect("no active delivery");
        self.apply(|connection| {
            connection
                .execute_batch("ROLLBACK TO delivery; RELEASE delivery")
                .map_err(database_error)
        })?;
        self.mask_cache = mask_pack::Cache::default();
        self.output_count = delivery.first_output;
        self.output_bytes = delivery.prior_output_bytes;
        self.profile_checks.discard_delivery();
        Ok(())
    }

    pub fn discard(mut self) -> Result<(), StoreError> {
        let Some(connection) = self.connection.take() else {
            return Ok(());
        };
        connection.execute_batch("ROLLBACK").map_err(database_error)
    }

    pub fn commit(self, next: NextHead, retire: &[String]) -> Publication {
        #[cfg(feature = "native-finalization")]
        if self.store.finalization_registry {
            if !self.native_finalization_enabled() {
                return known_failure(incompatible_format());
            }
            if self.connection.is_none() || self.delivery.is_some() {
                return Publication::Conflict;
            }
            return self.commit_group(next, retire);
        }
        #[cfg(all(feature = "gc-queries", any(test, feature = "native-finalization")))]
        if self.cleanup_history.is_some()
            || matches!(self.store.layout, Layout::FinalizationCleanup)
        {
            return known_failure(problem(
                StoreErrorKind::UnsupportedFormat,
                "SQLite cleanup requires private trial publication",
            ));
        }
        self.commit_group(next, retire)
    }

    #[cfg(all(test, feature = "gc-queries"))]
    pub(crate) fn commit_cleanup_trial(self, next: NextHead, retire: &[String]) -> Publication {
        if !matches!(self.store.layout, Layout::FinalizationCleanup)
            || self.format != FINALIZATION_CLEANUP_FORMAT
            || self.cleanup_history.is_none()
        {
            return known_failure(incompatible_format());
        }
        if self.connection.is_none() || self.delivery.is_some() {
            return Publication::Conflict;
        }
        self.commit_group(next, retire)
    }

    fn commit_group(mut self, next: NextHead, retire: &[String]) -> Publication {
        assert!(self.delivery.is_none(), "delivery is active");
        let connection = self.connection.as_ref().expect("group is closed");
        let expected = revision(self.expected.as_ref());
        let result = self.publish(connection, expected, &next, retire);
        if let Err(error) = result {
            // COMMIT was never submitted. Connection close discards its private writes.
            return known_failure(error);
        }
        let connection = self.connection.take().expect("group is closed");
        match connection.execute_batch("COMMIT") {
            Ok(()) => Publication::Committed(Checkpoint {
                revision: next.revision,
                format_version: next.format_version,
            }),
            Err(error) => {
                let error = database_error(error);
                if !connection.is_autocommit() {
                    // SQLite still owns the same uncommitted write transaction.
                    // Its dedicated connection is closed before returning.
                    known_failure(error)
                } else {
                    // A failed COMMIT followed by autocommit alone does not prove
                    // the attempted publication rolled back.
                    Publication::Indeterminate(error)
                }
            }
        }
    }

    #[cfg(all(feature = "gc-queries", any(test, feature = "native-finalization")))]
    pub(crate) fn check_trial_points(&self) -> Result<(), StoreError> {
        assert_eq!(self.format, FINALIZATION_CLEANUP_FORMAT);
        assert!(self.delivery.is_none());
        if self.cleanup_history.is_none() {
            return Err(incompatible_format());
        }
        let connection = self.connection.as_ref().expect("live trial writer");
        self.validate_profile_points(connection)?;
        eligibility_history::check_pending_edits(connection, |key| {
            self.profile_checks.changed(key)
        })?;
        crate::heap::weak_publication::eligibility::check_history(
            self.profile_checks.changed_keys(),
            |key, max| self.store.read_plain_bounded_record(connection, key, max),
            eligibility_history::collection(connection)?,
            |ordinal| eligibility_history::pending(connection, ordinal),
        )
    }

    fn validate_profile_points(&self, connection: &Connection) -> Result<(), StoreError> {
        if let Some(profile) = crate::program_wire::execution_profile_for_format(self.format) {
            self.profile_checks.validate(
                profile,
                |key, max| self.store.read_plain_bounded_record(connection, key, max),
                |key| self.store.read_point_length(connection, key),
                // BEGIN IMMEDIATE keeps the published head stable until this writer commits.
                |key| {
                    Ok(self
                        .store
                        .read_artifact_length(&self.store.reader, key, usize::MAX)?
                        .is_some())
                },
                |key, max| {
                    self.store
                        .read_plain_bounded_record(&self.store.reader, key, max)
                },
            )?;
        }
        Ok(())
    }

    fn publish(
        &self,
        connection: &Connection,
        expected: Option<&str>,
        next: &NextHead,
        retire: &[String],
    ) -> Result<(), StoreError> {
        if revision(self.store.read_head_unchecked(connection)?.as_ref()) != expected {
            return Err(problem(
                StoreErrorKind::Conflict,
                "publication expected a different checkpoint",
            ));
        }
        if next.format_version != self.checkpoint_format()
            || next.revision.is_empty()
            || Some(next.revision.as_str()) == expected
        {
            return Err(problem(
                StoreErrorKind::Storage,
                "invalid publication metadata",
            ));
        }
        self.store.layout.check_profile(self.format)?;
        #[cfg(all(feature = "gc-queries", any(test, feature = "native-finalization")))]
        if self.format == FINALIZATION_CLEANUP_FORMAT {
            self.check_trial_points()?;
        } else {
            self.validate_profile_points(connection)?;
        }
        #[cfg(not(all(feature = "gc-queries", any(test, feature = "native-finalization"))))]
        self.validate_profile_points(connection)?;
        if let Some(profile) = regexp::profile(&next.format_version) {
            self.store
                .validate_regexp_publication(connection, profile)?;
        }
        let initial = self
            .expected
            .as_ref()
            .map_or("0", |head| head.frontier.as_str());
        let frontier = add_frontier(initial, self.completed);
        let transfer_enabled = transfer::supports_format(&next.format_version);
        if transfer_enabled {
            if self.expected.is_none() {
                transfer::create_history(connection)?;
            }
            transfer::check_unused_revision(self.store, connection, &next.revision)?;
        }
        let mut retire_statement = connection
            .prepare_cached("DELETE FROM pigiron_outbox WHERE revision = ?1")
            .map_err(database_error)?;
        for revision in retire {
            if revision == &next.revision {
                return Err(problem(
                    StoreErrorKind::Storage,
                    "cannot retire the publication batch",
                ));
            }
            let result = retire_statement.execute([revision]);
            self.store.note_statement(&retire_statement);
            self.store
                .note_write(result.map_err(database_error)?, revision.len() as u64);
            if transfer_enabled {
                transfer::retire_history(self.store, connection, revision)?;
            }
        }
        let mut batch = connection
            .prepare(
                "INSERT INTO pigiron_outbox
            SELECT ?1, ordinal, tag, payload FROM pending_output ORDER BY ordinal",
            )
            .map_err(database_error)?;
        let result = batch.execute([&next.revision]);
        self.store.note_statement(&batch);
        let rows = result.map_err(database_error)?;
        self.store.note_write(
            rows,
            self.output_bytes
                .saturating_add((rows as u64).saturating_mul(next.revision.len() as u64)),
        );
        if transfer_enabled && rows != 0 {
            transfer::remember_batch(self.store, connection, next, &frontier)?;
        }
        let mut head = connection
            .prepare(
                "UPDATE pigiron_meta SET revision = ?1, frontier = ?2, consumer = ?3, version = ?4 WHERE id = 1",
            )
            .map_err(database_error)?;
        let result = head.execute(params![
            next.revision,
            frontier,
            next.consumer,
            next.format_version
        ]);
        self.store.note_statement(&head);
        let rows = result.map_err(database_error)?;
        if rows != 1 {
            return Err(problem(
                StoreErrorKind::Corrupt,
                "publication did not update the head",
            ));
        }
        self.store.note_write(
            rows,
            (next.revision.len() + frontier.len() + next.consumer.len() + next.format_version.len())
                as u64,
        );
        if regexp::profile(&next.format_version).is_some() {
            self.store
                .seal_regexp_proof(connection, &next.format_version, &next.revision)?;
        }
        Ok(())
    }
}

impl Store for SqliteStore {
    type Group<'a> = SqliteGroup<'a>;

    fn snapshot(&self) -> Result<Option<Head>, StoreError> {
        Self::snapshot(self)
    }

    fn read(&self, snapshot: &Head, keys: &[PointKey]) -> Result<Vec<Option<Vec<u8>>>, StoreError> {
        Self::read(self, snapshot, keys)
    }

    fn batch(
        &self,
        snapshot: &Head,
        revision: &str,
    ) -> Result<Option<Vec<OutboundRecord>>, StoreError> {
        Self::batch(self, snapshot, revision)
    }

    fn begin(&self, expected: Option<&str>) -> Result<Self::Group<'_>, StoreError> {
        Self::begin(self, expected)
    }
}

impl StoreGroup for SqliteGroup<'_> {
    fn checkpoint_format(&self) -> &str {
        self.format
    }

    fn enable_promise_format(&mut self) -> Result<(), StoreError> {
        self.select_format(PROMISE_FORMAT)
    }

    fn enable_async_format(&mut self) -> Result<(), StoreError> {
        self.select_format(ASYNC_FORMAT)
    }

    fn enable_exception_format(&mut self) -> Result<(), StoreError> {
        self.select_format(EXCEPTION_FORMAT)
    }

    fn enable_bindings_format(&mut self) -> Result<(), StoreError> {
        self.select_format(BINDINGS_FORMAT)
    }

    fn enable_iterators_format(&mut self) -> Result<(), StoreError> {
        self.select_format(ITERATORS_FORMAT)
    }

    fn enable_map_iteration_format(&mut self) -> Result<(), StoreError> {
        self.select_format(MAP_ITERATION_FORMAT)
    }

    fn enable_binding_patterns_format(&mut self) -> Result<(), StoreError> {
        self.select_format(BINDING_PATTERNS_FORMAT)
    }

    fn enable_string_iterators_format(&mut self) -> Result<(), StoreError> {
        self.select_format(STRING_ITERATORS_FORMAT)
    }

    fn enable_bound_functions_format(&mut self) -> Result<(), StoreError> {
        self.select_format(BOUND_FUNCTIONS_FORMAT)
    }

    fn enable_spread_format(&mut self) -> Result<(), StoreError> {
        self.select_format(SPREAD_FORMAT)
    }

    fn enable_coalescing_format(&mut self) -> Result<(), StoreError> {
        self.select_format(COALESCING_FORMAT)
    }
    fn supports_consumer_message_delivery(&self) -> bool {
        !self.store.layout.has_weak_partitions()
    }

    fn fail_group(&mut self) {
        self.connection.take();
        self.mask_cache = mask_pack::Cache::default();
    }

    fn consumer_lineage(&self) -> Option<[u8; 32]> {
        if self.connection.is_some() {
            self.consumer_lineage
        } else {
            None
        }
    }

    fn bind_consumer_lineage(&mut self, enrollment: ConsumerEnrollment) -> Result<(), StoreError> {
        if self.connection.is_none()
            || self.delivery.is_some()
            || consumer_format(self.format).is_none()
            || self.consumer_lineage.is_some()
        {
            return Err(incompatible_format());
        }
        self.consumer_lineage = Some(enrollment.into_lineage());
        Ok(())
    }

    fn enable_consumer_message_delivery_format(&mut self) -> Result<(), StoreError> {
        if self.delivery.is_some() || self.expected.is_some() || self.staged || self.completed != 0
        {
            return Err(incompatible_format());
        }
        self.select_format(CONSUMER_MESSAGE_DELIVERY_FORMAT)
    }

    fn enable_bitwise_consumer_message_delivery_format(&mut self) -> Result<(), StoreError> {
        if self.delivery.is_some() || self.expected.is_some() || self.staged || self.completed != 0
        {
            return Err(incompatible_format());
        }
        self.select_format(BITWISE_CONSUMER_MESSAGE_DELIVERY_FORMAT)
    }
    fn enable_boxed_scalars_consumer_message_delivery_format(&mut self) -> Result<(), StoreError> {
        if self.delivery.is_some() || self.expected.is_some() || self.staged || self.completed != 0
        {
            return Err(incompatible_format());
        }
        self.select_format(BOXED_SCALARS_CONSUMER_MESSAGE_DELIVERY_FORMAT)
    }
    fn enable_durable_set_consumer_message_delivery_format(&mut self) -> Result<(), StoreError> {
        if self.delivery.is_some() || self.expected.is_some() || self.staged || self.completed != 0
        {
            return Err(incompatible_format());
        }
        self.select_format(DURABLE_SET_CONSUMER_MESSAGE_DELIVERY_FORMAT)
    }
    fn enable_set_composition_consumer_message_delivery_format(
        &mut self,
    ) -> Result<(), StoreError> {
        if self.delivery.is_some() || self.expected.is_some() || self.staged || self.completed != 0
        {
            return Err(incompatible_format());
        }
        self.select_format(SET_COMPOSITION_CONSUMER_MESSAGE_DELIVERY_FORMAT)
    }
    fn enable_native_errors_consumer_message_delivery_format(&mut self) -> Result<(), StoreError> {
        if self.delivery.is_some() || self.expected.is_some() || self.staged || self.completed != 0
        {
            return Err(incompatible_format());
        }
        self.select_format(NATIVE_ERRORS_CONSUMER_MESSAGE_DELIVERY_FORMAT)
    }
    fn enable_aggregate_error_consumer_message_delivery_format(
        &mut self,
    ) -> Result<(), StoreError> {
        if self.delivery.is_some() || self.expected.is_some() || self.staged || self.completed != 0
        {
            return Err(incompatible_format());
        }
        self.select_format(AGGREGATE_ERROR_CONSUMER_MESSAGE_DELIVERY_FORMAT)
    }
    fn enable_generators_consumer_message_delivery_format(&mut self) -> Result<(), StoreError> {
        if self.delivery.is_some() || self.expected.is_some() || self.staged || self.completed != 0
        {
            return Err(incompatible_format());
        }
        self.select_format(GENERATORS_CONSUMER_MESSAGE_DELIVERY_FORMAT)
    }
    fn enable_promise_combinators_consumer_message_delivery_format(
        &mut self,
    ) -> Result<(), StoreError> {
        if self.delivery.is_some() || self.expected.is_some() || self.staged || self.completed != 0
        {
            return Err(incompatible_format());
        }
        self.select_format(PROMISE_COMBINATORS_CONSUMER_MESSAGE_DELIVERY_FORMAT)
    }
    fn enable_template_literals_consumer_message_delivery_format(
        &mut self,
    ) -> Result<(), StoreError> {
        if self.delivery.is_some() || self.expected.is_some() || self.staged || self.completed != 0
        {
            return Err(incompatible_format());
        }
        self.select_format(TEMPLATE_LITERALS_CONSUMER_MESSAGE_DELIVERY_FORMAT)
    }
    fn enable_uint8array_iteration_consumer_message_delivery_format(
        &mut self,
    ) -> Result<(), StoreError> {
        if self.delivery.is_some() || self.expected.is_some() || self.staged || self.completed != 0
        {
            return Err(incompatible_format());
        }
        self.select_format(UINT8ARRAY_ITERATION_CONSUMER_MESSAGE_DELIVERY_FORMAT)
    }
    fn enable_base_classes_consumer_message_delivery_format(&mut self) -> Result<(), StoreError> {
        if self.delivery.is_some() || self.expected.is_some() || self.staged || self.completed != 0
        {
            return Err(incompatible_format());
        }
        self.select_format(BASE_CLASSES_CONSUMER_MESSAGE_DELIVERY_FORMAT)
    }
    fn enable_new_target_consumer_message_delivery_format(&mut self) -> Result<(), StoreError> {
        if self.delivery.is_some() || self.expected.is_some() || self.staged || self.completed != 0
        {
            return Err(incompatible_format());
        }
        self.select_format(NEW_TARGET_CONSUMER_MESSAGE_DELIVERY_FORMAT)
    }
    fn enable_derived_classes_consumer_message_delivery_format(
        &mut self,
    ) -> Result<(), StoreError> {
        if self.delivery.is_some() || self.expected.is_some() || self.staged || self.completed != 0
        {
            return Err(incompatible_format());
        }
        self.select_format(DERIVED_CLASSES_CONSUMER_MESSAGE_DELIVERY_FORMAT)
    }
    fn enable_reflect_call_consumer_message_delivery_format(&mut self) -> Result<(), StoreError> {
        if self.delivery.is_some() || self.expected.is_some() || self.staged || self.completed != 0
        {
            return Err(incompatible_format());
        }
        self.select_format(REFLECT_CALL_CONSUMER_MESSAGE_DELIVERY_FORMAT)
    }
    fn enable_arguments_object_consumer_message_delivery_format(
        &mut self,
    ) -> Result<(), StoreError> {
        if self.delivery.is_some() || self.expected.is_some() || self.staged || self.completed != 0
        {
            return Err(incompatible_format());
        }
        self.select_format(ARGUMENTS_OBJECT_CONSUMER_MESSAGE_DELIVERY_FORMAT)
    }
    fn enable_public_class_elements_consumer_message_delivery_format(
        &mut self,
    ) -> Result<(), StoreError> {
        if self.delivery.is_some() || self.expected.is_some() || self.staged || self.completed != 0
        {
            return Err(incompatible_format());
        }
        self.select_format(PUBLIC_CLASS_ELEMENTS_CONSUMER_MESSAGE_DELIVERY_FORMAT)
    }
    fn enable_private_class_elements_consumer_message_delivery_format(
        &mut self,
    ) -> Result<(), StoreError> {
        if self.delivery.is_some() || self.expected.is_some() || self.staged || self.completed != 0
        {
            return Err(incompatible_format());
        }
        self.select_format(PRIVATE_CLASS_ELEMENTS_CONSUMER_MESSAGE_DELIVERY_FORMAT)
    }
    fn enable_optional_chains_and_logical_assignment_consumer_message_delivery_format(
        &mut self,
    ) -> Result<(), StoreError> {
        if self.delivery.is_some() || self.expected.is_some() || self.staged || self.completed != 0
        {
            return Err(incompatible_format());
        }
        self.select_format(OPTIONAL_CHAINS_AND_LOGICAL_ASSIGNMENT_CONSUMER_MESSAGE_DELIVERY_FORMAT)
    }
    fn enable_async_iteration_consumer_message_delivery_format(
        &mut self,
    ) -> Result<(), StoreError> {
        if self.delivery.is_some() || self.expected.is_some() || self.staged || self.completed != 0
        {
            return Err(incompatible_format());
        }
        self.select_format(ASYNC_ITERATION_CONSUMER_MESSAGE_DELIVERY_FORMAT)
    }
    fn enable_async_generators_consumer_message_delivery_format(
        &mut self,
    ) -> Result<(), StoreError> {
        if self.delivery.is_some() || self.expected.is_some() || self.staged || self.completed != 0
        {
            return Err(incompatible_format());
        }
        self.select_format(ASYNC_GENERATORS_CONSUMER_MESSAGE_DELIVERY_FORMAT)
    }
    fn enable_assignment_patterns_consumer_message_delivery_format(
        &mut self,
    ) -> Result<(), StoreError> {
        if self.delivery.is_some() || self.expected.is_some() || self.staged || self.completed != 0
        {
            return Err(incompatible_format());
        }
        self.select_format(ASSIGNMENT_PATTERNS_CONSUMER_MESSAGE_DELIVERY_FORMAT)
    }
    fn enable_regexp_consumer_message_delivery_format(&mut self) -> Result<(), StoreError> {
        if self.delivery.is_some() || self.expected.is_some() || self.staged || self.completed != 0
        {
            return Err(incompatible_format());
        }
        self.select_format(REGEXP_CONSUMER_MESSAGE_DELIVERY_FORMAT)
    }

    fn enable_regexp_lookahead_consumer_message_delivery_format(
        &mut self,
    ) -> Result<(), StoreError> {
        if self.delivery.is_some() || self.expected.is_some() || self.staged || self.completed != 0
        {
            return Err(incompatible_format());
        }
        self.select_format(REGEXP_LOOKAHEAD_CONSUMER_MESSAGE_DELIVERY_FORMAT)
    }
    fn enable_string_code_units_consumer_message_delivery_format(
        &mut self,
    ) -> Result<(), StoreError> {
        if self.delivery.is_some() || self.expected.is_some() || self.staged || self.completed != 0
        {
            return Err(incompatible_format());
        }
        self.select_format(STRING_CODE_UNITS_CONSUMER_MESSAGE_DELIVERY_FORMAT)
    }

    fn enable_bigint_primitive_consumer_message_delivery_format(
        &mut self,
    ) -> Result<(), StoreError> {
        if self.delivery.is_some() || self.expected.is_some() || self.staged || self.completed != 0
        {
            return Err(incompatible_format());
        }
        self.select_format(BIGINT_PRIMITIVE_CONSUMER_MESSAGE_DELIVERY_FORMAT)
    }
    fn enable_bigint_arithmetic_consumer_message_delivery_format(
        &mut self,
    ) -> Result<(), StoreError> {
        if self.delivery.is_some() || self.expected.is_some() || self.staged || self.completed != 0
        {
            return Err(incompatible_format());
        }
        self.select_format(BIGINT_ARITHMETIC_CONSUMER_MESSAGE_DELIVERY_FORMAT)
    }

    fn enable_string_char_code_at_consumer_message_delivery_format(
        &mut self,
    ) -> Result<(), StoreError> {
        if self.delivery.is_some() || self.expected.is_some() || self.staged || self.completed != 0
        {
            return Err(incompatible_format());
        }
        self.select_format(STRING_CHAR_CODE_AT_CONSUMER_MESSAGE_DELIVERY_FORMAT)
    }

    fn enable_array_callback_methods_consumer_message_delivery_format(
        &mut self,
    ) -> Result<(), StoreError> {
        if self.delivery.is_some() || self.expected.is_some() || self.staged || self.completed != 0
        {
            return Err(incompatible_format());
        }
        self.select_format(ARRAY_CALLBACK_METHODS_CONSUMER_MESSAGE_DELIVERY_FORMAT)
    }

    fn enable_large_byte_views_consumer_message_delivery_format(
        &mut self,
    ) -> Result<(), StoreError> {
        if self.delivery.is_some() || self.expected.is_some() || self.staged || self.completed != 0
        {
            return Err(incompatible_format());
        }
        self.select_format(LARGE_BYTE_VIEWS_CONSUMER_MESSAGE_DELIVERY_FORMAT)
    }

    fn enable_typed_array_set_consumer_message_delivery_format(
        &mut self,
    ) -> Result<(), StoreError> {
        if self.delivery.is_some() || self.expected.is_some() || self.staged || self.completed != 0
        {
            return Err(incompatible_format());
        }
        self.select_format(TYPED_ARRAY_SET_CONSUMER_MESSAGE_DELIVERY_FORMAT)
    }

    fn enable_named_async_functions_consumer_message_delivery_format(
        &mut self,
    ) -> Result<(), StoreError> {
        if self.delivery.is_some() || self.expected.is_some() || self.staged || self.completed != 0
        {
            return Err(incompatible_format());
        }
        self.select_format(NAMED_ASYNC_FUNCTIONS_CONSUMER_MESSAGE_DELIVERY_FORMAT)
    }
    fn enable_array_reduction_consumer_message_delivery_format(
        &mut self,
    ) -> Result<(), StoreError> {
        if self.delivery.is_some() || self.expected.is_some() || self.staged || self.completed != 0
        {
            return Err(incompatible_format());
        }
        self.select_format(ARRAY_REDUCTION_CONSUMER_MESSAGE_DELIVERY_FORMAT)
    }
    fn enable_regexp_properties_consumer_message_delivery_format(
        &mut self,
    ) -> Result<(), StoreError> {
        if self.delivery.is_some() || self.expected.is_some() || self.staged || self.completed != 0
        {
            return Err(incompatible_format());
        }
        self.select_format(REGEXP_PROPERTIES_CONSUMER_MESSAGE_DELIVERY_FORMAT)
    }
    fn enable_string_from_code_point_consumer_message_delivery_format(
        &mut self,
    ) -> Result<(), StoreError> {
        if self.delivery.is_some() || self.expected.is_some() || self.staged || self.completed != 0
        {
            return Err(incompatible_format());
        }
        self.select_format(STRING_FROM_CODE_POINT_CONSUMER_MESSAGE_DELIVERY_FORMAT)
    }
    fn enable_array_prototype_to_string_consumer_message_delivery_format(
        &mut self,
    ) -> Result<(), StoreError> {
        if self.delivery.is_some() || self.expected.is_some() || self.staged || self.completed != 0
        {
            return Err(incompatible_format());
        }
        self.select_format(ARRAY_PROTOTYPE_TO_STRING_CONSUMER_MESSAGE_DELIVERY_FORMAT)
    }
    fn enable_bigint_objects_consumer_message_delivery_format(&mut self) -> Result<(), StoreError> {
        if self.delivery.is_some() || self.expected.is_some() || self.staged || self.completed != 0
        {
            return Err(incompatible_format());
        }
        self.select_format(BIGINT_OBJECTS_CONSUMER_MESSAGE_DELIVERY_FORMAT)
    }
    fn enable_bigint_comparisons_consumer_message_delivery_format(
        &mut self,
    ) -> Result<(), StoreError> {
        if self.delivery.is_some() || self.expected.is_some() || self.staged || self.completed != 0
        {
            return Err(incompatible_format());
        }
        self.select_format(BIGINT_COMPARISONS_CONSUMER_MESSAGE_DELIVERY_FORMAT)
    }
    fn enable_bigint_operators_consumer_message_delivery_format(
        &mut self,
    ) -> Result<(), StoreError> {
        if self.delivery.is_some() || self.expected.is_some() || self.staged || self.completed != 0
        {
            return Err(incompatible_format());
        }
        self.select_format(BIGINT_OPERATORS_CONSUMER_MESSAGE_DELIVERY_FORMAT)
    }
    fn enable_object_descriptors_consumer_message_delivery_format(
        &mut self,
    ) -> Result<(), StoreError> {
        if self.delivery.is_some() || self.expected.is_some() || self.staged || self.completed != 0
        {
            return Err(incompatible_format());
        }
        self.select_format(OBJECT_DESCRIPTORS_CONSUMER_MESSAGE_DELIVERY_FORMAT)
    }
    fn enable_json_consumer_message_delivery_format(&mut self) -> Result<(), StoreError> {
        if self.delivery.is_some() || self.expected.is_some() || self.staged || self.completed != 0
        {
            return Err(incompatible_format());
        }
        self.select_format(JSON_CONSUMER_MESSAGE_DELIVERY_FORMAT)
    }
    fn enable_proxy_consumer_message_delivery_format(&mut self) -> Result<(), StoreError> {
        if self.delivery.is_some() || self.expected.is_some() || self.staged || self.completed != 0
        {
            return Err(incompatible_format());
        }
        self.select_format(PROXY_CONSUMER_MESSAGE_DELIVERY_FORMAT)
    }

    fn enable_exponentiation_format(&mut self) -> Result<(), StoreError> {
        self.select_format(EXPONENTIATION_FORMAT)
    }

    fn enable_bitwise_format(&mut self) -> Result<(), StoreError> {
        self.select_format(BITWISE_FORMAT)
    }
    fn enable_boxed_scalars_format(&mut self) -> Result<(), StoreError> {
        self.select_format(BOXED_SCALARS_FORMAT)
    }
    fn enable_durable_set_format(&mut self) -> Result<(), StoreError> {
        self.select_format(DURABLE_SET_FORMAT)
    }
    fn enable_set_composition_format(&mut self) -> Result<(), StoreError> {
        self.select_format(SET_COMPOSITION_FORMAT)
    }
    fn enable_native_errors_format(&mut self) -> Result<(), StoreError> {
        self.select_format(NATIVE_ERRORS_FORMAT)
    }
    fn enable_aggregate_error_format(&mut self) -> Result<(), StoreError> {
        self.select_format(AGGREGATE_ERROR_FORMAT)
    }
    fn enable_generators_format(&mut self) -> Result<(), StoreError> {
        self.select_format(GENERATORS_FORMAT)
    }
    fn enable_promise_combinators_format(&mut self) -> Result<(), StoreError> {
        self.select_format(PROMISE_COMBINATORS_FORMAT)
    }
    fn enable_template_literals_format(&mut self) -> Result<(), StoreError> {
        self.select_format(TEMPLATE_LITERALS_FORMAT)
    }
    fn enable_uint8array_iteration_format(&mut self) -> Result<(), StoreError> {
        self.select_format(UINT8ARRAY_ITERATION_FORMAT)
    }
    fn enable_base_classes_format(&mut self) -> Result<(), StoreError> {
        self.select_format(BASE_CLASSES_FORMAT)
    }
    fn enable_new_target_format(&mut self) -> Result<(), StoreError> {
        self.select_format(NEW_TARGET_FORMAT)
    }
    fn enable_derived_classes_format(&mut self) -> Result<(), StoreError> {
        self.select_format(DERIVED_CLASSES_FORMAT)
    }
    fn enable_reflect_call_format(&mut self) -> Result<(), StoreError> {
        self.select_format(REFLECT_CALL_FORMAT)
    }
    fn enable_arguments_object_format(&mut self) -> Result<(), StoreError> {
        self.select_format(ARGUMENTS_OBJECT_FORMAT)
    }
    fn enable_public_class_elements_format(&mut self) -> Result<(), StoreError> {
        self.select_format(PUBLIC_CLASS_ELEMENTS_FORMAT)
    }
    fn enable_private_class_elements_format(&mut self) -> Result<(), StoreError> {
        self.select_format(PRIVATE_CLASS_ELEMENTS_FORMAT)
    }
    fn enable_optional_chains_and_logical_assignment_format(&mut self) -> Result<(), StoreError> {
        self.select_format(OPTIONAL_CHAINS_AND_LOGICAL_ASSIGNMENT_FORMAT)
    }
    fn enable_async_iteration_format(&mut self) -> Result<(), StoreError> {
        self.select_format(ASYNC_ITERATION_FORMAT)
    }
    fn enable_async_generators_format(&mut self) -> Result<(), StoreError> {
        self.select_format(ASYNC_GENERATORS_FORMAT)
    }
    fn enable_assignment_patterns_format(&mut self) -> Result<(), StoreError> {
        self.select_format(ASSIGNMENT_PATTERNS_FORMAT)
    }
    fn enable_regexp_format(&mut self) -> Result<(), StoreError> {
        self.select_format(REGEXP_FORMAT)
    }

    fn enable_regexp_lookahead_format(&mut self) -> Result<(), StoreError> {
        self.select_format(REGEXP_LOOKAHEAD_FORMAT)
    }
    fn enable_string_code_units_format(&mut self) -> Result<(), StoreError> {
        self.select_format(STRING_CODE_UNITS_FORMAT)
    }

    fn enable_bigint_primitive_format(&mut self) -> Result<(), StoreError> {
        self.select_format(BIGINT_PRIMITIVE_FORMAT)
    }
    fn enable_bigint_arithmetic_format(&mut self) -> Result<(), StoreError> {
        self.select_format(BIGINT_ARITHMETIC_FORMAT)
    }

    fn enable_string_char_code_at_format(&mut self) -> Result<(), StoreError> {
        self.select_format(STRING_CHAR_CODE_AT_FORMAT)
    }

    fn enable_array_callback_methods_format(&mut self) -> Result<(), StoreError> {
        self.select_format(ARRAY_CALLBACK_METHODS_FORMAT)
    }

    fn enable_large_byte_views_format(&mut self) -> Result<(), StoreError> {
        self.select_format(LARGE_BYTE_VIEWS_FORMAT)
    }

    fn enable_typed_array_set_format(&mut self) -> Result<(), StoreError> {
        self.select_format(TYPED_ARRAY_SET_FORMAT)
    }

    fn enable_named_async_functions_format(&mut self) -> Result<(), StoreError> {
        self.select_format(NAMED_ASYNC_FUNCTIONS_FORMAT)
    }
    fn enable_array_reduction_format(&mut self) -> Result<(), StoreError> {
        self.select_format(ARRAY_REDUCTION_FORMAT)
    }
    fn enable_regexp_properties_format(&mut self) -> Result<(), StoreError> {
        self.select_format(REGEXP_PROPERTIES_FORMAT)
    }
    fn enable_string_from_code_point_format(&mut self) -> Result<(), StoreError> {
        self.select_format(STRING_FROM_CODE_POINT_FORMAT)
    }
    fn enable_array_prototype_to_string_format(&mut self) -> Result<(), StoreError> {
        self.select_format(ARRAY_PROTOTYPE_TO_STRING_FORMAT)
    }
    fn enable_bigint_objects_format(&mut self) -> Result<(), StoreError> {
        self.select_format(BIGINT_OBJECTS_FORMAT)
    }
    fn enable_bigint_comparisons_format(&mut self) -> Result<(), StoreError> {
        self.select_format(BIGINT_COMPARISONS_FORMAT)
    }
    fn enable_bigint_operators_format(&mut self) -> Result<(), StoreError> {
        self.select_format(BIGINT_OPERATORS_FORMAT)
    }
    fn enable_object_descriptors_format(&mut self) -> Result<(), StoreError> {
        self.select_format(OBJECT_DESCRIPTORS_FORMAT)
    }
    fn enable_json_format(&mut self) -> Result<(), StoreError> {
        self.select_format(JSON_FORMAT)
    }
    fn enable_proxy_format(&mut self) -> Result<(), StoreError> {
        self.select_format(PROXY_FORMAT)
    }

    fn enable_object_enumeration_format(&mut self) -> Result<(), StoreError> {
        self.store.layout.require_packed_set_layout()?;
        self.select_format(OBJECT_ENUMERATION_FORMAT)
    }

    fn enable_regexp_modifiers_format(&mut self) -> Result<(), StoreError> {
        self.store.layout.require_packed_set_layout()?;
        self.select_format(crate::store::REGEXP_MODIFIERS_FORMAT)
    }
    fn enable_array_search_format(&mut self) -> Result<(), StoreError> {
        self.store.layout.require_packed_set_layout()?;
        self.select_format(crate::store::ARRAY_SEARCH_FORMAT)
    }

    fn enable_numeric_globals_format(&mut self) -> Result<(), StoreError> {
        self.store.layout.require_packed_set_layout()?;
        self.select_format(crate::store::NUMERIC_GLOBALS_FORMAT)
    }

    fn enable_weak_collections_format(&mut self) -> Result<(), StoreError> {
        self.select_format(WEAK_COLLECTIONS_FORMAT)
    }

    #[cfg(feature = "native-finalization")]
    fn enable_finalization_registry_format(&mut self) -> Result<(), StoreError> {
        if !self.store.finalization_registry || self.expected.is_some() {
            return Err(incompatible_format());
        }
        if self.connection.is_none() || self.delivery.is_some() {
            return Err(problem(
                StoreErrorKind::Conflict,
                "SQLite writer is unavailable",
            ));
        }
        self.select_format(FINALIZATION_CLEANUP_FORMAT)?;
        if self.cleanup_history.is_none() {
            self.bind_cleanup_history()?;
        }
        // Even a directly selected empty lineage must reopen with a quiescent queue.
        crate::heap::Heap::for_initialization(self).initialize_promise_queue()?;
        Ok(())
    }

    #[cfg(feature = "native-finalization")]
    fn native_finalization_enabled(&self) -> bool {
        self.store.finalization_registry
            && self.format == FINALIZATION_CLEANUP_FORMAT
            && self.cleanup_history.is_some()
    }

    #[cfg(feature = "native-finalization")]
    fn run_finalization_input(
        &mut self,
        input: crate::vm::FinalizationInput<'_>,
        budget: u64,
    ) -> Result<crate::vm::DeliveryProgress, StoreError> {
        if !self.native_finalization_enabled() {
            return Err(incompatible_format());
        }
        crate::vm::dispatch_finalization(self, input, budget)
    }

    fn enable_finalization_cells_format(&mut self) -> Result<(), StoreError> {
        self.select_format(FINALIZATION_CELLS_FORMAT)
    }

    fn enable_guest_symbols_format(&mut self) -> Result<(), StoreError> {
        self.select_format(GUEST_SYMBOLS_FORMAT)
    }

    fn enable_array_methods_format(&mut self) -> Result<(), StoreError> {
        self.select_format(ARRAY_METHODS_FORMAT)
    }

    fn enable_exact_math_format(&mut self) -> Result<(), StoreError> {
        self.select_format(EXACT_MATH_FORMAT)
    }

    fn enable_object_methods_format(&mut self) -> Result<(), StoreError> {
        self.select_format(OBJECT_METHODS_FORMAT)
    }

    fn enable_object_rest_spread_format(&mut self) -> Result<(), StoreError> {
        self.select_format(OBJECT_REST_SPREAD_FORMAT)
    }

    fn enable_reflection_keys_format(&mut self) -> Result<(), StoreError> {
        self.select_format(REFLECTION_KEYS_FORMAT)
    }

    fn enable_for_in_format(&mut self) -> Result<(), StoreError> {
        self.select_format(FOR_IN_FORMAT)
    }

    fn enable_promise_methods_format(&mut self) -> Result<(), StoreError> {
        self.select_format(PROMISE_METHODS_FORMAT)
    }

    fn stage_group(&mut self, changes: &[Change]) -> Result<(), StoreError> {
        Self::stage_group(self, changes)
    }

    fn begin_delivery(&mut self) -> Result<(), StoreError> {
        Self::begin_delivery(self)
    }

    fn stage(&mut self, changes: &[Change], outputs: &[Output]) -> Result<(), StoreError> {
        Self::stage(self, changes, outputs)
    }

    fn read(&mut self, keys: &[PointKey]) -> Result<Vec<Option<Vec<u8>>>, StoreError> {
        Self::read(self, keys)
    }

    fn seek_finalization_token(
        &mut self,
        range: &crate::store::FinalizationTokenRange,
        after: Option<core::num::NonZeroU64>,
    ) -> Result<Option<crate::store::FinalizationTokenIndexHit>, StoreError> {
        Self::seek_finalization_token(self, range, after)
    }

    fn read_finalization_owner_len(
        &mut self,
        owner: core::num::NonZeroU64,
    ) -> Result<Option<usize>, StoreError> {
        Self::read_finalization_owner_len(self, owner)
    }

    fn read_finalization_held_len(&mut self, key: &PointKey) -> Result<Option<usize>, StoreError> {
        Self::read_finalization_held_len(self, key)
    }

    fn read_bounded(
        &mut self,
        key: &PointKey,
        max_bytes: usize,
    ) -> Result<Option<Vec<u8>>, StoreError> {
        let store = self.store;
        if store.layout.has_packed_masks() {
            return self.apply_masks(|connection, cache| {
                cache.read(store, connection, key, Some(max_bytes))
            });
        }
        self.apply(|connection| store.read_plain_bounded_record(connection, key, max_bytes))
    }

    fn read_bounded_with(
        &mut self,
        key: &PointKey,
        max_bytes: usize,
        approve: &mut dyn FnMut(&[u8]) -> bool,
    ) -> Result<crate::store::PrecopyRead, StoreError> {
        let store = self.store;
        self.apply(|connection| {
            if store.layout.has_packed_masks() && mask_pack::is_packed_address(key) {
                return Err(problem(
                    StoreErrorKind::UnsupportedFormat,
                    "pre-copy point reads require an ordinary point",
                ));
            }
            store.read_plain_bounded_with(connection, key, max_bytes, approve)
        })
    }

    fn read_artifact_len(
        &mut self,
        key: &PointKey,
        max_bytes: usize,
    ) -> Result<Option<usize>, StoreError> {
        let store = self.store;
        self.apply(|connection| store.read_artifact_length(connection, key, max_bytes))
    }

    fn finish_delivery(&mut self) -> Result<(), StoreError> {
        Self::finish_delivery(self)
    }

    fn discard_delivery(&mut self) -> Result<(), StoreError> {
        Self::discard_delivery(self)
    }

    fn discard(self) -> Result<(), StoreError> {
        Self::discard(self)
    }

    fn commit(self, next: NextHead, retire: &[String]) -> Publication {
        Self::commit(self, next, retire)
    }
}

fn known_failure(error: StoreError) -> Publication {
    match error.kind {
        StoreErrorKind::Conflict => Publication::Conflict,
        StoreErrorKind::Contention => Publication::Contention(error),
        _ => Publication::Failed(error),
    }
}
