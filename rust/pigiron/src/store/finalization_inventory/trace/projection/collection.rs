//! Prepare collection edits against the borrowed projection. There is
//! deliberately no way to apply these changes to the inventory's writer.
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

    fn check(
        self,
        expected: u64,
        first: bool,
        visit: impl FnMut(Change),
    ) -> Result<(), StoreError> {
        match self {
            Self::Memory(rows) => {
                // Exercise the incremental memory history writer independently of
                // the source projection. SQLite must keep its staged edits on disk.
                if first {
                    History::default().apply_collection(rows.values().cloned())?;
                }
                check_order(
                    expected,
                    |after| {
                        let lower = after.map_or(Unbounded, Excluded);
                        Ok(rows
                            .range::<PointKey, _>((lower, Unbounded))
                            .next()
                            .map(|(_, v)| v.clone()))
                    },
                    visit,
                )
            }
            #[cfg(feature = "native-sqlite")]
            Self::Sqlite(rows) => {
                let frozen = if first {
                    rows.freeze_first()?
                } else {
                    rows.freeze()?
                };
                check_order(expected, |after| frozen.next(after), visit)
            }
        }
    }
}

fn check_order(
    mut remaining: u64,
    mut next: impl FnMut(Option<&PointKey>) -> Result<Option<Change>, StoreError>,
    mut visit: impl FnMut(Change),
) -> Result<(), StoreError> {
    let mut after = None;
    while let Some(edit) = next(after.as_ref())? {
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
        visit(edit);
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
        self.rehearse(|_| {})
    }

    pub(super) fn rehearse(&self, visit: impl FnMut(Change)) -> Result<bool, StoreError> {
        self.ready()?;
        if self.phase != ProjectionProgress::Complete {
            return Ok(false);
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
        scratch.check(expected, previous.is_none(), visit)?;
        self.ready()?;
        Ok(true)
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
            return Err(corrupt("missing or oversized active cell"));
        };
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
        self.fuel.unit()?;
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

#[cfg(test)]
pub(crate) fn projected_edits(
    source: &impl super::InventoryReader,
    grant: super::Budget,
) -> Result<Vec<Change>, StoreError> {
    let scan = super::finish_fixture(source, grant)?;
    let mut rows = Vec::new();
    assert!(scan.rehearse(|edit| rows.push(edit))?);
    Ok(rows)
}

#[cfg(all(test, feature = "native-sqlite"))]
pub(crate) fn subsequent_edits(
    source: &impl super::InventoryReader,
    grant: super::Budget,
    history: &dyn crate::store::finalization_eligibility::history::HistoryView,
) -> Result<Vec<Change>, StoreError> {
    checked_ordinal(history.last_collection()?)?;
    let mut scan = Projection::new(source)?;
    scan.verification.history = Some(history);
    let scan = super::finish_scan(scan, grant)?;
    let mut rows = Vec::new();
    assert!(scan.rehearse(|edit| rows.push(edit))?);
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;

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
        let check = |n, rows: Vec<Result<Change, StoreError>>| {
            let mut rows = rows.into_iter();
            check_order(n, |_| rows.next().transpose(), |_| {})
        };
        assert!(check(1, vec![Ok(edit.clone())]).is_ok());
        assert!(check(2, vec![Ok(edit.clone())]).is_err());
        assert!(check(0, vec![Ok(edit.clone())]).is_err());
        assert!(check(2, vec![Ok(edit.clone()), Ok(edit.clone())]).is_err());
        assert!(check(1, vec![Ok(edit.clone()), Err(corrupt("late read failure"))]).is_err());
        let mut scratch = Scratch::Memory(BTreeMap::new());
        scratch.stage(vec![edit.clone()]).unwrap();
        assert!(scratch.stage(vec![edit]).is_err());
    }
}
