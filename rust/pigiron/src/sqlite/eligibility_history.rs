//! Independent pending registration history. The caller owns the transaction
//! and the binding to the candidate writer. No historical layout installs it.
mod edits;
#[cfg(test)]
mod fixture;
#[cfg(test)]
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
#[cfg(test)]
use edits::remove;

// The delta table is empty between calls. It pairs changes without collecting
// a whole delivery's worth of locators in Rust or sorting held payloads.
const SCHEMA: &str = "
CREATE TABLE pigiron_gc_clock (
    singleton INTEGER PRIMARY KEY CHECK (singleton = 1),
    last BLOB NOT NULL CHECK (length(last) = 8 AND last > zeroblob(8))
) STRICT, WITHOUT ROWID;
CREATE TABLE pigiron_gc_pending (
    ordering BLOB PRIMARY KEY CHECK (length(ordering) = 16
        AND substr(ordering, 1, 8) > zeroblob(8) AND substr(ordering, 9, 8) > zeroblob(8)),
    owner BLOB NOT NULL CHECK (length(owner) = 8 AND owner > zeroblob(8)),
    ordinal BLOB GENERATED ALWAYS AS (substr(ordering, 9, 8)) VIRTUAL UNIQUE
) STRICT, WITHOUT ROWID;
CREATE INDEX pigiron_gc_pending_by_owner ON pigiron_gc_pending (owner, ordering);
CREATE TABLE pigiron_gc_delta (
    ordinal BLOB PRIMARY KEY CHECK (length(ordinal) = 8 AND ordinal > zeroblob(8)),
    ordering BLOB NOT NULL CHECK (length(ordering) = 16
        AND substr(ordering, 1, 8) > zeroblob(8) AND substr(ordering, 9, 8) = ordinal),
    owner BLOB NOT NULL CHECK (length(owner) = 8 AND owner > zeroblob(8)),
    removing INTEGER NOT NULL CHECK (removing IN (0, 1))
) STRICT, WITHOUT ROWID;
";

const VAT: &str = "SELECT ordering, owner FROM pigiron_gc_pending
    WHERE ordering > ?1 ORDER BY ordering LIMIT 1";
const OWNER: &str = "SELECT ordering, owner FROM pigiron_gc_pending
    WHERE owner = ?1 AND ordering > ?2 AND ordering <= ?3 ORDER BY ordering LIMIT 1";

fn corrupt(reason: &'static str) -> StoreError {
    problem(StoreErrorKind::Corrupt, reason)
}

pub(crate) fn create(db: &Connection) -> Result<(), StoreError> {
    edits::with_savepoint(db, || db.execute_batch(SCHEMA).map_err(database_error))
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
