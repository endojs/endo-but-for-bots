//! Activations, queued requests, and scheduler owners of reached async generators.

use std::collections::BTreeSet;

use pigiron_promise_codec as codec;
use pigiron_promise_jobs::{
    CapabilityId, Completion, Job, JobKind, PromiseId, PromiseState, Reaction, ReactionAction,
    ReactionBranch, ResolverGate,
};

use super::{corrupt, object_key, Object, ObjectId, PointKey, Proof, Reference, StoreError};
use crate::{
    compiler::AsyncGeneratorMode as Mode,
    heap::{
        async_from_sync::Owner,
        async_generators::{
            delegated, handler_callable, key, object_word, AwaitOwner, Drain, FrameHeader, Handler,
            Header, Kind, Request, State, HANDLER_TAG,
        },
        continuation::{
            self, AsyncResumeMode, ResumeOwner, SuspensionId, ASYNC_CLOSE_BIT, PENDING_PREFIX_BYTES,
        },
        promise::{self, IntrinsicCapability, MAX_VALUE_BYTES},
    },
};

#[cfg(test)]
mod tests;

impl<R, L> Proof<'_, R, L>
where
    R: FnMut(&PointKey, usize) -> Result<Option<Vec<u8>>, StoreError>,
    L: FnMut(&PointKey) -> Result<Option<usize>, StoreError>,
{
    pub(super) fn async_generator_slots(&mut self, generator: ObjectId) -> Result<(), StoreError> {
        self.generator_prototype(generator)?;
        let raw = self.require(&key(b"/", object_word(generator), &[]), 41)?;
        let header = Header::decode(&raw)?;
        header.validate_committed()?;
        self.compartment(header.home.0)?;

        let mut head_kind = None;
        let mut promises = BTreeSet::new();
        for ordinal in header.head..header.tail {
            let (kind, capability) = self.async_generator_request_slots(generator, ordinal)?;
            if ordinal == header.head {
                head_kind = Some(kind);
            }
            let capability = self.async_generator_capability(capability)?;
            if !promises.insert(capability.promise.0) {
                return Err(corrupt("shared weak async generator request Promise"));
            }
        }

        self.async_generator_state(generator, header, head_kind)
    }

    pub(super) fn async_generator_request_slots(
        &mut self,
        generator: ObjectId,
        ordinal: u64,
    ) -> Result<(Kind, CapabilityId), StoreError> {
        let point = key(b"-request/", object_word(generator), &ordinal.to_be_bytes());
        let request = Request::decode(&self.require(&point, 9 + MAX_VALUE_BYTES)?, self.profile)?;
        let reverse = self.require(&key(b"-capability/", request.capability.0, &[]), 16)?;
        if reverse != [generator.to_bytes(), ordinal.to_be_bytes()].concat() {
            return Err(corrupt("invalid weak async generator request owner"));
        }
        self.pending.extend(Reference::from_value(request.value));
        Ok((request.kind, request.capability))
    }

    pub(super) fn async_generator_state(
        &mut self,
        generator: ObjectId,
        header: Header,
        head_kind: Option<Kind>,
    ) -> Result<(), StoreError> {
        match header.state {
            State::Completed => Ok(()),
            State::DrainingQueue if head_kind == Some(Kind::Return) => {
                self.async_generator_drain(generator, header)
            }
            State::DrainingQueue => Err(corrupt("weak async generator drain has no head Return")),
            _ => self.async_generator_frame(generator, header, head_kind),
        }
    }

    pub(super) fn async_generator_capability(
        &mut self,
        id: CapabilityId,
    ) -> Result<IntrinsicCapability, StoreError> {
        self.check_promise_identity(id.0)?;
        let record = self.require(&promise::capability_key(id), 24)?;
        let capability = IntrinsicCapability::decode(&record)?;
        if !matches!(
            self.async_generator_promise_state(capability.promise)?,
            PromiseState::Pending { .. }
        ) {
            return Err(corrupt("invalid weak async generator request capability"));
        }
        for resolver in [capability.resolve, capability.reject] {
            if !matches!(self.header(resolver)?, Object::Function)
                || (self.length)(&crate::vm::closure_key(resolver))?.is_some()
            {
                return Err(corrupt("invalid weak async generator request resolver"));
            }
        }
        let resolve = self.promise_resolver(capability.resolve)?;
        let reject = self.promise_resolver(capability.reject)?;
        let gate = self.require(
            &promise::execution(codec::resolver_gate_key(resolve.gate)),
            1,
        )?;
        if !capability.matches(resolve, reject)
            || codec::decode_resolver_gate(&gate) != Ok(ResolverGate::Open)
        {
            return Err(corrupt(
                "weak async generator request capability is closed or mismatched",
            ));
        }
        Ok(capability)
    }

    pub(super) fn async_generator_frame(
        &mut self,
        generator: ObjectId,
        header: Header,
        head_kind: Option<Kind>,
    ) -> Result<(), StoreError> {
        let id = header.activation;
        self.check_promise_identity(id.0)?;
        let raw = self.require(&key(b"-frame/", id.0, &[]), 121)?;
        let frame = FrameHeader::decode(&raw)?;
        if !frame.matches_owner(generator, header)
            || header.state == State::Executing
                && !head_kind.is_some_and(|kind| frame.matches_request(kind))
            || (self.length)(&continuation::frame_key(id))?.is_some()
            || (self.length)(&continuation::root_key(id))?.is_some()
        {
            return Err(corrupt("invalid weak async generator frame owner or mode"));
        }

        let program = self.program(frame.layout.artifact)?;
        let function = frame.layout.function as usize;
        let mut offset = frame.layout.offset;
        let close = key(b"-close/", id.0, &[]);
        let site = if frame.mode == Mode::LoopClose {
            offset |= ASYNC_CLOSE_BIT;
            let payload = PENDING_PREFIX_BYTES + 1;
            let record = self.require(&close, payload + MAX_VALUE_BYTES)?;
            let (site, mode) = continuation::async_frame_site(
                &program,
                self.profile,
                function,
                offset,
                Some(&record),
            )?;
            if !matches!(mode, AsyncResumeMode::Close { .. }) {
                return Err(corrupt("invalid weak async generator close mode"));
            }
            self.frame_value(&record[payload..], true)?;
            site
        } else {
            if (self.length)(&close)?.is_some() {
                return Err(corrupt("unexpected weak async generator close record"));
            }
            program
                .async_generator_site_at_offset(function, offset, frame.mode)
                .ok_or_else(|| corrupt("unverified weak async generator resume site"))?
        };
        let delegate = key(b"-delegate/", id.0, &[]);
        if delegated(frame.mode) {
            let record = self.require(&delegate, 9 + 2 * MAX_VALUE_BYTES)?;
            self.frame_iterator(&record, offset, true, true)?;
        } else if (self.length)(&delegate)?.is_some() {
            return Err(corrupt("unexpected weak async generator delegate record"));
        }

        let mut layout = frame
            .layout
            .layout(site.operand_count, site.saved_completion_count)?;
        layout.offset = offset;
        self.suspended_frame_slots(SuspensionId::AsyncGenerator(id), layout, &site)?;
        let point = key(b"-await-owner/", id.0, &[]);
        if header.state != State::Executing {
            return if (self.length)(&point)?.is_none() {
                Ok(())
            } else {
                Err(corrupt(
                    "suspended weak async generator owns an Await registration",
                ))
            };
        }
        let owner = AwaitOwner::decode(&self.require(&point, 17)?)?;
        let expected = ReactionBranch {
            compartment: header.home,
            action: ReactionAction::Resume(id),
        };
        match (
            owner.owner,
            self.async_generator_promise_state(owner.awaited)?,
        ) {
            (ResumeOwner::PendingReaction(index), PromiseState::Pending { count })
                if index < count =>
            {
                let reaction = self.async_generator_reaction(owner.awaited, index)?;
                if reaction.on_fulfilled == expected && reaction.on_rejected == expected {
                    return Ok(());
                }
            }
            (ResumeOwner::RunnableJob(index), PromiseState::Settled(completion)) => {
                let job = self.async_generator_job(index)?;
                if job.compartment == expected.compartment
                    && job.kind
                        == (JobKind::Reaction {
                            action: expected.action,
                            completion,
                        })
                {
                    return Ok(());
                }
            }
            _ => {}
        }
        Err(corrupt(
            "weak async generator Await owner disagrees with scheduler",
        ))
    }

    pub(super) fn async_generator_drain(
        &mut self,
        generator: ObjectId,
        header: Header,
    ) -> Result<(), StoreError> {
        let token = header.drain;
        self.check_promise_identity(token)?;
        let drain = Drain::decode(&self.require(&key(b"-drain/", token, &[]), 57)?)?;
        if drain.generator != generator || drain.head != header.head {
            return Err(corrupt("invalid weak async generator drain owner"));
        }
        self.compartment(drain.home.0)?;
        match drain.owner {
            Owner::Reaction(source, index) => {
                if !matches!(self.async_generator_promise_state(source)?, PromiseState::Pending { count } if index < count)
                {
                    return Err(corrupt("weak async generator drain Promise is not pending"));
                }
                let reaction = self.async_generator_reaction(source, index)?;
                self.async_generator_callback(token, drain, true, reaction.on_fulfilled)?;
                self.async_generator_callback(token, drain, false, reaction.on_rejected)
            }
            Owner::Job(index) => {
                let job = self.async_generator_job(index)?;
                let JobKind::Reaction { action, completion } = job.kind else {
                    return Err(corrupt("invalid weak async generator drain job kind"));
                };
                self.async_generator_callback(
                    token,
                    drain,
                    matches!(completion, Completion::Fulfill(_)),
                    ReactionBranch {
                        compartment: job.compartment,
                        action,
                    },
                )
            }
        }
    }

    fn async_generator_callback(
        &mut self,
        token: u64,
        drain: Drain,
        fulfilled: bool,
        branch: ReactionBranch,
    ) -> Result<(), StoreError> {
        let id = if fulfilled {
            drain.fulfilled
        } else {
            drain.rejected
        };
        let object = ObjectId::read(&id.to_be_bytes())?;
        self.check_object_id(object)?;
        if branch.compartment != drain.home
            || branch.action
                != (ReactionAction::Then {
                    handler: Some(handler_callable(id)),
                    result: CapabilityId(0),
                })
            || self.require(&object_key(object, 1), 1)? != [HANDLER_TAG]
        {
            return Err(corrupt("invalid weak async generator drain callback"));
        }
        let handler = Handler::decode(&self.require(&key(b"-handler/", id, &[]), 42)?)?;
        if handler.fulfilled != fulfilled
            || handler.owner != drain.owner
            || handler.home != drain.home
            || handler.token != token
            || handler.head != drain.head
        {
            return Err(corrupt(
                "invalid weak async generator drain callback backlink",
            ));
        }
        Ok(())
    }

    fn async_generator_promise_state(&mut self, id: PromiseId) -> Result<PromiseState, StoreError> {
        let object = ObjectId::read(&id.0.to_be_bytes())?;
        if !matches!(self.header(object)?, Object::Promise) {
            return Err(corrupt("invalid weak async generator Promise brand"));
        }
        let raw = self.require(&promise::execution(codec::promise_state_key(id)), 9)?;
        let state = codec::decode_promise_state(&raw)
            .map_err(|_| corrupt("invalid weak async generator Promise state"))?;
        if matches!(state, PromiseState::Pending { count } if count > promise::MAX_PROMISE_REACTIONS)
        {
            return Err(corrupt(
                "invalid weak async generator Promise reaction count",
            ));
        }
        self.pending.push(Reference::Object(object));
        Ok(state)
    }

    fn async_generator_reaction(
        &mut self,
        id: PromiseId,
        index: u64,
    ) -> Result<Reaction, StoreError> {
        let point = promise::execution(codec::reaction_key(id, index));
        let raw = self.require(&point, promise::MAX_REACTION_BYTES)?;
        codec::decode_reaction(&raw)
            .map_err(|_| corrupt("invalid weak async generator Promise reaction"))
    }

    fn async_generator_job(&mut self, index: u64) -> Result<Job, StoreError> {
        let point = promise::execution(codec::job_queue_key());
        let queue = codec::decode_job_queue(&self.require(&point, promise::QUEUE_BYTES)?)
            .map_err(|_| corrupt("invalid weak async generator Promise FIFO"))?;
        if queue.count > promise::MAX_PROMISE_JOBS || index.wrapping_sub(queue.head) >= queue.count
        {
            return Err(corrupt(
                "weak async generator job is outside the Promise FIFO",
            ));
        }
        let point = promise::execution(codec::job_key(index));
        let job = codec::decode_job(&self.require(&point, promise::MAX_JOB_BYTES)?)
            .map_err(|_| corrupt("invalid weak async generator Promise job"))?;
        if let JobKind::Reaction {
            completion: Completion::Fulfill(id) | Completion::Reject(id),
            ..
        } = job.kind
        {
            let value = self.promise_value(id)?;
            self.pending.extend(Reference::from_value(value));
        }
        if let Some(id) = job.active_script {
            self.check_promise_identity(id.0)?;
            let script =
                promise::ScriptAssociation::decode(&self.require(&promise::script_key(id), 40)?)?;
            let global = self.compartment(script.compartment.0)?;
            self.check_grant(script.compartment.0, global, script.code)?;
        }
        Ok(job)
    }
}
