//! In-memory ephemeron workspace over one supplied, frozen diagnostic graph.
//!
//! A caller must verify the presence and meaning of every source fact before
//! building a complete projection. This module computes only the closure of
//! the supplied graph. Construction and verification are separate from the
//! generated marker's per-step budget.

use std::{
    collections::{BTreeMap, BTreeSet},
    ops::Bound::{Excluded, Included, Unbounded},
};

use pigiron_ephemeron_mark::{
    mark_step, Binding, Cursor, Edit, Ephemeron, EphemeronId, EphemeronStore, Install, NodeId,
    SnapshotId, Step, Update,
};

use super::{problem, Budget, LocalNode, StoreError, StoreErrorKind, Work};
use crate::heap::{DynamicSymbolId, ObjectId};

const NODE_FIRST: NodeId = NodeId([0; 32]);
const NODE_LAST: NodeId = NodeId([u8::MAX; 32]);
const EPHEMERON_FIRST: EphemeronId = EphemeronId([0; 32]);
const EPHEMERON_LAST: EphemeronId = EphemeronId([u8::MAX; 32]);

// This value is private to one call of the generated kernel. It cannot
// authenticate a graph or workspace. The immutable graph borrow and private
// workspace state provide those bindings without a reusable token.
const KERNEL_BINDING: SnapshotId = SnapshotId([0; 32]);

#[derive(Default)]
pub(crate) struct GraphBuilder {
    graph: FrozenGraph,
}

#[derive(Default)]
pub(crate) struct FrozenGraph {
    identifiers: BTreeMap<LocalNode, NodeId>,
    nodes: Vec<LocalNode>,
    roots: BTreeSet<NodeId>,
    strong: BTreeSet<(NodeId, NodeId)>,
    incidence: BTreeMap<(NodeId, EphemeronId), Ephemeron>,
}

impl GraphBuilder {
    pub(crate) fn add_node(&mut self, node: LocalNode) -> Result<(), StoreError> {
        self.intern(node)?;
        Ok(())
    }

    pub(crate) fn add_root(&mut self, node: LocalNode) -> Result<(), StoreError> {
        let id = self.intern(node)?;
        self.graph.roots.insert(id);
        Ok(())
    }

    pub(crate) fn add_strong(&mut self, from: LocalNode, to: LocalNode) -> Result<(), StoreError> {
        let source = self.intern(from)?;
        let target = self.intern(to)?;
        self.graph.strong.insert((source, target));
        Ok(())
    }

    pub(crate) fn add_ephemeron(
        &mut self,
        owner: LocalNode,
        key: LocalNode,
        value: LocalNode,
    ) -> Result<(), StoreError> {
        let owner = self.intern(owner)?;
        let key = self.intern(key)?;
        let value = self.intern(value)?;
        let id = incidence_id(owner, key, value);
        let row = Ephemeron {
            id,
            owner,
            key,
            value,
        };
        self.graph.incidence.insert((owner, id), row);
        if key != owner {
            self.graph.incidence.insert((key, id), row);
        }
        Ok(())
    }

    /// Seek one mentioned guest object, including unmarked nodes.
    pub(crate) fn next_object(&self, after: Option<ObjectId>) -> Option<ObjectId> {
        let start = after.map_or_else(
            || Included(LocalNode::Object(ObjectId::from_bytes([0; 8]))),
            |id| Excluded(LocalNode::Object(id)),
        );
        let end = Included(LocalNode::Object(ObjectId::from_bytes([u8::MAX; 8])));
        self.graph
            .identifiers
            .range((start, end))
            .next()
            .and_then(|(node, _)| match *node {
                LocalNode::Object(id) => Some(id),
                _ => None,
            })
    }

    /// Seek one mentioned dynamic Symbol, including nodes that remain
    /// unmarked. Other identity namespaces do not enter this range.
    pub(crate) fn next_symbol(&self, after: Option<DynamicSymbolId>) -> Option<DynamicSymbolId> {
        let start = after.map_or_else(
            || Included(LocalNode::DynamicSymbol(DynamicSymbolId::new(1).unwrap())),
            |id| Excluded(LocalNode::DynamicSymbol(id)),
        );
        let end = Included(LocalNode::DynamicSymbol(
            DynamicSymbolId::new(u64::MAX).unwrap(),
        ));
        self.graph
            .identifiers
            .range((start, end))
            .next()
            .and_then(|(node, _)| match *node {
                LocalNode::DynamicSymbol(id) => Some(id),
                _ => None,
            })
    }

    pub(crate) fn freeze(self) -> FrozenGraph {
        self.graph
    }

    fn intern(&mut self, node: LocalNode) -> Result<NodeId, StoreError> {
        let incompatible = match node {
            LocalNode::Object(id) => Some(LocalNode::InternalHandler(id)),
            LocalNode::InternalHandler(id) => Some(LocalNode::Object(id)),
            _ => None,
        };
        if incompatible.is_some_and(|id| self.graph.identifiers.contains_key(&id)) {
            return Err(problem(
                StoreErrorKind::Corrupt,
                "guest reference to private handler",
            ));
        }
        if let Some(id) = self.graph.identifiers.get(&node) {
            return Ok(*id);
        }
        let ordinal = u64::try_from(self.graph.nodes.len())
            .ok()
            .and_then(|length| length.checked_add(1))
            .ok_or_else(|| {
                problem(
                    StoreErrorKind::Storage,
                    "diagnostic node ordinals exhausted",
                )
            })?;
        let mut id = NODE_FIRST;
        id.0[24..].copy_from_slice(&ordinal.to_be_bytes());
        self.graph.nodes.push(node);
        self.graph.identifiers.insert(node, id);
        Ok(id)
    }
}

fn incidence_id(owner: NodeId, key: NodeId, value: NodeId) -> EphemeronId {
    // Each interned ID is a unique 64-bit ordinal in its low eight bytes.
    // The full ordered triple fits without hashing or loss of identity.
    let mut id = EPHEMERON_FIRST;
    id.0[8..16].copy_from_slice(&owner.0[24..]);
    id.0[16..24].copy_from_slice(&key.0[24..]);
    id.0[24..].copy_from_slice(&value.0[24..]);
    id
}

impl FrozenGraph {
    pub(crate) fn start(&self) -> MarkWorkspace<'_> {
        MarkWorkspace {
            graph: self,
            cursor: None,
            marked: BTreeSet::new(),
            pending: BTreeSet::new(),
        }
    }

    fn index_of_id(&self, id: NodeId) -> Option<usize> {
        let mut ordinal = [0; 8];
        ordinal.copy_from_slice(&id.0[24..]);
        let index = u64::from_be_bytes(ordinal).checked_sub(1)?;
        if id.0[..24] != [0; 24] {
            return None;
        }
        let index = usize::try_from(index).ok()?;
        (index < self.nodes.len()).then_some(index)
    }
}

pub(crate) struct MarkWorkspace<'graph> {
    graph: &'graph FrozenGraph,
    cursor: Option<Cursor>,
    marked: BTreeSet<NodeId>,
    pending: BTreeSet<NodeId>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Probe {
    Deferred,
    Incomplete,
    Unknown,
    Marked,
    Unmarked,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct ProbeStep {
    pub(crate) outcome: Probe,
    pub(crate) work: Work,
}

impl MarkWorkspace<'_> {
    pub(crate) fn step(&mut self, budget: Budget) -> Step<StoreError> {
        mark_step(
            KERNEL_BINDING,
            &mut Adapter {
                workspace: self,
                observed_cursor: None,
            },
            budget,
        )
    }

    /// Only an interned node can receive a result, and only after closure.
    /// The result describes the frozen diagnostic graph used by this workspace.
    pub(crate) fn probe(&self, node: LocalNode, budget: Budget) -> ProbeStep {
        let work = Work {
            // Completion, typed name to ID, exact mark status.
            record_operations: 3,
            logical_bytes: 1 + node_width(node) + 2 * 32,
        };
        if budget.record_operations < work.record_operations
            || budget.logical_bytes < work.logical_bytes
        {
            return ProbeStep {
                outcome: Probe::Deferred,
                work: Work::default(),
            };
        }
        let outcome = if self.cursor != Some(Cursor::Complete) {
            Probe::Incomplete
        } else if let Some(id) = self.graph.identifiers.get(&node) {
            if self.marked.contains(id) {
                Probe::Marked
            } else {
                Probe::Unmarked
            }
        } else {
            Probe::Unknown
        };
        ProbeStep { outcome, work }
    }
}

fn node_width(node: LocalNode) -> u64 {
    let payload = match node {
        LocalNode::Object(_)
        | LocalNode::DynamicSymbol(_)
        | LocalNode::Compartment(_)
        | LocalNode::PromiseAll(_)
        | LocalNode::PromiseCombinator(_)
        | LocalNode::AsyncGeneratorDrain(_)
        | LocalNode::InternalHandler(_)
        | LocalNode::PromiseValue(_)
        | LocalNode::PromiseCapability(_)
        | LocalNode::PromiseScript(_)
        | LocalNode::ResolverGate(_)
        | LocalNode::Continuation(_)
        | LocalNode::ForInEnumeration(_)
        | LocalNode::SpreadBuilder(_) => 8,
        LocalNode::ByteOut { .. } => 12,
        LocalNode::Artifact(_) => 32,
        LocalNode::WellKnownSymbol(name) | LocalNode::Intrinsic(name) => name.len() as u64,
    };
    1 + payload
}

struct Adapter<'step, 'graph> {
    workspace: &'step mut MarkWorkspace<'graph>,
    observed_cursor: Option<Option<Cursor>>,
}

impl EphemeronStore for Adapter<'_, '_> {
    type Error = StoreError;

    fn binding(&mut self) -> Result<Binding, StoreError> {
        Ok(Binding {
            source: KERNEL_BINDING,
            scratch: KERNEL_BINDING,
        })
    }

    fn cursor(&mut self) -> Result<Option<Cursor>, StoreError> {
        let cursor = self.workspace.cursor;
        self.observed_cursor = Some(cursor);
        Ok(cursor)
    }

    fn next_root(&mut self, after: Option<NodeId>) -> Result<Option<NodeId>, StoreError> {
        Ok(self
            .workspace
            .graph
            .roots
            .range((after.map_or(Unbounded, Excluded), Unbounded))
            .next()
            .copied())
    }

    fn next_edge(
        &mut self,
        source: NodeId,
        after: Option<NodeId>,
    ) -> Result<Option<NodeId>, StoreError> {
        let start = after.map_or(Included((source, NODE_FIRST)), |id| Excluded((source, id)));
        Ok(self
            .workspace
            .graph
            .strong
            .range((start, Included((source, NODE_LAST))))
            .next()
            .map(|(_, target)| *target))
    }

    fn next_ephemeron(
        &mut self,
        guard: NodeId,
        after: Option<EphemeronId>,
    ) -> Result<Option<Ephemeron>, StoreError> {
        let start = after.map_or(Included((guard, EPHEMERON_FIRST)), |id| {
            Excluded((guard, id))
        });
        Ok(self
            .workspace
            .graph
            .incidence
            .range((start, Included((guard, EPHEMERON_LAST))))
            .next()
            .map(|(_, row)| *row))
    }

    fn is_marked(&mut self, node: NodeId) -> Result<bool, StoreError> {
        Ok(self.workspace.marked.contains(&node))
    }

    fn first_pending(&mut self) -> Result<Option<NodeId>, StoreError> {
        Ok(self.workspace.pending.first().copied())
    }

    fn install(&mut self, expected: SnapshotId, update: Update) -> Result<Install, StoreError> {
        let workspace = &mut self.workspace;
        if expected != KERNEL_BINDING || Some(workspace.cursor) != self.observed_cursor {
            return Ok(Install::Stale);
        }
        // Validate before any changes. The sets and cursor are exclusively
        // borrowed and have no fallible storage operation after the checks.
        match update.edit {
            Edit::None => (),
            Edit::Discover(node) => {
                if workspace.graph.index_of_id(node).is_none() || !workspace.marked.insert(node) {
                    return Err(corrupt("invalid diagnostic mark discovery"));
                }
                workspace.pending.insert(node);
            }
            Edit::RemovePending(node) => {
                if !workspace.pending.remove(&node) {
                    return Err(corrupt("missing diagnostic pending node"));
                }
            }
        }
        workspace.cursor = Some(update.cursor);
        Ok(Install::Applied)
    }
}

fn corrupt(message: &str) -> StoreError {
    problem(StoreErrorKind::Corrupt, message)
}

#[cfg(test)]
mod tests;
