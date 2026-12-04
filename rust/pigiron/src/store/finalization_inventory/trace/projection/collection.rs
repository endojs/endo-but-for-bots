//! Rehearse first-collection edits against the borrowed projection. There is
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
        finalization_eligibility::{collection_key, transition},
        Change,
    },
};

const FIRST: NonZeroU64 = NonZeroU64::MIN;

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

    fn check(self, expected: u64, visit: impl FnMut(Change)) -> Result<(), StoreError> {
        match self {
            Self::Memory(rows) => check_order(
                expected,
                |after| {
                    let lower = after.map_or(Unbounded, Excluded);
                    Ok(rows
                        .range::<PointKey, _>((lower, Unbounded))
                        .next()
                        .map(|(_, v)| v.clone()))
                },
                visit,
            ),
            #[cfg(feature = "native-sqlite")]
            Self::Sqlite(rows) => {
                let frozen = rows.freeze()?;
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

    fn rehearse(&self, visit: impl FnMut(Change)) -> Result<bool, StoreError> {
        self.ready()?;
        if self.phase != ProjectionProgress::Complete {
            return Ok(false);
        }
        let graph = self
            .graph
            .as_ref()
            .ok_or_else(|| corrupt("missing collection graph"))?;
        let memory = || Scratch::Memory(BTreeMap::new());
        #[cfg(feature = "native-sqlite")]
        let mut scratch = if self.verification.directory.sqlite_scratch() {
            Scratch::Sqlite(crate::sqlite::collection_edits::Scratch::new()?)
        } else {
            memory()
        };
        #[cfg(not(feature = "native-sqlite"))]
        let mut scratch = memory();
        scratch.stage(vec![Change::Put(
            collection_key(),
            FIRST.get().to_be_bytes().to_vec(),
        )])?;
        let mut expected = 1u64;
        let mut audit = Audit::default();
        let image = &self.verification.image;
        while !audit.visit(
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
                        self.registration(graph, owner, cell, target, owner_seen)?
                    }
                    // The target row handles both roles, even for distinct names.
                    _ => return Ok(()),
                };
                if !batch.is_empty() {
                    expected = expected
                        .checked_add(batch.len() as u64)
                        .ok_or_else(|| corrupt("collection edit count overflow"))?;
                    scratch.stage(batch)?;
                }
                Ok(())
            },
        )? {}
        if audit.counts != self.audit.counts {
            return Err(corrupt("collection path observations changed"));
        }
        scratch.check(expected, visit)?;
        self.ready()?;
        Ok(true)
    }

    fn registration(
        &self,
        graph: &FrozenGraph,
        owner: ObjectId,
        cell: NonZeroU64,
        target: LocalNode,
        owner_seen: bool,
    ) -> Result<Vec<Change>, StoreError> {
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
        let held = current
            .directory
            .lookup(&cells::held_key(owner, cell), 0, budget)
            .outcome?;
        if held
            != (LookupProgress::TooWide {
                value_bytes: frame.held_width as u64,
            })
        {
            return Err(corrupt("registration held width changed"));
        }
        transition::active(
            owner,
            cell,
            &bytes,
            FIRST,
            |name| observed(graph, &self.marks, weak_identity(name)?.into()),
            owner_seen,
        )
    }
}

#[cfg(all(test, feature = "native-sqlite"))]
pub(crate) fn projected_edits(
    source: &impl super::InventoryReader,
    grant: super::Budget,
) -> Result<Vec<Change>, StoreError> {
    let scan = super::finish_fixture(source, grant)?;
    let mut rows = Vec::new();
    assert!(scan.rehearse(|edit| rows.push(edit))?);
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;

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
