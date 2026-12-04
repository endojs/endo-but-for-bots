//! Execution state owned by a synchronous generator reached through a staged weak entry.

use crate::{
    heap::{
        continuation::{self, FrameLayout, GeneratorHeader, SuspensionId},
        promise::MAX_VALUE_BYTES,
        property::PROTOTYPE_PREFIX,
        GeneratorStatus,
    },
    vm::{
        closures::{closure_key, Closure, MAX_CLOSURE_BYTES},
        verified_generator_site,
    },
};

use super::{
    corrupt, decode_value_for_profile, object_key, ObjectId, PointKey, Proof, Reference,
    StoreError, Value,
};

impl<'a, R, L> Proof<'a, R, L>
where
    R: FnMut(&PointKey, usize) -> Result<Option<Vec<u8>>, StoreError>,
    L: FnMut(&PointKey) -> Result<Option<usize>, StoreError>,
{
    pub(super) fn frame_closure(&mut self, layout: FrameLayout) -> Result<Closure, StoreError> {
        let closure =
            Closure::decode(&self.require(&closure_key(layout.callee), MAX_CLOSURE_BYTES)?)?;
        if closure.code != layout.artifact
            || closure.function != layout.function
            || closure.compartment != layout.home.0
            || closure.global != layout.global
            || self.compartment(layout.home.0)? != layout.global
        {
            return Err(corrupt(
                "suspended frame disagrees with its defining closure",
            ));
        }
        self.check_grant(layout.home.0, layout.global, layout.artifact)?;
        self.pending.push(Reference::Object(layout.callee));
        Ok(closure)
    }

    pub(super) fn generator_prototype(&mut self, id: ObjectId) -> Result<(), StoreError> {
        use crate::heap::{
            value::{is_manifest_native_reference, MAX_REFERENCE_BYTES},
            Native,
        };
        let raw = self.require(&object_key(id, PROTOTYPE_PREFIX), MAX_REFERENCE_BYTES)?;
        let prototype = decode_value_for_profile(&raw, self.profile)?;
        let valid = match &prototype {
            Value::Object(parent) => *parent != id,
            Value::Native(Native::ByteOut { identity, .. }) => *identity != id,
            Value::Native(_) => is_manifest_native_reference(&raw),
            Value::Null => true,
            _ => false,
        };
        if !valid {
            return Err(corrupt("invalid weak reference generator prototype"));
        }
        self.pending.extend(Reference::from_value(prototype));
        Ok(())
    }

    pub(super) fn generator_slots(
        &mut self,
        id: ObjectId,
        status: GeneratorStatus,
    ) -> Result<(), StoreError> {
        let frame_key = continuation::generator_key(b"frame/", id, None);
        let delegate_key = continuation::generator_key(b"delegate/", id, None);
        self.generator_prototype(id)?;
        if status == GeneratorStatus::Completed {
            if (self.length)(&frame_key)?.is_some() || (self.length)(&delegate_key)?.is_some() {
                return Err(corrupt("completed generator retains activation records"));
            }
            return Ok(());
        }
        let classes = self.profile.supports_base_classes();
        let raw = self.require(
            &frame_key,
            continuation::GENERATOR_HEADER_BYTES + 4 * usize::from(classes),
        )?;
        let header = GeneratorHeader::decode(&raw, classes)?;
        let program = self.program(header.artifact)?;
        let (site, delegated) =
            verified_generator_site(&program, header.function as usize, header.offset, status)
                .ok_or_else(|| corrupt("invalid weak reference generator suspension site"))?;
        let layout = header.layout(site.operand_count, site.saved_completion_count)?;
        self.suspended_frame_slots(SuspensionId::Generator(id), layout, &site)?;
        if delegated {
            let bytes = self.require(&delegate_key, 4 + 2 * MAX_VALUE_BYTES)?;
            let (iterator, next) = continuation::generator_delegate_payload(&bytes)?;
            let iterator_value = decode_value_for_profile(iterator, self.profile)?;
            if !matches!(iterator_value, Value::Object(_) | Value::Native(_)) {
                return Err(corrupt(
                    "invalid weak reference generator delegate iterator",
                ));
            }
            continuation::check_delegate_value_encoding(&iterator_value, iterator)?;
            let next_value = decode_value_for_profile(next, self.profile)?;
            continuation::check_delegate_value_encoding(&next_value, next)?;
            self.pending.extend(Reference::from_value(iterator_value));
            self.pending.extend(Reference::from_value(next_value));
        } else if (self.length)(&delegate_key)?.is_some() {
            return Err(corrupt("unexpected weak reference generator delegate"));
        }
        Ok(())
    }
}
