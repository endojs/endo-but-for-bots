//! Indexed joins for Promise scheduler points in one quiescent native image.
//! The image's owner binds these facts to a complete inventory. These checks
//! establish local relationships, without authorizing liveness or delivery.

use std::{
    collections::{btree_map::Entry, BTreeMap, BTreeSet},
    ops::Bound::{Excluded, Included, Unbounded},
};

use pigiron_promise_jobs::{Completion, PromiseState, ResolverGate};

use super::{
    promises::{self, Branch, Callability, Handler, Links, PendingReaction, Role},
    Identity, PROFILE,
};
use crate::{
    heap::{
        bound_function, compartment, corrupt, decode_admitted_object, promise, promise_finally,
        u32_record, u64_record, Object, ObjectId,
    },
    store::{PointKey, Space, StoreError},
    vm::closures::{Closure, ARROW_RECEIVER_PREFIX, CLOSURE_PREFIX},
};

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) enum Key {
    Queue,
    State(u64),
    Reaction(u64, u64),
    Value(u64),
    Gate(u64),
    Resolver(ObjectId),
    Capability(u64),
    Script(u64),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct InternalHandler {
    pub(crate) owner: ObjectId,
    pub(crate) home: u64,
    pub(crate) result: Option<u64>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Joined {
    Complete,
    NeedsContinuation {
        promise: u64,
        index: u64,
        home: u64,
        continuation: u64,
    },
    NeedsInternalHandlers {
        promise: u64,
        index: u64,
        fulfilled: Option<InternalHandler>,
        rejected: Option<InternalHandler>,
    },
    NeedsScriptGrant {
        artifact: [u8; 32],
        home: u64,
    },
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum Header {
    Ordinary,
    Function,
    OtherCallable,
    Promise,
    Other,
}

#[derive(Clone, Copy)]
struct ValueRole {
    identity: Option<Identity>,
    callable: Callability,
}

#[derive(Default)]
struct Gate {
    state: Option<ResolverGate>,
    resolve: Option<ObjectId>,
    reject: Option<ObjectId>,
}

#[derive(Default)]
pub(crate) struct Image {
    keys: BTreeSet<Key>,
    queue: Option<u64>,
    allocation: Option<u64>,
    issued: BTreeMap<u64, Key>,
    headers: BTreeMap<ObjectId, Header>,
    homes: BTreeMap<u64, ObjectId>,
    closure_homes: BTreeMap<ObjectId, (u64, ObjectId)>,
    endowments: BTreeMap<(ObjectId, u32), u64>,
    resolver_exclusions: BTreeSet<ObjectId>,
    states: BTreeMap<u64, PromiseState>,
    reactions: BTreeMap<(u64, u64), PendingReaction>,
    reaction_counts: BTreeMap<u64, u64>,
    values: BTreeMap<u64, ValueRole>,
    gates: BTreeMap<u64, Gate>,
    resolvers: BTreeMap<ObjectId, promise::ResolverSlots>,
    capabilities: BTreeMap<u64, Links>,
    scripts: BTreeMap<u64, promise::ScriptAssociation>,
}

fn insert<K: Ord, V>(index: &mut BTreeMap<K, V>, key: K, value: V) -> Result<(), StoreError> {
    match index.entry(key) {
        Entry::Vacant(entry) => {
            entry.insert(value);
            Ok(())
        }
        Entry::Occupied(_) => Err(corrupt("duplicate Promise relationship point")),
    }
}

fn install<T>(slot: &mut Option<T>, value: T) -> Result<(), StoreError> {
    if slot.is_some() {
        return Err(corrupt("duplicate Promise relationship point"));
    }
    *slot = Some(value);
    Ok(())
}

impl Image {
    pub(crate) fn observe(&mut self, key: &PointKey, record: &[u8]) -> Result<(), StoreError> {
        if let Some(role) = promises::decode_point(key, record)? {
            return self.observe_role(role);
        }
        match key.space {
            Space::Heap if key.key.starts_with(&[1]) => {
                let owner = ObjectId::read(&key.key[1..])?;
                let raw = decode_admitted_object(record, PROFILE)?;
                let header = match raw {
                    Object::Promise => Header::Promise,
                    Object::Ordinary => Header::Ordinary,
                    Object::Function => Header::Function,
                    _ if raw.is_callable() => Header::OtherCallable,
                    _ => Header::Other,
                };
                insert(&mut self.headers, owner, header)?;
                if header == Header::Promise {
                    self.keys.insert(Key::State(number(owner)));
                }
            }
            Space::Root if key.key.starts_with(b"script-global/") => {
                let home = u64_record(&key.key[b"script-global/".len()..])?;
                insert(&mut self.homes, home, ObjectId::read(record)?)?;
            }
            Space::Execution if key.key.starts_with(b"script-endowment-home/") => {
                let suffix = &key.key[b"script-endowment-home/".len()..];
                let (owner, tag) = suffix
                    .split_at_checked(8)
                    .ok_or_else(|| corrupt("short Promise endowment key"))?;
                let owner = ObjectId::read(owner)?;
                insert(
                    &mut self.endowments,
                    (owner, u32_record(tag)?),
                    u64_record(record)?,
                )?;
                self.resolver_exclusions.insert(owner);
            }
            Space::Execution if key.key.starts_with(CLOSURE_PREFIX) => {
                let owner = ObjectId::read(&key.key[CLOSURE_PREFIX.len()..])?;
                let closure = Closure::decode(record)?;
                insert(
                    &mut self.closure_homes,
                    owner,
                    (closure.compartment, closure.global),
                )?;
                self.resolver_exclusions.insert(owner);
            }
            Space::Allocation if key.key == promise::ALLOCATION_KEY => {
                install(&mut self.allocation, u64_record(record)?)?;
            }
            _ => {
                if let Some(owner) = resolver_exclusion(key) {
                    self.resolver_exclusions.insert(owner);
                }
            }
        }
        Ok(())
    }

    fn observe_role(&mut self, role: Role) -> Result<(), StoreError> {
        let key = match role {
            Role::Queue { head } => {
                install(&mut self.queue, head)?;
                Key::Queue
            }
            Role::State { promise, state } => {
                insert(&mut self.states, promise.0, state)?;
                Key::State(promise.0)
            }
            Role::Reaction {
                promise,
                index,
                reaction,
            } => {
                insert(&mut self.reactions, (promise.0, index), reaction)?;
                *self.reaction_counts.entry(promise.0).or_default() += 1;
                Key::Reaction(promise.0, index)
            }
            Role::Value {
                id,
                value,
                callable,
            } => {
                let key = Key::Value(id.0);
                insert(&mut self.issued, id.0, key)?;
                self.values.insert(
                    id.0,
                    ValueRole {
                        identity: value,
                        callable,
                    },
                );
                key
            }
            Role::Gate { id, state } => {
                let key = Key::Gate(id.0);
                insert(&mut self.issued, id.0, key)?;
                self.gates.entry(id.0).or_default().state = Some(state);
                key
            }
            Role::Resolver { owner, slots } => {
                if self.resolvers.contains_key(&owner) {
                    return Err(corrupt("duplicate Promise resolver"));
                }
                let gate = self.gates.entry(slots.gate.0).or_default();
                let pair_slot = match slots.kind {
                    promise::ResolverKind::Resolve => &mut gate.resolve,
                    promise::ResolverKind::Reject => &mut gate.reject,
                };
                install(pair_slot, owner)?;
                self.resolvers.insert(owner, slots);
                self.keys.insert(Key::Gate(slots.gate.0));
                Key::Resolver(owner)
            }
            Role::Capability { id, links } => {
                let key = Key::Capability(id.0);
                insert(&mut self.issued, id.0, key)?;
                self.capabilities.insert(id.0, links);
                key
            }
            Role::ScriptAssociation { id, association } => {
                let key = Key::Script(id.0);
                insert(&mut self.issued, id.0, key)?;
                self.scripts.insert(id.0, association);
                key
            }
        };
        self.keys.insert(key);
        Ok(())
    }

    /// Enumerate obligation keys only after staging all source facts. Even an
    /// otherwise empty image must verify the Promise queue companion.
    pub(crate) fn next_key(&self, after: Option<Key>) -> Option<Key> {
        let Some(after) = after else {
            return Some(Key::Queue);
        };
        self.keys
            .range((Excluded(after), Unbounded))
            .next()
            .copied()
    }

    pub(crate) fn verify(&self, key: Key) -> Result<Joined, StoreError> {
        match key {
            Key::Queue => {
                self.queue
                    .ok_or_else(|| corrupt("missing quiescent Promise queue"))?;
            }
            Key::State(promise) => self.verify_state(promise)?,
            Key::Reaction(promise, index) => return self.verify_reaction(promise, index),
            Key::Value(id) => {
                self.verify_value(id)?;
            }
            Key::Gate(id) => {
                self.verify_gate(id)?;
            }
            Key::Resolver(owner) => {
                let slots = self.resolver(owner)?;
                let (resolve, reject) = self.verify_gate(slots.gate.0)?;
                if owner != resolve && owner != reject {
                    return Err(corrupt("orphan Promise resolver"));
                }
            }
            Key::Capability(id) => {
                self.verify_capability(id)?;
            }
            Key::Script(id) => {
                self.require_issued(id)?;
                let association = self
                    .scripts
                    .get(&id)
                    .ok_or_else(|| corrupt("missing Promise Script association"))?;
                self.require_home(association.compartment.0)?;
                return Ok(Joined::NeedsScriptGrant {
                    artifact: association.code,
                    home: association.compartment.0,
                });
            }
        }
        Ok(Joined::Complete)
    }

    fn require_issued(&self, id: u64) -> Result<(), StoreError> {
        if self.allocation.is_none_or(|floor| id > floor) {
            return Err(corrupt("unissued Promise scheduler identity"));
        }
        Ok(())
    }

    /// Aggregate and activation identities share the scheduler allocator.
    /// Their adapters additionally check collisions across external families.
    pub(crate) fn require_external_identity(&self, id: u64) -> Result<(), StoreError> {
        self.require_issued(id)?;
        if id == 0 || self.issued.contains_key(&id) {
            return Err(corrupt("conflicting Promise scheduler identity"));
        }
        Ok(())
    }

    fn require_home(&self, home: u64) -> Result<(), StoreError> {
        let Some(global) = self.homes.get(&home) else {
            return Err(corrupt("missing Promise job compartment"));
        };
        if self.headers.get(global) != Some(&Header::Ordinary) {
            return Err(corrupt("invalid Promise job compartment global"));
        }
        Ok(())
    }

    fn state(&self, promise: u64) -> Result<PromiseState, StoreError> {
        let owner = ObjectId::from_bytes(promise.to_be_bytes());
        if self.headers.get(&owner) != Some(&Header::Promise) {
            return Err(corrupt("missing Promise object header for scheduler state"));
        }
        self.states
            .get(&promise)
            .copied()
            .ok_or_else(|| corrupt("missing Promise state"))
    }

    fn verify_state(&self, promise: u64) -> Result<(), StoreError> {
        let count = self.reaction_counts.get(&promise).copied().unwrap_or(0);
        match self.state(promise)? {
            PromiseState::Pending { count: declared } => {
                let max = self
                    .reactions
                    .range((Included((promise, 0)), Included((promise, u64::MAX))))
                    .next_back()
                    .map(|((_, index), _)| *index);
                if count != declared || max != declared.checked_sub(1) {
                    return Err(corrupt(
                        "Promise reaction count or index range disagrees with state",
                    ));
                }
            }
            PromiseState::Settled(Completion::Fulfill(value) | Completion::Reject(value)) => {
                if count != 0 {
                    return Err(corrupt("settled Promise retains pending reactions"));
                }
                self.verify_value(value.0)?;
            }
        }
        Ok(())
    }

    fn verify_value(&self, id: u64) -> Result<ValueRole, StoreError> {
        self.require_issued(id)?;
        let role = *self
            .values
            .get(&id)
            .ok_or_else(|| corrupt("missing stored Promise value"))?;
        match role.identity {
            Some(Identity::Object(owner)) if !self.headers.contains_key(&owner) => {
                return Err(corrupt("missing object for stored Promise value"));
            }
            Some(Identity::ByteOut {
                authority,
                operation,
            }) => {
                let home = self
                    .endowments
                    .get(&(authority, operation))
                    .ok_or_else(|| corrupt("missing stored Promise endowment authority"))?;
                if self.headers.get(&authority) != Some(&Header::Function) {
                    return Err(corrupt("invalid stored Promise endowment header"));
                }
                self.require_home(*home)?;
            }
            _ => (),
        }
        Ok(role)
    }

    /// Resolve the stored Value, including its typed object or endowment
    /// authority. A scalar has no outgoing identity edge.
    pub(crate) fn require_capture_value(
        &self,
        id: u64,
        callable: bool,
    ) -> Result<Option<Identity>, StoreError> {
        if callable {
            self.verify_callable(id)?;
        }
        Ok(self.verify_value(id)?.identity)
    }

    fn verify_callable(&self, id: u64) -> Result<(), StoreError> {
        let value = self.verify_value(id)?;
        let callable = match (value.callable, value.identity) {
            (Callability::NativeCallable, _) => true,
            (Callability::ObjectHeaderRequired, Some(Identity::Object(owner))) => {
                let branded = matches!(
                    self.headers.get(&owner),
                    Some(Header::Function | Header::OtherCallable)
                );
                if branded {
                    if let Some((home, global)) = self.closure_homes.get(&owner) {
                        self.require_home(*home)?;
                        if self.homes.get(home) != Some(global) {
                            return Err(corrupt("stored Promise closure disagrees with its home"));
                        }
                    }
                    if self.resolvers.contains_key(&owner) {
                        self.resolver(owner)?;
                    }
                }
                branded
            }
            _ => false,
        };
        if !callable {
            return Err(corrupt("stored Promise handler is not callable"));
        }
        Ok(())
    }

    fn resolver(&self, owner: ObjectId) -> Result<promise::ResolverSlots, StoreError> {
        let slots = *self
            .resolvers
            .get(&owner)
            .ok_or_else(|| corrupt("missing Promise resolver"))?;
        if self.headers.get(&owner) != Some(&Header::Function)
            || self.resolver_exclusions.contains(&owner)
        {
            return Err(corrupt("invalid intrinsic Promise resolver brand"));
        }
        self.require_home(slots.home.0)?;
        self.state(slots.promise.0)?;
        Ok(slots)
    }

    fn verify_gate(&self, id: u64) -> Result<(ObjectId, ObjectId), StoreError> {
        self.require_issued(id)?;
        let Some(Gate {
            state: Some(_),
            resolve: Some(resolve),
            reject: Some(reject),
        }) = self.gates.get(&id)
        else {
            return Err(corrupt("missing Promise gate or resolver pair"));
        };
        let yes = self.resolver(*resolve)?;
        let no = self.resolver(*reject)?;
        let pair = promise::IntrinsicCapability {
            promise: yes.promise,
            resolve: *resolve,
            reject: *reject,
        };
        if resolve == reject || yes.gate.0 != id || !pair.matches(yes, no) {
            return Err(corrupt("inconsistent Promise resolver pair"));
        }
        Ok((*resolve, *reject))
    }

    fn verify_capability(&self, id: u64) -> Result<Option<u64>, StoreError> {
        self.require_issued(id)?;
        match *self
            .capabilities
            .get(&id)
            .ok_or_else(|| corrupt("missing Promise capability"))?
        {
            Links::Intrinsic {
                promise,
                resolve,
                reject,
            } => {
                let slots = self.resolver(resolve)?;
                if slots.promise != promise || self.verify_gate(slots.gate.0)? != (resolve, reject)
                {
                    return Err(corrupt(
                        "intrinsic Promise capability disagrees with its resolver pair",
                    ));
                }
                Ok(Some(slots.home.0))
            }
            Links::Generic {
                result,
                resolve,
                reject,
            } => {
                if !matches!(
                    self.verify_value(result.0)?.identity,
                    Some(Identity::Object(_) | Identity::Intrinsic(_) | Identity::ByteOut { .. })
                ) {
                    return Err(corrupt(
                        "generic Promise capability result is not an object",
                    ));
                }
                self.verify_callable(resolve.0)?;
                self.verify_callable(reject.0)?;
                Ok(None)
            }
        }
    }

    /// Match the runtime's open_promise_capability condition for an
    /// ordinary suspended function. A valid historic pair alone is insufficient.
    pub(crate) fn require_open_result(&self, id: u64, home: u64) -> Result<(), StoreError> {
        if self.verify_capability(id)? != Some(home) {
            return Err(corrupt("wrong async result capability kind or home"));
        }
        let Some(Links::Intrinsic {
            promise, resolve, ..
        }) = self.capabilities.get(&id)
        else {
            return Err(corrupt("missing intrinsic async result capability"));
        };
        let gate = self.resolver(*resolve)?.gate.0;
        if self.gates.get(&gate).and_then(|g| g.state) != Some(ResolverGate::Open)
            || !matches!(self.state(promise.0)?, PromiseState::Pending { .. })
        {
            return Err(corrupt("closed suspended function result"));
        }
        Ok(())
    }

    fn verify_branch(
        &self,
        branch: Branch,
        capability_home: Option<u64>,
    ) -> Result<Option<InternalHandler>, StoreError> {
        match branch.handler {
            Some(Handler::Internal(owner)) => Ok(Some(InternalHandler {
                owner,
                home: branch.home.0,
                result: branch.result.map(|id| id.0),
            })),
            Some(Handler::Stored(id)) => {
                self.verify_callable(id.0)?;
                Ok(None)
            }
            None => {
                if capability_home.is_some_and(|home| home != branch.home.0) {
                    return Err(corrupt(
                        "Promise propagation home disagrees with capability",
                    ));
                }
                Ok(None)
            }
        }
    }

    fn verify_reaction(&self, promise: u64, index: u64) -> Result<Joined, StoreError> {
        if !matches!(self.state(promise)?, PromiseState::Pending { count } if index < count) {
            return Err(corrupt("Promise reaction index disagrees with state"));
        }
        let reaction = self
            .reactions
            .get(&(promise, index))
            .ok_or_else(|| corrupt("missing pending Promise reaction"))?;
        match *reaction {
            PendingReaction::Then {
                fulfilled,
                rejected,
            } => {
                if fulfilled.result != rejected.result || fulfilled.home != rejected.home {
                    return Err(corrupt(
                        "inconsistent pending Promise branch capability or home",
                    ));
                }
                // In native 68 the persisted home is the registration
                // fallback. Stored callbacks recompute GetFunctionRealm
                // when the job is queued.
                self.require_home(fulfilled.home.0)?;
                let capability_home = fulfilled
                    .result
                    .map(|id| self.verify_capability(id.0))
                    .transpose()?
                    .flatten();
                let fulfilled = self.verify_branch(fulfilled, capability_home)?;
                let rejected = self.verify_branch(rejected, capability_home)?;
                Ok(if fulfilled.is_some() || rejected.is_some() {
                    Joined::NeedsInternalHandlers {
                        promise,
                        index,
                        fulfilled,
                        rejected,
                    }
                } else {
                    Joined::Complete
                })
            }
            PendingReaction::Resume { home, continuation } => {
                self.require_home(home.0)?;
                self.require_issued(continuation.0)?;
                Ok(Joined::NeedsContinuation {
                    promise,
                    index,
                    home: home.0,
                    continuation: continuation.0,
                })
            }
        }
    }
}

fn number(id: ObjectId) -> u64 {
    u64::from_be_bytes(id.to_bytes())
}

fn resolver_exclusion(key: &PointKey) -> Option<ObjectId> {
    let suffix = match key.space {
        Space::Heap => key.key.strip_prefix(&[compartment::CONSTRUCTOR])?,
        Space::Execution => [
            ARROW_RECEIVER_PREFIX,
            promise_finally::KEY_PREFIX,
            b"script-promise-executor/",
            b"script-promise-all-element/",
        ]
        .into_iter()
        .find_map(|prefix| key.key.strip_prefix(prefix))
        .or_else(|| {
            let tail = key.key.strip_prefix(bound_function::KEY_PREFIX)?;
            let (owner, slot) = tail.split_at_checked(8)?;
            (slot == [bound_function::HEADER]).then_some(owner)
        })?,
        _ => return None,
    };
    ObjectId::read(suffix).ok()
}

#[cfg(test)]
mod tests;
