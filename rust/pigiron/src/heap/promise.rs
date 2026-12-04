//! Point records for the isolate-wide Script Promise scheduler.

use pigiron_promise_codec as codec;
use pigiron_promise_codec::ResolverGateId;
use pigiron_promise_jobs::{
    CallableId, CapabilityId, CompartmentId, Job, JobQueue, JobWrite, PromiseId, PromiseState,
    Reaction, ResolverGate, ScriptId, ValueId,
};

use super::{
    compartment::compartment_key, corrupt, decode_value_for_profile, encode_value, u64_record,
    Heap, Native, Object, ObjectId, ObjectKind, Value,
};
use crate::store::{Change, PointKey, Space, StoreError, StoreGroup};

pub(crate) const MAX_PROMISE_REACTIONS: u64 = 1_024;
pub(crate) const MAX_PROMISE_JOBS: u64 = 1_024;
// Each maximal Then action is an action tag, a present optional handler, and a capability.
const MAX_THEN_ACTION_BYTES: usize = 1 + (1 + 8) + 8;
pub(super) const MAX_REACTION_BYTES: usize = 2 * (8 + MAX_THEN_ACTION_BYTES);
pub(super) const MAX_JOB_BYTES: usize = 1 + 8 + (1 + 8) + MAX_THEN_ACTION_BYTES + (1 + 8);
pub(super) const QUEUE_BYTES: usize = 16;
pub(crate) const MAX_VALUE_BYTES: usize = 1 + 2 * 65_536;
pub(super) const VALUE_PREFIX: &[u8] = b"script-promise-value/";
pub(super) const RESOLVER_PREFIX: &[u8] = b"script-resolver/";
pub(super) const CAPABILITY_PREFIX: &[u8] = b"script-promise-capability/";
pub(super) const SCRIPT_PREFIX: &[u8] = b"script-job-script/";
pub(super) const ALLOCATION_KEY: &[u8] = b"script-promise";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ResolverKind {
    Resolve,
    Reject,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ResolverSlots {
    pub promise: PromiseId,
    pub gate: ResolverGateId,
    pub kind: ResolverKind,
    pub home: CompartmentId,
    deleted_metadata: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct IntrinsicCapability {
    pub promise: PromiseId,
    pub resolve: ObjectId,
    pub reject: ObjectId,
}

impl IntrinsicCapability {
    pub(super) fn decode(record: &[u8]) -> Result<Self, StoreError> {
        if record.len() != 24 {
            return Err(corrupt("invalid Promise capability length"));
        }
        let promise = PromiseId(nonzero_word(&record[..8])?);
        let resolve = ObjectId::read(&record[8..16])?;
        let reject = ObjectId::read(&record[16..])?;
        if resolve == reject {
            return Err(corrupt("Promise capability repeats a resolver"));
        }
        Ok(Self {
            promise,
            resolve,
            reject,
        })
    }

    pub(super) fn matches(self, resolve: ResolverSlots, reject: ResolverSlots) -> bool {
        resolve.promise == self.promise
            && reject.promise == self.promise
            && resolve.kind == ResolverKind::Resolve
            && reject.kind == ResolverKind::Reject
            && resolve.gate == reject.gate
            && resolve.home == reject.home
    }
}

#[derive(Clone, Copy)]
pub(super) enum CapabilityFields {
    Intrinsic(IntrinsicCapability),
    Generic {
        result: ValueId,
        resolve: CallableId,
        reject: CallableId,
    },
}

impl CapabilityFields {
    pub(super) fn decode(record: &[u8], generic_allowed: bool) -> Result<Self, StoreError> {
        if generic_allowed && record.len() == 25 {
            if record[0] != 1 {
                return Err(corrupt("invalid generic Promise capability tag"));
            }
            Ok(Self::Generic {
                result: ValueId(nonzero_word(&record[1..9])?),
                resolve: CallableId(nonzero_word(&record[9..17])?),
                reject: CallableId(nonzero_word(&record[17..25])?),
            })
        } else {
            IntrinsicCapability::decode(record).map(Self::Intrinsic)
        }
    }
}

pub(crate) enum ReactionCapability {
    Intrinsic(IntrinsicCapability),
    Generic { resolve: Value, reject: Value },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ScriptAssociation {
    pub code: [u8; 32],
    pub compartment: CompartmentId,
}

impl ScriptAssociation {
    pub(super) fn decode(record: &[u8]) -> Result<Self, StoreError> {
        if record.len() != 40 {
            return Err(corrupt("invalid Promise Script association length"));
        }
        Ok(Self {
            code: record[..32].try_into().expect("content address range"),
            compartment: CompartmentId(u64_record(&record[32..])?),
        })
    }
}

const RESOLVER_NAME_DELETED: u8 = 2;
const RESOLVER_LENGTH_DELETED: u8 = 4;

impl ResolverSlots {
    pub(crate) fn has_own_metadata(self, length: bool) -> bool {
        self.deleted_metadata & Self::metadata_bit(length) == 0
    }

    fn metadata_bit(length: bool) -> u8 {
        if length {
            RESOLVER_LENGTH_DELETED
        } else {
            RESOLVER_NAME_DELETED
        }
    }

    fn encode(self) -> Vec<u8> {
        let kind = match self.kind {
            ResolverKind::Resolve => 0,
            ResolverKind::Reject => 1,
        };
        let mut record = Vec::with_capacity(25);
        record.extend(self.promise.0.to_be_bytes());
        record.extend(self.gate.0.to_be_bytes());
        record.push(kind | self.deleted_metadata);
        record.extend(self.home.0.to_be_bytes());
        record
    }

    pub(crate) fn decode(record: &[u8]) -> Result<Self, StoreError> {
        if record.len() != 25 {
            return Err(corrupt("invalid resolver record length"));
        }
        let flags = record[16];
        let deleted_metadata = flags & (RESOLVER_NAME_DELETED | RESOLVER_LENGTH_DELETED);
        let kind = match flags ^ deleted_metadata {
            0 => ResolverKind::Resolve,
            1 => ResolverKind::Reject,
            _ => return Err(corrupt("invalid resolver flags")),
        };
        Ok(Self {
            promise: PromiseId(nonzero_word(&record[..8])?),
            gate: ResolverGateId(nonzero_word(&record[8..16])?),
            kind,
            home: CompartmentId(u64_record(&record[17..])?),
            deleted_metadata,
        })
    }
}

impl<G: StoreGroup> Heap<'_, G> {
    pub(crate) fn allocate_promise(&mut self) -> Result<PromiseId, StoreError> {
        let object = self.allocate(ObjectKind::Promise)?;
        let promise = PromiseId(u64::from_be_bytes(object.to_bytes()));
        self.write_promise_state(promise, PromiseState::Pending { count: 0 })?;
        Ok(promise)
    }

    pub(crate) fn promise_state(&mut self, id: PromiseId) -> Result<PromiseState, StoreError> {
        self.check_promise_kind(id)?;
        let state = self.promise_record(
            execution(codec::promise_state_key(id)),
            9,
            codec::decode_promise_state,
        )?;
        if matches!(state, PromiseState::Pending { count } if count > MAX_PROMISE_REACTIONS) {
            return Err(corrupt("invalid pending Promise reaction count"));
        }
        Ok(state)
    }

    pub(crate) fn write_promise_state(
        &mut self,
        id: PromiseId,
        state: PromiseState,
    ) -> Result<(), StoreError> {
        self.stage(&[state_change(id, state)])
    }

    pub(crate) fn retain_promise_reaction(
        &mut self,
        id: PromiseId,
        state: PromiseState,
        index: u64,
        reaction: Reaction,
    ) -> Result<(), StoreError> {
        self.retain_promise_reaction_with(id, state, index, reaction, &[])
    }

    pub(crate) fn retain_promise_reaction_with(
        &mut self,
        id: PromiseId,
        state: PromiseState,
        index: u64,
        reaction: Reaction,
        frame_changes: &[Change],
    ) -> Result<(), StoreError> {
        let mut changes = vec![
            state_change(id, state),
            encoded_change(
                codec::reaction_key(id, index),
                codec::encode_reaction(reaction),
            ),
        ];
        changes.extend_from_slice(frame_changes);
        self.stage(&changes)
    }

    pub(crate) fn promise_reaction(
        &mut self,
        id: PromiseId,
        index: u64,
    ) -> Result<Reaction, StoreError> {
        self.promise_record(
            execution(codec::reaction_key(id, index)),
            MAX_REACTION_BYTES,
            codec::decode_reaction,
        )
    }

    pub(crate) fn allocate_resolver_pair(
        &mut self,
        promise: PromiseId,
        gate: ResolverGateId,
        home: CompartmentId,
    ) -> Result<IntrinsicCapability, StoreError> {
        let resolve = self.allocate(ObjectKind::Function)?;
        let reject = self.allocate(ObjectKind::Function)?;
        let slots = ResolverSlots {
            promise,
            gate,
            kind: ResolverKind::Resolve,
            home,
            deleted_metadata: 0,
        };
        self.stage(&[
            encoded_change(
                codec::resolver_gate_key(gate),
                codec::encode_resolver_gate(ResolverGate::Open),
            ),
            Change::Put(resolver_key(resolve), slots.encode()),
            Change::Put(
                resolver_key(reject),
                ResolverSlots {
                    kind: ResolverKind::Reject,
                    ..slots
                }
                .encode(),
            ),
        ])?;
        Ok(IntrinsicCapability {
            promise,
            resolve,
            reject,
        })
    }

    pub(crate) fn resolver_slots(
        &mut self,
        function: ObjectId,
    ) -> Result<Option<ResolverSlots>, StoreError> {
        let Some(record) = self.group.read_bounded(&resolver_key(function), 25)? else {
            return Ok(None);
        };
        if self.kind(function)? != ObjectKind::Function {
            return Err(corrupt("resolver is not a function"));
        }
        if self
            .group
            .read_bounded(
                &crate::vm::closure_key(function),
                crate::vm::MAX_CLOSURE_BYTES,
            )?
            .is_some()
        {
            return Err(corrupt("resolver has a Script closure record"));
        }
        Ok(Some(ResolverSlots::decode(&record)?))
    }

    /// Validate the selected function's exclusive intrinsic resolver brand.
    pub(crate) fn intrinsic_resolver_slots(
        &mut self,
        function: ObjectId,
    ) -> Result<Option<ResolverSlots>, StoreError> {
        let plain_function = matches!(self.object(function)?, Object::Function);
        let Some(slots) = self.resolver_slots(function)? else {
            return Ok(None);
        };
        if !plain_function
            || self.is_compartment_constructor(function)?
            || self.promise_callback(function)?.is_some()
        {
            return Err(corrupt("incompatible intrinsic resolver function brand"));
        }
        for key in [
            super::method_home::method_home_key(function),
            super::bound_function::header_key(function),
            super::promise_finally::finally_key(function),
            crate::vm::arrow_this_key(function),
        ] {
            if self.group.read_bounded(&key, 0)?.is_some() {
                return Err(corrupt("incompatible intrinsic resolver companion record"));
            }
        }
        Ok(Some(slots))
    }

    pub(crate) fn mark_resolver_metadata_deleted(
        &mut self,
        function: ObjectId,
        mut slots: ResolverSlots,
        length: bool,
    ) -> Result<(), StoreError> {
        if slots.has_own_metadata(length) {
            slots.deleted_metadata |= ResolverSlots::metadata_bit(length);
            self.stage(&[Change::Put(resolver_key(function), slots.encode())])?;
        }
        Ok(())
    }

    pub(crate) fn read_resolver_gate(
        &mut self,
        gate: ResolverGateId,
    ) -> Result<ResolverGate, StoreError> {
        self.promise_record(
            execution(codec::resolver_gate_key(gate)),
            1,
            codec::decode_resolver_gate,
        )
    }

    pub(crate) fn claim_resolver_gate(&mut self, gate: ResolverGateId) -> Result<bool, StoreError> {
        let mut record = self.read_resolver_gate(gate)?;
        let claimed = record.claim();
        if claimed {
            self.stage(&[encoded_change(
                codec::resolver_gate_key(gate),
                codec::encode_resolver_gate(record),
            )])?;
        }
        Ok(claimed)
    }

    pub(crate) fn allocate_promise_identity(&mut self) -> Result<Option<u64>, StoreError> {
        let key = allocation_key();
        let last = self
            .group
            .read_bounded(&key, 8)?
            .as_deref()
            .map(u64_record)
            .transpose()?
            .unwrap_or(0);
        let Some(next) = last.checked_add(1) else {
            return Ok(None);
        };
        self.stage(&[Change::Put(key, next.to_be_bytes().to_vec())])?;
        Ok(Some(next))
    }

    pub(crate) fn write_promise_capability(
        &mut self,
        id: CapabilityId,
        capability: IntrinsicCapability,
    ) -> Result<(), StoreError> {
        let record = [
            capability.promise.0.to_be_bytes(),
            capability.resolve.to_bytes(),
            capability.reject.to_bytes(),
        ]
        .concat();
        self.stage(&[Change::Put(capability_key(id), record)])
    }

    pub(crate) fn write_generic_promise_capability(
        &mut self,
        id: CapabilityId,
        result: ValueId,
        resolve: ValueId,
        reject: ValueId,
    ) -> Result<(), StoreError> {
        if !self.script_profile().has_promise_methods() {
            return Err(corrupt("generic Promise capability requires format 10"));
        }
        require_nonzero(id.0)?;
        let mut record = Vec::with_capacity(25);
        record.push(1);
        for reference in [result, resolve, reject] {
            require_nonzero(reference.0)?;
            record.extend_from_slice(&reference.0.to_be_bytes());
        }
        self.stage(&[Change::Put(capability_key(id), record)])
    }

    pub(crate) fn reaction_promise_capability(
        &mut self,
        id: CapabilityId,
    ) -> Result<ReactionCapability, StoreError> {
        let generic_allowed = self.script_profile().has_promise_methods();
        let record = self.read_capability_record(id)?;
        match CapabilityFields::decode(&record, generic_allowed)? {
            CapabilityFields::Generic {
                result,
                resolve,
                reject,
            } => {
                if !matches!(
                    self.promise_value(result)?,
                    Value::Object(_) | Value::Native(_)
                ) {
                    return Err(corrupt("invalid generic Promise capability result"));
                }
                Ok(ReactionCapability::Generic {
                    resolve: self.promise_callable(resolve)?,
                    reject: self.promise_callable(reject)?,
                })
            }
            CapabilityFields::Intrinsic(capability) => {
                self.check_capability_pair(capability)?;
                Ok(ReactionCapability::Intrinsic(capability))
            }
        }
    }

    #[cfg(test)]
    fn promise_capability(&mut self, id: CapabilityId) -> Result<IntrinsicCapability, StoreError> {
        self.capability_pair(id).map(|(capability, _)| capability)
    }

    fn capability_pair(
        &mut self,
        id: CapabilityId,
    ) -> Result<(IntrinsicCapability, ResolverSlots), StoreError> {
        let record = self.read_capability_record(id)?;
        let capability = IntrinsicCapability::decode(&record)?;
        Ok((capability, self.check_capability_pair(capability)?))
    }

    fn read_capability_record(&mut self, id: CapabilityId) -> Result<Vec<u8>, StoreError> {
        require_nonzero(id.0)?;
        let max = if self.script_profile().has_promise_methods() {
            25
        } else {
            24
        };
        self.required_promise_record(capability_key(id), max)
    }

    fn check_capability_pair(
        &mut self,
        capability: IntrinsicCapability,
    ) -> Result<ResolverSlots, StoreError> {
        self.check_promise_kind(capability.promise)?;
        let resolve_slots = self
            .resolver_slots(capability.resolve)?
            .ok_or_else(|| corrupt("missing resolve function slots"))?;
        let reject_slots = self
            .resolver_slots(capability.reject)?
            .ok_or_else(|| corrupt("missing reject function slots"))?;
        if !capability.matches(resolve_slots, reject_slots) {
            return Err(corrupt("mismatched Promise capability resolvers"));
        }
        Ok(resolve_slots)
    }

    pub(crate) fn open_promise_capability(
        &mut self,
        id: CapabilityId,
        home: CompartmentId,
    ) -> Result<IntrinsicCapability, StoreError> {
        let (capability, actual_home) = self.open_async_generator_capability(id)?;
        if actual_home != home {
            return Err(corrupt("wrong home for async result capability"));
        }
        Ok(capability)
    }

    pub(crate) fn open_async_generator_capability(
        &mut self,
        id: CapabilityId,
    ) -> Result<(IntrinsicCapability, CompartmentId), StoreError> {
        let (capability, resolve) = self.capability_pair(id)?;
        let gate = self.promise_record(
            execution(codec::resolver_gate_key(resolve.gate)),
            1,
            codec::decode_resolver_gate,
        )?;
        if gate != ResolverGate::Open
            || !matches!(
                self.promise_state(capability.promise)?,
                PromiseState::Pending { .. }
            )
        {
            return Err(corrupt("async result capability is no longer open"));
        }
        Ok((capability, resolve.home))
    }

    pub(crate) fn delete_promise_capability_change(id: CapabilityId) -> Change {
        Change::Delete(capability_key(id))
    }

    pub(crate) fn write_promise_value(
        &mut self,
        id: ValueId,
        value: &Value,
    ) -> Result<(), StoreError> {
        self.stage(&[Change::Put(value_key(id), encode_value(value))])
    }

    pub(crate) fn promise_value(&mut self, id: ValueId) -> Result<Value, StoreError> {
        require_nonzero(id.0)?;
        let record = self.required_promise_record(value_key(id), MAX_VALUE_BYTES)?;
        self.decode_promise_value(&record)
    }

    pub(crate) fn decode_promise_value(&mut self, record: &[u8]) -> Result<Value, StoreError> {
        let profile = self.script_profile();
        let value = decode_value_for_profile(record, profile)?;
        match value {
            Value::Object(object) => {
                self.kind(object)?;
            }
            Value::Native(Native::ByteOut { identity, tag }) if profile.has_promise_methods() => {
                self.promise_endowment_home(identity, tag)?;
            }
            _ => {}
        }
        Ok(value)
    }

    pub(crate) fn promise_endowment_home(
        &mut self,
        identity: ObjectId,
        tag: u32,
    ) -> Result<CompartmentId, StoreError> {
        self.promise_endowment_home_with(identity, tag, || Ok(()))
    }

    pub(crate) fn promise_endowment_home_with<E: From<StoreError>>(
        &mut self,
        identity: ObjectId,
        tag: u32,
        mut before_read: impl FnMut() -> Result<(), E>,
    ) -> Result<CompartmentId, E> {
        before_read()?;
        let object = self.raw_object(identity)?;
        let valid = if self.script_profile().has_promise_methods() {
            matches!(object, Object::Function)
        } else {
            object.kind() == ObjectKind::Function
        };
        if !valid {
            return Err(corrupt("endowment identity is not a function").into());
        }
        before_read()?;
        let home = self
            .group
            .read_bounded(&endowment_home_key(identity, tag), 8)?
            .ok_or_else(|| corrupt("missing endowment authority"))?;
        let home = CompartmentId(u64_record(&home).map_err(|_| corrupt("invalid endowment home"))?);
        before_read()?;
        let global = self
            .group
            .read_bounded(&compartment_key(home.0), 8)?
            .ok_or_else(|| corrupt("missing Promise job compartment"))?;
        before_read()?;
        if self.raw_kind(ObjectId::read(&global)?)? != ObjectKind::Ordinary {
            return Err(corrupt("invalid Promise job compartment global").into());
        }
        Ok(home)
    }

    pub(crate) fn promise_callable(&mut self, id: CallableId) -> Result<Value, StoreError> {
        let value = self.promise_value(ValueId(id.0))?;
        let callable = match value {
            Value::Native(native) => native.is_callable(self.script_profile()),
            Value::Object(object) => self.object(object)?.is_callable(),
            _ => false,
        };
        if callable {
            return Ok(value);
        }
        Err(corrupt("invalid Promise callable reference"))
    }

    pub(crate) fn write_promise_script(
        &mut self,
        id: ScriptId,
        association: ScriptAssociation,
    ) -> Result<(), StoreError> {
        let record = [
            association.code.as_slice(),
            &association.compartment.0.to_be_bytes(),
        ]
        .concat();
        self.stage(&[Change::Put(script_key(id), record)])
    }

    pub(crate) fn promise_script(&mut self, id: ScriptId) -> Result<ScriptAssociation, StoreError> {
        require_nonzero(id.0)?;
        let record = self.required_promise_record(script_key(id), 40)?;
        ScriptAssociation::decode(&record)
    }

    pub(crate) fn initialize_promise_queue(&mut self) -> Result<(), StoreError> {
        if let Some(record) = self
            .group
            .read_bounded(&execution(codec::job_queue_key()), QUEUE_BYTES)?
        {
            let queue = codec::decode_job_queue(&record)
                .map_err(|_| corrupt("invalid Promise queue record"))?;
            if queue.count != 0 {
                return Err(corrupt("nonempty Promise queue at initialization"));
            }
            return Ok(());
        }
        self.stage(&[queue_change(JobQueue { head: 0, count: 0 })])
    }

    pub(crate) fn promise_queue(&mut self) -> Result<JobQueue, StoreError> {
        let queue = self.promise_record(
            execution(codec::job_queue_key()),
            QUEUE_BYTES,
            codec::decode_job_queue,
        )?;
        if queue.count > MAX_PROMISE_JOBS {
            return Err(corrupt("invalid Promise queue count"));
        }
        Ok(queue)
    }

    pub(crate) fn stage_promise_enqueue(
        &mut self,
        queue: JobQueue,
        write: JobWrite,
        consumed_reaction: Option<(PromiseId, u64)>,
    ) -> Result<(), StoreError> {
        self.stage_promise_enqueue_with(queue, write, consumed_reaction, &[])
    }

    pub(crate) fn stage_promise_enqueue_with(
        &mut self,
        queue: JobQueue,
        write: JobWrite,
        consumed_reaction: Option<(PromiseId, u64)>,
        frame_changes: &[Change],
    ) -> Result<(), StoreError> {
        let mut changes = vec![
            queue_change(queue),
            encoded_change(codec::job_key(write.index), codec::encode_job(write.job)),
        ];
        if let Some((promise, index)) = consumed_reaction {
            changes.push(Change::Delete(execution(codec::reaction_key(
                promise, index,
            ))));
        }
        changes.extend_from_slice(frame_changes);
        self.stage(&changes)
    }

    #[cfg(test)]
    pub(crate) fn pop_promise_job(
        &mut self,
        queue: JobQueue,
        index: u64,
    ) -> Result<Job, StoreError> {
        let job = self.peek_promise_job(index)?;
        self.pop_promise_job_with(queue, index, &[])?;
        Ok(job)
    }

    pub(crate) fn peek_promise_job(&mut self, index: u64) -> Result<Job, StoreError> {
        self.promise_record(
            execution(codec::job_key(index)),
            MAX_JOB_BYTES,
            codec::decode_job,
        )
    }

    pub(crate) fn pop_promise_job_with(
        &mut self,
        queue: JobQueue,
        index: u64,
        frame_changes: &[Change],
    ) -> Result<(), StoreError> {
        let mut changes = vec![
            queue_change(queue),
            Change::Delete(execution(codec::job_key(index))),
        ];
        changes.extend_from_slice(frame_changes);
        self.stage(&changes)
    }

    fn check_promise_kind(&mut self, id: PromiseId) -> Result<(), StoreError> {
        let object = ObjectId::read(&id.0.to_be_bytes())?;
        if self.kind(object)? != ObjectKind::Promise {
            return Err(corrupt("Promise reference targets another object kind"));
        }
        Ok(())
    }

    fn required_promise_record(
        &mut self,
        key: PointKey,
        max_bytes: usize,
    ) -> Result<Vec<u8>, StoreError> {
        self.group
            .read_bounded(&key, max_bytes)?
            .ok_or_else(|| corrupt("missing required Promise record"))
    }

    fn promise_record<T>(
        &mut self,
        key: PointKey,
        max_bytes: usize,
        decode: impl FnOnce(&[u8]) -> Result<T, codec::DecodeError>,
    ) -> Result<T, StoreError> {
        let record = self.required_promise_record(key, max_bytes)?;
        decode(&record).map_err(|_| corrupt("invalid Promise scheduler record"))
    }
}

pub(super) fn require_nonzero(identity: u64) -> Result<u64, StoreError> {
    if identity == 0 {
        return Err(corrupt("zero Promise reference identity"));
    }
    Ok(identity)
}

pub(super) fn nonzero_word(bytes: &[u8]) -> Result<u64, StoreError> {
    require_nonzero(u64_record(bytes)?)
}

pub(super) fn execution(key: impl Into<Vec<u8>>) -> PointKey {
    PointKey {
        space: Space::Execution,
        key: key.into(),
    }
}

pub(crate) fn endowment_home_key(identity: ObjectId, tag: u32) -> PointKey {
    execution(
        [
            b"script-endowment-home/".as_slice(),
            &identity.to_bytes(),
            &tag.to_be_bytes(),
        ]
        .concat(),
    )
}

fn script_point(prefix: &[u8], identity: [u8; 8]) -> PointKey {
    execution([prefix, &identity].concat())
}

/// Fixed companion probes which exclude a plain intrinsic resolver brand.
#[cfg(feature = "native-sqlite")]
pub(crate) fn intrinsic_resolver_exclusions(id: ObjectId) -> [PointKey; 8] {
    [
        crate::vm::closure_key(id),
        super::object_key(id, super::compartment::CONSTRUCTOR),
        super::promise_aggregate::executor_key(id),
        super::promise_aggregate::element_key(id),
        super::method_home::method_home_key(id),
        super::bound_function::header_key(id),
        super::promise_finally::finally_key(id),
        crate::vm::arrow_this_key(id),
    ]
}

/// Pin proof requires the bare header. Several other storage brands share a guest ObjectKind.
#[cfg(feature = "native-sqlite")]
pub(crate) fn pin_header_matches(
    record: &[u8],
    profile: crate::compiler::ScriptProfile,
    expected: ObjectKind,
) -> Result<bool, StoreError> {
    Ok(matches!(
        (super::decode_admitted_object(record, profile)?, expected),
        (Object::Ordinary, ObjectKind::Ordinary)
            | (Object::Function, ObjectKind::Function)
            | (Object::Promise, ObjectKind::Promise)
    ))
}

pub(crate) fn resolver_key(function: ObjectId) -> PointKey {
    script_point(RESOLVER_PREFIX, function.to_bytes())
}

pub(crate) fn allocation_key() -> PointKey {
    PointKey {
        space: Space::Allocation,
        key: ALLOCATION_KEY.to_vec(),
    }
}

pub(super) fn capability_key(id: CapabilityId) -> PointKey {
    script_point(CAPABILITY_PREFIX, id.0.to_be_bytes())
}

pub(crate) fn value_key(id: ValueId) -> PointKey {
    script_point(VALUE_PREFIX, id.0.to_be_bytes())
}

pub(super) fn script_key(id: ScriptId) -> PointKey {
    script_point(SCRIPT_PREFIX, id.0.to_be_bytes())
}

fn encoded_change(key: impl Into<Vec<u8>>, record: codec::RecordBytes) -> Change {
    Change::Put(execution(key), record.as_slice().to_vec())
}

fn state_change(id: PromiseId, state: PromiseState) -> Change {
    encoded_change(
        codec::promise_state_key(id),
        codec::encode_promise_state(state),
    )
}

fn queue_change(queue: JobQueue) -> Change {
    encoded_change(codec::job_queue_key(), codec::encode_job_queue(queue))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        heap::{ErrorKind, Native},
        store::{MemoryStore, NextHead, Publication, Store, StoreErrorKind},
    };
    use pigiron_promise_jobs::{Completion, JobKind, ReactionAction, ReactionBranch, Registration};

    #[test]
    fn generic_reaction_capability_requires_format_10_and_exact_well_typed_references() {
        let id = CapabilityId(15);
        let result = ValueId(1);
        let resolver = ValueId(2);
        let native = Value::Native(Native::from_manifest_id(
            crate::compiler::ScriptProfile::PromiseMethods
                .manifest()
                .intrinsic("Promise.prototype.catch")
                .unwrap(),
        ));
        let store = MemoryStore::new();
        let mut group = store.begin(None).unwrap();
        group.enable_promise_methods_format().unwrap();
        let mut heap = Heap::for_initialization(&mut group);
        let object = heap.allocate(ObjectKind::Ordinary).unwrap();
        heap.write_promise_value(result, &Value::Object(object))
            .unwrap();
        heap.write_promise_value(resolver, &native).unwrap();
        heap.write_generic_promise_capability(id, result, resolver, resolver)
            .unwrap();
        assert!(matches!(
            heap.reaction_promise_capability(id).unwrap(),
            ReactionCapability::Generic { resolve, reject } if resolve == native && reject == native
        ));
        assert!(heap.open_promise_capability(id, CompartmentId(0)).is_err());

        let key = capability_key(id);
        let canonical = heap.required_promise_record(key.clone(), 25).unwrap();
        assert_eq!(canonical.len(), 25);
        assert_eq!(canonical[0], 1);
        assert_eq!(&canonical[1..9], &result.0.to_be_bytes());
        assert_eq!(&canonical[9..17], &resolver.0.to_be_bytes());
        assert_eq!(&canonical[17..25], &resolver.0.to_be_bytes());

        let mut malformed = vec![canonical[..23].to_vec(), canonical[..24].to_vec()];
        let mut wrong_tag = canonical.clone();
        wrong_tag[0] = 0;
        malformed.push(wrong_tag);
        for start in [1, 9, 17] {
            for bad_reference in [0, 77u64] {
                let mut missing = canonical.clone();
                missing[start..start + 8].copy_from_slice(&bad_reference.to_be_bytes());
                malformed.push(missing);
            }
        }
        for record in malformed {
            heap.stage(&[Change::Put(key.clone(), record)]).unwrap();
            assert!(heap.reaction_promise_capability(id).is_err());
        }

        heap.stage(&[Change::Put(key.clone(), canonical.clone())])
            .unwrap();
        heap.write_promise_value(resolver, &Value::Object(object))
            .unwrap();
        assert!(heap.reaction_promise_capability(id).is_err());
        heap.write_promise_value(resolver, &native).unwrap();
        heap.write_promise_value(result, &Value::Undefined).unwrap();
        assert!(heap.reaction_promise_capability(id).is_err());
        let oversized = [canonical.clone(), vec![0]].concat();
        heap.stage(&[Change::Put(key.clone(), oversized)]).unwrap();
        assert!(heap.reaction_promise_capability(id).is_err());

        let predecessor = MemoryStore::new();
        let mut group = predecessor.begin(None).unwrap();
        group.enable_string_iterators_format().unwrap();
        let mut heap = Heap::for_initialization(&mut group);
        assert!(heap
            .write_generic_promise_capability(id, result, resolver, resolver)
            .is_err());
        heap.stage(&[Change::Put(key, canonical)]).unwrap();
        assert!(heap.reaction_promise_capability(id).is_err());
    }

    #[test]
    fn queue_reaction_and_gate_survive_rollback_and_reopen() {
        let store = MemoryStore::new();
        let mut group = store.begin(None).unwrap();
        let mut initialization = Heap::for_initialization(&mut group);
        initialization.initialize_promise_queue().unwrap();
        initialization
            .stage(&[queue_change(JobQueue {
                head: u64::MAX,
                count: 0,
            })])
            .unwrap();
        initialization.initialize_promise_queue().unwrap();

        group.begin_delivery().unwrap();
        let mut heap = Heap::new(&mut group);
        let promise = heap.allocate_promise().unwrap();
        let object = ObjectId::from_bytes(promise.0.to_be_bytes());
        let home = CompartmentId(0);
        let gate = ResolverGateId(heap.allocate_promise_identity().unwrap().unwrap());
        let capability = heap.allocate_resolver_pair(promise, gate, home).unwrap();
        let capability_id = CapabilityId(heap.allocate_promise_identity().unwrap().unwrap());
        heap.write_promise_capability(capability_id, capability)
            .unwrap();
        let value_id = ValueId(heap.allocate_promise_identity().unwrap().unwrap());
        let value = Value::Object(object);
        heap.write_promise_value(value_id, &value).unwrap();
        let script_id = ScriptId(heap.allocate_promise_identity().unwrap().unwrap());
        let association = ScriptAssociation {
            code: [5; 32],
            compartment: home,
        };
        heap.write_promise_script(script_id, association).unwrap();
        let branch = ReactionBranch {
            compartment: home,
            action: ReactionAction::Then {
                handler: None,
                result: capability_id,
            },
        };
        let reaction = Reaction {
            on_fulfilled: branch,
            on_rejected: branch,
        };
        let mut state = heap.promise_state(promise).unwrap();
        let Registration::Retain { index, reaction } = state.register(reaction, None).unwrap()
        else {
            panic!("pending Promise must retain the reaction");
        };
        heap.retain_promise_reaction(promise, state, index, reaction)
            .unwrap();
        group.finish_delivery().unwrap();

        let settle_and_enqueue = |heap: &mut Heap<'_, _>| {
            assert!(heap.claim_resolver_gate(gate).unwrap());
            assert!(!heap.claim_resolver_gate(gate).unwrap());
            let mut state = heap.promise_state(promise).unwrap();
            let mut fanout = state
                .settle(Completion::Fulfill(value_id), Some(script_id))
                .unwrap();
            heap.write_promise_state(promise, state).unwrap();
            let index = fanout.next_index().unwrap();
            let job = fanout
                .schedule_next(heap.promise_reaction(promise, index).unwrap())
                .unwrap();
            let mut queue = heap.promise_queue().unwrap();
            let write = queue.enqueue(job).unwrap();
            assert_eq!(write.index, u64::MAX);
            heap.stage_promise_enqueue(queue, write, Some((promise, index)))
                .unwrap();
            assert!(heap.promise_reaction(promise, index).is_err());
            job
        };

        group.begin_delivery().unwrap();
        let discarded = settle_and_enqueue(&mut Heap::new(&mut group));
        group.discard_delivery().unwrap();

        group.begin_delivery().unwrap();
        let mut heap = Heap::new(&mut group);
        let expected = settle_and_enqueue(&mut heap);
        assert_eq!(expected, discarded);
        let mut queue = heap.promise_queue().unwrap();
        let index = queue.pop_index().unwrap();
        assert_eq!(heap.pop_promise_job(queue, index).unwrap(), expected);
        assert!(heap
            .read(execution(codec::job_key(index)))
            .unwrap()
            .is_none());
        group.finish_delivery().unwrap();

        let next = NextHead {
            revision: "promises".into(),
            format_version: "1".into(),
            consumer: vec![],
        };
        assert!(matches!(group.commit(next, &[]), Publication::Committed(_)));
        let reopened = store.clone();
        let mut group = reopened.begin(Some("promises")).unwrap();
        let mut heap = Heap::new(&mut group);
        assert_eq!(
            heap.promise_queue().unwrap(),
            JobQueue { head: 0, count: 0 }
        );
        assert_eq!(
            heap.promise_state(promise).unwrap(),
            PromiseState::Settled(Completion::Fulfill(value_id))
        );
        assert!(heap.promise_reaction(promise, 0).is_err());
        assert!(!heap.claim_resolver_gate(gate).unwrap());
        assert_eq!(heap.promise_capability(capability_id).unwrap(), capability);
        assert_eq!(heap.promise_value(value_id).unwrap(), value);
        assert_eq!(heap.promise_script(script_id).unwrap(), association);
        assert!(matches!(expected.kind, JobKind::Reaction { .. }));
    }

    #[test]
    fn async_result_capability_requires_matching_home_open_gate_and_pending_promise() {
        let store = MemoryStore::new();
        let mut group = store.begin(None).unwrap();
        group.begin_delivery().unwrap();
        let mut heap = Heap::new(&mut group);
        let promise = heap.allocate_promise().unwrap();
        let id = CapabilityId(heap.allocate_promise_identity().unwrap().unwrap());
        let gate = ResolverGateId(heap.allocate_promise_identity().unwrap().unwrap());
        let home = CompartmentId(0);
        let capability = heap.allocate_resolver_pair(promise, gate, home).unwrap();
        heap.write_promise_capability(id, capability).unwrap();

        assert_eq!(heap.open_promise_capability(id, home).unwrap(), capability);
        assert!(heap.open_promise_capability(id, CompartmentId(1)).is_err());
        heap.write_promise_state(
            promise,
            PromiseState::Settled(Completion::Reject(ValueId(3))),
        )
        .unwrap();
        assert!(heap.open_promise_capability(id, home).is_err());
        heap.write_promise_state(promise, PromiseState::Pending { count: 0 })
            .unwrap();
        assert!(heap.claim_resolver_gate(gate).unwrap());
        assert!(heap.open_promise_capability(id, home).is_err());
    }

    #[test]
    fn auxiliary_id_exhaustion_rolls_back_at_the_unsigned_limit() {
        let store = MemoryStore::new();
        let mut group = store.begin(None).unwrap();
        Heap::for_initialization(&mut group)
            .stage(&[Change::Put(
                allocation_key(),
                (u64::MAX - 1).to_be_bytes().to_vec(),
            )])
            .unwrap();
        group.begin_delivery().unwrap();
        let mut heap = Heap::new(&mut group);
        assert_eq!(heap.allocate_promise_identity().unwrap(), Some(u64::MAX));
        assert_eq!(heap.allocate_promise_identity().unwrap(), None);
        group.discard_delivery().unwrap();
        group.begin_delivery().unwrap();
        assert_eq!(
            Heap::new(&mut group).allocate_promise_identity().unwrap(),
            Some(u64::MAX)
        );
    }

    #[test]
    fn wrong_reference_kind_and_noncanonical_records_fail() {
        let store = MemoryStore::new();
        let mut group = store.begin(None).unwrap();
        group.begin_delivery().unwrap();
        let mut heap = Heap::new(&mut group);

        assert_eq!(
            heap.promise_queue().unwrap_err().kind,
            StoreErrorKind::Corrupt
        );
        let id = ValueId(1);
        heap.write_promise_value(id, &Value::Native(Native::PromisePrototype))
            .unwrap();
        assert_eq!(
            heap.promise_callable(CallableId(id.0)).unwrap_err().kind,
            StoreErrorKind::Corrupt
        );
        assert_eq!(
            heap.promise_value(id).unwrap(),
            Value::Native(Native::PromisePrototype)
        );
        let error_kind = ErrorKind::TypeError;
        let error = heap.allocate(ObjectKind::Error(error_kind)).unwrap();
        assert_eq!(heap.kind(error).unwrap(), ObjectKind::Error(error_kind));
        heap.write_promise_value(id, &Value::Native(Native::ErrorPrototype(error_kind)))
            .unwrap();
        assert_eq!(
            heap.promise_callable(CallableId(id.0)).unwrap_err().kind,
            StoreErrorKind::Corrupt
        );
        heap.stage(&[Change::Put(value_key(id), vec![7, 11, 0])])
            .unwrap();
        assert_eq!(
            heap.promise_value(id).unwrap_err().kind,
            StoreErrorKind::Corrupt
        );

        let promise = heap.allocate_promise().unwrap();
        let capability = heap
            .allocate_resolver_pair(promise, ResolverGateId(2), CompartmentId(0))
            .unwrap();
        let capability_id = CapabilityId(3);
        heap.write_promise_capability(
            capability_id,
            IntrinsicCapability {
                resolve: capability.reject,
                reject: capability.resolve,
                ..capability
            },
        )
        .unwrap();
        assert_eq!(
            heap.promise_capability(capability_id).unwrap_err().kind,
            StoreErrorKind::Corrupt
        );

        heap.stage(&[Change::Put(resolver_key(capability.resolve), vec![0; 26])])
            .unwrap();
        assert_eq!(
            heap.resolver_slots(capability.resolve).unwrap_err().kind,
            StoreErrorKind::Corrupt
        );
    }
}
