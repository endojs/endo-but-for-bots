//! Local Promise records and the present indices of their companion points.

use std::collections::{HashMap, HashSet};

use pigiron_promise_codec as codec;
use pigiron_promise_jobs::{
    Completion, ContinuationId, PromiseId, PromiseState, Reaction, ReactionAction, ScriptId,
    ValueId,
};

use super::{
    corrupt, decode_value_for_profile, u64_record, value_edge, FrameRecord, InventoryPoint,
    ObjectId, ObjectKind, PointEdge, PointRole, ScriptProfile, StoreError, Value, MAX_VALUE_BYTES,
};
use crate::heap::promise::{
    nonzero_word, require_nonzero, ScriptAssociation, MAX_PROMISE_REACTIONS, SCRIPT_PREFIX,
    VALUE_PREFIX,
};

#[derive(Clone, Copy)]
pub(super) enum Record {
    Value(ValueKind),
    Reaction(Reaction),
}

#[derive(Clone, Copy)]
pub(super) enum ValueKind {
    Scalar,
    Object(ObjectId),
    Native { callable: bool },
}

pub(super) fn classify(
    key: &[u8],
    record: &[u8],
    profile: ScriptProfile,
) -> Result<Option<(PointRole, Option<Record>)>, StoreError> {
    if let Some(suffix) = key.strip_prefix(&codec::job_queue_key()) {
        if !suffix.is_empty() {
            return Err(corrupt("invalid Promise queue key"));
        }
        let queue =
            codec::decode_job_queue(record).map_err(|_| corrupt("invalid Promise queue record"))?;
        if queue.count != 0 {
            return Err(corrupt("nonempty Promise queue at committed head"));
        }
        return Ok(Some((PointRole::PromiseQueue { head: queue.head }, None)));
    }
    if let Some(index) = key.strip_prefix(&codec::job_key(0)[..9]) {
        u64_record(index)?;
        return Err(corrupt("runnable Promise job at committed head"));
    }
    if let Some(id) = key.strip_prefix(SCRIPT_PREFIX) {
        let id = ScriptId(nonzero_word(id)?);
        let script = ScriptAssociation::decode(record)?;
        return Ok(Some((
            PointRole::PromiseScriptAssociation {
                id,
                artifact: script.code,
                home: script.compartment,
            },
            None,
        )));
    }
    let state_key = codec::promise_state_key(PromiseId(0));
    let reaction_key = codec::reaction_key(PromiseId(0), 0);
    if let Some(id) = key.strip_prefix(&state_key[..9]) {
        let promise = PromiseId(nonzero_word(id)?);
        let state =
            codec::decode_promise_state(record).map_err(|_| corrupt("invalid Promise state"))?;
        match state {
            PromiseState::Pending { count } if count > MAX_PROMISE_REACTIONS => {
                return Err(corrupt("invalid pending Promise reaction count"));
            }
            PromiseState::Settled(Completion::Fulfill(id) | Completion::Reject(id)) => {
                require_nonzero(id.0)?;
            }
            _ => {}
        }
        return Ok(Some((PointRole::PromiseState { promise, state }, None)));
    }
    if let Some(suffix) = key.strip_prefix(&reaction_key[..9]) {
        let (id, index) = suffix
            .split_at_checked(8)
            .ok_or_else(|| corrupt("short Promise reaction key"))?;
        let promise = PromiseId(nonzero_word(id)?);
        let index = u64_record(index)?;
        let reaction =
            codec::decode_reaction(record).map_err(|_| corrupt("invalid Promise reaction"))?;
        let mut edges = Vec::new();
        for branch in [reaction.on_fulfilled, reaction.on_rejected] {
            edges.push(PointEdge::Compartment(branch.compartment));
            match branch.action {
                ReactionAction::Then { handler, result } => {
                    if let Some(handler) = handler {
                        require_nonzero(handler.0)?;
                        edges.push(PointEdge::PromiseCallable(handler));
                    }
                    require_nonzero(result.0)?;
                    edges.push(PointEdge::Capability(result));
                }
                ReactionAction::Resume(id) => {
                    require_nonzero(id.0)?;
                    edges.push(PointEdge::ResumeFrame(id));
                }
            }
        }
        return Ok(Some((
            PointRole::PendingReaction {
                promise,
                index,
                edges,
            },
            Some(Record::Reaction(reaction)),
        )));
    }
    if let Some(suffix) = key.strip_prefix(VALUE_PREFIX) {
        let id = ValueId(nonzero_word(suffix)?);
        if record.len() > MAX_VALUE_BYTES {
            return Err(corrupt("inventory Promise Value exceeds heap bounds"));
        }
        let value = decode_value_for_profile(record, profile)?;
        let kind = match value {
            Value::Object(id) => ValueKind::Object(id),
            Value::Native(native) => ValueKind::Native {
                callable: native.is_callable(profile),
            },
            _ => ValueKind::Scalar,
        };
        let edges = value_edge(value).into_iter().collect();
        return Ok(Some((
            PointRole::PromiseValue { id, edges },
            Some(Record::Value(kind)),
        )));
    }
    Ok(None)
}

#[derive(Default)]
pub(super) struct Index {
    pub states: HashMap<u64, (PromiseState, usize)>,
    pub values: HashMap<u64, (ValueKind, usize)>,
    pub reactions: HashMap<(u64, u64), usize>,
    pub pending: HashMap<u64, Vec<usize>>,
    pub resumes: HashMap<u64, usize>,
    pub then_results: HashSet<usize>,
}

impl Index {
    pub fn select(
        roles: &[InventoryPoint<'_>],
        unresolved: &mut [bool],
        objects: &HashMap<ObjectId, ObjectKind>,
        frames: &HashMap<u64, usize>,
        active_frames: &HashSet<u64>,
    ) -> Self {
        let mut index = Self::default();
        for (point, (_, role, details)) in roles.iter().enumerate() {
            match role {
                PointRole::PromiseState { promise, state } => {
                    if objects.get(&promise_object(*promise)) == Some(&ObjectKind::Promise) {
                        index.states.insert(promise.0, (*state, point));
                    } else {
                        unresolved[point] = true;
                    }
                }
                PointRole::PromiseValue { id, .. } => {
                    let Some(Record::Value(kind)) = details.promise else {
                        unreachable!("Promise Value metadata is present");
                    };
                    index.values.insert(id.0, (kind, point));
                }
                _ => {}
            }
        }
        for (point, (_, role, details)) in roles.iter().enumerate() {
            match role {
                PointRole::PendingReaction {
                    promise,
                    index: slot,
                    ..
                } => {
                    if !matches!(index.states.get(&promise.0),
                        Some((PromiseState::Pending { count }, _)) if slot < count)
                    {
                        unresolved[point] = true;
                        continue;
                    }
                    index.reactions.insert((promise.0, *slot), point);
                    index.pending.entry(promise.0).or_default().push(point);
                    let Some(Record::Reaction(reaction)) = details.promise else {
                        unreachable!("Promise reaction metadata is present");
                    };
                    match (reaction.on_fulfilled.action, reaction.on_rejected.action) {
                        (
                            ReactionAction::Then { result: fulfilled, .. },
                            ReactionAction::Then { result: rejected, .. },
                        ) if fulfilled == rejected => {
                            index.then_results.insert(point);
                        }
                        (ReactionAction::Resume(id), _)
                            if reaction.on_fulfilled == reaction.on_rejected
                                && active_frames.contains(&id.0)
                                && frames.get(&id.0).is_some_and(|&header| {
                                    matches!(&roles[header].2.frame,
                                        Some(FrameRecord::Header { awaited, reaction_index, home, .. })
                                            if awaited == promise && reaction_index == slot
                                                && *home == reaction.on_fulfilled.compartment)
                                }) =>
                        {
                            index.resumes.insert(id.0, point);
                        }
                        _ => unresolved[point] = true,
                    }
                }
                PointRole::ObjectHeader {
                    owner,
                    kind: ObjectKind::Promise,
                    ..
                } => {
                    unresolved[point] = !index
                        .states
                        .contains_key(&u64::from_be_bytes(owner.to_bytes()));
                }
                _ => {}
            }
        }
        // Each present key contributes at most once. Comparing cardinalities
        // checks coverage without visiting missing indices.
        for (&id, &(state, point)) in &index.states {
            if let PromiseState::Pending { count } = state {
                unresolved[point] = index.pending.get(&id).map_or(0, Vec::len) as u64 != count;
            }
        }
        index
    }

    pub fn resumes_at(&self, frame: ContinuationId, point: usize) -> bool {
        self.resumes.get(&frame.0) == Some(&point)
    }
}

pub(super) fn promise_object(promise: PromiseId) -> ObjectId {
    ObjectId::from_bytes(promise.0.to_be_bytes())
}
