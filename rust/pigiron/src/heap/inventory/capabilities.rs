//! Stored Promise capabilities, their resolver functions and shared gates.

use std::collections::{HashMap, HashSet};

use pigiron_promise_codec::{decode_resolver_gate, ResolverGateId};
use pigiron_promise_jobs::{CapabilityId, CompartmentId, PromiseId, ResolverGate, ValueId};

use super::{
    corrupt, InventoryPoint, ObjectId, ObjectKind, PointEdge, PointRole, ScriptProfile, StoreError,
};
use crate::heap::promise::{
    nonzero_word, CapabilityFields, ResolverSlots, CAPABILITY_PREFIX, RESOLVER_PREFIX,
};

#[derive(Clone, Copy)]
pub(super) enum Record {
    Capability(CapabilityFields),
    Slots(ResolverSlots),
    Gate(ResolverGate),
}

pub(super) fn classify(
    key: &[u8],
    bytes: &[u8],
    profile: ScriptProfile,
) -> Result<Option<(PointRole, Record)>, StoreError> {
    if let Some(word) = key.strip_prefix(CAPABILITY_PREFIX) {
        let id = CapabilityId(nonzero_word(word)?);
        let fields = CapabilityFields::decode(bytes, profile.has_promise_methods())?;
        let edges = match fields {
            CapabilityFields::Intrinsic(pair) => vec![
                PointEdge::Promise(pair.promise),
                PointEdge::Object(pair.resolve),
                PointEdge::Object(pair.reject),
            ],
            CapabilityFields::Generic {
                result,
                resolve,
                reject,
            } => vec![
                PointEdge::PromiseValue(result),
                PointEdge::PromiseCallable(resolve),
                PointEdge::PromiseCallable(reject),
            ],
        };
        return Ok(Some((
            PointRole::PromiseCapability { id, edges },
            Record::Capability(fields),
        )));
    }
    if let Some(word) = key.strip_prefix(RESOLVER_PREFIX) {
        let owner = ObjectId::read(word)?;
        let slots = ResolverSlots::decode(bytes)?;
        let edges = vec![
            PointEdge::Promise(slots.promise),
            PointEdge::ResolverGate(slots.gate),
            PointEdge::Compartment(slots.home),
        ];
        return Ok(Some((
            PointRole::ResolverSlots { owner, edges },
            Record::Slots(slots),
        )));
    }
    if let Some(word) = key.strip_prefix(b"promise/\x02") {
        let id = ResolverGateId(nonzero_word(word)?);
        let gate =
            decode_resolver_gate(bytes).map_err(|_| corrupt("invalid Promise resolver gate"))?;
        return Ok(Some((PointRole::ResolverGate(id), Record::Gate(gate))));
    }
    Ok(None)
}

#[derive(Default)]
pub(super) struct Index {
    pub(super) points: HashMap<u64, usize>,
    pub(super) gates: HashMap<u64, usize>,
    pub(super) owned: Vec<(ObjectId, usize)>,
    pub(super) edges: HashMap<usize, Vec<PointEdge>>,
    open: HashMap<u64, (CompartmentId, OpenResult)>,
}

#[derive(Clone, Copy)]
pub(super) struct OpenResult {
    pub(super) promise: PromiseId,
    pub(super) gate: ResolverGateId,
}

impl Index {
    /// Async result capabilities must also target a pending Promise. The caller
    /// has the state index and performs that check.
    pub(super) fn open_at(&self, id: CapabilityId, home: CompartmentId) -> Option<OpenResult> {
        self.open
            .get(&id.0)
            .filter(|(actual, _)| *actual == home)
            .map(|(_, result)| *result)
    }
}

pub(super) fn select(
    points: &[InventoryPoint<'_>],
    unresolved: &mut [bool],
    has_compartment: impl Fn(u64) -> bool,
    valid_cell: impl Fn(ValueId, bool) -> bool,
    kind: impl Fn(ObjectId) -> Option<ObjectKind>,
) -> Index {
    let mut index = Index::default();
    let mut closures = HashSet::new();
    let mut open_gates = HashSet::new();
    for (i, (_, role, details)) in points.iter().enumerate() {
        match (role, details.capability) {
            (PointRole::Closure { callable, .. }, _) => {
                closures.insert(*callable);
            }
            (PointRole::ResolverGate(id), Some(Record::Gate(gate))) => {
                index.gates.insert(id.0, i);
                if gate == ResolverGate::Open {
                    open_gates.insert(id.0);
                }
            }
            _ => {}
        }
    }

    let has_promise = |promise: PromiseId| {
        kind(ObjectId::from_bytes(promise.0.to_be_bytes())) == Some(ObjectKind::Promise)
    };
    let mut valid_slots = HashMap::new();
    for (i, (_, role, details)) in points.iter().enumerate() {
        let (PointRole::ResolverSlots { owner, edges }, Some(Record::Slots(slots))) =
            (role, details.capability)
        else {
            continue;
        };
        if kind(*owner) != Some(ObjectKind::Function) || closures.contains(owner) {
            unresolved[i] = true;
            continue;
        }
        index.owned.push((*owner, i));
        let selected = edges
            .iter()
            .filter(|edge| match edge {
                PointEdge::Promise(id) => has_promise(*id),
                PointEdge::ResolverGate(id) => index.gates.contains_key(&id.0),
                PointEdge::Compartment(id) => has_compartment(id.0),
                _ => unreachable!("unexpected resolver slot edge"),
            })
            .cloned()
            .collect::<Vec<_>>();
        if selected.len() == edges.len() {
            valid_slots.insert(*owner, slots);
        } else {
            unresolved[i] = true;
        }
        index.edges.insert(i, selected);
    }

    for (i, (_, role, details)) in points.iter().enumerate() {
        let (PointRole::PromiseCapability { id, edges }, Some(Record::Capability(fields))) =
            (role, details.capability)
        else {
            continue;
        };
        index.points.insert(id.0, i);
        let selected = match fields {
            CapabilityFields::Intrinsic(pair) => {
                let mut selected = Vec::new();
                if has_promise(pair.promise) {
                    selected.push(PointEdge::Promise(pair.promise));
                }
                if let (Some(&resolve), Some(&reject)) = (
                    valid_slots.get(&pair.resolve),
                    valid_slots.get(&pair.reject),
                ) {
                    if pair.matches(resolve, reject) {
                        selected.extend([
                            PointEdge::Object(pair.resolve),
                            PointEdge::Object(pair.reject),
                        ]);
                        if open_gates.contains(&resolve.gate.0) {
                            index.open.insert(
                                id.0,
                                (
                                    resolve.home,
                                    OpenResult {
                                        promise: pair.promise,
                                        gate: resolve.gate,
                                    },
                                ),
                            );
                        }
                    }
                }
                selected
            }
            CapabilityFields::Generic { .. } => edges
                .iter()
                .filter(|edge| match edge {
                    PointEdge::PromiseValue(id) => valid_cell(*id, false),
                    PointEdge::PromiseCallable(id) => valid_cell(ValueId(id.0), true),
                    _ => unreachable!("unexpected generic capability edge"),
                })
                .cloned()
                .collect(),
        };
        unresolved[i] |= selected.len() != edges.len();
        index.edges.insert(i, selected);
    }
    index
}
