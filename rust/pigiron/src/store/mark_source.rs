use super::StoreError;
use pigiron_strong_mark::{NodeId, SnapshotId};

/// Trusted ordered projection of one immutable source snapshot.
///
/// Identifiers must be injective. Successor methods return the least identifier
/// strictly greater than the bound, or the first identifier when it is absent.
/// Exhaustion is exact. The token must uniquely name the lineage and exact head.
pub trait MarkSource {
    fn snapshot(&self) -> SnapshotId;
    fn next_root(&mut self, after: Option<NodeId>) -> Result<Option<NodeId>, StoreError>;
    fn next_edge(
        &mut self,
        source: NodeId,
        after: Option<NodeId>,
    ) -> Result<Option<NodeId>, StoreError>;
}
