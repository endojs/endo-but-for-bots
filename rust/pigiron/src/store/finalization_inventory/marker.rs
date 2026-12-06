//! Typed projection with memory or SQLite indexes over supplied facts.
//!
//! A caller must verify the presence and meaning of every source fact before
//! building a complete projection. This module computes only the closure of
//! the supplied graph. Construction and verification are separate from the
//! generated marker's per-step budget.

use std::{
    collections::{BTreeMap, BTreeSet},
    num::NonZeroU64,
    ops::Bound::{Excluded, Included, Unbounded},
};

use crate::store::ephemeron::{
    Ephemeron, EphemeronId, EphemeronSource, MarkSource, NodeId, SnapshotId, Step, Workspace,
};

use super::{corrupt, fuel::Fuel, problem, Budget, LocalNode, StoreError, StoreErrorKind, Work};
use crate::heap::{DynamicSymbolId, ObjectId};

const NODE_FIRST: NodeId = NodeId([0; 32]);
const NODE_LAST: NodeId = NodeId([u8::MAX; 32]);
const EPHEMERON_FIRST: EphemeronId = EphemeronId([0; 32]);
const EPHEMERON_LAST: EphemeronId = EphemeronId([u8::MAX; 32]);

#[derive(Default)]
struct Names {
    identifiers: BTreeMap<LocalNode, NodeId>,
    nodes: BTreeMap<NodeId, LocalNode>,
}

#[derive(Default)]
struct Memory {
    roots: BTreeSet<NodeId>,
    strong: BTreeSet<(NodeId, NodeId)>,
    incidence: BTreeMap<(NodeId, EphemeronId), Ephemeron>,
    weak: BTreeSet<(NodeId, [u8; 17])>,
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) enum WeakLocator {
    Map(ObjectId),
    Set(ObjectId),
    Target(ObjectId, NonZeroU64),
    Token(ObjectId, NonZeroU64),
}

impl WeakLocator {
    fn parts(self) -> (u8, ObjectId, u64) {
        match self {
            Self::Map(owner) => (0, owner, 0),
            Self::Set(owner) => (1, owner, 0),
            Self::Target(owner, cell) => (2, owner, cell.get()),
            Self::Token(owner, cell) => (3, owner, cell.get()),
        }
    }

    fn owner(self) -> ObjectId {
        self.parts().1
    }

    fn encode(self) -> [u8; 17] {
        let (role, owner, cell) = self.parts();
        let mut bytes = [role; 17];
        bytes[1..9].copy_from_slice(&owner.to_bytes());
        bytes[9..].copy_from_slice(&cell.to_be_bytes());
        bytes
    }

    fn decode(bytes: [u8; 17]) -> Result<Self, StoreError> {
        let owner = ObjectId::read(&bytes[1..9])?;
        let cell = u64::from_be_bytes(
            bytes[9..]
                .try_into()
                .map_err(|_| corrupt("invalid weak locator ordinal"))?,
        );
        match (bytes[0], NonZeroU64::new(cell)) {
            (0, None) => Ok(Self::Map(owner)),
            (1, None) => Ok(Self::Set(owner)),
            (2, Some(cell)) => Ok(Self::Target(owner, cell)),
            (3, Some(cell)) => Ok(Self::Token(owner, cell)),
            _ => Err(corrupt("invalid weak locator role or ordinal")),
        }
    }
}

pub(crate) fn is_weak_endpoint(node: LocalNode) -> bool {
    match node {
        LocalNode::Object(id) | LocalNode::ByteOut { authority: id, .. } => id.nonzero().is_some(),
        LocalNode::DynamicSymbol(_) | LocalNode::WellKnownSymbol(_) | LocalNode::Intrinsic(_) => {
            true
        }
        _ => false,
    }
}

enum Building {
    Memory(Memory),
    #[cfg(feature = "native-sqlite")]
    Sqlite(Box<crate::sqlite::ephemeron_graph::GraphBuilder>),
}

enum Index {
    Memory(Memory),
    #[cfg(feature = "native-sqlite")]
    Sqlite(Box<crate::sqlite::ephemeron_graph::FrozenGraph>),
}

/// Interns typed names in order of first appearance. Rebuilding a snapshot
/// requires the same ordered input and classifier. A WeakMap has at most one
/// active entry per owner/key pair. Any rejected fact invalidates this build.
pub struct GraphBuilder {
    snapshot: SnapshotId,
    names: Names,
    index: Building,
    invalid: Option<StoreError>,
    fuel: Fuel,
}

/// Immutable index over a supplied projection. Reuse a snapshot token only
/// for an identical source with exactly the same assignment of identifiers.
pub struct FrozenGraph {
    snapshot: SnapshotId,
    names: Names,
    index: Index,
}

#[cfg(test)]
impl Default for GraphBuilder {
    fn default() -> Self {
        // Each fixture owns its private workspace and never remounts it.
        Self::new(SnapshotId([0; 32]))
    }
}

impl GraphBuilder {
    pub fn new(snapshot: SnapshotId) -> Self {
        Self {
            snapshot,
            names: Names::default(),
            index: Building::Memory(Memory::default()),
            invalid: None,
            fuel: Fuel::default(),
        }
    }

    pub(crate) fn set_fuel(&mut self, fuel: Fuel) {
        self.fuel = fuel;
    }

    /// Store roots, edges and conditional incidence in a private SQLite
    /// database. The typed name maps stay in memory for this projection.
    #[cfg(feature = "native-sqlite")]
    pub fn sqlite(snapshot: SnapshotId) -> Result<Self, StoreError> {
        Ok(Self {
            index: Building::Sqlite(Box::new(crate::sqlite::ephemeron_graph::GraphBuilder::new(
                snapshot,
            )?)),
            ..Self::new(snapshot)
        })
    }

    // req: CLEANUP69-FUEL-1
    fn stage(
        &mut self,
        insert: impl FnOnce(&mut Names, &mut Building) -> Result<(), StoreError>,
    ) -> Result<(), StoreError> {
        if let Some(error) = &self.invalid {
            return Err(error.clone());
        }
        // One typed fact may fan out to multiple private index rows.
        self.fuel
            .unit()
            .and_then(|()| insert(&mut self.names, &mut self.index))
            .inspect_err(|error| self.invalid = Some(error.clone()))
    }

    pub fn add_node(&mut self, node: LocalNode) -> Result<(), StoreError> {
        self.stage(|names, _| names.intern(node).map(|_| ()))
    }

    pub fn add_root(&mut self, node: LocalNode) -> Result<(), StoreError> {
        self.stage(|names, index| {
            let id = names.intern(node)?;
            match index {
                Building::Memory(memory) => {
                    memory.roots.insert(id);
                    Ok(())
                }
                #[cfg(feature = "native-sqlite")]
                Building::Sqlite(sql) => sql.add_root(id),
            }
        })
    }

    pub fn add_strong(&mut self, from: LocalNode, to: LocalNode) -> Result<(), StoreError> {
        self.stage(|names, index| {
            let source = names.intern(from)?;
            let target = names.intern(to)?;
            match index {
                Building::Memory(memory) => {
                    memory.strong.insert((source, target));
                    Ok(())
                }
                #[cfg(feature = "native-sqlite")]
                Building::Sqlite(sql) => sql.add_strong(source, target),
            }
        })
    }

    pub fn add_ephemeron(
        &mut self,
        owner: LocalNode,
        key: LocalNode,
        value: LocalNode,
    ) -> Result<(), StoreError> {
        self.stage(|names, index| {
            let owner = names.intern(owner)?;
            let key = names.intern(key)?;
            let value = names.intern(value)?;
            let id = incidence_id(owner, key);
            let row = Ephemeron {
                id,
                owner,
                key,
                value,
            };
            match index {
                Building::Memory(memory) => {
                    if memory
                        .incidence
                        .get(&(owner, id))
                        .is_some_and(|prior| *prior != row)
                    {
                        return Err(problem(
                            StoreErrorKind::Corrupt,
                            "conflicting WeakMap values",
                        ));
                    }
                    memory.incidence.insert((owner, id), row);
                    if key != owner {
                        memory.incidence.insert((key, id), row);
                    }
                    Ok(())
                }
                #[cfg(feature = "native-sqlite")]
                Building::Sqlite(sql) => sql.add_ephemeron(row),
            }
        })
    }

    /// Index one verified weak role without creating a marking edge.
    pub(crate) fn add_weak_locator(
        &mut self,
        target: LocalNode,
        locator: WeakLocator,
    ) -> Result<(), StoreError> {
        self.stage(|names, index| {
            let target = names.weak_target(target)?;
            names.weak_owner(locator)?;
            let locator = locator.encode();
            match index {
                Building::Memory(memory) => {
                    if !memory.weak.insert((target, locator)) {
                        return Err(corrupt("duplicate weak locator"));
                    }
                    Ok(())
                }
                #[cfg(feature = "native-sqlite")]
                Building::Sqlite(sql) => sql.add_weak_locator(target, locator),
            }
        })
    }

    /// Seek one mentioned guest object, including unmarked nodes.
    pub fn next_object(&self, after: Option<ObjectId>) -> Option<ObjectId> {
        let start = after.map_or_else(
            || Included(LocalNode::Object(ObjectId::from_bytes([0; 8]))),
            |id| Excluded(LocalNode::Object(id)),
        );
        let end = Included(LocalNode::Object(ObjectId::from_bytes([u8::MAX; 8])));
        self.names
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
    pub fn next_symbol(&self, after: Option<DynamicSymbolId>) -> Option<DynamicSymbolId> {
        let start = after.map_or_else(
            || Included(LocalNode::DynamicSymbol(DynamicSymbolId::new(1).unwrap())),
            |id| Excluded(LocalNode::DynamicSymbol(id)),
        );
        let end = Included(LocalNode::DynamicSymbol(
            DynamicSymbolId::new(u64::MAX).unwrap(),
        ));
        self.names
            .identifiers
            .range((start, end))
            .next()
            .and_then(|(node, _)| match *node {
                LocalNode::DynamicSymbol(id) => Some(id),
                _ => None,
            })
    }

    /// Seek a single typed name, including weak or unmarked endpoints.
    pub fn next_node(&self, after: Option<LocalNode>) -> Option<LocalNode> {
        self.names.next(after)
    }

    pub fn freeze(self) -> Result<FrozenGraph, StoreError> {
        if let Some(error) = self.invalid {
            return Err(error);
        }
        let index = match self.index {
            Building::Memory(memory) => Index::Memory(memory),
            #[cfg(feature = "native-sqlite")]
            Building::Sqlite(sql) => Index::Sqlite(Box::new(sql.freeze()?)),
        };
        Ok(FrozenGraph {
            snapshot: self.snapshot,
            names: self.names,
            index,
        })
    }
}

impl Names {
    fn next(&self, after: Option<LocalNode>) -> Option<LocalNode> {
        self.identifiers
            .range((after.map_or(Unbounded, Excluded), Unbounded))
            .next()
            .map(|(node, _)| *node)
    }

    fn weak_target(&self, target: LocalNode) -> Result<NodeId, StoreError> {
        if !is_weak_endpoint(target) {
            return Err(corrupt("invalid weak target namespace or identity"));
        }
        self.identifiers
            .get(&target)
            .copied()
            .ok_or_else(|| corrupt("weak locator target is absent from the graph"))
    }

    fn weak_owner(&self, locator: WeakLocator) -> Result<(), StoreError> {
        let owner = locator.owner();
        if owner.nonzero().is_none() || !self.identifiers.contains_key(&LocalNode::Object(owner)) {
            return Err(corrupt("weak locator owner is absent from the graph"));
        }
        Ok(())
    }

    fn intern(&mut self, node: LocalNode) -> Result<NodeId, StoreError> {
        let incompatible = match node {
            LocalNode::Object(id) => Some(LocalNode::InternalHandler(id)),
            LocalNode::InternalHandler(id) => Some(LocalNode::Object(id)),
            _ => None,
        };
        if incompatible.is_some_and(|id| self.identifiers.contains_key(&id)) {
            return Err(problem(
                StoreErrorKind::Corrupt,
                "guest reference to private handler",
            ));
        }
        if let Some(id) = self.identifiers.get(&node) {
            return Ok(*id);
        }
        let ordinal = u64::try_from(self.nodes.len())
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
        self.nodes.insert(id, node);
        self.identifiers.insert(node, id);
        Ok(id)
    }
}

fn incidence_id(owner: NodeId, key: NodeId) -> EphemeronId {
    // A WeakMap row is identified by its two guards. Each interned ID
    // contains exactly one unsigned 64-bit ordinal. Preserve both in full.
    let mut id = EPHEMERON_FIRST;
    id.0[16..24].copy_from_slice(&owner.0[24..]);
    id.0[24..].copy_from_slice(&key.0[24..]);
    id
}

impl FrozenGraph {
    pub(crate) fn next_node(&self, after: Option<LocalNode>) -> Option<LocalNode> {
        self.names.next(after)
    }

    pub(crate) fn next_weak_locator(
        &self,
        target: LocalNode,
        after: Option<WeakLocator>,
    ) -> Result<Option<WeakLocator>, StoreError> {
        let target = self.names.weak_target(target)?;
        if let Some(locator) = after {
            self.names.weak_owner(locator)?;
        }
        let after = after.map(WeakLocator::encode);
        let found = match &self.index {
            Index::Memory(memory) => {
                let start =
                    after.map_or(Included((target, [0; 17])), |key| Excluded((target, key)));
                memory
                    .weak
                    .range((start, Included((target, [u8::MAX; 17]))))
                    .next()
                    .map(|(_, locator)| *locator)
            }
            #[cfg(feature = "native-sqlite")]
            Index::Sqlite(sql) => sql.next_weak_locator(target, after)?,
        };
        found
            .map(|bytes| {
                if after.is_some_and(|bound| bytes <= bound) {
                    return Err(corrupt("weak locator did not advance"));
                }
                let locator = WeakLocator::decode(bytes)?;
                self.names.weak_owner(locator)?;
                Ok(locator)
            })
            .transpose()
    }

    pub fn start(&self) -> MarkWorkspace<'_> {
        MarkWorkspace {
            graph: self,
            state: Workspace::new(self.snapshot),
        }
    }

    pub fn resolve(&self, node: LocalNode) -> Option<NodeId> {
        self.names.identifiers.get(&node).copied()
    }

    pub fn identify(&self, id: NodeId) -> Option<LocalNode> {
        self.names.nodes.get(&id).copied()
    }
}

pub struct MarkWorkspace<'graph> {
    graph: &'graph FrozenGraph,
    state: Workspace,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Probe {
    Deferred,
    Incomplete,
    Unknown,
    Marked,
    Unmarked,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ProbeStep {
    pub outcome: Probe,
    pub work: Work,
}

impl MarkWorkspace<'_> {
    pub fn step(&mut self, budget: Budget) -> Step<StoreError> {
        self.state
            .step(self.graph.snapshot, &mut self.graph, budget)
    }

    /// Only an interned node can receive a result, and only after closure.
    /// The result describes the frozen diagnostic graph used by this workspace.
    pub fn probe(&self, node: LocalNode, budget: Budget) -> ProbeStep {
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
        let outcome = if !self.state.complete() {
            Probe::Incomplete
        } else if let Some(id) = self.graph.names.identifiers.get(&node) {
            if self.state.contains(*id) {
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

pub(super) fn node_width(node: LocalNode) -> u64 {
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

impl MarkSource for &FrozenGraph {
    fn snapshot(&self) -> SnapshotId {
        self.snapshot
    }

    fn next_root(&mut self, after: Option<NodeId>) -> Result<Option<NodeId>, StoreError> {
        let memory = match &self.index {
            Index::Memory(memory) => memory,
            #[cfg(feature = "native-sqlite")]
            Index::Sqlite(sql) => return sql.as_ref().next_root(after),
        };
        Ok(memory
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
        let memory = match &self.index {
            Index::Memory(memory) => memory,
            #[cfg(feature = "native-sqlite")]
            Index::Sqlite(sql) => return sql.as_ref().next_edge(source, after),
        };
        Ok(memory
            .strong
            .range((start, Included((source, NODE_LAST))))
            .next()
            .map(|(_, target)| *target))
    }
}

impl EphemeronSource for &FrozenGraph {
    fn next_ephemeron(
        &mut self,
        guard: NodeId,
        after: Option<EphemeronId>,
    ) -> Result<Option<Ephemeron>, StoreError> {
        let start = after.map_or(Included((guard, EPHEMERON_FIRST)), |id| {
            Excluded((guard, id))
        });
        let memory = match &self.index {
            Index::Memory(memory) => memory,
            #[cfg(feature = "native-sqlite")]
            Index::Sqlite(sql) => return sql.as_ref().next_ephemeron(guard, after),
        };
        Ok(memory
            .incidence
            .range((start, Included((guard, EPHEMERON_LAST))))
            .next()
            .map(|(_, row)| *row))
    }
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod weak_tests;
