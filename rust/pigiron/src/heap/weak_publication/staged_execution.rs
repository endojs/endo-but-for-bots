//! Mutable execution companions of reached weak endpoints.

use std::collections::{BTreeMap, BTreeSet};

use pigiron_promise_codec as codec;
use pigiron_promise_jobs::{Completion, PromiseId, PromiseState};

use super::{corrupt, DirtyPoint, Object, ObjectId, PointKey, Proof, Reference, StoreError};
use crate::heap::{
    async_generators::{self, Header},
    continuation::GENERATOR_TABLES,
    promise,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Companion {
    PromiseState(ObjectId),
    PromiseReaction(ObjectId, u64, bool),
    Generator(ObjectId),
    AsyncHeader(ObjectId),
    AsyncRequest(ObjectId, u64, bool),
    AsyncActivation(u64, Option<ObjectId>),
}

fn identity(address: &[u8], slot_width: usize) -> Option<(ObjectId, &[u8])> {
    let (owner, slot) = address.split_at_checked(8)?;
    if slot.len() != slot_width {
        return None;
    }
    Some((ObjectId::read(owner).ok()?, slot))
}

fn generator_slot(address: &[u8]) -> Option<ObjectId> {
    GENERATOR_TABLES.iter().find_map(|prefix| {
        let (id, _) = identity(address.strip_prefix(*prefix)?, 4)?;
        Some(id)
    })
}

pub(super) fn summarize(key: &PointKey, record: Option<&[u8]>) -> Option<DirtyPoint> {
    let address = key.key.as_slice();
    let companion = if let Some(address) = address.strip_prefix(b"promise/") {
        match address {
            [1, owner @ ..] => Companion::PromiseState(identity(owner, 0)?.0),
            [3, address @ ..] => {
                let (owner, ordinal) = identity(address, 8)?;
                let index = u64::from_be_bytes(ordinal.try_into().expect("checked ordinal width"));
                Companion::PromiseReaction(owner, index, record.is_some())
            }
            _ => return None,
        }
    } else if let Some(address) = address.strip_prefix(b"script-generator-") {
        let owner = if let Some(owner) = address
            .strip_prefix(b"frame/")
            .or_else(|| address.strip_prefix(b"delegate/"))
        {
            identity(owner, 0)?.0
        } else {
            generator_slot(address)?
        };
        Companion::Generator(owner)
    } else {
        let address = address.strip_prefix(b"script-async-generator")?;
        if let Some(owner) = address.strip_prefix(b"/") {
            Companion::AsyncHeader(identity(owner, 0)?.0)
        } else if let Some(request) = address.strip_prefix(b"-request/") {
            let (owner, ordinal) = identity(request, 8)?;
            let ordinal = u64::from_be_bytes(ordinal.try_into().expect("checked ordinal width"));
            Companion::AsyncRequest(owner, ordinal, record.is_some())
        } else {
            let address = address.strip_prefix(b"-")?;
            let (activation, owner) = if let Some(address) = address.strip_prefix(b"frame/") {
                let owner = record
                    .and_then(|record| record.get(..8))
                    .and_then(|bytes| ObjectId::read(bytes).ok());
                (identity(address, 0)?.0, owner)
            } else if let Some(address) = [b"await-owner/".as_slice(), b"close/", b"delegate/"]
                .iter()
                .find_map(|prefix| address.strip_prefix(*prefix))
            {
                (identity(address, 0)?.0, None)
            } else {
                (generator_slot(address)?, None)
            };
            Companion::AsyncActivation(async_generators::object_word(activation), owner)
        }
    };
    Some(DirtyPoint::ExecutionCompanion(companion))
}

#[derive(Default)]
struct PromiseChanges {
    state: bool,
    reactions: BTreeMap<u64, bool>,
}

#[derive(Default)]
struct AsyncChanges {
    header: bool,
    requests: BTreeMap<u64, bool>,
}

#[derive(Default)]
pub(super) struct StagedExecution {
    promises: BTreeMap<ObjectId, PromiseChanges>,
    generators: BTreeSet<ObjectId>,
    async_generators: BTreeMap<ObjectId, AsyncChanges>,
    async_activations: BTreeSet<u64>,
}

impl StagedExecution {
    pub(super) fn insert(&mut self, companion: Companion) {
        match companion {
            Companion::PromiseState(id) => self.promises.entry(id).or_default().state = true,
            Companion::PromiseReaction(id, index, present) => {
                self.promises
                    .entry(id)
                    .or_default()
                    .reactions
                    .insert(index, present);
            }
            Companion::Generator(id) => {
                self.generators.insert(id);
            }
            Companion::AsyncHeader(id) => {
                self.async_generators.entry(id).or_default().header = true
            }
            Companion::AsyncRequest(id, ordinal, present) => {
                self.async_generators
                    .entry(id)
                    .or_default()
                    .requests
                    .insert(ordinal, present);
            }
            Companion::AsyncActivation(activation, owner) => {
                self.async_activations.insert(activation);
                if let Some(owner) = owner {
                    self.async_generators.entry(owner).or_default();
                }
            }
        }
    }

    pub(super) fn index_previous_activations(
        &mut self,
        read_previous: &mut impl FnMut(&PointKey, usize) -> Result<Option<Vec<u8>>, StoreError>,
    ) -> Result<(), StoreError> {
        for activation in &self.async_activations {
            let key = async_generators::key(b"-frame/", *activation, &[]);
            if let Some(owner) = read_previous(&key, 121)?
                .as_deref()
                .and_then(|record| record.get(..8))
                .and_then(|bytes| ObjectId::read(bytes).ok())
            {
                self.async_generators.entry(owner).or_default();
            }
        }
        Ok(())
    }
}

impl<R, L> Proof<'_, R, L>
where
    R: FnMut(&PointKey, usize) -> Result<Option<Vec<u8>>, StoreError>,
    L: FnMut(&PointKey) -> Result<Option<usize>, StoreError>,
{
    pub(super) fn staged_execution(
        &mut self,
        id: ObjectId,
        read_previous: &mut impl FnMut(&PointKey, usize) -> Result<Option<Vec<u8>>, StoreError>,
    ) -> Result<(), StoreError> {
        let dirty_object = self.dirty_objects.contains(&id);
        if let Some(changes) = self.staged_execution.promises.remove(&id) {
            if !matches!(self.header(id)?, Object::Promise) {
                return Err(corrupt(
                    "weak Promise state or reaction has wrong owner brand",
                ));
            }
            self.staged_promise(id, changes, read_previous)?;
        } else if dirty_object && matches!(self.header(id)?, Object::Promise) {
            // Even a new Promise whose state was omitted must have its state.
            self.staged_promise(id, PromiseChanges::default(), read_previous)?;
        }

        if self.staged_execution.generators.remove(&id) {
            let Object::Generator(status) = self.header(id)? else {
                return Err(corrupt("weak generator frame has wrong owner brand"));
            };
            if !dirty_object {
                self.generator_slots(id, status)?;
            }
        }
        if let Some(changes) = self.staged_execution.async_generators.remove(&id) {
            if !matches!(self.header(id)?, Object::AsyncGenerator) {
                return Err(corrupt("weak async generator state has wrong owner brand"));
            }
            if !dirty_object {
                self.staged_async_generator(id, changes, read_previous)?;
            }
        }
        Ok(())
    }

    fn staged_async_generator(
        &mut self,
        id: ObjectId,
        changes: AsyncChanges,
        read_previous: &mut impl FnMut(&PointKey, usize) -> Result<Option<Vec<u8>>, StoreError>,
    ) -> Result<(), StoreError> {
        use async_generators::{key, object_word};

        let header_key = key(b"/", object_word(id), &[]);
        let header = Header::decode(&self.require(&header_key, 41)?)?;
        header.validate_committed()?;
        self.compartment(header.home.0)?;
        let previous = if changes.header {
            let record = read_previous(&header_key, 41)?
                .ok_or_else(|| corrupt("missing committed weak async generator header"))?;
            Header::decode(&record)?
        } else {
            header
        };
        let prior = previous.head..previous.tail;
        let current = header.head..header.tail;
        let mut inserted = 0;
        let mut head_kind = None;
        let mut promises = BTreeSet::new();
        for (ordinal, present) in changes.requests {
            if present != current.contains(&ordinal) {
                return Err(corrupt(
                    "missing or unexpected weak async generator request",
                ));
            }
            if !present {
                continue;
            }
            inserted += u64::from(!prior.contains(&ordinal));
            let (kind, capability) = self.async_generator_request_slots(id, ordinal)?;
            if ordinal == header.head {
                head_kind = Some(kind);
            }
            let capability = self.async_generator_capability(capability)?;
            if !promises.insert(capability.promise.0) {
                return Err(corrupt(
                    "shared staged weak async generator request Promise",
                ));
            }
        }
        let overlap = current
            .end
            .min(prior.end)
            .saturating_sub(current.start.max(prior.start));
        if current.end - current.start - overlap != inserted {
            return Err(corrupt("missing staged weak async generator requests"));
        }

        if head_kind.is_none() && !current.is_empty() {
            head_kind = Some(self.async_generator_request_slots(id, header.head)?.0);
        }
        self.async_generator_state(id, header, head_kind)
    }

    fn staged_promise(
        &mut self,
        object: ObjectId,
        changes: PromiseChanges,
        read_previous: &mut impl FnMut(&PointKey, usize) -> Result<Option<Vec<u8>>, StoreError>,
    ) -> Result<(), StoreError> {
        let id = PromiseId(u64::from_be_bytes(object.to_bytes()));
        let state_key = promise::execution(codec::promise_state_key(id));
        let decode = |bytes: &[u8]| {
            codec::decode_promise_state(bytes)
                .map_err(|_| corrupt("invalid weak reference Promise state"))
        };
        let state = decode(&self.require(&state_key, 9)?)?;
        match state {
            PromiseState::Pending { count } => {
                if count > promise::MAX_PROMISE_REACTIONS {
                    return Err(corrupt("invalid weak reference Promise reaction count"));
                }
                let previous_count = if changes.state {
                    match read_previous(&state_key, 9)?
                        .as_deref()
                        .map(decode)
                        .transpose()?
                    {
                        None => 0,
                        Some(PromiseState::Pending { count }) => count,
                        Some(PromiseState::Settled(_)) => {
                            return Err(corrupt("settled weak Promise became pending"));
                        }
                    }
                } else {
                    count
                };
                let mut appended = 0;
                for (index, present) in changes.reactions {
                    if present != (index < count) {
                        return Err(corrupt("missing or unexpected weak Promise reaction"));
                    }
                    if present {
                        self.promise_reaction(id, index)?;
                        appended += u64::from(index >= previous_count);
                    }
                }
                // Distinct, in-range staged slots must cover the entire extension.
                if count.checked_sub(previous_count) != Some(appended) {
                    return Err(corrupt("invalid weak Promise reaction range"));
                }
            }
            PromiseState::Settled(Completion::Fulfill(id) | Completion::Reject(id)) => {
                if changes.reactions.into_values().any(|present| present) {
                    return Err(corrupt("settled weak Promise retains staged reactions"));
                }
                let value = self.promise_value(id)?;
                self.pending.extend(Reference::from_value(value));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
