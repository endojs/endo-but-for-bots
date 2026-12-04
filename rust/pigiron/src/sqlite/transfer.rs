//! Retained publishing heads and explicit logical interchange.

use super::{check_schema, database_error, Connection, NextHead, SqliteStore, StoreError};
use crate::store::{
    consumer_format, problem, StoreErrorKind, ARRAY_CALLBACK_METHODS_FORMAT,
    ARRAY_PROTOTYPE_TO_STRING_FORMAT, ARRAY_REDUCTION_FORMAT, BIGINT_COMPARISONS_FORMAT,
    BIGINT_OBJECTS_FORMAT, BIGINT_OPERATORS_FORMAT, JSON_FORMAT, LARGE_BYTE_VIEWS_FORMAT,
    NAMED_ASYNC_FUNCTIONS_FORMAT, OBJECT_DESCRIPTORS_FORMAT, PROXY_FORMAT, REGEXP_PROPERTIES_FORMAT,
    STRING_FROM_CODE_POINT_FORMAT, TYPED_ARRAY_SET_FORMAT,
};
use rusqlite::params;

// Position increases relative to the heads still retained.
// Retired rowids need not be reserved because they never leave this adapter.
const HISTORY: &str = "CREATE TABLE pigiron_retained_head (
    position INTEGER PRIMARY KEY CHECK (position > 0),
    revision TEXT NOT NULL UNIQUE CHECK (revision <> ''),
    frontier TEXT NOT NULL,
    consumer BLOB NOT NULL
) STRICT";

pub(super) fn supports_format(format: &str) -> bool {
    matches!(
        format,
        ARRAY_CALLBACK_METHODS_FORMAT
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
    ) || consumer_format(format).is_some()
}

pub(super) fn create_history(connection: &Connection) -> Result<(), StoreError> {
    connection.execute_batch(HISTORY).map_err(database_error)
}

pub(super) fn check_history_schema(connection: &Connection) -> Result<(), StoreError> {
    check_schema(connection, "pigiron_retained_head", HISTORY)
}

pub(super) fn check_unused_revision(
    store: &SqliteStore,
    connection: &Connection,
    revision: &str,
) -> Result<(), StoreError> {
    let mut statement = connection
        .prepare_cached("SELECT EXISTS(SELECT 1 FROM pigiron_retained_head WHERE revision = ?1)")
        .map_err(database_error)?;
    let used = statement.query_row([revision], |row| row.get::<_, bool>(0));
    store.note_statement(&statement);
    let used = used.map_err(database_error)?;
    if used {
        return Err(problem(
            StoreErrorKind::Conflict,
            "publication revision is already retained",
        ));
    }
    Ok(())
}

pub(super) fn retire_history(
    store: &SqliteStore,
    connection: &Connection,
    revision: &str,
) -> Result<(), StoreError> {
    let mut statement = connection
        .prepare_cached("DELETE FROM pigiron_retained_head WHERE revision = ?1")
        .map_err(database_error)?;
    let result = statement.execute([revision]);
    store.note_statement(&statement);
    store.note_write(result.map_err(database_error)?, revision.len() as u64);
    Ok(())
}

// The rowid index answers MAX with one lookup. Compute position explicitly so
// an integer overflow fails instead of letting SQLite select a random rowid.
const INSERT_HEAD: &str =
    "INSERT INTO pigiron_retained_head (position, revision, frontier, consumer)
    VALUES ((SELECT COALESCE(MAX(position), 0) + 1 FROM pigiron_retained_head), ?1, ?2, ?3)";

pub(super) fn remember_batch(
    store: &SqliteStore,
    connection: &Connection,
    next: &NextHead,
    frontier: &str,
) -> Result<(), StoreError> {
    let mut statement = connection
        .prepare_cached(INSERT_HEAD)
        .map_err(database_error)?;
    let result = statement.execute(params![next.revision, frontier, next.consumer]);
    store.note_statement(&statement);
    store.note_write(
        result.map_err(database_error)?,
        (next.revision.len() + frontier.len() + next.consumer.len()) as u64,
    );
    Ok(())
}

#[cfg(feature = "checkpoint-transfer")]
mod interchange;
