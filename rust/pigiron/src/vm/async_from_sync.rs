//! The private sync iterator adaptor and its internal Promise reactions.

use pigiron_promise_jobs::{
    CapabilityId, CompartmentId, Completion, Job, JobKind, PromiseId, PromiseState, Reaction,
    ReactionAction, ReactionBranch, Registration,
};

use crate::{
    heap::{
        async_from_sync::{delete_handler, handler_id, Capture, Handler, Owner},
        promise::{IntrinsicCapability, MAX_PROMISE_REACTIONS},
        ObjectId, Value,
    },
    store::{Change, StoreGroup},
};

use super::{
    invalid_code,
    iterators::{require_object, IteratorRecord},
    promises::promise_object,
    realm::PropertyKey,
    values::truthy,
    Stop, Vm, VmResult,
};

enum Method {
    Next,
    Return,
    Throw,
}

impl<G: StoreGroup> Vm<'_, G> {
    pub(super) fn async_from_sync_next(
        &mut self,
        record: &IteratorRecord,
        arg: Option<&Value>,
    ) -> VmResult<Value> {
        self.async_from_sync_call(record, arg, Method::Next)
    }

    pub(super) fn async_from_sync_return(
        &mut self,
        record: &IteratorRecord,
        arg: Option<&Value>,
    ) -> VmResult<Value> {
        self.async_from_sync_call(record, arg, Method::Return)
    }

    pub(super) fn async_from_sync_throw(
        &mut self,
        record: &IteratorRecord,
        arg: &Value,
    ) -> VmResult<Value> {
        self.async_from_sync_call(record, Some(arg), Method::Throw)
    }

    fn async_from_sync_call(
        &mut self,
        record: &IteratorRecord,
        arg: Option<&Value>,
        method: Method,
    ) -> VmResult<Value> {
        self.charge(1)?;
        let home = CompartmentId(self.frame.compartment);
        let pair = self.new_promise(home)?;
        if let Err(stop) = self.async_from_sync_continue(record, arg, method, home, pair) {
            let reason = self.guest_throw(stop)?;
            self.call(&Value::Undefined, &Value::Object(pair.reject), &[reason])?;
        }
        Ok(promise_object(pair.promise))
    }

    fn async_from_sync_continue(
        &mut self,
        record: &IteratorRecord,
        arg: Option<&Value>,
        method: Method,
        home: CompartmentId,
        pair: IntrinsicCapability,
    ) -> VmResult<()> {
        let receiver = &record.iterator;
        let args = arg.map_or(&[][..], std::slice::from_ref);
        let returned = match method {
            Method::Next => self.call(receiver, &record.next, args)?,
            Method::Return => {
                let Some(callback) =
                    self.iterator_get_method(receiver, &PropertyKey::from("return"))?
                else {
                    let result =
                        self.iterator_result(arg.cloned().unwrap_or(Value::Undefined), true)?;
                    self.call(&Value::Undefined, &Value::Object(pair.resolve), &[result])?;
                    return Ok(());
                };
                self.call(receiver, &callback, args)?
            }
            Method::Throw => {
                let Some(callback) =
                    self.iterator_get_method(receiver, &PropertyKey::from("throw"))?
                else {
                    self.close_adaptor_iterator(receiver.clone(), Ok(()))?;
                    return Err(Stop::TYPE_ERROR);
                };
                self.call(receiver, &callback, args)?
            }
        };
        require_object(&returned)?;
        let done = truthy(&self.iterator_get(&returned, &PropertyKey::from("done"))?);
        let value = self.iterator_get(&returned, &PropertyKey::from("value"))?;
        let close = !done && !matches!(method, Method::Return);
        let source = match self.await_promise(&value, home) {
            Ok(source) => source,
            Err(stop) if close => {
                return self.close_adaptor_iterator(receiver.clone(), Err(stop));
            }
            Err(stop) => return Err(stop),
        };
        self.register_sync_adaptor(source, home, pair, done, close.then_some(receiver))
    }

    fn close_adaptor_iterator<T>(
        &mut self,
        iterator: Value,
        completion: VmResult<T>,
    ) -> VmResult<T> {
        self.iterator_close(
            &mut IteratorRecord {
                iterator,
                next: Value::Undefined,
                done: false,
            },
            completion,
        )
    }

    fn sync_adaptor_branch(
        &mut self,
        home: CompartmentId,
        result: CapabilityId,
        owner: Owner,
        capture: Option<Capture>,
    ) -> VmResult<ReactionBranch> {
        let handler = if let Some(capture) = capture {
            self.charge(1)?; // Private object allocation.
            self.charge(1)?; // Capture point materialization.
            Some(
                self.heap
                    .allocate_sync_handler(Handler {
                        home,
                        result,
                        owner,
                        capture,
                    })?
                    .ok_or(Stop::Resource("async-from-sync-handler-identities"))?,
            )
        } else {
            None
        };
        Ok(ReactionBranch {
            compartment: home,
            action: ReactionAction::Then { handler, result },
        })
    }

    fn register_sync_adaptor(
        &mut self,
        source: PromiseId,
        home: CompartmentId,
        pair: IntrinsicCapability,
        done: bool,
        close: Option<&Value>,
    ) -> VmResult<()> {
        self.charge(1)?; // Result capability.
        let result = CapabilityId(self.fresh_promise_identity()?);
        self.heap.write_promise_capability(result, pair)?;

        self.charge(1)?; // PerformPromiseThen.
        let mut state = self.heap.promise_state(source)?;
        let on_rejected = || close.cloned().map(|iterator| Capture::Close { iterator });
        match state {
            PromiseState::Pending { count } => {
                if count == MAX_PROMISE_REACTIONS {
                    return Err(Stop::Resource("promise-reactions"));
                }
                let owner = Owner::Reaction(source, count);
                let reaction = Reaction {
                    on_fulfilled: self.sync_adaptor_branch(
                        home,
                        result,
                        owner,
                        Some(Capture::Result { done }),
                    )?,
                    on_rejected: self.sync_adaptor_branch(home, result, owner, on_rejected())?,
                };
                let Registration::Retain { index, reaction } = state
                    .register(reaction, None)
                    .map_err(|_| Stop::Resource("promise-reactions"))?
                else {
                    return Err(invalid_code(
                        "pending async-from-sync wrapper scheduled a job",
                    ));
                };
                self.heap
                    .retain_promise_reaction(source, state, index, reaction)?;
            }
            PromiseState::Settled(completion) => {
                let (queue, script) = self.prepare_enqueue()?;
                let owner = Owner::Job(queue.head.wrapping_add(queue.count));
                let selected = match completion {
                    Completion::Fulfill(_) => Some(Capture::Result { done }),
                    Completion::Reject(_) => on_rejected(),
                };
                let branch = self.sync_adaptor_branch(home, result, owner, selected)?;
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
                        "settled async-from-sync wrapper retained a reaction",
                    ));
                };
                self.enqueue(queue, job, None)?;
            }
        }
        Ok(())
    }

    fn read_sync_handler(
        &mut self,
        branch: ReactionBranch,
        owner: Owner,
        fulfilled: bool,
    ) -> VmResult<Option<(ObjectId, Handler)>> {
        let ReactionAction::Then {
            handler: Some(callable),
            result,
        } = branch.action
        else {
            return Ok(None);
        };
        let Some(id) = handler_id(self.profile, callable) else {
            return Ok(None);
        };
        self.charge(1)?;
        let handler = self.heap.sync_handler(id)?;
        handler.check_use(branch.compartment, result, owner, fulfilled)?;
        self.promise_job_global(handler.home)?;
        self.heap
            .open_promise_capability(handler.result, handler.home)?;
        Ok(Some((id, handler)))
    }

    pub(super) fn move_sync_handlers(
        &mut self,
        promise: PromiseId,
        reaction_index: u64,
        reaction: Reaction,
        job: Job,
        job_index: u64,
    ) -> VmResult<Vec<Change>> {
        let owner = Owner::Reaction(promise, reaction_index);
        let fulfilled = self.read_sync_handler(reaction.on_fulfilled, owner, true)?;
        let rejected = self.read_sync_handler(reaction.on_rejected, owner, false)?;
        let Some((fulfilled_id, fulfilled_handler)) = fulfilled else {
            if rejected.is_some() {
                return Err(invalid_code("missing async-from-sync fulfillment handler"));
            }
            return Ok(Vec::new());
        };
        fulfilled_handler.check_rejection_branch(reaction.on_rejected, rejected.is_some())?;
        let JobKind::Reaction { completion, .. } = job.kind else {
            return Err(invalid_code(
                "async-from-sync reaction scheduled a non-reaction job",
            ));
        };
        let mut changes = Vec::new();
        self.charge(1)?;
        if matches!(completion, Completion::Fulfill(_)) {
            changes.push(fulfilled_handler.move_to_job(fulfilled_id, job_index));
            if let Some((id, _)) = rejected {
                self.charge(1)?;
                changes.extend(delete_handler(id));
            }
        } else {
            changes.extend(delete_handler(fulfilled_id));
            if let Some((id, handler)) = rejected {
                self.charge(1)?;
                changes.push(handler.move_to_job(id, job_index));
            }
        }
        Ok(changes)
    }

    pub(super) fn take_sync_handler(
        &mut self,
        index: u64,
        job: Job,
    ) -> VmResult<Option<(Capture, [Change; 2])>> {
        let JobKind::Reaction { action, completion } = job.kind else {
            return Ok(None);
        };
        let branch = ReactionBranch {
            compartment: job.compartment,
            action,
        };
        let fulfilled = matches!(completion, Completion::Fulfill(_));
        let Some((id, handler)) = self.read_sync_handler(branch, Owner::Job(index), fulfilled)?
        else {
            return Ok(None);
        };
        self.charge(1)?;
        Ok(Some((handler.capture, delete_handler(id))))
    }

    pub(super) fn run_sync_handler(&mut self, capture: Capture, value: Value) -> VmResult<Value> {
        self.with_call_depth(|vm| {
            vm.charge(1)?;
            match capture {
                Capture::Result { done } => vm.iterator_result(value, done),
                Capture::Close { iterator } => {
                    vm.close_adaptor_iterator(iterator, Err(Stop::Throw(value)))
                }
            }
        })
    }
}
