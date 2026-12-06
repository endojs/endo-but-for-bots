//! Transactional validation of native RegExp points.

use rusqlite::{params, Connection, Statement};

use crate::{
    compiler::ScriptProfile,
    heap::{object_key, regexp, ObjectId},
    program_wire::execution_profile_for_format,
};

use super::inventory::Meter;
use super::{database_error, problem, Head, SqliteStore, StoreError, StoreErrorKind};

// UTF-16BE spelling of lastIndex and its own-key index suffix.
const LAST_INDEX_KEY: &str = "X'006c0061007300740049006e006400650078'";
const LAST_INDEX_SLOT: &str = "X'02006c0061007300740049006e006400650078'";

const JOURNAL: &str = "CREATE TABLE pigiron_regexp_dirty (
    kind INTEGER NOT NULL CHECK (kind BETWEEN 0 AND 4),
    owner BLOB NOT NULL CHECK (length(owner) = CASE WHEN kind IN (1, 2) THEN 8 ELSE 0 END),
    prior BLOB,
    PRIMARY KEY (kind, owner)
) STRICT, WITHOUT ROWID";

pub(super) fn profile(format: &str) -> Option<ScriptProfile> {
    execution_profile_for_format(format).filter(|profile| profile.has_regexp())
}

fn corrupt(message: &str) -> StoreError {
    problem(StoreErrorKind::Corrupt, message)
}

// Journal kinds: 0 invalid reserved address, 1 brand or companions, 2 lastIndex
// descriptor or index, 3 allocation frontier. Keep only the first previous
// frontier within the transaction, including through repeated upserts.
fn journal_row(row: &str, replacing: bool) -> String {
    let old_brand = if replacing {
        format!(
            "OR EXISTS (SELECT 1 FROM pigiron_record
            WHERE space = 1 AND key = {row}.key AND substr(value, 1, 1) = X'21')"
        )
    } else {
        String::new()
    };
    format!(
        "INSERT INTO pigiron_regexp_dirty
         SELECT kind,
             CASE kind WHEN 1 THEN substr({row}.key, start, 8)
                       WHEN 2 THEN substr({row}.key, 2, 8) ELSE X'' END,
             CASE WHEN kind = 3 THEN (SELECT substr(value, 1, 9) FROM pigiron_record
                                    WHERE space = 4 AND key = X'6f626a656374') END
         FROM (
             SELECT
                 CASE
                     WHEN {row}.space = 4 AND {row}.key = X'6f626a656374' THEN 3
                     WHEN start IS NOT NULL THEN
                         CASE WHEN {row}.space = 1 AND length({row}.key) = start + 7 THEN 1 ELSE 0 END
                     WHEN {row}.space = 1 AND (
                         (substr({row}.key, 1, 1) = X'0a' AND length({row}.key) = 9)
                         OR (substr({row}.key, 1, 1) IN (X'02', X'16') AND substr({row}.key, 10) = {LAST_INDEX_KEY})
                         OR (substr({row}.key, 1, 1) = X'0c' AND substr({row}.key, 10) = {LAST_INDEX_SLOT})
                         OR (substr({row}.key, 1, 1) = X'0b' AND (
                             substr({row}.key, 10) = X'0000000000000000'
                             OR (length({row}.value) = 27 AND substr({row}.value, 9) = {LAST_INDEX_SLOT})
                         ))
                     ) AND EXISTS (
                         SELECT 1 FROM pigiron_record WHERE space = 1
                         AND key = CAST(X'01' || substr({row}.key, 2, 8) AS BLOB)
                         AND substr(value, 1, 1) = X'21'
                     ) THEN CASE
                         WHEN substr({row}.key, 1, 1) = X'0b'
                         AND substr({row}.key, 10) <> X'0000000000000000' THEN 0 ELSE 2 END
                 END AS kind, start
             FROM (
                 SELECT CASE
                     WHEN substr({row}.key, 1, 14) = CAST('script-regexp/' AS BLOB) THEN 15
                     WHEN substr({row}.key, 1, 21) = CAST('script-regexp-source/' AS BLOB) THEN 22
                     WHEN {row}.space = 1 AND substr({row}.key, 1, 1) = X'01'
                         AND (substr({row}.value, 1, 1) = X'21' {old_brand}) THEN 2
                 END AS start
             )
         ) WHERE kind IS NOT NULL
         ON CONFLICT (kind, owner) DO NOTHING;"
    )
}

// Skip the journal subprogram for ordinary object writes. These are necessary
// address conditions only. The journal still authenticates the namespace,
// exact key and owner for every candidate.
fn journal_candidate(row: &str) -> String {
    format!(
        "CASE substr({row}.key, 1, 1)
             WHEN X'73' THEN substr({row}.key, 1, 13) = CAST('script-regexp' AS BLOB)
             WHEN X'6f' THEN {row}.space = 4
             WHEN X'01' THEN 1
             WHEN X'02' THEN substr({row}.key, 10) = {LAST_INDEX_KEY}
             WHEN X'16' THEN substr({row}.key, 10) = {LAST_INDEX_KEY}
             WHEN X'0a' THEN 1
             WHEN X'0b' THEN substr({row}.key, 10) = X'0000000000000000'
                 OR (length({row}.value) = 27 AND substr({row}.value, 9) = {LAST_INDEX_SLOT})
             WHEN X'0c' THEN substr({row}.key, 10) = {LAST_INDEX_SLOT}
             ELSE 0
         END"
    )
}

fn triggers() -> [(&'static str, String); 3] {
    let old = journal_row("old", false);
    let new = journal_row("new", true);
    let old_candidate = journal_candidate("old");
    let new_candidate = journal_candidate("new");
    [
        (
            "pigiron_regexp_insert",
            format!(
                "CREATE TRIGGER pigiron_regexp_insert BEFORE INSERT ON pigiron_record
                WHEN {new_candidate} BEGIN {new} END"
            ),
        ),
        (
            "pigiron_regexp_update",
            format!(
                "CREATE TRIGGER pigiron_regexp_update BEFORE UPDATE ON pigiron_record
                WHEN ({old_candidate}) OR ({new_candidate}) BEGIN {old} {new} END"
            ),
        ),
        (
            "pigiron_regexp_delete",
            format!(
                "CREATE TRIGGER pigiron_regexp_delete BEFORE DELETE ON pigiron_record
                WHEN {old_candidate} BEGIN {old} END"
            ),
        ),
    ]
}

pub(super) fn install(connection: &Connection) -> Result<(), StoreError> {
    connection.execute_batch(JOURNAL).map_err(database_error)?;
    for (_, trigger) in triggers() {
        connection.execute_batch(&trigger).map_err(database_error)?;
    }
    Ok(())
}

impl SqliteStore {
    pub(super) fn check_regexp_proof(
        &self,
        connection: &Connection,
        head: Option<&Head>,
    ) -> Result<(), StoreError> {
        let admitted = self.regexp_proof(connection, head, None)?;
        debug_assert!(admitted, "unmetered native proof always runs");
        Ok(())
    }

    pub(super) fn check_regexp_proof_bounded(
        &self,
        connection: &Connection,
        head: &Head,
        meter: &mut Meter,
    ) -> Result<bool, StoreError> {
        self.regexp_proof(connection, Some(head), Some(meter))
    }

    fn regexp_proof(
        &self,
        connection: &Connection,
        head: Option<&Head>,
        meter: Option<&mut Meter>,
    ) -> Result<bool, StoreError> {
        let mut reader = ProofReader {
            store: self,
            connection,
            meter,
        };
        let Some(head) = head.filter(|head| profile(&head.format_version).is_some()) else {
            // An earlier profile must never reuse a previously validated head
            // after its format field has been relabeled.
            let name = "pigiron_regexp_dirty";
            let Some(has_proof) = reader.query(
                true,
                1,
                1 + 2 * name.len() as u64,
                "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE name = ?1 COLLATE NOCASE)",
                |statement| statement.query_row([name], |row| row.get::<_, bool>(0)),
            )?
            else {
                return Ok(false);
            };
            if has_proof {
                return Err(corrupt("unexpected RegExp validation journal"));
            }
            return Ok(true);
        };
        if !reader.check_schema("pigiron_regexp_dirty", "table", JOURNAL)? {
            return Ok(false);
        }
        for (name, trigger) in triggers() {
            if !reader.check_schema(name, "trigger", &trigger)? {
                return Ok(false);
            }
        }

        // One exact seal lookup and one bounded dirty-range existence probe.
        // The storage encoding can use two bytes per text byte.
        let seal_bytes = 2 * (head.format_version.len() + 1 + head.revision.len()) as u64;
        let Some(valid) = reader.query(
            false,
            2,
            4 + seal_bytes,
            "SELECT EXISTS (SELECT 1 FROM pigiron_regexp_dirty
                WHERE kind = 4 AND owner = X'' AND CASE
                    WHEN octet_length(prior) = octet_length(CAST(?1 || X'00' || ?2 AS BLOB))
                    THEN prior = CAST(?1 || X'00' || ?2 AS BLOB) END)
             AND NOT EXISTS (SELECT 1 FROM pigiron_regexp_dirty WHERE kind BETWEEN 0 AND 3)",
            |statement| {
                statement.query_row([&head.format_version, &head.revision], |row| {
                    row.get::<_, bool>(0)
                })
            },
        )?
        else {
            return Ok(false);
        };
        if !valid {
            return Err(corrupt("missing or invalid RegExp checkpoint proof"));
        }
        Ok(true)
    }

    pub(super) fn validate_regexp_publication(
        &self,
        connection: &Connection,
        profile: ScriptProfile,
    ) -> Result<(), StoreError> {
        let mut read = |key: &_, max| self.read_plain_bounded_record(connection, key, max);
        let mut frontier = None;
        let mut statement = connection
            .prepare_cached(
                "SELECT kind, owner, prior FROM pigiron_regexp_dirty AS entry
                 WHERE kind BETWEEN 0 AND 3 AND (kind <> 2 OR NOT EXISTS (
                     SELECT 1 FROM pigiron_regexp_dirty
                     WHERE kind = 1 AND owner = entry.owner
                 )) ORDER BY kind, owner",
            )
            .map_err(database_error)?;
        let validation = (|| {
            let mut rows = statement.query([]).map_err(database_error)?;
            while let Some(row) = rows.next().map_err(database_error)? {
                let kind: u8 = row.get(0).map_err(database_error)?;
                let owner: Vec<u8> = row.get(1).map_err(database_error)?;
                let prior: Option<Vec<u8>> = row.get(2).map_err(database_error)?;
                match kind {
                    0 => return Err(corrupt("invalid RegExp point address")),
                    kind @ (1 | 2) => {
                        let id = ObjectId::read(&owner)?;
                        let brand = read(&object_key(id, 1), 1)?;
                        if brand.is_none() && kind == 1 {
                            regexp::validate_removed_instance(id, &mut read)?;
                            continue;
                        }
                        if brand.as_deref() != Some(&[regexp::OBJECT_TAG]) {
                            return Err(corrupt("invalid RegExp point owner"));
                        }
                        let bound = match frontier {
                            Some(bound) => bound,
                            None => {
                                let bound = regexp::allocation_frontier(&mut read)?;
                                frontier = Some(bound);
                                bound
                            }
                        };
                        if id > bound {
                            return Err(corrupt("RegExp owner exceeds the allocation frontier"));
                        }
                        if kind == 1 {
                            regexp::validate_instance(
                                id,
                                profile,
                                &mut read,
                                &mut |source, flags| {
                                    crate::regexp::validate_stored_pattern(profile, source, flags)
                                },
                            )?;
                        } else {
                            regexp::validate_last_index(id, profile, &mut read)?;
                        }
                    }
                    3 => {
                        let current = match frontier {
                            Some(frontier) => frontier,
                            None => regexp::allocation_frontier(&mut read)?,
                        };
                        if let Some(prior) = prior {
                            if current < regexp::decode_frontier(&prior)? {
                                return Err(corrupt("RegExp allocation frontier moved backwards"));
                            }
                        }
                    }
                    _ => return Err(corrupt("invalid RegExp validation journal")),
                }
            }
            Ok(())
        })();
        self.note_statement(&statement);
        validation?;
        let mut clear = connection
            .prepare_cached("DELETE FROM pigiron_regexp_dirty WHERE kind BETWEEN 0 AND 3")
            .map_err(database_error)?;
        let result = clear.execute([]).map_err(database_error);
        self.note_statement(&clear);
        result?;
        Ok(())
    }

    pub(super) fn seal_regexp_proof(
        &self,
        connection: &Connection,
        format: &str,
        revision: &str,
    ) -> Result<(), StoreError> {
        let mut statement = connection
            .prepare_cached(
                "INSERT INTO pigiron_regexp_dirty VALUES (4, X'', CAST(?1 || X'00' || ?2 AS BLOB))
                 ON CONFLICT (kind, owner) DO UPDATE SET prior = excluded.prior",
            )
            .map_err(database_error)?;
        let result = statement
            .execute([format, revision])
            .map_err(database_error);
        self.note_statement(&statement);
        self.note_write(result?, (format.len() + revision.len() + 2) as u64);
        Ok(())
    }
}

struct ProofReader<'a> {
    store: &'a SqliteStore,
    connection: &'a Connection,
    meter: Option<&'a mut Meter>,
}

impl ProofReader<'_> {
    fn query<T>(
        &mut self,
        is_schema: bool,
        operations: u64,
        bytes: u64,
        sql: &str,
        query: impl FnOnce(&mut Statement<'_>) -> rusqlite::Result<T>,
    ) -> Result<Option<T>, StoreError> {
        if let Some(meter) = &mut self.meter {
            if !meter.reserve_probes(operations, bytes) {
                return Ok(None);
            }
            return if is_schema {
                meter.query_schema(self.connection, sql, query)
            } else {
                meter.query(self.connection, sql, query)
            }
            .map(Some);
        }

        let mut statement = self
            .connection
            .prepare_cached(sql)
            .map_err(database_error)?;
        let result = query(&mut statement);
        if is_schema {
            self.store.note_regexp_schema_statement(&statement);
        } else {
            self.store.note_statement(&statement);
        }
        result.map(Some).map_err(database_error)
    }

    fn check_schema(&mut self, name: &str, kind: &str, expected: &str) -> Result<bool, StoreError> {
        // Probe name and kind and compare at most the known DDL byte length.
        let bytes = 1 + 2 * (name.len() + kind.len() + expected.len()) as u64;
        let Some(matches) = self.query(
            true,
            1,
            bytes,
            "SELECT EXISTS (SELECT 1 FROM sqlite_schema WHERE type = ?1 AND name = ?2
                AND CASE WHEN octet_length(sql) = octet_length(?3) THEN sql = ?3 END)",
            |statement| {
                statement.query_row(params![kind, name, expected], |row| row.get::<_, bool>(0))
            },
        )?
        else {
            return Ok(false);
        };
        if !matches {
            return Err(corrupt("missing or inconsistent RegExp validation schema"));
        }
        Ok(true)
    }
}

#[cfg(test)]
mod tests;
