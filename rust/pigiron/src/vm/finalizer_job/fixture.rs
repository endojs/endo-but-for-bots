//! Unpublished fixture only. Isolate the independent eligibility history for
//! each attempt so a failed guest call cannot consume a cell in a later test.
use super::*;
use crate::store::{
    finalization_eligibility::{
        history::{History, Removals},
        Cell, OwnerRange,
    },
    Change,
};

#[derive(Default)]
pub(super) struct Index {
    pub(super) owner_seeks: u64,
    history: History,
}

impl Index {
    pub(super) fn new(edits: &[Change]) -> Self {
        let mut index = Self::default();
        index
            .history
            .apply_collection(edits.iter().cloned())
            .unwrap();
        index
    }
}

pub(super) struct Attempt<'a> {
    removals: Removals<'a>,
    owner_seeks: u64,
}

impl Index {
    pub(super) fn begin(&mut self) -> Attempt<'_> {
        Attempt {
            removals: Removals::begin(&mut self.history),
            owner_seeks: self.owner_seeks,
        }
    }
}

impl Attempt<'_> {
    pub(super) fn seal(self) -> u64 {
        self.removals.seal();
        self.owner_seeks
    }
}

impl<G: StoreGroup> CurrentIndex<G> for Attempt<'_> {
    fn collection(&mut self, _: &mut G) -> Result<Option<NonZeroU64>, StoreError> {
        Ok(self.removals.current().collection())
    }

    fn first(&mut self, _: &mut G, through: Order) -> Result<Option<Cell>, StoreError> {
        Ok(self
            .removals
            .current()
            .next(None)
            .filter(|cell| cell.order <= through))
    }

    fn next(&mut self, _: &mut G, range: OwnerRange) -> Result<Option<Cell>, StoreError> {
        self.owner_seeks += 1;
        Ok(self.removals.current().next_owner(range))
    }

    fn consumed(&mut self, _: &mut G, cell: Cell) -> Result<(), StoreError> {
        self.removals.remove(cell)
    }
}
