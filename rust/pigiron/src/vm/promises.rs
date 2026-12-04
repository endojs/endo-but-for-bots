//! Persistent Promise operations and the delivery-local dispatcher.

use pigiron_promise_codec::ResolverGateId;
use pigiron_promise_jobs::{
    CallableId, CapabilityId, CompartmentId, Completion, Job, JobKind, JobQueue, PromiseId,
    PromiseState, Reaction, ReactionAction, ReactionBranch, Registration, ScriptId, ValueId,
};

use crate::{
    compiler::ScriptProgram,
    heap::{
        async_from_sync::{Capture as SyncCapture, INTERNAL_CALLABLE_BIT},
        promise::{
            IntrinsicCapability, ReactionCapability, ResolverKind, ResolverSlots,
            ScriptAssociation, MAX_PROMISE_JOBS, MAX_PROMISE_REACTIONS,
        },
        Native, ObjectId, ObjectKind, OwnProperty, Value,
    },
    store::StoreGroup,
};

use super::{compartment_global, invalid_code, key_units, Frame, GuestError, Stop, Vm, VmResult};

#[derive(Clone, Copy)]
pub(super) enum ActiveScript {
    Unbound { code: [u8; 32], compartment: u64 },
    Bound(Option<ScriptId>),
}

pub(super) fn promise_object(promise: PromiseId) -> Value {
    Value::Object(ObjectId::from_bytes(promise.0.to_be_bytes()))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum JobRealmLookup {
    Capture,
    Validate,
}

impl<G: StoreGroup> Vm<'_, G> {
    pub(super) fn execute_promise_delivery(&mut self, program: &ScriptProgram) -> VmResult<Value> {
        if self.heap.promise_queue()?.count != 0 {
            return Err(invalid_code("nonempty Promise queue at delivery entry"));
        }
        let completion = self.execute(program, 0);
        self.drain_promise_delivery(completion)
    }

    pub(super) fn drain_promise_delivery(
        &mut self,
        completion: VmResult<Value>,
    ) -> VmResult<Value> {
        if matches!(completion, Err(Stop::Abrupt(GuestError::Unsupported))) {
            return completion;
        }
        if !matches!(completion, Ok(_) | Err(Stop::Abrupt(_) | Stop::Throw(_))) {
            return completion;
        }
        self.frame.operands.clear();
        self.frame.scopes.clear();
        self.frame.completion = None;
        self.frame.saved_completions.clear();
        loop {
            let mut queue = self.heap.promise_queue()?;
            if queue.count == 0 {
                return completion;
            }
            self.charge(1)?;
            let index = queue
                .pop_index()
                .ok_or_else(|| invalid_code("missing occupied Promise job index"))?;
            let job = self.heap.peek_promise_job(index)?;
            let result = if matches!(
                job.kind,
                JobKind::Reaction {
                    action: ReactionAction::Resume(_),
                    ..
                }
            ) {
                self.dispatch_resume(queue, index, job)
            } else if self.profile.supports_async_generators()
                && self.dispatch_async_generator_drain(queue, index, job)?
            {
                Ok(())
            } else {
                let capture =
                    if let Some((capture, changes)) = self.take_sync_handler(index, job)? {
                        self.heap.pop_promise_job_with(queue, index, &changes)?;
                        Some(capture)
                    } else {
                        self.heap.pop_promise_job_with(queue, index, &[])?;
                        None
                    };
                self.execute_promise_job(job, capture)
            };
            match result {
                Ok(()) => {}
                Err(Stop::Abrupt(GuestError::Unsupported)) => return Err(Stop::UNSUPPORTED),
                Err(Stop::Abrupt(_) | Stop::Throw(_)) => {
                    return Err(invalid_code("uncaught Promise dispatcher completion"));
                }
                Err(stop) => return Err(stop),
            }
        }
    }

    pub(super) fn is_callable(&mut self, value: &Value) -> VmResult<bool> {
        Ok(match value {
            Value::Object(id) if self.profile.has_proxy() => match self.heap.proxy_brand(*id)? {
                Some(ObjectKind::Proxy) => {
                    self.charge(1)?;
                    self.heap
                        .proxy_role(*id)?
                        .is_some_and(pigiron_proxy_slots::ProxyKind::is_callable)
                }
                Some(ObjectKind::ProxyRevoker) => true,
                _ => self.checked_kind(*id)? == ObjectKind::Function,
            },
            Value::Object(id) => self.checked_kind(*id)? == ObjectKind::Function,
            Value::Native(native) => {
                self.check_native(*native)?;
                native.is_callable(self.profile)
            }
            _ => false,
        })
    }

    fn callable_home(
        &mut self,
        value: &Value,
        fallback: CompartmentId,
        lookup: JobRealmLookup,
    ) -> VmResult<Option<CompartmentId>> {
        if let Value::Object(id) = value {
            if self.profile.has_proxy() {
                match self.heap.proxy_brand(*id)? {
                    // A queued job already owns the realm chosen at enqueue.
                    // Revocation can erase the target before the job calls it.
                    Some(ObjectKind::Proxy) if lookup == JobRealmLookup::Validate => {
                        return Ok(None);
                    }
                    Some(ObjectKind::Proxy) => {
                        return match self.with_proxy_target(*id, |vm, target| {
                            Ok(vm.callable_home(target, fallback, lookup))
                        }) {
                            Ok(result) => result,
                            Err(Stop::Abrupt(GuestError::TypeError)) => Ok(Some(fallback)),
                            Err(stop) => Err(stop),
                        };
                    }
                    Some(ObjectKind::ProxyRevoker) => return Ok(Some(fallback)),
                    _ => {}
                }
            }
        }
        let home = match value {
            Value::Object(id) if self.checked_kind(*id)? == ObjectKind::Function => {
                if self.profile.has_bound_functions() {
                    if let Some(constructible) = self.heap.bound_constructible(*id)? {
                        return self.with_bound_target(*id, constructible, |vm, target| {
                            vm.callable_home(target, fallback, lookup)
                        });
                    }
                }
                if self.profile.has_promise_combinators() && self.heap.is_combinator_element(*id)? {
                    return Ok(Some(self.heap.combinator_element(*id)?.home));
                }
                if self.profile.has_promise_methods() {
                    if let Some(slots) = self.heap.finally_slots(*id)? {
                        return Ok(Some(slots.home()));
                    }
                }
                if let Some(slots) = self.heap.resolver_slots(*id)? {
                    Ok(slots.home)
                } else if let Some(callback) = self.heap.promise_callback(*id)? {
                    Ok(callback.home())
                } else if self.profile.has_bindings()
                    && self.heap.is_compartment_constructor(*id)?
                {
                    Ok(fallback)
                } else {
                    self.closure_home(*id).map(CompartmentId)
                }
            }
            Value::Native(Native::ByteOut { identity, tag }) => {
                self.endowment_home(*identity, *tag)
            }
            Value::Native(native) if native.is_callable(self.profile) => Ok(fallback),
            _ => Err(invalid_code("value is not callable")),
        }?;
        Ok(Some(home))
    }

    fn capture_job_home(
        &mut self,
        callback: &Value,
        fallback: CompartmentId,
    ) -> VmResult<CompartmentId> {
        self.callable_home(callback, fallback, JobRealmLookup::Capture)?
            .ok_or_else(|| invalid_code("missing captured Promise job home"))
    }

    pub(super) fn endowment_home(
        &mut self,
        identity: ObjectId,
        tag: u32,
    ) -> VmResult<CompartmentId> {
        Ok(self.heap.promise_endowment_home(identity, tag)?)
    }

    pub(super) fn fresh_promise_identity(&mut self) -> VmResult<u64> {
        self.heap
            .allocate_promise_identity()?
            .ok_or(Stop::Resource("promise-identities"))
    }

    pub(super) fn read_promise_value(&mut self, id: ValueId) -> VmResult<Value> {
        if !self.profile.supports_bigint_primitive() {
            return Ok(self.heap.promise_value(id)?);
        }
        if id.0 == 0 {
            return Err(invalid_code("invalid promise value identity"));
        }
        let point = crate::heap::promise::value_key(id);
        let record = self
            .read_bigint_value_point(&point, crate::heap::promise::MAX_VALUE_BYTES, 0)?
            .ok_or_else(|| invalid_code("missing promise value"))?;
        Ok(self.heap.decode_promise_value(&record)?)
    }

    pub(super) fn preserve_promise_value(&mut self, value: &Value) -> VmResult<ValueId> {
        self.charge(1)?;
        if let Value::String(units) = value {
            self.charge_units(units.len())?;
        }
        let id = ValueId(self.fresh_promise_identity()?);
        if let Value::BigInt(payload) = value {
            let key = crate::heap::promise::value_key(id);
            self.charge((key.key.len() + 2 * (1 + payload.len())) as u64)?;
        }
        self.heap.write_promise_value(id, value)?;
        Ok(id)
    }

    fn new_resolvers(
        &mut self,
        promise: PromiseId,
        home: CompartmentId,
    ) -> VmResult<IntrinsicCapability> {
        self.charge(1)?;
        let gate = ResolverGateId(self.fresh_promise_identity()?);
        let pair = self.heap.allocate_resolver_pair(promise, gate, home)?;
        if self.profile.has_bindings() {
            self.heap
                .define_function_metadata(pair.resolve, Vec::new(), 1)?;
            self.heap
                .define_function_metadata(pair.reject, Vec::new(), 1)?;
        }
        Ok(pair)
    }

    pub(super) fn new_promise(&mut self, home: CompartmentId) -> VmResult<IntrinsicCapability> {
        self.new_promise_with_prototype(home, None)
    }

    fn new_promise_with_prototype(
        &mut self,
        home: CompartmentId,
        prototype: Option<&Value>,
    ) -> VmResult<IntrinsicCapability> {
        self.charge(1)?;
        let promise = self.heap.allocate_promise()?;
        self.install_native_prototype(
            ObjectId::from_bytes(promise.0.to_be_bytes()),
            prototype,
            "Promise.prototype",
        )?;
        self.new_resolvers(promise, home)
    }

    fn active_script_id(&mut self) -> VmResult<Option<ScriptId>> {
        match self.script_association {
            ActiveScript::Bound(id) => Ok(id),
            ActiveScript::Unbound { code, compartment } => {
                self.charge(1)?;
                let id = ScriptId(self.fresh_promise_identity()?);
                self.heap.write_promise_script(
                    id,
                    ScriptAssociation {
                        code,
                        compartment: CompartmentId(compartment),
                    },
                )?;
                self.script_association = ActiveScript::Bound(Some(id));
                Ok(Some(id))
            }
        }
    }

    pub(super) fn prepare_enqueue(&mut self) -> VmResult<(JobQueue, Option<ScriptId>)> {
        let script = self.active_script_id()?;
        self.charge(1)?;
        let queue = self.heap.promise_queue()?;
        if queue.count == MAX_PROMISE_JOBS {
            return Err(Stop::Resource("promise-jobs"));
        }
        Ok((queue, script))
    }

    pub(super) fn enqueue(
        &mut self,
        mut queue: JobQueue,
        job: Job,
        consumed: Option<(PromiseId, u64)>,
    ) -> VmResult<()> {
        let write = queue
            .enqueue(job)
            .map_err(|_| Stop::Resource("promise-jobs"))?;
        Ok(self.heap.stage_promise_enqueue(queue, write, consumed)?)
    }

    pub(super) fn guest_throw(&mut self, stop: Stop) -> VmResult<Value> {
        match stop {
            Stop::Throw(value) => Ok(value),
            Stop::Abrupt(
                error @ (GuestError::TypeError
                | GuestError::ReferenceError
                | GuestError::RangeError
                | GuestError::SyntaxError),
            ) => self.guest_error_object(error),
            other => Err(other),
        }
    }

    fn invoke_executor(
        &mut self,
        executor: &Value,
        receiver: &Value,
        pair: IntrinsicCapability,
    ) -> VmResult<()> {
        let args = [Value::Object(pair.resolve), Value::Object(pair.reject)];
        if let Err(stop) = self.call(receiver, executor, &args) {
            let reason = self.guest_throw(stop)?;
            self.call(&Value::Undefined, &args[1], &[reason])?;
        }
        Ok(())
    }

    pub(super) fn construct_promise(
        &mut self,
        new_target: Option<&Value>,
        executor: &Value,
    ) -> VmResult<Value> {
        if !self.is_callable(executor)? {
            return Err(Stop::TYPE_ERROR);
        }
        let prototype = new_target
            .map(|target| self.native_allocation_prototype(target, "Promise.prototype"))
            .transpose()?;
        let pair = self.new_promise_with_prototype(
            CompartmentId(self.frame.compartment),
            prototype.as_ref(),
        )?;
        self.invoke_executor(executor, &Value::Undefined, pair)?;
        Ok(promise_object(pair.promise))
    }

    pub(super) fn dispatch_resolver(
        &mut self,
        slots: ResolverSlots,
        value: &Value,
    ) -> VmResult<Value> {
        self.with_call_depth(|vm| {
            vm.charge(1)?;
            vm.call_resolver_in_home(slots, value)
        })
    }

    fn call_resolver_in_home(&mut self, slots: ResolverSlots, value: &Value) -> VmResult<Value> {
        if slots.home.0 == self.frame.compartment {
            return self.call_resolver(slots, value);
        }
        let global = self.promise_job_global(slots.home)?;
        let frame = Frame::new(slots.home.0, global, Value::Undefined, None, Vec::new());
        let caller = std::mem::replace(&mut self.frame, frame);
        let result = self.call_resolver(slots, value);
        self.frame = caller;
        result
    }

    fn call_resolver(&mut self, slots: ResolverSlots, value: &Value) -> VmResult<Value> {
        self.charge(1)?;
        if !self.heap.claim_resolver_gate(slots.gate)? {
            return Ok(Value::Undefined);
        }
        if slots.kind == ResolverKind::Reject {
            self.settle_promise(slots.promise, value, false)?;
        } else if *value == promise_object(slots.promise) {
            let reason = self.guest_error_object(GuestError::TypeError)?;
            self.settle_promise(slots.promise, &reason, false)?;
        } else if matches!(value, Value::Object(_) | Value::Native(_)) {
            let then = self.promise_get(value, "then");
            match then {
                Err(stop) => {
                    let reason = self.guest_throw(stop)?;
                    self.settle_promise(slots.promise, &reason, false)?;
                }
                Ok(method) if self.is_callable(&method)? => {
                    let (queue, active_script) = self.prepare_enqueue()?;
                    let compartment = self.capture_job_home(&method, slots.home)?;
                    let receiver = self.preserve_promise_value(value)?;
                    let method = CallableId(self.preserve_promise_value(&method)?.0);
                    self.enqueue(
                        queue,
                        Job {
                            compartment,
                            active_script,
                            kind: JobKind::Thenable {
                                promise: slots.promise,
                                receiver,
                                method,
                            },
                        },
                        None,
                    )?;
                }
                Ok(_) => self.settle_promise(slots.promise, value, true)?,
            }
        } else {
            self.settle_promise(slots.promise, value, true)?;
        }
        Ok(Value::Undefined)
    }

    fn settle_promise(&mut self, promise: PromiseId, value: &Value, fulfill: bool) -> VmResult<()> {
        self.charge(1)?;
        let mut state = self.heap.promise_state(promise)?;
        let PromiseState::Pending { .. } = state else {
            return Ok(());
        };
        let value_id = self.preserve_promise_value(value)?;
        let completion = if fulfill {
            Completion::Fulfill(value_id)
        } else {
            Completion::Reject(value_id)
        };
        let mut fanout = state
            .settle(completion, None)
            .ok_or_else(|| invalid_code("pending Promise failed to settle"))?;
        self.heap.write_promise_state(promise, state)?;
        while let Some(index) = fanout.next_index() {
            self.charge(1)?;
            let reaction = self.heap.promise_reaction(promise, index)?;
            let (queue, active_script) = self.prepare_enqueue()?;
            let mut job = fanout
                .schedule_next(reaction)
                .ok_or_else(|| invalid_code("missing Promise fanout index"))?;
            job.active_script = active_script;
            if self.profile.has_proxy() {
                if let JobKind::Reaction {
                    action:
                        ReactionAction::Then {
                            handler: Some(handler),
                            ..
                        },
                    ..
                } = job.kind
                {
                    if handler.0 & INTERNAL_CALLABLE_BIT == 0 {
                        let handler = self.heap.promise_callable(handler)?;
                        job.compartment =
                            self.capture_job_home(&handler, CompartmentId(self.frame.compartment))?;
                    }
                }
            }
            let is_resume = |branch: ReactionBranch| match branch.action {
                ReactionAction::Resume(id) => Some(id),
                ReactionAction::Then { .. } => None,
            };
            if let Some(id) = is_resume(reaction.on_fulfilled).or(is_resume(reaction.on_rejected)) {
                if !self.profile.has_async() {
                    return Err(invalid_code(
                        "Promise continuation requires the async profile",
                    ));
                }
                self.charge(1)?;
                let mut queue = queue;
                let write = queue
                    .enqueue(job)
                    .map_err(|_| Stop::Resource("promise-jobs"))?;
                let async_generator = if self.profile.supports_async_generators() {
                    self.move_async_generator_resume(id, promise, index, reaction, write.index)?
                } else {
                    None
                };
                let owner = match async_generator {
                    Some(owner) => owner,
                    None => self.heap.transfer_continuation_owner(
                        id,
                        promise,
                        index,
                        reaction,
                        write.index,
                    )?,
                };
                self.heap.stage_promise_enqueue_with(
                    queue,
                    write,
                    Some((promise, index)),
                    &[owner],
                )?;
            } else if self.profile.supports_async_iteration() {
                let mut queue = queue;
                let write = queue
                    .enqueue(job)
                    .map_err(|_| Stop::Resource("promise-jobs"))?;
                let async_generator = if self.profile.supports_async_generators() {
                    self.move_async_generator_handlers(promise, index, reaction, job, write.index)?
                } else {
                    None
                };
                let changes = match async_generator {
                    Some(changes) => changes,
                    None => self.move_sync_handlers(promise, index, reaction, job, write.index)?,
                };
                self.heap.stage_promise_enqueue_with(
                    queue,
                    write,
                    Some((promise, index)),
                    &changes,
                )?;
            } else {
                self.enqueue(queue, job, Some((promise, index)))?;
            }
        }
        Ok(())
    }

    fn reaction_branch(
        &mut self,
        handler: &Value,
        result: CapabilityId,
        home: CompartmentId,
        pending: bool,
    ) -> VmResult<ReactionBranch> {
        let (handler, compartment) = if self.is_callable(handler)? {
            // Proxy revocation can change GetFunctionRealm before settlement.
            let compartment = if pending && self.profile.has_proxy() {
                home
            } else {
                self.capture_job_home(handler, home)?
            };
            let handler = self.preserve_promise_value(handler)?;
            if self.profile.supports_async_iteration() && handler.0 & INTERNAL_CALLABLE_BIT != 0 {
                return Err(Stop::Resource("promise-callable-identities"));
            }
            (Some(CallableId(handler.0)), compartment)
        } else {
            (None, home)
        };
        Ok(ReactionBranch {
            compartment,
            action: ReactionAction::Then { handler, result },
        })
    }

    pub(super) fn promise_then(&mut self, receiver: &Value, args: &[Value]) -> VmResult<Value> {
        let Value::Object(object) = receiver else {
            return Err(Stop::TYPE_ERROR);
        };
        if self.heap.kind(*object)? != ObjectKind::Promise {
            return Err(Stop::TYPE_ERROR);
        }
        let promise = PromiseId(u64::from_be_bytes(object.to_bytes()));
        let species = self.promise_species_constructor(receiver)?;
        let home = CompartmentId(self.frame.compartment);
        let (capability, result) = if species == Value::Native(Native::Promise) {
            let pair = self.new_promise(home)?;
            self.charge(1)?;
            let capability = CapabilityId(self.fresh_promise_identity()?);
            self.heap.write_promise_capability(capability, pair)?;
            (capability, promise_object(pair.promise))
        } else if self.profile.has_promise_methods() {
            let constructed = self.static_promise_capability(&species)?;
            self.charge(1)?;
            let capability = CapabilityId(self.fresh_promise_identity()?);
            let result = self.preserve_promise_value(&constructed.result)?;
            let resolve = self.preserve_promise_value(&constructed.resolve)?;
            let reject = self.preserve_promise_value(&constructed.reject)?;
            self.heap
                .write_generic_promise_capability(capability, result, resolve, reject)?;
            (capability, constructed.result)
        } else {
            self.run_non_intrinsic_species(&species)?;
            return Err(Stop::TYPE_ERROR);
        };

        self.charge(1)?;
        let mut state = self.heap.promise_state(promise)?;
        match state {
            PromiseState::Pending { count } => {
                if count == MAX_PROMISE_REACTIONS {
                    return Err(Stop::Resource("promise-reactions"));
                }
                let reaction = Reaction {
                    on_fulfilled: self.reaction_branch(
                        super::native::argument(args, 0),
                        capability,
                        home,
                        true,
                    )?,
                    on_rejected: self.reaction_branch(
                        super::native::argument(args, 1),
                        capability,
                        home,
                        true,
                    )?,
                };
                let Registration::Retain { index, reaction } = state
                    .register(reaction, None)
                    .map_err(|_| Stop::Resource("promise-reactions"))?
                else {
                    return Err(invalid_code("pending Promise registered a job"));
                };
                self.heap
                    .retain_promise_reaction(promise, state, index, reaction)?;
            }
            PromiseState::Settled(completion) => {
                let (queue, active_script) = self.prepare_enqueue()?;
                let index = usize::from(matches!(completion, Completion::Reject(_)));
                let branch = self.reaction_branch(
                    super::native::argument(args, index),
                    capability,
                    home,
                    false,
                )?;
                let Registration::Enqueue(job) = state
                    .register(
                        Reaction {
                            on_fulfilled: branch,
                            on_rejected: branch,
                        },
                        active_script,
                    )
                    .map_err(|_| Stop::Resource("promise-reactions"))?
                else {
                    return Err(invalid_code("settled Promise retained a reaction"));
                };
                self.enqueue(queue, job, None)?;
            }
        }
        Ok(result)
    }

    pub(super) fn promise_species_constructor(&mut self, receiver: &Value) -> VmResult<Value> {
        let default = Value::Native(Native::Promise);
        let constructor = self.promise_get(receiver, "constructor")?;
        match constructor {
            Value::Undefined => return Ok(default),
            Value::Object(_) | Value::Native(_) => {}
            _ => return Err(Stop::TYPE_ERROR),
        }
        self.charge(1)?;
        let species = if self.profile.has_bindings() {
            self.get_binding_property(&constructor, &self.well_known_key("species")?, true)?
        } else {
            match constructor {
                Value::Native(Native::Promise) => {
                    self.call(&constructor, &Value::Native(Native::PromiseSpecies), &[])?
                }
                Value::Object(id) => match self.heap.species_property(id)? {
                    Some(OwnProperty::Data(value) | OwnProperty::DataDescriptor { value, .. }) => {
                        value
                    }
                    Some(OwnProperty::FunctionMetadata(_)) => {
                        return Err(invalid_code("invalid species property descriptor"));
                    }
                    Some(OwnProperty::Accessor {
                        get: Some(getter), ..
                    }) => self.invoke_getter(&constructor, &getter)?,
                    Some(OwnProperty::Accessor { get: None, .. }) => Value::Undefined,
                    None => {
                        let kind = self.checked_kind(id)?;
                        self.charge_prototype_edges(super::native::default_prototype_edges(kind))?;
                        Value::Undefined
                    }
                },
                Value::Native(native) => {
                    self.charge_prototype_edges(super::native::native_prototype_edges(native))?;
                    Value::Undefined
                }
                _ => return Err(invalid_code("invalid object constructor")),
            }
        };
        match species {
            Value::Undefined | Value::Null => Ok(default),
            species @ Value::Native(
                Native::Promise | Native::Map | Native::Uint8Array | Native::ErrorConstructor(_),
            ) => Ok(species),
            species if self.profile.has_promise_methods() && self.is_constructor(&species)? => {
                Ok(species)
            }
            _ => Err(Stop::TYPE_ERROR),
        }
    }

    fn execute_promise_job(&mut self, job: Job, capture: Option<SyncCapture>) -> VmResult<()> {
        let realm = self.promise_job_global(job.compartment)?;
        let script = self.bind_job_script(job.active_script)?;
        self.frame = Frame::new(
            job.compartment.0,
            realm,
            Value::Undefined,
            script,
            Vec::new(),
        );
        match job.kind {
            JobKind::Thenable {
                promise,
                receiver,
                method,
            } => {
                let receiver = self.read_promise_value(receiver)?;
                if !matches!(receiver, Value::Native(_) | Value::Object(_)) {
                    return Err(invalid_code("thenable receiver is not an object"));
                }
                let method = self.heap.promise_callable(method)?;
                if self
                    .callable_home(&method, job.compartment, JobRealmLookup::Validate)?
                    .is_some_and(|home| home != job.compartment)
                {
                    return Err(invalid_code("thenable method home mismatch"));
                }
                self.heap.promise_state(promise)?;
                let pair = self.new_resolvers(promise, job.compartment)?;
                self.invoke_executor(&method, &receiver, pair)
            }
            JobKind::Reaction {
                action: ReactionAction::Then { handler, result },
                completion,
            } => {
                let capability = self.heap.reaction_promise_capability(result)?;
                let (value, fulfilled) = match completion {
                    Completion::Fulfill(id) => (self.read_promise_value(id)?, true),
                    Completion::Reject(id) => (self.read_promise_value(id)?, false),
                };
                let (resolve, reject, generic) = match capability {
                    ReactionCapability::Intrinsic(pair) => {
                        if handler.is_none() {
                            let slots =
                                self.heap.resolver_slots(pair.resolve)?.ok_or_else(|| {
                                    invalid_code("missing propagated Promise resolver")
                                })?;
                            if slots.home != job.compartment {
                                return Err(invalid_code("Promise propagation home mismatch"));
                            }
                        }
                        (
                            Value::Object(pair.resolve),
                            Value::Object(pair.reject),
                            false,
                        )
                    }
                    ReactionCapability::Generic { resolve, reject } => (resolve, reject, true),
                };
                let (resolver, value) = if let Some(capture) = capture {
                    match self.run_sync_handler(capture, value) {
                        Ok(value) => (resolve, value),
                        Err(stop) => (reject, self.guest_throw(stop)?),
                    }
                } else if let Some(handler) = handler {
                    let handler = self.heap.promise_callable(handler)?;
                    if self
                        .callable_home(&handler, job.compartment, JobRealmLookup::Validate)?
                        .is_some_and(|home| home != job.compartment)
                    {
                        return Err(invalid_code("Promise handler home mismatch"));
                    }
                    match self.call(&Value::Undefined, &handler, &[value]) {
                        Ok(value) => (resolve, value),
                        Err(stop) => (reject, self.guest_throw(stop)?),
                    }
                } else {
                    (if fulfilled { resolve } else { reject }, value)
                };
                match self.call(&Value::Undefined, &resolver, &[value]) {
                    Ok(_) => Ok(()),
                    Err(
                        Stop::Throw(_)
                        | Stop::Abrupt(
                            GuestError::TypeError
                            | GuestError::ReferenceError
                            | GuestError::RangeError
                            | GuestError::SyntaxError,
                        ),
                    ) if generic => Ok(()),
                    Err(stop) => Err(stop),
                }
            }
            JobKind::Reaction {
                action: ReactionAction::Resume(_),
                ..
            } => Err(invalid_code(
                "Promise continuation requires a later profile",
            )),
        }
    }

    pub(super) fn bind_job_script(&mut self, id: Option<ScriptId>) -> VmResult<Option<[u8; 32]>> {
        self.bind_job_script_inner(id, false)
    }

    pub(super) fn bind_async_generator_job_script(&mut self, id: Option<ScriptId>) -> VmResult<()> {
        self.bind_job_script_inner(id, true).map(drop)
    }

    fn bind_job_script_inner(
        &mut self,
        id: Option<ScriptId>,
        validate_grant: bool,
    ) -> VmResult<Option<[u8; 32]>> {
        let script = if let Some(id) = id {
            let script = self.heap.promise_script(id)?;
            self.promise_job_global(script.compartment)?;
            let program = self.load_closure_program(script.code)?;
            if validate_grant {
                self.validate_async_generator_grant(script.compartment, &program)?;
            }
            Some(script.code)
        } else {
            None
        };
        self.script_association = ActiveScript::Bound(id);
        Ok(script)
    }

    pub(super) fn promise_job_global(&mut self, compartment: CompartmentId) -> VmResult<ObjectId> {
        let global = compartment_global(self.heap.group(), compartment.0)?
            .ok_or_else(|| invalid_code("missing Promise job compartment"))?;
        if self.checked_kind(global)? != ObjectKind::Ordinary {
            return Err(invalid_code("invalid Promise job compartment global"));
        }
        Ok(global)
    }

    pub(super) fn promise_get(&mut self, receiver: &Value, name: &str) -> VmResult<Value> {
        self.charge(1)?;
        self.get_property_with_edges(receiver, &key_units(name), true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        compiler::ScriptProfile,
        heap::Heap,
        program_wire::{compile_artifact_for_profile, install_for_profile},
        store::{MemoryStore, Store},
        vm::{create_promise_methods_compartment, run_delivery, DeliveryProgress, FuelAccounting},
    };

    #[test]
    fn generic_then_capability_charges_nine_credits_before_registration() {
        const PROFILE: ScriptProfile = ScriptProfile::PromiseMethods;
        const BUDGET: u64 = 10_000;
        let source = "
            function resolve() {}
            function reject() {}
            function C(executor) { executor(resolve, reject); }
            var p = new Promise(function () {});
            var settings = {};
            settings[Symbol.species] = C;
            Object.defineProperty(p, 'constructor', { value: settings });
        ";
        let store = MemoryStore::new();
        let mut group = store.begin(None).unwrap();
        create_promise_methods_compartment(&mut group, 1, &[]).unwrap();
        let artifact = compile_artifact_for_profile(source, PROFILE).unwrap();
        install_for_profile(&mut group, 1, &artifact, PROFILE).unwrap();
        assert!(matches!(
            run_delivery(&mut group, 1, source, BUDGET).unwrap(),
            DeliveryProgress::Quiescent { .. }
        ));
        let global = compartment_global(&mut group, 1).unwrap().unwrap();
        group.begin_delivery().unwrap();
        let mut vm = Vm {
            heap: Heap::new(&mut group),
            frame: Frame::new(1, global, Value::Object(global), None, Vec::new()),
            call_depth: 0,
            private_live_owners: Default::default(),
            active_array_iterators: Vec::new(),
            executing_generators: Vec::new(),
            aggregate_error_list: Default::default(),
            reflect_list: Default::default(),
            descriptor_keys: Default::default(),
            json_usage: Default::default(),
            code_cache: Default::default(),
            meter_artifact_loads: false,
            fuel: FuelAccounting {
                schedule: PROFILE.schedule(),
                initial: BUDGET,
                consumed: 0,
                remaining: BUDGET,
            },
            profile: PROFILE,
            script_association: ActiveScript::Bound(None),
            output_records: 0,
            output_bytes: 0,
        };
        let promise = vm.heap.get_property(global, &key_units("p")).unwrap();
        let constructor = vm.heap.get_property(global, &key_units("C")).unwrap();
        // Function.prototype supplies the same ordinary executor call entry
        // and has no additional work in its body.
        let noop = vm.realm_intrinsic("Function.prototype");
        vm.construct(&constructor, &[noop]).unwrap();
        let construction_work = vm.fuel.consumed;
        vm.promise_then(&promise, &[]).unwrap();
        let then_work = vm.fuel.consumed - construction_work;
        // The two own-data lookups and registration debit are outside the
        // capability construction and persistence sequence.
        assert_eq!(then_work - construction_work - 3, 9);
    }
}
