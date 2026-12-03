//! Explicit logical-image checks. Cold delivery never enumerates these points.

use std::collections::{BTreeMap, BTreeSet};

use pigiron_promise_codec as codec;
use pigiron_promise_jobs::{ContinuationId, JobKind, PromiseState, ReactionAction, ReactionBranch};

use super::{
    continuation::{
        self, FrameLayout, ResumeOwner, SuspendedHeader, SuspendedSpread, SuspensionId,
    },
    corrupt, decode_value_for_profile,
    for_in::validate_transfer_object,
    promise::{MAX_PROMISE_JOBS, MAX_PROMISE_REACTIONS, MAX_VALUE_BYTES},
    spread::{
        decode_spread_value, spread_key, SpreadHeader, SpreadOwner, MAX_SPREAD_TOTAL_BYTES,
        MAX_SPREAD_TOTAL_ENTRIES, MAX_SPREAD_VALUE_BYTES, SPREAD_BUILDER_PREFIX,
        SPREAD_CALLEE_PREFIX, SPREAD_COUNTER_KEY, SPREAD_ENTRY_PREFIX, SPREAD_RECEIVER_PREFIX,
    },
    u32_record, u64_record,
};
use crate::{
    compiler::{AwaitSite, ScriptProfile, SpreadKind},
    store::{PointKey, Space, StoreError},
};

const SLOT: &[u8] = b"script-async-spread/";
const ASYNC_GENERATOR_SPREAD: &[u8] = b"script-async-generator-spread/";
const ASYNC_GENERATOR_LITERAL: &[u8] = b"script-async-generator-object-literal/";

pub(super) struct ExpressionTransfer<'a> {
    points: &'a BTreeMap<PointKey, Vec<u8>>,
    profile: ScriptProfile,
    last: u64,
    owners: BTreeSet<u64>,
    literal_targets: BTreeSet<super::ObjectId>,
    private_points: usize,
    visited: usize,
}

impl<'a> ExpressionTransfer<'a> {
    pub(super) fn new(
        points: &'a BTreeMap<PointKey, Vec<u8>>,
        profile: ScriptProfile,
    ) -> Result<Self, StoreError> {
        let mut last = 0;
        let mut private_points = 0;
        for (key, data) in points {
            if !profile.supports_async_generators()
                && (key.key.starts_with(ASYNC_GENERATOR_SPREAD)
                    || key.key.starts_with(ASYNC_GENERATOR_LITERAL))
            {
                return Err(corrupt(
                    "unavailable async generator expression point in transfer",
                ));
            }
            if key.key.starts_with(b"script-async-object-literal/")
                || key.key.starts_with(b"script-generator-object-literal/")
                || key.key.starts_with(ASYNC_GENERATOR_LITERAL)
                || key.key.starts_with(b"script-object-literal-owner/")
            {
                if key.space != Space::Execution || !profile.has_object_rest_spread() {
                    return Err(corrupt("unavailable object literal point in transfer"));
                }
                private_points += 1;
            }
            if key.space == Space::Allocation && key.key == SPREAD_COUNTER_KEY {
                last = u64_record(data)?;
                if !profile.has_spread() || last == 0 {
                    return Err(corrupt("invalid spread allocation watermark in transfer"));
                }
            }
            if [
                SPREAD_BUILDER_PREFIX,
                SPREAD_CALLEE_PREFIX,
                SPREAD_RECEIVER_PREFIX,
                SPREAD_ENTRY_PREFIX,
                SLOT,
                b"script-generator-spread/",
                ASYNC_GENERATOR_SPREAD,
            ]
            .iter()
            .any(|prefix| key.key.starts_with(prefix))
            {
                if key.space != Space::Execution || !profile.has_spread() {
                    return Err(corrupt("unavailable spread point in transfer"));
                }
                private_points += 1;
            }
        }
        Ok(Self {
            points,
            profile,
            last,
            owners: BTreeSet::new(),
            literal_targets: BTreeSet::new(),
            private_points,
            visited: 0,
        })
    }

    fn read(&self, key: PointKey) -> Result<&[u8], StoreError> {
        self.points
            .get(&key)
            .map(Vec::as_slice)
            .ok_or_else(|| corrupt("missing spread checkpoint point"))
    }

    fn execution(&self, key: impl Into<Vec<u8>>) -> Result<&[u8], StoreError> {
        self.read(PointKey {
            space: Space::Execution,
            key: key.into(),
        })
    }

    fn frame_owner(&self, frame: u64, header: &SuspendedHeader) -> Result<(), StoreError> {
        let root = PointKey {
            space: Space::Root,
            key: [b"script-async/".as_slice(), &frame.to_be_bytes()].concat(),
        };
        if self.read(root)? != [1] {
            return Err(corrupt("missing spread continuation root"));
        }
        let err = || corrupt("invalid spread continuation owner");
        let action = ReactionAction::Resume(ContinuationId(frame));
        let state =
            codec::decode_promise_state(self.execution(codec::promise_state_key(header.awaited))?)
                .map_err(|_| err())?;
        match (header.owner, state) {
            (ResumeOwner::PendingReaction(index), PromiseState::Pending { count })
                if index < count && count <= MAX_PROMISE_REACTIONS =>
            {
                let reaction = codec::decode_reaction(
                    self.execution(codec::reaction_key(header.awaited, index))?,
                )
                .map_err(|_| err())?;
                let branch = ReactionBranch {
                    compartment: header.home,
                    action,
                };
                if reaction.on_rejected != branch || reaction.on_fulfilled != branch {
                    return Err(err());
                }
            }
            (ResumeOwner::RunnableJob(index), PromiseState::Settled(completion)) => {
                let queue = codec::decode_job_queue(self.execution(codec::job_queue_key())?)
                    .map_err(|_| err())?;
                let job =
                    codec::decode_job(self.execution(codec::job_key(index))?).map_err(|_| err())?;
                if queue.count > MAX_PROMISE_JOBS
                    || index.wrapping_sub(queue.head) >= queue.count
                    || job.compartment != header.home
                    || job.kind != (JobKind::Reaction { action, completion })
                {
                    return Err(err());
                }
            }
            _ => return Err(err()),
        }
        Ok(())
    }

    pub(super) fn validate_frame(
        &mut self,
        id: SuspensionId,
        header: &FrameLayout,
        async_header: Option<&SuspendedHeader>,
        site: &AwaitSite,
    ) -> Result<(), StoreError> {
        if site.active_spreads.len() != header.spread_count as usize {
            return Err(corrupt("incorrect spread slot count in transfer"));
        }
        if site.active_object_literals.len() != header.literal_count as usize {
            return Err(corrupt("incorrect object literal slot count in transfer"));
        }
        if site.active_spreads.is_empty()
            && site.active_object_literals.is_empty()
            && !self.profile.has_object_methods()
        {
            return Ok(());
        }
        if let SuspensionId::Async(frame) = id {
            self.frame_owner(
                frame.0,
                async_header.ok_or_else(|| corrupt("missing async transfer header"))?,
            )?;
        }
        for &position in &site.string_operands {
            let bytes = self.read(continuation::operand_key(id, position as u32))?;
            if bytes.len() > MAX_VALUE_BYTES
                || !matches!(
                    decode_value_for_profile(bytes, self.profile)?,
                    super::Value::String(_)
                )
            {
                return Err(corrupt("invalid retained template String in transfer"));
            }
        }
        for &(position, kind) in &site.expression_operands {
            let bytes = self.read(continuation::operand_key(id, position as u32))?;
            if bytes.len() > MAX_SPREAD_VALUE_BYTES {
                return Err(corrupt("oversized continuation expression operand"));
            }
            let value = decode_value_for_profile(bytes, self.profile)?;
            continuation::check_expression_operand(kind, &value)?;
            if kind == crate::compiler::ExpressionOperandKind::PrivateLogicalReceiver {
                let frontier = super::class_transfer::allocation_frontier(self.points, b"object")?;
                super::class_transfer::validate_private_guest_value(
                    self.points,
                    &value,
                    self.profile,
                    frontier,
                )?;
            } else {
                validate_transfer_object(self.points, &value, self.profile)?;
            }
        }
        self.check_literal_roles(id, &site.active_object_literals)?;
        let mut entries = 0u32;
        let mut bytes = 0u32;
        for (slot, layout) in (0u32..).zip(&site.active_spreads) {
            let link = SuspendedSpread::decode(self.read(continuation::spread_key(id, slot))?)?;
            if link.builder > self.last
                || link.begin_offset != layout.byte_offset
                || !self.owners.insert(link.builder)
            {
                return Err(corrupt("invalid spread slot ownership in transfer"));
            }
            let builder = link.builder;
            let h = SpreadHeader::decode(self.read(spread_key(
                SPREAD_BUILDER_PREFIX,
                builder,
                None,
            ))?)?;
            if h.begin != layout.byte_offset
                || h.kind != layout.kind
                || h.owner
                    != (match id {
                        SuspensionId::Async(frame) => SpreadOwner::Suspended {
                            frame: frame.0,
                            slot,
                        },
                        SuspensionId::AsyncGenerator(frame) => SpreadOwner::AsyncGenerator {
                            frame: frame.0,
                            slot,
                        },
                        SuspensionId::Generator(_) => SpreadOwner::Generator {
                            frame: id.word(),
                            slot,
                        },
                    })
            {
                return Err(corrupt("inconsistent spread header and slot in transfer"));
            }
            entries = entries
                .checked_add(h.entries)
                .filter(|n| *n <= MAX_SPREAD_TOTAL_ENTRIES)
                .ok_or_else(|| corrupt("spread activation entry limit in transfer"))?;
            bytes = bytes
                .checked_add(h.bytes)
                .filter(|n| *n <= MAX_SPREAD_TOTAL_BYTES)
                .ok_or_else(|| corrupt("spread activation byte limit in transfer"))?;
            self.visited += 2;
            self.check_values(builder, h)?;
        }
        Ok(())
    }

    fn check_literal_roles(
        &mut self,
        id: SuspensionId,
        layouts: &[crate::compiler::ActiveObjectLiteral],
    ) -> Result<(), StoreError> {
        use super::{
            continuation::SuspendedObjectLiteral, object_key, property::EXTENSIBILITY_PREFIX,
        };
        for (slot, layout) in (0u32..).zip(layouts) {
            let role = SuspendedObjectLiteral::decode(
                self.read(continuation::object_literal_key(id, slot))?,
            )?;
            if role.begin_offset != layout.byte_offset
                || role.operand as usize != layout.operand
                || !self.literal_targets.insert(role.target)
            {
                return Err(corrupt(
                    "invalid object literal path or duplicate target in transfer",
                ));
            }
            let saved = self.read(continuation::operand_key(id, role.operand))?;
            if saved.strip_prefix(&[6]) != Some(role.target.to_bytes().as_slice())
                || self.read(object_key(role.target, 1))? != [1]
                || self
                    .points
                    .contains_key(&object_key(role.target, EXTENSIBILITY_PREFIX))
            {
                return Err(corrupt(
                    "inconsistent private object literal target in transfer",
                ));
            }
            let owner = self.read(continuation::object_literal_owner_key(role.target))?;
            if owner != id.literal_owner(slot) {
                return Err(corrupt(
                    "inconsistent private object literal target in transfer",
                ));
            }
            self.visited += 2;
        }
        Ok(())
    }

    fn check_values(&mut self, id: u64, h: SpreadHeader) -> Result<(), StoreError> {
        let mut left = h.bytes as usize;
        if matches!(h.kind, SpreadKind::Call | SpreadKind::Construct) {
            self.check_value(
                self.read(spread_key(SPREAD_CALLEE_PREFIX, id, None))?,
                &mut left,
            )?;
            self.visited += 1;
        }
        if h.kind == SpreadKind::Call {
            self.check_value(
                self.read(spread_key(SPREAD_RECEIVER_PREFIX, id, None))?,
                &mut left,
            )?;
            self.visited += 1;
        }
        let mut previous = None;
        for dense in 0..h.entries {
            let data = self.read(spread_key(SPREAD_ENTRY_PREFIX, id, Some(dense)))?;
            let (index, value) = data
                .split_at_checked(4)
                .ok_or_else(|| corrupt("short spread entry in transfer"))?;
            let index = u32_record(index)?;
            if index >= h.next
                || previous.is_some_and(|i| i >= index)
                || h.kind != SpreadKind::Array && dense != index
            {
                return Err(corrupt("invalid logical spread index in transfer"));
            }
            previous = Some(index);
            self.check_value(value, &mut left)?;
            self.visited += 1;
        }
        if left != 0 {
            return Err(corrupt("spread byte total mismatch in transfer"));
        }
        Ok(())
    }

    fn check_value(&self, bytes: &[u8], left: &mut usize) -> Result<(), StoreError> {
        if bytes.len() > MAX_SPREAD_VALUE_BYTES || bytes.len() > *left {
            return Err(corrupt("oversized spread Value in transfer"));
        }
        *left -= bytes.len();
        validate_transfer_object(
            self.points,
            &decode_spread_value(bytes, self.profile)?,
            self.profile,
        )
    }

    pub(super) fn finish(self) -> Result<(), StoreError> {
        if self.private_points != self.visited {
            return Err(corrupt("orphan private expression records in transfer"));
        }
        Ok(())
    }
}
