//! Async activations retain guest state in point records and resume as Promise jobs.

mod class_builders;
mod patterns;

use std::collections::BTreeSet;

use pigiron_promise_jobs::{
    CapabilityId, CompartmentId, Completion, ContinuationId, Job, JobKind, JobQueue, PromiseId,
    PromiseState, Reaction, ReactionAction, ReactionBranch, Registration,
};

use crate::{
    compiler::{
        ActiveLoop, ActiveObjectLiteral, AwaitSite, ExpressionOperandKind, LoopKind, Op, Phase,
        ScriptProgram,
    },
    heap::{
        continuation::{
            async_close_key, async_frame_site, check_expression_operand, object_literal_key,
            object_literal_owner_key, AsyncResumeMode, FrameLayout, PendingCompletion, ResumeOwner,
            Suspended, SuspendedForIn, SuspendedHeader, SuspendedLoop, SuspendedObjectLiteral,
            SuspendedSpread, SuspensionId, ASYNC_CLOSE_BIT, MAX_FOR_OF_LOOPS,
        },
        for_in::{ForInOwner, MAX_ACTIVATION_NAME_BYTES},
        promise::{IntrinsicCapability, MAX_PROMISE_REACTIONS},
        spread::{
            spread_header_change, SpreadOwner, MAX_SPREAD_TOTAL_BYTES, MAX_SPREAD_TOTAL_ENTRIES,
        },
        Heap, Native, ObjectId, ObjectKind, Value,
    },
    store::{Change, StoreGroup},
};

use super::{
    compartment_global,
    for_of::{LiveLoop, LoopRecord},
    invalid_code,
    iterators::IteratorRecord,
    promises::promise_object,
    protected::{pending_signature, with_scope_prefix, ProtectedFrame},
    read_point, scoped_key,
    spread::ActiveSpread,
    Frame, Stop, Vm, VmResult,
};

fn loop_accumulator_present(
    layout: &ActiveLoop,
    step: bool,
    site: &AwaitSite,
    saved: &[Option<Value>],
) -> bool {
    if step && site.active_loops.last() == Some(layout) {
        layout.kind == LoopKind::ForAwait && saved.len() == layout.completion_depth
    } else {
        matches!(saved.get(layout.completion_depth), Some(Some(_)))
    }
}

/// Authority and lexical environment of the verified activation containing a class builder.
pub(super) struct ClassFrame<'a> {
    pub(super) header: FrameLayout,
    pub(super) program: &'a ScriptProgram,
    pub(super) scope_prefix: usize,
    pub(super) scopes: &'a [Option<ObjectId>],
}

#[derive(Clone, Copy)]
pub(super) struct Activation {
    callee: ObjectId,
    function: u32,
    result: CapabilityId,
}

#[derive(Default)]
struct SpreadTotals {
    entries: u32,
    bytes: u32,
}

impl SpreadTotals {
    fn add(&mut self, entries: u32, bytes: u32) -> VmResult<()> {
        self.entries += entries;
        self.bytes += bytes;
        if self.entries > MAX_SPREAD_TOTAL_ENTRIES || self.bytes > MAX_SPREAD_TOTAL_BYTES {
            return Err(invalid_code("invalid continuation spread totals"));
        }
        Ok(())
    }
}

fn for_in_owner(id: SuspensionId, slot: u32) -> ForInOwner {
    match id {
        SuspensionId::Async(id) => ForInOwner::Suspended(id, slot),
        SuspensionId::Generator(id) => ForInOwner::Generator(id, slot),
        SuspensionId::AsyncGenerator(id) => ForInOwner::AsyncGenerator(id, slot),
    }
}

fn spread_owner(id: SuspensionId, slot: u32) -> SpreadOwner {
    match id {
        SuspensionId::AsyncGenerator(_) => SpreadOwner::AsyncGenerator {
            frame: id.word(),
            slot,
        },
        SuspensionId::Async(_) => SpreadOwner::Suspended {
            frame: id.word(),
            slot,
        },
        SuspensionId::Generator(_) => SpreadOwner::Generator {
            frame: id.word(),
            slot,
        },
    }
}

impl<G: StoreGroup> Vm<'_, G> {
    pub(super) fn start_async(
        &mut self,
        callee: ObjectId,
        function: u32,
        home: u64,
    ) -> VmResult<(Activation, IntrinsicCapability)> {
        let pair = self.new_promise(CompartmentId(home))?;
        self.charge(1)?;
        let result = CapabilityId(self.fresh_promise_identity()?);
        self.heap.write_promise_capability(result, pair)?;
        Ok((
            Activation {
                callee,
                function,
                result,
            },
            pair,
        ))
    }

    pub(super) fn finish_async(
        &mut self,
        completion: VmResult<Value>,
        pair: IntrinsicCapability,
    ) -> VmResult<Value> {
        let (resolver, value) = match completion {
            Err(Stop::Suspended) => return Ok(promise_object(pair.promise)),
            Ok(value) => (pair.resolve, value),
            Err(stop) => (pair.reject, self.guest_throw(stop)?),
        };
        self.call(&Value::Undefined, &Value::Object(resolver), &[value])?;
        let activation = self
            .frame
            .async_activation
            .ok_or_else(|| invalid_code("missing active async capability"))?;
        self.heap.group().stage(
            &[Heap::<G>::delete_promise_capability_change(
                activation.result,
            )],
            &[],
        )?;
        Ok(promise_object(pair.promise))
    }

    pub(super) fn await_promise(
        &mut self,
        operand: &Value,
        home: CompartmentId,
    ) -> VmResult<PromiseId> {
        if let Value::Object(object) = operand {
            if self.checked_kind(*object)? == ObjectKind::Promise
                && self.promise_get(operand, "constructor")? == Value::Native(Native::Promise)
            {
                return Ok(PromiseId(u64::from_be_bytes(object.to_bytes())));
            }
        }
        let pair = self.new_promise(home)?;
        self.call(
            &Value::Undefined,
            &Value::Object(pair.resolve),
            std::slice::from_ref(operand),
        )?;
        Ok(pair.promise)
    }

    pub(super) fn suspend_async(&mut self, op_index: usize, operand: &Value) -> VmResult<()> {
        if let Some(active) = self
            .frame
            .generator_activation
            .filter(|active| active.async_head.is_some())
        {
            let awaited = self.await_promise(operand, CompartmentId(self.frame.compartment))?;
            return self.async_generator_suspend_inherited(
                awaited,
                |program| {
                    program.async_generator_site(
                        active.function as usize,
                        op_index,
                        crate::compiler::AsyncGeneratorMode::BodyAwait,
                    )
                },
                None,
            );
        }
        let activation = self
            .frame
            .async_activation
            .ok_or_else(|| invalid_code("Await outside async activation"))?;
        let home = CompartmentId(self.frame.compartment);
        let awaited = self.await_promise(operand, home)?;

        self.suspend_async_at(
            awaited,
            |program| program.await_site(activation.function as usize, op_index),
            None,
        )
    }

    pub(super) fn suspend_async_at(
        &mut self,
        awaited: PromiseId,
        select: impl FnOnce(&ScriptProgram) -> Option<AwaitSite>,
        close: Option<PendingCompletion>,
    ) -> VmResult<()> {
        if self
            .frame
            .generator_activation
            .is_some_and(|active| active.async_head.is_some())
        {
            return self.async_generator_suspend_inherited(awaited, select, close);
        }
        let activation = self
            .frame
            .async_activation
            .ok_or_else(|| invalid_code("Await outside async activation"))?;
        let home = CompartmentId(self.frame.compartment);
        self.charge(1)?; // Frame capture
        self.charge(1)?; // Intrinsic Promise reaction registration
        let mut state = self.heap.promise_state(awaited)?;
        let enqueue = match state {
            PromiseState::Pending { count } if count == MAX_PROMISE_REACTIONS => {
                return Err(Stop::Resource("promise-reactions"));
            }
            PromiseState::Pending { .. } => None,
            PromiseState::Settled(_) => Some(self.prepare_enqueue()?),
        };

        let id = ContinuationId(self.fresh_promise_identity()?);
        let artifact = self
            .frame
            .code
            .ok_or_else(|| invalid_code("missing active async code"))?;
        let program = self.load_closure_program(artifact)?;
        let site =
            select(&program).ok_or_else(|| invalid_code("unverified async suspension site"))?;
        let step = close.is_none()
            && matches!(
                program.functions()[activation.function as usize - 1].ops[site.op_index],
                Op::ForAwaitStep
            );
        let branch = ReactionBranch {
            compartment: home,
            action: ReactionAction::Resume(id),
        };
        let registration = state
            .register(
                Reaction {
                    on_fulfilled: branch,
                    on_rejected: branch,
                },
                enqueue.and_then(|(_, script)| script),
            )
            .map_err(|_| Stop::Resource("promise-reactions"))?;
        let (owner, scheduled) = match (registration, enqueue) {
            (Registration::Retain { index, .. }, None) => {
                (ResumeOwner::PendingReaction(index), None)
            }
            (Registration::Enqueue(job), Some((mut queue, _))) => {
                let write = queue
                    .enqueue(job)
                    .map_err(|_| Stop::Resource("promise-jobs"))?;
                (ResumeOwner::RunnableJob(write.index), Some((queue, write)))
            }
            _ => {
                return Err(invalid_code(
                    "async registration and Promise state disagree",
                ));
            }
        };
        let header = FrameLayout {
            artifact,
            function: activation.function,
            offset: site.byte_offset | if close.is_some() { ASYNC_CLOSE_BIT } else { 0 },
            callee: activation.callee,
            home,
            global: self.frame.global,
            scope_count: 0,
            operand_count: 0,
            saved_completion_count: 0,
            pending_count: None,
            loop_count: 0,
            for_in_count: 0,
            pattern_count: 0,
            reference_count: 0,
            spread_count: 0,
            literal_count: 0,
            class_count: self.profile.supports_base_classes().then_some(0),
        };
        let (frame, ownership) = self.capture_activation_inner(id.into(), &site, header, step)?;
        let mut changes = frame.async_changes(id, activation.result, awaited, owner)?;
        changes.extend(ownership);
        if let Some(close) = close {
            self.charge(1)?;
            if let Some(Value::String(units)) = &close.value {
                self.charge_units(units.len())?;
            }
            if let Some(value) = &close.value {
                self.meter_retained_value(value)?;
                self.meter_bigint_point_write(&async_close_key(id), value, 10)?;
            }
            changes.push(close.async_close_change(id)?);
        }
        match (registration, scheduled) {
            (Registration::Retain { index, reaction }, None) => {
                self.heap
                    .retain_promise_reaction_with(awaited, state, index, reaction, &changes)?;
            }
            (Registration::Enqueue(_), Some((queue, write))) => {
                self.heap
                    .stage_promise_enqueue_with(queue, write, None, &changes)?;
            }
            _ => return Err(invalid_code("async registration changed during capture")),
        }
        Ok(())
    }

    pub(super) fn capture_activation(
        &mut self,
        id: SuspensionId,
        site: &AwaitSite,
        header: FrameLayout,
    ) -> VmResult<(Suspended<FrameLayout>, Vec<Change>)> {
        self.capture_activation_inner(id, site, header, false)
    }

    pub(super) fn capture_activation_inner(
        &mut self,
        id: SuspensionId,
        site: &AwaitSite,
        header: FrameLayout,
        step: bool,
    ) -> VmResult<(Suspended<FrameLayout>, Vec<Change>)> {
        let scope_prefix = self.frame.protected.scope_prefix;
        if (site.requires_empty_completion && self.frame.completion.is_some())
            || (step && self.frame.completion.is_none())
            || self.frame.formal_arguments.is_some()
            || self.frame.operands.len() != site.operand_count
            || self.frame.saved_completions.len() != site.saved_completion_count
            || self.frame.scopes.len() != scope_prefix + site.scope_entries.len()
            || self.frame.loops.len() != site.active_loops.len()
            || self.frame.spreads.len() != site.active_spreads.len()
            || self.frame.object_literals != site.active_object_literals
            || self.frame.loops.len() > MAX_FOR_OF_LOOPS as usize
            || self
                .frame
                .loops
                .iter()
                .zip(&site.active_loops)
                .any(|(live, layout)| {
                    live.acquire != layout.acquire
                        || live.scope_depth != scope_prefix + layout.scope_depth
                        || live.operand_depth != layout.operand_depth
                        || live.completion_depth != layout.completion_depth
                        || live.record.kind() != layout.kind
                        || live.record.iterator().is_some_and(|iterator| iterator.done)
                        || !loop_accumulator_present(
                            layout,
                            step,
                            site,
                            &self.frame.saved_completions,
                        )
                })
            || !self.frame.protected.active.iter().copied().eq(site
                .active_regions
                .iter()
                .copied()
                .map(|layout| with_scope_prefix(layout, scope_prefix)))
            || !site.allows_pending(
                &self
                    .frame
                    .protected
                    .pending
                    .iter()
                    .map(pending_signature)
                    .collect::<Vec<_>>(),
            )
        {
            return Err(invalid_code(
                "active frame does not match verified suspension site",
            ));
        }
        let for_in_count = site
            .active_loops
            .iter()
            .filter(|layout| layout.kind == LoopKind::ForIn)
            .count() as u32;
        let header = FrameLayout {
            scope_count: self.frame.scopes.len() as u32,
            operand_count: site.operand_count as u32,
            saved_completion_count: site.saved_completion_count as u32,
            pending_count: self
                .profile
                .has_protected()
                .then_some(self.frame.protected.pending.len() as u32),
            loop_count: site.active_loops.len() as u32 - for_in_count,
            for_in_count,
            pattern_count: site.active_patterns.len() as u32,
            reference_count: site.binding_references.len() as u32,
            spread_count: site.active_spreads.len() as u32,
            literal_count: site.active_object_literals.len() as u32,
            class_count: self
                .profile
                .supports_base_classes()
                .then_some(site.active_classes.len() as u32),
            ..header
        };
        self.charge_capture_slots(id)?;
        let pattern_state = if id.is_generator() {
            None
        } else {
            Some(self.capture_patterns(site, id)?)
        };
        let mut loops = Vec::with_capacity(header.loop_count as usize);
        let mut for_in = Vec::with_capacity(header.for_in_count as usize);
        let mut ownership = Vec::with_capacity(header.for_in_count as usize);
        for (live, layout) in std::mem::take(&mut self.frame.loops)
            .into_iter()
            .zip(&site.active_loops)
        {
            let adapted = matches!(&live.record, LoopRecord::AsyncIterator(_, true));
            match live.record {
                LoopRecord::ForOf(iterator) | LoopRecord::AsyncIterator(iterator, _) => {
                    if matches!(iterator.next, Value::BigInt(_)) {
                        use crate::heap::continuation::{for_of_key, FOR_OF_PREFIX_BYTES};
                        let point = for_of_key(id, loops.len() as u32);
                        self.meter_bigint_iterator_write(&point, &iterator, FOR_OF_PREFIX_BYTES)?;
                    }
                    loops.push(SuspendedLoop {
                        acquire_offset: layout.byte_offset,
                        adapted,
                        iterator: iterator.iterator,
                        next: iterator.next,
                    })
                }
                LoopRecord::ForIn(cursor) => {
                    self.charge(1)?; // For-in slot
                    if !id.is_generator() {
                        self.charge(1)?;
                    } // Current object Value
                    let owner = for_in_owner(id, for_in.len() as u32);
                    ownership.push(cursor.owner_change(owner));
                    for_in.push(SuspendedForIn {
                        acquire_offset: layout.byte_offset,
                        enumeration: cursor.id,
                    });
                }
            }
        }
        let (patterns, references) = match pattern_state {
            Some(state) => state,
            None => self.capture_patterns(site, id)?,
        };
        let mut spreads = Vec::with_capacity(site.active_spreads.len());
        let mut seen = BTreeSet::new();
        let mut totals = SpreadTotals::default();
        for (slot, (live, layout)) in std::mem::take(&mut self.frame.spreads)
            .into_iter()
            .zip(&site.active_spreads)
            .enumerate()
        {
            self.charge(1)?;
            let mut record = self.heap.spread_header(live.id)?;
            if !seen.insert(live.id)
                || record != live.header
                || record.owner != SpreadOwner::Active
                || record.begin != layout.byte_offset
                || record.kind != layout.kind
                || live.begin != layout.begin
                || live.end != layout.end
                || live.enclosing_entries != totals.entries
                || live.enclosing_bytes != totals.bytes
                || live.base != layout.base
            {
                return Err(invalid_code("active spread does not match verified Await"));
            }
            totals.add(record.entries, record.bytes)?;
            record.owner = spread_owner(id, slot as u32);
            ownership.push(spread_header_change(live.id, record));
            spreads.push(SuspendedSpread {
                begin_offset: record.begin,
                builder: live.id,
            });
        }
        self.capture_classes(id, &site.active_classes, &mut ownership)?;
        let object_literals = self.capture_object_literals(id.is_generator())?;
        let frame = Suspended {
            patterns,
            references,
            header,
            receiver: std::mem::replace(&mut self.frame.receiver, Value::Undefined),
            scopes: std::mem::take(&mut self.frame.scopes),
            operands: std::mem::take(&mut self.frame.operands),
            completion: self.frame.completion.take(),
            saved_completions: std::mem::take(&mut self.frame.saved_completions),
            pending: std::mem::take(&mut self.frame.protected.pending),
            loops,
            for_in,
            spreads,
            object_literals,
        };
        Ok((frame, ownership))
    }

    fn capture_object_literals(
        &mut self,
        generator: bool,
    ) -> VmResult<Vec<SuspendedObjectLiteral>> {
        let mut slots = Vec::with_capacity(self.frame.object_literals.len());
        let mut seen = BTreeSet::new();
        for role in std::mem::take(&mut self.frame.object_literals) {
            let Some(Value::Object(target)) = self.frame.operands.get(role.operand) else {
                return Err(invalid_code("active object literal has no target operand"));
            };
            let target = *target;
            if !seen.insert(target) {
                return Err(invalid_code("aliased active object literals"));
            }
            self.charge(1)?;
            if self.heap.has_literal_owner(target)? {
                return Err(invalid_code(
                    "active object literal already has a suspended owner",
                ));
            }
            if !generator {
                self.charge(1)?; // Forward slot.
                self.charge(1)?; // Backlink.
            }
            slots.push(SuspendedObjectLiteral {
                begin_offset: role.byte_offset,
                operand: role.operand as u32,
                target,
            });
        }
        Ok(slots)
    }

    fn restore_object_literals(
        &mut self,
        id: SuspensionId,
        roles: &[ActiveObjectLiteral],
        operands: &[Value],
        ownership: &mut Vec<Change>,
    ) -> VmResult<()> {
        let mut targets = Vec::with_capacity(roles.len());
        let mut seen = BTreeSet::new();
        for (slot, role) in (0..).zip(roles) {
            self.charge(1)?;
            let stored = self.heap.continuation_object_literal(id, slot)?;
            if stored.begin_offset != role.byte_offset
                || stored.operand as usize != role.operand
                || operands.get(role.operand) != Some(&Value::Object(stored.target))
                || !seen.insert(stored.target)
            {
                return Err(invalid_code("invalid continuation object literal slot"));
            }
            if !id.is_generator() {
                self.charge(1)?;
            }
            if !self.heap.check_literal_owner(stored.target, id, slot)? {
                return Err(invalid_code("invalid continuation object literal owner"));
            }
            if !id.is_generator() {
                self.charge(1)?;
            }
            if self.heap.kind(stored.target)? != ObjectKind::Ordinary
                || !self.heap.is_extensible(stored.target)?
            {
                return Err(invalid_code("invalid continuation object literal target"));
            }
            targets.push(stored.target);
        }
        for (slot, target) in (0..).zip(targets) {
            if !id.is_generator() {
                self.charge(1)?;
                ownership.push(Change::Delete(object_literal_key(id, slot)));
                self.charge(1)?;
            }
            ownership.push(Change::Delete(object_literal_owner_key(target)));
        }
        Ok(())
    }

    fn restore_spreads(
        &mut self,
        id: SuspensionId,
        layouts: &[crate::compiler::ActiveSpread],
        ownership: &mut Vec<Change>,
    ) -> VmResult<Vec<ActiveSpread>> {
        let mut spreads = Vec::with_capacity(layouts.len());
        let mut seen = BTreeSet::new();
        let mut totals = SpreadTotals::default();
        for (slot, layout) in (0..).zip(layouts) {
            self.charge(1)?;
            let slot_record = self.heap.continuation_spread(id, slot)?;
            if slot_record.begin_offset != layout.byte_offset || !seen.insert(slot_record.builder) {
                return Err(invalid_code("invalid continuation spread slot"));
            }
            let mut header = self.heap.spread_header(slot_record.builder)?;
            if header.begin != layout.byte_offset
                || header.kind != layout.kind
                || header.owner != spread_owner(id, slot)
            {
                return Err(invalid_code("invalid continuation spread owner or site"));
            }
            let enclosing_entries = totals.entries;
            let enclosing_bytes = totals.bytes;
            totals.add(header.entries, header.bytes)?;
            header.owner = SpreadOwner::Active;
            ownership.push(spread_header_change(slot_record.builder, header));
            spreads.push(ActiveSpread {
                id: slot_record.builder,
                enclosing_entries,
                enclosing_bytes,
                header,
                begin: layout.begin,
                end: layout.end,
                base: layout.base,
            });
        }
        Ok(spreads)
    }

    fn read_continuation_required_value(&mut self, id: SuspensionId, slot: u32) -> VmResult<Value> {
        use crate::heap::{continuation::value_key, promise::MAX_VALUE_BYTES};
        let point = value_key(id, slot);
        let bytes = self
            .read_bigint_value_point(&point, MAX_VALUE_BYTES, 0)?
            .ok_or_else(|| invalid_code("missing async frame value"))?;
        Ok(self.heap.suspension_value(id, &bytes)?)
    }

    fn read_continuation_optional_value(
        &mut self,
        id: SuspensionId,
        slot: u32,
    ) -> VmResult<Option<Value>> {
        use crate::heap::{continuation::value_key, promise::MAX_VALUE_BYTES};
        let point = value_key(id, slot);
        let record = self
            .read_bigint_value_point(&point, 1 + MAX_VALUE_BYTES, 1)?
            .ok_or_else(|| invalid_code("missing async optional frame value"))?;
        Ok(self.heap.decode_optional_frame_value(id, &record)?)
    }

    fn charge_capture_slots(&mut self, id: SuspensionId) -> VmResult<()> {
        use crate::heap::continuation::{operand_key, pending_key, value_key};
        let generator = id.is_generator();
        let width = |value: Option<&Value>| match value {
            Some(Value::BigInt(payload)) => 1 + payload.len(),
            _ => 0,
        };
        let mut bigint_capture = 0u64;
        let mut append = |key: crate::store::PointKey, value_width: usize, framing: usize| {
            if value_width != 0 {
                // Retained logical slot, encoding, and staged point body.
                bigint_capture += (key.key.len() + 3 * value_width + framing) as u64;
            }
        };
        if matches!(self.frame.receiver, Value::BigInt(_)) {
            append(value_key(id, 0), width(Some(&self.frame.receiver)), 0);
        }
        for (index, value) in self.frame.operands.iter().enumerate() {
            if matches!(value, Value::BigInt(_)) {
                append(operand_key(id, index as u32), width(Some(value)), 0);
            }
        }
        if let Some(value @ Value::BigInt(_)) = self.frame.completion.as_ref() {
            append(value_key(id, 1), width(Some(value)), 1);
        }
        for (index, value) in self.frame.saved_completions.iter().enumerate() {
            if let Some(value @ Value::BigInt(_)) = value {
                let slot = (2 + self.frame.operands.len() + index) as u32;
                append(value_key(id, slot), width(Some(value)), 1);
            }
        }
        for (index, pending) in self.frame.protected.pending.iter().enumerate() {
            if let Some(value @ Value::BigInt(_)) = pending.value.as_ref() {
                append(pending_key(id, index as u32), width(Some(value)), 10);
            }
        }
        self.charge(bigint_capture)?;

        fn string_len(value: Option<&Value>) -> usize {
            match value {
                Some(Value::String(units)) => units.len(),
                _ => 0,
            }
        }

        if generator {
            for _ in 0..self.frame.scopes.len() {
                self.charge(1)?;
            }
        }
        self.charge(1)?;
        self.charge_units(string_len(Some(&self.frame.receiver)))?;
        if generator {
            self.charge(1)?;
            self.charge_units(string_len(self.frame.completion.as_ref()))?;
        } else {
            for _ in 0..self.frame.scopes.len() {
                self.charge(1)?;
            }
        }
        for index in 0..self.frame.operands.len() {
            self.charge(1)?;
            self.charge_units(string_len(self.frame.operands.get(index)))?;
        }
        if !generator {
            self.charge(1)?;
            self.charge_units(string_len(self.frame.completion.as_ref()))?;
        }
        for index in 0..self.frame.saved_completions.len() {
            self.charge(1)?;
            self.charge_units(string_len(self.frame.saved_completions[index].as_ref()))?;
        }
        for index in 0..self.frame.protected.pending.len() {
            self.charge(1)?;
            self.charge_units(string_len(
                self.frame.protected.pending[index].value.as_ref(),
            ))?;
        }
        for index in 0..self.frame.loops.len() {
            let Some(iterator) = self.frame.loops[index].record.iterator() else {
                continue;
            };
            let iterator_len = string_len(Some(&iterator.iterator));
            let next_len = string_len(Some(&iterator.next));
            self.charge(1)?; // Loop point
            if !generator {
                self.charge(1)?;
            } // Iterator Value
            self.charge_units(iterator_len)?;
            if !generator {
                self.charge(1)?;
            } // Captured next Value
            self.charge_units(next_len)?;
        }
        Ok(())
    }

    pub(super) fn read_async_frame_site(
        &mut self,
        id: ContinuationId,
        header: SuspendedHeader,
        program: &ScriptProgram,
    ) -> VmResult<(AwaitSite, AsyncResumeMode, Option<Vec<u8>>)> {
        let is_close =
            self.profile.supports_async_iteration() && header.await_offset & ASYNC_CLOSE_BIT != 0;
        if is_close {
            self.charge(1)?;
        }
        let close = if self.profile.supports_bigint_primitive() && is_close {
            let offset = crate::heap::continuation::PENDING_PREFIX_BYTES + 1;
            let point = async_close_key(id);
            self.read_bigint_value_point(
                &point,
                offset + crate::heap::promise::MAX_VALUE_BYTES,
                offset,
            )?
        } else if self.profile.supports_async_iteration() {
            self.heap.continuation_close_record(id, is_close)?
        } else {
            None
        };
        let (site, mode) = async_frame_site(
            program,
            self.profile,
            header.function as usize,
            header.await_offset,
            close.as_deref(),
        )?;
        Ok((site, mode, close))
    }

    pub(super) fn dispatch_resume(
        &mut self,
        queue: JobQueue,
        index: u64,
        job: Job,
    ) -> VmResult<()> {
        let JobKind::Reaction {
            action: ReactionAction::Resume(id),
            completion,
        } = job.kind
        else {
            return Err(invalid_code("Resume dispatcher received another job kind"));
        };
        if !self.profile.has_async() || self.call_depth != 0 {
            return Err(invalid_code(
                "Resume requires an empty async dispatcher stack",
            ));
        }
        if self.profile.supports_async_generators()
            && self.dispatch_async_generator_resume(queue, index, id, job, completion)?
        {
            return Ok(());
        }
        self.charge(1)?;
        let header = self.heap.continuation_header(id)?;
        let resume =
            self.heap
                .validate_continuation_job(id, header, index, job.compartment, completion)?;
        let program = self.load_closure_program(header.artifact)?;
        let (site, mode, close) = self.read_async_frame_site(id, header, &program)?;
        let ((mut frame, ownership), pair) =
            self.restore_activation(id.into(), header.into(), &program, &site, |vm| {
                let pair = vm
                    .heap
                    .open_promise_capability(header.result, header.home)?;
                vm.bind_job_script(job.active_script)?;
                Ok(pair)
            })?;
        frame.async_activation = Some(Activation {
            callee: header.callee,
            function: header.function,
            result: header.result,
        });
        let (value, fulfilled) = match completion {
            Completion::Fulfill(id) => (self.read_promise_value(id)?, true),
            Completion::Reject(id) => (self.read_promise_value(id)?, false),
        };
        self.check_value_reference(&value)?;
        self.charge_frame_tombstones(id.into(), &frame)?;
        let mut changes = resume.consume_changes();
        changes.extend(ownership);
        let pending_close = if let AsyncResumeMode::Close { acquire, kind } = mode {
            let value = self.heap.continuation_close_value(
                close
                    .as_deref()
                    .ok_or_else(|| invalid_code("missing async iterator close payload"))?,
            )?;
            self.check_frame_value(Some(&value), false)?;
            self.charge(1)?;
            let point = async_close_key(id);
            if matches!(value, Value::BigInt(_)) {
                self.charge(point.key.len() as u64)?;
            }
            changes.push(Change::Delete(point));
            Some(PendingCompletion {
                region: acquire,
                kind,
                value: Some(value),
            })
        } else {
            None
        };
        self.heap.pop_promise_job_with(queue, index, &changes)?;

        self.frame = frame;
        self.call_depth = 1;
        let function_index = header.function as usize;
        let mut pc = site.op_index + 1;
        let result = if fulfilled {
            Ok(value)
        } else {
            Err(Stop::Throw(value))
        };
        let origin = site.op_index;
        let completion = match mode {
            AsyncResumeMode::Await => match result {
                Ok(value) => self.push(value).map(|()| None),
                Err(stop) if self.profile.has_protected() => {
                    self.route_guest_throw(&program, function_index, origin, &mut pc, stop)
                }
                Err(stop) => Err(stop),
            },
            AsyncResumeMode::Step => {
                match self.resume_for_await_step(&program, function_index, &mut pc, result) {
                    Ok(()) => Ok(None),
                    Err(stop) => {
                        self.route_guest_throw(&program, function_index, origin, &mut pc, stop)
                    }
                }
            }
            AsyncResumeMode::Close { .. } => {
                let incoming = pending_close
                    .ok_or_else(|| invalid_code("missing async iterator close completion"))?;
                self.select_for_await_close(incoming, result)
                    .and_then(|(kind, value)| {
                        self.route_to_pc(&program, function_index, origin, &mut pc, kind, value)
                    })
            }
        }
        .and_then(|completion| match completion {
            Some(value) => Ok(value),
            None => self.execute_at(&program, function_index, pc),
        });
        let result = self.finish_async(completion, pair);
        self.call_depth = 0;
        self.frame = Frame::new(
            header.home.0,
            header.global,
            Value::Undefined,
            None,
            Vec::new(),
        );
        result.map(|_| ())
    }

    pub(super) fn restore_activation<T>(
        &mut self,
        id: SuspensionId,
        header: FrameLayout,
        program: &ScriptProgram,
        site: &AwaitSite,
        before_slots: impl FnOnce(&mut Self) -> VmResult<T>,
    ) -> VmResult<((Frame, Vec<Change>), T)> {
        let function = program
            .functions()
            .get((header.function - 1) as usize)
            .ok_or_else(|| invalid_code("missing suspension function"))?;
        let expected_kind = match id {
            SuspensionId::Async(_) => (true, false),
            SuspensionId::Generator(_) => (false, true),
            SuspensionId::AsyncGenerator(_) => (true, true),
        };
        if (function.is_async, function.is_generator) != expected_kind {
            return Err(invalid_code("continuation Code has wrong callable kind"));
        }
        let generator = id.is_generator();
        let step = !matches!(id, SuspensionId::Generator(_))
            && header.offset & ASYNC_CLOSE_BIT == 0
            && matches!(function.ops.get(site.op_index), Some(Op::ForAwaitStep));
        self.check_guest_function_kind(header.callee, function)?;
        if self.checked_kind(header.callee)? != ObjectKind::Function {
            return Err(invalid_code("continuation callee is not a closure"));
        }
        let closure = self.read_closure(header.callee)?;
        if closure.code != header.artifact
            || closure.function != header.function
            || closure.compartment != header.home.0
            || closure.global != header.global
            || (function.class_role.is_none()
                && (compartment_global(self.heap.group(), header.home.0)? != Some(header.global)
                    || self.checked_kind(header.global)? != ObjectKind::Ordinary))
        {
            return Err(invalid_code("continuation callee realm mismatch"));
        }
        self.validate_private_captures(&closure, program)?;
        let method_home =
            self.invocation_method_home(header.callee, &closure, program, function, !generator)?;
        let new_target = self
            .read_new_target(header.callee, function, program, &closure)?
            .unwrap_or(Value::Undefined);
        if !function.captures_derived_receiver
            && site.active_classes.iter().any(|class| class.preformation)
        {
            self.validate_derived_closure_grant(closure.compartment, program)?;
        }
        let (derived, derived_receiver) = if function.captures_derived_receiver {
            let (context, receiver) = self.restore_derived_arrow(
                header.callee,
                &closure,
                program,
                function.captures_new_target.then_some(&new_target),
            )?;
            (Some(context), receiver)
        } else {
            (None, None)
        };
        if generator {
            self.validate_closure_scopes(header.callee, &closure, function)?;
        }
        let self_scope = if !generator && function.has_self_binding {
            Some(
                *closure
                    .scopes
                    .last()
                    .ok_or_else(|| invalid_code("missing self scope"))?,
            )
        } else {
            None
        };
        let parameter_index = closure.scopes.len();
        let scope_prefix = parameter_index + 1;
        let pending_count = site
            .active_regions
            .iter()
            .filter(|r| r.phase == Phase::Finally)
            .count() as u32;
        let expected_pending = (self.profile.has_protected()).then_some(pending_count);
        let (for_of_layouts, for_in_layouts): (Vec<&ActiveLoop>, Vec<&ActiveLoop>) = site
            .active_loops
            .iter()
            .partition(|layout| layout.kind != LoopKind::ForIn);
        if header.scope_count as usize != scope_prefix + site.scope_entries.len()
            || header.pending_count != expected_pending
            || header.operand_count as usize != site.operand_count
            || header.saved_completion_count as usize != site.saved_completion_count
            || header.loop_count as usize != for_of_layouts.len()
            || header.for_in_count as usize != for_in_layouts.len()
            || header.pattern_count as usize != site.active_patterns.len()
            || header.reference_count as usize != site.binding_references.len()
            || header.spread_count as usize != site.active_spreads.len()
            || header.literal_count as usize != site.active_object_literals.len()
            || header.class_count
                != self
                    .profile
                    .supports_base_classes()
                    .then_some(site.active_classes.len() as u32)
        {
            return Err(invalid_code(
                "continuation dimensions do not match verified Await",
            ));
        }
        let context = before_slots(self)?;
        let receiver = if generator {
            None
        } else {
            self.charge(1)?;
            let receiver = if self.profile.supports_bigint_primitive() {
                self.read_continuation_required_value(id, 0)?
            } else {
                self.heap.continuation_receiver(id)?
            };
            self.check_frame_value(Some(&receiver), generator)?;
            self.check_arrow_receiver(header.callee, function, &receiver)?;
            Some(receiver)
        };
        // A parameter prologue shifts the body declaration instruction away from offset zero.
        let body = if function.formals.is_some() {
            site.scope_entries.iter().find_map(|&entry| {
                function
                    .ops
                    .get(entry)
                    .filter(|op| matches!(op, Op::InstantiateBody(..)))
            })
        } else {
            function.ops.first()
        };
        let separate_vars = function
            .formals
            .is_some_and(|layout| layout.contains_expression);
        let mut scopes = Vec::with_capacity(header.scope_count as usize);
        let mut scope_identities = BTreeSet::new();
        for scope_index in 0..header.scope_count {
            self.charge(1)?;
            let scope = self.heap.continuation_scope(id, scope_index)?;
            let position = scope_index as usize;
            if let Some(scope) = scope {
                if self.checked_kind(scope)? != ObjectKind::Ordinary
                    || !scope_identities.insert(scope)
                {
                    return Err(invalid_code("invalid continuation lexical scope identity"));
                }
            }
            if position < parameter_index {
                if scope != Some(closure.scopes[position]) {
                    return Err(invalid_code("continuation captured scope mismatch"));
                }
            } else if position == parameter_index {
                let scope = scope.ok_or_else(|| invalid_code("missing parameter scope"))?;
                for name in &function.parameters {
                    self.check_scope_binding(scope, name, true, true, !generator)?;
                }
                if function.is_arrow {
                    self.charge(1)?;
                    // A presence check needs no cell payload.
                    if read_point(self.heap.group(), scoped_key(scope, "arguments"), 0)?.is_some() {
                        return Err(invalid_code("unexpected continuation arrow arguments cell"));
                    }
                } else {
                    let strict_arguments = self.profile.supports_arguments_object();
                    let arguments = self.check_scope_binding(
                        scope,
                        "arguments",
                        !strict_arguments && function.formals.is_none(),
                        true,
                        !generator,
                    )?;
                    if strict_arguments {
                        self.charge(1)?;
                        let Some(Value::Object(id)) = arguments else {
                            return Err(invalid_code("invalid continuation arguments reference"));
                        };
                        self.heap.validate_arguments_callee(id)?;
                    }
                }
                if let (false, Some(Op::InstantiateBody(_, functions, vars))) =
                    (separate_vars, body)
                {
                    let parameters: BTreeSet<_> = function.parameters.iter().collect();
                    for name in functions.iter().map(|(name, _)| name).chain(vars) {
                        if !parameters.contains(name) {
                            self.check_scope_binding(scope, name, true, true, !generator)?;
                        }
                    }
                }
            } else {
                let entry = site.scope_entries[position - scope_prefix];
                match (function.ops.get(entry), scope) {
                    (None, Some(scope)) if separate_vars && entry == function.ops.len() + 1 => {
                        let Some(Op::InstantiateBody(_, functions, vars)) = body else {
                            return Err(invalid_code(
                                "missing verified function body declarations",
                            ));
                        };
                        for name in functions.iter().map(|(name, _)| name).chain(vars) {
                            self.check_scope_binding(scope, name, true, true, !generator)?;
                        }
                    }
                    (
                        Some(Op::EnterScope(bindings) | Op::InstantiateBody(bindings, ..)),
                        Some(scope),
                    ) if !bindings.is_empty() => {
                        for binding in bindings {
                            self.check_scope_binding(
                                scope,
                                &binding.name,
                                binding.mutable,
                                false,
                                !generator,
                            )?;
                        }
                    }
                    (Some(Op::EnterScope(bindings) | Op::InstantiateBody(bindings, ..)), None)
                        if bindings.is_empty() => {}
                    // Class companion validation authenticates this materialized scope and its name cell.
                    (Some(Op::ClassBegin { .. } | Op::DerivedClassBegin { .. }), Some(_)) => {}
                    (Some(Op::CatchEntry(region)), Some(scope)) => {
                        let name = program
                            .regions(header.function as usize)
                            .get(*region as usize)
                            .and_then(|region| region.binding.as_deref())
                            .ok_or_else(|| {
                                invalid_code("missing verified continuation catch binding")
                            })?;
                        self.check_scope_binding(scope, name, true, true, !generator)?;
                    }
                    _ => return Err(invalid_code("continuation scope occupancy mismatch")),
                }
            }
            scopes.push(scope);
        }
        if let Some(scope) = self_scope {
            self.charge(1)?;
            self.validate_closure_self_cell(header.callee, scope, &function.name)?;
        }
        let receiver = match receiver {
            Some(receiver) => receiver,
            None => {
                self.charge(1)?;
                let receiver = if self.profile.supports_bigint_primitive() {
                    self.read_continuation_required_value(id, 0)?
                } else {
                    self.heap.continuation_receiver(id)?
                };
                self.check_frame_value(Some(&receiver), generator)?;
                receiver
            }
        };
        let saved = if generator {
            self.charge(1)?;
            let saved = if self.profile.supports_bigint_primitive() {
                self.read_continuation_optional_value(id, 1)?
            } else {
                self.heap.continuation_completion(id)?
            };
            if site.requires_empty_completion && saved.is_some() {
                return Err(invalid_code(
                    "generator start has a saved statement completion",
                ));
            }
            self.check_frame_value(saved.as_ref(), generator)?;
            Some(saved)
        } else {
            None
        };
        let mut operands = Vec::with_capacity(site.operand_count);
        let mut private_receivers = site
            .expression_operands
            .iter()
            .filter_map(|&(position, kind)| {
                (kind == ExpressionOperandKind::PrivateLogicalReceiver).then_some(position)
            })
            .peekable();
        for slot in 0..header.operand_count {
            self.charge(1)?;
            let value = if self.profile.supports_bigint_primitive() {
                self.read_continuation_required_value(id, 2 + slot)?
            } else {
                self.heap.continuation_operand(id, slot)?
            };
            if private_receivers.next_if_eq(&(slot as usize)).is_some() {
                check_expression_operand(ExpressionOperandKind::PrivateLogicalReceiver, &value)?;
                self.authenticate_private_value(&value)?;
            } else {
                self.check_frame_value(Some(&value), generator)?;
            }
            operands.push(value);
        }
        let saved = match saved {
            Some(saved) => saved,
            None => {
                self.charge(1)?;
                let saved = if self.profile.supports_bigint_primitive() {
                    self.read_continuation_optional_value(id, 1)?
                } else {
                    self.heap.continuation_completion(id)?
                };
                self.check_frame_value(saved.as_ref(), generator)?;
                saved
            }
        };
        let mut saved_completions = Vec::with_capacity(site.saved_completion_count);
        for slot in 0..header.saved_completion_count {
            self.charge(1)?;
            let value = if self.profile.supports_bigint_primitive() {
                self.read_continuation_optional_value(id, 2 + header.operand_count + slot)?
            } else {
                self.heap
                    .continuation_saved_completion(id, header.operand_count, slot)?
            };
            self.check_frame_value(value.as_ref(), generator)?;
            saved_completions.push(value);
        }
        let mut pending = Vec::with_capacity(pending_count as usize);
        for index in 0..pending_count {
            self.charge(1)?;
            let slot = if self.profile.supports_bigint_primitive() {
                use crate::heap::{
                    continuation::{pending_key, PENDING_PREFIX_BYTES},
                    promise::MAX_VALUE_BYTES,
                };
                let point = pending_key(id, index);
                let offset = PENDING_PREFIX_BYTES + 1;
                let record = self
                    .read_bigint_value_point(&point, offset + MAX_VALUE_BYTES, offset)?
                    .ok_or_else(|| invalid_code("missing async pending completion"))?;
                self.heap.decode_pending_frame_value(id, &record)?
            } else {
                self.heap.continuation_pending(id, index)?
            };
            self.check_frame_value(slot.value.as_ref(), generator)?;
            pending.push(slot);
        }
        if !site.allows_pending(&pending.iter().map(pending_signature).collect::<Vec<_>>()) {
            return Err(invalid_code(
                "invalid continuation pending completion relation",
            ));
        }
        if (step && saved.is_none())
            || (header.offset & ASYNC_CLOSE_BIT != 0
                && !matches!(id, SuspensionId::Generator(_))
                && saved.is_some())
        {
            return Err(invalid_code("invalid async iterator current completion"));
        }
        for layout in &site.active_loops {
            if !loop_accumulator_present(layout, step, site, &saved_completions) {
                return Err(invalid_code("missing continuation loop accumulator"));
            }
        }
        let mut iterators = Vec::with_capacity(header.loop_count as usize);
        for (slot, layout) in (0..).zip(for_of_layouts) {
            self.charge(1)?; // Loop point, including eventual deletion
            let async_loop = layout.kind == LoopKind::ForAwait;
            let record = if self.profile.supports_bigint_primitive() {
                use crate::heap::{
                    continuation::{for_of_key, FOR_OF_PREFIX_BYTES},
                    promise::MAX_VALUE_BYTES,
                };
                let point = for_of_key(id, slot);
                let bytes = self
                    .read_bigint_record(
                        &point,
                        FOR_OF_PREFIX_BYTES + 2 * MAX_VALUE_BYTES,
                        |bytes| super::bigint::bigint_iterator_width(bytes, 5),
                    )?
                    .ok_or_else(|| invalid_code("missing async iterator frame"))?;
                Heap::<G>::decode_open_iterator(bytes, layout.byte_offset, async_loop)?
            } else {
                self.heap
                    .continuation_loop(id, slot, layout.byte_offset, async_loop)?
            };
            if !generator {
                self.charge(1)?;
            }
            let iterator = self.heap.continuation_iterator_value(&record)?;
            self.check_frame_value(Some(&iterator), generator)?;
            if !generator {
                self.charge(1)?;
            }
            let next = self.heap.continuation_next_value(&record)?;
            self.check_frame_value(Some(&next), generator)?;
            let iterator = IteratorRecord {
                iterator,
                next,
                done: false,
            };
            iterators.push(if layout.kind == LoopKind::ForAwait {
                LoopRecord::AsyncIterator(iterator, record.adapted)
            } else {
                LoopRecord::ForOf(iterator)
            });
        }
        patterns::check_operands(site, &operands)?;
        for &(position, kind) in &site.expression_operands {
            if kind == ExpressionOperandKind::PrivateLogicalReceiver {
                continue;
            }
            let value = operands
                .get(position)
                .ok_or_else(|| invalid_code("missing continuation expression operand"))?;
            if matches!(
                kind,
                ExpressionOperandKind::SuperClassSnapshot
                    | ExpressionOperandKind::DerivedSuperReceiver
            ) {
                self.charge(1)?;
                if derived.is_none()
                    || (kind == ExpressionOperandKind::DerivedSuperReceiver
                        && Some(value) != derived_receiver.as_ref())
                {
                    return Err(invalid_code(
                        "invalid continuation derived receiver operand",
                    ));
                }
            }
            check_expression_operand(kind, value)?;
            if let (
                ExpressionOperandKind::MemberReceiver | ExpressionOperandKind::MemberKey,
                Value::DynamicSymbol(id),
            ) = (kind, value)
            {
                if !generator {
                    self.validate_dynamic_symbol(*id)?;
                }
            }
        }
        let pattern_state = if generator {
            None
        } else {
            Some((
                self.restore_patterns(id, scope_prefix, site)?,
                self.restore_references(
                    id,
                    scope_prefix,
                    header.home.0,
                    site,
                    &scopes,
                    &function.ops,
                )?,
            ))
        };
        let mut cursors = Vec::with_capacity(for_in_layouts.len());
        let mut identities = BTreeSet::new();
        let mut name_bytes = 0;
        let mut ownership = Vec::with_capacity(for_in_layouts.len());
        for (slot, layout) in (0..).zip(for_in_layouts) {
            self.charge(1)?; // For-in slot
            if !generator {
                self.charge(1)?;
            } // Current object Value
            let record = self
                .heap
                .continuation_for_in(id, slot, layout.byte_offset)?;
            if !identities.insert(record.enumeration) {
                return Err(invalid_code("aliased continuation for-in slots"));
            }
            let cursor = self.heap.for_in_read_owned(
                for_in_owner(id, slot),
                layout.byte_offset,
                record.enumeration,
            )?;
            name_bytes += cursor.name_bytes();
            if name_bytes > MAX_ACTIVATION_NAME_BYTES {
                return Err(invalid_code("invalid continuation for-in name bytes"));
            }
            ownership.push(cursor.owner_change(ForInOwner::Active));
            cursors.push(cursor);
        }
        let mut iterators = iterators.into_iter();
        let mut cursors = cursors.into_iter();
        let loops = site
            .active_loops
            .iter()
            .map(|layout| LiveLoop {
                acquire: layout.acquire,
                scope_depth: scope_prefix + layout.scope_depth,
                operand_depth: layout.operand_depth,
                completion_depth: layout.completion_depth,
                record: match layout.kind {
                    LoopKind::ForOf | LoopKind::ForAwait => {
                        iterators.next().expect("restored iterator loop")
                    }
                    LoopKind::ForIn => LoopRecord::ForIn(cursors.next().expect("restored for-in")),
                },
            })
            .collect();
        let (patterns, references) = match pattern_state {
            Some(state) => state,
            None => (
                self.restore_patterns(id, scope_prefix, site)?,
                self.restore_references(
                    id,
                    scope_prefix,
                    header.home.0,
                    site,
                    &scopes,
                    &function.ops,
                )?,
            ),
        };
        let spreads = self.restore_spreads(id, &site.active_spreads, &mut ownership)?;
        self.restore_object_literals(id, &site.active_object_literals, &operands, &mut ownership)?;
        let class_frame = ClassFrame {
            header,
            program,
            scope_prefix,
            scopes: &scopes,
        };
        let classes =
            self.restore_classes(id, &site.active_classes, &class_frame, &mut ownership)?;
        let protected = ProtectedFrame::restore(scope_prefix, site.active_regions.clone(), pending);
        let element_origin = self.restore_class_element_origin(
            header.callee,
            &closure,
            program,
            method_home,
            Some(&receiver),
        )?;
        let frame = Frame {
            compartment: header.home.0,
            global: header.global,
            receiver,
            new_target,
            derived,
            method_home,
            element_origin,
            field_key: None,
            code: Some(header.artifact),
            operands,
            scopes,
            completion: saved,
            saved_completions,
            protected,
            loops,
            spreads,
            object_literals: site.active_object_literals.clone(),
            classes,
            patterns,
            references,
            formal_arguments: None,
            async_activation: None,
            generator_activation: None,
        };
        Ok(((frame, ownership), context))
    }

    pub(super) fn charge_frame_tombstones(
        &mut self,
        id: SuspensionId,
        frame: &Frame,
    ) -> VmResult<()> {
        use crate::heap::continuation::{pending_key, value_key};
        if !self.profile.supports_bigint_primitive() {
            return Ok(());
        }
        let values = [Some(&frame.receiver), frame.completion.as_ref()]
            .into_iter()
            .chain(frame.operands.iter().map(Some))
            .chain(frame.saved_completions.iter().map(Option::as_ref));
        for (slot, value) in values.enumerate() {
            if matches!(value, Some(Value::BigInt(_))) {
                let point = value_key(id, slot as u32);
                self.charge(point.key.len() as u64)?;
            }
        }
        for (slot, iterator) in frame
            .loops
            .iter()
            .filter_map(|live| live.record.iterator())
            .enumerate()
        {
            let point = crate::heap::continuation::for_of_key(id, slot as u32);
            self.meter_bigint_tombstone(&point, [&iterator.iterator, &iterator.next])?;
        }
        for (slot, pattern) in frame.patterns.iter().enumerate() {
            if !pattern.iterator.done {
                let point = crate::heap::continuation::pattern_key(id, slot as u32);
                self.meter_bigint_tombstone(
                    &point,
                    [&pattern.iterator.iterator, &pattern.iterator.next],
                )?;
            }
        }
        for (slot, completion) in frame.protected.pending.iter().enumerate() {
            if matches!(completion.value, Some(Value::BigInt(_))) {
                let point = pending_key(id, slot as u32);
                self.charge(point.key.len() as u64)?;
            }
        }
        Ok(())
    }

    fn check_arrow_receiver(
        &mut self,
        callee: ObjectId,
        function: &crate::compiler::Function,
        receiver: &Value,
    ) -> VmResult<()> {
        if function.captures_derived_receiver {
            if *receiver != Value::Undefined {
                return Err(invalid_code("derived arrow has a scalar frame receiver"));
            }
        } else if function.is_arrow {
            let captured = self.read_arrow_this(callee)?;
            self.charge_bigint_equality(receiver, &captured)?;
            let matches = match (receiver, &captured) {
                (Value::String(left), Value::String(right)) => {
                    self.charge_units(left.len().min(right.len()))?;
                    left == right
                }
                (Value::Number(left), Value::Number(right)) => {
                    pigiron_object_descriptors::same_number(*left, *right)
                }
                _ => receiver == &captured,
            };
            if !matches {
                return Err(invalid_code("continuation arrow receiver mismatch"));
            }
        }
        Ok(())
    }

    fn check_scope_binding(
        &mut self,
        scope: ObjectId,
        name: &str,
        mutable: bool,
        initialized: bool,
        charge_binding: bool,
    ) -> VmResult<Option<Value>> {
        if charge_binding {
            self.charge(1)?;
        }
        let cell = self
            .read_cell(scoped_key(scope, name))?
            .ok_or_else(|| invalid_code("missing continuation scope binding"))?;
        if cell.mutable != mutable || (initialized && cell.value.is_none()) {
            return Err(invalid_code("invalid continuation scope binding"));
        }
        if let Some(value) = &cell.value {
            self.check_frame_reference(value, !charge_binding)?;
        }
        Ok(cell.value)
    }

    pub(super) fn check_frame_value(
        &mut self,
        value: Option<&Value>,
        generator: bool,
    ) -> VmResult<()> {
        if let Some(value) = value {
            if let Value::String(units) = value {
                self.charge_units(units.len())?;
            }
            self.meter_retained_value(value)?;
            self.check_frame_reference(value, generator)?;
        }
        Ok(())
    }

    fn check_frame_reference(&mut self, value: &Value, generator: bool) -> VmResult<()> {
        if let (true, Value::DynamicSymbol(id)) = (generator, value) {
            self.heap.symbol_meta(*id)?;
        }
        self.check_value_reference(value)
    }

    pub(super) fn check_value_reference(&mut self, value: &Value) -> VmResult<()> {
        match value {
            Value::Object(id) => {
                self.checked_kind(*id)?;
            }
            Value::Native(Native::ByteOut { identity, tag }) => {
                self.endowment_home(*identity, *tag)?;
            }
            Value::Native(native) => self.check_native(*native)?,
            _ => {}
        }
        Ok(())
    }
}
