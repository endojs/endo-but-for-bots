//! Per-frame and per-slot generator ownership checks for one diagnostic image.
//! None of the links here is an independent root. The consuming verifier
//! verifies the Code grant and completes the FIFO and Promise passes first.

use std::{
    collections::{BTreeMap, BTreeSet},
    ops::Bound,
};

use super::{
    async_relationships::{slot_context, SlotDetail as Detail, SlotFamily as Family},
    async_sites, generator_slots,
    references::LocalNode,
    verified_slots::{Candidate, Context, ExpectedClass},
    PROFILE,
};
use crate::{
    compiler::{AsyncGeneratorMode, ScriptProgram},
    heap::{
        async_generators::{self, AwaitOwner, FrameHeader, Header, Kind, State},
        continuation::{
            async_frame_site, GeneratorHeader, ResumeOwner, SuspensionId, ASYNC_CLOSE_BIT,
            PENDING_PREFIX_BYTES,
        },
        corrupt, decode_admitted_object,
        promise::nonzero_word,
        GeneratorStatus, Object, ObjectId,
    },
    store::{PointKey, Space, StoreError},
    vm::verified_generator_site,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub(crate) enum Key {
    Frame(LocalNode),
    Slot(LocalNode, Family, u32),
    Reverse(ObjectId),
}

#[derive(Default)]
struct Frame {
    status: Option<GeneratorStatus>,
    generator: Option<(ObjectId, Header)>,
    layout: Option<GeneratorHeader>,
    asynchronous: Option<FrameHeader>,
    activation: Option<ObjectId>,
    awaited: Option<(u64, u64)>,
    reaction: Option<(u64, u64, u64)>,
    counts: [u32; 9],
    delegate: Option<Option<u32>>,
    close: Option<[u8; PENDING_PREFIX_BYTES + 1]>,
    checked: Option<Context>,
}

#[derive(Default)]
pub(crate) struct Image {
    keys: BTreeSet<Key>,
    frames: BTreeMap<LocalNode, Frame>,
    slots: BTreeMap<(LocalNode, Family, u32), Detail>,
    reverse: BTreeMap<ObjectId, (LocalNode, u32)>,
    scopes: BTreeSet<(LocalNode, ObjectId)>,
    requests: BTreeMap<(ObjectId, u64), Kind>,
}

fn owner(id: SuspensionId) -> LocalNode {
    match id {
        SuspensionId::Generator(id) => LocalNode::Object(id),
        SuspensionId::AsyncGenerator(id) => LocalNode::Continuation(id.0),
        SuspensionId::Async(_) => unreachable!("ordinary async slots use separate addresses"),
    }
}

fn set<T>(slot: &mut Option<T>, value: T) -> Result<(), StoreError> {
    if slot.is_some() {
        return Err(corrupt("duplicate generator frame role"));
    }
    *slot = Some(value);
    Ok(())
}

impl Image {
    fn frame(&mut self, id: LocalNode) -> &mut Frame {
        self.keys.insert(Key::Frame(id));
        self.frames.entry(id).or_default()
    }

    pub(crate) fn observe(&mut self, key: &PointKey, record: &[u8]) -> Result<(), StoreError> {
        use generator_slots::Role;
        let address = key.key.as_slice();
        if key.space == Space::Heap && address.first() == Some(&1) {
            if let Object::Generator(status) = decode_admitted_object(record, PROFILE)? {
                let id = LocalNode::Object(ObjectId::read(&address[1..])?);
                set(&mut self.frame(id).status, status)?;
            }
        }
        if key.space != Space::Execution {
            return Ok(());
        }
        if let Some(id) = address.strip_prefix(b"script-generator-frame/") {
            let from = LocalNode::Object(ObjectId::read(id)?);
            set(
                &mut self.frame(from).layout,
                GeneratorHeader::decode(record, true)?,
            )?;
        } else if let Some(id) = address.strip_prefix(b"script-async-generator/") {
            let header = Header::decode(record)?;
            header.validate_committed()?;
            if header.activation.0 != 0 {
                let frame = self.frame(LocalNode::Continuation(header.activation.0));
                set(&mut frame.generator, (ObjectId::read(id)?, header))?;
            }
        } else if let Some(id) = address.strip_prefix(b"script-async-generator-frame/") {
            let frame = self.frame(LocalNode::Continuation(nonzero_word(id)?));
            let stored = FrameHeader::decode(record)?;
            set(&mut frame.asynchronous, stored)?;
            set(&mut frame.layout, stored.layout)?;
        } else if let Some(id) = address.strip_prefix(b"script-async-generator-await-owner/") {
            let awaited = AwaitOwner::decode(record)?;
            let ResumeOwner::PendingReaction(index) = awaited.owner else {
                return Err(corrupt("runnable generator in quiescent inventory"));
            };
            let frame = self.frame(LocalNode::Continuation(nonzero_word(id)?));
            set(&mut frame.awaited, (awaited.awaited.0, index))?;
        } else if let Some(role) = generator_slots::decode_point(key, record)? {
            match role {
                Role::Slot {
                    owner: id,
                    index,
                    slot,
                } => {
                    let from = owner(id);
                    let (family, detail) = Detail::from_slot(slot);
                    if let Candidate::Scope(Some(scope)) = detail.candidate {
                        if !self.scopes.insert((from, scope)) {
                            return Err(corrupt("duplicate generator scope identity"));
                        }
                    }
                    if !self.keys.insert(Key::Slot(from, family, index)) {
                        return Err(corrupt("duplicate generator slot"));
                    }
                    self.slots.insert((from, family, index), detail);
                    // A family's unique indexes are bounded by its slot codec.
                    self.frame(from).counts[family as usize] += 1;
                }
                Role::Delegate {
                    owner: id,
                    site_offset,
                    ..
                } => set(&mut self.frame(owner(id)).delegate, site_offset)?,
                Role::IteratorClose { owner: id, .. } => {
                    let selector = record
                        .first_chunk()
                        .ok_or_else(|| corrupt("short generator close selector"))?;
                    set(&mut self.frame(owner(id)).close, *selector)?;
                }
                Role::LiteralOwner {
                    target,
                    owner: id,
                    index,
                } => {
                    if !self.keys.insert(Key::Reverse(target)) {
                        return Err(corrupt("duplicate generator literal owner"));
                    }
                    self.reverse.insert(target, (owner(id), index));
                }
            }
        }
        Ok(())
    }

    pub(crate) fn accept_activation(
        &mut self,
        generator: ObjectId,
        activation: u64,
    ) -> Result<(), StoreError> {
        set(
            &mut self.frame(LocalNode::Continuation(activation)).activation,
            generator,
        )
    }

    pub(crate) fn accept_resume(
        &mut self,
        continuation: u64,
        promise: u64,
        index: u64,
        home: u64,
    ) -> Result<(), StoreError> {
        set(
            &mut self.frame(LocalNode::Continuation(continuation)).reaction,
            (promise, index, home),
        )
    }

    pub(crate) fn accept_request(
        &mut self,
        generator: ObjectId,
        ordinal: u64,
        kind: Kind,
    ) -> Result<(), StoreError> {
        if self.requests.insert((generator, ordinal), kind).is_some() {
            return Err(corrupt("duplicate generator request claim"));
        }
        Ok(())
    }

    pub(crate) fn next_key(&self, after: Option<Key>) -> Option<Key> {
        self.keys
            .range((
                after.map_or(Bound::Unbounded, Bound::Excluded),
                Bound::Unbounded,
            ))
            .next()
            .copied()
    }

    pub(crate) fn join_spread(
        &self,
        key: Key,
        builders: &mut super::spreads::joined::Image,
    ) -> Result<(), StoreError> {
        use super::spreads::joined::Activation;
        let Key::Slot(id, Family::Spread, slot) = key else {
            return Ok(());
        };
        let owner = match id {
            LocalNode::Object(id) => Activation::Generator(u64::from_be_bytes(id.to_bytes())),
            LocalNode::Continuation(id) => Activation::AsyncGenerator(id),
            _ => return Err(corrupt("invalid generator spread owner")),
        };
        let context = self
            .frames
            .get(&id)
            .and_then(|frame| frame.checked.as_ref())
            .ok_or_else(|| corrupt("missing generator spread context"))?;
        let Some(Candidate::Spread { offset, builder }) = self
            .slots
            .get(&(id, Family::Spread, slot))
            .map(|detail| detail.candidate)
        else {
            return Err(corrupt("missing generator spread claim"));
        };
        builders.accept(owner, slot, builder, offset, context.spread_kind(slot)?)
    }

    pub(crate) fn required_code(&self, key: Key) -> Result<Option<GeneratorHeader>, StoreError> {
        let Key::Frame(id) = key else { return Ok(None) };
        let frame = self
            .frames
            .get(&id)
            .ok_or_else(|| corrupt("missing generator obligation"))?;
        if frame.status == Some(GeneratorStatus::Completed) {
            if frame.layout.is_some() || frame.delegate.is_some() || frame.counts != [0; 9] {
                return Err(corrupt("completed generator retains activation"));
            }
            return Ok(None);
        }
        frame
            .layout
            .map(Some)
            .ok_or_else(|| corrupt("missing generator frame"))
    }

    fn checked(&self, owner: LocalNode) -> Result<&Context, StoreError> {
        self.frames
            .get(&owner)
            .and_then(|frame| frame.checked.as_ref())
            .ok_or_else(|| corrupt("unverified generator class frame"))
    }

    pub(crate) fn class_count(&self, owner: LocalNode) -> Result<u32, StoreError> {
        Ok(self.checked(owner)?.class_count())
    }

    pub(crate) fn expected_class(
        &self,
        owner: LocalNode,
        slot: u32,
    ) -> Result<Option<ExpectedClass>, StoreError> {
        let id = match owner {
            LocalNode::Object(id) => SuspensionId::Generator(id),
            LocalNode::Continuation(id) => {
                SuspensionId::AsyncGenerator(pigiron_promise_jobs::ContinuationId(id))
            }
            _ => return Err(corrupt("invalid generator class frame owner")),
        };
        self.checked(owner)?.expected_class(id, slot, |index| {
            self.slots
                .get(&(owner, Family::Scope, index))
                .map(|slot| slot.candidate)
        })
    }

    pub(crate) fn verify(
        &mut self,
        key: Key,
        program: Option<&ScriptProgram>,
        sites: &async_sites::Image,
    ) -> Result<(), StoreError> {
        match key {
            Key::Frame(id) => {
                let Some(layout) = self.required_code(key)? else {
                    return Ok(());
                };
                let program = program.ok_or_else(|| corrupt("missing generator Code"))?;
                sites.check_code(layout.artifact, program)?;
                let frame = self
                    .frames
                    .get_mut(&id)
                    .ok_or_else(|| corrupt("missing generator obligation"))?;
                if frame.counts != layout.counts {
                    return Err(corrupt("missing or surplus generator slots"));
                }
                let function = layout.function as usize;
                let offset = layout.offset;
                let site = match id {
                    LocalNode::Object(_) => {
                        let status = frame
                            .status
                            .ok_or_else(|| corrupt("unbranded generator frame"))?;
                        let (site, delegated) =
                            verified_generator_site(program, function, offset, status)
                                .ok_or_else(|| corrupt("unverified generator site"))?;
                        if frame.delegate.is_some() != delegated {
                            return Err(corrupt("wrong generator delegate role"));
                        }
                        site
                    }
                    LocalNode::Continuation(_) => {
                        let (generator, header) = frame
                            .generator
                            .ok_or_else(|| corrupt("missing async-generator owner"))?;
                        let stored = frame
                            .asynchronous
                            .ok_or_else(|| corrupt("missing async-generator layout"))?;
                        if frame.activation != Some(generator)
                            || !stored.matches_owner(generator, header)
                        {
                            return Err(corrupt("async-generator activation mismatch"));
                        }
                        if header.state == State::Executing {
                            let kind = self
                                .requests
                                .get(&(generator, header.head))
                                .ok_or_else(|| corrupt("missing generator head request"))?;
                            let (promise, index) = frame
                                .awaited
                                .ok_or_else(|| corrupt("missing generator Await owner"))?;
                            if !stored.matches_request(*kind)
                                || frame.reaction != Some((promise, index, header.home.0))
                            {
                                return Err(corrupt("generator head or reaction mismatch"));
                            }
                        } else if frame.awaited.is_some() || frame.reaction.is_some() {
                            return Err(corrupt("parked generator owns a resume reaction"));
                        }
                        if frame.delegate
                            != async_generators::delegated(stored.mode).then_some(Some(offset))
                            || frame.close.is_some()
                                != (stored.mode == AsyncGeneratorMode::LoopClose)
                        {
                            return Err(corrupt("wrong async-generator auxiliary role"));
                        }
                        if let Some(selector) = frame.close {
                            let mut bytes = [0; PENDING_PREFIX_BYTES + 2];
                            bytes[..selector.len()].copy_from_slice(&selector);
                            async_frame_site(
                                program,
                                sites.script_profile(),
                                function,
                                offset | ASYNC_CLOSE_BIT,
                                Some(&bytes),
                            )?
                            .0
                        } else {
                            program
                                .async_generator_site_at_offset(function, offset, stored.mode)
                                .ok_or_else(|| corrupt("unverified async-generator site"))?
                        }
                    }
                    _ => return Err(corrupt("invalid generator owner")),
                };
                let mut layout = layout.layout(site.operand_count, site.saved_completion_count)?;
                if frame.close.is_some() {
                    layout.offset |= ASYNC_CLOSE_BIT;
                }
                let captures =
                    sites.check_generator(layout, program, frame.asynchronous.is_some(), &site)?;
                let context = slot_context(layout, &site, program, captures, |index| {
                    self.slots
                        .get(&(id, Family::Pending, index))
                        .map(|slot| slot.candidate)
                })?;
                set(&mut frame.checked, context)?;
            }
            Key::Slot(id, family, index) => {
                let frame = self
                    .frames
                    .get(&id)
                    .ok_or_else(|| corrupt("missing slot owner"))?;
                let checked = frame
                    .checked
                    .as_ref()
                    .ok_or_else(|| corrupt("unverified generator frame"))?;
                if frame.counts[family as usize] <= index {
                    return Err(corrupt("generator slot exceeds frame extent"));
                }
                let detail = self
                    .slots
                    .get(&(id, family, index))
                    .ok_or_else(|| corrupt("missing generator slot obligation"))?;
                checked.verify(index, detail.candidate)?;
                if detail
                    .literal
                    .is_some_and(|target| self.reverse.get(&target) != Some(&(id, index)))
                {
                    return Err(corrupt("missing generator literal reverse owner"));
                }
            }
            Key::Reverse(target) => {
                let (id, index) = self
                    .reverse
                    .get(&target)
                    .copied()
                    .ok_or_else(|| corrupt("missing generator reverse obligation"))?;
                if !self.frames.get(&id).is_some_and(|frame| {
                    frame.checked.is_some() && index < frame.counts[Family::Literal as usize]
                }) || self
                    .slots
                    .get(&(id, Family::Literal, index))
                    .and_then(|slot| slot.literal)
                    != Some(target)
                {
                    return Err(corrupt("orphan generator literal reverse owner"));
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
