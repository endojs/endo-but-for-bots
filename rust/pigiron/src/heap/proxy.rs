//! Native Proxy and revoker headers and their immediate authority edges.

#[cfg(feature = "checkpoint-transfer")]
pub(crate) mod transfer;

use pigiron_proxy_record::{
    ObjectReference, ProxyRecord, MAX_RECORD_BYTES, PROXY_TAG, REVOKER_TAG,
};
use pigiron_proxy_slots::{revoke, ProxyKind, ProxyLinks, ProxySlots, RevokerSlot};

use super::{
    compartment, corrupt, object_key,
    property::{prototype_override_change, push_own_property, OwnProperty},
    property_index::initial_index,
    property_key, Heap, Native, Object, ObjectId, ObjectKind, Value,
};
use crate::{
    compiler::ScriptProfile,
    store::{Change, PrecopyRead, StoreError, StoreGroup},
};

const MAX_REVOKER_BYTES: usize = 10;

pub(super) fn decode(record: &[u8]) -> Result<ProxyRecord<'_>, StoreError> {
    pigiron_proxy_record::decode(record).ok_or_else(|| corrupt("invalid Proxy or revoker header"))
}

fn encode(record: &ProxyRecord<'_>) -> Result<Vec<u8>, StoreError> {
    let mut bytes = [0; MAX_RECORD_BYTES];
    let len = pigiron_proxy_record::encode(record, &mut bytes)
        .ok_or_else(|| corrupt("unencodable Proxy or revoker header"))?;
    Ok(bytes[..len].to_vec())
}

pub(super) fn intrinsic_reference(
    profile: ScriptProfile,
    name: &str,
) -> Result<Native, StoreError> {
    let id = profile
        .manifest()
        .intrinsic(name)
        .ok_or_else(|| corrupt("unknown Proxy intrinsic reference"))?;
    let native = Native::from_manifest_id(id);
    if native.intrinsic_identity().map(|id| id.name()) != Some(name) {
        return Err(corrupt("noncanonical Proxy intrinsic reference"));
    }
    Ok(native)
}

fn reference_for_value(value: &Value) -> Result<ObjectReference<'static>, StoreError> {
    let identity = |id: ObjectId| id.nonzero().ok_or_else(|| corrupt("zero Proxy reference"));
    Ok(match *value {
        Value::Object(id) => ObjectReference::Heap(identity(id)?),
        Value::Native(Native::ByteOut { identity: id, tag }) => ObjectReference::ByteOut {
            identity: identity(id)?,
            tag,
        },
        Value::Native(native) => ObjectReference::Intrinsic(
            native
                .intrinsic_identity()
                .ok_or_else(|| corrupt("invalid Proxy intrinsic reference"))?
                .name(),
        ),
        _ => return Err(corrupt("Proxy reference must be an object")),
    })
}

fn native_role(native: Native, profile: ScriptProfile) -> ProxyKind {
    if super::arrow_new_target::is_manifest_constructor(native, profile) {
        ProxyKind::Constructor
    } else if native.is_callable(profile) {
        ProxyKind::Callable
    } else {
        ProxyKind::NonCallable
    }
}

impl<G: StoreGroup> Heap<'_, G> {
    fn check_proxy_profile(&self) -> Result<(), StoreError> {
        if self.script_profile().has_proxy() {
            Ok(())
        } else {
            Err(corrupt("Proxy headers require checkpoint format 62"))
        }
    }

    fn proxy_reference(
        &mut self,
        reference: ObjectReference<'_>,
        classify: bool,
    ) -> Result<(Value, ProxyKind), StoreError> {
        Ok(match reference {
            ObjectReference::Heap(identity) => {
                let id = ObjectId::from(identity);
                let object = self.raw_object(id)?;
                let kind = match object {
                    Object::DerivedScope => return Err(corrupt("invalid Proxy guest object reference")),
                    Object::Proxy(kind) => kind,
                    Object::ConstructibleClosure
                    | Object::BoundFunction {
                        constructible: true,
                    } => ProxyKind::Constructor,
                    Object::Function
                        if classify && self.has_compartment_constructor_marker(id)? =>
                    {
                        ProxyKind::Constructor
                    }
                    Object::Function
                    | Object::MethodFunction
                    | Object::BoundFunction {
                        constructible: false,
                    }
                    | Object::PromiseFinallyFunction
                    | Object::PromiseCombinatorElement
                    | Object::ProxyRevoker => ProxyKind::Callable,
                    _ => ProxyKind::NonCallable,
                };
                (Value::Object(id), kind)
            }
            ObjectReference::Intrinsic(name) => {
                let profile = self.script_profile();
                let native = intrinsic_reference(profile, name)?;
                (Value::Native(native), native_role(native, profile))
            }
            ObjectReference::ByteOut { identity, tag } => {
                let identity = ObjectId::from(identity);
                self.promise_endowment_home(identity, tag)?;
                (
                    Value::Native(Native::ByteOut { identity, tag }),
                    ProxyKind::Callable,
                )
            }
        })
    }

    fn has_compartment_constructor_marker(&mut self, id: ObjectId) -> Result<bool, StoreError> {
        let record = self
            .group
            .read_bounded(&object_key(id, compartment::CONSTRUCTOR), 1)?;
        compartment::check_constructor_marker(record.as_deref(), || Ok(true))
    }

    fn validate_proxy_slots(
        &mut self,
        slots: ProxySlots<ObjectReference<'_>>,
    ) -> Result<ProxySlots<Value>, StoreError> {
        let links = match slots.links {
            ProxyLinks::Revoked => ProxyLinks::Revoked,
            ProxyLinks::Live { target, handler } => {
                let (target, kind) = self.proxy_reference(target, true)?;
                let (handler, _) = self.proxy_reference(handler, false)?;
                if kind != slots.kind {
                    return Err(corrupt("Proxy roles do not match target"));
                }
                ProxyLinks::Live { target, handler }
            }
        };
        Ok(ProxySlots {
            kind: slots.kind,
            links,
        })
    }

    pub(super) fn admit_proxy_header(
        &mut self,
        id: ObjectId,
        record: &[u8],
    ) -> Result<Option<Object>, StoreError> {
        if !matches!(record.first(), Some(&PROXY_TAG | &REVOKER_TAG)) {
            return Ok(None);
        }
        if id.nonzero().is_none() {
            return Err(corrupt("zero Proxy or revoker identity"));
        }
        Ok(Some(match decode(record)? {
            ProxyRecord::Proxy(slots) => Object::Proxy(self.validate_proxy_slots(slots)?.kind),
            ProxyRecord::Revoker(slot) => {
                if let RevokerSlot::Active(proxy) = slot {
                    self.live_proxy_slots(proxy.into())?;
                }
                Object::ProxyRevoker
            }
        }))
    }

    // Select exotic dispatch without decoding slots or observing revoked state.
    pub(crate) fn proxy_brand(&mut self, id: ObjectId) -> Result<Option<ObjectKind>, StoreError> {
        if !self.script_profile().has_proxy() {
            return Ok(None);
        }
        if id.nonzero().is_none() {
            return Err(corrupt("zero object identity"));
        }
        let mut brand = None;
        let read = self.group.read_bounded_with_probe(
            &object_key(id, 1),
            MAX_RECORD_BYTES,
            &mut |point| {
                brand = match point.byte(0)? {
                    Some(PROXY_TAG) => Some(ObjectKind::Proxy),
                    Some(REVOKER_TAG) => Some(ObjectKind::ProxyRevoker),
                    _ => None,
                };
                Ok(false)
            },
        )?;
        match read {
            PrecopyRead::Refused => Ok(brand),
            PrecopyRead::Missing => Err(corrupt("missing object record")),
            PrecopyRead::Present(_) => Err(corrupt("unexpected object header body from tag probe")),
        }
    }

    pub(crate) fn proxy_role(&mut self, id: ObjectId) -> Result<Option<ProxyKind>, StoreError> {
        if !self.script_profile().has_proxy() {
            return Ok(None);
        }
        Ok(match self.raw_object(id)? {
            Object::Proxy(kind) => Some(kind),
            _ => None,
        })
    }

    pub(crate) fn proxy_slots(&mut self, id: ObjectId) -> Result<ProxySlots<Value>, StoreError> {
        self.check_proxy_profile()?;
        if id.nonzero().is_none() {
            return Err(corrupt("zero Proxy identity"));
        }
        let record = self.object_header(id, MAX_RECORD_BYTES)?;
        match decode(&record)? {
            ProxyRecord::Proxy(slots) => self.validate_proxy_slots(slots),
            ProxyRecord::Revoker(_) => Err(corrupt("object is not a Proxy")),
        }
    }

    fn live_proxy_slots(&mut self, id: ObjectId) -> Result<ProxySlots<Value>, StoreError> {
        let slots = self.proxy_slots(id)?;
        if matches!(slots.links, ProxyLinks::Revoked) {
            return Err(corrupt("active revoker refers to a revoked Proxy"));
        }
        Ok(slots)
    }

    pub(crate) fn create_proxy(
        &mut self,
        target: &Value,
        handler: &Value,
        kind: ProxyKind,
    ) -> Result<ObjectId, StoreError> {
        self.check_proxy_profile()?;
        let slots = ProxySlots {
            kind,
            links: ProxyLinks::Live {
                target: reference_for_value(target)?,
                handler: reference_for_value(handler)?,
            },
        };
        self.validate_proxy_slots(slots.clone())?;
        self.allocate_object_record(encode(&ProxyRecord::Proxy(slots))?, |_| Ok(Vec::new()))
    }

    pub(crate) fn create_proxy_revoker<E: From<StoreError>>(
        &mut self,
        proxy: ObjectId,
        mut before_property: impl FnMut() -> Result<(), E>,
    ) -> Result<ObjectId, E> {
        let identity = proxy
            .nonzero()
            .ok_or_else(|| corrupt("zero Proxy identity"))?;
        self.live_proxy_slots(proxy)?;
        let profile = self.script_profile();
        let prototype = Value::Native(intrinsic_reference(profile, "Function.prototype")?);
        let record = encode(&ProxyRecord::Revoker(RevokerSlot::Active(identity)))?;
        self.allocate_object_record(record, |id| {
            let length_key = property_key(id, &"length".encode_utf16().collect::<Vec<_>>());
            let name_key = property_key(id, &"name".encode_utf16().collect::<Vec<_>>());
            let mut changes = Vec::new();
            initial_index(id, &[length_key.clone(), name_key.clone()], &mut changes);
            for (key, value) in [
                (length_key, Value::Number(0.0)),
                (name_key, Value::String(Vec::new())),
            ] {
                before_property()?;
                push_own_property(
                    profile,
                    &mut changes,
                    key,
                    OwnProperty::encode_data(&value, false, false, true),
                    false,
                );
            }
            changes.push(prototype_override_change(id, &prototype));
            Ok(changes)
        })
    }

    pub(crate) fn proxy_revoker_slot(
        &mut self,
        id: ObjectId,
    ) -> Result<RevokerSlot<ObjectId>, StoreError> {
        self.check_proxy_profile()?;
        if id.nonzero().is_none() {
            return Err(corrupt("zero revoker identity"));
        }
        let record = self.object_header(id, MAX_REVOKER_BYTES)?;
        match decode(&record)? {
            ProxyRecord::Revoker(RevokerSlot::Active(id)) => Ok(RevokerSlot::Active(id.into())),
            ProxyRecord::Revoker(RevokerSlot::Inactive) => Ok(RevokerSlot::Inactive),
            ProxyRecord::Proxy(_) => Err(corrupt("object is not a Proxy revoker")),
        }
    }

    #[cfg(test)]
    pub(crate) fn revoke_proxy(&mut self, id: ObjectId) -> Result<(), StoreError> {
        self.revoke_proxy_with(id, || Ok(()))
    }

    pub(crate) fn revoke_proxy_with<E: From<StoreError>>(
        &mut self,
        id: ObjectId,
        before_active: impl FnOnce() -> Result<(), E>,
    ) -> Result<(), E> {
        let slot = self.proxy_revoker_slot(id)?;
        let Some(plan) = revoke(&slot, |proxy| {
            before_active()?;
            Ok::<_, E>(self.live_proxy_slots(*proxy)?)
        })?
        else {
            return Ok(());
        };
        self.stage(&[
            Change::Put(
                object_key(*plan.proxy, 1),
                encode(&ProxyRecord::Proxy(ProxySlots {
                    kind: plan.proxy_slots.kind,
                    links: ProxyLinks::Revoked,
                }))?,
            ),
            Change::Put(
                object_key(id, 1),
                encode(&ProxyRecord::Revoker(RevokerSlot::Inactive))?,
            ),
        ])?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        heap::{test_trace::Traced, OwnKey},
        store::{MemoryStore, NextHead, Publication, Store, StoreErrorKind, PROXY_FORMAT},
    };

    fn publish(group: impl StoreGroup, revision: &str) {
        assert!(matches!(
            group.commit(
                NextHead {
                    revision: revision.into(),
                    format_version: PROXY_FORMAT.into(),
                    consumer: vec![],
                },
                &[],
            ),
            Publication::Committed(_)
        ));
    }

    #[test]
    fn paired_revocation_survives_discard_retry_and_reopen() {
        let store = MemoryStore::new();
        let mut group = store.begin(None).unwrap();
        crate::vm::create_proxy_compartment(&mut group, 1, &[]).unwrap();
        group.begin_delivery().unwrap();
        let mut heap = Heap::new(&mut group);
        let handler = heap.allocate(ObjectKind::Ordinary).unwrap();
        let proxy = heap
            .create_proxy(
                &Value::Native(Native::Map),
                &Value::Object(handler),
                ProxyKind::Constructor,
            )
            .unwrap();
        let revoker = heap
            .create_proxy_revoker::<StoreError>(proxy, || Ok(()))
            .unwrap();
        assert_eq!(heap.own_key_count(proxy).unwrap(), 0);
        assert_eq!(heap.kind(revoker).unwrap(), ObjectKind::ProxyRevoker);
        let string_key = |key: &str| OwnKey::String(key.encode_utf16().collect());
        assert_eq!(
            heap.own_keys(revoker, 2).unwrap(),
            Some(vec![string_key("length"), string_key("name")])
        );
        let revoker_prototype = heap.prototype_override(revoker).unwrap();
        assert_eq!(
            revoker_prototype,
            Some(Value::Native(
                intrinsic_reference(ScriptProfile::Proxy62, "Function.prototype").unwrap()
            ))
        );
        assert_eq!(
            group
                .read_bounded(&object_key(proxy, 1), MAX_RECORD_BYTES)
                .unwrap()
                .unwrap(),
            [
                &[PROXY_TAG, 2, 1, 5, 7, 17, b'M', b'a', b'p', 9, 6][..],
                &handler.to_bytes()
            ]
            .concat(),
        );
        group.finish_delivery().unwrap();
        publish(group, "live-proxy");

        let head = store.snapshot().unwrap().unwrap();
        let mut group = Traced::new(store.begin(Some(&head.revision)).unwrap());
        group.begin_delivery().unwrap();
        let stopped = corrupt("stop before active revocation");
        let mut heap = Heap::new(&mut group);
        assert_eq!(
            heap.revoke_proxy_with(revoker, || Err(stopped.clone()))
                .unwrap_err()
                .diagnostic,
            stopped.diagnostic,
        );
        assert_eq!(group.reads, [(object_key(revoker, 1), MAX_REVOKER_BYTES)]);
        assert!(group.writes.is_empty());
        Heap::new(&mut group).revoke_proxy(revoker).unwrap();
        assert_eq!(
            group.writes,
            [vec![
                Change::Put(object_key(proxy, 1), vec![PROXY_TAG, 2, 0]),
                Change::Put(object_key(revoker, 1), vec![REVOKER_TAG, 0]),
            ]]
        );
        group.discard_delivery().unwrap();
        group.begin_delivery().unwrap();
        let mut heap = Heap::new(&mut group);
        assert_eq!(
            heap.proxy_revoker_slot(revoker).unwrap(),
            RevokerSlot::Active(proxy)
        );
        assert!(matches!(
            heap.proxy_slots(proxy).unwrap().links,
            ProxyLinks::Live { .. }
        ));
        heap.revoke_proxy(revoker).unwrap();
        group.finish_delivery().unwrap();
        publish(group, "revoked-proxy");

        let head = store.snapshot().unwrap().unwrap();
        let mut group = Traced::new(store.begin(Some(&head.revision)).unwrap());
        group.begin_delivery().unwrap();
        let mut heap = Heap::new(&mut group);
        assert_eq!(
            heap.proxy_role(proxy).unwrap(),
            Some(ProxyKind::Constructor)
        );
        assert_eq!(heap.proxy_slots(proxy).unwrap().links, ProxyLinks::Revoked);
        assert_eq!(heap.prototype_override(revoker).unwrap(), revoker_prototype);
        group.reset();
        Heap::new(&mut group).revoke_proxy(revoker).unwrap();
        assert_eq!(group.reads, [(object_key(revoker, 1), MAX_REVOKER_BYTES)]);
        assert!(group.writes.is_empty());
    }

    #[test]
    fn immediate_references_require_admitted_identity_authority_and_role() {
        use crate::heap::promise::endowment_home_key;

        let store = MemoryStore::new();
        let mut group = store.begin(None).unwrap();
        crate::vm::create_proxy_compartment(&mut group, 1, &[]).unwrap();
        group.begin_delivery().unwrap();
        let mut heap = Heap::new(&mut group);
        let ordinary = heap.allocate(ObjectKind::Ordinary).unwrap();
        let endowment = heap.allocate(ObjectKind::Function).unwrap();
        let value = Value::Object(ordinary);
        let native = Value::Native(Native::ByteOut {
            identity: endowment,
            tag: 0,
        });
        assert!(heap
            .create_proxy(&native, &value, ProxyKind::Callable)
            .is_err());
        assert!(heap
            .create_proxy(&value, &value, ProxyKind::Callable)
            .is_err());
        assert!(heap
            .create_proxy(&Value::Undefined, &value, ProxyKind::NonCallable)
            .is_err());
        heap.stage(&[Change::Put(
            endowment_home_key(endowment, 0),
            1u64.to_be_bytes().to_vec(),
        )])
        .unwrap();
        let proxy = heap
            .create_proxy(&native, &value, ProxyKind::Callable)
            .unwrap();
        let outer = heap
            .create_proxy(&Value::Object(proxy), &value, ProxyKind::Callable)
            .unwrap();
        assert_eq!(
            heap.proxy_slots(proxy).unwrap().links,
            ProxyLinks::Live {
                target: native,
                handler: value
            },
        );

        let wrong_tag = encode(&ProxyRecord::Proxy(ProxySlots {
            kind: ProxyKind::Callable,
            links: ProxyLinks::Live {
                target: ObjectReference::ByteOut {
                    identity: endowment.nonzero().unwrap(),
                    tag: 1,
                },
                handler: ObjectReference::Heap(ordinary.nonzero().unwrap()),
            },
        }))
        .unwrap();
        heap.stage(&[Change::Put(object_key(proxy, 1), wrong_tag)])
            .unwrap();
        assert_eq!(heap.kind(proxy).unwrap_err().kind, StoreErrorKind::Corrupt);
        assert_eq!(heap.kind(outer).unwrap(), ObjectKind::Proxy);
        assert_eq!(heap.proxy_role(proxy).unwrap(), Some(ProxyKind::Callable));

        let invalid_link = encode(&ProxyRecord::Revoker(RevokerSlot::Active(
            ordinary.nonzero().unwrap(),
        )))
        .unwrap();
        heap.stage(&[Change::Put(object_key(outer, 1), invalid_link)])
            .unwrap();
        assert_eq!(heap.kind(outer).unwrap_err().kind, StoreErrorKind::Corrupt);
        assert_eq!(
            heap.revoke_proxy(outer).unwrap_err().kind,
            StoreErrorKind::Corrupt
        );
    }

    #[test]
    fn brand_probe_selects_family_before_decoding_the_header() {
        let store = MemoryStore::new();
        let mut group = store.begin(None).unwrap();
        crate::vm::create_proxy_compartment(&mut group, 1, &[]).unwrap();
        let mut group = Traced::new(group);
        group.begin_delivery().unwrap();
        let id = Heap::new(&mut group)
            .allocate(ObjectKind::Ordinary)
            .unwrap();
        for (tag, kind, bound) in [
            (PROXY_TAG, ObjectKind::Proxy, MAX_RECORD_BYTES),
            (REVOKER_TAG, ObjectKind::ProxyRevoker, MAX_REVOKER_BYTES),
        ] {
            let key = object_key(id, 1);
            group
                .stage(&[Change::Put(key.clone(), vec![tag])], &[])
                .unwrap();
            group.reset();
            assert_eq!(Heap::new(&mut group).proxy_brand(id).unwrap(), Some(kind));
            assert_eq!(group.reads, [(key.clone(), MAX_RECORD_BYTES)]);
            group.reset();
            let mut heap = Heap::new(&mut group);
            let error = match kind {
                ObjectKind::Proxy => heap.proxy_slots(id).unwrap_err(),
                ObjectKind::ProxyRevoker => heap.proxy_revoker_slot(id).unwrap_err(),
                _ => unreachable!(),
            };
            assert_eq!(error.kind, StoreErrorKind::Corrupt);
            assert_eq!(group.reads, [(key, bound)]);
        }
    }

    #[test]
    fn predecessor_rejects_new_tags_with_frozen_header_bound() {
        let store = MemoryStore::new();
        let mut group = store.begin(None).unwrap();
        crate::vm::create_json_compartment(&mut group, 1, &[]).unwrap();
        let mut group = Traced::new(group);
        group.begin_delivery().unwrap();
        let mut heap = Heap::new(&mut group);
        let id = heap.allocate(ObjectKind::Ordinary).unwrap();
        let value = Value::Object(id);
        assert!(heap
            .create_proxy(&value, &value, ProxyKind::NonCallable)
            .is_err());
        for header in [vec![PROXY_TAG, 0, 0], vec![REVOKER_TAG, 0]] {
            group
                .stage(&[Change::Put(object_key(id, 1), header)], &[])
                .unwrap();
            group.reset();
            assert_eq!(
                Heap::new(&mut group).kind(id).unwrap_err().kind,
                StoreErrorKind::Corrupt
            );
            assert_eq!(group.reads, [(object_key(id, 1), 25)]);
        }
    }
}
