//! AwaitReturn registration, retained reactions and FIFO drain callbacks.

use super::*;

impl<G: StoreGroup> Vm<'_, G> {
    pub(super) fn asyncgen_drain(&mut self, generator: ObjectId) -> VmResult<()> {
        loop {
            let mut header = self.asyncgen_header(generator)?;
            if header.state != State::DrainingQueue || header.activation.0 != 0 || header.drain != 0
            {
                return Err(invalid_code("async generator drain has wrong local owner"));
            }
            if header.head == header.tail {
                header.state = State::Completed;
                return self.asyncgen_stage(&[header.change(generator)]);
            }
            let (request, _) = self.asyncgen_request_at(generator, header.head)?;
            if request.kind == Kind::Return {
                let home = CompartmentId(self.frame.compartment);
                match self.await_promise(&request.value, home) {
                    Ok(source) => {
                        return self.asyncgen_register_drain(generator, header, source, home)
                    }
                    Err(stop) => {
                        let reason = self.guest_throw(stop)?;
                        let latest = self.asyncgen_header(generator)?;
                        let (_, pair) = self.asyncgen_pop(generator, latest)?;
                        self.asyncgen_resolve(pair, Err(Stop::Throw(reason)), true)?;
                    }
                }
            } else {
                let (request, pair) = self.asyncgen_pop(generator, header)?;
                let result = if request.kind == Kind::Throw {
                    Err(Stop::Throw(request.value))
                } else {
                    Ok(Value::Undefined)
                };
                self.asyncgen_resolve(pair, result, true)?;
            }
        }
    }

    fn asyncgen_create_handler(
        &mut self,
        drain: Drain,
        token: u64,
        fulfilled: bool,
    ) -> VmResult<u64> {
        self.charge(2)?;
        self.heap
            .allocate_async_generator_handler(Handler {
                fulfilled,
                token,
                head: drain.head,
                home: drain.home,
                owner: drain.owner,
            })?
            .ok_or(Stop::Resource("async-generator-handler-identities"))
    }

    fn asyncgen_register_drain(
        &mut self,
        generator: ObjectId,
        observed: Header,
        source: PromiseId,
        home: CompartmentId,
    ) -> VmResult<()> {
        // PromiseResolve can invoke an inherited constructor or then getter.
        let mut header = self.asyncgen_header(generator)?;
        if header.state != State::DrainingQueue
            || header.head != observed.head
            || header.drain != 0
            || header.activation.0 != 0
        {
            return Err(invalid_code(
                "async generator AwaitReturn has wrong local owner",
            ));
        }
        self.charge(1)?; // Drain registration.
        let token = self.fresh_promise_identity()?;
        header.drain = token;
        self.charge(1)?; // PerformPromiseThen.
        let mut state = self.heap.promise_state(source)?;
        let mut drain = Drain {
            generator,
            head: header.head,
            home,
            owner: Owner::Job(0),
            fulfilled: 0,
            rejected: 0,
        };
        match state {
            PromiseState::Pending { count } => {
                if count == MAX_PROMISE_REACTIONS {
                    return Err(Stop::Resource("promise-reactions"));
                }
                drain.owner = Owner::Reaction(source, count);
                drain.fulfilled = self.asyncgen_create_handler(drain, token, true)?;
                drain.rejected = self.asyncgen_create_handler(drain, token, false)?;
                let reaction = Reaction {
                    on_fulfilled: asyncgen_branch(home, drain.fulfilled),
                    on_rejected: asyncgen_branch(home, drain.rejected),
                };
                let Registration::Retain { index, reaction } = state
                    .register(reaction, None)
                    .map_err(|_| Stop::Resource("promise-reactions"))?
                else {
                    return Err(invalid_code(
                        "pending async generator drain scheduled a job",
                    ));
                };
                self.charge(2)?;
                self.heap.retain_promise_reaction_with(
                    source,
                    state,
                    index,
                    reaction,
                    &[header.change(generator), drain.change(token)],
                )?;
            }
            PromiseState::Settled(completion) => {
                let (mut queue, script) = self.prepare_enqueue()?;
                drain.owner = Owner::Job(queue.head.wrapping_add(queue.count));
                let fulfilled = matches!(completion, Completion::Fulfill(_));
                let id = self.asyncgen_create_handler(drain, token, fulfilled)?;
                if fulfilled {
                    drain.fulfilled = id;
                } else {
                    drain.rejected = id;
                }
                let branch = asyncgen_branch(home, id);
                let Registration::Enqueue(job) = state
                    .register(
                        Reaction {
                            on_fulfilled: branch,
                            on_rejected: branch,
                        },
                        script,
                    )
                    .map_err(|_| Stop::Resource("promise-reactions"))?
                else {
                    return Err(invalid_code(
                        "settled async generator drain retained a reaction",
                    ));
                };
                let write = queue
                    .enqueue(job)
                    .map_err(|_| Stop::Resource("promise-jobs"))?;
                self.charge(2)?;
                self.heap.stage_promise_enqueue_with(
                    queue,
                    write,
                    None,
                    &[header.change(generator), drain.change(token)],
                )?;
            }
        }
        Ok(())
    }

    fn asyncgen_read_handler(
        &mut self,
        branch: ReactionBranch,
        owner: Owner,
        fulfilled: bool,
    ) -> VmResult<Option<(u64, Handler)>> {
        let ReactionAction::Then {
            handler: Some(callable),
            result,
        } = branch.action
        else {
            return Ok(None);
        };
        let Some(object) = handler_id(self.profile, callable) else {
            return Ok(None);
        };
        self.charge(1)?;
        if self.heap.private_handler_tag(object)? != Some(HANDLER_TAG) {
            return Ok(None);
        }
        let id = object_word(object);
        let handler = Handler::decode(&self.asyncgen_required(key(b"-handler/", id, &[]), 42)?)?;
        if id == 0
            || result != CapabilityId(0)
            || handler.fulfilled != fulfilled
            || handler.owner != owner
            || handler.home != branch.compartment
        {
            return Err(invalid_code(
                "async generator callback has wrong Scheduler authority",
            ));
        }
        self.promise_job_global(handler.home)?;
        Ok(Some((id, handler)))
    }

    fn asyncgen_read_drain(&mut self, token: u64) -> VmResult<Drain> {
        Ok(Drain::decode(
            &self.asyncgen_required(key(b"-drain/", token, &[]), 57)?,
        )?)
    }

    fn asyncgen_check_drain(
        &mut self,
        generator: ObjectId,
        header: Header,
        drain: Drain,
    ) -> VmResult<()> {
        header.validate_committed()?;
        if drain.generator != generator
            || header.state != State::DrainingQueue
            || drain.head != header.head
            || !self.heap.is_async_generator(generator)?
        {
            return Err(invalid_code("async generator drain has wrong header owner"));
        }
        let (request, _) = self.asyncgen_request_at(generator, header.head)?;
        if request.kind != Kind::Return {
            return Err(invalid_code("async generator drain head is not Return"));
        }
        Ok(())
    }

    fn asyncgen_check_callback(
        &mut self,
        branch: ReactionBranch,
        fulfilled: bool,
        drain: Drain,
        token: u64,
    ) -> VmResult<(u64, Handler)> {
        let (id, handler) = self
            .asyncgen_read_handler(branch, drain.owner, fulfilled)?
            .ok_or_else(|| invalid_code("async generator drain has no callback"))?;
        if id
            != if fulfilled {
                drain.fulfilled
            } else {
                drain.rejected
            }
            || handler.token != token
            || handler.head != drain.head
            || handler.home != drain.home
        {
            return Err(invalid_code(
                "async generator drain callback backlink mismatch",
            ));
        }
        Ok((id, handler))
    }

    pub(super) fn asyncgen_validate_drain(
        &mut self,
        generator: ObjectId,
        header: Header,
    ) -> VmResult<()> {
        let drain = self.asyncgen_read_drain(header.drain)?;
        self.asyncgen_check_drain(generator, header, drain)?;
        match drain.owner {
            Owner::Reaction(source, index) => {
                if !matches!(self.heap.promise_state(source)?, PromiseState::Pending { count } if index < count)
                {
                    return Err(invalid_code("async generator drain Promise is not pending"));
                }
                let reaction = self.heap.promise_reaction(source, index)?;
                self.asyncgen_check_callback(reaction.on_fulfilled, true, drain, header.drain)?;
                self.asyncgen_check_callback(reaction.on_rejected, false, drain, header.drain)?;
            }
            Owner::Job(index) => {
                self.asyncgen_check_queue_index(index)?;
                let job = self.heap.peek_promise_job(index)?;
                let JobKind::Reaction { action, completion } = job.kind else {
                    return Err(invalid_code("wrong async generator drain job kind"));
                };
                self.asyncgen_check_callback(
                    ReactionBranch {
                        compartment: job.compartment,
                        action,
                    },
                    matches!(completion, Completion::Fulfill(_)),
                    drain,
                    header.drain,
                )?;
            }
        }
        Ok(())
    }

    pub(in crate::vm) fn move_async_generator_handlers(
        &mut self,
        source: PromiseId,
        reaction_index: u64,
        reaction: Reaction,
        job: Job,
        job_index: u64,
    ) -> VmResult<Option<Vec<Change>>> {
        let owner = Owner::Reaction(source, reaction_index);
        let left = self.asyncgen_read_handler(reaction.on_fulfilled, owner, true)?;
        let right = self.asyncgen_read_handler(reaction.on_rejected, owner, false)?;
        let (left, right) = match (left, right) {
            (None, None) => return Ok(None),
            (Some(left), Some(right)) => (left, right),
            _ => return Err(invalid_code("incomplete async generator drain reaction")),
        };
        let token = left.1.token;
        let mut drain = self.asyncgen_read_drain(token)?;
        let header = self.asyncgen_header(drain.generator)?;
        self.asyncgen_check_drain(drain.generator, header, drain)?;
        if header.drain != token
            || owner != drain.owner
            || right.1.token != token
            || drain.fulfilled != left.0
            || drain.rejected != right.0
            || drain.head != left.1.head
            || drain.head != right.1.head
            || drain.home != left.1.home
            || drain.home != right.1.home
        {
            return Err(invalid_code(
                "async generator drain reaction backlink mismatch",
            ));
        }
        let JobKind::Reaction { completion, action } = job.kind else {
            return Err(invalid_code(
                "async generator drain scheduled a different job kind",
            ));
        };
        let (selected, discarded) = if matches!(completion, Completion::Fulfill(_)) {
            drain.rejected = 0;
            (left, right)
        } else {
            drain.fulfilled = 0;
            (right, left)
        };
        if (ReactionBranch {
            compartment: job.compartment,
            action,
        }) != asyncgen_branch(drain.home, selected.0)
        {
            return Err(invalid_code(
                "async generator drain job selected wrong callback",
            ));
        }
        let (selected_id, mut handler) = selected;
        drain.owner = Owner::Job(job_index);
        handler.owner = drain.owner;
        self.charge(4)?;
        let mut changes = vec![drain.change(token), handler.change(selected_id)];
        changes.extend(asyncgen_delete_handler(discarded.0));
        Ok(Some(changes))
    }

    pub(in crate::vm) fn dispatch_async_generator_drain(
        &mut self,
        queue: JobQueue,
        index: u64,
        job: Job,
    ) -> VmResult<bool> {
        let JobKind::Reaction { completion, action } = job.kind else {
            return Ok(false);
        };
        let branch = ReactionBranch {
            compartment: job.compartment,
            action,
        };
        let fulfilled = matches!(completion, Completion::Fulfill(_));
        let Some((id, handler)) =
            self.asyncgen_read_handler(branch, Owner::Job(index), fulfilled)?
        else {
            return Ok(false);
        };
        let drain = self.asyncgen_read_drain(handler.token)?;
        let generator = drain.generator;
        let mut header = self.asyncgen_header(generator)?;
        self.asyncgen_check_drain(generator, header, drain)?;
        if header.drain != handler.token
            || drain.owner != handler.owner
            || drain.home != handler.home
            || drain.head != handler.head
            || id
                != if fulfilled {
                    drain.fulfilled
                } else {
                    drain.rejected
                }
        {
            return Err(invalid_code("async generator drain job backlink mismatch"));
        }
        let result = self.asyncgen_completion_value(completion)?;
        self.bind_async_generator_job_script(job.active_script)?;
        let global = self.promise_job_global(handler.home)?;
        header.drain = 0;
        let mut changes = vec![
            header.change(generator),
            Change::Delete(key(b"-drain/", handler.token, &[])),
        ];
        changes.extend(asyncgen_delete_handler(id));
        self.charge(1 + changes.len() as u64)?;
        self.heap.pop_promise_job_with(queue, index, &changes)?;
        let frame = Frame::new(handler.home.0, global, Value::Undefined, None, Vec::new());
        let caller = std::mem::replace(&mut self.frame, frame);
        let result = self.asyncgen_with_local(generator, |vm| {
            let (_, pair) = vm.asyncgen_pop(generator, header)?;
            vm.asyncgen_resolve(pair, result, true)?;
            vm.asyncgen_drain(generator)
        });
        self.frame = caller;
        result?;
        Ok(true)
    }
}

fn asyncgen_branch(home: CompartmentId, id: u64) -> ReactionBranch {
    ReactionBranch {
        compartment: home,
        action: ReactionAction::Then {
            handler: Some(handler_callable(id)),
            result: CapabilityId(0),
        },
    }
}

fn asyncgen_delete_handler(id: u64) -> [Change; 2] {
    [
        Change::Delete(object_key(ObjectId::from_bytes(id.to_be_bytes()), 1)),
        Change::Delete(key(b"-handler/", id, &[])),
    ]
}
