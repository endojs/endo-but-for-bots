//! Cross-record proofs for an explicit transfer of private class state.

use super::{check_object, record, Points};
use crate::{
    compiler::{ClassElementPlan, ScriptProfile, ScriptProgram},
    heap::{
        classes::{class_member_key, ClassConstructor, ClassLifecycle, ClassMember},
        corrupt, encode_value,
        for_in::validate_transfer_object,
        private_classes::{
            decode_private_class_method_key, decode_private_class_scope_key,
            decode_private_element_key, PrivateClassScope, PrivateElement,
            PRIVATE_CLASS_METHOD_PREFIX, PRIVATE_CLASS_SCOPE_PREFIX, PRIVATE_ELEMENT_PREFIX,
        },
        Native, ObjectId, Value,
    },
    store::{PointKey, Space, StoreError},
};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Field,
    Method,
    Accessor,
}

/// Encoded object identities compare by bytes, including shared Native receivers.
type Stamps = BTreeMap<Vec<u8>, BTreeMap<u32, Kind>>;

#[derive(Default)]
struct ScopeRecords {
    authority: Option<PrivateClassScope>,
    /// Each method was checked against its reverse ClassMember association at ingestion.
    methods: BTreeMap<u32, ObjectId>,
    receivers: Stamps,
}

#[derive(Default)]
pub(super) struct PrivateRecords(BTreeMap<ObjectId, ScopeRecords>);

pub(in crate::heap) fn validate_private_guest_value(
    points: &Points,
    value: &Value,
    profile: ScriptProfile,
    frontier: u64,
) -> Result<(), StoreError> {
    if let Value::Object(id) = value {
        check_object(*id, frontier)?;
        let metadata = record(points, crate::heap::object_key(*id, 1))?;
        if metadata.len() > super::super::transfer_header_bound(profile)
            || matches!(
                crate::heap::Object::decode(metadata, true, profile)?,
                crate::heap::Object::DerivedScope
            )
        {
            return Err(corrupt("invalid private guest object reference"));
        }
        return Ok(());
    }
    if let Value::Native(Native::ByteOut { identity, .. }) = value {
        check_object(*identity, frontier)?;
    }
    validate_transfer_object(points, value, profile)
}

impl PrivateRecords {
    pub(super) fn observe(
        &mut self,
        points: &Points,
        key: &PointKey,
        data: &[u8],
        profile: ScriptProfile,
        frontier: u64,
    ) -> Result<(), StoreError> {
        let key_bytes = key.key.as_slice();
        if !key_bytes.starts_with(b"script-private-class-")
            && !key_bytes.starts_with(b"script-private-element")
        {
            return Ok(());
        }
        if !profile.supports_private_class_elements() || key.space != Space::Execution {
            return Err(corrupt("unavailable private class transfer point"));
        }
        if let Some(suffix) = key_bytes.strip_prefix(PRIVATE_CLASS_SCOPE_PREFIX) {
            let scope = decode_private_class_scope_key(suffix)?;
            let link = PrivateClassScope::decode(data)?;
            self.0.entry(scope).or_default().authority = Some(link);
        } else if let Some(suffix) = key_bytes.strip_prefix(PRIVATE_CLASS_METHOD_PREFIX) {
            let (scope, offset) = decode_private_class_method_key(suffix)?;
            let callable = ObjectId::read(data)?;
            let member = ClassMember::decode(record(points, class_member_key(callable))?)?;
            if member.offset != offset {
                return Err(corrupt("private method link selects a different site"));
            }
            self.0
                .entry(scope)
                .or_default()
                .methods
                .insert(offset, member.constructor);
        } else if let Some(suffix) = key_bytes.strip_prefix(PRIVATE_ELEMENT_PREFIX) {
            let (receiver, scope, ordinal) = decode_private_element_key(suffix, profile)?;
            let validate =
                |value: &Value| validate_private_guest_value(points, value, profile, frontier);
            validate(&receiver)?;
            let kind = match PrivateElement::decode(data, profile)? {
                PrivateElement::Field(value) => {
                    validate(&value)?;
                    Kind::Field
                }
                PrivateElement::Method => Kind::Method,
                PrivateElement::Accessor => Kind::Accessor,
            };
            self.0
                .entry(scope)
                .or_default()
                .receivers
                .entry(encode_value(&receiver))
                .or_default()
                .insert(ordinal, kind);
        } else {
            return Err(corrupt("unknown private class transfer point"));
        }
        Ok(())
    }

    pub(super) fn validate_class(
        &mut self,
        (id, class): (ObjectId, &ClassConstructor),
        program: &ScriptProgram,
        plan: &ClassElementPlan,
        progress: Option<u32>,
        members: Option<&BTreeSet<u32>>,
    ) -> Result<(), StoreError> {
        if plan.private_declarations.is_empty() {
            return Ok(());
        }
        let ScopeRecords {
            authority,
            mut methods,
            receivers,
        } = self
            .0
            .remove(&class.scope)
            .ok_or_else(|| corrupt("missing private scope records"))?;
        let link = authority.ok_or_else(|| corrupt("missing private scope authority"))?;
        if link.constructor != id
            || (class.lifecycle == ClassLifecycle::Abandoned)
                == (link.abandonment == PrivateClassScope::ACTIVE)
        {
            return Err(corrupt(
                "private scope authority disagrees with constructor",
            ));
        }
        let count = match class.lifecycle {
            ClassLifecycle::Complete => plan.discovery.len(),
            ClassLifecycle::Building => {
                progress.ok_or_else(|| corrupt("missing private discovery progress"))? as usize
            }
            ClassLifecycle::Abandoned => link.abandonment as usize,
        };
        let committed = plan
            .private_method_prefix(count)
            .ok_or_else(|| corrupt("invalid private discovery progress"))?;
        if class.lifecycle == ClassLifecycle::Abandoned {
            if let Some(&next) = plan.discovery.get(count) {
                let next_offset = program
                    .class_site_offset(class.function as usize, next)
                    .ok_or_else(|| corrupt("missing private abandonment boundary"))?;
                if members
                    .and_then(BTreeSet::last)
                    .is_some_and(|&site| site >= next_offset)
                {
                    return Err(corrupt("class member exceeds private abandonment boundary"));
                }
            }
        }
        for (index, &site) in plan.private_method_halves.iter().enumerate() {
            let offset = program
                .class_site_offset(class.function as usize, site)
                .ok_or_else(|| corrupt("missing verified private method site"))?;
            let expected = index < committed.len();
            if methods.remove(&offset) != expected.then_some(id)
                || members.is_some_and(|sites| sites.contains(&offset)) != expected
            {
                return Err(corrupt(
                    "private method associations disagree with class progress",
                ));
            }
        }
        if !methods.is_empty() {
            return Err(corrupt("orphaned private method site"));
        }
        if class.lifecycle != ClassLifecycle::Complete {
            return if receivers.is_empty() {
                Ok(())
            } else {
                Err(corrupt(
                    "incomplete constructor installed a private element",
                ))
            };
        }
        validate_stamps(id, plan, receivers)
    }

    pub(super) fn finish(&self) -> Result<(), StoreError> {
        if self.0.is_empty() {
            Ok(())
        } else {
            Err(corrupt("private records have no declaring class"))
        }
    }
}

fn validate_stamps(
    constructor: ObjectId,
    plan: &ClassElementPlan,
    receivers: Stamps,
) -> Result<(), StoreError> {
    let constructor_key = encode_value(&Value::Object(constructor));
    let mut fields = [Vec::new(), Vec::new()];
    for (ordinal, declaration) in plan.private_declarations.iter().enumerate() {
        if declaration.field.is_some() {
            fields[usize::from(declaration.is_static)].push(ordinal as u32);
        }
    }
    let mut static_methods = 0;
    for (receiver, elements) in receivers {
        // A replacement receiver can be the constructor itself and carry both sets.
        let mut field_counts = [0, 0];
        let mut methods = [0, 0];
        for (ordinal, actual) in elements {
            let declaration = plan
                .private_declarations
                .get(ordinal as usize)
                .ok_or_else(|| corrupt("undeclared private element ordinal"))?;
            let side = usize::from(declaration.is_static);
            if declaration.is_static && receiver != constructor_key {
                return Err(corrupt("private static element has the wrong receiver"));
            }
            let expected = if declaration.field.is_some() {
                Kind::Field
            } else if declaration.method.is_some() {
                Kind::Method
            } else {
                Kind::Accessor
            };
            if expected != actual {
                return Err(corrupt("private tag disagrees with declaration"));
            }
            if expected == Kind::Field {
                if fields[side].get(field_counts[side]) != Some(&ordinal) {
                    return Err(corrupt("non-prefix private field installation"));
                }
                field_counts[side] += 1;
            } else {
                methods[side] += 1;
            }
        }
        if (methods[0] != 0 || field_counts[0] != 0)
            && methods[0] != plan.instance_private_methods.len()
        {
            return Err(corrupt("incomplete private instance methods"));
        }
        if receiver == constructor_key {
            static_methods = methods[1];
        }
    }
    if static_methods != plan.static_private_methods.len() {
        return Err(corrupt("missing private static method or accessor"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::heap::{object_key, Object};

    #[test]
    fn private_guest_values_exclude_internal_scope_metadata() {
        let id = ObjectId::from_bytes(1u64.to_be_bytes());
        let profile = ScriptProfile::OptionalChainsAndLogicalAssignment;
        for (metadata, admitted) in [(Object::Ordinary, true), (Object::DerivedScope, false)] {
            let points = Points::from([(object_key(id, 1), metadata.encode())]);
            assert_eq!(
                validate_private_guest_value(&points, &Value::Object(id), profile, 1).is_ok(),
                admitted
            );
        }
    }
}
