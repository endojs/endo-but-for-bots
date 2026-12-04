//! Unpublished fixture only. Clone these two small ordered sets per attempt
//! so failed delivery state can never enter a later test invocation.
use std::{
    collections::BTreeSet,
    ops::Bound::{Excluded, Included},
};

use super::*;
use crate::store::{finalization_eligibility::records, Change, Space};

#[derive(Clone, Default)]
pub(super) struct Index {
    pub(super) owner_seeks: u64,
    vat: BTreeSet<(Order, NonZeroU64)>,
    owners: BTreeSet<(NonZeroU64, Order)>,
}

impl Index {
    pub(super) fn new(edits: &[Change]) -> Self {
        let mut index = Self::default();
        for edit in edits {
            let Change::Put(key, body) = edit else {
                continue;
            };
            if key.space != Space::Heap {
                continue;
            }
            match key.key.first() {
                Some(0x23) => {
                    let cell = records::decode_vat(key, body).unwrap();
                    assert!(index.vat.insert((cell.order, cell.owner)));
                }
                Some(0x24) => {
                    let cell = records::decode_owner(key, body).unwrap();
                    assert!(index.owners.insert((cell.owner, cell.order)));
                }
                _ => {}
            }
        }
        assert_eq!(index.vat.len(), index.owners.len());
        assert!(index
            .vat
            .iter()
            .all(|&(order, owner)| index.owners.contains(&(owner, order))));
        index
    }
}

impl<G: StoreGroup> CurrentIndex<G> for Index {
    fn first(&mut self, _: &mut G, through: Order) -> Result<Option<Cell>, StoreError> {
        Ok(self
            .vat
            .first()
            .filter(|(order, _)| *order <= through)
            .map(|&(order, owner)| Cell { order, owner }))
    }

    fn next(&mut self, _: &mut G, range: OwnerRange) -> Result<Option<Cell>, StoreError> {
        self.owner_seeks += 1;
        let start = match range.after {
            Some(after) => Excluded((range.owner, after)),
            None => Included((
                range.owner,
                Order {
                    clearing_input: NonZeroU64::MIN,
                    ordinal: NonZeroU64::MIN,
                },
            )),
        };
        let end = Included((range.owner, range.through));
        Ok(self
            .owners
            .range((start, end))
            .next()
            .map(|&(owner, order)| Cell { owner, order }))
    }

    fn consumed(&mut self, cell: Cell) -> Result<(), StoreError> {
        assert!(self.vat.remove(&(cell.order, cell.owner)));
        assert!(self.owners.remove(&(cell.owner, cell.order)));
        Ok(())
    }
}
