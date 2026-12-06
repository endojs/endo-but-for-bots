//! Indexed updates to the trusted eligibility history in a caller-owned transaction.
//! Callers supply an authenticated, ordered edit stream, independent of this history.

use std::num::NonZeroU64;

use rusqlite::{params, Connection, Error, ErrorCode, OptionalExtension};

use super::{collection, corrupt, database_error};
use crate::store::{
    finalization_eligibility::{collection_key, records, Cell, Order},
    problem, Change, PointKey, Space, StoreError, StoreErrorKind,
};

const BEGIN: &str = "SAVEPOINT pigiron_gc_history_apply";
const RELEASE: &str = "RELEASE pigiron_gc_history_apply";
const ROLLBACK: &str = "ROLLBACK TO pigiron_gc_history_apply; RELEASE pigiron_gc_history_apply";

pub(crate) fn apply_collection(
    db: &Connection,
    changes: impl IntoIterator<Item = Result<Change, StoreError>>,
) -> Result<(), StoreError> {
    with_savepoint(db, || apply(db, changes))
}

pub(super) fn with_savepoint(
    db: &Connection,
    operation: impl FnOnce() -> Result<(), StoreError>,
) -> Result<(), StoreError> {
    require_transaction(db)?;
    db.execute_batch(BEGIN).map_err(database_error)?;
    match operation().and_then(|()| db.execute_batch(RELEASE).map_err(database_error)) {
        Ok(()) => Ok(()),
        Err(error) => match db.execute_batch(ROLLBACK).map_err(database_error) {
            Ok(()) => Err(error),
            Err(rollback) => Err(problem(
                rollback.kind,
                format!("{error}; eligibility history savepoint rollback failed: {rollback}"),
            )),
        },
    }
}

fn apply(
    db: &Connection,
    changes: impl IntoIterator<Item = Result<Change, StoreError>>,
) -> Result<(), StoreError> {
    let next = collection(db)?
        .map_or(Some(NonZeroU64::MIN), |last| last.checked_add(1))
        .ok_or_else(|| corrupt("eligibility history collection ordinal exhausted"))?;
    if has_unmatched_delta(db)? {
        return Err(corrupt("eligibility history delta is not empty at entry"));
    }

    let ordinal_key = collection_key();
    let mut previous: Option<PointKey> = None;
    let mut saw_collection = false;
    for change in changes {
        let (key, body) = match change? {
            Change::Put(key, value) => (key, Some(value)),
            Change::Delete(key) => (key, None),
        };
        if previous.as_ref().is_some_and(|prior| prior >= &key) {
            return Err(corrupt("collection history edits are not strictly ordered"));
        }
        if key == ordinal_key {
            if body.as_deref() != Some(next.get().to_be_bytes().as_slice()) {
                return Err(corrupt("wrong ordinal edit for collection history"));
            }
            saw_collection = true;
        } else if key.space == Space::Heap {
            match key.key.first() {
                Some(0x23) => stage_vat(db, &key, body.as_deref(), next)?,
                Some(0x24) => apply_owner(db, &key, body.as_deref())?,
                _ => {}
            }
        }
        previous = Some(key);
    }

    if !saw_collection {
        return Err(corrupt(
            "missing collection ordinal edit for eligibility history",
        ));
    }
    if has_unmatched_delta(db)? {
        return Err(corrupt("missing owner eligibility history edit"));
    }
    let updated = db
        .prepare_cached(
            "INSERT INTO pigiron_gc_clock(singleton, last) VALUES (1, ?1)
             ON CONFLICT (singleton) DO UPDATE SET last = excluded.last",
        )
        .and_then(|mut update| update.execute([next.get().to_be_bytes()]))
        .map_err(mutation_error)?;
    exactly_one(updated, "collection history clock did not advance")
}

pub(super) fn has_unmatched_delta(db: &Connection) -> Result<bool, StoreError> {
    db.prepare_cached("SELECT EXISTS (SELECT 1 FROM pigiron_gc_delta)")
        .and_then(|mut query| query.query_row([], |row| row.get(0)))
        .map_err(database_error)
}

// All vat addresses sort before the owner addresses. These probes see the
// untouched prior state, including anything this collection intends to remove.
fn stage_vat(
    db: &Connection,
    key: &PointKey,
    body: Option<&[u8]>,
    next: NonZeroU64,
) -> Result<(), StoreError> {
    let cell = match body {
        Some(value) => {
            let cell = records::decode_vat(key, value)?;
            if cell.order.clearing_input != next || issued_pending(db, cell.order.ordinal)? {
                return Err(corrupt(
                    "eligibility edit rewrites a prior order or ordinal",
                ));
            }
            cell
        }
        None => {
            let order = Order::decode(&key.key[1..])
                .ok_or_else(|| corrupt("invalid vat cleanup eligibility deletion key"))?;
            Cell {
                owner: prior_owner(db, order)?,
                order,
            }
        }
    };
    let inserted = db
        .prepare_cached(
            "INSERT INTO pigiron_gc_delta(ordinal, ordering, owner, removing)
             VALUES (?1, ?2, ?3, ?4)",
        )
        .and_then(|mut insert| {
            insert.execute(params![
                cell.order.ordinal.get().to_be_bytes(),
                cell.order.encode(),
                cell.owner.get().to_be_bytes(),
                body.is_none(),
            ])
        })
        .map_err(mutation_error)?;
    exactly_one(inserted, "vat eligibility edit was not staged")
}

fn issued_pending(db: &Connection, ordinal: NonZeroU64) -> Result<bool, StoreError> {
    db.prepare_cached("SELECT EXISTS (SELECT 1 FROM pigiron_gc_pending WHERE ordinal = ?1)")
        .and_then(|mut query| query.query_row([ordinal.get().to_be_bytes()], |row| row.get(0)))
        .map_err(database_error)
}

fn prior_owner(db: &Connection, order: Order) -> Result<NonZeroU64, StoreError> {
    let owner = db
        .prepare_cached("SELECT owner FROM pigiron_gc_pending WHERE ordering = ?1")
        .and_then(|mut query| {
            query
                .query_row([order.encode()], |row| row.get::<_, [u8; 8]>(0))
                .optional()
        })
        .map_err(database_error)?
        .ok_or_else(|| corrupt("vat deletion has no exact prior eligibility"))?;
    NonZeroU64::new(u64::from_be_bytes(owner))
        .ok_or_else(|| corrupt("invalid prior eligibility owner"))
}

fn apply_owner(db: &Connection, key: &PointKey, body: Option<&[u8]>) -> Result<(), StoreError> {
    let cell = records::decode_owner(key, body.unwrap_or(&[1]))?;
    let paired = db
        .prepare_cached(
            "DELETE FROM pigiron_gc_delta
             WHERE ordinal = ?1 AND ordering = ?2 AND owner = ?3 AND removing = ?4",
        )
        .and_then(|mut delete| {
            delete.execute(params![
                cell.order.ordinal.get().to_be_bytes(),
                cell.order.encode(),
                cell.owner.get().to_be_bytes(),
                body.is_none(),
            ])
        })
        .map_err(database_error)?;
    exactly_one(paired, "unpaired or crossed eligibility history edits")?;

    if body.is_none() {
        remove(db, cell)?;
    } else {
        let inserted = db
            .prepare_cached("INSERT INTO pigiron_gc_pending(ordering, owner) VALUES (?1, ?2)")
            .and_then(|mut insert| {
                insert.execute(params![cell.order.encode(), cell.owner.get().to_be_bytes()])
            })
            .map_err(mutation_error)?;
        exactly_one(inserted, "new eligibility was not installed")?;
    }
    Ok(())
}

pub(crate) fn remove(db: &Connection, cell: Cell) -> Result<(), StoreError> {
    require_transaction(db)?;

    let deleted = db
        .prepare_cached("DELETE FROM pigiron_gc_pending WHERE ordering = ?1 AND owner = ?2")
        .and_then(|mut delete| {
            delete.execute(params![cell.order.encode(), cell.owner.get().to_be_bytes()])
        })
        .map_err(database_error)?;
    exactly_one(deleted, "eligibility deletion has no exact prior locator")
}

fn require_transaction(db: &Connection) -> Result<(), StoreError> {
    if db.is_autocommit() {
        return Err(problem(
            StoreErrorKind::Conflict,
            "eligibility history requires an active transaction",
        ));
    }
    Ok(())
}

fn exactly_one(changed: usize, reason: &'static str) -> Result<(), StoreError> {
    if changed == 1 {
        Ok(())
    } else {
        Err(corrupt(reason))
    }
}

fn mutation_error(error: Error) -> StoreError {
    match &error {
        Error::SqliteFailure(cause, _)
            if cause.code == ErrorCode::ConstraintViolation
                && matches!(
                    cause.extended_code,
                    rusqlite::ffi::SQLITE_CONSTRAINT_PRIMARYKEY
                        | rusqlite::ffi::SQLITE_CONSTRAINT_UNIQUE
                ) =>
        {
            corrupt("duplicate eligibility history locator or ordinal")
        }
        _ => database_error(error),
    }
}
