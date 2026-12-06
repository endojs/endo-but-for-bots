//! Owned execution points reached through newly enrolled WeakMap and WeakSet endpoints.

use pigiron_promise_codec as codec;
use pigiron_promise_jobs::{
    CapabilityId, ContinuationId, PromiseId, ReactionAction, ReactionBranch, ValueId,
};

use super::{
    corrupt, decode_value_for_profile, DirtyPoint, Object, ObjectId, PointKey, Proof, Reference,
    StoreError, Value,
};
use crate::{
    compiler::ScriptProfile,
    heap::{
        self, async_from_sync, async_generators, bound_function, continuation, derived,
        promise::{self, CapabilityFields, MAX_VALUE_BYTES},
    },
    vm::closures::{closure_key, Closure, CLOSURE_PREFIX, MAX_CLOSURE_BYTES},
};

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Companion {
    Closure,
    Binding(Result<Reference, StoreError>),
}

pub(super) fn summarize(
    profile: ScriptProfile,
    key: &PointKey,
    record: Option<&[u8]>,
) -> Option<DirtyPoint> {
    if let Some(address) = key.key.strip_prefix(CLOSURE_PREFIX) {
        let owner = ObjectId::read(address).ok()?;
        // A tombstone still identifies the required slot of a reached callable.
        return Some(DirtyPoint::CallableCompanion(owner, Companion::Closure));
    }
    if let Some(owner) = super::function_slots::owner(key) {
        return Some(DirtyPoint::CallableCompanion(owner, Companion::Closure));
    }
    let address = key.key.strip_prefix(b"script-scope/")?;
    let (identity, name) = address.split_at_checked(8)?;
    let owner = ObjectId::read(identity).ok()?;
    let record = record?;
    let binding = match record {
        [0 | 1] => Ok(None),
        [2 | 3, value @ ..] if !value.is_empty() && value.len() <= MAX_VALUE_BYTES => {
            Reference::decode(profile, value)
        }
        _ => Err(corrupt("invalid weak reference scope binding")),
    };
    let reference = match binding {
        Ok(None) => return None,
        Ok(Some(edge)) if core::str::from_utf8(name).is_ok() => Ok(edge),
        Ok(Some(_)) => Err(corrupt("invalid weak reference scope binding name")),
        Err(error) => Err(error),
    };
    Some(DirtyPoint::CallableCompanion(
        owner,
        Companion::Binding(reference),
    ))
}

impl<'a, R, L> Proof<'a, R, L>
where
    R: FnMut(&PointKey, usize) -> Result<Option<Vec<u8>>, StoreError>,
    L: FnMut(&PointKey) -> Result<Option<usize>, StoreError>,
{
    pub(super) fn callable_companions(
        &mut self,
        id: ObjectId,
        object: Object,
    ) -> Result<(), StoreError> {
        match object {
            Object::Function if self.dirty_closures.contains(&id) => {
                self.closure_companion(id, object)
            }
            Object::ConstructibleClosure | Object::MethodFunction => {
                self.closure_companion(id, object)
            }
            Object::BoundFunction { .. } => self.bound_companion(id),
            _ => Ok(()),
        }
    }

    fn finalization_finally_callback(&mut self, id: ObjectId) -> Result<(), StoreError> {
        use heap::promise_finally::{finally_key, FinallyCapture, FinallySlots, MAX_RECORD_BYTES};
        let record = self.require(&finally_key(id), MAX_RECORD_BYTES)?;
        let slots = FinallySlots::decode(&record)?;
        self.compartment(slots.home.0)?;
        match slots.capture {
            FinallyCapture::Wrapper {
                callback,
                constructor,
                ..
            } => {
                for reference in [callback, constructor] {
                    let callable = self.promise_value(reference)?;
                    self.enroll_callable(callable)?;
                }
            }
            FinallyCapture::Continuation { original, .. } => {
                let capture = self.promise_value(original)?;
                self.pending.extend(Reference::from_value(capture));
            }
        }
        Ok(())
    }

    fn finalization_combinator_callback(&mut self, id: ObjectId) -> Result<(), StoreError> {
        use heap::promise_combinators::{
            aggregate_key, element_key, slot_key, Aggregate, Element, Slot,
        };
        let element = Element::decode(&self.require(&element_key(id), Element::WIDTH)?)?;
        self.check_promise_identity(element.aggregate)?;
        let aggregate =
            Aggregate::decode(&self.require(&aggregate_key(element.aggregate), Aggregate::WIDTH)?)?;
        let slot =
            Slot::decode(&self.require(&slot_key(element.aggregate, element.index), Slot::WIDTH)?)?;
        if aggregate.home != element.home
            || element.index >= aggregate.admitted
            || slot.owner(aggregate.kind, element.role) != Some(id)
        {
            return Err(corrupt("invalid finalization Promise combinator callback"));
        }
        self.compartment(element.home.0)?;
        for reference in [aggregate.resolve, aggregate.reject] {
            let value = self.promise_value(reference)?;
            self.enroll_callable(value)?;
        }
        for reference in [Some(aggregate.result), slot.filled].into_iter().flatten() {
            let value = self.promise_value(reference)?;
            self.pending.extend(Reference::from_value(value));
        }
        Ok(())
    }

    pub(super) fn finalization_callback_companions(
        &mut self,
        id: ObjectId,
        object: Object,
    ) -> Result<(), StoreError> {
        match object {
            Object::Function => self.finalization_plain_callable(id),
            Object::ConstructibleClosure | Object::MethodFunction => {
                self.closure_companion(id, object)
            }
            Object::BoundFunction { .. } => self.bound_companion(id),
            Object::PromiseFinallyFunction => self.finalization_finally_callback(id),
            Object::PromiseCombinatorElement => self.finalization_combinator_callback(id),
            Object::Proxy(_) | Object::ProxyRevoker => {
                if !self.dirty_objects.contains(&id) {
                    let header = self.require(
                        &heap::object_key(id, 1),
                        pigiron_proxy_record::MAX_RECORD_BYTES,
                    )?;
                    self.proxy_edges(&header)?;
                }
                Ok(())
            }
            _ => Err(corrupt("invalid finalization callback brand")),
        }
    }

    fn finalization_plain_callable(&mut self, id: ObjectId) -> Result<(), StoreError> {
        let marker = (self.read)(&heap::object_key(id, heap::compartment::CONSTRUCTOR), 1)?;
        if heap::compartment::check_constructor_marker(marker.as_deref(), || Ok(true))? {
            return Ok(());
        }
        if (self.length)(&promise::resolver_key(id))?.is_some() {
            let slots = self.promise_resolver(id)?;
            let promise = ObjectId::from_bytes(slots.promise.0.to_be_bytes());
            if !matches!(self.header(promise)?, Object::Promise) {
                return Err(corrupt("invalid finalization callback resolver Promise"));
            }
            self.pending.push(Reference::Object(promise));
            return Ok(());
        }
        let executor = (self.read)(&heap::promise_aggregate::executor_key(id), 24)?;
        let element = (self.read)(&heap::promise_aggregate::element_key(id), 20)?;
        match heap::promise_aggregate::decode_callback(executor.as_deref(), element.as_deref())? {
            None => self.closure_companion(id, Object::Function),
            Some(callback) => {
                use heap::promise_aggregate::PromiseCallback;
                self.compartment(callback.home().0)?;
                match callback {
                    PromiseCallback::Executor {
                        resolve, reject, ..
                    } => {
                        for reference in [resolve, reject].into_iter().flatten() {
                            let callable = self.promise_value(reference)?;
                            self.enroll_callable(callable)?;
                        }
                    }
                    PromiseCallback::Element {
                        aggregate,
                        index,
                        home,
                    } => {
                        self.check_promise_identity(aggregate)?;
                        let record =
                            self.require(&heap::promise_aggregate::aggregate_key(aggregate), 25)?;
                        let aggregate_record = heap::promise_aggregate::decode_aggregate(&record)?;
                        if aggregate_record.home != home || index >= aggregate_record.count {
                            return Err(corrupt("invalid finalization callback Promise aggregate"));
                        }
                        let slot =
                            self.require(&heap::promise_aggregate::slot_key(aggregate, index), 16)?;
                        let (callback, value) = heap::promise_aggregate::decode_slot(&slot)?;
                        if callback != id {
                            return Err(corrupt(
                                "invalid finalization callback Promise aggregate slot",
                            ));
                        }
                        let resolve = self.promise_value(aggregate_record.resolve)?;
                        self.enroll_callable(resolve)?;
                        if let Some(value) = value {
                            let value = self.promise_value(value)?;
                            self.pending.extend(Reference::from_value(value));
                        }
                    }
                }
                Ok(())
            }
        }
    }

    pub(super) fn closure_companion(
        &mut self,
        id: ObjectId,
        object: Object,
    ) -> Result<(), StoreError> {
        if !matches!(
            object,
            Object::Function | Object::ConstructibleClosure | Object::MethodFunction
        ) {
            return Err(corrupt("invalid weak reference closure owner"));
        }
        let record = self.require(&closure_key(id), MAX_CLOSURE_BYTES)?;
        let closure = Closure::decode(&record)?;
        let global = self.compartment(closure.compartment)?;
        if global != closure.global {
            return Err(corrupt("mismatched weak reference closure global"));
        }
        self.check_grant(closure.compartment, global, closure.code)?;
        self.function_slots(id, object, &closure)?;
        self.pending
            .extend(closure.scopes.into_iter().map(Reference::Scope));
        Ok(())
    }

    pub(super) fn closure_scope(&mut self, id: ObjectId) -> Result<(), StoreError> {
        if !self.dirty_objects.contains(&id)
            && !self.profile.includes(ScriptProfile::FinalizationRegistry68)
        {
            return self.object_exists(id);
        }
        match self.header(id)? {
            Object::Ordinary => Ok(()),
            Object::DerivedScope => {
                let record = self.require(
                    &derived::derived_binding_key(id),
                    derived::MAX_DERIVED_BINDING_BYTES,
                )?;
                let binding = derived::DerivedBinding::decode(&record, self.profile)?;
                self.pending.push(Reference::Object(binding.constructor));
                self.pending.extend(Reference::from_value(binding.target));
                self.pending
                    .extend(binding.receiver.and_then(Reference::from_value));
                Ok(())
            }
            _ => Err(corrupt("invalid weak reference closure scope")),
        }
    }

    pub(super) fn compartment(&mut self, id: u64) -> Result<ObjectId, StoreError> {
        let record = self.require(&heap::compartment_key(id), 8)?;
        let global = ObjectId::read(&record)?;
        if self.dirty_objects.contains(&global) && !matches!(self.header(global)?, Object::Ordinary)
        {
            return Err(corrupt("invalid weak reference compartment global"));
        }
        self.pending.push(Reference::Object(global));
        Ok(global)
    }

    fn bound_companion(&mut self, id: ObjectId) -> Result<(), StoreError> {
        use bound_function::{point, BoundArguments, TARGET};

        let header = BoundArguments::decode(&self.require(&bound_function::header_key(id), 8)?)?;
        let target = self.require(&point(id, TARGET, None), MAX_VALUE_BYTES)?;
        let target = bound_function::decode_capture(&target, self.profile)?;
        if matches!(target, Value::Object(target) if target >= id) {
            return Err(corrupt("invalid weak reference bound target order"));
        }
        self.enroll_callable(target)?;

        let receiver = self.require(
            &bound_function::bound_capture_key(id, None),
            MAX_VALUE_BYTES,
        )?;
        self.pending
            .extend(Reference::from_value(bound_function::decode_capture(
                &receiver,
                self.profile,
            )?));
        let mut remaining = header.bytes as usize;
        for index in 0..header.count {
            let key = bound_function::bound_capture_key(id, Some(index));
            let record = self.require(&key, remaining.min(MAX_VALUE_BYTES))?;
            remaining -= record.len();
            self.pending
                .extend(Reference::from_value(bound_function::decode_capture(
                    &record,
                    self.profile,
                )?));
        }
        if remaining != 0 {
            return Err(corrupt("weak reference bound argument byte mismatch"));
        }
        Ok(())
    }

    fn enroll_callable(&mut self, value: Value) -> Result<(), StoreError> {
        let valid = match value {
            Value::Object(id) => {
                (!self.dirty_objects.contains(&id)
                    && !self.profile.includes(ScriptProfile::FinalizationRegistry68))
                    || self.header(id)?.is_callable()
            }
            Value::Native(native) => native.is_callable(self.profile),
            _ => false,
        };
        if !valid {
            return Err(corrupt("invalid weak reference callable"));
        }
        self.pending.extend(Reference::from_value(value));
        Ok(())
    }

    pub(super) fn check_promise_identity(&mut self, id: u64) -> Result<(), StoreError> {
        let frontier = match self.promise_frontier {
            Some(frontier) => frontier,
            None => {
                let frontier = self.frontier(&promise::allocation_key())?;
                self.promise_frontier = Some(frontier);
                frontier
            }
        };
        if id == 0 || id > frontier {
            return Err(corrupt(
                "weak reference exceeds Promise allocation frontier",
            ));
        }
        Ok(())
    }

    pub(super) fn promise_value(&mut self, id: ValueId) -> Result<Value, StoreError> {
        self.check_promise_identity(id.0)?;
        let record = self.require(&promise::value_key(id), MAX_VALUE_BYTES)?;
        decode_value_for_profile(&record, self.profile)
    }

    pub(super) fn promise_reaction(&mut self, id: PromiseId, index: u64) -> Result<(), StoreError> {
        let key = promise::execution(codec::reaction_key(id, index));
        let record = self.require(&key, promise::MAX_REACTION_BYTES)?;
        let reaction = codec::decode_reaction(&record)
            .map_err(|_| corrupt("invalid weak reference Promise reaction"))?;
        if let ReactionAction::Resume(frame) = reaction.on_fulfilled.action {
            if reaction.on_fulfilled != reaction.on_rejected {
                return Err(corrupt("mismatched weak reference continuation branches"));
            }
            return self.resume_companion(frame, id, index, reaction.on_fulfilled);
        }

        for (fulfilled, branch) in [(true, reaction.on_fulfilled), (false, reaction.on_rejected)] {
            self.compartment(branch.compartment.0)?;
            let ReactionAction::Then { handler, result } = branch.action else {
                return Err(corrupt("mismatched weak reference continuation branches"));
            };
            if let Some(handler) = handler {
                if let Some(object) = async_from_sync::handler_id(self.profile, handler) {
                    self.internal_handler(object, id, index, branch, fulfilled, result)?;
                    continue;
                }
                let value = self.promise_value(ValueId(handler.0))?;
                self.enroll_callable(value)?;
            }
            self.promise_capability(result)?;
        }
        Ok(())
    }

    fn internal_handler(
        &mut self,
        object: ObjectId,
        source: PromiseId,
        index: u64,
        branch: ReactionBranch,
        fulfilled: bool,
        result: CapabilityId,
    ) -> Result<(), StoreError> {
        use async_from_sync::Owner;

        self.check_object_id(object)?;
        let raw = self.require(&heap::object_key(object, 1), 1)?;
        let owner = Owner::Reaction(source, index);
        match raw.as_slice() {
            [async_from_sync::OBJECT_TAG] => {
                let raw = self.require(
                    &async_from_sync::handler_key(object),
                    async_from_sync::HEADER + heap::value::MAX_REFERENCE_BYTES,
                )?;
                let handler = async_from_sync::Handler::decode(&raw, self.profile)?;
                handler.check_use(branch.compartment, result, owner, fulfilled)?;
                if let async_from_sync::Capture::Close { iterator } = handler.capture {
                    self.pending.extend(Reference::from_value(iterator));
                }
                self.promise_capability(result)
            }
            [async_generators::HANDLER_TAG] => {
                use async_generators::{key, object_word, Drain, Handler};
                let raw = self.require(&key(b"-handler/", object_word(object), &[]), 42)?;
                let handler = Handler::decode(&raw)?;
                self.check_promise_identity(handler.token)?;
                let raw = self.require(&key(b"-drain/", handler.token, &[]), 57)?;
                let drain = Drain::decode(&raw)?;
                let callback = if fulfilled {
                    drain.fulfilled
                } else {
                    drain.rejected
                };
                if result != CapabilityId(0)
                    || handler.fulfilled != fulfilled
                    || handler.owner != owner
                    || drain.owner != owner
                    || handler.home != branch.compartment
                    || drain.home != handler.home
                    || drain.head != handler.head
                    || callback != object_word(object)
                {
                    return Err(corrupt("invalid weak reference async generator handler"));
                }
                self.pending.push(Reference::Object(drain.generator));
                Ok(())
            }
            _ => Err(corrupt("invalid weak reference internal Promise handler")),
        }
    }

    fn resume_companion(
        &mut self,
        frame: ContinuationId,
        source: PromiseId,
        index: u64,
        branch: ReactionBranch,
    ) -> Result<(), StoreError> {
        use async_generators::{key, object_word, AwaitOwner, FrameHeader, Header, State};
        use continuation::ResumeOwner;

        self.check_promise_identity(frame.0)?;
        let global = self.compartment(branch.compartment.0)?;
        let generator_frame = key(b"-frame/", frame.0, &[]);
        if let Some(record) = (self.read)(&generator_frame, 121)? {
            let stored = FrameHeader::decode(&record)?;
            let key_header = key(b"/", object_word(stored.generator), &[]);
            let header = Header::decode(&self.require(&key_header, 41)?)?;
            header.validate_committed()?;
            let owner_key = key(b"-await-owner/", frame.0, &[]);
            let owner = AwaitOwner::decode(&self.require(&owner_key, 17)?)?;
            if header.home != branch.compartment
                || header.state != State::Executing
                || header.activation != frame
                || stored.head != header.head
                || stored.layout.global != global
                || owner.awaited != source
                || owner.owner != ResumeOwner::PendingReaction(index)
            {
                return Err(corrupt(
                    "invalid weak reference async generator continuation",
                ));
            }
            self.pending.push(Reference::Object(stored.generator));
            self.pending.push(Reference::Object(stored.layout.callee));
            return Ok(());
        }

        if self.require(&continuation::root_key(frame), 1)? != [1] {
            return Err(corrupt("invalid weak reference continuation marker"));
        }
        let width = continuation::async_header_size(self.profile)
            + 4 * usize::from(self.profile.supports_base_classes());
        let record = self.require(&continuation::frame_key(frame), width)?;
        let header = continuation::decode_async_header(&record, self.profile)?;
        if header.home != branch.compartment
            || header.global != global
            || header.awaited != source
            || header.owner != ResumeOwner::PendingReaction(index)
        {
            return Err(corrupt("invalid weak reference continuation owner"));
        }
        self.pending.push(Reference::Object(header.callee));
        self.promise_capability(header.result)?;
        self.async_frame_slots(frame, header)
    }

    pub(super) fn promise_capability(&mut self, id: CapabilityId) -> Result<(), StoreError> {
        self.check_promise_identity(id.0)?;
        let record = self.require(&promise::capability_key(id), 25)?;
        match CapabilityFields::decode(&record, self.profile.has_promise_methods())? {
            CapabilityFields::Intrinsic(capability) => {
                let promise = ObjectId::from_bytes(capability.promise.0.to_be_bytes());
                if self.dirty_objects.contains(&promise)
                    && !matches!(self.header(promise)?, Object::Promise)
                {
                    return Err(corrupt("invalid weak reference capability Promise"));
                }
                self.pending.push(Reference::Object(promise));
                let resolve = self.promise_resolver(capability.resolve)?;
                let reject = self.promise_resolver(capability.reject)?;
                if !capability.matches(resolve, reject) {
                    return Err(corrupt("mismatched weak reference Promise resolvers"));
                }
            }
            CapabilityFields::Generic {
                result,
                resolve,
                reject,
            } => {
                let result = self.promise_value(result)?;
                if !matches!(result, Value::Object(_) | Value::Native(_)) {
                    return Err(corrupt(
                        "invalid weak reference generic Promise capability result",
                    ));
                }
                self.pending.extend(Reference::from_value(result));
                for id in [resolve, reject] {
                    let value = self.promise_value(ValueId(id.0))?;
                    self.enroll_callable(value)?;
                }
            }
        }
        Ok(())
    }
    pub(super) fn promise_resolver(
        &mut self,
        id: ObjectId,
    ) -> Result<promise::ResolverSlots, StoreError> {
        if self.dirty_objects.contains(&id) && !matches!(self.header(id)?, Object::Function) {
            return Err(corrupt("invalid weak reference resolver brand"));
        }
        let record = self.require(&promise::resolver_key(id), 25)?;
        let slots = promise::ResolverSlots::decode(&record)?;
        self.check_promise_identity(slots.gate.0)?;
        let gate = self.require(&promise::execution(codec::resolver_gate_key(slots.gate)), 1)?;
        codec::decode_resolver_gate(&gate)
            .map_err(|_| corrupt("invalid weak reference resolver gate"))?;
        self.compartment(slots.home.0)?;
        self.pending.push(Reference::Object(id));
        Ok(slots)
    }
}
