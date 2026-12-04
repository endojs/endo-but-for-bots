//! Verified by-target projection reads from the current committed memory image.

use std::{
    cell::Ref,
    ops::Bound::{Excluded, Included},
    rc::Rc,
};

use crate::heap::finalization_cells::{
    cell_key, decode_cell_key, CellFrame, ACTIVE_CELL, MAX_ACTIVE_CELL_BYTES,
};

use super::{Image, MemoryStore};
use crate::store::{
    finalization_projection::{
        ActiveRegistration, FinalizationProjection, FinalizationTarget, ProjectionProgress,
        ProjectionStep, TargetCursor, TargetProgress, VerifiedActiveRegistrations,
    },
    gc_queries::Budget,
    problem, Head, PointKey, Space, StoreError, StoreErrorKind,
};

/// Trusted diagnostic source for one verified committed registration image.
/// A publication invalidates this handle even when its registered cells agree.
pub struct MemoryFinalizationSource<'a> {
    store: &'a MemoryStore,
    publication: Rc<()>,
    identity: Rc<()>,
}

impl MemoryStore {
    /// Verify the complete registration partition before opening a diagnostic
    /// source. Verification is the explicit whole-image operation, separate from
    /// the budgeted projection steps. It does not authenticate a writer overlay
    /// or establish the graph reachability required for cleanup.
    pub fn verify_finalization_projection_source(
        &self,
        head: &Head,
    ) -> Result<MemoryFinalizationSource<'_>, StoreError> {
        self.verify_finalization_registration_image(head)?;
        Ok(MemoryFinalizationSource {
            store: self,
            publication: self.image.borrow().publication.clone(),
            identity: Rc::new(()),
        })
    }
}

impl MemoryFinalizationSource<'_> {
    pub fn start_projection(&self) -> FinalizationProjection {
        FinalizationProjection::new(self)
    }

    pub fn advance(
        &self,
        projection: &mut FinalizationProjection,
        budget: Budget,
    ) -> ProjectionStep<ProjectionProgress> {
        projection.advance(self, budget)
    }

    pub fn seek(
        &self,
        projection: &FinalizationProjection,
        target: &FinalizationTarget,
        after: Option<&TargetCursor>,
        budget: Budget,
    ) -> ProjectionStep<TargetProgress> {
        projection.seek(self, target, after, budget)
    }

    fn current(&self) -> Result<Ref<'_, Image>, StoreError> {
        let image = self.store.image.try_borrow().map_err(|_| {
            problem(
                StoreErrorKind::Contention,
                "finalization source is borrowed",
            )
        })?;
        if !Rc::ptr_eq(&self.publication, &image.publication) {
            return Err(problem(
                StoreErrorKind::Stale,
                "finalization source publication changed",
            ));
        }
        Ok(image)
    }
}

impl VerifiedActiveRegistrations for MemoryFinalizationSource<'_> {
    fn identity(&self) -> &Rc<()> {
        &self.identity
    }

    fn check_current(&self) -> Result<(), StoreError> {
        self.current().map(|_| ())
    }

    fn next_registration(
        &self,
        after: Option<ActiveRegistration>,
    ) -> Result<Option<(FinalizationTarget, ActiveRegistration)>, StoreError> {
        let image = self.current()?;
        let start = match after {
            Some(after) => Excluded(cell_key(after.owner, after.cell)),
            None => Included(PointKey {
                space: Space::Heap,
                key: vec![ACTIVE_CELL],
            }),
        };
        let end = Excluded(PointKey {
            space: Space::Heap,
            key: vec![ACTIVE_CELL + 1],
        });
        let Some((key, record)) = image.records.range((start, end)).next() else {
            return Ok(None);
        };
        if record.len() > MAX_ACTIVE_CELL_BYTES {
            return Err(problem(
                StoreErrorKind::Corrupt,
                "oversized active registration record",
            ));
        }
        let (owner, cell) = decode_cell_key(&key.key, ACTIVE_CELL)?;
        let frame = CellFrame::decode(record)?;
        let target = FinalizationTarget::from_canonical(frame.target)?;
        Ok(Some((target, ActiveRegistration { owner, cell })))
    }
}

#[cfg(test)]
mod tests {
    use std::num::NonZeroU64;

    use super::*;
    use crate::{
        compiler::ScriptProfile,
        heap::{encode_value, finalization_cells::held_key, Value},
        program_wire::{compile_artifact_for_profile, install_for_profile},
        store::{NextHead, Publication, Store, StoreGroup, FINALIZATION_CELLS_FORMAT},
        vm::{create_finalization_cells_compartment, run_delivery, DeliveryProgress},
    };

    fn seed(store: &MemoryStore) -> Head {
        let mut group = store.begin(None).unwrap();
        create_finalization_cells_compartment(&mut group, 1, &[]).unwrap();
        let code = "
            const r = new FinalizationRegistry(() => {});
            const s = new FinalizationRegistry(() => {});
            r.register(FinalizationRegistry, 'held');
            s.register(FinalizationRegistry, 'other owner');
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
        publish(group, "registration");
        store.snapshot().unwrap().unwrap()
    }

    fn publish(group: impl StoreGroup, revision: &str) {
        assert!(matches!(
            group.commit(
                NextHead {
                    revision: revision.into(),
                    format_version: FINALIZATION_CELLS_FORMAT.into(),
                    consumer: vec![],
                },
                &[]
            ),
            Publication::Committed(_)
        ));
    }

    #[test]
    fn verified_projection_has_funded_resumption_and_exact_target_order() {
        let store = MemoryStore::new();
        let head = seed(&store);
        let source = store.verify_finalization_projection_source(&head).unwrap();
        let mut projection = source.start_projection();
        let target = FinalizationTarget::from_canonical(b"\x07\x11FinalizationRegistry").unwrap();
        let other =
            FinalizationTarget::from_canonical(b"\x07\x11FinalizationRegistry.prototype").unwrap();
        let seek_budget = FinalizationProjection::SEEK_ALLOWANCE;
        let build_budget = FinalizationProjection::BUILD_ALLOWANCE;
        assert!(matches!(
            source
                .seek(&projection, &target, None, seek_budget)
                .outcome
                .unwrap(),
            TargetProgress::Incomplete
        ));
        let short = source.advance(
            &mut projection,
            Budget {
                logical_bytes: build_budget.logical_bytes - 1,
                ..build_budget
            },
        );
        assert_eq!(short.work, Budget::default());
        assert_eq!(short.outcome.unwrap(), ProjectionProgress::Deferred);
        for _ in 0..4 {
            assert_eq!(
                source
                    .advance(&mut projection, build_budget)
                    .outcome
                    .unwrap(),
                ProjectionProgress::More
            );
        }
        assert_eq!(
            source
                .advance(&mut projection, build_budget)
                .outcome
                .unwrap(),
            ProjectionProgress::Complete
        );

        let short = source.seek(
            &projection,
            &target,
            None,
            Budget {
                record_operations: seek_budget.record_operations - 1,
                ..seek_budget
            },
        );
        assert_eq!(short.work, Budget::default());
        assert!(matches!(short.outcome.unwrap(), TargetProgress::Deferred));

        let mut after = None;
        let mut first = None;
        for expected in [1, 3, 2] {
            let step = source.seek(&projection, &target, after.as_ref(), seek_budget);
            assert_eq!(step.work, seek_budget);
            let TargetProgress::Hit(row, cursor) = step.outcome.unwrap() else {
                panic!("expected registration");
            };
            assert_eq!(row.cell.get(), expected);
            first.get_or_insert_with(|| row.owner);
            after = Some(cursor);
        }
        assert!(matches!(
            source
                .seek(&projection, &target, after.as_ref(), seek_budget)
                .outcome
                .unwrap(),
            TargetProgress::Exhausted
        ));
        assert_eq!(
            source
                .seek(&projection, &other, after.as_ref(), seek_budget)
                .outcome
                .unwrap_err()
                .kind,
            StoreErrorKind::Stale
        );
        let absent = FinalizationTarget::from_canonical(&encode_value(&Value::Object(
            NonZeroU64::MAX.into(),
        )))
        .unwrap();
        assert!(matches!(
            source
                .seek(&projection, &absent, None, seek_budget)
                .outcome
                .unwrap(),
            TargetProgress::Exhausted
        ));

        let independent = store.verify_finalization_projection_source(&head).unwrap();
        assert_eq!(
            independent
                .seek(&projection, &target, None, seek_budget)
                .outcome
                .unwrap_err()
                .kind,
            StoreErrorKind::Stale
        );
        publish(store.begin(Some(&head.revision)).unwrap(), "next");
        assert_eq!(
            source
                .seek(&projection, &target, None, seek_budget)
                .outcome
                .unwrap_err()
                .kind,
            StoreErrorKind::Stale
        );

        let current = store.snapshot().unwrap().unwrap();
        store
            .image
            .borrow_mut()
            .records
            .remove(&held_key(first.unwrap(), NonZeroU64::MIN));
        assert_eq!(
            store
                .verify_finalization_projection_source(&current)
                .err()
                .unwrap()
                .kind,
            StoreErrorKind::Corrupt
        );
    }
}
