//! Validate native handler ownership in both directions before transfer.

use std::collections::{BTreeMap, BTreeSet};

use pigiron_promise_codec::{decode_job, decode_reaction};
use pigiron_promise_jobs::{
    Completion, JobKind, PromiseId, PromiseState, ReactionAction, ReactionBranch,
};

use super::{handler_id, handler_key, Handler, Owner, INTERNAL_CALLABLE_BIT, OBJECT_TAG, PREFIX};
use crate::{
    compiler::ScriptProfile,
    heap::{
        corrupt,
        method_home::method_home_key,
        object_key,
        promise::{resolver_key, value_key, MAX_VALUE_BYTES},
        property::OwnProperty,
        u64_record, Heap, Native, ObjectId, Value,
    },
    store::{PointKey, Space, StoreError, StoreGroup},
    vm::{arrow_this_key, closure_key, compartment_global},
};

type Points = BTreeMap<PointKey, Vec<u8>>;

pub(crate) fn validate_transfer(
    points: &Points,
    profile: ScriptProfile,
    view: &mut impl StoreGroup,
) -> Result<(), StoreError> {
    let metadata = |id| points.get(&object_key(id, 1)).map(Vec::as_slice);
    let mut captures = BTreeSet::new();
    let mut metadata_count = 0;
    let mut allocation = None;
    for (key, record) in points {
        if key.space == Space::Heap
            && key.key.first() == Some(&1)
            && record.first() == Some(&OBJECT_TAG)
        {
            let id = ObjectId::read(&key.key[1..])?;
            let frontier = match allocation {
                Some(frontier) => frontier,
                None => {
                    let frontier = allocation_frontier(points, b"object")?;
                    allocation = Some(frontier);
                    frontier
                }
            };
            if !profile.supports_async_iteration()
                || record.as_slice() != [OBJECT_TAG]
                || u64::from_be_bytes(id.to_bytes()) & INTERNAL_CALLABLE_BIT != 0
                || u64::from_be_bytes(id.to_bytes()) > frontier
                || !points.contains_key(&handler_key(id))
                || [
                    closure_key(id),
                    method_home_key(id),
                    arrow_this_key(id),
                    resolver_key(id),
                ]
                .iter()
                .any(|alias| points.contains_key(alias))
            {
                return Err(corrupt(
                    "invalid async-from-sync handler metadata in transfer",
                ));
            }
            metadata_count += 1;
        }
        if let Some(suffix) = key.key.strip_prefix(PREFIX) {
            let id = ObjectId::read(suffix)?;
            if !profile.supports_async_iteration()
                || key.space != Space::Execution
                || metadata(id) != Some(&[OBJECT_TAG])
                || !captures.insert(id)
            {
                return Err(corrupt("invalid async-from-sync handler point in transfer"));
            }
        }
    }
    if !profile.supports_async_iteration() {
        return Ok(());
    }
    if metadata_count != captures.len() {
        return Err(corrupt("mismatched async-from-sync handler cardinality"));
    }

    let mut heap = Heap::for_initialization(view);
    let mut uses = HandlerUses {
        heap: &mut heap,
        captures: &captures,
        remaining: captures.clone(),
        capability_owners: BTreeMap::new(),
    };
    let mut checked_completions = BTreeSet::new();
    for (key, record) in points {
        if !captures.is_empty() {
            check_guest_alias(key, record, profile, &captures)?;
        }
        if key.space != Space::Execution {
            continue;
        }
        match key.key.strip_prefix(b"promise/") {
            Some([3, fields @ ..]) => {
                if fields.len() != 16 {
                    return Err(corrupt("malformed async-from-sync source reaction key"));
                }
                let promise = PromiseId(u64_record(&fields[..8])?);
                let index = u64_record(&fields[8..])?;
                let owner = Owner::Reaction(promise, index);
                let reaction = decode_reaction(record)
                    .map_err(|_| corrupt("invalid source reaction in transfer"))?;
                uses.observe_owner(reaction.on_fulfilled, owner);
                uses.observe_owner(reaction.on_rejected, owner);
                let fulfilled = uses.follow(profile, reaction.on_fulfilled, owner, true)?;
                let rejected = uses.follow(profile, reaction.on_rejected, owner, false)?;
                if let Some(fulfilled) = fulfilled {
                    fulfilled.check_rejection_branch(reaction.on_rejected, rejected.is_some())?;
                    let PromiseState::Pending { count } = uses.heap.promise_state(promise)? else {
                        return Err(corrupt("settled async-from-sync source retains reaction"));
                    };
                    if index >= count {
                        return Err(corrupt("async-from-sync reaction outside retained range"));
                    }
                } else if rejected.is_some() {
                    return Err(corrupt("orphan async-from-sync rejection branch"));
                }
            }
            Some([4, index @ ..]) => {
                let index = u64_record(index)?;
                let owner = Owner::Job(index);
                let job =
                    decode_job(record).map_err(|_| corrupt("invalid Promise job in transfer"))?;
                if let JobKind::Reaction { action, completion } = job.kind {
                    let branch = ReactionBranch {
                        compartment: job.compartment,
                        action,
                    };
                    uses.observe_owner(branch, owner);
                    if uses
                        .follow(
                            profile,
                            branch,
                            owner,
                            matches!(completion, Completion::Fulfill(_)),
                        )?
                        .is_some()
                    {
                        let queue = uses.heap.promise_queue()?;
                        if index.wrapping_sub(queue.head) >= queue.count {
                            return Err(corrupt("async-from-sync job outside runnable queue"));
                        }
                        let id = match completion {
                            Completion::Fulfill(id) | Completion::Reject(id) => id,
                        };
                        if checked_completions.insert(id.0) {
                            match points.get(&value_key(id)).map(Vec::as_slice) {
                                // A packed String contains only UTF-16 code units. Its width
                                // validates it without allocating another copy of its contents.
                                Some([5, units @ ..]) => {
                                    if id.0 == 0
                                        || units.len() >= MAX_VALUE_BYTES
                                        || units.len() % 2 != 0
                                    {
                                        return Err(corrupt(
                                            "invalid async-from-sync completion String",
                                        ));
                                    }
                                }
                                _ => {
                                    uses.heap.promise_value(id)?;
                                }
                            }
                        }
                        if let Some(script) = job.active_script {
                            uses.heap.promise_script(script)?;
                        }
                    }
                }
            }
            _ => {}
        }
    }
    if !uses.remaining.is_empty() {
        return Err(corrupt("orphan async-from-sync handler in transfer"));
    }
    let auxiliary_frontier = if uses.capability_owners.values().any(|use_| use_.internal) {
        allocation_frontier(points, b"script-promise")?
    } else {
        0
    };
    if uses.capability_owners.iter().any(|(capability, use_)| {
        use_.internal && (use_.shared || *capability > auxiliary_frontier)
    }) {
        return Err(corrupt(
            "invalid async-from-sync capability ownership in transfer",
        ));
    }
    Ok(())
}

fn allocation_frontier(points: &Points, name: &[u8]) -> Result<u64, StoreError> {
    points
        .get(&PointKey {
            space: Space::Allocation,
            key: name.to_vec(),
        })
        .map(|record| u64_record(record))
        .transpose()
        .map(|value| value.unwrap_or(0))
}

struct CapabilityUse {
    owner: Owner,
    internal: bool,
    shared: bool,
}

struct HandlerUses<'a, 'g, G> {
    heap: &'a mut Heap<'g, G>,
    captures: &'a BTreeSet<ObjectId>,
    remaining: BTreeSet<ObjectId>,
    capability_owners: BTreeMap<u64, CapabilityUse>,
}

impl<G: StoreGroup> HandlerUses<'_, '_, G> {
    fn observe_owner(&mut self, branch: ReactionBranch, owner: Owner) {
        if let ReactionAction::Then { result, .. } = branch.action {
            self.capability_owners
                .entry(result.0)
                .and_modify(|use_| use_.shared |= owner != use_.owner)
                .or_insert(CapabilityUse {
                    owner,
                    internal: false,
                    shared: false,
                });
        }
    }

    fn follow(
        &mut self,
        profile: ScriptProfile,
        branch: ReactionBranch,
        owner: Owner,
        fulfilled: bool,
    ) -> Result<Option<Handler>, StoreError> {
        let ReactionAction::Then {
            handler: Some(callable),
            result,
        } = branch.action
        else {
            return Ok(None);
        };
        let Some(id) = handler_id(profile, callable) else {
            return Ok(None);
        };
        if profile.supports_async_generators()
            && self.heap.private_handler_tag(id)?
                == Some(crate::heap::async_generators::HANDLER_TAG)
        {
            return Ok(None);
        }
        if !self.captures.contains(&id) || !self.remaining.remove(&id) {
            return Err(corrupt("missing or multiply used async-from-sync handler"));
        }
        let handler = self.heap.sync_handler(id)?;
        handler.check_use(branch.compartment, result, owner, fulfilled)?;
        if compartment_global(self.heap.group(), handler.home.0)?.is_none() {
            return Err(corrupt("async-from-sync handler has no home compartment"));
        }
        let pair = self.heap.open_promise_capability(result, handler.home)?;
        if matches!(owner, Owner::Reaction(source, _) if pair.promise == source) {
            return Err(corrupt("async-from-sync result aliases its source Promise"));
        }
        self.capability_owners
            .get_mut(&result.0)
            .ok_or_else(|| corrupt("missing async-from-sync capability owner"))?
            .internal = true;
        Ok(Some(handler))
    }
}

pub(in crate::heap) fn check_guest_alias(
    key: &PointKey,
    record: &[u8],
    profile: ScriptProfile,
    captures: &BTreeSet<ObjectId>,
) -> Result<(), StoreError> {
    let check = |value| match value {
        Value::Object(id) | Value::Native(Native::ByteOut { identity: id, .. })
            if captures.contains(&id) =>
        {
            Err(corrupt("private Promise handler aliased as a guest Value"))
        }
        _ => Ok(()),
    };
    let check_value_bytes = |record: &[u8]| match record {
        [6, id @ ..] if id.len() == 8 => check(Value::Object(ObjectId::read(id)?)),
        [7, 8, id @ .., _, _, _, _] if id.len() == 8 => check(Value::Object(ObjectId::read(id)?)),
        _ => Ok(()),
    };
    let check_object_bytes = |record: &[u8]| check(Value::Object(ObjectId::read(record)?));
    match (key.space, key.key.as_slice()) {
        (Space::Heap, [family, id @ ..]) if id.len() >= 8 => {
            if *family != 1 && captures.contains(&ObjectId::from_bytes(id[..8].try_into().unwrap()))
            {
                return Err(corrupt("private Promise handler has guest object points"));
            }
            match family {
                // A validated packed string cannot name a private handler.
                2 | 8 | 0x17
                    if OwnProperty::probe_string_enumerable(record, profile)?.is_some() => {}
                2 | 8 | 0x17 => match OwnProperty::decode(record, profile)? {
                    OwnProperty::Accessor { get, set, .. } => {
                        if let Some(get) = get {
                            check(get)?;
                        }
                        if let Some(set) = set {
                            check(set)?;
                        }
                    }
                    property => {
                        if let Some(value) = property.into_data() {
                            check(value)?;
                        }
                    }
                },
                // Indexed Map entry and ordinal projections, including retired
                // generations. Set's corresponding records use its own proof.
                3 if id.len() > 16 && record.len() > 8 => {
                    check_value_bytes(&id[16..])?;
                    check_value_bytes(&record[8..])?;
                }
                4 | 7 => check_value_bytes(record)?,
                _ => {}
            }
        }
        (Space::Root, key) if key.starts_with(b"heap:") => check_value_bytes(record)?,
        (Space::Root, key) if key.starts_with(b"script-global/") => check_object_bytes(record)?,
        (Space::Root, key) if key.starts_with(b"script-global-identity/") => {
            check_object_bytes(&key[b"script-global-identity/".len()..])?;
        }
        (Space::Execution, key)
            if key.starts_with(b"script-lexical/") || key.starts_with(b"script-scope/") =>
        {
            if let [2 | 3, value @ ..] = record {
                check_value_bytes(value)?;
            }
        }
        (Space::Execution, key)
            if key.starts_with(b"script-arrow-this/")
                || key.starts_with(b"script-promise-value/") =>
        {
            check_value_bytes(record)?;
        }
        _ => {}
    }
    Ok(())
}
