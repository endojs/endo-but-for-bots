use std::collections::BTreeMap;

use rusqlite::{OpenFlags, TransactionBehavior};

use super::{create_history, supports_format, INSERT_HEAD};
use crate::sqlite::{
    configure_writer, connect, database_error, Connection, Head, Layout, OutboundRecord, PointKey,
    Space, SqliteStore, StoreError, StoreErrorKind,
};
use crate::store::{
    problem,
    transfer::{HistoryEntry, LogicalCheckpoint},
    ARRAY_CALLBACK_METHODS_FORMAT, ARRAY_PROTOTYPE_TO_STRING_CONSUMER_MESSAGE_DELIVERY_FORMAT,
    ARRAY_PROTOTYPE_TO_STRING_FORMAT, ARRAY_REDUCTION_CONSUMER_MESSAGE_DELIVERY_FORMAT,
    ARRAY_REDUCTION_FORMAT, BIGINT_COMPARISONS_CONSUMER_MESSAGE_DELIVERY_FORMAT,
    BIGINT_COMPARISONS_FORMAT, BIGINT_OBJECTS_CONSUMER_MESSAGE_DELIVERY_FORMAT,
    BIGINT_OBJECTS_FORMAT, BIGINT_OPERATORS_CONSUMER_MESSAGE_DELIVERY_FORMAT,
    BIGINT_OPERATORS_FORMAT, JSON_CONSUMER_MESSAGE_DELIVERY_FORMAT, JSON_FORMAT,
    LARGE_BYTE_VIEWS_CONSUMER_MESSAGE_DELIVERY_FORMAT, LARGE_BYTE_VIEWS_FORMAT,
    NAMED_ASYNC_FUNCTIONS_CONSUMER_MESSAGE_DELIVERY_FORMAT, NAMED_ASYNC_FUNCTIONS_FORMAT,
    OBJECT_DESCRIPTORS_CONSUMER_MESSAGE_DELIVERY_FORMAT, OBJECT_DESCRIPTORS_FORMAT,
    PROXY_CONSUMER_MESSAGE_DELIVERY_FORMAT, PROXY_FORMAT,
    REGEXP_PROPERTIES_CONSUMER_MESSAGE_DELIVERY_FORMAT, REGEXP_PROPERTIES_FORMAT,
    STRING_FROM_CODE_POINT_CONSUMER_MESSAGE_DELIVERY_FORMAT, STRING_FROM_CODE_POINT_FORMAT,
    TYPED_ARRAY_SET_CONSUMER_MESSAGE_DELIVERY_FORMAT, TYPED_ARRAY_SET_FORMAT,
};

fn corrupt(detail: &str) -> StoreError {
    problem(StoreErrorKind::Corrupt, detail)
}

fn read_points(
    connection: &Connection,
    layout: Layout,
) -> Result<BTreeMap<PointKey, Vec<u8>>, StoreError> {
    let sql = match layout {
        Layout::Shared => "SELECT space, key, value FROM pigiron_record",
        Layout::WeakCollections | Layout::FinalizationCells | Layout::FinalizationCleanup => {
            return Err(crate::store::incompatible_format())
        }
        Layout::Map | Layout::MapAndSet | Layout::PackedSet => {
            "SELECT space, key, value FROM pigiron_record
                UNION ALL SELECT space, key, value FROM pigiron_collection"
        }
    };
    let mut statement = connection.prepare(sql).map_err(database_error)?;
    let mut rows = statement.query([]).map_err(database_error)?;
    let mut points = BTreeMap::new();
    while let Some(row) = rows.next().map_err(database_error)? {
        let space = match row.get::<_, i64>(0).map_err(database_error)? {
            0 => Space::Root,
            1 => Space::Heap,
            2 => Space::Code,
            3 => Space::Execution,
            4 => Space::Allocation,
            _ => return Err(corrupt("invalid SQLite transfer point namespace")),
        };
        let key = row.get(1).map_err(database_error)?;
        let value = row.get(2).map_err(database_error)?;
        if points.insert(PointKey { space, key }, value).is_some() {
            return Err(corrupt("duplicate SQLite transfer point"));
        }
    }
    if matches!(layout, Layout::PackedSet) {
        crate::sqlite::mask_pack::expand(connection, &mut points)?;
    }
    Ok(points)
}

fn read_history(
    connection: &Connection,
    head: &Head,
) -> Result<BTreeMap<String, HistoryEntry>, StoreError> {
    let mut statement = connection
        .prepare("SELECT revision, frontier, consumer FROM pigiron_retained_head ORDER BY position")
        .map_err(database_error)?;
    let mut rows = statement.query([]).map_err(database_error)?;
    let mut history = BTreeMap::new();
    let mut parent = None;
    while let Some(row) = rows.next().map_err(database_error)? {
        if parent.as_ref() == Some(&head.revision) {
            return Err(corrupt(
                "SQLite retained history extends past the current head",
            ));
        }
        let retained = Head {
            revision: row.get(0).map_err(database_error)?,
            format_version: head.format_version.clone(),
            frontier: row.get(1).map_err(database_error)?,
            consumer: row.get(2).map_err(database_error)?,
        };
        if retained.revision == head.revision && &retained != head {
            return Err(corrupt(
                "SQLite retained history disagrees with the current head",
            ));
        }
        let revision = retained.revision.clone();
        history.insert(
            revision.clone(),
            HistoryEntry {
                head: retained,
                parent,
            },
        );
        parent = Some(revision);
    }
    if parent.as_ref() != Some(&head.revision) {
        history.insert(
            head.revision.clone(),
            HistoryEntry {
                head: head.clone(),
                parent,
            },
        );
    }
    Ok(history)
}

fn read_batches(
    connection: &Connection,
) -> Result<BTreeMap<String, Vec<OutboundRecord>>, StoreError> {
    let mut statement = connection
        .prepare(
            "SELECT revision, ordinal, tag, payload FROM pigiron_outbox ORDER BY revision, ordinal",
        )
        .map_err(database_error)?;
    let mut rows = statement.query([]).map_err(database_error)?;
    let mut batches = BTreeMap::<String, Vec<OutboundRecord>>::new();
    while let Some(row) = rows.next().map_err(database_error)? {
        let revision: String = row.get(0).map_err(database_error)?;
        let records = batches.entry(revision.clone()).or_default();
        let ordinal = row.get(1).map_err(database_error)?;
        if ordinal != records.len() as u64 {
            return Err(corrupt("noncontiguous SQLite transfer outbox batch"));
        }
        records.push(OutboundRecord {
            revision,
            ordinal,
            tag: row.get(2).map_err(database_error)?,
            payload: row.get(3).map_err(database_error)?,
        });
    }
    Ok(batches)
}

fn require_format(head: &Head) -> Result<(), StoreError> {
    if !supports_format(&head.format_version) {
        return Err(problem(
            StoreErrorKind::UnsupportedFormat,
            "SQLite transfer requires a consumer message delivery format or supported base format",
        ));
    }
    Ok(())
}

impl SqliteStore {
    /// Capture a coherent logical image for a trusted, quiescent handoff.
    /// The caller owns lineage enrollment, source freeze and dispatch authority.
    pub fn export_transfer(&self, enrolled_lineage: &str) -> Result<LogicalCheckpoint, StoreError> {
        if self.layout.has_weak_partitions() {
            return Err(crate::store::incompatible_format());
        }
        let image = self.read_transaction(|transaction| {
            let head = self.read_head(transaction)?.ok_or_else(|| {
                problem(
                    StoreErrorKind::Conflict,
                    "cannot transfer an unpublished store",
                )
            })?;
            require_format(&head)?;
            let history = read_history(transaction, &head)?;
            let batches = read_batches(transaction)?;
            let points = read_points(transaction, self.layout)?;
            Ok(LogicalCheckpoint {
                lineage: enrolled_lineage.into(),
                head,
                points,
                history,
                batches,
            })
        })?;
        image.validate_sqlite_image()?;
        Ok(image)
    }

    /// Install a validated image atomically into a fresh inactive store.
    /// On a commit error, check the head after the writer settles before retry
    /// or activation. The caller owns the authoritative handoff.
    pub fn import_transfer(
        &self,
        checkpoint: &LogicalCheckpoint,
        enrolled_lineage: &str,
    ) -> Result<(), StoreError> {
        if self.layout.has_weak_partitions() {
            return Err(crate::store::incompatible_format());
        }
        require_format(&checkpoint.head)?;
        let proxy_format = matches!(
            checkpoint.head.format_version.as_str(),
            PROXY_FORMAT | PROXY_CONSUMER_MESSAGE_DELIVERY_FORMAT
        );
        if proxy_format {
            if checkpoint.lineage != enrolled_lineage {
                return Err(problem(
                    StoreErrorKind::Conflict,
                    "transfer lineage is not authorized",
                ));
            }
            checkpoint.validate_sqlite_image()?;
        } else {
            checkpoint.validate_consumer_records(enrolled_lineage)?;
            crate::heap::reject_proxy_transfer_headers(&checkpoint.points)?;
        }
        let regexp_profile = crate::sqlite::regexp::profile(&checkpoint.head.format_version);
        if matches!(
            checkpoint.head.format_version.as_str(),
            ARRAY_CALLBACK_METHODS_FORMAT
                | LARGE_BYTE_VIEWS_FORMAT
                | LARGE_BYTE_VIEWS_CONSUMER_MESSAGE_DELIVERY_FORMAT
                | TYPED_ARRAY_SET_FORMAT
                | TYPED_ARRAY_SET_CONSUMER_MESSAGE_DELIVERY_FORMAT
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
                | NAMED_ASYNC_FUNCTIONS_CONSUMER_MESSAGE_DELIVERY_FORMAT
                | ARRAY_REDUCTION_CONSUMER_MESSAGE_DELIVERY_FORMAT
                | REGEXP_PROPERTIES_CONSUMER_MESSAGE_DELIVERY_FORMAT
                | STRING_FROM_CODE_POINT_CONSUMER_MESSAGE_DELIVERY_FORMAT
                | ARRAY_PROTOTYPE_TO_STRING_CONSUMER_MESSAGE_DELIVERY_FORMAT
                | BIGINT_OBJECTS_CONSUMER_MESSAGE_DELIVERY_FORMAT
                | BIGINT_COMPARISONS_CONSUMER_MESSAGE_DELIVERY_FORMAT
                | BIGINT_OPERATORS_CONSUMER_MESSAGE_DELIVERY_FORMAT
                | OBJECT_DESCRIPTORS_CONSUMER_MESSAGE_DELIVERY_FORMAT
                | JSON_CONSUMER_MESSAGE_DELIVERY_FORMAT
        ) {
            checkpoint.validate_generator_export()?;
        } else if let Some(profile) = regexp_profile.filter(|_| !proxy_format) {
            crate::heap::regexp::validate_points(&checkpoint.points, profile, |source, flags| {
                crate::regexp::validate_stored_pattern(profile, source, flags)
            })?;
        }
        let mut connection = connect(&self.path, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
        configure_writer(&connection, false)?;
        let transaction = connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(database_error)?;
        if self.read_head(&transaction)?.is_some()
            || self.layout.occupied(&transaction)?
            || transaction
                .query_row("SELECT EXISTS(SELECT 1 FROM pigiron_outbox)", [], |row| {
                    row.get::<_, bool>(0)
                })
                .map_err(database_error)?
        {
            return Err(problem(
                StoreErrorKind::Conflict,
                "transfer destination is not fresh",
            ));
        }
        create_history(&transaction)?;
        {
            let mut entries = Vec::with_capacity(checkpoint.history.len());
            let mut revision = Some(checkpoint.head.revision.as_str());
            while let Some(id) = revision {
                let entry = &checkpoint.history[id];
                entries.push(&entry.head);
                revision = entry.parent.as_deref();
            }
            let mut insert_head = transaction.prepare(INSERT_HEAD).map_err(database_error)?;
            for head in entries.into_iter().rev() {
                insert_head
                    .execute(rusqlite::params![
                        head.revision,
                        head.frontier,
                        head.consumer
                    ])
                    .map_err(database_error)?;
            }
            let mut cache = crate::sqlite::mask_pack::Cache::default();
            let mut changes = Vec::with_capacity(256);
            for (point, value) in &checkpoint.points {
                if matches!(self.layout, Layout::PackedSet)
                    && crate::sqlite::mask_pack::is_packable(point)
                {
                    changes.push(crate::sqlite::Change::Put(point.clone(), value.clone()));
                    if changes.len() == 256 {
                        crate::sqlite::SqliteGroup::stage_records(
                            self,
                            &transaction,
                            &changes,
                            &mut cache,
                        )?;
                        changes.clear();
                    }
                } else {
                    transaction
                        .prepare_cached(self.layout.table(point).put())
                        .map_err(database_error)?
                        .execute(rusqlite::params![point.space as u8, point.key, value])
                        .map_err(database_error)?;
                }
            }
            crate::sqlite::SqliteGroup::stage_records(self, &transaction, &changes, &mut cache)?;
            let mut insert_batch = transaction
                .prepare("INSERT INTO pigiron_outbox VALUES (?1, ?2, ?3, ?4)")
                .map_err(database_error)?;
            for records in checkpoint.batches.values() {
                for record in records {
                    insert_batch
                        .execute(rusqlite::params![
                            record.revision,
                            record.ordinal,
                            record.tag,
                            record.payload,
                        ])
                        .map_err(database_error)?;
                }
            }
        }
        let head = &checkpoint.head;
        if regexp_profile.is_some() {
            // The logical image was fully validated before any writes above.
            crate::sqlite::regexp::install(&transaction)?;
        }
        let rows = transaction
            .execute(
                "UPDATE pigiron_meta SET revision = ?1, frontier = ?2, consumer = ?3, version = ?4 WHERE id = 1",
                rusqlite::params![head.revision, head.frontier, head.consumer, head.format_version],
            )
            .map_err(database_error)?;
        if rows != 1 {
            return Err(corrupt("import did not update the SQLite head"));
        }
        if regexp_profile.is_some() {
            self.seal_regexp_proof(&transaction, &head.format_version, &head.revision)?;
        }
        transaction.commit().map_err(database_error)
    }
}

#[cfg(test)]
mod tests;
