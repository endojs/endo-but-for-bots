//! By-target projection reads from one pinned committed SQLite snapshot.

use std::rc::Rc;

use crate::{
    heap::finalization_cells::{
        cell_key, decode_cell_key, CellFrame, ACTIVE_CELL, MAX_ACTIVE_CELL_BYTES,
    },
    store::finalization_projection::{
        ActiveRegistration, FinalizationProjection, FinalizationTarget, VerifiedActiveRegistrations,
    },
};

use super::*;

const FIRST_ACTIVE: &str = "SELECT CASE WHEN length(key) = 17 THEN key END,
    CASE WHEN length(value) <= ?2 THEN value END
    FROM pigiron_finalization_cell
    WHERE space = ?1 AND key >= X'20' AND key < X'21' ORDER BY key LIMIT 1";
const NEXT_ACTIVE: &str = "SELECT CASE WHEN length(key) = 17 THEN key END,
    CASE WHEN length(value) <= ?2 THEN value END
    FROM pigiron_finalization_cell
    WHERE space = ?1 AND key > ?3 AND key < X'21' ORDER BY key LIMIT 1";

/// A host diagnostic source for one verified committed registration image.
/// Its read-only connection holds the WAL snapshot until this source is dropped.
pub struct SqliteFinalizationSource<'a> {
    store: &'a SqliteStore,
    connection: Connection,
    identity: Rc<()>,
}

impl SqliteStore {
    /// Verify the entire registration partition within the pinned view used by
    /// subsequent projection steps. The caller owns the database path and must
    /// preserve its lineage for this store. Verification is separate from the
    /// budgeted projection and does not authenticate staged changes or graph reachability.
    pub fn verify_finalization_projection_source(
        &self,
        head: &Head,
    ) -> Result<SqliteFinalizationSource<'_>, StoreError> {
        if head.format_version != FINALIZATION_CELLS_FORMAT
            || !matches!(self.layout, Layout::FinalizationCells)
        {
            return Err(incompatible_format());
        }
        let connection = connect(&self.path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        connection.execute_batch("BEGIN").map_err(database_error)?;
        if application(&connection)? != APPLICATION {
            return Err(problem(
                StoreErrorKind::Corrupt,
                "missing PigIron SQLite application ID",
            ));
        }
        check_format(&connection, false)?;
        check_schema(&connection, "pigiron_meta", META)?;
        if !matches!(
            Layout::check(&connection, false)?,
            Layout::FinalizationCells
        ) {
            return Err(incompatible_format());
        }
        let observed = self.read_head(&connection)?;
        if observed.as_ref() != Some(head) {
            return Err(problem(
                StoreErrorKind::Stale,
                "snapshot revision is no longer current",
            ));
        }
        let mode: String = connection
            .pragma_query_value(None, "journal_mode", |row| row.get(0))
            .map_err(database_error)?;
        if mode != "wal" {
            return Err(problem(
                StoreErrorKind::Storage,
                "SQLite finalization source requires WAL",
            ));
        }
        self.verify_finalization_image_in_view(&connection)?;
        Ok(SqliteFinalizationSource {
            store: self,
            connection,
            identity: Rc::new(()),
        })
    }

    pub(super) fn next_registration(
        &self,
        connection: &Connection,
        after: Option<ActiveRegistration>,
    ) -> Result<Option<(FinalizationTarget, ActiveRegistration)>, StoreError> {
        let key = after.map(|after| cell_key(after.owner, after.cell));
        let mut statement = connection
            .prepare_cached(if key.is_some() {
                NEXT_ACTIVE
            } else {
                FIRST_ACTIVE
            })
            .map_err(database_error)?;
        let read = |row: &rusqlite::Row<'_>| {
            Ok((
                row.get::<_, Option<Vec<u8>>>(0)?,
                row.get::<_, Option<Vec<u8>>>(1)?,
            ))
        };
        let result = match key {
            Some(key) => statement.query_row(
                params![Space::Heap as u8, MAX_ACTIVE_CELL_BYTES, key.key],
                read,
            ),
            None => statement.query_row(params![Space::Heap as u8, MAX_ACTIVE_CELL_BYTES], read),
        };
        self.note_statement(&statement);
        let hit = result.optional().map_err(database_error)?;
        self.note_read_access(
            u64::from(hit.is_some()),
            hit.as_ref().map_or(0, |(key, record)| {
                1 + key.as_ref().map_or(0, Vec::len) + record.as_ref().map_or(0, Vec::len)
            }),
        );
        match hit {
            None => Ok(None),
            Some((Some(key), Some(record))) => {
                let (owner, cell) = decode_cell_key(&key, ACTIVE_CELL)?;
                let frame = CellFrame::decode(&record)?;
                let target = FinalizationTarget::from_canonical(frame.target)?;
                Ok(Some((target, ActiveRegistration { owner, cell })))
            }
            Some(_) => Err(problem(
                StoreErrorKind::Corrupt,
                "invalid active registration key or record width",
            )),
        }
    }
}

impl VerifiedActiveRegistrations for SqliteFinalizationSource<'_> {
    fn allocate_projection(&self) -> Result<FinalizationProjection, StoreError> {
        FinalizationProjection::new_sqlite(self)
    }

    fn identity(&self) -> &Rc<()> {
        &self.identity
    }

    fn check_current(&self) -> Result<(), StoreError> {
        if self.connection.is_autocommit() {
            return Err(problem(
                StoreErrorKind::Stale,
                "finalization source lost its read transaction",
            ));
        }
        Ok(())
    }

    fn next_registration(
        &self,
        after: Option<ActiveRegistration>,
    ) -> Result<Option<(FinalizationTarget, ActiveRegistration)>, StoreError> {
        self.store.next_registration(&self.connection, after)
    }
}

#[cfg(test)]
use crate::store::finalization_projection::{
    FinalizationProjectionSource, ProjectionProgress, TargetProgress,
};
#[cfg(test)]
use crate::store::gc_queries::Budget;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
        vm::{create_finalization_cells_compartment, run_delivery, DeliveryProgress},
    };

    fn seed(store: &SqliteStore) -> Head {
        let mut group = store.begin(None).unwrap();
        create_finalization_cells_compartment(&mut group, 1, &[]).unwrap();
        let code = "
            const r = new FinalizationRegistry(() => {});
            const s = new FinalizationRegistry(() => {});
            r.register(FinalizationRegistry, 'held');
            s.register(FinalizationRegistry, 42);
            r.register(FinalizationRegistry, undefined, FinalizationRegistry);
            s.register(FinalizationRegistry.prototype, 'other target');
        ";
        let profile = ScriptProfile::FinalizationRegistry68;
        let artifact = compile_artifact_for_profile(code, profile).unwrap();
        install_for_profile(&mut group, 1, &artifact, profile).unwrap();
        assert!(matches!(
            run_delivery(&mut group, 1, code, 100_000).unwrap(),
            DeliveryProgress::Quiescent { .. }
        ));
        let published = group.commit(
            NextHead {
                revision: "seed".into(),
                format_version: FINALIZATION_CELLS_FORMAT.into(),
                consumer: Vec::new(),
            },
            &[],
        );
        assert!(
            matches!(published, Publication::Committed(_)),
            "{published:?}"
        );
        store.snapshot().unwrap().unwrap()
    }

    #[test]
    fn committed_projection_uses_the_verified_wal_snapshot() {
        let fixture = layout_tests::Fixture::new();
        let store = SqliteStore::open_finalization_cells(fixture.database()).unwrap();
        let head = seed(&store);
        let source = store.verify_finalization_projection_source(&head).unwrap();
        let mut projection = source.start_projection().unwrap();
        let build = FinalizationProjection::BUILD_ALLOWANCE;
        let seek = FinalizationProjection::SEEK_ALLOWANCE;
        let target = FinalizationTarget::from_canonical(b"\x07\x11FinalizationRegistry").unwrap();
        let other =
            FinalizationTarget::from_canonical(b"\x07\x11FinalizationRegistry.prototype").unwrap();
        assert!(matches!(
            source
                .seek(&projection, &target, None, seek)
                .outcome
                .unwrap(),
            TargetProgress::Incomplete
        ));
        let before = store.work();
        let step = source.advance(
            &mut projection,
            Budget {
                logical_bytes: build.logical_bytes - 1,
                ..build
            },
        );
        assert_eq!(step.outcome.unwrap(), ProjectionProgress::Deferred);
        assert_eq!(step.work, Budget::default());
        assert_eq!(store.work(), before);

        let second = store.verify_finalization_projection_source(&head).unwrap();
        assert_eq!(
            second
                .advance(&mut projection, build)
                .outcome
                .unwrap_err()
                .kind,
            StoreErrorKind::Stale
        );

        // Publish a second physical image with the same head bytes. Both
        // images are valid, but only the original one contains active cells.
        // A source that reopens its read transaction accidentally observes
        // the replacement here and would complete without reading any rows.
        store
            .reader
            .execute_batch(
                "BEGIN IMMEDIATE;
             DELETE FROM pigiron_finalization_cell WHERE key >= X'20';
             DELETE FROM pigiron_finalization_held;
             COMMIT;",
            )
            .unwrap();
        assert_eq!(store.snapshot().unwrap().unwrap(), head);
        let fresh = store.verify_finalization_projection_source(&head).unwrap();
        let mut empty = fresh.start_projection().unwrap();
        assert_eq!(
            fresh.advance(&mut empty, build).outcome.unwrap(),
            ProjectionProgress::Complete
        );

        let before = store.work();
        for _ in 0..4 {
            let step = source.advance(&mut projection, build);
            assert_eq!(step.work, build);
            assert_eq!(step.outcome.unwrap(), ProjectionProgress::More);
        }
        assert_eq!(
            source.advance(&mut projection, build).outcome.unwrap(),
            ProjectionProgress::Complete
        );
        let after = store.work();
        assert_eq!(after.read_records - before.read_records, 4);
        assert!(
            after.read_bytes - before.read_bytes <= 4 * (1 + 17 + MAX_ACTIVE_CELL_BYTES) as u64
        );
        assert_eq!(after.fullscan_steps, before.fullscan_steps);

        let mut cursor = None;
        for expected in [1, 3, 2] {
            let step = source.seek(&projection, &target, cursor.as_ref(), seek);
            assert_eq!(step.work, seek);
            let TargetProgress::Hit(row, continuation) = step.outcome.unwrap() else {
                panic!("expected registration");
            };
            assert_eq!(row.cell.get(), expected);
            cursor = Some(continuation);
        }
        assert!(matches!(
            source
                .seek(&projection, &target, cursor.as_ref(), seek)
                .outcome
                .unwrap(),
            TargetProgress::Exhausted
        ));
        assert_eq!(
            source
                .seek(&projection, &other, cursor.as_ref(), seek)
                .outcome
                .unwrap_err()
                .kind,
            StoreErrorKind::Stale
        );
        assert_eq!(
            fresh
                .seek(&empty, &target, cursor.as_ref(), seek)
                .outcome
                .unwrap_err()
                .kind,
            StoreErrorKind::Stale
        );
        assert_eq!(store.work(), after);

        source.connection.execute_batch("ROLLBACK").unwrap();
        let lost = source.seek(&projection, &target, cursor.as_ref(), seek);
        assert_eq!(lost.work, seek);
        assert_eq!(lost.outcome.unwrap_err().kind, StoreErrorKind::Stale);
    }
}
