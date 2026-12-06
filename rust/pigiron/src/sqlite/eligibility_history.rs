//! Independent pending registration history. The caller owns the transaction
//! and the binding to the candidate writer. No historical layout installs it.
mod edits;
#[cfg(any(test, feature = "native-finalization"))]
mod fixture;
#[cfg(any(test, feature = "native-finalization"))]
pub(crate) use fixture::CleanupIndex;
#[cfg(test)]
mod tests;

use core::num::NonZeroU64;

use rusqlite::{params, Connection, OptionalExtension, Row};

use super::database_error;
use crate::store::{
    finalization_eligibility::{Cell, Order, OwnerRange},
    problem, StoreError, StoreErrorKind,
};
pub(crate) use edits::apply_collection;
#[cfg(any(test, feature = "native-finalization"))]
use edits::remove;

// The delta table is empty between calls. It pairs changes without collecting
// a whole delivery's worth of locators in Rust or sorting held payloads.
const CLOCK_SCHEMA: &str = "CREATE TABLE pigiron_gc_clock (
    singleton INTEGER PRIMARY KEY CHECK (singleton = 1),
    last BLOB NOT NULL CHECK (length(last) = 8 AND last > zeroblob(8))
) STRICT, WITHOUT ROWID";
const PENDING_SCHEMA: &str = "CREATE TABLE pigiron_gc_pending (
    ordering BLOB PRIMARY KEY CHECK (length(ordering) = 16
        AND substr(ordering, 1, 8) > zeroblob(8) AND substr(ordering, 9, 8) > zeroblob(8)),
    owner BLOB NOT NULL CHECK (length(owner) = 8 AND owner > zeroblob(8)),
    ordinal BLOB GENERATED ALWAYS AS (substr(ordering, 9, 8)) VIRTUAL UNIQUE
) STRICT, WITHOUT ROWID";
const OWNER_SCHEMA: &str =
    "CREATE INDEX pigiron_gc_pending_by_owner ON pigiron_gc_pending (owner, ordering)";
const DELTA_SCHEMA: &str = "CREATE TABLE pigiron_gc_delta (
    ordinal BLOB PRIMARY KEY CHECK (length(ordinal) = 8 AND ordinal > zeroblob(8)),
    ordering BLOB NOT NULL CHECK (length(ordering) = 16
        AND substr(ordering, 1, 8) > zeroblob(8) AND substr(ordering, 9, 8) = ordinal),
    owner BLOB NOT NULL CHECK (length(owner) = 8 AND owner > zeroblob(8)),
    removing INTEGER NOT NULL CHECK (removing IN (0, 1))
) STRICT, WITHOUT ROWID";

const SCHEMA: [(&str, &str, &str); 4] = [
    ("table", "pigiron_gc_clock", CLOCK_SCHEMA),
    ("table", "pigiron_gc_pending", PENDING_SCHEMA),
    ("index", "pigiron_gc_pending_by_owner", OWNER_SCHEMA),
    ("table", "pigiron_gc_delta", DELTA_SCHEMA),
];

const LAST_PENDING: &str = "SELECT ordering FROM pigiron_gc_pending ORDER BY ordering DESC LIMIT 1";

#[cfg(any(test, feature = "native-finalization"))]
const ORDINAL: &str = "SELECT ordering, owner FROM pigiron_gc_pending WHERE ordinal = ?1";

#[cfg(any(test, feature = "native-finalization"))]
pub(crate) fn pending(db: &Connection, ordinal: NonZeroU64) -> Result<Option<Cell>, StoreError> {
    db.prepare_cached(ORDINAL)
        .map_err(database_error)?
        .query_row(params![ordinal.get().to_be_bytes()], decode)
        .optional()
        .map_err(database_error)?
        .transpose()
}

// CLEANUP69-HISTORY-1: the temporary journal follows the same savepoints as
// pending history. Every history edit must have a corresponding logical frame
// edit, even in an otherwise empty delivery. Only addresses are kept.
#[cfg(any(test, feature = "native-finalization"))]
pub(super) fn track_pending_edits(db: &Connection) -> Result<(), StoreError> {
    db.execute_batch(
        "CREATE TEMP TABLE pigiron_gc_changed (
            owner BLOB NOT NULL, ordinal BLOB NOT NULL, PRIMARY KEY (owner, ordinal)
         ) STRICT, WITHOUT ROWID;
         CREATE TEMP TRIGGER pigiron_gc_changed_insert AFTER INSERT ON main.pigiron_gc_pending
         BEGIN
            INSERT OR IGNORE INTO pigiron_gc_changed VALUES (NEW.owner, NEW.ordinal);
         END;
         CREATE TEMP TRIGGER pigiron_gc_changed_delete AFTER DELETE ON main.pigiron_gc_pending
         BEGIN
            INSERT OR IGNORE INTO pigiron_gc_changed VALUES (OLD.owner, OLD.ordinal);
         END;
         CREATE TEMP TRIGGER pigiron_gc_changed_update AFTER UPDATE ON main.pigiron_gc_pending
         BEGIN
            INSERT OR IGNORE INTO pigiron_gc_changed VALUES (OLD.owner, OLD.ordinal);
            INSERT OR IGNORE INTO pigiron_gc_changed VALUES (NEW.owner, NEW.ordinal);
         END;",
    )
    .map_err(database_error)
}

#[cfg(any(test, feature = "native-finalization"))]
pub(super) fn check_pending_edits(
    db: &Connection,
    has_frame_edit: impl Fn(&crate::store::PointKey) -> bool,
) -> Result<(), StoreError> {
    use crate::heap::finalization_cells::cell_key;

    let mut query = db
        .prepare_cached("SELECT owner, ordinal FROM temp.pigiron_gc_changed")
        .map_err(database_error)?;
    let mut rows = query.query([]).map_err(database_error)?;
    while let Some(row) = rows.next().map_err(database_error)? {
        let owner: [u8; 8] = row.get(0).map_err(database_error)?;
        let ordinal: [u8; 8] = row.get(1).map_err(database_error)?;
        let owner =
            word(&owner).ok_or_else(|| corrupt("invalid owner in eligibility history edit"))?;
        let ordinal =
            word(&ordinal).ok_or_else(|| corrupt("invalid ordinal in eligibility history edit"))?;
        if !has_frame_edit(&cell_key(owner.into(), ordinal)) {
            return Err(corrupt("eligibility history edit has no registration edit"));
        }
    }
    Ok(())
}

const VAT: &str = "SELECT ordering, owner FROM pigiron_gc_pending
    WHERE ordering > ?1 ORDER BY ordering LIMIT 1";
const OWNER: &str = "SELECT ordering, owner FROM pigiron_gc_pending
    WHERE owner = ?1 AND ordering > ?2 AND ordering <= ?3 ORDER BY ordering LIMIT 1";

fn corrupt(reason: &'static str) -> StoreError {
    problem(StoreErrorKind::Corrupt, reason)
}

pub(crate) fn create(db: &Connection) -> Result<(), StoreError> {
    edits::with_savepoint(db, || {
        for (_, _, ddl) in SCHEMA {
            db.execute_batch(ddl).map_err(database_error)?;
        }
        Ok(())
    })
}

// CLEANUP69-TUPLE-1, CLEANUP69-HISTORY-1: validate the persisted history
// before using it under the trusted store contract.
pub(crate) fn check_schema(db: &Connection) -> Result<(), StoreError> {
    let mut query = db
        .prepare_cached(
            "SELECT EXISTS (SELECT 1 FROM main.sqlite_schema WHERE type = ?1 AND name = ?2
                AND CASE WHEN octet_length(sql) = octet_length(?3) THEN sql = ?3 END)",
        )
        .map_err(database_error)?;
    for (kind, name, ddl) in SCHEMA {
        let matches = query
            .query_row(params![kind, name, ddl], |row| row.get::<_, bool>(0))
            .map_err(database_error)?;
        if !matches {
            return Err(problem(
                StoreErrorKind::Corrupt,
                format!("unexpected SQLite eligibility history schema for {name}"),
            ));
        }
    }
    if edits::has_unmatched_delta(db)? {
        return Err(corrupt("eligibility history delta is not empty at entry"));
    }

    let clock = collection(db)?;
    // The big-endian ordering key starts with the clearing ordinal, so the
    // last primary key bounds the clearing ordinals in the full pending set.
    let highest = db
        .prepare_cached(LAST_PENDING)
        .and_then(|mut query| {
            query
                .query_row([], |row| {
                    Ok(row
                        .get_ref(0)?
                        .as_blob()
                        .ok()
                        .and_then(Order::decode)
                        .ok_or_else(|| corrupt("invalid pending order")))
                })
                .optional()
        })
        .map_err(database_error)?
        .transpose()?;
    if let Some(order) = highest {
        let clock = clock.ok_or_else(|| corrupt("pending eligibility without a history clock"))?;
        if order.clearing_input > clock {
            return Err(corrupt("pending eligibility exceeds the history clock"));
        }
    }
    Ok(())
}

fn word(value: &[u8]) -> Option<NonZeroU64> {
    NonZeroU64::new(u64::from_be_bytes(value.try_into().ok()?))
}

pub(crate) fn collection(db: &Connection) -> Result<Option<NonZeroU64>, StoreError> {
    db.query_row(
        "SELECT last FROM pigiron_gc_clock WHERE singleton = 1",
        [],
        |row| {
            Ok(row
                .get_ref(0)?
                .as_blob()
                .ok()
                .and_then(word)
                .ok_or_else(|| corrupt("invalid eligibility history position")))
        },
    )
    .optional()
    .map_err(database_error)?
    .transpose()
}

fn decode(row: &Row<'_>) -> rusqlite::Result<Result<Cell, StoreError>> {
    let order = row.get_ref(0)?.as_blob().ok().and_then(Order::decode);
    let owner = row.get_ref(1)?.as_blob().ok().and_then(word);
    Ok(match (order, owner) {
        (Some(order), Some(owner)) => Ok(Cell { owner, order }),
        _ => Err(corrupt("invalid pending locator")),
    })
}

pub(crate) fn next(db: &Connection, after: Option<Order>) -> Result<Option<Cell>, StoreError> {
    let lower = after.map(Order::encode).unwrap_or_default();
    db.prepare_cached(VAT)
        .map_err(database_error)?
        .query_row(params![lower], decode)
        .optional()
        .map_err(database_error)?
        .transpose()
}

pub(crate) fn next_owner(db: &Connection, range: OwnerRange) -> Result<Option<Cell>, StoreError> {
    let lower = range.after.map(Order::encode).unwrap_or_default();
    db.prepare_cached(OWNER)
        .map_err(database_error)?
        .query_row(
            params![
                range.owner.get().to_be_bytes(),
                lower,
                range.through.encode()
            ],
            decode,
        )
        .optional()
        .map_err(database_error)?
        .transpose()
}

impl crate::store::finalization_eligibility::history::HistoryView for rusqlite::Transaction<'_> {
    fn last_collection(&self) -> Result<Option<NonZeroU64>, StoreError> {
        collection(self)
    }

    fn next_pending(&self, after: Option<Order>) -> Result<Option<Cell>, StoreError> {
        next(self, after)
    }
}

#[test]
fn history_seeks_use_bounded_order_ranges() {
    let mut db = Connection::open_in_memory().unwrap();
    let tx = db.transaction().unwrap();
    create(&tx).unwrap();
    for (sql, index, bounds) in [
        (VAT, "PRIMARY KEY", "ordering>?"),
        (ORDINAL, "sqlite_autoindex_pigiron_gc_pending", "ordinal=?"),
        (
            OWNER,
            "pigiron_gc_pending_by_owner",
            "owner=? AND ordering>? AND ordering<?",
        ),
    ] {
        let mut query = tx.prepare(&format!("EXPLAIN QUERY PLAN {sql}")).unwrap();
        let args = vec![&[0u8; 16]; query.parameter_count()];
        let plan = query
            .query_map(rusqlite::params_from_iter(args), |row| {
                row.get::<_, String>(3)
            })
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap();
        assert_eq!(plan.len(), 1, "{plan:?}");
        assert!(
            plan[0].contains("SEARCH pigiron_gc_pending")
                && plan[0].contains(index)
                && plan[0].contains(bounds),
            "{plan:?}"
        );
    }
}
