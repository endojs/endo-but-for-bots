//! Independent pending eligibility derived from verified collection edits.
//! The caller binds this history to a writer and authenticates the edits and
//! the candidate image. These indexes convey no source or selection authority.

#[cfg(any(test, feature = "native-finalization"))]
mod indexed;

use core::{num::NonZeroU64, ops::Bound};
use std::collections::{BTreeMap, BTreeSet};

#[cfg(any(test, feature = "native-finalization"))]
use super::OwnerRange;
use super::{collection_key, records, Cell, Order};
use crate::store::{problem, Change, PointKey, Space, StoreError, StoreErrorKind};

/// Each handle reads a single, stable history throughout verification.
/// SQLite borrows the caller's transaction for the lifetime of the scan.
pub(crate) trait HistoryView {
    fn last_collection(&self) -> Result<Option<NonZeroU64>, StoreError>;
    fn next_pending(&self, after: Option<Order>) -> Result<Option<Cell>, StoreError>;
}

impl HistoryView for History {
    fn last_collection(&self) -> Result<Option<NonZeroU64>, StoreError> {
        Ok(self.collection())
    }

    fn next_pending(&self, after: Option<Order>) -> Result<Option<Cell>, StoreError> {
        Ok(self.next(after))
    }
}

#[derive(Default)]
pub(crate) struct History {
    collection: Option<NonZeroU64>,
    by_ordinal: BTreeMap<NonZeroU64, Cell>,
    by_order: BTreeMap<Order, NonZeroU64>,
    by_owner: BTreeSet<(NonZeroU64, Order)>,
}

/// Inverse of the sealed history edits in one unpublished group.
/// The caller keeps it paired with the same history until rollback or commit.
#[derive(Default)]
pub(crate) struct Undo {
    // None means that no collection has been sealed in the group yet.
    collection: Option<Option<NonZeroU64>>,
    // Only ordinals whose current locator differs from the group base.
    prior: BTreeMap<NonZeroU64, Option<Cell>>,
}

impl Undo {
    fn record(&mut self, edit: Edit) {
        let ordinal = edit.cell().order.ordinal;
        let (before, after) = match edit {
            Edit::Put(cell) => (None, Some(cell)),
            Edit::Delete(cell) => (Some(cell), None),
        };
        if *self.prior.entry(ordinal).or_insert(before) == after {
            self.prior.remove(&ordinal);
        }
    }

    #[cfg(any(test, feature = "native-finalization"))]
    pub(crate) fn changed_cells<'a>(
        &'a self,
        history: &'a History,
    ) -> impl Iterator<Item = Cell> + 'a {
        self.prior
            .iter()
            .filter_map(|(&ordinal, &prior)| prior.or_else(|| history.pending(ordinal)))
    }

    #[cfg(any(test, feature = "native-finalization"))]
    pub(crate) fn rollback(self, history: &mut History) {
        for (ordinal, prior) in self.prior {
            if let Some(&current) = history.by_ordinal.get(&ordinal) {
                history.delete(current);
            }
            if let Some(prior) = prior {
                history.insert(prior);
            }
        }
        if let Some(collection) = self.collection {
            history.collection = collection;
        }
    }
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum Edit {
    Put(Cell),
    Delete(Cell),
}

impl Edit {
    fn cell(self) -> Cell {
        match self {
            Self::Put(cell) | Self::Delete(cell) => cell,
        }
    }
}

#[derive(Default)]
struct Pair {
    vat: Option<Edit>,
    owner: Option<Edit>,
}

impl History {
    #[cfg(any(test, feature = "native-finalization"))]
    pub(crate) fn pending(&self, ordinal: NonZeroU64) -> Option<Cell> {
        self.by_ordinal.get(&ordinal).copied()
    }

    pub(crate) fn collection(&self) -> Option<NonZeroU64> {
        self.collection
    }

    pub(crate) fn next(&self, after: Option<Order>) -> Option<Cell> {
        let lower = after.map_or(Bound::Unbounded, Bound::Excluded);
        self.by_order
            .range((lower, Bound::Unbounded))
            .next()
            .map(|(&order, &owner)| Cell { owner, order })
    }

    #[cfg(any(test, feature = "native-finalization"))]
    pub(crate) fn next_owner(&self, range: OwnerRange) -> Option<Cell> {
        let OwnerRange {
            owner,
            after,
            through,
        } = range;
        if after.is_some_and(|after| after >= through) {
            return None;
        }
        let lower = match after {
            Some(after) => Bound::Excluded((owner, after)),
            None => Bound::Included((
                owner,
                Order {
                    clearing_input: NonZeroU64::MIN,
                    ordinal: NonZeroU64::MIN,
                },
            )),
        };
        self.by_owner
            .range((lower, Bound::Included((owner, through))))
            .next()
            .map(|&(_, order)| Cell { owner, order })
    }

    pub(crate) fn apply_collection(
        &mut self,
        changes: impl IntoIterator<Item = Change>,
    ) -> Result<(), StoreError> {
        self.apply_collection_fallible(changes.into_iter().map(Ok))
    }

    pub(crate) fn apply_collection_fallible(
        &mut self,
        changes: impl IntoIterator<Item = Result<Change, StoreError>>,
    ) -> Result<(), StoreError> {
        self.apply_collection_inner(changes, None)
    }

    #[cfg(test)]
    pub(crate) fn apply_collection_recording(
        &mut self,
        changes: impl IntoIterator<Item = Result<Change, StoreError>>,
        undo: &mut Undo,
    ) -> Result<(), StoreError> {
        self.apply_collection_inner(changes, Some(undo))
    }

    fn apply_collection_inner(
        &mut self,
        changes: impl IntoIterator<Item = Result<Change, StoreError>>,
        undo: Option<&mut Undo>,
    ) -> Result<(), StoreError> {
        let next = self
            .collection
            .map_or(Some(NonZeroU64::MIN), |last| last.checked_add(1))
            .ok_or_else(|| corrupt("eligibility history collection ordinal exhausted"))?;
        let mut previous: Option<PointKey> = None;
        let mut saw_collection = false;
        let mut pairs: BTreeMap<NonZeroU64, Pair> = BTreeMap::new();
        let ordinal_key = collection_key();
        for change in changes {
            let (key, body) = match change? {
                Change::Put(key, bytes) => (key, Some(bytes)),
                Change::Delete(key) => (key, None),
            };
            if previous.as_ref().is_some_and(|prior| prior >= &key) {
                return Err(corrupt("collection history edits are not strictly ordered"));
            }

            if key == ordinal_key {
                if body.as_deref() != Some(next.get().to_be_bytes().as_slice()) {
                    return Err(corrupt("wrong ordinal edit for collection history"));
                }
                saw_collection = true;
            } else if key.space == Space::Heap {
                match key.key.first() {
                    Some(0x23) => {
                        let edit = match body {
                            Some(ref body) => Edit::Put(records::decode_vat(&key, body)?),
                            None => Edit::Delete(self.vat_deletion(&key)?),
                        };
                        let pair = pairs.entry(edit.cell().order.ordinal).or_default();
                        if pair.vat.replace(edit).is_some() {
                            return Err(corrupt("duplicate vat edits for registration ordinal"));
                        }
                    }
                    Some(0x24) => {
                        let edit = match body {
                            Some(ref body) => Edit::Put(records::decode_owner(&key, body)?),
                            None => Edit::Delete(records::decode_owner(&key, &[1])?),
                        };
                        let pair = pairs.entry(edit.cell().order.ordinal).or_default();
                        if pair.owner.replace(edit).is_some() {
                            return Err(corrupt("duplicate owner edits for registration ordinal"));
                        }
                    }
                    _ => {}
                }
            }
            previous = Some(key);
        }
        if !saw_collection {
            return Err(corrupt(
                "missing collection ordinal edit for eligibility history",
            ));
        }

        // Validate all edits against the old history before mutating either
        // index. The auxiliary map holds only changed registration ordinals.
        let mut verified = Vec::with_capacity(pairs.len());
        for (ordinal, pair) in pairs {
            let Some(edit) = pair.vat.filter(|edit| Some(*edit) == pair.owner) else {
                return Err(corrupt("unpaired or crossed eligibility history edits"));
            };
            match edit {
                Edit::Put(cell) => {
                    if cell.order.clearing_input != next
                        || self.by_ordinal.contains_key(&ordinal)
                        || self.by_order.contains_key(&cell.order)
                    {
                        return Err(corrupt(
                            "eligibility edit rewrites a prior order or ordinal",
                        ));
                    }
                }
                Edit::Delete(cell) => self.require(cell)?,
            }
            verified.push(edit);
        }
        if let Some(undo) = undo {
            undo.collection.get_or_insert(self.collection);
            for &edit in &verified {
                undo.record(edit);
            }
        }
        for edit in verified {
            match edit {
                Edit::Put(cell) => self.insert(cell),
                Edit::Delete(cell) => self.delete(cell),
            }
        }
        self.collection = Some(next);
        Ok(())
    }

    #[cfg(any(test, feature = "native-finalization"))]
    fn remove(&mut self, cell: Cell) -> Result<(), StoreError> {
        self.require(cell)?;
        self.delete(cell);
        Ok(())
    }

    fn vat_deletion(&self, key: &PointKey) -> Result<Cell, StoreError> {
        let order = Order::decode(&key.key[1..])
            .ok_or_else(|| corrupt("invalid vat cleanup eligibility deletion key"))?;
        let owner = *self
            .by_order
            .get(&order)
            .ok_or_else(|| corrupt("vat deletion has no exact prior eligibility"))?;
        Ok(Cell { owner, order })
    }

    fn require(&self, cell: Cell) -> Result<(), StoreError> {
        if self.by_ordinal.get(&cell.order.ordinal) != Some(&cell)
            || self.by_order.get(&cell.order) != Some(&cell.owner)
            || !self.by_owner.contains(&(cell.owner, cell.order))
        {
            return Err(corrupt("eligibility deletion has no exact prior locator"));
        }
        Ok(())
    }

    fn insert(&mut self, cell: Cell) {
        self.by_ordinal.insert(cell.order.ordinal, cell);
        self.by_order.insert(cell.order, cell.owner);
        self.by_owner.insert((cell.owner, cell.order));
    }

    fn delete(&mut self, cell: Cell) {
        self.by_ordinal.remove(&cell.order.ordinal);
        self.by_order.remove(&cell.order);
        self.by_owner.remove(&(cell.owner, cell.order));
    }
}

fn corrupt(reason: &'static str) -> StoreError {
    problem(StoreErrorKind::Corrupt, reason)
}

/// Cleanup cannot issue a collection or add eligible cells. Exclusive access
/// therefore makes the removed locators a complete undo log for this attempt.
#[cfg(any(test, feature = "native-finalization"))]
pub(crate) struct Removals<'a> {
    history: &'a mut History,
    removed: Vec<Cell>,
}

#[cfg(any(test, feature = "native-finalization"))]
impl<'a> Removals<'a> {
    pub(crate) fn begin(history: &'a mut History) -> Self {
        Self {
            history,
            removed: Vec::new(),
        }
    }

    pub(crate) fn current(&self) -> &History {
        self.history
    }

    pub(crate) fn remove(&mut self, cell: Cell) -> Result<(), StoreError> {
        self.history.remove(cell)?;
        self.removed.push(cell);
        Ok(())
    }

    #[cfg(test)]
    fn seal(mut self) {
        self.removed.clear();
    }

    pub(crate) fn seal_into(mut self, undo: &mut Undo) {
        for cell in self.removed.drain(..) {
            undo.record(Edit::Delete(cell));
        }
    }
}

#[cfg(any(test, feature = "native-finalization"))]
impl Drop for Removals<'_> {
    fn drop(&mut self) {
        for cell in self.removed.drain(..) {
            self.history.insert(cell);
        }
    }
}

#[cfg(test)]
mod tests;
