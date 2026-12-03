//! Restore verified activations and resume the exact selected request.

use super::*;

impl<G: StoreGroup> Vm<'_, G> {
    pub(in crate::vm) fn asyncgen_frame_header(
        &mut self,
        id: ContinuationId,
    ) -> VmResult<Option<FrameHeader>> {
        self.asyncgen_read(key(b"-frame/", id.0, &[]), 121)?
            .map(|bytes| FrameHeader::decode(&bytes))
            .transpose()
            .map_err(Into::into)
    }

    fn asyncgen_await_owner(&mut self, id: ContinuationId) -> VmResult<AwaitOwner> {
        Ok(AwaitOwner::decode(&self.asyncgen_required(
            key(b"-await-owner/", id.0, &[]),
            17,
        )?)?)
    }

    pub(in crate::vm) fn asyncgen_frame_site(
        &mut self,
        id: ContinuationId,
        stored: FrameHeader,
        program: &ScriptProgram,
    ) -> VmResult<(AwaitSite, Option<PendingCompletion>)> {
        let function = stored.layout.function as usize;
        let offset = stored.layout.offset;
        if offset & ASYNC_CLOSE_BIT != 0
            || !program
                .functions()
                .get(function - 1)
                .is_some_and(|function| function.is_async && function.is_generator)
        {
            return Err(invalid_code("invalid async generator frame Code role"));
        }
        let close_key = key(b"-close/", id.0, &[]);
        let close_record =
            if self.profile.supports_bigint_primitive() && stored.mode == Mode::LoopClose {
                self.charge(1)?;
                self.read_bigint_value_point(&close_key, 10 + MAX_VALUE_BYTES, 10)?
            } else {
                self.asyncgen_read(close_key, 10 + MAX_VALUE_BYTES)?
            };
        let (site, close) = if stored.mode == Mode::LoopClose {
            let (site, selection) = async_frame_site(
                program,
                self.profile,
                function,
                offset | ASYNC_CLOSE_BIT,
                close_record.as_deref(),
            )?;
            let AsyncResumeMode::Close { acquire, kind } = selection else {
                return Err(invalid_code("wrong async generator close mode"));
            };
            let value = self
                .heap
                .continuation_close_value(close_record.as_ref().unwrap())?;
            self.check_frame_value(Some(&value), false)?;
            (
                site,
                Some(PendingCompletion {
                    region: acquire,
                    kind,
                    value: Some(value),
                }),
            )
        } else {
            if close_record.is_some() {
                return Err(invalid_code("unexpected async generator close point"));
            }
            let site = program
                .async_generator_site_at_offset(function, offset, stored.mode)
                .ok_or_else(|| invalid_code("unverified async generator resume site"))?;
            (site, None)
        };
        Ok((site, close))
    }

    fn asyncgen_discard_validation(&mut self, restored: Restored) -> VmResult<()> {
        for class in restored.frame.classes {
            self.release_private_owner(class.get())?;
        }
        Ok(())
    }

    pub(super) fn asyncgen_restore(
        &mut self,
        generator: ObjectId,
        header: Header,
        frame_header: Option<FrameHeader>,
    ) -> VmResult<Restored> {
        let id = header.activation;
        let stored = match frame_header {
            Some(stored) => stored,
            None => self
                .asyncgen_frame_header(id)?
                .ok_or_else(|| invalid_code("missing async generator frame"))?,
        };
        let mode_ok = match header.state {
            State::Executing => {
                stored.head == header.head
                    && !matches!(
                        stored.mode,
                        Mode::Entry | Mode::PlainRequest | Mode::DelegatedRequest
                    )
            }
            State::SuspendedStart => stored.head == 0 && stored.mode == Mode::Entry,
            State::SuspendedYield => {
                stored.head == 0
                    && matches!(stored.mode, Mode::PlainRequest | Mode::DelegatedRequest)
            }
            _ => false,
        };
        if stored.generator != generator
            || stored.layout.home != header.home
            || !mode_ok
            || stored.layout.offset & ASYNC_CLOSE_BIT != 0
            || !self.heap.is_async_generator(generator)?
            || self.heap.has_continuation_frame(id)?
        {
            return Err(invalid_code("wrong async generator frame owner or mode"));
        }
        if header.state == State::Executing {
            let (request, _) = self.asyncgen_request_at(generator, header.head)?;
            let kind_ok = match stored.mode {
                Mode::PlainReturn
                | Mode::DelegatedUnwrap
                | Mode::DelegatedReturn
                | Mode::DelegatedAbsentReturn => request.kind == Kind::Return,
                Mode::DelegatedThrow | Mode::DelegatedMissingThrowClose => {
                    matches!(request.kind, Kind::Return | Kind::Throw)
                }
                _ => true,
            };
            if !kind_ok {
                return Err(invalid_code(
                    "async generator mode mismatches its request kind",
                ));
            }
        }
        let prototype = self
            .heap
            .prototype_override(generator)?
            .ok_or_else(|| invalid_code("missing async generator prototype"))?;
        self.check_frame_value(Some(&prototype), true)?;

        let program = self.load_verified_program(stored.layout.artifact, false)?;
        self.validate_async_generator_grant(stored.layout.home, &program)?;
        let offset = stored.layout.offset;
        let close_key = key(b"-close/", id.0, &[]);
        let (site, close) = self.asyncgen_frame_site(id, stored, &program)?;
        let delegate_point = key(b"-delegate/", id.0, &[]);
        let limit = 9 + 2 * MAX_VALUE_BYTES;
        let delegate_record = if self.profile.supports_bigint_primitive() {
            self.charge(1)?;
            self.read_bigint_record(&delegate_point, limit, |bytes| {
                crate::vm::bigint::bigint_iterator_width(bytes, 5)
            })?
        } else {
            self.asyncgen_read(delegate_point, limit)?
        };
        let delegate = match (delegated(stored.mode), delegate_record) {
            (true, Some(bytes)) => {
                let encoded = Heap::<G>::decode_open_iterator(bytes, offset, true)?;
                let iterator = self.heap.continuation_iterator_value(&encoded)?;
                let next = self.heap.continuation_next_value(&encoded)?;
                self.check_frame_value(Some(&iterator), true)?;
                self.check_frame_value(Some(&next), false)?;
                Some((
                    IteratorRecord {
                        iterator,
                        next,
                        done: false,
                    },
                    encoded.adapted,
                ))
            }
            (false, None) => None,
            _ => {
                return Err(invalid_code(
                    "async generator delegate mode disagrees with its record",
                ))
            }
        };
        let owner_key = key(b"-await-owner/", id.0, &[]);
        if header.state != State::Executing && self.asyncgen_read(owner_key.clone(), 17)?.is_some()
        {
            return Err(invalid_code(
                "request-wait frame owns an Await registration",
            ));
        }
        let suspension = SuspensionId::AsyncGenerator(id);
        let layout = stored
            .layout
            .layout(site.operand_count, site.saved_completion_count)?;
        let mut restore_layout = layout;
        if stored.mode == Mode::LoopClose {
            restore_layout.offset |= ASYNC_CLOSE_BIT;
        }
        let ((mut frame, ownership), ()) =
            self.restore_activation(suspension, restore_layout, &program, site.clone(), |_| {
                Ok(())
            })?;
        let mut active = Activation::new(stored.layout.callee, stored.layout.function);
        active.object = Some(generator);
        frame.generator_activation = Some(active);
        let mut changes = layout.consume_generator_slots(suspension, delegate.is_some());
        if close.is_some() {
            changes.push(Change::Delete(close_key));
        }
        if header.state == State::Executing {
            changes.push(Change::Delete(owner_key));
        }
        changes.extend(ownership);
        Ok(Restored {
            header: stored,
            program,
            site,
            frame,
            delegate,
            close,
            changes,
        })
    }

    pub(super) fn asyncgen_validate_await(
        &mut self,
        generator: ObjectId,
        header: Header,
    ) -> VmResult<()> {
        let stored = self.asyncgen_restore(generator, header, None)?;
        let id = header.activation;
        let owner = self.asyncgen_await_owner(id)?;
        let state = self.heap.promise_state(owner.awaited)?;
        let branch = ReactionBranch {
            compartment: stored.header.layout.home,
            action: ReactionAction::Resume(id),
        };
        self.asyncgen_discard_validation(stored)?;
        match (owner.owner, state) {
            (ResumeOwner::PendingReaction(index), PromiseState::Pending { count })
                if index < count =>
            {
                let reaction = self.heap.promise_reaction(owner.awaited, index)?;
                if reaction.on_fulfilled == branch && reaction.on_rejected == branch {
                    return Ok(());
                }
            }
            (ResumeOwner::RunnableJob(index), PromiseState::Settled(completion)) => {
                self.asyncgen_check_queue_index(index)?;
                let job = self.heap.peek_promise_job(index)?;
                if job.compartment == branch.compartment
                    && job.kind
                        == (JobKind::Reaction {
                            action: branch.action,
                            completion,
                        })
                {
                    return Ok(());
                }
            }
            _ => {}
        }
        Err(invalid_code(
            "async generator Await records disagree with scheduler",
        ))
    }

    pub(in crate::vm) fn move_async_generator_resume(
        &mut self,
        id: ContinuationId,
        source: PromiseId,
        reaction_index: u64,
        reaction: Reaction,
        queue_index: u64,
    ) -> VmResult<Option<Change>> {
        let Some(stored) = self.asyncgen_frame_header(id)? else {
            return Ok(None);
        };
        let header = self.asyncgen_header(stored.generator)?;
        header.validate_committed()?;
        if header.state != State::Executing || header.activation != id {
            return Err(invalid_code("invalid async generator reaction activation"));
        }
        let owner = self.asyncgen_await_owner(id)?;
        let branch = ReactionBranch {
            compartment: header.home,
            action: ReactionAction::Resume(id),
        };
        if owner.awaited != source
            || owner.owner != ResumeOwner::PendingReaction(reaction_index)
            || reaction.on_fulfilled != branch
            || reaction.on_rejected != branch
        {
            return Err(invalid_code("invalid async generator reaction owner"));
        }
        let restored = self.asyncgen_restore(stored.generator, header, Some(stored))?;
        self.asyncgen_discard_validation(restored)?;
        self.charge(1)?;
        Ok(Some(
            AwaitOwner {
                awaited: source,
                owner: ResumeOwner::RunnableJob(queue_index),
            }
            .change(id),
        ))
    }

    pub(in crate::vm) fn dispatch_async_generator_resume(
        &mut self,
        queue: JobQueue,
        index: u64,
        id: ContinuationId,
        job: Job,
        completion: Completion,
    ) -> VmResult<bool> {
        let Some(stored) = self.asyncgen_frame_header(id)? else {
            return Ok(false);
        };
        let generator = stored.generator;
        let mut header = self.asyncgen_header(generator)?;
        header.validate_committed()?;
        if header.state != State::Executing
            || header.activation != id
            || job.compartment != header.home
        {
            return Err(invalid_code("invalid async generator job activation"));
        }
        let owner = self.asyncgen_await_owner(id)?;
        if owner.owner != ResumeOwner::RunnableJob(index)
            || self.heap.promise_state(owner.awaited)? != PromiseState::Settled(completion)
        {
            return Err(invalid_code("invalid async generator Await job owner"));
        }
        let mut restored = self.asyncgen_restore(generator, header, Some(stored))?;
        let result = self.asyncgen_completion_value(completion)?;
        self.bind_async_generator_job_script(job.active_script)?;
        self.charge_async_generator_tombstones(id, &restored)?;
        header.activation = ContinuationId(0);
        restored.changes.push(header.change(generator));
        self.charge(1 + restored.changes.len() as u64)?;
        self.heap
            .pop_promise_job_with(queue, index, &restored.changes)?;
        let home = restored.header.layout.home;
        let global = restored.header.layout.global;
        let caller = std::mem::replace(
            &mut self.frame,
            Frame::new(home.0, global, Value::Undefined, None, Vec::new()),
        );
        let completion = self.asyncgen_run(generator, restored, result, Kind::Normal);
        self.frame = caller;
        completion?;
        Ok(true)
    }

    pub(super) fn asyncgen_check_queue_index(&mut self, index: u64) -> VmResult<()> {
        let queue = self.heap.promise_queue()?;
        if index.wrapping_sub(queue.head) >= queue.count {
            return Err(invalid_code(
                "async generator owner is outside the Promise FIFO",
            ));
        }
        Ok(())
    }

    pub(super) fn asyncgen_completion_value(
        &mut self,
        completion: Completion,
    ) -> VmResult<VmResult<Value>> {
        let (id, fulfilled) = match completion {
            Completion::Fulfill(id) => (id, true),
            Completion::Reject(id) => (id, false),
        };
        let value = self.read_promise_value(id)?;
        self.check_frame_value(Some(&value), true)?;
        Ok(if fulfilled {
            Ok(value)
        } else {
            Err(Stop::Throw(value))
        })
    }

    pub(super) fn asyncgen_run(
        &mut self,
        generator: ObjectId,
        restored: Restored,
        value: VmResult<Value>,
        kind: Kind,
    ) -> VmResult<()> {
        if self.call_depth == MAX_CALL_DEPTH {
            return Err(Stop::Resource("call-depth"));
        }
        let Restored {
            header,
            program,
            site,
            mut frame,
            delegate,
            close,
            ..
        } = restored;
        self.asyncgen_with_local(generator, |vm| {
            let active_head = vm.asyncgen_header(generator)?.head;
            frame.generator_activation.as_mut().unwrap().async_head = Some(active_head);
            let caller = std::mem::replace(&mut vm.frame, frame);
            vm.call_depth += 1;
            let completion = vm.asyncgen_continue(
                &program,
                header.layout.function as usize,
                site.op_index,
                header.mode,
                value,
                kind,
                delegate,
                close,
            );
            let active_head = vm
                .frame
                .generator_activation
                .and_then(|active| active.async_head)
                .ok_or_else(|| invalid_code("missing running async generator head"));
            vm.call_depth -= 1;
            vm.frame = caller;
            let active_head = active_head?;
            if matches!(completion, Err(Stop::Suspended)) {
                return Ok(());
            }
            if let Err(stop) = &completion {
                if !crate::vm::iterators::is_guest_throw(stop) {
                    return completion.map(drop);
                }
            }
            let mut active = vm.asyncgen_header(generator)?;
            if active.state != State::Executing
                || active.head != active_head
                || active.activation.0 != 0
            {
                return Err(invalid_code(
                    "async generator body completion has wrong owner",
                ));
            }
            active.state = State::DrainingQueue;
            vm.asyncgen_stage(&[active.change(generator)])?;
            let (_, pair) = vm.asyncgen_pop(generator, active)?;
            vm.asyncgen_resolve(pair, completion, true)?;
            vm.asyncgen_drain(generator)
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn asyncgen_continue(
        &mut self,
        program: &ScriptProgram,
        function: usize,
        origin: usize,
        mode: Mode,
        result: VmResult<Value>,
        kind: Kind,
        delegate: Option<Delegate>,
        close: Option<PendingCompletion>,
    ) -> VmResult<Value> {
        let mut pc = origin + 1;
        if mode == Mode::LoopStep {
            match self.resume_for_await_step(program, function, &mut pc, result) {
                Ok(()) => return self.execute_at(program, function, pc),
                Err(stop) => {
                    return match self.route_guest_throw(program, function, origin, &mut pc, stop)? {
                        Some(value) => Ok(value),
                        None => self.execute_at(program, function, pc),
                    };
                }
            }
        }
        if mode == Mode::LoopClose {
            let incoming = close.ok_or_else(|| invalid_code("missing async generator close"))?;
            let (kind, value) = self.select_for_await_close(incoming, result)?;
            return match self.route_to_pc(program, function, origin, &mut pc, kind, value)? {
                Some(value) => Ok(value),
                None => self.execute_at(program, function, pc),
            };
        }
        let action = self.asyncgen_mode(program, origin, mode, result, kind, delegate);
        match action {
            Ok(Instruction::Next) => self.execute_at(program, function, pc),
            Ok(Instruction::Return(value)) => {
                match self.route_to_pc(
                    program,
                    function,
                    origin,
                    &mut pc,
                    PendingKind::Return,
                    Some(value),
                )? {
                    Some(value) => Ok(value),
                    None => self.execute_at(program, function, pc),
                }
            }
            Err(stop) => match self.route_guest_throw(program, function, origin, &mut pc, stop)? {
                Some(value) => Ok(value),
                None => self.execute_at(program, function, pc),
            },
            _ => Err(invalid_code("unexpected async generator resume action")),
        }
    }

    fn asyncgen_mode(
        &mut self,
        program: &ScriptProgram,
        origin: usize,
        mode: Mode,
        result: VmResult<Value>,
        kind: Kind,
        delegate: Option<Delegate>,
    ) -> VmResult<Instruction> {
        let delegate = || delegate.ok_or_else(|| invalid_code("missing async generator delegate"));
        match mode {
            Mode::Entry => {}
            Mode::PlainValue => return self.asyncgen_yield(program, origin, result?, None),
            Mode::PlainRequest => match kind {
                Kind::Normal => self.push(result?)?,
                Kind::Throw => return Err(Stop::Throw(result?)),
                Kind::Return => {
                    self.asyncgen_await(program, origin, Mode::PlainReturn, &result?, None)?;
                }
            },
            Mode::PlainReturn | Mode::DelegatedAbsentReturn | Mode::BodyReturn => {
                return Ok(Instruction::Return(result?));
            }
            Mode::BodyAwait => self.push(result?)?,
            Mode::DelegatedRequest => match kind {
                Kind::Return => self.asyncgen_await(
                    program,
                    origin,
                    Mode::DelegatedUnwrap,
                    &result?,
                    Some(&delegate()?),
                )?,
                _ => self.asyncgen_delegate(program, origin, kind, result?, delegate()?)?,
            },
            Mode::DelegatedUnwrap => {
                let (kind, value) = match result {
                    Ok(value) => (Kind::Return, value),
                    Err(Stop::Throw(value)) => (Kind::Throw, value),
                    Err(stop) => return Err(stop),
                };
                self.asyncgen_delegate(program, origin, kind, value, delegate()?)?;
            }
            Mode::DelegatedNext | Mode::DelegatedThrow | Mode::DelegatedReturn => {
                let result = result?;
                require_object(&result)?;
                let done = truthy(&self.iterator_get(&result, &PropertyKey::from("done"))?);
                let value = self.iterator_get(&result, &PropertyKey::from("value"))?;
                if !done {
                    return self.asyncgen_yield(program, origin, value, Some(delegate()?));
                }
                if mode == Mode::DelegatedReturn {
                    return Ok(Instruction::Return(value));
                }
                self.push(value)?;
            }
            Mode::DelegatedMissingThrowClose => {
                require_object(&result?)?;
                return Err(Stop::TYPE_ERROR);
            }
            Mode::LoopStep | Mode::LoopClose => {
                return Err(invalid_code("unexpected async generator loop mode"))
            }
        }
        Ok(Instruction::Next)
    }

    fn asyncgen_yield(
        &mut self,
        program: &ScriptProgram,
        origin: usize,
        value: Value,
        delegate: Option<Delegate>,
    ) -> VmResult<Instruction> {
        let (generator, head, active) = self.active_asyncgen()?;
        let header = self.asyncgen_header(generator)?;
        if header.head != head || header.state != State::Executing || header.activation.0 != 0 {
            return Err(invalid_code("async generator yield has wrong owner"));
        }
        let (_, pair) = self.asyncgen_pop(generator, header)?;
        self.asyncgen_resolve(pair, Ok(value), false)?;
        let header = self.asyncgen_header(generator)?;
        let mode = if delegate.is_some() {
            Mode::DelegatedRequest
        } else {
            Mode::PlainRequest
        };
        if header.head == header.tail {
            let site = program
                .async_generator_site(active.function as usize, origin, mode)
                .ok_or_else(|| invalid_code("unverified async generator request wait"))?;
            self.asyncgen_install(header, site, mode, delegate.as_ref(), None, None)?;
            return Err(Stop::Suspended);
        }
        let (request, _) = self.asyncgen_request_at(generator, header.head)?;
        self.frame.generator_activation.as_mut().unwrap().async_head = Some(header.head);
        self.asyncgen_mode(
            program,
            origin,
            mode,
            Ok(request.value),
            request.kind,
            delegate,
        )
    }
}
