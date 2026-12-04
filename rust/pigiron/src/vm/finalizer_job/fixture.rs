//! Unpublished fixture only. Isolate the independent eligibility history for
//! each attempt so a failed guest call cannot consume a cell in a later test.
use super::*;
use crate::store::{finalization_eligibility::history::History, Change};

#[derive(Clone, Default)]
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

impl<G: StoreGroup> CurrentIndex<G> for Index {
    fn collection(&self) -> Option<NonZeroU64> {
        self.history.collection()
    }

    fn first(&mut self, _: &mut G, through: Order) -> Result<Option<Cell>, StoreError> {
        Ok(self.history.next(None).filter(|cell| cell.order <= through))
    }

    fn next(&mut self, _: &mut G, range: OwnerRange) -> Result<Option<Cell>, StoreError> {
        self.owner_seeks += 1;
        Ok(self.history.next_owner(range))
    }

    fn consumed(&mut self, cell: Cell) -> Result<(), StoreError> {
        self.history.remove(cell)
    }
}
