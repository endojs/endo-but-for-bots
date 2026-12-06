//! Disposable GC edit staging. The exclusive caller validates the edit roles,
//! binds this image to its source, and owns all publication authority.

use rusqlite::{params, Connection, Error, OptionalExtension, Transaction};

use super::database_error;
use crate::{
    heap::finalization_cells::{MAX_ACTIVE_CELL_BYTES, MAX_TOKEN_INDEX_KEY_BYTES},
    store::{problem, Change, PointKey, Space, StoreError, StoreErrorKind},
};

const MAX_BATCH: usize = 5;
const ORDINAL_BYTES: usize = 8;

// Bounds follow the largest edit role in each namespace. The caller checks
// the precise address, tag, encoding and companion rules for each role.
const SCHEMA: &str = "
CREATE TABLE edits (
    space INTEGER NOT NULL CHECK (space IN (1, 4)),
    key BLOB NOT NULL CHECK (length(key) <= 148),
    body BLOB CHECK (length(body) <= CASE space WHEN 4 THEN 8 ELSE 267 END),
    PRIMARY KEY (space, key)
) WITHOUT ROWID, STRICT;
";

const INSERT: &str = "INSERT INTO edits (space, key, body) VALUES (?1, ?2, ?3)";
const NEXT: &str = "
SELECT space, body IS NULL,
    CASE WHEN typeof(key) = 'blob' AND length(key) <= ?3 THEN key END,
    CASE WHEN typeof(body) = 'blob'
        AND length(body) <= CASE space WHEN 4 THEN ?4 ELSE ?5 END THEN body END
FROM edits WHERE (space, key) > (?1, ?2)
ORDER BY space, key LIMIT 1
";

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

    /// Exercise the first history update on the same private database as the
    /// proposed edits. The ordered cursor holds only one bounded row at a time.
    pub(crate) fn freeze_first(mut self) -> Result<Frozen, StoreError> {
        use super::eligibility_history as history;
        use crate::store::finalization_eligibility::OwnerRange;
        self.available()?;
        let tx = self.connection.transaction().map_err(database_error)?;
        history::create(&tx)?;
        let mut after = None;
        let stream = std::iter::from_fn(|| {
            let edit = read_next(&tx, after.as_ref()).transpose()?;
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
        tx.commit().map_err(database_error)?;
        self.freeze()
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
        let max_body = match key.space {
            Space::Heap => MAX_ACTIVE_CELL_BYTES,
            Space::Allocation => ORDINAL_BYTES,
            _ => return Err(corrupt("invalid collection edit namespace")),
        };
        if key.key.len() > MAX_TOKEN_INDEX_KEY_BYTES
            || body.is_some_and(|body| body.len() > max_body)
        {
            return Err(corrupt(
                "collection edit exceeds its address or body bounds",
            ));
        }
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
    pub(crate) fn next(&self, after: Option<&PointKey>) -> Result<Option<Change>, StoreError> {
        read_next(&self.connection, after)
    }
}

fn read_next(db: &Connection, after: Option<&PointKey>) -> Result<Option<Change>, StoreError> {
    let (space, key) = after.map_or((-1, &[][..]), |point| {
        (point.space as i64, point.key.as_slice())
    });
    if key.len() > MAX_TOKEN_INDEX_KEY_BYTES {
        return Err(corrupt("oversized collection edit seek address"));
    }
    let mut seek = db.prepare_cached(NEXT).map_err(database_error)?;
    seek.query_row(
        params![
            space,
            key,
            MAX_TOKEN_INDEX_KEY_BYTES,
            ORDINAL_BYTES,
            MAX_ACTIVE_CELL_BYTES
        ],
        |row| {
            let space: i64 = row.get(0)?;
            let deleted: bool = row.get(1)?;
            let key: Option<Vec<u8>> = row.get(2)?;
            let body: Option<Vec<u8>> = row.get(3)?;
            Ok(decode(space, deleted, key, body))
        },
    )
    .optional()
    .map_err(database_error)?
    .transpose()
}

fn decode(
    space: i64,
    deleted: bool,
    key: Option<Vec<u8>>,
    body: Option<Vec<u8>>,
) -> Result<Change, StoreError> {
    let space = match space {
        1 => Space::Heap,
        4 => Space::Allocation,
        _ => return Err(corrupt("invalid staged collection edit space")),
    };
    let key = PointKey {
        space,
        key: key.ok_or_else(|| corrupt("invalid staged collection edit address"))?,
    };
    if deleted {
        Ok(Change::Delete(key))
    } else {
        Ok(Change::Put(
            key,
            body.ok_or_else(|| corrupt("invalid staged collection edit body"))?,
        ))
    }
}

fn corrupt(reason: &'static str) -> StoreError {
    problem(StoreErrorKind::Corrupt, reason)
}

#[cfg(test)]
mod tests;
