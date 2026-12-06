//! Disposable GC edit staging. The exclusive caller authenticates edit roles
//! against the source and owns all publication authority.

use rusqlite::{params, types::ValueRef, Connection, Error, OptionalExtension, Row, Transaction};

use super::database_error;
use crate::{
    compiler::ScriptProfile,
    heap::{
        finalization_cells::{
            self as cells, CellFrame, MAX_TARGET_BYTES, MAX_TOKEN_INDEX_KEY_BYTES,
        },
        weak,
    },
    store::{
        finalization_eligibility::{collection_key, records::ClearedFrame, Cell, Order},
        problem, Change, PointKey, Space, StoreError, StoreErrorKind,
    },
};

const MAX_BATCH: usize = 5;
const ORDINAL_BYTES: usize = 8;
const CLOCK_KEY_BYTES: usize = 23;
// Cleared header and held width, plus at most one retained token.
const MAX_CLEARED_BODY: usize = 14 + MAX_TARGET_BYTES;
// The largest put pairs the 17-byte cell address with a cleared frame.
// Check the combined width even when both columns separately fit.
const MAX_EDIT_PAYLOAD: usize = 17 + MAX_CLEARED_BODY;
// Active puts only remove a token and contain the target alone.
const MAX_ACTIVE_REWRITE: usize = 7 + MAX_TARGET_BYTES;
const VAT_INDEX: u8 = 0x23;
const OWNER_INDEX: u8 = 0x24;

// These coarse guards bound SQLite's result columns before Rust validates
// the exact local edit shape on borrowed slices. The caller authenticates
// the source, issuance and cross-record relationships.
const SCHEMA: &str = "
CREATE TABLE edits (
    space INTEGER NOT NULL CHECK (space IN (1, 4)),
    key BLOB NOT NULL CHECK (length(key) <= CASE space WHEN 4 THEN 23 ELSE 148 END),
    body BLOB CHECK (length(body) <= CASE space WHEN 4 THEN 8 ELSE 144 END),
    PRIMARY KEY (space, key)
) WITHOUT ROWID, STRICT;
";

const INSERT: &str = "INSERT INTO edits (space, key, body) VALUES (?1, ?2, ?3)";
macro_rules! ordered_select {
    ($condition:literal) => {
        concat!(
            "SELECT CASE WHEN typeof(space) = 'integer' THEN space END,
                typeof(body) = 'null',
                CASE WHEN typeof(key) = 'blob'
                    AND length(key) <= CASE space WHEN 4 THEN :clock_key ELSE :heap_key END
                    THEN key END,
                CASE WHEN typeof(body) = 'blob'
                    AND length(body) <= CASE space WHEN 4 THEN :clock_body ELSE :heap_body END
                    AND length(key) + length(body) <= :payload
                    THEN body END
             FROM edits ",
            $condition,
            " ORDER BY space, key LIMIT 1",
        )
    };
}

const FIRST: &str = ordered_select!("");
const NEXT: &str = ordered_select!("WHERE (space, key) > (:space, :key)");

pub(crate) struct Scratch {
    connection: Connection,
    invalid: Option<StoreError>,
}

impl Scratch {
    pub(crate) fn new() -> Result<Self, StoreError> {
        let connection = Connection::open("").map_err(database_error)?;
        connection.execute_batch(SCHEMA).map_err(database_error)?;
        Ok(Self {
            connection,
            invalid: None,
        })
    }

    fn available(&self) -> Result<(), StoreError> {
        self.invalid
            .as_ref()
            .map_or(Ok(()), |error| Err(error.clone()))
    }

    /// Stage one indivisible edit batch. Any failure invalidates this image,
    /// including a duplicate key in this or an earlier batch.
    pub(crate) fn stage(&mut self, edits: &[Change]) -> Result<(), StoreError> {
        self.available()?;
        let result = if edits.len() <= MAX_BATCH {
            stage(&mut self.connection, edits)
        } else {
            Err(corrupt("collection edit batch exceeds five changes"))
        };
        if let Err(error) = &result {
            self.invalid = Some(error.clone());
        }
        result
    }

    pub(crate) fn freeze(self) -> Result<Frozen, StoreError> {
        self.available()?;
        self.connection
            .pragma_update(None, "query_only", true)
            .map_err(database_error)?;
        Ok(Frozen {
            connection: self.connection,
        })
    }
}

fn stage(connection: &mut Connection, edits: &[Change]) -> Result<(), StoreError> {
    let tx = connection.transaction().map_err(database_error)?;
    if let Err(error) = insert(&tx, edits) {
        return match tx.rollback().map_err(database_error) {
            Ok(()) => Err(error),
            Err(rollback) => Err(problem(
                rollback.kind,
                format!("{error}; collection edit rollback failed: {rollback}"),
            )),
        };
    }
    tx.commit().map_err(database_error)
}

fn insert(tx: &Transaction<'_>, edits: &[Change]) -> Result<(), StoreError> {
    let mut insert = tx.prepare_cached(INSERT).map_err(database_error)?;
    for edit in edits {
        let (key, body) = match edit {
            Change::Put(key, body) => (key, Some(body.as_slice())),
            Change::Delete(key) => (key, None),
        };
        validate(key.space, &key.key, body)?;
        insert
            .execute(params![key.space as i64, key.key, body])
            .map_err(|error| match &error {
                Error::SqliteFailure(cause, _)
                    if cause.extended_code == rusqlite::ffi::SQLITE_CONSTRAINT_PRIMARYKEY =>
                {
                    corrupt("duplicate collection edit address")
                }
                Error::SqliteFailure(cause, _)
                    if cause.extended_code == rusqlite::ffi::SQLITE_CONSTRAINT_CHECK =>
                {
                    corrupt("collection edit exceeds its address or body bounds")
                }
                _ => database_error(error),
            })?;
    }
    Ok(())
}

pub(crate) struct Frozen {
    connection: Connection,
}

impl Frozen {
    /// Exercise the first history update in a separate disposable database.
    /// This diagnostic holds only one bounded edit row at a time.
    pub(crate) fn rehearse_first(&self) -> Result<(), StoreError> {
        use super::eligibility_history as history;
        use crate::store::finalization_eligibility::OwnerRange;
        let mut connection = Connection::open("").map_err(database_error)?;
        let tx = connection.transaction().map_err(database_error)?;
        history::create(&tx)?;
        let mut after = None;
        let stream = std::iter::from_fn(|| {
            let edit = self.next(after.as_ref()).transpose()?;
            if let Ok(Change::Put(key, _) | Change::Delete(key)) = &edit {
                after = Some(key.clone());
            }
            Some(edit)
        });
        history::apply_collection(&tx, stream)?;
        // The earliest vat locator must also be first in its owner's range.
        if let Some(first) = history::next(&tx, None)? {
            let range = OwnerRange {
                owner: first.owner,
                after: None,
                through: first.order,
            };
            if history::next_owner(&tx, range)? != Some(first) {
                return Err(corrupt("inconsistent first eligibility locator"));
            }
        }
        tx.commit().map_err(database_error)
    }

    pub(crate) fn next(&self, after: Option<&PointKey>) -> Result<Option<Change>, StoreError> {
        read_next(&self.connection, after)
    }
}

fn read_next(db: &Connection, after: Option<&PointKey>) -> Result<Option<Change>, StoreError> {
    let mut seek = db
        .prepare_cached(if after.is_some() { NEXT } else { FIRST })
        .map_err(database_error)?;
    let bounds: &[(&str, &dyn rusqlite::ToSql)] = &[
        (":clock_key", &CLOCK_KEY_BYTES),
        (":heap_key", &MAX_TOKEN_INDEX_KEY_BYTES),
        (":clock_body", &ORDINAL_BYTES),
        (":heap_body", &MAX_CLEARED_BODY),
        (":payload", &MAX_EDIT_PAYLOAD),
    ];
    let result = if let Some(after) = after {
        if after.key.len() > MAX_TOKEN_INDEX_KEY_BYTES {
            return Err(corrupt("oversized collection edit seek address"));
        }
        let space = after.space as i64;
        let params = [
            bounds[0],
            bounds[1],
            bounds[2],
            bounds[3],
            bounds[4],
            (":space", &space),
            (":key", &after.key),
        ];
        seek.query_row(&params[..], decode)
    } else {
        seek.query_row(bounds, decode)
    };
    result.optional().map_err(database_error)?.transpose()
}

fn decode(row: &Row<'_>) -> rusqlite::Result<Result<Change, StoreError>> {
    let space = match row.get_ref(0)? {
        ValueRef::Integer(1) => Space::Heap,
        ValueRef::Integer(4) => Space::Allocation,
        _ => return Ok(Err(corrupt("invalid staged collection edit space"))),
    };
    let ValueRef::Blob(key) = row.get_ref(2)? else {
        return Ok(Err(corrupt("invalid staged collection edit address")));
    };
    let body = match row.get_ref(3)? {
        ValueRef::Blob(body) => Some(body),
        ValueRef::Null if row.get::<_, bool>(1)? => None,
        _ => return Ok(Err(corrupt("invalid staged collection edit body"))),
    };
    if let Err(error) = validate(space, key, body) {
        return Ok(Err(error));
    }
    let key = PointKey {
        space,
        key: key.to_vec(),
    };
    Ok(Ok(match body {
        Some(body) => Change::Put(key, body.to_vec()),
        None => Change::Delete(key),
    }))
}

fn validate(space: Space, key: &[u8], body: Option<&[u8]>) -> Result<(), StoreError> {
    let bad_key = || corrupt("invalid collection edit address");
    let bad_body = || corrupt("invalid collection edit body");
    let profile = ScriptProfile::FinalizationRegistry68;
    match space {
        Space::Allocation if key == collection_key().key => {
            let body = body.ok_or_else(bad_body)?;
            cells::decode_cell_id(body)?;
        }
        Space::Heap if key.len() <= MAX_TOKEN_INDEX_KEY_BYTES => match key {
            [cells::ACTIVE_CELL, ..] => {
                cells::decode_cell_key(key, cells::ACTIVE_CELL)?;
                match body {
                    None => (),
                    Some(body @ [1, ..]) if body.len() <= MAX_ACTIVE_REWRITE => {
                        let frame = CellFrame::decode(body)?;
                        if frame.token.is_some() {
                            return Err(bad_body());
                        }
                        weak::decode_key(profile, frame.target)?;
                    }
                    Some(body) if body.len() <= MAX_CLEARED_BODY => {
                        ClearedFrame::decode(body)?;
                    }
                    Some(_) => return Err(bad_body()),
                }
            }
            [cells::HELD, ..] if body.is_none() => {
                cells::decode_cell_key(key, cells::HELD)?;
            }
            [cells::TOKEN_INDEX, ..] if body.is_none() => {
                let (_, token, _) = cells::decode_token_index_key(key)?;
                weak::decode_key(profile, token)?;
            }
            [weak::MAP_MEMBERSHIP | weak::MAP_VALUE | weak::SET_MEMBERSHIP, ..]
                if body.is_none() =>
            {
                let (_, suffix) = weak::address(key)?;
                weak::decode_key(profile, suffix)?;
            }
            [VAT_INDEX, suffix @ ..] => {
                Order::decode(suffix).ok_or_else(bad_key)?;
                if let Some(body) = body {
                    cells::decode_cell_id(body)?;
                }
            }
            [OWNER_INDEX, suffix @ ..] => {
                Cell::decode_owner_key(suffix).ok_or_else(bad_key)?;
                if body.is_some_and(|body| body != [1]) {
                    return Err(bad_body());
                }
            }
            _ => return Err(bad_key()),
        },
        _ => return Err(bad_key()),
    }
    Ok(())
}

fn corrupt(reason: &'static str) -> StoreError {
    problem(StoreErrorKind::Corrupt, reason)
}

#[cfg(test)]
mod tests;
