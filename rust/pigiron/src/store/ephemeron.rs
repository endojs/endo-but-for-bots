//! Indexed native sources and private scratch for the ephemeron fixed point.
//! A complete marker result describes the supplied graph. The caller must
//! separately authenticate the projection and all candidate identities.

use pigiron_ephemeron_mark::{mark_step, Binding, Cursor, Edit, EphemeronStore, Install, Update};
use std::collections::BTreeSet;

pub use super::mark_source::MarkSource;
use super::{problem, StoreError, StoreErrorKind};
pub use pigiron_ephemeron_mark::{
    Budget, Ephemeron, EphemeronId, MarkError, NodeId, Progress, SnapshotId, Step, Work,
    ADVANCING_BUDGET,
};

/// Immutable graph projection bound to one lineage, input view, classifier
/// and identifier assignment. Supply one strict successor in the guard's
/// incident range, indexing the row once for each distinct guard.
pub trait EphemeronSource: MarkSource {
    fn next_ephemeron(
        &mut self,
        guard: NodeId,
        after: Option<EphemeronId>,
    ) -> Result<Option<Ephemeron>, StoreError>;
}

/// Private, exclusively owned in-memory marking state. The snapshot must
/// uniquely name one immutable source projection and its identifier map.
/// Dropping this workspace discards all progress without editing the heap.
pub struct Workspace {
    snapshot: SnapshotId,
    cursor: Option<Cursor>,
    marked: BTreeSet<NodeId>,
    pending: BTreeSet<NodeId>,
}

impl Workspace {
    pub fn new(snapshot: SnapshotId) -> Self {
        Self {
            snapshot,
            cursor: None,
            marked: BTreeSet::new(),
            pending: BTreeSet::new(),
        }
    }

    /// Perform at most one atomic transition under the kernel's logical
    /// grant. Construction, validation and native storage work are separate.
    pub fn step(
        &mut self,
        expected: SnapshotId,
        source: &mut impl EphemeronSource,
        budget: Budget,
    ) -> Step<StoreError> {
        mark_step(
            expected,
            &mut Adapter {
                workspace: self,
                source,
                observed: None,
            },
            budget,
        )
    }

    /// The caller must first establish that the node belongs to this
    /// snapshot. A mark result alone cannot establish heap reachability.
    pub fn membership(
        &self,
        expected: SnapshotId,
        node: NodeId,
    ) -> Result<Option<bool>, StoreError> {
        if self.snapshot != expected {
            return Err(problem(
                StoreErrorKind::Stale,
                "ephemeron workspace snapshot mismatch",
            ));
        }
        Ok((self.cursor == Some(Cursor::Complete)).then(|| self.marked.contains(&node)))
    }

    pub(super) fn contains(&self, node: NodeId) -> bool {
        self.marked.contains(&node)
    }

    pub(super) fn complete(&self) -> bool {
        self.cursor == Some(Cursor::Complete)
    }
}

struct Adapter<'a, S> {
    workspace: &'a mut Workspace,
    source: &'a mut S,
    observed: Option<Option<Cursor>>,
}

impl<S: EphemeronSource> EphemeronStore for Adapter<'_, S> {
    type Error = StoreError;

    fn binding(&mut self) -> Result<Binding, StoreError> {
        Ok(Binding {
            source: self.source.snapshot(),
            scratch: self.workspace.snapshot,
        })
    }

    fn cursor(&mut self) -> Result<Option<Cursor>, StoreError> {
        let cursor = self.workspace.cursor;
        self.observed = Some(cursor);
        Ok(cursor)
    }

    fn next_root(&mut self, after: Option<NodeId>) -> Result<Option<NodeId>, StoreError> {
        self.source.next_root(after)
    }

    fn next_edge(
        &mut self,
        source: NodeId,
        after: Option<NodeId>,
    ) -> Result<Option<NodeId>, StoreError> {
        self.source.next_edge(source, after)
    }

    fn next_ephemeron(
        &mut self,
        guard: NodeId,
        after: Option<EphemeronId>,
    ) -> Result<Option<Ephemeron>, StoreError> {
        self.source.next_ephemeron(guard, after)
    }

    fn is_marked(&mut self, node: NodeId) -> Result<bool, StoreError> {
        Ok(self.workspace.marked.contains(&node))
    }

    fn first_pending(&mut self) -> Result<Option<NodeId>, StoreError> {
        Ok(self.workspace.pending.first().copied())
    }

    fn install(&mut self, expected: SnapshotId, update: Update) -> Result<Install, StoreError> {
        let workspace = &mut self.workspace;
        if expected != workspace.snapshot
            || expected != self.source.snapshot()
            || Some(workspace.cursor) != self.observed
        {
            return Ok(Install::Stale);
        }
        // Exclusive borrow. Check every fallible condition before the
        // first change, then install the sets and cursor together.
        match update.edit {
            Edit::None => (),
            Edit::Discover(node) => {
                if workspace.marked.contains(&node) || workspace.pending.contains(&node) {
                    return Err(problem(
                        StoreErrorKind::Corrupt,
                        "duplicate ephemeron discovery",
                    ));
                }
                workspace.marked.insert(node);
                workspace.pending.insert(node);
            }
            Edit::RemovePending(node) => {
                if !workspace.pending.remove(&node) {
                    return Err(problem(
                        StoreErrorKind::Corrupt,
                        "missing pending ephemeron node",
                    ));
                }
            }
        }
        workspace.cursor = Some(update.cursor);
        Ok(Install::Applied)
    }
}

#[cfg(test)]
mod tests;
