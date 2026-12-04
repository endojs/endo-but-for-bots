//! FINREACH-BUILD-1: disposable indexed locators for one live writer view.
//!
//! The owning directory authenticates and borrows the source, checks that
//! ingestion reached exhaustion before lookup, and meters each attempt.

use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};

use super::{Locator, Lookup};
use crate::{
    sqlite::database_error,
    store::{problem, PointKey, Space, StoreError, StoreErrorKind},
};

const SCHEMA: &str = "
CREATE TABLE cursor (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    space INTEGER CHECK (space BETWEEN 0 AND 4),
    key BLOB,
    closed INTEGER NOT NULL CHECK (closed IN (0, 1)),
    CHECK ((space IS NULL) = (key IS NULL))
) STRICT;
INSERT INTO cursor (id, closed) VALUES (1, 0);
CREATE TABLE point (
    space INTEGER NOT NULL CHECK (space BETWEEN 0 AND 4),
    key BLOB NOT NULL,
    before_space INTEGER CHECK (before_space BETWEEN 0 AND 4),
    before_key BLOB,
    width BLOB NOT NULL CHECK (octet_length(width) = 8),
    PRIMARY KEY (space, key),
    CHECK ((before_space IS NULL) = (before_key IS NULL))
) STRICT, WITHOUT ROWID;
";

const INSTALL_CURSOR: &str = "
UPDATE cursor SET space = ?1, key = ?2, closed = ?3
WHERE id = 1 AND closed = 0 AND space IS ?4 AND key IS ?5
";

const INSERT_POINT: &str = "
INSERT INTO point (space, key, before_space, before_key, width)
VALUES (?1, ?2, ?3, ?4, ?5)
";

// SQLite can obtain the byte width of a stored column without fetching its
// overflow pages. The CASE prevents an oversized predecessor from crossing
// into Rust while still permitting a deferred result for the exact address.
const LOOKUP: &str = "
SELECT before_space, octet_length(before_key),
    CASE WHEN octet_length(before_key) <= ?3 THEN before_key END,
    CASE WHEN octet_length(width) = 8 THEN width END
FROM point WHERE space = ?1 AND key = ?2
";

pub(super) struct Scratch {
    connection: Connection,
    uncertain: bool,
}

impl Scratch {
    pub(super) fn new() -> Result<Self, StoreError> {
        // An empty filename gives SQLite a private database with temporary
        // backing. Closing the connection disposes of it.
        let mut connection = Connection::open("").map_err(database_error)?;
        let transaction = connection.transaction().map_err(database_error)?;
        transaction.execute_batch(SCHEMA).map_err(database_error)?;
        transaction.commit().map_err(database_error)?;
        Ok(Self {
            connection,
            uncertain: false,
        })
    }

    pub(super) fn available(&self) -> Result<(), StoreError> {
        if self.uncertain || !self.connection.is_autocommit() {
            return Err(problem(
                StoreErrorKind::Storage,
                "SQLite point directory has an unsettled scratch transaction",
            ));
        }
        Ok(())
    }

    pub(super) fn install(
        &mut self,
        after: Option<&PointKey>,
        row: Option<(&PointKey, u64)>,
    ) -> Result<(), StoreError> {
        self.available()?;
        if row.is_some_and(|(key, _)| after.is_some_and(|previous| key <= previous)) {
            return Err(problem(
                StoreErrorKind::Corrupt,
                "point directory cursor did not advance",
            ));
        }
        let tx = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(database_error)?;
        let (prior_space, prior_key) = fields(after);
        let (next_space, next_key) = fields(row.map(|(key, _)| key).or(after));
        let result = tx
            .execute(
                INSTALL_CURSOR,
                params![next_space, next_key, row.is_none(), prior_space, prior_key],
            )
            .map_err(database_error)
            .and_then(|changed| {
                if changed != 1 {
                    return Err(problem(
                        StoreErrorKind::Stale,
                        "SQLite point directory cursor mismatch",
                    ));
                }
                if let Some((key, value_bytes)) = row {
                    tx.execute(
                        INSERT_POINT,
                        params![
                            key.space as u8,
                            &key.key,
                            prior_space,
                            prior_key,
                            value_bytes.to_be_bytes()
                        ],
                    )
                    .map_err(database_error)?;
                }
                Ok(())
            });

        let settled = if result.is_ok() {
            tx.commit()
        } else {
            tx.rollback()
        };
        if let Err(error) = settled {
            // No later call can claim that an unconfirmed point exists or
            // that exhaustion held. Rebuild against the still-live source.
            self.uncertain = true;
            return Err(database_error(error));
        }
        result
    }

    pub(super) fn get(
        &self,
        key: &PointKey,
        max_predecessor_bytes: u64,
    ) -> Result<Lookup, StoreError> {
        self.available()?;
        let sql_limit = i64::try_from(max_predecessor_bytes).unwrap_or(i64::MAX);
        let row = self
            .connection
            .query_row(
                LOOKUP,
                params![key.space as u8, &key.key, sql_limit],
                |row| {
                    Ok((
                        row.get::<_, Option<u8>>(0)?,
                        row.get::<_, Option<u64>>(1)?,
                        row.get::<_, Option<Vec<u8>>>(2)?,
                        row.get::<_, [u8; 8]>(3)?,
                    ))
                },
            )
            .optional()
            .map_err(database_error)?;
        let Some((before_space, bytes, predecessor, width)) = row else {
            return Ok(Lookup::Absent);
        };
        let after = match (before_space, bytes, predecessor) {
            (None, None, None) => None,
            (Some(space), Some(bytes), predecessor) => {
                let space = decode_space(space)?;
                if bytes > max_predecessor_bytes {
                    return Ok(Lookup::Deferred);
                }
                let key = predecessor
                    .filter(|key| u64::try_from(key.len()).ok() == Some(bytes))
                    .ok_or_else(invalid_predecessor)?;
                Some(PointKey { space, key })
            }
            _ => return Err(invalid_predecessor()),
        };
        if after.as_ref().is_some_and(|prior| prior >= key) {
            return Err(invalid_predecessor());
        }
        Ok(Lookup::Found(Locator {
            after,
            value_bytes: u64::from_be_bytes(width),
        }))
    }
}

fn fields(point: Option<&PointKey>) -> (Option<u8>, Option<&[u8]>) {
    (
        point.map(|point| point.space as u8),
        point.map(|point| point.key.as_slice()),
    )
}

fn decode_space(value: u8) -> Result<Space, StoreError> {
    match value {
        0 => Ok(Space::Root),
        1 => Ok(Space::Heap),
        2 => Ok(Space::Code),
        3 => Ok(Space::Execution),
        4 => Ok(Space::Allocation),
        _ => Err(invalid_predecessor()),
    }
}

fn invalid_predecessor() -> StoreError {
    problem(
        StoreErrorKind::Corrupt,
        "invalid SQLite point directory predecessor",
    )
}

#[cfg(test)]
mod tests;
