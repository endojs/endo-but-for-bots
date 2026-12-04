//! Local native-68 class roles. These records carry candidate relationships.
//! The projection must verify the Code plan, lifecycle, owned companions,
//! receiver identities and suspension locations before following their edges.

use pigiron_promise_jobs::ContinuationId;

use crate::{
    heap::{
        classes::{
            decode_class_field_key, ClassBuilder, ClassBuilderOwner, ClassConstructor, ClassMember,
            CLASS_BUILDER_OWNER_PREFIX, CLASS_BUILDER_PREFIX, CLASS_CONSTRUCTOR_PREFIX,
            CLASS_ELEMENT_ARROW_PREFIX, CLASS_FIELD_KEY_PREFIX, CLASS_MEMBER_PREFIX,
        },
        continuation::SuspensionId,
        corrupt,
        derived::{SavedHeritage, DERIVED_HERITAGE_OWNER_PREFIX, DERIVED_HERITAGE_PREFIX},
        private_classes::{
            decode_private_class_method_key, decode_private_class_scope_key,
            decode_private_element_key, PrivateClassScope, PrivateElement,
            PRIVATE_CLASS_METHOD_PREFIX, PRIVATE_CLASS_SCOPE_PREFIX, PRIVATE_ELEMENT_PREFIX,
        },
        u32_record, ObjectId, Value,
    },
    store::{PointKey, Space, StoreError},
};

use super::{Identity, PROFILE};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct FrameSlot {
    pub(super) suspension: SuspensionId,
    pub(super) slot: u32,
}

impl FrameSlot {
    fn decode(record: &[u8]) -> Result<Self, StoreError> {
        let owner = ClassBuilderOwner::decode(record)?;
        let suspension = match owner.kind {
            0 => SuspensionId::Async(ContinuationId(owner.id)),
            1 => SuspensionId::Generator(ObjectId::from_bytes(owner.id.to_be_bytes())),
            2 => SuspensionId::AsyncGenerator(ContinuationId(owner.id)),
            _ => unreachable!("decoded class builder owner kind"),
        };
        Ok(Self {
            suspension,
            slot: owner.slot,
        })
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) enum FieldKey {
    String(Vec<u16>),
    Symbol(Identity),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum PrivateSlot {
    Field(Option<Identity>),
    Method,
    Accessor,
}

#[derive(Debug, Eq, PartialEq)]
pub(super) enum Role {
    Constructor {
        owner: ObjectId,
        class: ClassConstructor,
    },
    Member {
        owner: ObjectId,
        member: ClassMember,
    },
    Builder {
        owner: FrameSlot,
        builder: ClassBuilder,
    },
    // Reverse indexes name a slot for verification. They confer no roots.
    BuilderOwner {
        constructor: ObjectId,
        owner: FrameSlot,
    },
    Heritage {
        owner: FrameSlot,
        scope: ObjectId,
        opener: u32,
    },
    HeritageOwner {
        scope: ObjectId,
        owner: FrameSlot,
    },
    FieldKey {
        constructor: ObjectId,
        offset: u32,
        key: FieldKey,
    },
    ElementArrow {
        owner: ObjectId,
        constructor: ObjectId,
    },
    PrivateScope {
        scope: ObjectId,
        authority: PrivateClassScope,
    },
    PrivateMethod {
        scope: ObjectId,
        offset: u32,
        callable: ObjectId,
    },
    // The receiver owns the installed element. A scope does not retain all
    // the objects that happen to have private elements declared by that scope.
    PrivateElement {
        receiver: Identity,
        scope: ObjectId,
        ordinal: u32,
        element: PrivateSlot,
    },
}

fn preceding(
    pointed_to: ObjectId,
    owner: ObjectId,
    reason: &'static str,
) -> Result<(), StoreError> {
    if pointed_to >= owner {
        return Err(corrupt(reason));
    }
    Ok(())
}

fn required_identity(value: Value, reason: &'static str) -> Result<Identity, StoreError> {
    Identity::from_value(value)?.ok_or_else(|| corrupt(reason))
}

fn field_key(address: &[u8], record: &[u8]) -> Result<Role, StoreError> {
    let (constructor, offset) = address
        .split_at_checked(8)
        .ok_or_else(|| corrupt("short class field key address"))?;
    let constructor = ObjectId::read(constructor)?;
    let offset = u32_record(offset)?;
    let key = match decode_class_field_key(record, PROFILE)? {
        Value::String(name) => FieldKey::String(name),
        symbol => FieldKey::Symbol(required_identity(
            symbol,
            "class field Symbol has no identity",
        )?),
    };
    Ok(Role::FieldKey {
        constructor,
        offset,
        key,
    })
}

fn private_element(address: &[u8], record: &[u8]) -> Result<Role, StoreError> {
    let (receiver, scope, ordinal) = decode_private_element_key(address, PROFILE)?;
    let receiver = required_identity(receiver, "private element receiver has no identity")?;
    let element = match PrivateElement::decode(record, PROFILE)? {
        PrivateElement::Field(value) => PrivateSlot::Field(Identity::from_value(value)?),
        PrivateElement::Method => PrivateSlot::Method,
        PrivateElement::Accessor => PrivateSlot::Accessor,
    };
    Ok(Role::PrivateElement {
        receiver,
        scope,
        ordinal,
        element,
    })
}

pub(super) fn decode_point(key: &PointKey, record: &[u8]) -> Result<Option<Role>, StoreError> {
    if key.space != Space::Execution {
        return Ok(None);
    }
    let address = key.key.as_slice();
    let role = if let Some(owner) = address.strip_prefix(CLASS_CONSTRUCTOR_PREFIX) {
        let owner = ObjectId::read(owner)?;
        let class = ClassConstructor::decode(record)?;
        preceding(
            class.prototype,
            owner,
            "invalid class prototype allocation order",
        )?;
        preceding(class.scope, owner, "invalid class scope allocation order")?;
        Role::Constructor { owner, class }
    } else if let Some(owner) = address.strip_prefix(CLASS_MEMBER_PREFIX) {
        let owner = ObjectId::read(owner)?;
        let member = ClassMember::decode(record)?;
        preceding(
            member.constructor,
            owner,
            "invalid class member allocation order",
        )?;
        Role::Member { owner, member }
    } else if let Some(owner) = address.strip_prefix(CLASS_BUILDER_PREFIX) {
        Role::Builder {
            owner: FrameSlot::decode(owner)?,
            builder: ClassBuilder::decode(record)?,
        }
    } else if let Some(constructor) = address.strip_prefix(CLASS_BUILDER_OWNER_PREFIX) {
        Role::BuilderOwner {
            constructor: ObjectId::read(constructor)?,
            owner: FrameSlot::decode(record)?,
        }
    } else if let Some(owner) = address.strip_prefix(DERIVED_HERITAGE_PREFIX) {
        let heritage = SavedHeritage::decode(record)?;
        Role::Heritage {
            owner: FrameSlot::decode(owner)?,
            scope: heritage.scope,
            opener: heritage.opener,
        }
    } else if let Some(scope) = address.strip_prefix(DERIVED_HERITAGE_OWNER_PREFIX) {
        Role::HeritageOwner {
            scope: ObjectId::read(scope)?,
            owner: FrameSlot::decode(record)?,
        }
    } else if let Some(address) = address.strip_prefix(CLASS_FIELD_KEY_PREFIX) {
        field_key(address, record)?
    } else if let Some(owner) = address.strip_prefix(CLASS_ELEMENT_ARROW_PREFIX) {
        let owner = ObjectId::read(owner)?;
        let constructor = ObjectId::read(record)?;
        preceding(
            constructor,
            owner,
            "invalid class element arrow allocation order",
        )?;
        Role::ElementArrow { owner, constructor }
    } else if let Some(scope) = address.strip_prefix(PRIVATE_CLASS_SCOPE_PREFIX) {
        let scope = decode_private_class_scope_key(scope)?;
        let authority = PrivateClassScope::decode(record)?;
        preceding(
            scope,
            authority.constructor,
            "invalid private class scope allocation order",
        )?;
        Role::PrivateScope { scope, authority }
    } else if let Some(address) = address.strip_prefix(PRIVATE_CLASS_METHOD_PREFIX) {
        let (scope, offset) = decode_private_class_method_key(address)?;
        let callable = ObjectId::read(record)?;
        preceding(
            scope,
            callable,
            "invalid private class method allocation order",
        )?;
        Role::PrivateMethod {
            scope,
            offset,
            callable,
        }
    } else if let Some(address) = address.strip_prefix(PRIVATE_ELEMENT_PREFIX) {
        private_element(address, record)?
    } else {
        return Ok(None);
    };
    Ok(Some(role))
}

#[cfg(test)]
mod tests;
