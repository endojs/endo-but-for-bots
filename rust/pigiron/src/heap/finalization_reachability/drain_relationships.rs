//! FINREACH-COVERAGE-1: bounded async-generator drain and FIFO ownership joins.
//!
//! One image receives records and checked scheduler branches from one exact
//! source. Activation Code, slots and delegates, and guest aliases outside
//! the scheduler and request values still require separate verification.

use std::{
    collections::{btree_map::Entry, BTreeMap, BTreeSet},
    ops::Bound::{Excluded, Unbounded},
};

use super::{combinators, promise_relationships, promises, Identity, PROFILE};
use crate::{
    heap::{
        async_generators::{Header, Kind, Request, State, OBJECT_TAG},
        corrupt,
        promise::{nonzero_word, ALLOCATION_KEY, MAX_PROMISE_REACTIONS},
        ObjectId, OBJECT_ALLOCATION_KEY,
    },
    store::{PointKey, Space, StoreError},
};

use promise_relationships::InternalHandler;

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) enum Key {
    Generator(ObjectId),
    Drain(u64),
    Handler(ObjectId),
    Reaction(u64, u64),
    Request(ObjectId, u64),
    RequestOwner(u64),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Joined {
    NoEdges,
    Generator {
        generator: ObjectId,
        home: u64,
    },
    NeedsActivation {
        generator: ObjectId,
        activation: u64,
    },
    Drain {
        token: u64,
        generator: ObjectId,
        head: u64,
        home: u64,
        promise: u64,
        index: u64,
        fulfilled: ObjectId,
        rejected: ObjectId,
    },
    Request {
        generator: ObjectId,
        ordinal: u64,
        kind: Kind,
        capability: u64,
        value: Option<Identity>,
    },
}

#[derive(Clone, Copy)]
struct Drain {
    generator: ObjectId,
    head: u64,
    home: u64,
    reaction: (u64, u64),
    fulfilled: ObjectId,
    rejected: ObjectId,
}

#[derive(Clone, Copy)]
struct Handler {
    token: u64,
    head: u64,
    home: u64,
    reaction: (u64, u64),
    fulfilled: bool,
}

#[derive(Default)]
struct Generator {
    branded: bool,
    header: Option<Header>,
    requests: u64,
    first: Option<u64>,
    last: Option<u64>,
}

struct GeneratorRequest {
    kind: Kind,
    capability: u64,
    value: Option<Identity>,
}

struct Reaction {
    fulfilled: InternalHandler,
    rejected: InternalHandler,
}

#[derive(Default)]
pub(crate) struct Image {
    keys: BTreeSet<Key>,
    generators: BTreeMap<ObjectId, Generator>,
    drains: BTreeMap<u64, Drain>,
    handler_headers: BTreeSet<ObjectId>,
    handlers: BTreeMap<ObjectId, Handler>,
    private_aliases: BTreeSet<ObjectId>,
    reactions: BTreeMap<(u64, u64), Reaction>,
    requests: BTreeMap<(ObjectId, u64), GeneratorRequest>,
    request_owners: BTreeMap<u64, (ObjectId, u64)>,
    request_targets: BTreeMap<u64, (u64, ObjectId)>,
    request_results: BTreeMap<u64, Option<u64>>,
    resolver_homes: BTreeMap<ObjectId, u64>,
    used_scheduler_ids: BTreeSet<u64>,
    object_floor: Option<u64>,
    promise_floor: Option<u64>,
}

fn once<K: Ord, V>(map: &mut BTreeMap<K, V>, key: K, value: V) -> Result<(), StoreError> {
    match map.entry(key) {
        Entry::Vacant(entry) => {
            entry.insert(value);
            Ok(())
        }
        Entry::Occupied(_) => Err(corrupt("duplicate async-generator relationship point")),
    }
}

fn set_once<T>(place: &mut Option<T>, value: T) -> Result<(), StoreError> {
    if place.is_some() {
        return Err(corrupt("duplicate async-generator relationship point"));
    }
    *place = Some(value);
    Ok(())
}

fn indexed_request(bytes: &[u8]) -> Result<(ObjectId, u64), StoreError> {
    let (generator, ordinal) = bytes
        .split_at_checked(8)
        .ok_or_else(|| corrupt("short async-generator request address"))?;
    Ok((ObjectId::read(generator)?, nonzero_word(ordinal)?))
}

impl Image {
    pub(crate) fn observe(&mut self, key: &PointKey, record: &[u8]) -> Result<bool, StoreError> {
        if let Some(role) = combinators::decode_point(key, record)? {
            match role {
                combinators::Role::DrainHandlerHeader { owner } => {
                    if !self.handler_headers.insert(owner) {
                        return Err(corrupt("duplicate async-generator private handler header"));
                    }
                    self.keys.insert(Key::Handler(owner));
                    return Ok(true);
                }
                combinators::Role::Drain {
                    token,
                    generator,
                    head,
                    home,
                    reaction,
                    fulfilled,
                    rejected,
                } => {
                    once(
                        &mut self.drains,
                        token,
                        Drain {
                            generator,
                            head,
                            home: home.0,
                            reaction: (reaction.promise.0, reaction.index),
                            fulfilled,
                            rejected,
                        },
                    )?;
                    self.keys.insert(Key::Drain(token));
                    return Ok(true);
                }
                combinators::Role::DrainHandler {
                    owner,
                    token,
                    head,
                    home,
                    reaction,
                    fulfilled,
                } => {
                    once(
                        &mut self.handlers,
                        owner,
                        Handler {
                            token,
                            head,
                            home: home.0,
                            reaction: (reaction.promise.0, reaction.index),
                            fulfilled,
                        },
                    )?;
                    self.keys.insert(Key::Handler(owner));
                    return Ok(true);
                }
                _ => {}
            }
        }
        let address = key.key.as_slice();
        match key.space {
            Space::Heap if address.starts_with(&[1]) && record.starts_with(&[OBJECT_TAG]) => {
                if record != [OBJECT_TAG] {
                    return Err(corrupt("invalid async-generator object brand"));
                }
                let generator = ObjectId::read(&address[1..])?;
                let entry = self.generators.entry(generator).or_default();
                if entry.branded {
                    return Err(corrupt("duplicate async-generator brand"));
                }
                entry.branded = true;
                self.keys.insert(Key::Generator(generator));
                Ok(true)
            }
            Space::Execution => self.observe_execution(key, record),
            Space::Allocation if address == OBJECT_ALLOCATION_KEY => {
                set_once(&mut self.object_floor, nonzero_word(record)?)?;
                Ok(false)
            }
            Space::Allocation if address == ALLOCATION_KEY => {
                set_once(&mut self.promise_floor, nonzero_word(record)?)?;
                Ok(false)
            }
            _ => Ok(false),
        }
    }

    fn observe_execution(&mut self, key: &PointKey, record: &[u8]) -> Result<bool, StoreError> {
        let address = key.key.as_slice();
        if let Some(id) = address.strip_prefix(b"script-async-generator/") {
            let owner = ObjectId::read(id)?;
            let header = Header::decode(record)?;
            header.validate_committed()?;
            set_once(
                &mut self.generators.entry(owner).or_default().header,
                header,
            )?;
            self.keys.insert(Key::Generator(owner));
            return Ok(true);
        }
        if let Some(suffix) = address.strip_prefix(b"script-async-generator-request/") {
            let (owner, index) = indexed_request(suffix)?;
            let request = Request::decode(record, PROFILE)?;
            let value = Identity::from_value(request.value)?;
            once(
                &mut self.requests,
                (owner, index),
                GeneratorRequest {
                    kind: request.kind,
                    capability: request.capability.0,
                    value,
                },
            )?;
            self.record_alias(value);
            let generator = self.generators.entry(owner).or_default();
            generator.requests = generator
                .requests
                .checked_add(1)
                .ok_or_else(|| corrupt("async-generator request count overflow"))?;
            generator.first = Some(
                generator
                    .first
                    .map_or(index, |previous| previous.min(index)),
            );
            generator.last = Some(generator.last.map_or(index, |previous| previous.max(index)));
            self.keys
                .extend([Key::Generator(owner), Key::Request(owner, index)]);
            return Ok(true);
        }
        if let Some(suffix) = address.strip_prefix(b"script-async-generator-capability/") {
            let capability = nonzero_word(suffix)?;
            once(
                &mut self.request_owners,
                capability,
                indexed_request(record)?,
            )?;
            self.count_request_result(capability);
            self.keys.insert(Key::RequestOwner(capability));
            return Ok(true);
        }
        self.observe_scheduler(key, record)?;
        Ok(false)
    }

    fn record_alias(&mut self, identity: Option<Identity>) {
        if let Some(Identity::Object(id) | Identity::ByteOut { authority: id, .. }) = identity {
            self.private_aliases.insert(id);
        }
    }

    fn observe_scheduler(&mut self, key: &PointKey, record: &[u8]) -> Result<(), StoreError> {
        use promises::{Links, Role};
        match promises::decode_point(key, record)? {
            Some(Role::Value { id, value, .. }) => {
                self.used_scheduler_ids.insert(id.0);
                self.record_alias(value);
            }
            Some(Role::Capability { id, links }) => {
                self.used_scheduler_ids.insert(id.0);
                if let Links::Intrinsic {
                    promise,
                    resolve,
                    reject,
                } = links
                {
                    once(&mut self.request_targets, id.0, (promise.0, resolve))?;
                    self.count_request_result(id.0);
                    self.private_aliases.extend([
                        ObjectId::from_bytes(promise.0.to_be_bytes()),
                        resolve,
                        reject,
                    ]);
                }
            }
            Some(Role::Resolver { owner, slots }) => {
                once(&mut self.resolver_homes, owner, slots.home.0)?;
                self.private_aliases
                    .extend([owner, ObjectId::from_bytes(slots.promise.0.to_be_bytes())]);
            }
            Some(Role::ScriptAssociation { id, .. }) => {
                self.used_scheduler_ids.insert(id.0);
            }
            Some(Role::Gate { id, .. }) => {
                self.used_scheduler_ids.insert(id.0);
            }
            _ => {
                for prefix in [
                    b"script-async-frame/".as_slice(),
                    b"script-async-generator-frame/",
                ] {
                    if let Some(id) = key.key.strip_prefix(prefix) {
                        self.used_scheduler_ids.insert(nonzero_word(id)?);
                        break;
                    }
                }
                for prefix in [
                    crate::vm::closures::CLOSURE_PREFIX,
                    crate::vm::closures::ARROW_RECEIVER_PREFIX,
                    crate::heap::method_home::METHOD_HOME_PREFIX,
                ] {
                    if let Some(owner) = key.key.strip_prefix(prefix) {
                        self.private_aliases.insert(ObjectId::read(owner)?);
                        break;
                    }
                }
            }
        }
        Ok(())
    }

    fn count_request_result(&mut self, capability: u64) {
        if self.request_owners.contains_key(&capability) {
            if let Some(&(result, _)) = self.request_targets.get(&capability) {
                self.request_results
                    .entry(result)
                    .and_modify(|existing| *existing = None)
                    .or_insert(Some(capability));
            }
        }
    }

    /// Consume the deferred generator branch pair after its Promise relationship
    /// and private dispatcher have been checked against this image's source.
    pub(crate) fn accept_drain(
        &mut self,
        promise: u64,
        index: u64,
        fulfilled: InternalHandler,
        rejected: InternalHandler,
    ) -> Result<(), StoreError> {
        if promise == 0
            || index >= MAX_PROMISE_REACTIONS
            || fulfilled.owner == rejected.owner
            || fulfilled.home != rejected.home
            || fulfilled.result.is_some()
            || rejected.result.is_some()
        {
            return Err(corrupt("invalid async-generator drain scheduler branches"));
        }
        once(
            &mut self.reactions,
            (promise, index),
            Reaction {
                fulfilled,
                rejected,
            },
        )?;
        self.keys.insert(Key::Reaction(promise, index));
        Ok(())
    }

    pub(crate) fn next_key(&self, after: Option<Key>) -> Option<Key> {
        match after {
            Some(after) => self.keys.range((Excluded(after), Unbounded)).next(),
            None => self.keys.first(),
        }
        .copied()
    }

    fn generator(&self, id: ObjectId) -> Result<Header, StoreError> {
        let generator = self
            .generators
            .get(&id)
            .ok_or_else(|| corrupt("missing async-generator owner"))?;
        let header = generator
            .header
            .ok_or_else(|| corrupt("missing async-generator header"))?;
        if !generator.branded
            || self
                .object_floor
                .is_none_or(|floor| u64::from_be_bytes(id.to_bytes()) > floor)
            || generator.requests != header.tail - header.head
            || generator.first.is_some_and(|index| index < header.head)
            || generator.last.is_some_and(|index| index >= header.tail)
        {
            return Err(corrupt("async-generator brand or FIFO extent mismatch"));
        }
        Ok(header)
    }

    fn request(
        &self,
        owner: ObjectId,
        ordinal: u64,
        promises: &promise_relationships::Image,
    ) -> Result<&GeneratorRequest, StoreError> {
        let header = self.generator(owner)?;
        let request = self
            .requests
            .get(&(owner, ordinal))
            .ok_or_else(|| corrupt("missing async-generator FIFO request"))?;
        if !(header.head..header.tail).contains(&ordinal)
            || self.request_owners.get(&request.capability) != Some(&(owner, ordinal))
            || (header.state == State::DrainingQueue
                && ordinal == header.head
                && request.kind != Kind::Return)
        {
            return Err(corrupt(
                "invalid async-generator request or capability backlink",
            ));
        }
        let (result, resolver) = self
            .request_targets
            .get(&request.capability)
            .ok_or_else(|| corrupt("missing intrinsic async-generator request result"))?;
        if self.request_results.get(result) != Some(&Some(request.capability)) {
            return Err(corrupt("async-generator requests share a result Promise"));
        }
        let home = self
            .resolver_homes
            .get(resolver)
            .ok_or_else(|| corrupt("missing intrinsic async-generator request resolver home"))?;
        promises.require_open_result(request.capability, *home)?;
        Ok(request)
    }

    fn handler(&self, owner: ObjectId) -> Result<Handler, StoreError> {
        if !self.handler_headers.contains(&owner)
            || self.private_aliases.contains(&owner)
            || self
                .object_floor
                .is_none_or(|floor| u64::from_be_bytes(owner.to_bytes()) > floor)
        {
            return Err(corrupt(
                "invalid or guest-aliased async-generator private handler",
            ));
        }
        self.handlers
            .get(&owner)
            .copied()
            .ok_or_else(|| corrupt("missing async-generator handler capture"))
    }

    fn verify_drain(
        &self,
        token: u64,
        promises: &promise_relationships::Image,
    ) -> Result<Joined, StoreError> {
        let drain = self
            .drains
            .get(&token)
            .ok_or_else(|| corrupt("missing async-generator drain"))?;
        let header = self.generator(drain.generator)?;
        if self.promise_floor.is_none_or(|floor| token > floor)
            || self.used_scheduler_ids.contains(&token)
            || header.state != State::DrainingQueue
            || header.drain != token
            || header.head != drain.head
        {
            return Err(corrupt("async-generator drain selector or owner mismatch"));
        }
        self.request(drain.generator, drain.head, promises)?;
        let reaction = self
            .reactions
            .get(&drain.reaction)
            .ok_or_else(|| corrupt("async-generator drain lacks checked scheduler reaction"))?;
        let promise_relationships::Joined::NeedsInternalHandlers {
            fulfilled,
            rejected,
            ..
        } = promises.verify(promise_relationships::Key::Reaction(
            drain.reaction.0,
            drain.reaction.1,
        ))?
        else {
            return Err(corrupt(
                "async-generator drain reaction lacks scheduler authority",
            ));
        };
        if fulfilled != Some(reaction.fulfilled) || rejected != Some(reaction.rejected) {
            return Err(corrupt(
                "async-generator drain claim disagrees with checked Promise",
            ));
        }
        for (branch, fulfilled, expected) in [
            (reaction.fulfilled, true, drain.fulfilled),
            (reaction.rejected, false, drain.rejected),
        ] {
            let handler = self.handler(expected)?;
            if branch.owner != expected
                || branch.home != drain.home
                || handler.token != token
                || handler.head != drain.head
                || handler.home != drain.home
                || handler.fulfilled != fulfilled
                || handler.reaction != drain.reaction
            {
                return Err(corrupt(
                    "async-generator drain handler disagrees with paired reaction",
                ));
            }
        }
        Ok(Joined::Drain {
            token,
            generator: drain.generator,
            head: drain.head,
            home: drain.home,
            promise: drain.reaction.0,
            index: drain.reaction.1,
            fulfilled: drain.fulfilled,
            rejected: drain.rejected,
        })
    }

    pub(crate) fn verify(
        &self,
        key: Key,
        promises: &promise_relationships::Image,
    ) -> Result<Joined, StoreError> {
        match key {
            Key::Generator(generator) => {
                let header = self.generator(generator)?;
                match header.state {
                    State::DrainingQueue => {
                        if self
                            .drains
                            .get(&header.drain)
                            .is_none_or(|drain| drain.generator != generator)
                        {
                            return Err(corrupt(
                                "async-generator draining header lacks matching drain",
                            ));
                        }
                        self.verify_drain(header.drain, promises)?;
                    }
                    State::Completed => {}
                    _ => {
                        return Ok(Joined::NeedsActivation {
                            generator,
                            activation: header.activation.0,
                        })
                    }
                }
                return Ok(Joined::Generator {
                    generator,
                    home: header.home.0,
                });
            }
            Key::Drain(token) => return self.verify_drain(token, promises),
            Key::Handler(owner) => {
                let handler = self.handler(owner)?;
                let drain = self
                    .drains
                    .get(&handler.token)
                    .ok_or_else(|| corrupt("orphan async-generator drain handler"))?;
                let expected = if handler.fulfilled {
                    drain.fulfilled
                } else {
                    drain.rejected
                };
                if expected != owner {
                    return Err(corrupt(
                        "async-generator drain handler reverse selector mismatch",
                    ));
                }
                self.verify_drain(handler.token, promises)?;
            }
            Key::Reaction(promise, index) => {
                let reaction = self
                    .reactions
                    .get(&(promise, index))
                    .ok_or_else(|| corrupt("missing async-generator scheduler claim"))?;
                let handler = self.handler(reaction.fulfilled.owner)?;
                if handler.reaction != (promise, index) || !handler.fulfilled {
                    return Err(corrupt("async-generator scheduler claim reverse mismatch"));
                }
                let drain = self
                    .drains
                    .get(&handler.token)
                    .ok_or_else(|| corrupt("orphan async-generator scheduler claim"))?;
                if drain.fulfilled != reaction.fulfilled.owner || drain.reaction != (promise, index)
                {
                    return Err(corrupt(
                        "async-generator scheduler claim targets another drain",
                    ));
                }
                self.verify_drain(handler.token, promises)?;
            }
            Key::Request(generator, ordinal) => {
                let request = self.request(generator, ordinal, promises)?;
                return Ok(Joined::Request {
                    generator,
                    ordinal,
                    kind: request.kind,
                    capability: request.capability,
                    value: request.value,
                });
            }
            Key::RequestOwner(capability) => {
                let &(owner, ordinal) = self
                    .request_owners
                    .get(&capability)
                    .ok_or_else(|| corrupt("missing async-generator request backlink"))?;
                if self.request(owner, ordinal, promises)?.capability != capability {
                    return Err(corrupt("async-generator capability names another request"));
                }
            }
        }
        Ok(Joined::NoEdges)
    }
}

#[cfg(test)]
mod tests;
