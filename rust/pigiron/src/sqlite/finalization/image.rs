//! Explicit host verification of one committed registration image.

use crate::heap::{
    finalization_cells::{
        allocation_key, MAX_ACTIVE_CELL_BYTES, MAX_OWNER_STATE_BYTES, MAX_TOKEN_INDEX_KEY_BYTES,
    },
    promise::MAX_VALUE_BYTES,
    weak_publication::ImageProof,
};

use super::*;

impl SqliteStore {
    /// Verify the entire registration partition of the selected committed image.
    /// This host diagnostic reads held Values and uses exact companion and
    /// issuer probes within one read transaction. It never opens a writer.
    pub fn verify_finalization_registration_image(&self, head: &Head) -> Result<(), StoreError> {
        if head.format_version != FINALIZATION_CELLS_FORMAT
            || !matches!(self.layout, Layout::FinalizationCells)
        {
            return Err(incompatible_format());
        }
        self.in_snapshot(head, |connection| {
            self.verify_finalization_image_in_view(connection)
        })
    }

    pub(super) fn verify_finalization_image_in_view(
        &self,
        connection: &Connection,
    ) -> Result<(), StoreError> {
        let mut proof = ImageProof::default();
        let allocation = allocation_key();
        if let Some(record) =
            self.read_plain_bounded_record(connection, &allocation, size_of::<u64>())?
        {
            proof.add(allocation, &record)?;
        }
        for (query, key_bound, value_bound) in [
            (
                "SELECT CASE WHEN length(key) <= ?1 THEN key END,
                        CASE WHEN length(value) <= ?2 THEN value END
                 FROM pigiron_record WHERE space = ?3 AND key >= X'01' AND key < X'02'
                     AND substr(value, 1, 1) = X'27' ORDER BY key",
                9,
                1,
            ),
            (
                "SELECT CASE WHEN length(key) <= ?1 THEN key END,
                        CASE WHEN length(value) <= ?2 THEN value END
                 FROM pigiron_finalization_cell WHERE space = ?3 ORDER BY key",
                MAX_TOKEN_INDEX_KEY_BYTES,
                MAX_ACTIVE_CELL_BYTES.max(MAX_OWNER_STATE_BYTES),
            ),
            (
                "SELECT CASE WHEN length(key) <= ?1 THEN key END,
                        CASE WHEN length(value) <= ?2 THEN value END
                 FROM pigiron_finalization_held WHERE space = ?3 ORDER BY key",
                17,
                MAX_VALUE_BYTES,
            ),
        ] {
            let mut statement = connection.prepare(query).map_err(database_error)?;
            let result = (|| {
                let mut rows = statement
                    .query(params![key_bound, value_bound, Space::Heap as u8])
                    .map_err(database_error)?;
                while let Some(row) = rows.next().map_err(database_error)? {
                    let key: Option<Vec<u8>> = row.get(0).map_err(database_error)?;
                    let record: Option<Vec<u8>> = row.get(1).map_err(database_error)?;
                    self.note_read_access(
                        1,
                        1 + key.as_ref().map_or(0, Vec::len) + record.as_ref().map_or(0, Vec::len),
                    );
                    let (Some(key), Some(record)) = (key, record) else {
                        return Err(problem(
                            StoreErrorKind::Corrupt,
                            "finalization image point exceeds its bound",
                        ));
                    };
                    proof.add(
                        PointKey {
                            space: Space::Heap,
                            key,
                        },
                        &record,
                    )?;
                }
                Ok(())
            })();
            self.note_statement(&statement);
            result?;
        }
        proof.verify(
            |key, bound| self.read_plain_bounded_record(connection, key, bound),
            |key| self.read_point_length(connection, key),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
        vm::{create_finalization_cells_compartment, run_delivery, DeliveryProgress},
    };

    #[test]
    fn verification_uses_committed_head_and_reports_missing_held_companion() {
        let fixture = crate::sqlite::layout_tests::Fixture::new();
        let path = fixture.database();
        let store = SqliteStore::open_finalization_cells(&path).unwrap();
        let mut group = store.begin(None).unwrap();
        create_finalization_cells_compartment(&mut group, 1, &[]).unwrap();
        let source = "
            const owner = new FinalizationRegistry(() => {});
            owner.register({}, 42, FinalizationRegistry);
        ";
        let profile = ScriptProfile::FinalizationRegistry68;
        let artifact = compile_artifact_for_profile(source, profile).unwrap();
        install_for_profile(&mut group, 1, &artifact, profile).unwrap();
        assert!(matches!(
            run_delivery(&mut group, 1, source, 100_000).unwrap(),
            DeliveryProgress::Quiescent { .. }
        ));
        let committed = group.commit(
            NextHead {
                revision: "seed".into(),
                format_version: FINALIZATION_CELLS_FORMAT.into(),
                consumer: Vec::new(),
            },
            &[],
        );
        assert!(
            matches!(committed, Publication::Committed(_)),
            "{committed:?}"
        );
        let head = store.snapshot().unwrap().unwrap();
        store.verify_finalization_registration_image(&head).unwrap();
        store
            .reader
            .execute("DELETE FROM pigiron_finalization_held", [])
            .unwrap();
        let error = store
            .verify_finalization_registration_image(&head)
            .unwrap_err();
        assert_eq!(error.kind, StoreErrorKind::Corrupt);

        #[cfg(feature = "gc-queries")]
        assert_eq!(
            store
                .verify_finalization_projection_source(&head)
                .err()
                .expect("a corrupt partition cannot establish a projection source")
                .kind,
            StoreErrorKind::Corrupt
        );
        assert!(
            error
                .diagnostic
                .contains("missing or mismatched finalization held"),
            "{error}"
        );
    }
}
