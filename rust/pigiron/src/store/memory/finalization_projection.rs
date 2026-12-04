//! Verified by-target projection reads from a committed or quiescent writer image.

use std::{
    cell::Ref,
    collections::BTreeSet,
    ops::Bound::{Excluded, Included, Unbounded},
    rc::Rc,
};

use crate::heap::finalization_cells::{
    cell_key, decode_cell_key, CellFrame, ACTIVE_CELL, MAX_ACTIVE_CELL_BYTES,
};

use super::{verify_finalization_records, Image, MemoryGroup, MemoryStore};
use crate::store::{
    finalization_projection::{
        ActiveRegistration, FinalizationProjection, FinalizationTarget, VerifiedActiveRegistrations,
    },
    incompatible_format, problem, Head, PointKey, Space, StoreError, StoreErrorKind,
    FINALIZATION_CELLS_FORMAT,
};

/// Trusted diagnostic source for one verified registration image.
/// A committed handle becomes stale on publication. A writer handle borrows
/// its group for the lifetime of the handle.
pub struct MemoryFinalizationSource<'a> {
    store: &'a MemoryStore,
    publication: Rc<()>,
    identity: Rc<()>,
    writer: Option<WriterImage<'a>>,
}

struct WriterImage<'a> {
    group: &'a MemoryGroup<'a>,
    // Verification already visits all visible cells. Keep only their fixed
    // width addresses so a step can jump over arbitrarily many sealed deletes.
    active: BTreeSet<ActiveRegistration>,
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
            writer: None,
        })
    }
}

impl MemoryGroup<'_> {
    /// Verify the writer's complete registration partition at a delivery
    /// boundary. Includes sealed edits, and borrows the group so the verified
    /// view cannot change while being queried.
    pub fn verify_finalization_projection_source(
        &self,
    ) -> Result<MemoryFinalizationSource<'_>, StoreError> {
        if self.format != FINALIZATION_CELLS_FORMAT {
            return Err(incompatible_format());
        }
        if !self.live || self.delivery.is_some() {
            return Err(problem(
                StoreErrorKind::Stale,
                "finalization source requires a live, quiescent writer",
            ));
        }
        let image = borrow_image(self.store)?;
        if !image.writer || image.head != self.expected {
            return Err(problem(
                StoreErrorKind::Stale,
                "finalization writer base changed",
            ));
        }
        let committed = image
            .records
            .iter()
            .filter(|(key, _)| !self.sealed.contains_key(*key))
            .map(|(key, record)| (key, record.as_slice()));
        let sealed = self
            .sealed
            .iter()
            .filter_map(|(key, record)| record.as_deref().map(|record| (key, record)));
        let mut active = BTreeSet::new();
        verify_finalization_records(
            committed.chain(sealed),
            |key| self.sealed_record(&image, key),
            |key| {
                if key.space == Space::Heap && key.key.first() == Some(&ACTIVE_CELL) {
                    let (owner, cell) = decode_cell_key(&key.key, ACTIVE_CELL)?;
                    active.insert(ActiveRegistration { owner, cell });
                }
                Ok(())
            },
        )?;
        Ok(MemoryFinalizationSource {
            store: self.store,
            publication: image.publication.clone(),
            identity: Rc::new(()),
            writer: Some(WriterImage {
                group: self,
                active,
            }),
        })
    }
}

fn borrow_image(store: &MemoryStore) -> Result<Ref<'_, Image>, StoreError> {
    store.image.try_borrow().map_err(|_| {
        problem(
            StoreErrorKind::Contention,
            "finalization source is borrowed",
        )
    })
}

impl MemoryFinalizationSource<'_> {
    fn current(&self) -> Result<Ref<'_, Image>, StoreError> {
        let image = borrow_image(self.store)?;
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
    fn allocate_projection(&self) -> Result<FinalizationProjection, StoreError> {
        Ok(FinalizationProjection::new(self))
    }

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
        if let Some(writer) = &self.writer {
            let start = after.map_or(Unbounded, Excluded);
            let Some(&registration) = writer.active.range((start, Unbounded)).next() else {
                return Ok(None);
            };
            let key = cell_key(registration.owner, registration.cell);
            let record = writer.group.sealed_record(&image, &key).ok_or_else(|| {
                problem(
                    StoreErrorKind::Corrupt,
                    "verified active registration is missing",
                )
            })?;
            return decode_registration(registration, record).map(Some);
        }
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
        let (owner, cell) = decode_cell_key(&key.key, ACTIVE_CELL)?;
        decode_registration(ActiveRegistration { owner, cell }, record).map(Some)
    }
}

fn decode_registration(
    registration: ActiveRegistration,
    record: &[u8],
) -> Result<(FinalizationTarget, ActiveRegistration), StoreError> {
    if record.len() > MAX_ACTIVE_CELL_BYTES {
        return Err(problem(
            StoreErrorKind::Corrupt,
            "oversized active registration record",
        ));
    }
    let frame = CellFrame::decode(record)?;
    let target = FinalizationTarget::from_canonical(frame.target)?;
    Ok((target, registration))
}

#[cfg(test)]
use crate::store::finalization_projection::{
    FinalizationProjectionSource, ProjectionProgress, TargetProgress,
};
#[cfg(test)]
use crate::store::gc_queries::Budget;

#[cfg(test)]
mod tests {
    use std::num::NonZeroU64;

    use super::*;
    use crate::{
        compiler::ScriptProfile,
        heap::{encode_value, finalization_cells::held_key, Value},
        program_wire::{compile_artifact_for_profile, install_for_profile},
        store::{memory::MemoryFault, Change, NextHead, Publication, Store, StoreGroup},
        vm::{create_finalization_cells_compartment, run_delivery, DeliveryProgress},
    };

    fn seed_group(group: &mut MemoryGroup<'_>) {
        create_finalization_cells_compartment(group, 1, &[]).unwrap();
        deliver(
            group,
            "
            const r = new FinalizationRegistry(() => {});
            const s = new FinalizationRegistry(() => {});
            r.register(FinalizationRegistry, 'held');
            s.register(FinalizationRegistry, 'other owner');
            r.register(FinalizationRegistry, undefined, FinalizationRegistry);
            s.register(FinalizationRegistry.prototype, 'other target');
            ",
        );
    }

    fn deliver(group: &mut MemoryGroup<'_>, code: &str) {
        let profile = ScriptProfile::FinalizationRegistry68;
        let artifact = compile_artifact_for_profile(code, profile).unwrap();
        install_for_profile(group, 1, &artifact, profile).unwrap();
        assert!(matches!(
            run_delivery(group, 1, code, 100_000).unwrap(),
            DeliveryProgress::Quiescent { .. }
        ));
    }

    fn seed(store: &MemoryStore) -> Head {
        let mut group = store.begin(None).unwrap();
        seed_group(&mut group);
        publish(group, "registration");
        store.snapshot().unwrap().unwrap()
    }

    fn next(revision: &str) -> NextHead {
        NextHead {
            revision: revision.into(),
            format_version: FINALIZATION_CELLS_FORMAT.into(),
            consumer: vec![],
        }
    }

    fn publish(group: impl StoreGroup, revision: &str) {
        assert!(matches!(
            group.commit(next(revision), &[]),
            Publication::Committed(_)
        ));
    }

    fn rows(
        source: &MemoryFinalizationSource<'_>,
        target: &FinalizationTarget,
    ) -> (FinalizationProjection, Vec<ActiveRegistration>) {
        let mut projection = source.start_projection().unwrap();
        while source
            .advance(&mut projection, FinalizationProjection::BUILD_ALLOWANCE)
            .outcome
            .unwrap()
            == ProjectionProgress::More
        {}
        let mut rows = Vec::new();
        let mut after = None;
        loop {
            match source
                .seek(
                    &projection,
                    target,
                    after.as_ref(),
                    FinalizationProjection::SEEK_ALLOWANCE,
                )
                .outcome
                .unwrap()
            {
                TargetProgress::Hit(row, cursor) => {
                    rows.push(row);
                    after = Some(cursor);
                }
                TargetProgress::Exhausted => return (projection, rows),
                outcome => panic!("unexpected seek outcome: {outcome:?}"),
            }
        }
    }

    #[test]
    fn writer_projection_observes_only_sealed_edits_until_atomic_publication() {
        let store = MemoryStore::new();
        let target = FinalizationTarget::from_canonical(b"\x07\x11FinalizationRegistry").unwrap();
        let mut genesis = store.begin(None).unwrap();
        seed_group(&mut genesis);
        let (_, initial) = rows(
            &genesis.verify_finalization_projection_source().unwrap(),
            &target,
        );
        assert!(store.snapshot().unwrap().is_none());
        publish(genesis, "registration");

        let head = store.snapshot().unwrap().unwrap();
        let committed = store.verify_finalization_projection_source(&head).unwrap();
        let (committed_projection, committed_rows) = rows(&committed, &target);
        assert_eq!(initial, committed_rows);
        let removed = committed_rows[1];
        assert_eq!(removed.cell.get(), 3);
        let held = held_key(removed.owner, removed.cell);

        let mut group = store.begin(Some(&head.revision)).unwrap();
        group.begin_delivery().unwrap();
        group.stage(&[Change::Delete(held.clone())], &[]).unwrap();
        assert_eq!(
            group
                .verify_finalization_projection_source()
                .err()
                .unwrap()
                .kind,
            StoreErrorKind::Stale
        );
        group.discard_delivery().unwrap();
        assert_eq!(
            rows(
                &group.verify_finalization_projection_source().unwrap(),
                &target
            )
            .1,
            committed_rows
        );

        deliver(&mut group, "r.unregister(FinalizationRegistry);");
        deliver(&mut group, "s.register(FinalizationRegistry, 'sealed');");
        let writer = group.verify_finalization_projection_source().unwrap();
        let (writer_projection, writer_rows) = rows(&writer, &target);
        assert_eq!(
            writer_rows
                .iter()
                .map(|row| row.cell.get())
                .collect::<Vec<_>>(),
            [1, 2, 5]
        );
        for (source, projection) in [
            (&committed, &writer_projection),
            (&writer, &committed_projection),
        ] {
            assert_eq!(
                source
                    .seek(
                        projection,
                        &target,
                        None,
                        FinalizationProjection::SEEK_ALLOWANCE
                    )
                    .outcome
                    .unwrap_err()
                    .kind,
                StoreErrorKind::Stale
            );
        }
        drop(writer);

        store.inject_fault(MemoryFault::PendingPublication);
        assert!(matches!(
            group.commit(next("sealed"), &[]),
            Publication::Indeterminate(_)
        ));
        assert_eq!(rows(&committed, &target).1, committed_rows);
        assert!(store.settle_pending(true));
        assert_eq!(
            committed
                .seek(
                    &committed_projection,
                    &target,
                    None,
                    FinalizationProjection::SEEK_ALLOWANCE
                )
                .outcome
                .unwrap_err()
                .kind,
            StoreErrorKind::Stale
        );
        let current = store.snapshot().unwrap().unwrap();
        assert_eq!(current.revision, "sealed");
        let published = store
            .verify_finalization_projection_source(&current)
            .unwrap();
        assert_eq!(rows(&published, &target).1, writer_rows);
    }

    #[test]
    fn writer_projection_checks_format_before_writer_state() {
        let store = MemoryStore::new();
        let mut group = store.begin(None).unwrap();
        group.begin_delivery().unwrap();
        assert_eq!(
            group
                .verify_finalization_projection_source()
                .err()
                .unwrap()
                .kind,
            StoreErrorKind::UnsupportedFormat
        );
        group.fail_group();
        assert_eq!(
            group
                .verify_finalization_projection_source()
                .err()
                .unwrap()
                .kind,
            StoreErrorKind::UnsupportedFormat
        );

        let mut group = store.begin(None).unwrap();
        create_finalization_cells_compartment(&mut group, 1, &[]).unwrap();
        group.fail_group();
        assert_eq!(
            group
                .verify_finalization_projection_source()
                .err()
                .unwrap()
                .kind,
            StoreErrorKind::Stale
        );
    }

    #[test]
    fn writer_projection_rejects_a_missing_sealed_companion() {
        let store = MemoryStore::new();
        let head = seed(&store);
        let committed = store.verify_finalization_projection_source(&head).unwrap();
        let target = FinalizationTarget::from_canonical(b"\x07\x11FinalizationRegistry").unwrap();
        let (_, committed_rows) = rows(&committed, &target);
        let first = committed_rows[0];

        let mut group = store.begin(Some(&head.revision)).unwrap();
        group.begin_delivery().unwrap();
        group
            .stage(&[Change::Delete(held_key(first.owner, first.cell))], &[])
            .unwrap();
        group.finish_delivery().unwrap();
        assert_eq!(
            group
                .verify_finalization_projection_source()
                .err()
                .unwrap()
                .kind,
            StoreErrorKind::Corrupt
        );
        assert!(matches!(
            group.commit(next("invalid"), &[]),
            Publication::Failed(_)
        ));
        assert_eq!(store.snapshot().unwrap().unwrap(), head);
        assert_eq!(rows(&committed, &target).1, committed_rows);
    }

    #[test]
    fn writer_projection_uses_visible_addresses_across_a_deleted_prefix() {
        let store = MemoryStore::new();
        let mut group = store.begin(None).unwrap();
        create_finalization_cells_compartment(&mut group, 1, &[]).unwrap();
        deliver(
            &mut group,
            "
            const registry = new FinalizationRegistry(() => {});
            for (let i = 0; i < 128; i++) {
                registry.register(FinalizationRegistry, i, FinalizationRegistry);
            }
            registry.register(FinalizationRegistry, 'retained');
            ",
        );
        publish(group, "many");

        let mut group = store.begin(Some("many")).unwrap();
        deliver(&mut group, "registry.unregister(FinalizationRegistry);");
        let source = group.verify_finalization_projection_source().unwrap();
        let mut projection = source.start_projection().unwrap();
        let funded = FinalizationProjection::BUILD_ALLOWANCE;
        let step = source.advance(&mut projection, funded);
        assert_eq!(step.work, funded);
        assert_eq!(step.outcome.unwrap(), ProjectionProgress::More);
        assert_eq!(
            source.advance(&mut projection, funded).outcome.unwrap(),
            ProjectionProgress::Complete
        );
        let target = FinalizationTarget::from_canonical(b"\x07\x11FinalizationRegistry").unwrap();
        let TargetProgress::Hit(row, _) = source
            .seek(
                &projection,
                &target,
                None,
                FinalizationProjection::SEEK_ALLOWANCE,
            )
            .outcome
            .unwrap()
        else {
            panic!("expected the retained active registration");
        };
        assert_eq!(row.cell.get(), 129);
    }

    #[test]
    fn verified_projection_has_funded_resumption_and_exact_target_order() {
        let store = MemoryStore::new();
        let head = seed(&store);
        let source = store.verify_finalization_projection_source(&head).unwrap();
        let mut projection = source.start_projection().unwrap();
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
