//! Source async generators, with one durable request head and one resumer.

mod drain;
mod resume;

use std::rc::Rc;

use pigiron_promise_jobs::{
    CapabilityId, CompartmentId, Completion, ContinuationId, Job, JobKind, JobQueue, PromiseId,
    PromiseState, Reaction, ReactionAction, ReactionBranch, Registration,
};

use crate::{
    compiler::{AsyncGeneratorMode as Mode, AwaitSite, Op, ScriptProgram},
    heap::{
        async_from_sync::{handler_id, Owner},
        async_generators::{
            handler_callable, key, object_word, AwaitOwner, Drain, FrameHeader, Handler, Header,
            Kind, Request, State, HANDLER_TAG, MAX_REQUESTS,
        },
        continuation::{
            async_frame_site, AsyncResumeMode, FrameLayout, PendingCompletion, PendingKind,
            ResumeOwner, SuspendedLoop, SuspensionId, ASYNC_CLOSE_BIT,
        },
        object_key,
        promise::{IntrinsicCapability, MAX_PROMISE_REACTIONS, MAX_VALUE_BYTES},
        Heap, ObjectId, Value,
    },
    store::{Change, PointKey, StoreGroup},
};

use super::{
    generators::Activation,
    invalid_code,
    iterators::{require_object, IteratorRecord},
    promises::promise_object,
    realm::PropertyKey,
    values::truthy,
    Frame, Instruction, Stop, Vm, VmResult, MAX_CALL_DEPTH,
};

type Delegate = (IteratorRecord, bool);

struct Restored {
    header: FrameHeader,
    program: Rc<ScriptProgram>,
    site: AwaitSite,
    frame: Frame,
    delegate: Option<Delegate>,
    close: Option<PendingCompletion>,
    changes: Vec<Change>,
}

fn delegated(mode: Mode) -> bool {
    matches!(
        mode,
        Mode::DelegatedNext
            | Mode::DelegatedThrow
            | Mode::DelegatedReturn
            | Mode::DelegatedRequest
            | Mode::DelegatedUnwrap
    )
}

impl<G: StoreGroup> Vm<'_, G> {
    pub(super) fn validate_async_generator_grant(
        &mut self,
        home: CompartmentId,
        program: &ScriptProgram,
    ) -> VmResult<()> {
        self.charge(1)?;
        crate::program_wire::validate_closure_grant(self.heap.group(), home.0, program).map_err(
            |error| match error {
                crate::program_wire::ProgramError::Store(error) => Stop::Store(error),
                _ => invalid_code("invalid async generator Code grant"),
            },
        )
    }

    fn asyncgen_read(&mut self, key: PointKey, width: usize) -> VmResult<Option<Vec<u8>>> {
        self.charge(1)?;
        Ok(self.heap.group().read_bounded(&key, width)?)
    }

    fn asyncgen_required(&mut self, key: PointKey, width: usize) -> VmResult<Vec<u8>> {
        self.asyncgen_read(key, width)?
            .ok_or_else(|| invalid_code("missing async generator record"))
    }

    fn asyncgen_stage(&mut self, changes: &[Change]) -> VmResult<()> {
        self.charge(changes.len() as u64)?;
        Ok(self.heap.group().stage(changes, &[])?)
    }

    pub(super) fn asyncgen_header(&mut self, generator: ObjectId) -> VmResult<Header> {
        Ok(Header::decode(&self.asyncgen_required(
            key(b"/", object_word(generator), &[]),
            41,
        )?)?)
    }

    fn asyncgen_request_at(
        &mut self,
        generator: ObjectId,
        ordinal: u64,
    ) -> VmResult<(Request, IntrinsicCapability)> {
        let point = key(b"-request/", object_word(generator), &ordinal.to_be_bytes());
        let data = if self.profile.supports_bigint_primitive() {
            self.charge(1)?;
            self.read_bigint_value_point(&point, 9 + MAX_VALUE_BYTES, 9)?
                .ok_or_else(|| invalid_code("missing async generator request"))?
        } else {
            self.asyncgen_required(point, 9 + MAX_VALUE_BYTES)?
        };
        let request = Request::decode(&data, self.profile)?;
        self.check_frame_value(Some(&request.value), true)?;
        let reverse =
            self.asyncgen_required(key(b"-capability/", request.capability.0, &[]), 16)?;
        if reverse[..] != [generator.to_bytes(), ordinal.to_be_bytes()].concat() {
            return Err(invalid_code(
                "async generator request has wrong capability owner",
            ));
        }
        let (pair, home) = self
            .heap
            .open_async_generator_capability(request.capability)?;
        self.promise_job_global(home)?;
        Ok((request, pair))
    }

    fn asyncgen_pop(
        &mut self,
        generator: ObjectId,
        mut header: Header,
    ) -> VmResult<(Request, IntrinsicCapability)> {
        if header.head >= header.tail {
            return Err(invalid_code("empty async generator FIFO"));
        }
        let (request, pair) = self.asyncgen_request_at(generator, header.head)?;
        self.charge(1)?;
        if matches!(request.value, Value::BigInt(_)) {
            let key = key(
                b"-request/",
                object_word(generator),
                &header.head.to_be_bytes(),
            );
            self.charge(key.key.len() as u64)?;
        }
        let mut changes = request.deletions(generator, header.head).to_vec();
        changes.push(Heap::<G>::delete_promise_capability_change(
            request.capability,
        ));
        header.head += 1;
        changes.push(header.change(generator));
        self.asyncgen_stage(&changes)?;
        Ok((request, pair))
    }

    fn charge_async_generator_tombstones(
        &mut self,
        id: ContinuationId,
        restored: &Restored,
    ) -> VmResult<()> {
        self.charge_frame_tombstones(SuspensionId::AsyncGenerator(id), &restored.frame)?;
        if let Some((delegate, _)) = &restored.delegate {
            self.meter_bigint_tombstone(
                &key(b"-delegate/", id.0, &[]),
                [&delegate.iterator, &delegate.next],
            )?;
        }
        if let Some(close) = &restored.close {
            self.meter_bigint_tombstone(&key(b"-close/", id.0, &[]), close.value.iter())?;
        }
        Ok(())
    }

    fn asyncgen_resolve(
        &mut self,
        pair: IntrinsicCapability,
        completion: VmResult<Value>,
        done: bool,
    ) -> VmResult<()> {
        let (resolver, value) = match completion {
            Ok(value) => (pair.resolve, self.iterator_result(value, done)?),
            Err(stop) => (pair.reject, self.guest_throw(stop)?),
        };
        self.call(&Value::Undefined, &Value::Object(resolver), &[value])?;
        Ok(())
    }

    pub(super) fn async_generator_start(
        &mut self,
        program: &ScriptProgram,
        index: usize,
    ) -> VmResult<Instruction> {
        let active = self
            .frame
            .generator_activation
            .filter(|active| active.object.is_none())
            .ok_or_else(|| invalid_code("async generator Start outside instantiation"))?;
        let candidate = self.iterator_get(
            &Value::Object(active.callee),
            &PropertyKey::from("prototype"),
        )?;
        let prototype = match candidate {
            Value::Object(_) | Value::Native(_) => candidate,
            _ => self.realm_intrinsic("AsyncGenerator.prototype"),
        };
        self.charge(1)?;
        let generator = self.heap.allocate_async_generator()?;
        self.heap.set_prototype_override(generator, &prototype)?;
        let home = CompartmentId(self.frame.compartment);
        let header = Header {
            state: State::SuspendedStart,
            home,
            activation: ContinuationId(0),
            head: 1,
            tail: 1,
            drain: 0,
        };
        self.frame.generator_activation.as_mut().unwrap().object = Some(generator);
        let site = program
            .async_generator_site(active.function as usize, index, Mode::Entry)
            .ok_or_else(|| invalid_code("unverified async generator entry"))?;
        self.asyncgen_install(header, site, Mode::Entry, None, None, None)?;
        Ok(Instruction::Suspend(Value::Object(generator)))
    }

    fn active_asyncgen(&self) -> VmResult<(ObjectId, u64, Activation)> {
        let active = self
            .frame
            .generator_activation
            .ok_or_else(|| invalid_code("missing async generator activation"))?;
        let (Some(generator), Some(head)) = (active.object, active.async_head) else {
            return Err(invalid_code("missing active async generator request"));
        };
        Ok((generator, head, active))
    }

    pub(super) fn async_generator_request(
        &mut self,
        receiver: &Value,
        args: &[Value],
        kind: Kind,
    ) -> VmResult<Value> {
        let home = CompartmentId(self.frame.compartment);
        let pair = self.new_promise(home)?;
        let promise = promise_object(pair.promise);
        let generator = match receiver {
            Value::Object(id) if self.heap.is_async_generator(*id)? => *id,
            _ => {
                self.asyncgen_resolve(pair, Err(Stop::TYPE_ERROR), true)?;
                return Ok(promise);
            }
        };
        let mut header = self.asyncgen_header(generator)?;
        let local = self.executing_generators.contains(&generator);
        let original_state = header.state;
        let input = args.first().cloned().unwrap_or(Value::Undefined);
        let mut restored = if local {
            if !matches!(header.state, State::Executing | State::DrainingQueue)
                || header.activation.0 != 0
                || header.drain != 0
            {
                return Err(invalid_code("invalid local async generator state"));
            }
            None
        } else {
            header.validate_committed()?;
            self.promise_job_global(header.home)?;
            match header.state {
                State::SuspendedStart | State::SuspendedYield => {
                    Some(self.asyncgen_restore(generator, header, None)?)
                }
                State::Executing => {
                    self.asyncgen_validate_await(generator, header)?;
                    None
                }
                State::DrainingQueue => {
                    self.asyncgen_validate_drain(generator, header)?;
                    None
                }
                State::Completed => None,
            }
        };
        if local && header.head != header.tail {
            self.asyncgen_request_at(generator, header.head)?;
        }
        if original_state == State::Completed && kind != Kind::Return {
            let completion = if kind == Kind::Throw {
                Err(Stop::Throw(input))
            } else {
                Ok(Value::Undefined)
            };
            self.asyncgen_resolve(pair, completion, true)?;
            return Ok(promise);
        }
        if original_state == State::SuspendedStart && kind == Kind::Throw {
            let mut entry = restored
                .take()
                .ok_or_else(|| invalid_code("missing async generator entry to discard"))?;
            self.charge(1)?;
            self.charge_async_generator_tombstones(header.activation, &entry)?;
            header.state = State::Completed;
            header.activation = ContinuationId(0);
            entry.changes.push(header.change(generator));
            self.asyncgen_stage(&entry.changes)?;
            self.asyncgen_resolve(pair, Err(Stop::Throw(input)), true)?;
            return Ok(promise);
        }
        if header.tail - header.head == MAX_REQUESTS {
            return Err(Stop::Resource("async-generator-requests"));
        }
        let ordinal = header.tail;
        if self
            .asyncgen_read(
                key(b"-request/", object_word(generator), &ordinal.to_be_bytes()),
                9 + MAX_VALUE_BYTES,
            )?
            .is_some()
        {
            return Err(invalid_code("async generator tail request already exists"));
        }
        header.tail = ordinal
            .checked_add(1)
            .ok_or(Stop::Resource("async-generator-request-identities"))?;
        self.charge(1)?;
        if let Value::String(units) = &input {
            self.charge_units(units.len())?;
        }
        let capability = CapabilityId(self.fresh_promise_identity()?);
        if self
            .asyncgen_read(key(b"-capability/", capability.0, &[]), 16)?
            .is_some()
        {
            return Err(invalid_code(
                "async generator capability already has an owner",
            ));
        }
        self.charge(1)?;
        self.heap.write_promise_capability(capability, pair)?;
        let request = Request {
            kind,
            value: input,
            capability,
        };
        if matches!(request.value, Value::BigInt(_)) {
            let point = key(b"-request/", object_word(generator), &ordinal.to_be_bytes());
            self.meter_retained_value(&request.value)?;
            self.meter_bigint_point_write(&point, &request.value, 9)?;
        }
        let mut changes = request.changes(generator, ordinal).to_vec();
        if let Some(restored) = &mut restored {
            self.charge(1)?;
            self.charge_async_generator_tombstones(header.activation, restored)?;
            changes.append(&mut restored.changes);
            header.activation = ContinuationId(0);
            header.state = if original_state == State::SuspendedStart && kind != Kind::Normal {
                State::DrainingQueue
            } else {
                State::Executing
            };
        } else if original_state == State::Completed {
            header.state = State::DrainingQueue;
        }
        changes.push(header.change(generator));
        self.asyncgen_stage(&changes)?;

        if let Some(restored) = restored.filter(|_| header.state == State::Executing) {
            self.asyncgen_run(generator, restored, Ok(request.value), kind)?;
        } else if matches!(original_state, State::Completed | State::SuspendedStart) {
            self.asyncgen_with_local(generator, |vm| vm.asyncgen_drain(generator))?;
        }
        Ok(promise)
    }

    fn asyncgen_with_local<T>(
        &mut self,
        generator: ObjectId,
        f: impl FnOnce(&mut Self) -> VmResult<T>,
    ) -> VmResult<T> {
        self.executing_generators.push(generator);
        let result = f(self);
        self.executing_generators.pop();
        result
    }

    fn asyncgen_install(
        &mut self,
        mut header: Header,
        site: AwaitSite,
        mode: Mode,
        delegate: Option<&Delegate>,
        close: Option<PendingCompletion>,
        awaited: Option<PromiseId>,
    ) -> VmResult<()> {
        let active = self
            .frame
            .generator_activation
            .ok_or_else(|| invalid_code("missing generator activation"))?;
        let generator = active
            .object
            .ok_or_else(|| invalid_code("missing generator object"))?;
        let activation = ContinuationId(self.fresh_promise_identity()?);
        let head = if awaited.is_some() {
            active
                .async_head
                .ok_or_else(|| invalid_code("missing generator request"))?
        } else {
            0
        };
        if header.activation.0 != 0
            || header.drain != 0
            || (head != 0 && (head != header.head || header.head == header.tail))
            || (head == 0 && header.head != header.tail)
            || (mode == Mode::Entry && header.state != State::SuspendedStart)
            || (mode != Mode::Entry && header.state != State::Executing)
            || (delegate.is_some() != delegated(mode))
            || (close.is_some() != (mode == Mode::LoopClose))
        {
            return Err(invalid_code(
                "async generator suspension has wrong request owner",
            ));
        }
        let home = CompartmentId(self.frame.compartment);
        if header.home != home {
            return Err(invalid_code("async generator body has wrong home"));
        }
        self.charge(1)?;
        let layout = FrameLayout {
            artifact: self
                .frame
                .code
                .ok_or_else(|| invalid_code("missing async generator Code"))?,
            function: active.function,
            offset: site.byte_offset,
            callee: active.callee,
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
            class_count: Some(0),
        };
        let id = SuspensionId::AsyncGenerator(activation);
        let (frame, owners) =
            self.capture_activation_inner(id, &site, layout, mode == Mode::LoopStep)?;
        let mut changes = frame.async_generator_changes(activation, generator, head, mode)?;
        changes.extend(owners);
        if let Some((delegate, adapted)) = delegate {
            for value in [&delegate.iterator, &delegate.next] {
                if let Value::String(units) = value {
                    self.charge_units(units.len())?;
                }
            }
            let point = key(b"-delegate/", activation.0, &[]);
            self.meter_bigint_iterator_write(&point, delegate, 9)?;
            let data = SuspendedLoop {
                acquire_offset: site.byte_offset,
                iterator: delegate.iterator.clone(),
                next: delegate.next.clone(),
                adapted: *adapted,
            };
            changes.push(Change::Put(point, data.encode()?));
        }
        if let Some(close) = close {
            if let Some(Value::String(units)) = &close.value {
                self.charge_units(units.len())?;
            }
            let point = key(b"-close/", activation.0, &[]);
            if let Some(value) = &close.value {
                self.meter_retained_value(value)?;
                self.meter_bigint_point_write(&point, value, 10)?;
            }
            let Change::Put(_, bytes) = close.async_close_change(activation)? else {
                unreachable!()
            };
            changes.push(Change::Put(point, bytes));
        }
        header.activation = activation;
        header.state = if awaited.is_some() {
            State::Executing
        } else if mode == Mode::Entry {
            State::SuspendedStart
        } else {
            State::SuspendedYield
        };
        changes.push(header.change(generator));
        if let Some(awaited) = awaited {
            self.asyncgen_register_resume(activation, awaited, home, changes)?;
        } else {
            self.asyncgen_stage(&changes)?;
        }
        self.frame.generator_activation.as_mut().unwrap().suspended = true;
        Ok(())
    }

    fn asyncgen_register_resume(
        &mut self,
        id: ContinuationId,
        awaited: PromiseId,
        home: CompartmentId,
        mut changes: Vec<Change>,
    ) -> VmResult<()> {
        self.charge(1)?;
        let mut state = self.heap.promise_state(awaited)?;
        let branch = ReactionBranch {
            compartment: home,
            action: ReactionAction::Resume(id),
        };
        let reaction = Reaction {
            on_fulfilled: branch,
            on_rejected: branch,
        };
        match state {
            PromiseState::Pending { count } => {
                if count == MAX_PROMISE_REACTIONS {
                    return Err(Stop::Resource("promise-reactions"));
                }
                let Registration::Retain { index, reaction } = state
                    .register(reaction, None)
                    .map_err(|_| Stop::Resource("promise-reactions"))?
                else {
                    return Err(invalid_code(
                        "pending async generator Await scheduled a job",
                    ));
                };
                changes.push(
                    AwaitOwner {
                        awaited,
                        owner: ResumeOwner::PendingReaction(index),
                    }
                    .change(id),
                );
                self.charge(changes.len() as u64)?;
                self.heap
                    .retain_promise_reaction_with(awaited, state, index, reaction, &changes)?;
            }
            PromiseState::Settled(_) => {
                let (mut queue, script) = self.prepare_enqueue()?;
                let Registration::Enqueue(job) = state
                    .register(reaction, script)
                    .map_err(|_| Stop::Resource("promise-reactions"))?
                else {
                    return Err(invalid_code(
                        "settled async generator Await retained a reaction",
                    ));
                };
                let write = queue
                    .enqueue(job)
                    .map_err(|_| Stop::Resource("promise-jobs"))?;
                changes.push(
                    AwaitOwner {
                        awaited,
                        owner: ResumeOwner::RunnableJob(write.index),
                    }
                    .change(id),
                );
                self.charge(changes.len() as u64)?;
                self.heap
                    .stage_promise_enqueue_with(queue, write, None, &changes)?;
            }
        }
        Ok(())
    }

    pub(super) fn async_generator_suspend_inherited(
        &mut self,
        awaited: PromiseId,
        select: impl FnOnce(&ScriptProgram) -> Option<AwaitSite>,
        close: Option<PendingCompletion>,
    ) -> VmResult<()> {
        let (generator, _, active) = self.active_asyncgen()?;
        let program = self.load_closure_program(
            self.frame
                .code
                .ok_or_else(|| invalid_code("missing generator Code"))?,
        )?;
        let site = select(&program)
            .ok_or_else(|| invalid_code("unverified async generator Await site"))?;
        let mode = if close.is_some() {
            Mode::LoopClose
        } else if matches!(
            program.functions()[active.function as usize - 1].ops[site.op_index],
            Op::ForAwaitStep
        ) {
            Mode::LoopStep
        } else {
            Mode::BodyAwait
        };
        let header = self.asyncgen_header(generator)?;
        self.asyncgen_install(header, site, mode, None, close, Some(awaited))
    }

    fn asyncgen_await(
        &mut self,
        program: &ScriptProgram,
        index: usize,
        mode: Mode,
        input: &Value,
        delegate: Option<&Delegate>,
    ) -> VmResult<()> {
        let (generator, _, active) = self.active_asyncgen()?;
        let site = program
            .async_generator_site(active.function as usize, index, mode)
            .ok_or_else(|| invalid_code("unverified async generator Await"))?;
        let awaited = self.await_promise(input, CompartmentId(self.frame.compartment))?;
        let header = self.asyncgen_header(generator)?;
        self.asyncgen_install(header, site, mode, delegate, None, Some(awaited))?;
        Err(Stop::Suspended)
    }

    pub(super) fn async_generator_instruction(
        &mut self,
        program: &ScriptProgram,
        index: usize,
        op: &Op,
        value: Value,
    ) -> VmResult<Instruction> {
        match op {
            Op::AsyncGeneratorYield => {
                self.asyncgen_await(program, index, Mode::PlainValue, &value, None)?
            }
            Op::AsyncGeneratorReturn => {
                self.asyncgen_await(program, index, Mode::BodyReturn, &value, None)?
            }
            Op::AsyncGeneratorDelegate => {
                let delegate = self.acquire_async_iterator(&value)?;
                self.asyncgen_delegate(program, index, Kind::Normal, Value::Undefined, delegate)?;
            }
            _ => return Err(invalid_code("wrong async generator instruction")),
        }
        Err(invalid_code("async generator Await returned synchronously"))
    }

    fn asyncgen_delegate(
        &mut self,
        program: &ScriptProgram,
        index: usize,
        kind: Kind,
        value: Value,
        delegate: Delegate,
    ) -> VmResult<()> {
        self.charge(1)?;
        let (iterator, adapted) = &delegate;
        let mode = match kind {
            Kind::Normal => Mode::DelegatedNext,
            Kind::Return => Mode::DelegatedReturn,
            Kind::Throw => Mode::DelegatedThrow,
        };
        let result = if *adapted {
            match kind {
                Kind::Normal => self.async_from_sync_next(iterator, Some(&value))?,
                Kind::Return => self.async_from_sync_return(iterator, Some(&value))?,
                Kind::Throw => self.async_from_sync_throw(iterator, &value)?,
            }
        } else {
            let method = match kind {
                Kind::Normal => iterator.next.clone(),
                Kind::Return => {
                    let Some(method) =
                        self.iterator_get_method(&iterator.iterator, &PropertyKey::from("return"))?
                    else {
                        return self.asyncgen_await(
                            program,
                            index,
                            Mode::DelegatedAbsentReturn,
                            &value,
                            None,
                        );
                    };
                    method
                }
                Kind::Throw => {
                    let Some(method) =
                        self.iterator_get_method(&iterator.iterator, &PropertyKey::from("throw"))?
                    else {
                        let Some(close) = self.iterator_get_method(
                            &iterator.iterator,
                            &PropertyKey::from("return"),
                        )?
                        else {
                            return Err(Stop::TYPE_ERROR);
                        };
                        let result = self.call(&iterator.iterator, &close, &[])?;
                        return self.asyncgen_await(
                            program,
                            index,
                            Mode::DelegatedMissingThrowClose,
                            &result,
                            None,
                        );
                    };
                    method
                }
            };
            self.call(&iterator.iterator, &method, &[value])?
        };
        self.asyncgen_await(program, index, mode, &result, Some(&delegate))
    }
}

#[cfg(feature = "checkpoint-transfer")]
pub(crate) fn validate_async_generator_frame<G: StoreGroup>(
    group: &mut G,
    profile: crate::compiler::ScriptProfile,
    id: ObjectId,
    header: Header,
    code_cache: &mut std::collections::BTreeMap<[u8; 32], Rc<ScriptProgram>>,
) -> Result<(), crate::store::StoreError> {
    use super::{corrupt, promises, FuelAccounting};

    let mut vm = Vm {
        heap: Heap::new(group),
        frame: Frame::new(0, id, Value::Undefined, None, Vec::new()),
        call_depth: 0,
        private_live_owners: Default::default(),
        executing_generators: Vec::new(),
        active_array_iterators: Vec::new(),
        aggregate_error_list: Default::default(),
        reflect_list: Default::default(),
        descriptor_keys: Default::default(),
        json_usage: Default::default(),
        code_cache: std::mem::take(code_cache),
        meter_artifact_loads: false,
        fuel: FuelAccounting {
            schedule: profile.schedule(),
            initial: u64::MAX,
            consumed: 0,
            remaining: u64::MAX,
        },
        profile,
        script_association: promises::ActiveScript::Bound(None),
        output_records: 0,
        output_bytes: 0,
    };
    let result = match header.state {
        State::Executing => vm.asyncgen_validate_await(id, header),
        State::SuspendedStart | State::SuspendedYield => {
            vm.asyncgen_restore(id, header, None).map(drop)
        }
        _ => Err(invalid_code("state cannot own async generator frame")),
    };
    *code_cache = vm.code_cache;
    match result {
        Ok(()) => Ok(()),
        Err(Stop::Store(error)) => Err(error),
        Err(_) => Err(corrupt("invalid persisted async generator frame")),
    }
}
