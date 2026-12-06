//! Typed array-row authority supplied by a checked publication store.

use crate::Slot;

/// Admitted control information for one ordinary sparse Array. Arguments
/// objects remain in the ordinary bulk table. Page counts are the exact
/// projection of strong heap references in the committed item records.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct IndexedArrayHeader {
    pub owner: u32,
    pub length: u32,
    pub item_count: u32,
    pub attributed_count: u32,
    pub refs_by_page: Vec<(u32, u32)>,
}

/// Trusted adapter for a single record lease. Implementations must verify
/// the current base and the returned value under their selected profile.
/// A missing item is a hole. A missing owner, malformed row, or store
/// failure must use the managed store-fault path, never report a hole.
pub trait IndexedArraySource {
    fn item(&self, owner: u32, index: u32) -> Option<Slot>;
    fn items(&self, owner: u32) -> Vec<(u32, Slot)>;
    /// Canonical unchanged rows for a checkpoint holding the store's writer
    /// borrow. An adapter using this path must own the admitted baseline
    /// bytes. It cannot fault through the writer handle.
    fn snapshot_items(&self, owner: u32) -> Vec<(u32, Slot)>;
    fn corrupt(&self, owner: u32, reason: &'static str) -> !;
}
