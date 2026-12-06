//! Prepare a private ordered sequence of collection edits against the
//! projection. The enclosing exclusive call controls installation.
use std::{
    collections::BTreeMap,
    num::NonZeroU64,
    ops::Bound::{Excluded, Unbounded},
};

use super::super::{weak_paths::observed, Joined, WeakLocator};
use super::{
    corrupt, Audit, FrozenGraph, LocalNode, LookupProgress, PointKey, Projection,
    ProjectionProgress, StoreError,
};
use crate::{
    heap::{
        finalization_cells::{self as cells, CellFrame},
        finalization_reachability::{relationships::Key, weak_identity},
        weak, ObjectId,
    },
    store::{
        finalization_eligibility::{
            collection_key, history::History, records::ClearedFrame, transition, Cell,
        },
        Change,
    },
};

fn next_collection(previous: Option<NonZeroU64>) -> Option<NonZeroU64> {
    previous.map_or(Some(NonZeroU64::MIN), |last| last.checked_add(1))
}

// This host diagnostic reports a store conflict. A provisioned collection
// entry must translate exhaustion to the delivery's named resource limit.
fn checked_ordinal(previous: Option<NonZeroU64>) -> Result<NonZeroU64, StoreError> {
    next_collection(previous).ok_or_else(|| {
        crate::store::problem(
            crate::store::StoreErrorKind::Conflict,
            "finalization-collection-ordinal exhausted",
        )
    })
}

fn key(change: &Change) -> &PointKey {
    match change {
        Change::Put(key, _) | Change::Delete(key) => key,
    }
}

enum Scratch {
    Memory(BTreeMap<PointKey, Change>),
    #[cfg(feature = "native-sqlite")]
    Sqlite(crate::sqlite::collection_edits::Scratch),
}

enum FrozenEdits {
    Memory(BTreeMap<PointKey, Change>),
    #[cfg(feature = "native-sqlite")]
    Sqlite(crate::sqlite::collection_edits::Frozen),
}

/// Verified, private scratch. Each pass keeps only its current bounded row
/// and seek key live, including when the edit index is on disk.
pub(crate) struct PreparedEdits {
    rows: FrozenEdits,
}

impl PreparedEdits {
    fn next(&self, after: Option<&PointKey>) -> Result<Option<Change>, StoreError> {
        match &self.rows {
            FrozenEdits::Memory(rows) => {
                let lower = after.map_or(Unbounded, Excluded);
                Ok(rows
                    .range::<PointKey, _>((lower, Unbounded))
                    .next()
                    .map(|(_, edit)| edit.clone()))
            }
            #[cfg(feature = "native-sqlite")]
            FrozenEdits::Sqlite(rows) => rows.next(after),
        }
    }

    pub(crate) fn iter(&self) -> impl Iterator<Item = Result<Change, StoreError>> + '_ {
        let mut after = None;
        let mut done = false;
        std::iter::from_fn(move || {
            if done {
                return None;
            }
            match self.next(after.as_ref()) {
                Ok(Some(edit)) => {
                    after = Some(key(&edit).clone());
                    Some(Ok(edit))
                }
                result => {
                    done = true;
                    result.transpose()
                }
            }
        })
    }
}

impl Scratch {
    fn stage(&mut self, batch: Vec<Change>) -> Result<(), StoreError> {
        if batch.len() > 5 {
            return Err(corrupt("too many changes for one relationship"));
        }
        match self {
            Self::Memory(rows) => {
                for edit in batch {
                    if rows.insert(key(&edit).clone(), edit).is_some() {
                        return Err(corrupt("repeated collection edit"));
                    }
                }
                Ok(())
            }
            #[cfg(feature = "native-sqlite")]
            Self::Sqlite(rows) => rows.stage(&batch),
        }
    }

    fn freeze(self, expected: u64, rehearse_first: bool) -> Result<PreparedEdits, StoreError> {
        let rows = match self {
            Self::Memory(rows) => {
                // Exercise the incremental memory history writer independently of
                // the source projection for unmetered first-collection diagnostics.
                if rehearse_first {
                    History::default().apply_collection(rows.values().cloned())?;
                }
                FrozenEdits::Memory(rows)
            }
            #[cfg(feature = "native-sqlite")]
            Self::Sqlite(rows) => {
                let frozen = if rehearse_first {
                    rows.freeze_first()?
                } else {
                    rows.freeze()?
                };
                FrozenEdits::Sqlite(frozen)
            }
        };
        let prepared = PreparedEdits { rows };
        check_order(expected, prepared.iter())?;
        Ok(prepared)
    }
}

fn check_order(
    mut remaining: u64,
    edits: impl Iterator<Item = Result<Change, StoreError>>,
) -> Result<(), StoreError> {
    let mut after = None;
    for edit in edits {
        let edit = edit?;
        if after
            .as_ref()
            .is_some_and(|previous| previous >= key(&edit))
        {
            return Err(corrupt("unordered collection edits"));
        }
        remaining = remaining
            .checked_sub(1)
            .ok_or_else(|| corrupt("surplus collection edit"))?;
        after = Some(key(&edit).clone());
    }
    if remaining != 0 {
        return Err(corrupt("incomplete collection edits"));
    }
    Ok(())
}

impl Projection<'_> {
    /// Check a hypothetical first collection to completion, discarding all edits.
    /// Returns false when the projection has not finished. This is an unmetered
    /// host diagnostic. Success conveys no authority to clear or reclaim data.
    pub fn verify_collection_edits(&self) -> Result<bool, StoreError> {
        Ok(self.prepare_edits()?.is_some())
    }

    pub(super) fn prepare_edits(&self) -> Result<Option<PreparedEdits>, StoreError> {
        self.ready()?;
        if self.phase != ProjectionProgress::Complete {
            return Ok(None);
        }
        let graph = self
            .graph
            .as_ref()
            .ok_or_else(|| corrupt("missing collection graph"))?;
        let previous = self.verification.image.weak.collection();
        let collection = checked_ordinal(previous)?;
        let memory = || Scratch::Memory(BTreeMap::new());
        #[cfg(feature = "native-sqlite")]
        let mut scratch = if self.verification.directory.sqlite_scratch() {
            Scratch::Sqlite(crate::sqlite::collection_edits::Scratch::new()?)
        } else {
            memory()
        };
        #[cfg(not(feature = "native-sqlite"))]
        let mut scratch = memory();
        // The admitted input debit already covers the collection clock edit.
        scratch.stage(vec![Change::Put(
            collection_key(),
            collection.get().to_be_bytes().to_vec(),
        )])?;
        let mut expected = 1u64;
        let mut stage = |batch: Vec<Change>| {
            if !batch.is_empty() {
                for _ in &batch {
                    self.fuel.unit()?;
                }
                expected = expected
                    .checked_add(batch.len() as u64)
                    .ok_or_else(|| corrupt("collection edit count overflow"))?;
                scratch.stage(batch)?;
            }
            Ok::<_, StoreError>(())
        };
        let mut audit = Audit::default();
        let image = &self.verification.image;
        while !audit.visit(
            &self.fuel,
            graph,
            &self.marks,
            &image.weak,
            image.locator_count,
            |locator, target, owner_seen, target_seen| {
                let batch = match locator {
                    WeakLocator::Map(owner) if !target_seen => {
                        weak::invalidation(owner, target, true)?
                    }
                    WeakLocator::Set(owner) if !target_seen => {
                        weak::invalidation(owner, target, false)?
                    }
                    WeakLocator::Target(owner, cell) => {
                        self.registration(graph, owner, cell, target, owner_seen, collection)?
                    }
                    // Active cells are visited once by target. Previously cleared
                    // cells, including those without tokens, are visited below.
                    _ => return Ok(()),
                };
                stage(batch)
            },
        )? {}
        if !self.fuel.enabled() && audit.counts != self.audit.counts {
            return Err(corrupt("collection path observations changed"));
        }
        let mut after = None;
        loop {
            self.fuel.unit()?;
            let Some(cell) = image.weak.next_eligible(after) else {
                break;
            };
            if after.is_some_and(|previous| previous >= cell.order) {
                return Err(corrupt("unordered prior eligibility"));
            }
            stage(self.pending(graph, cell, collection)?)?;
            after = Some(cell.order);
        }
        let prepared = scratch.freeze(expected, previous.is_none() && !self.fuel.enabled())?;
        self.ready()?;
        Ok(Some(prepared))
    }

    fn read_frame(&self, owner: ObjectId, cell: NonZeroU64) -> Result<Vec<u8>, StoreError> {
        let current = &self.verification;
        let budget = current.grant.per_lookup()?;
        let LookupProgress::Point(bytes) = current
            .directory
            .lookup(
                &cells::cell_key(owner, cell),
                cells::MAX_ACTIVE_CELL_BYTES as u64,
                budget,
            )
            .outcome?
        else {
            return Err(corrupt("missing or oversized registration frame"));
        };
        // Checking the reread frame against its verified role is a separate
        // validation from locating the point and paying for its payload.
        self.fuel.unit()?;
        Ok(bytes)
    }

    fn check_held(
        &self,
        owner: ObjectId,
        cell: NonZeroU64,
        width: usize,
    ) -> Result<(), StoreError> {
        let current = &self.verification;
        let budget = current.grant.per_lookup()?;
        let held = current
            .directory
            .lookup(&cells::held_key(owner, cell), 0, budget)
            .outcome?;
        if held
            != (LookupProgress::TooWide {
                value_bytes: width as u64,
            })
        {
            return Err(corrupt("registration held width changed"));
        }
        Ok(())
    }

    fn registration(
        &self,
        graph: &FrozenGraph,
        owner: ObjectId,
        cell: NonZeroU64,
        target: LocalNode,
        owner_seen: bool,
        collection: NonZeroU64,
    ) -> Result<Vec<Change>, StoreError> {
        let current = &self.verification;
        let bytes = self.read_frame(owner, cell)?;
        let frame = CellFrame::decode(&bytes)?;
        let Joined::Cell { token, .. } = current.image.weak.verify(Key::Cell(cell))? else {
            return Err(corrupt("expected verified registration"));
        };
        if LocalNode::from(weak_identity(frame.target)?) != target
            || frame
                .token
                .map(weak_identity)
                .transpose()?
                .map(LocalNode::from)
                != token
        {
            return Err(corrupt("registration endpoints changed"));
        }
        self.check_held(owner, cell, frame.held_width)?;
        transition::active(
            owner,
            cell,
            &bytes,
            collection,
            |name| observed(&self.fuel, graph, &self.marks, weak_identity(name)?.into()),
            owner_seen,
        )
    }

    fn pending(
        &self,
        graph: &FrozenGraph,
        prior: Cell,
        collection: NonZeroU64,
    ) -> Result<Vec<Change>, StoreError> {
        let cell = prior.order.ordinal;
        self.fuel.unit()?;
        let Joined::Cleared {
            owner,
            collection: cleared,
            token,
            ..
        } = self.verification.image.weak.verify(Key::Cell(cell))?
        else {
            return Err(corrupt(
                "eligibility locator must name a cleared registration",
            ));
        };
        if owner.nonzero() != Some(prior.owner) || cleared != prior.order.clearing_input {
            return Err(corrupt("crossed eligibility locator"));
        }
        let bytes = self.read_frame(owner, cell)?;
        let frame = ClearedFrame::decode(&bytes)?;
        if frame.collection != cleared
            || frame
                .token
                .map(weak_identity)
                .transpose()?
                .map(LocalNode::from)
                != token
        {
            return Err(corrupt("cleared registration changed after checking"));
        }
        self.check_held(owner, cell, frame.held_width)?;
        transition::cleared(
            owner,
            cell,
            &bytes,
            collection,
            |name| observed(&self.fuel, graph, &self.marks, weak_identity(name)?.into()),
            observed(&self.fuel, graph, &self.marks, LocalNode::Object(owner))?,
        )
    }
}

#[cfg(all(test, feature = "native-sqlite"))]
pub(crate) fn projected_edits(
    source: &impl super::InventoryReader,
    grant: super::Budget,
) -> Result<Vec<Change>, StoreError> {
    let scan = super::finish_fixture(source, grant)?;
    scan.prepare_edits()?.unwrap().iter().collect()
}

#[cfg(all(test, feature = "native-sqlite"))]
pub(crate) fn subsequent_edits(
    source: &impl super::InventoryReader,
    grant: super::Budget,
    history: &dyn crate::store::finalization_eligibility::history::HistoryView,
) -> Result<Vec<Change>, StoreError> {
    checked_ordinal(history.last_collection()?)?;
    let scan = Projection::with_fuel(source, super::Fuel::default(), Some(history))?;
    let scan = super::finish_scan(scan, grant)?;
    scan.prepare_edits()?.unwrap().iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prior_eligibility_reread_pays_for_validation_before_companions() {
        use crate::{
            compiler::ScriptProfile,
            program_wire::{compile_artifact_for_profile, install_for_profile},
            store::{finalization_inventory::fuel::Fuel, MemoryStore, Store, StoreGroup},
            vm::{provision_cleanup_trial, run_delivery, DeliveryProgress},
        };

        let store = MemoryStore::new();
        let mut group = store.begin(None).unwrap();
        group.select_cleanup_trial().unwrap();
        provision_cleanup_trial(&mut group, 1, &[]).unwrap();
        let profile = ScriptProfile::FinalizationRegistry69;
        let script =
            "const registry = new FinalizationRegistry(() => {}); registry.register({}, 7);";
        let code = compile_artifact_for_profile(script, profile).unwrap();
        install_for_profile(&mut group, 1, &code, profile).unwrap();
        assert!(matches!(
            run_delivery(&mut group, 1, script, 1_000_000).unwrap(),
            DeliveryProgress::Quiescent { .. }
        ));

        let grant = super::super::directory_budget(256, 1 << 20).unwrap();
        let mut history = History::default();
        let first = {
            let source = group.registration_inventory().unwrap();
            let scan = Projection::with_fuel(&source, Fuel::default(), Some(&history)).unwrap();
            let scan = super::super::finish_scan(scan, grant).unwrap();
            scan.prepare_edits()
                .unwrap()
                .unwrap()
                .iter()
                .collect::<Result<Vec<_>, _>>()
                .unwrap()
        };
        history.apply_collection(first.iter().cloned()).unwrap();
        group.stage_group(&first).unwrap();

        let source = group.registration_inventory().unwrap();
        let scan = Projection::with_fuel(&source, Fuel::default(), Some(&history)).unwrap();
        let mut scan = super::super::finish_scan(scan, grant).unwrap();
        let prior = scan.verification.image.weak.next_eligible(None).unwrap();
        let owner = ObjectId::from_bytes(prior.owner.get().to_be_bytes());
        let width = scan.read_frame(owner, prior.order.ordinal).unwrap().len() as u64;
        let collection = checked_ordinal(Some(prior.order.clearing_input)).unwrap();

        // The eligibility join and frame point probe precede the atomic
        // payload debit. Then pay for frame validation, the held metadata
        // probe, and the owner's membership, in that order.
        for (budget, remaining) in [(width + 1, width - 1), (width + 4, 0), (width + 5, 0)] {
            let fuel = Fuel::new(budget);
            scan.fuel = fuel.clone();
            scan.verification.directory.set_fuel(fuel.clone());
            let result = scan.pending(scan.graph.as_ref().unwrap(), prior, collection);
            if budget == width + 5 {
                assert!(result.unwrap().is_empty());
                assert!(!fuel.exhausted());
            } else {
                assert!(result.is_err());
                assert!(fuel.exhausted());
            }
            assert_eq!(fuel.remaining(), remaining, "budget {budget}");
        }
        group.discard().unwrap();
    }

    #[test]
    fn ordinal_issuance_never_wraps() {
        assert_eq!(next_collection(None), Some(NonZeroU64::MIN));
        assert_eq!(
            next_collection(NonZeroU64::new(u64::MAX - 1)),
            Some(NonZeroU64::MAX)
        );
        assert_eq!(next_collection(Some(NonZeroU64::MAX)), None);
    }

    #[test]
    fn collection_requires_exact_order_and_exhaustion() {
        let edit = Change::Put(collection_key(), 1u64.to_be_bytes().to_vec());
        let check = |n, rows: Vec<Result<Change, StoreError>>| check_order(n, rows.into_iter());
        assert!(check(1, vec![Ok(edit.clone())]).is_ok());
        assert!(check(2, vec![Ok(edit.clone())]).is_err());
        assert!(check(0, vec![Ok(edit.clone())]).is_err());
        assert!(check(2, vec![Ok(edit.clone()), Ok(edit.clone())]).is_err());
        assert!(check(1, vec![Ok(edit.clone()), Err(corrupt("late read failure"))]).is_err());
        let mut scratch = Scratch::Memory(BTreeMap::new());
        scratch.stage(vec![edit.clone()]).unwrap();
        assert!(scratch.stage(vec![edit]).is_err());
    }

    #[test]
    fn prepared_edits_support_independent_passes_in_key_order() {
        use crate::store::Space;

        let backends: &[fn() -> Scratch] = &[
            || Scratch::Memory(BTreeMap::new()),
            #[cfg(feature = "native-sqlite")]
            || Scratch::Sqlite(crate::sqlite::collection_edits::Scratch::new().unwrap()),
        ];
        let edits = [
            Change::Delete(PointKey {
                space: Space::Heap,
                key: vec![0x80],
            }),
            Change::Put(collection_key(), 1u64.to_be_bytes().to_vec()),
        ];
        for backend in backends {
            for expected in [0, 1, 2, 3] {
                let mut scratch = backend();
                scratch
                    .stage(edits.iter().rev().cloned().collect())
                    .unwrap();
                let result = scratch.freeze(expected, false);
                if expected != 2 {
                    assert!(result.is_err());
                    continue;
                }
                let verified = result.unwrap();
                let mut first = verified.iter();
                let mut second = verified.iter();
                for edit in &edits {
                    assert_eq!(first.next().unwrap().as_ref(), Ok(edit));
                }
                assert_eq!(first.next(), None);
                assert_eq!(first.next(), None);
                for edit in &edits {
                    assert_eq!(second.next().unwrap().as_ref(), Ok(edit));
                }
                assert_eq!(second.next(), None);
            }
        }
    }

    #[test]
    fn projection_exposes_edits_only_after_it_completes() {
        use crate::{
            store::{MemoryStore, Store, StoreGroup},
            vm::create_finalization_cells_compartment,
        };

        let store = MemoryStore::new();
        let mut group = store.begin(None).unwrap();
        create_finalization_cells_compartment(&mut group, 1, &[]).unwrap();
        let prepared = {
            let source = group.finalization_inventory().unwrap();
            let scan = Projection::new(&source).unwrap();
            assert!(scan.prepare_edits().unwrap().is_none());
            let grant =
                crate::store::finalization_inventory::directory_budget(256, 1 << 20).unwrap();
            let complete = super::super::finish_scan(scan, grant).unwrap();
            complete.prepare_edits().unwrap().unwrap()
        };
        let actual: Vec<_> = prepared.iter().collect::<Result<_, _>>().unwrap();
        assert_eq!(
            actual,
            [Change::Put(collection_key(), 1u64.to_be_bytes().to_vec())]
        );
        group.discard().unwrap();
    }
}
