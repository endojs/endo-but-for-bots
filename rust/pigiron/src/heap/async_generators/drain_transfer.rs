//! Verify both directions of AwaitReturn callback ownership in a checkpoint.

use std::collections::{BTreeMap, BTreeSet};

use pigiron_promise_codec::{decode_job, decode_reaction};
use pigiron_promise_jobs::{
    CompartmentId, Completion, JobKind, PromiseId, PromiseState, ReactionAction, ReactionBranch,
};

use super::{
    handler_callable, key, object_word, Drain, Handler, Header, Kind, Request, State, HANDLER_TAG,
};
use crate::{
    compiler::ScriptProfile,
    heap::{
        async_from_sync::{check_guest_alias, handler_id, Owner, INTERNAL_CALLABLE_BIT},
        continuation::generator_delegate_payload,
        corrupt,
        method_home::method_home_key,
        promise::resolver_key,
        u32_record, u64_record, Heap, ObjectId, ObjectKind,
    },
    store::{PointKey, Space, StoreError, StoreGroup},
    vm::{arrow_this_key, closure_key, compartment_global},
};

type Points = BTreeMap<PointKey, Vec<u8>>;

fn record(points: &Points, key: PointKey) -> Result<&[u8], StoreError> {
    points
        .get(&key)
        .map(Vec::as_slice)
        .ok_or_else(|| corrupt("missing async generator drain dependency"))
}

fn frontier(points: &Points, name: &[u8]) -> Result<u64, StoreError> {
    points
        .get(&PointKey {
            space: Space::Allocation,
            key: name.to_vec(),
        })
        .map(|record| u64_record(record))
        .transpose()
        .map(Option::unwrap_or_default)
}

fn ensure_home(
    heap: &mut Heap<'_, impl StoreGroup>,
    home: CompartmentId,
) -> Result<(), StoreError> {
    let global = compartment_global(heap.group(), home.0)?
        .ok_or_else(|| corrupt("async generator drain has no home compartment"))?;
    if heap.kind(global)? != ObjectKind::Ordinary {
        return Err(corrupt("invalid async generator drain compartment global"));
    }
    Ok(())
}

pub(super) fn validate(
    points: &Points,
    profile: ScriptProfile,
    view: &mut impl StoreGroup,
) -> Result<(), StoreError> {
    let mut drains = BTreeMap::new();
    let mut handlers = BTreeMap::new();
    let mut private = BTreeSet::new();
    for (point, bytes) in points {
        if point.space == Space::Heap
            && point.key.first() == Some(&1)
            && bytes.first() == Some(&HANDLER_TAG)
        {
            let object = ObjectId::read(&point.key[1..])?;
            if !profile.supports_async_generators()
                || bytes.as_slice() != [HANDLER_TAG]
                || object_word(object) & INTERNAL_CALLABLE_BIT != 0
                || [
                    closure_key(object),
                    method_home_key(object),
                    arrow_this_key(object),
                    resolver_key(object),
                ]
                .iter()
                .any(|alias| points.contains_key(alias))
            {
                return Err(corrupt("invalid private async generator handler metadata"));
            }
            private.insert(object);
        }
        if let Some(suffix) = point.key.strip_prefix(b"script-async-generator-drain/") {
            let token = u64_record(suffix)?;
            if !profile.supports_async_generators() || point.space != Space::Execution || token == 0
            {
                return Err(corrupt("invalid async generator drain key"));
            }
            drains.insert(token, Drain::decode(bytes)?);
        }
        if let Some(suffix) = point.key.strip_prefix(b"script-async-generator-handler/") {
            let object = ObjectId::read(suffix)?;
            if !profile.supports_async_generators() || point.space != Space::Execution {
                return Err(corrupt("invalid async generator handler key"));
            }
            handlers.insert(object, Handler::decode(bytes)?);
        }
    }
    if !profile.supports_async_generators() {
        return Ok(());
    }
    let object_frontier = frontier(points, b"object")?;
    if private.len() != handlers.len()
        || handlers
            .keys()
            .any(|object| !private.contains(object) || object_word(*object) > object_frontier)
    {
        return Err(corrupt(
            "async generator handler metadata and capture mismatch",
        ));
    }

    let mut heap = Heap::for_initialization(view);
    let token_frontier = frontier(points, b"script-promise")?;
    let mut expected = BTreeSet::new();
    for (token, drain) in drains {
        let generator = object_word(drain.generator);
        let header = Header::decode(record(points, key(b"/", generator, &[]))?)?;
        header.validate_committed()?;
        let request = Request::decode(
            record(
                points,
                key(b"-request/", generator, &drain.head.to_be_bytes()),
            )?,
            profile,
        )?;
        let token_bytes = token.to_be_bytes();
        let aliases_promise_identity = [
            b"script-async-frame/".as_slice(),
            b"script-async-generator-frame/",
            b"script-promise-capability/",
            b"script-promise-value/",
            b"script-job-script/",
        ]
        .iter()
        .any(|prefix| {
            points.contains_key(&PointKey {
                space: Space::Execution,
                key: [*prefix, &token_bytes].concat(),
            })
        });
        if token > token_frontier
            || aliases_promise_identity
            || header.state != State::DrainingQueue
            || header.drain != token
            || header.head != drain.head
            || request.kind != Kind::Return
            || !heap.is_async_generator(drain.generator)?
        {
            return Err(corrupt("async generator drain has no exact Return owner"));
        }
        ensure_home(&mut heap, drain.home)?;
        for (id, fulfilled) in [(drain.fulfilled, true), (drain.rejected, false)] {
            if id == 0 {
                continue;
            }
            let object = ObjectId::from_bytes(id.to_be_bytes());
            let handler = handlers
                .get(&object)
                .ok_or_else(|| corrupt("async generator drain has no matching capture"))?;
            if handler.token != token
                || handler.head != drain.head
                || handler.home != drain.home
                || handler.owner != drain.owner
                || handler.fulfilled != fulfilled
                || !expected.insert(object)
            {
                return Err(corrupt("async generator drain callback backlink mismatch"));
            }
        }
    }
    if expected.len() != handlers.len() {
        return Err(corrupt("async generator handler is unowned by any drain"));
    }
    let mut scheduler = SchedulerUses {
        handlers: &handlers,
        remaining: expected,
        profile,
    };
    for (point, bytes) in points {
        if !private.is_empty() {
            check_guest_alias(point, bytes, profile, &private)?;
            check_frame_alias(point, bytes, &private)?;
        }
        if point.space != Space::Execution {
            continue;
        }
        match point.key.strip_prefix(b"promise/") {
            Some([3, fields @ ..]) => {
                if fields.len() != 16 {
                    return Err(corrupt("invalid scheduler reaction key"));
                }
                let source = PromiseId(u64_record(&fields[..8])?);
                let index = u64_record(&fields[8..])?;
                let owner = Owner::Reaction(source, index);
                let reaction = decode_reaction(bytes)
                    .map_err(|_| corrupt("invalid scheduler reaction in transfer"))?;
                let fulfilled = scheduler.check(reaction.on_fulfilled, owner, true)?;
                let rejected = scheduler.check(reaction.on_rejected, owner, false)?;
                if fulfilled != rejected
                    || fulfilled
                        && !matches!(heap.promise_state(source)?, PromiseState::Pending { count } if index < count)
                {
                    return Err(corrupt(
                        "async generator drain reaction has wrong Promise owner",
                    ));
                }
            }
            Some([4, fields @ ..]) => {
                let index = u64_record(fields)?;
                let job =
                    decode_job(bytes).map_err(|_| corrupt("invalid scheduler job in transfer"))?;
                match job.kind {
                    JobKind::Reaction { action, completion } => {
                        let branch = ReactionBranch {
                            compartment: job.compartment,
                            action,
                        };
                        if scheduler.check(
                            branch,
                            Owner::Job(index),
                            matches!(completion, Completion::Fulfill(_)),
                        )? {
                            let queue = heap.promise_queue()?;
                            if index.wrapping_sub(queue.head) >= queue.count {
                                return Err(corrupt(
                                    "async generator drain job is outside its FIFO",
                                ));
                            }
                            let id = match completion {
                                Completion::Fulfill(id) | Completion::Reject(id) => id,
                            };
                            heap.promise_value(id)?;
                            if let Some(id) = job.active_script {
                                let script = heap.promise_script(id)?;
                                ensure_home(&mut heap, script.compartment)?;
                                if !points.contains_key(&PointKey {
                                    space: Space::Code,
                                    key: script.code.to_vec(),
                                }) {
                                    return Err(corrupt(
                                        "async generator drain Script code is missing",
                                    ));
                                }
                            }
                        }
                    }
                    JobKind::Thenable { method, .. }
                        if handler_id(profile, method).is_some_and(|id| private.contains(&id)) =>
                    {
                        // A thenable method always uses the ordinary Value table.
                        // A numeric collision with the private selector must not
                        // be an alternate route to the private capture.
                        heap.promise_callable(method)?;
                    }
                    JobKind::Thenable { .. } => {}
                }
            }
            _ => {}
        }
    }
    if !scheduler.remaining.is_empty() {
        return Err(corrupt(
            "async generator handler is unowned by the scheduler",
        ));
    }
    Ok(())
}

struct SchedulerUses<'a> {
    handlers: &'a BTreeMap<ObjectId, Handler>,
    remaining: BTreeSet<ObjectId>,
    profile: ScriptProfile,
}

impl SchedulerUses<'_> {
    fn check(
        &mut self,
        branch: ReactionBranch,
        owner: Owner,
        fulfilled: bool,
    ) -> Result<bool, StoreError> {
        let ReactionAction::Then { handler, result } = branch.action else {
            return Ok(false);
        };
        let capture = handler
            .and_then(|callable| handler_id(self.profile, callable))
            .and_then(|object| self.handlers.get(&object).map(|capture| (object, capture)));
        let Some((object, capture)) = capture else {
            if result.0 == 0 {
                return Err(corrupt(
                    "missing authenticated async generator drain handler",
                ));
            }
            return Ok(false);
        };
        if handler != Some(handler_callable(object_word(object)))
            || result.0 != 0
            || capture.owner != owner
            || capture.fulfilled != fulfilled
            || capture.home != branch.compartment
            || !self.remaining.remove(&object)
        {
            return Err(corrupt(
                "async generator drain handler has wrong scheduler branch",
            ));
        }
        Ok(true)
    }
}

fn check_frame_alias(
    point: &PointKey,
    bytes: &[u8],
    private: &BTreeSet<ObjectId>,
) -> Result<(), StoreError> {
    let name = point.key.as_slice();
    if point.space == Space::Heap {
        match name {
            [0x18, rest @ ..] if rest.len() > 16 => check_value_alias(&rest[16..], private)?,
            [0x19, ..] => check_value_alias(bytes, private)?,
            _ => {}
        }
        return Ok(());
    }
    if point.space != Space::Execution {
        return Ok(());
    }
    if let Some(rest) = name.strip_prefix(b"script-bound-function/") {
        if rest.get(8).is_some_and(|role| *role != 0) {
            return check_value_alias(bytes, private);
        }
    }
    if name.starts_with(b"script-method-home/") {
        return check_object_alias(bytes, private);
    }
    if name.starts_with(b"script-async-from-sync-handler/") && bytes.first() == Some(&1) {
        if let Some(iterator) = bytes.get(34..) {
            return check_value_alias(iterator, private);
        }
    }
    if name.starts_with(b"script-generator-delegate/") {
        let (iterator, next) = generator_delegate_payload(bytes)?;
        check_value_alias(iterator, private)?;
        return check_value_alias(next, private);
    }
    if [
        b"script-spread-callee/".as_slice(),
        b"script-spread-receiver/",
        b"script-spread-entry/",
    ]
    .iter()
    .any(|prefix| name.starts_with(prefix))
    {
        return check_value_alias(bytes, private);
    }
    let Some(frame) = [
        b"script-async-generator-".as_slice(),
        b"script-generator-",
        b"script-async-",
    ]
    .iter()
    .find_map(|prefix| name.strip_prefix(*prefix)) else {
        return Ok(());
    };
    let role = frame.split(|byte| *byte == b'/').next().unwrap_or_default();
    let value = match role {
        b"request" => bytes.get(9..),
        b"value" => {
            // A direct Null is one byte. Longer records starting with 1 here
            // carry an optional completion whose Value needs the same check.
            Some(bytes.strip_prefix(&[1]).unwrap_or(bytes))
        }
        b"pending" | b"close" | b"iterator-close" => {
            bytes.get(9..).and_then(|bytes| bytes.strip_prefix(&[1]))
        }
        b"scope" => {
            if let Some(object) = bytes.strip_prefix(&[1]) {
                check_object_alias(object, private)?;
            }
            None
        }
        b"delegate" | b"for-of" | b"binding-iterator" => {
            if let Some(length) = bytes.get(5..9) {
                let length = u32_record(length)? as usize;
                let (iterator, next) = bytes[9..]
                    .split_at_checked(length)
                    .ok_or_else(|| corrupt("invalid frame iterator capture width"))?;
                check_value_alias(iterator, private)?;
                check_value_alias(next, private)?;
            }
            None
        }
        b"spread-callee" | b"spread-receiver" | b"spread-entry" => Some(bytes),
        _ => None,
    };
    if let Some(value) = value {
        check_value_alias(value, private)?;
    }
    Ok(())
}

fn check_value_alias(bytes: &[u8], private: &BTreeSet<ObjectId>) -> Result<(), StoreError> {
    match bytes {
        [6, id @ ..] | [7, 8, id @ .., _, _, _, _] if id.len() == 8 => {
            check_object_alias(id, private)
        }
        _ => Ok(()),
    }
}

fn check_object_alias(bytes: &[u8], private: &BTreeSet<ObjectId>) -> Result<(), StoreError> {
    if private.contains(&ObjectId::read(bytes)?) {
        return Err(corrupt("private Promise handler aliased in guest state"));
    }
    Ok(())
}
