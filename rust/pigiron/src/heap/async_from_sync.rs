//! VM-owned captures for the internal async-from-sync Promise reaction.

use pigiron_promise_jobs::{
    CallableId, CapabilityId, CompartmentId, PromiseId, ReactionAction, ReactionBranch,
};

use crate::compiler::ScriptProfile;

use super::{
    corrupt, decode_value_for_profile, encode_value, object_key, u64_record,
    value::MAX_REFERENCE_BYTES, Change, Heap, Native, ObjectId, PointKey, Space, StoreError,
    StoreGroup, Value,
};

pub(crate) const OBJECT_TAG: u8 = 0x1e;
pub(super) const PREFIX: &[u8] = b"script-async-from-sync-handler/";
pub(super) const HEADER: usize = 34;

// The generated Then codec carries an opaque CallableId. Profile 40 gives
// internal handlers their own selector, distinct from guest Promise Values.
pub(crate) const INTERNAL_CALLABLE_BIT: u64 = 1 << 63;

pub(crate) fn handler_id(profile: ScriptProfile, callable: CallableId) -> Option<ObjectId> {
    (profile.supports_async_iteration() && callable.0 & INTERNAL_CALLABLE_BIT != 0)
        .then(|| ObjectId::from_bytes((callable.0 & !INTERNAL_CALLABLE_BIT).to_be_bytes()))
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Owner {
    Reaction(PromiseId, u64),
    Job(u64),
}

#[derive(Debug)]
pub(crate) enum Capture {
    Result { done: bool },
    Close { iterator: Value },
}

#[derive(Debug)]
pub(crate) struct Handler {
    pub home: CompartmentId,
    pub result: CapabilityId,
    pub owner: Owner,
    pub capture: Capture,
}

impl Handler {
    fn encode(&self) -> Vec<u8> {
        let (role, payload) = match &self.capture {
            Capture::Result { done } => (0, vec![u8::from(*done)]),
            Capture::Close { iterator } => (1, encode_value(iterator)),
        };
        let (tag, id, index) = match self.owner {
            Owner::Reaction(promise, index) => (0, promise.0, index),
            Owner::Job(index) => (1, 0, index),
        };
        [
            &[role],
            self.home.0.to_be_bytes().as_slice(),
            self.result.0.to_be_bytes().as_slice(),
            &[tag],
            id.to_be_bytes().as_slice(),
            index.to_be_bytes().as_slice(),
            &payload,
        ]
        .concat()
    }

    pub(super) fn decode(record: &[u8], profile: ScriptProfile) -> Result<Self, StoreError> {
        if !(HEADER + 1..=HEADER + MAX_REFERENCE_BYTES).contains(&record.len()) {
            return Err(corrupt("invalid async-from-sync handler length"));
        }
        let home = CompartmentId(u64_record(&record[1..9])?);
        let result = CapabilityId(u64_record(&record[9..17])?);
        let id = u64_record(&record[18..26])?;
        let index = u64_record(&record[26..34])?;
        let owner = match record[17] {
            0 if id != 0 && index < super::promise::MAX_PROMISE_REACTIONS => {
                Owner::Reaction(PromiseId(id), index)
            }
            1 if id == 0 => Owner::Job(index),
            _ => return Err(corrupt("invalid async-from-sync handler owner")),
        };
        if result.0 == 0 {
            return Err(corrupt("invalid async-from-sync result capability"));
        }
        let capture = match (record[0], &record[HEADER..]) {
            (0, [done @ (0 | 1)]) => Capture::Result { done: *done != 0 },
            (1, record) => {
                let iterator = decode_value_for_profile(record, profile)?;
                if !matches!(iterator, Value::Object(_) | Value::Native(_))
                    || encode_value(&iterator) != record
                {
                    return Err(corrupt("invalid async-from-sync iterator capture"));
                }
                Capture::Close { iterator }
            }
            _ => return Err(corrupt("invalid async-from-sync handler role")),
        };
        Ok(Self {
            home,
            result,
            owner,
            capture,
        })
    }

    pub(crate) fn check_use(
        &self,
        home: CompartmentId,
        result: CapabilityId,
        owner: Owner,
        fulfilled: bool,
    ) -> Result<(), StoreError> {
        if self.home != home
            || self.result != result
            || self.owner != owner
            || matches!(self.capture, Capture::Result { .. }) != fulfilled
        {
            return Err(corrupt("wrong async-from-sync Promise handler use"));
        }
        Ok(())
    }

    pub(crate) fn check_rejection_branch(
        &self,
        rejected: ReactionBranch,
        has_close: bool,
    ) -> Result<(), StoreError> {
        let ReactionAction::Then { handler, result } = rejected.action else {
            return Err(corrupt("wrong async-from-sync rejection action"));
        };
        if rejected.compartment != self.home
            || result != self.result
            || handler.is_some() != has_close
            || (matches!(self.capture, Capture::Result { done: true }) && has_close)
        {
            return Err(corrupt("inconsistent async-from-sync reaction branches"));
        }
        Ok(())
    }

    pub(crate) fn move_to_job(mut self, id: ObjectId, index: u64) -> Change {
        self.owner = Owner::Job(index);
        Change::Put(handler_key(id), self.encode())
    }
}

pub(super) fn handler_key(id: ObjectId) -> PointKey {
    PointKey {
        space: Space::Execution,
        key: [PREFIX, &id.to_bytes()].concat(),
    }
}

pub(crate) fn delete_handler(id: ObjectId) -> [Change; 2] {
    [
        Change::Delete(object_key(id, 1)),
        Change::Delete(handler_key(id)),
    ]
}

impl<G: StoreGroup> Heap<'_, G> {
    pub(crate) fn allocate_sync_handler(
        &mut self,
        handler: Handler,
    ) -> Result<Option<CallableId>, StoreError> {
        if !self.script_profile().supports_async_iteration() {
            return Err(corrupt("async-from-sync handler requires profile 40"));
        }
        let (next, allocation) = self.next_object_allocation()?;
        if next & INTERNAL_CALLABLE_BIT != 0 {
            return Ok(None);
        }
        let id = ObjectId::from_bytes(next.to_be_bytes());
        self.stage(&[
            allocation,
            Change::Put(object_key(id, 1), vec![OBJECT_TAG]),
            Change::Put(handler_key(id), handler.encode()),
        ])?;
        self.last_allocated = Some(next);
        Ok(Some(CallableId(next | INTERNAL_CALLABLE_BIT)))
    }

    pub(crate) fn sync_handler(&mut self, id: ObjectId) -> Result<Handler, StoreError> {
        if id.nonzero().is_none()
            || !self.script_profile().supports_async_iteration()
            || self.group.read_bounded(&object_key(id, 1), 1)?.as_deref() != Some(&[OBJECT_TAG])
        {
            return Err(corrupt("missing async-from-sync handler metadata"));
        }
        let bytes = self
            .group
            .read_bounded(&handler_key(id), HEADER + MAX_REFERENCE_BYTES)?
            .ok_or_else(|| corrupt("missing async-from-sync handler capture"))?;
        let handler = Handler::decode(&bytes, self.script_profile())?;
        if let Capture::Close { iterator } = &handler.capture {
            match iterator {
                Value::Object(id) => {
                    self.kind(*id)?;
                }
                Value::Native(Native::ByteOut { identity, tag }) => {
                    self.promise_endowment_home(*identity, *tag)?;
                }
                _ => {}
            }
        }
        Ok(handler)
    }
}

#[cfg(feature = "checkpoint-transfer")]
mod transfer;
#[cfg(feature = "checkpoint-transfer")]
pub(super) use transfer::check_guest_alias;
#[cfg(feature = "checkpoint-transfer")]
pub(crate) use transfer::validate_transfer;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        heap::ObjectKind,
        store::{MemoryStore, Store},
    };

    #[test]
    fn private_selector_preserves_guest_object_ids_and_predecessor_behavior() {
        let store = MemoryStore::new();
        let mut group = store.begin(None).unwrap();
        group.enable_async_iteration_format().unwrap();
        let allocation = PointKey {
            space: Space::Allocation,
            key: b"object".to_vec(),
        };
        group
            .stage_group(&[Change::Put(
                allocation,
                (INTERNAL_CALLABLE_BIT - 2).to_be_bytes().to_vec(),
            )])
            .unwrap();
        let mut heap = Heap::for_initialization(&mut group);
        let capture = || Handler {
            home: CompartmentId(1),
            result: CapabilityId(1),
            owner: Owner::Job(u64::MAX),
            capture: Capture::Result { done: false },
        };
        let private = heap.allocate_sync_handler(capture()).unwrap().unwrap();
        assert_eq!(private.0, u64::MAX);
        let profile = ScriptProfile::AsyncIteration;
        let id = handler_id(profile, private).unwrap();
        assert!(handler_id(ScriptProfile::ArgumentsObject, private).is_none());
        assert!(heap.kind(id).is_err());
        let handler = heap.sync_handler(id).unwrap();
        assert_eq!(handler.owner, Owner::Job(u64::MAX));
        assert!(heap.allocate_sync_handler(capture()).unwrap().is_none());
        let guest = heap.allocate(ObjectKind::Ordinary).unwrap();
        assert_eq!(u64::from_be_bytes(guest.to_bytes()), INTERNAL_CALLABLE_BIT);
        assert_eq!(heap.kind(guest).unwrap(), ObjectKind::Ordinary);
        heap.stage(&delete_handler(id)).unwrap();
        assert!(heap.sync_handler(id).is_err());
    }
}
