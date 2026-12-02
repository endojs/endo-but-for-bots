//! Async activations retain guest state in point records and resume as Promise jobs.

mod patterns;

use std::collections::BTreeSet;

use pigiron_promise_jobs::{
    CapabilityId, CompartmentId, Completion, ContinuationId, Job, JobKind, JobQueue, PromiseId,
    PromiseState, Reaction, ReactionAction, ReactionBranch, Registration,
};

use crate::{
    compiler::{ActiveLoop, ActiveObjectLiteral, ExpressionOperandKind, LoopKind, Op, Phase},
    heap::{
        continuation::{
            check_expression_operand, object_literal_key, object_literal_owner_key,
            ObjectLiteralOwner, ResumeOwner, Suspended, SuspendedForIn, SuspendedHeader,
            SuspendedLoop, SuspendedObjectLiteral, SuspendedSpread, MAX_FOR_OF_LOOPS,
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

    fn await_promise(&mut self, operand: &Value, home: CompartmentId) -> VmResult<PromiseId> {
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
        let activation = self
            .frame
            .async_activation
            .ok_or_else(|| invalid_code("Await outside async activation"))?;
        let home = CompartmentId(self.frame.compartment);
        let awaited = self.await_promise(operand, home)?;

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
        let site = program
            .await_site(activation.function as usize, op_index)
            .ok_or_else(|| invalid_code("unverified Await instruction"))?;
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
        let scope_prefix = self.frame.protected.scope_prefix;
        if self.frame.operands.len() != site.operand_count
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
                        || matches!(&live.record, LoopRecord::ForOf(iterator) if iterator.done)
                        || !matches!(
                            self.frame.saved_completions.get(layout.completion_depth),
                            Some(Some(_))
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
                "active async frame does not match verified Await",
            ));
        }
        let for_in_count = site
            .active_loops
            .iter()
            .filter(|layout| layout.kind == LoopKind::ForIn)
            .count() as u32;
        let header = SuspendedHeader {
            artifact,
            function: activation.function,
            await_offset: site.byte_offset,
            callee: activation.callee,
            home,
            global: self.frame.global,
            result: activation.result,
            awaited,
            owner,
            scope_count: self.frame.scopes.len() as u32,
            operand_count: site.operand_count as u32,
            saved_completion_count: site.saved_completion_count as u32,
            pending_count: (self.profile.has_protected())
                .then_some(self.frame.protected.pending.len() as u32),
            loop_count: site.active_loops.len() as u32 - for_in_count,
            for_in_count,
            pattern_count: site.active_patterns.len() as u32,
            reference_count: site.binding_references.len() as u32,
            spread_count: site.active_spreads.len() as u32,
            literal_count: site.active_object_literals.len() as u32,
        };
        self.charge_capture_slots()?;
        let (patterns, references) = self.capture_patterns(&site)?;
        let mut loops = Vec::with_capacity(header.loop_count as usize);
        let mut for_in = Vec::with_capacity(header.for_in_count as usize);
        let mut ownership = Vec::with_capacity(header.for_in_count as usize);
        for (live, layout) in std::mem::take(&mut self.frame.loops)
            .into_iter()
            .zip(&site.active_loops)
        {
            match live.record {
                LoopRecord::ForOf(iterator) => loops.push(SuspendedLoop {
                    acquire_offset: layout.byte_offset,
                    iterator: iterator.iterator,
                    next: iterator.next,
                }),
                LoopRecord::ForIn(cursor) => {
                    self.charge(1)?; // For-in slot
                    self.charge(1)?; // Current object Value
                    let owner = ForInOwner::Suspended(id, for_in.len() as u32);
                    ownership.push(cursor.owner_change(owner));
                    for_in.push(SuspendedForIn {
                        acquire_offset: layout.byte_offset,
                        enumeration: cursor.id,
                    });
                }
            }
        }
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
            record.owner = SpreadOwner::Suspended {
                frame: id.0,
                slot: slot as u32,
            };
            ownership.push(spread_header_change(live.id, record));
            spreads.push(SuspendedSpread {
                begin_offset: record.begin,
                builder: live.id,
            });
        }
        let object_literals = self.capture_object_literals()?;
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
        let mut changes = frame.changes(id)?;
        changes.extend(ownership);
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

    fn capture_object_literals(&mut self) -> VmResult<Vec<SuspendedObjectLiteral>> {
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
            if self.heap.object_literal_owner(target)?.is_some() {
                return Err(invalid_code(
                    "active object literal already has a suspended owner",
                ));
            }
            self.charge(1)?; // Forward slot.
            self.charge(1)?; // Backlink.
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
        id: ContinuationId,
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
            self.charge(1)?;
            let owner = ObjectLiteralOwner { frame: id, slot };
            if self.heap.object_literal_owner(stored.target)? != Some(owner) {
                return Err(invalid_code("invalid continuation object literal owner"));
            }
            self.charge(1)?;
            if self.heap.kind(stored.target)? != ObjectKind::Ordinary
                || !self.heap.is_extensible(stored.target)?
            {
                return Err(invalid_code("invalid continuation object literal target"));
            }
            targets.push(stored.target);
        }
        for (slot, target) in (0..).zip(targets) {
            self.charge(1)?;
            ownership.push(Change::Delete(object_literal_key(id, slot)));
            self.charge(1)?;
            ownership.push(Change::Delete(object_literal_owner_key(target)));
        }
        Ok(())
    }

    fn restore_spreads(
        &mut self,
        id: ContinuationId,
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
                || header.owner != (SpreadOwner::Suspended { frame: id.0, slot })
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

    fn charge_capture_slots(&mut self) -> VmResult<()> {
        fn string_len(value: Option<&Value>) -> usize {
            match value {
                Some(Value::String(units)) => units.len(),
                _ => 0,
            }
        }

        self.charge(1)?;
        self.charge_units(string_len(Some(&self.frame.receiver)))?;
        for _ in 0..self.frame.scopes.len() {
            self.charge(1)?;
        }
        for index in 0..self.frame.operands.len() {
            self.charge(1)?;
            self.charge_units(string_len(self.frame.operands.get(index)))?;
        }
        self.charge(1)?;
        self.charge_units(string_len(self.frame.completion.as_ref()))?;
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
            let LoopRecord::ForOf(iterator) = &self.frame.loops[index].record else {
                continue;
            };
            let iterator_len = string_len(Some(&iterator.iterator));
            let next_len = string_len(Some(&iterator.next));
            self.charge(1)?; // Loop point
            self.charge(1)?; // Iterator Value
            self.charge_units(iterator_len)?;
            self.charge(1)?; // Captured next Value
            self.charge_units(next_len)?;
        }
        Ok(())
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
        self.charge(1)?;
        let header = self.heap.continuation_header(id)?;
        let resume =
            self.heap
                .validate_continuation_job(id, header, index, job.compartment, completion)?;
        let program = self.load_closure_program(header.artifact)?;
        let function = program
            .functions()
            .get((header.function - 1) as usize)
            .filter(|function| function.is_async)
            .ok_or_else(|| invalid_code("continuation function is not async"))?;
        let site = program
            .await_site_at_offset(header.function as usize, header.await_offset)
            .ok_or_else(|| invalid_code("continuation site is not a reachable Await"))?;
        self.check_guest_function_kind(header.callee, function)?;
        if self.checked_kind(header.callee)? != ObjectKind::Function {
            return Err(invalid_code("continuation callee is not a closure"));
        }
        let closure = self.read_closure(header.callee)?;
        if closure.code != header.artifact
            || closure.function != header.function
            || closure.compartment != header.home.0
            || closure.global != header.global
            || compartment_global(self.heap.group(), header.home.0)? != Some(header.global)
            || self.checked_kind(header.global)? != ObjectKind::Ordinary
        {
            return Err(invalid_code("continuation callee realm mismatch"));
        }
        let method_home = self.restore_method_home(header.callee, function)?;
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
            .partition(|layout| layout.kind == LoopKind::ForOf);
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
        {
            return Err(invalid_code(
                "continuation dimensions do not match verified Await",
            ));
        }
        let pair = self
            .heap
            .open_promise_capability(header.result, header.home)?;
        self.bind_job_script(job.active_script)?;

        self.charge(1)?;
        let receiver = self.heap.continuation_receiver(id)?;
        self.check_restored_value(Some(&receiver))?;
        if function.is_arrow {
            let captured = self.read_arrow_this(header.callee)?;
            let matches = match (&receiver, &captured) {
                (Value::String(left), Value::String(right)) => {
                    self.charge_units(left.len().min(right.len()))?;
                    left == right
                }
                (Value::Number(left), Value::Number(right)) => {
                    pigiron_object_descriptors::same_number(*left, *right)
                }
                _ => receiver == captured,
            };
            if !matches {
                return Err(invalid_code("continuation arrow receiver mismatch"));
            }
        }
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
                    self.check_scope_binding(scope, name, true, true)?;
                }
                if function.is_arrow {
                    self.charge(1)?;
                    // A presence check needs no cell payload.
                    if read_point(self.heap.group(), scoped_key(scope, "arguments"), 0)?.is_some() {
                        return Err(invalid_code("unexpected continuation arrow arguments cell"));
                    }
                } else {
                    self.check_scope_binding(scope, "arguments", function.formals.is_none(), true)?;
                }
                if let (false, Some(Op::InstantiateBody(_, functions, vars))) =
                    (separate_vars, body)
                {
                    let parameters: BTreeSet<_> = function.parameters.iter().collect();
                    for name in functions.iter().map(|(name, _)| name).chain(vars) {
                        if !parameters.contains(name) {
                            self.check_scope_binding(scope, name, true, true)?;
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
                            self.check_scope_binding(scope, name, true, true)?;
                        }
                    }
                    (
                        Some(Op::EnterScope(bindings) | Op::InstantiateBody(bindings, ..)),
                        Some(scope),
                    ) if !bindings.is_empty() => {
                        for binding in bindings {
                            self.check_scope_binding(scope, &binding.name, binding.mutable, false)?;
                        }
                    }
                    (Some(Op::EnterScope(bindings) | Op::InstantiateBody(bindings, ..)), None)
                        if bindings.is_empty() => {}
                    (Some(Op::CatchEntry(region)), Some(scope)) => {
                        let name = program
                            .regions(header.function as usize)
                            .get(*region as usize)
                            .and_then(|region| region.binding.as_deref())
                            .ok_or_else(|| {
                                invalid_code("missing verified continuation catch binding")
                            })?;
                        self.check_scope_binding(scope, name, true, true)?;
                    }
                    _ => return Err(invalid_code("continuation scope occupancy mismatch")),
                }
            }
            scopes.push(scope);
        }
        let mut operands = Vec::with_capacity(site.operand_count);
        for slot in 0..header.operand_count {
            self.charge(1)?;
            let value = self.heap.continuation_operand(id, slot)?;
            self.check_restored_value(Some(&value))?;
            operands.push(value);
        }
        self.charge(1)?;
        let saved = self.heap.continuation_completion(id)?;
        self.check_restored_value(saved.as_ref())?;
        let mut saved_completions = Vec::with_capacity(site.saved_completion_count);
        for slot in 0..header.saved_completion_count {
            self.charge(1)?;
            let value = self
                .heap
                .continuation_saved_completion(id, header.operand_count, slot)?;
            self.check_restored_value(value.as_ref())?;
            saved_completions.push(value);
        }
        let mut pending = Vec::with_capacity(pending_count as usize);
        for index in 0..pending_count {
            self.charge(1)?;
            let slot = self.heap.continuation_pending(id, index)?;
            self.check_restored_value(slot.value.as_ref())?;
            pending.push(slot);
        }
        if !site.allows_pending(&pending.iter().map(pending_signature).collect::<Vec<_>>()) {
            return Err(invalid_code(
                "invalid continuation pending completion relation",
            ));
        }
        for layout in &site.active_loops {
            if !matches!(
                saved_completions.get(layout.completion_depth),
                Some(Some(_))
            ) {
                return Err(invalid_code("missing continuation loop accumulator"));
            }
        }
        let mut iterators = Vec::with_capacity(header.loop_count as usize);
        for (slot, layout) in (0..).zip(for_of_layouts) {
            self.charge(1)?; // Loop point, including eventual deletion
            let record = self
                .heap
                .continuation_for_of(id, slot, layout.byte_offset)?;
            self.charge(1)?;
            let iterator = self.heap.continuation_iterator_value(&record)?;
            self.check_restored_value(Some(&iterator))?;
            self.charge(1)?;
            let next = self.heap.continuation_next_value(&record)?;
            self.check_restored_value(Some(&next))?;
            iterators.push(IteratorRecord {
                iterator,
                next,
                done: false,
            });
        }
        patterns::check_operands(&site, &operands)?;
        for &(position, kind) in &site.expression_operands {
            let value = operands
                .get(position)
                .ok_or_else(|| invalid_code("missing continuation expression operand"))?;
            check_expression_operand(kind, value)?;
            if let (
                ExpressionOperandKind::MemberReceiver | ExpressionOperandKind::MemberKey,
                Value::DynamicSymbol(id),
            ) = (kind, value)
            {
                self.validate_dynamic_symbol(*id)?;
            }
        }
        let patterns = self.restore_patterns(id, scope_prefix, &site)?;
        let references =
            self.restore_references(id, scope_prefix, &site, &scopes, &function.ops)?;
        let mut cursors = Vec::with_capacity(for_in_layouts.len());
        let mut identities = BTreeSet::new();
        let mut name_bytes = 0;
        let mut ownership = Vec::with_capacity(for_in_layouts.len());
        for (slot, layout) in (0..).zip(for_in_layouts) {
            self.charge(1)?; // For-in slot
            self.charge(1)?; // Current object Value
            let record = self
                .heap
                .continuation_for_in(id, slot, layout.byte_offset)?;
            if !identities.insert(record.enumeration) {
                return Err(invalid_code("aliased continuation for-in slots"));
            }
            let cursor = self.heap.for_in_read_suspended(
                id,
                slot,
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
                    LoopKind::ForOf => {
                        LoopRecord::ForOf(iterators.next().expect("restored for-of"))
                    }
                    LoopKind::ForIn => LoopRecord::ForIn(cursors.next().expect("restored for-in")),
                },
            })
            .collect();
        let spreads = self.restore_spreads(id, &site.active_spreads, &mut ownership)?;
        self.restore_object_literals(id, &site.active_object_literals, &operands, &mut ownership)?;
        let (value, fulfilled) = match completion {
            Completion::Fulfill(id) => (self.heap.promise_value(id)?, true),
            Completion::Reject(id) => (self.heap.promise_value(id)?, false),
        };
        self.check_value_reference(&value)?;
        let mut changes = resume.consume_changes();
        changes.extend(ownership);
        self.heap.pop_promise_job_with(queue, index, &changes)?;

        let protected = ProtectedFrame::restore(scope_prefix, site.active_regions, pending);
        self.frame = Frame {
            compartment: header.home.0,
            global: header.global,
            receiver,
            method_home,
            code: Some(header.artifact),
            operands,
            scopes,
            completion: saved,
            saved_completions,
            protected,
            loops,
            spreads,
            object_literals: site.active_object_literals,
            patterns,
            references,
            formal_arguments: None,
            async_activation: Some(Activation {
                callee: header.callee,
                function: header.function,
                result: header.result,
            }),
        };
        self.call_depth = 1;
        let function_index = header.function as usize;
        let mut pc = site.op_index + 1;
        let completion = if fulfilled {
            self.push(value)
                .and_then(|()| self.execute_at(&program, function_index, pc))
        } else if self.profile.has_protected() {
            self.route_guest_throw(&program, function_index, &mut pc, Stop::Throw(value))
                .and_then(|completion| match completion {
                    Some(value) => Ok(value),
                    None => self.execute_at(&program, function_index, pc),
                })
        } else {
            Err(Stop::Throw(value))
        };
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

    fn check_scope_binding(
        &mut self,
        scope: ObjectId,
        name: &str,
        mutable: bool,
        initialized: bool,
    ) -> VmResult<()> {
        self.charge(1)?;
        let cell = self
            .read_cell(scoped_key(scope, name))?
            .ok_or_else(|| invalid_code("missing continuation scope binding"))?;
        if cell.mutable != mutable || (initialized && cell.value.is_none()) {
            return Err(invalid_code("invalid continuation scope binding"));
        }
        if let Some(value) = &cell.value {
            self.check_value_reference(value)?;
        }
        Ok(())
    }

    fn check_restored_value(&mut self, value: Option<&Value>) -> VmResult<()> {
        if let Some(value) = value {
            if let Value::String(units) = value {
                self.charge_units(units.len())?;
            }
            self.check_value_reference(value)?;
        }
        Ok(())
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
