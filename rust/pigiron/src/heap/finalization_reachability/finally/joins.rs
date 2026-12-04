//! Indexed owner and companion checks for one observed inventory.

use core::ops::Bound;
use std::collections::{btree_map::Entry, BTreeMap, BTreeSet};

use pigiron_promise_jobs::ValueId;

use super::{
    super::{authority, Identity, PROFILE},
    decode_point, Capture, CaptureKind,
};
use crate::{
    heap::{
        arrow_new_target::is_manifest_constructor, bound_function, compartment, corrupt,
        decode_admitted_object, promise_finally, Native, Object, ObjectId,
        CONSTRUCTIBLE_CLOSURE_TAG,
    },
    store::{PointKey, Space, StoreError},
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum CaptureUse {
    Any,
    Callable,
}

#[derive(Clone, Copy)]
enum ConstructorBrand {
    Constructible,
    PlainFunction,
}

#[derive(Default)]
struct Owner {
    header: bool,
    capture: Option<Capture>,
}

#[derive(Default)]
pub(crate) struct Image {
    owners: BTreeMap<ObjectId, Owner>,
    constructors: BTreeMap<ObjectId, ConstructorBrand>,
    marked_constructors: BTreeSet<ObjectId>,
}

impl Image {
    /// Stage the capture or a fixed-width companion. Value cells are owned by
    /// the Promise image and are queried during verification.
    pub(crate) fn observe(&mut self, key: &PointKey, record: &[u8]) -> Result<bool, StoreError> {
        if let Some(capture) = decode_point(key, record)? {
            let owner = self.owners.entry(capture.owner).or_default();
            if owner.capture.is_some() {
                return Err(corrupt("duplicate Promise finally capture"));
            }
            owner.capture = Some(capture);
            return Ok(true);
        }
        if key.space != Space::Heap {
            return Ok(false);
        }
        match key.key.as_slice() {
            [1, owner @ ..] => self.observe_header(ObjectId::read(owner)?, record),
            [compartment::CONSTRUCTOR, owner @ ..] => {
                let owner = ObjectId::read(owner)?;
                compartment::check_constructor_marker(Some(record), || Ok(true))?;
                if !self.marked_constructors.insert(owner) {
                    return Err(corrupt("duplicate Promise finally constructor marker"));
                }
                Ok(true)
            }
            _ => Ok(false),
        }
    }

    fn observe_header(&mut self, owner: ObjectId, record: &[u8]) -> Result<bool, StoreError> {
        if !matches!(
            record.first(),
            Some(
                &promise_finally::OBJECT_TAG
                    | &4
                    | &CONSTRUCTIBLE_CLOSURE_TAG
                    | &bound_function::OBJECT_TAG
                    | &pigiron_proxy_record::PROXY_TAG
            )
        ) {
            return Ok(false);
        }
        let brand = match decode_admitted_object(record, PROFILE)? {
            Object::PromiseFinallyFunction => {
                if self.constructors.contains_key(&owner) {
                    return Err(corrupt("duplicate Promise finally owner header"));
                }
                let group = self.owners.entry(owner).or_default();
                if group.header {
                    return Err(corrupt("duplicate Promise finally owner header"));
                }
                group.header = true;
                return Ok(true);
            }
            Object::Function => ConstructorBrand::PlainFunction,
            Object::ConstructibleClosure
            | Object::BoundFunction {
                constructible: true,
            } => ConstructorBrand::Constructible,
            Object::Proxy(kind) if kind.is_constructible() => ConstructorBrand::Constructible,
            _ => return Ok(false),
        };
        if self.owners.get(&owner).is_some_and(|group| group.header) {
            return Err(corrupt("duplicate Promise finally constructor header"));
        }
        match self.constructors.entry(owner) {
            Entry::Vacant(entry) => {
                entry.insert(brand);
            }
            Entry::Occupied(_) => {
                return Err(corrupt("duplicate Promise finally constructor header"))
            }
        }
        Ok(true)
    }

    /// Return the next owner with either a header or capture. The projection
    /// only enumerates this index once it finishes staging the bound source.
    pub(crate) fn next_key(&self, after: Option<ObjectId>) -> Option<ObjectId> {
        let start = after.map_or(Bound::Unbounded, Bound::Excluded);
        self.owners
            .range((start, Bound::Unbounded))
            .next()
            .map(|(&key, _)| key)
    }

    /// Check one owner in a fixed number of probes. The value resolver must
    /// check issuance, exact cell role and attached callability metadata in
    /// the Promise image bound to the same source.
    pub(crate) fn verify(
        &self,
        owner: ObjectId,
        authority: &authority::Image,
        mut resolve_value: impl FnMut(u64, CaptureUse) -> Result<Option<Identity>, StoreError>,
    ) -> Result<Capture, StoreError> {
        let Some(Owner {
            header: true,
            capture: Some(capture),
        }) = self.owners.get(&owner)
        else {
            return Err(corrupt("missing Promise finally owner header or capture"));
        };
        authority.require_compartment(capture.home)?;
        let mut value = |id: ValueId, usage| {
            let value = resolve_value(id.0, usage)?;
            if let Some(Identity::ByteOut {
                authority: identity,
                operation,
            }) = value
            {
                authority.require_endowment(identity, operation)?;
            }
            Ok::<_, StoreError>(value)
        };
        match capture.kind {
            CaptureKind::Wrapper {
                callback,
                constructor,
                ..
            } => {
                let callback = value(callback, CaptureUse::Callable)?;
                let callable = match callback {
                    // The resolver checks the exact object header and its
                    // additional native callable roles.
                    Some(Identity::Object(_) | Identity::ByteOut { .. }) => true,
                    Some(Identity::Intrinsic(identity)) => {
                        Native::from_manifest_id(identity).is_callable(PROFILE)
                    }
                    _ => false,
                };
                if !callable {
                    return Err(corrupt("Promise finally callback is not callable"));
                }
                let constructor = value(constructor, CaptureUse::Any)?;
                if !self.is_constructor(constructor) {
                    return Err(corrupt(
                        "Promise finally species value is not constructible",
                    ));
                }
            }
            CaptureKind::Continuation { original, .. } => {
                value(original, CaptureUse::Any)?;
            }
        }
        Ok(*capture)
    }

    fn is_constructor(&self, value: Option<Identity>) -> bool {
        match value {
            Some(Identity::Object(id)) => match self.constructors.get(&id) {
                Some(ConstructorBrand::Constructible) => true,
                Some(ConstructorBrand::PlainFunction) => self.marked_constructors.contains(&id),
                None => false,
            },
            Some(Identity::Intrinsic(identity)) => {
                is_manifest_constructor(Native::from_manifest_id(identity), PROFILE)
            }
            _ => false,
        }
    }
}
