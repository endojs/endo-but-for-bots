//! Host ordering primitives for a certified cleanup eligibility view.
//!
//! The consumer opens the complete vat-wide view for admission, then seeks the
//! selected owner on the current delivery overlay. Both lookups must use their
//! ordered indexes and reject an unauthenticated or incomplete view. Persist the
//! returned continuation with consumption and index removal in the same delivery
//! transaction. A codec round trip supplies no authority to reopen a job.

pub use pigiron_finalization_eligibility_order::{Cell, Job, Order, OwnerRange, QueryError};

/// Local record codecs for the reserved native successor. These functions
/// neither admit a checkpoint nor establish eligibility or execution authority.
pub mod records;
#[cfg(test)]
mod records_tests;

mod locator;
pub use locator::{collection_key, inspect_locator, LocatorCompanions};

pub(crate) mod history;
pub(crate) mod transition;

#[cfg(any(test, feature = "native-finalization"))]
pub(crate) use locator::{inspect_admission, inspect_with, GroupReader};

/// The delivery's pending locators, shared by owner selection, consumption
/// and guest unregister. No pending state is supplied by the guest.
#[cfg(any(test, feature = "native-finalization"))]
pub(crate) trait CurrentIndex<G> {
    fn check_entry(&self, group: &G) -> Result<(), super::StoreError>;
    fn collection(
        &mut self,
        group: &mut G,
    ) -> Result<Option<core::num::NonZeroU64>, super::StoreError>;
    fn first(&mut self, group: &mut G, through: Order) -> Result<Option<Cell>, super::StoreError>;
    fn next(&mut self, group: &mut G, range: OwnerRange)
        -> Result<Option<Cell>, super::StoreError>;
    fn consumed(&mut self, group: &mut G, cell: Cell) -> Result<(), super::StoreError>;
}
