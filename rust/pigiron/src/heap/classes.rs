//! Class companions, suspension ownership, and public element points.

use crate::{
    compiler::ScriptProfile,
    store::{PointKey, Space, StoreError},
};

use super::{corrupt, decode_value_for_profile, encode_value, ObjectId, Value, MAX_STRING_UNITS};

pub(crate) const CLASS_CONSTRUCTOR_PREFIX: &[u8] = b"script-class-constructor/";
pub(crate) const CLASS_MEMBER_PREFIX: &[u8] = b"script-class-member/";
pub(crate) const CLASS_BUILDER_PREFIX: &[u8] = b"script-class-builder/";
pub(crate) const CLASS_BUILDER_OWNER_PREFIX: &[u8] = b"script-class-builder-owner/";

pub(crate) const CLASS_FIELD_KEY_PREFIX: &[u8] = b"script-class-field-key/";
pub(crate) const CLASS_ELEMENT_ARROW_PREFIX: &[u8] = b"script-class-element-arrow/";
pub(crate) const MAX_CLASS_FIELD_KEY_BYTES: usize = 1 + 2 * MAX_STRING_UNITS;

pub(crate) fn class_field_key(constructor: ObjectId, offset: u32) -> PointKey {
    let mut suffix = [0; 12];
    suffix[..8].copy_from_slice(&constructor.to_bytes());
    suffix[8..].copy_from_slice(&offset.to_be_bytes());
    point(CLASS_FIELD_KEY_PREFIX, &suffix)
}

pub(crate) fn class_element_arrow_key(id: ObjectId) -> PointKey {
    point(CLASS_ELEMENT_ARROW_PREFIX, &id.to_bytes())
}

pub(crate) fn decode_class_field_key(
    bytes: &[u8],
    profile: ScriptProfile,
) -> Result<Value, StoreError> {
    if !profile.supports_public_class_elements() || bytes.len() > MAX_CLASS_FIELD_KEY_BYTES {
        return Err(corrupt("invalid class field key profile or length"));
    }
    let value = decode_value_for_profile(bytes, profile)?;
    if !matches!(
        &value,
        Value::String(_) | Value::Symbol(_) | Value::DynamicSymbol(_)
    ) || encode_value(&value) != bytes
    {
        return Err(corrupt("invalid canonical class field key"));
    }
    Ok(value)
}

fn point(prefix: &[u8], suffix: &[u8]) -> PointKey {
    PointKey {
        space: Space::Execution,
        key: [prefix, suffix].concat(),
    }
}

pub(crate) fn class_constructor_key(id: ObjectId) -> PointKey {
    point(CLASS_CONSTRUCTOR_PREFIX, &id.to_bytes())
}

pub(crate) fn class_member_key(id: ObjectId) -> PointKey {
    point(CLASS_MEMBER_PREFIX, &id.to_bytes())
}

pub(crate) fn class_builder_key(kind: u8, id: u64, slot: u32) -> PointKey {
    point(CLASS_BUILDER_PREFIX, &suspension_fields(kind, id, slot))
}

pub(crate) fn class_builder_owner_key(id: ObjectId) -> PointKey {
    point(CLASS_BUILDER_OWNER_PREFIX, &id.to_bytes())
}

fn suspension_fields(kind: u8, id: u64, slot: u32) -> [u8; 13] {
    let mut bytes = [0; 13];
    bytes[0] = kind;
    bytes[1..9].copy_from_slice(&id.to_be_bytes());
    bytes[9..].copy_from_slice(&slot.to_be_bytes());
    bytes
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum ClassLifecycle {
    Building = 1,
    Complete = 2,
    Abandoned = 3,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ClassConstructor {
    pub function: u32,
    pub opener: u32,
    pub prototype: ObjectId,
    pub scope: ObjectId,
    pub lifecycle: ClassLifecycle,
}

impl ClassConstructor {
    pub const WIDTH: usize = 25;

    pub fn encode(self) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(Self::WIDTH);
        bytes.extend(self.function.to_be_bytes());
        bytes.extend(self.opener.to_be_bytes());
        bytes.extend(self.prototype.to_bytes());
        bytes.extend(self.scope.to_bytes());
        bytes.push(self.lifecycle as u8);
        bytes
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, StoreError> {
        if bytes.len() != Self::WIDTH {
            return Err(corrupt("invalid class constructor record length"));
        }
        let lifecycle = match bytes[24] {
            1 => ClassLifecycle::Building,
            2 => ClassLifecycle::Complete,
            3 => ClassLifecycle::Abandoned,
            _ => return Err(corrupt("invalid class constructor lifecycle")),
        };
        let prototype = ObjectId::read(&bytes[8..16])?;
        let scope = ObjectId::read(&bytes[16..24])?;
        if prototype == scope {
            return Err(corrupt("class prototype and scope aliases"));
        }
        Ok(Self {
            function: read_u32(&bytes[..4]),
            opener: read_u32(&bytes[4..8]),
            prototype,
            scope,
            lifecycle,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ClassMember {
    pub constructor: ObjectId,
    pub offset: u32,
}

impl ClassMember {
    pub const WIDTH: usize = 12;

    pub fn encode(self) -> Vec<u8> {
        [
            self.constructor.to_bytes().as_slice(),
            &self.offset.to_be_bytes(),
        ]
        .concat()
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, StoreError> {
        if bytes.len() != Self::WIDTH {
            return Err(corrupt("invalid class member record length"));
        }
        Ok(Self {
            constructor: ObjectId::read(&bytes[..8])?,
            offset: read_u32(&bytes[8..]),
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ClassBuilder {
    pub constructor: ObjectId,
    pub opener: u32,
    pub next_member: u32,
}

impl ClassBuilder {
    pub const WIDTH: usize = 16;

    pub fn encode(self) -> Vec<u8> {
        [
            self.constructor.to_bytes().as_slice(),
            &self.opener.to_be_bytes(),
            &self.next_member.to_be_bytes(),
        ]
        .concat()
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, StoreError> {
        if bytes.len() != Self::WIDTH {
            return Err(corrupt("invalid class builder record length"));
        }
        let next_member = read_u32(&bytes[12..]);
        Ok(Self {
            constructor: ObjectId::read(&bytes[..8])?,
            opener: read_u32(&bytes[8..12]),
            next_member,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ClassBuilderOwner {
    pub kind: u8,
    pub id: u64,
    pub slot: u32,
}

impl ClassBuilderOwner {
    pub const WIDTH: usize = 13;

    pub fn encode(self) -> Vec<u8> {
        suspension_fields(self.kind, self.id, self.slot).to_vec()
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, StoreError> {
        if bytes.len() != Self::WIDTH || bytes[0] > 2 {
            return Err(corrupt("invalid class builder owner record"));
        }
        let id = u64::from_be_bytes(bytes[1..9].try_into().unwrap());
        let slot = read_u32(&bytes[9..]);
        if id == 0 || slot >= 256 {
            return Err(corrupt("invalid class builder owner identity"));
        }
        Ok(Self {
            kind: bytes[0],
            id,
            slot,
        })
    }
}

fn read_u32(bytes: &[u8]) -> u32 {
    u32::from_be_bytes(bytes.try_into().unwrap())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reviewed_class_point_vectors() {
        let constructor = vec![
            0, 0, 0, 0, 0, 0, 0, 13, 0, 0, 0, 0, 0, 0, 1, 2, 0, 0, 0, 0, 0, 0, 1, 3, 2,
        ];
        let decoded = ClassConstructor::decode(&constructor).unwrap();
        assert_eq!(decoded.encode(), constructor);
        assert_eq!(decoded.lifecycle, ClassLifecycle::Complete);
        assert_eq!(decoded.function, 0);
        assert_eq!(decoded.opener, 13);
        assert_eq!(decoded.prototype.to_bytes(), 258_u64.to_be_bytes());
        assert_eq!(decoded.scope.to_bytes(), 259_u64.to_be_bytes());
        for status in [1, 3] {
            let mut variant = constructor.clone();
            variant[24] = status;
            assert_eq!(
                ClassConstructor::decode(&variant).unwrap().encode(),
                variant
            );
        }

        let forward = vec![0, 0, 0, 0, 0, 0, 1, 4, 0, 0, 0, 13, 0, 0, 0, 1];
        let builder = ClassBuilder::decode(&forward).unwrap();
        assert_eq!(builder.encode(), forward);
        assert_eq!(builder.constructor.to_bytes(), 260_u64.to_be_bytes());
        assert_eq!(builder.opener, 13);
        assert_eq!(builder.next_member, 1);

        let reverse = vec![1, 0, 0, 0, 0, 0, 0, 1, 5, 0, 0, 0, 0];
        let owner = ClassBuilderOwner::decode(&reverse).unwrap();
        assert_eq!(owner.encode(), reverse);
        assert_eq!(owner.kind, 1);
        assert_eq!(owner.id, 261);
        assert_eq!(owner.slot, 0);
        assert_eq!(
            class_builder_key(owner.kind, owner.id, owner.slot).key,
            [CLASS_BUILDER_PREFIX, &reverse].concat()
        );
        assert_eq!(
            class_builder_owner_key(builder.constructor).key,
            [CLASS_BUILDER_OWNER_PREFIX, &builder.constructor.to_bytes()].concat()
        );

        let member = ClassMember {
            constructor: builder.constructor,
            offset: 51,
        };
        assert_eq!(ClassMember::decode(&member.encode()).unwrap(), member);

        for datum in [&constructor[..24], &constructor[..23], &[0; 25]] {
            assert!(ClassConstructor::decode(datum).is_err());
        }
        let mut same_scope = constructor;
        same_scope[23] = 2;
        assert!(ClassConstructor::decode(&same_scope).is_err());
        assert!(ClassBuilder::decode(&forward[..15]).is_err());
        assert!(ClassBuilder::decode(&[0; 16]).is_err());
        assert!(ClassMember::decode(&[0; 12]).is_err());
        assert!(ClassBuilderOwner::decode(&[0; 13]).is_err());
        let mut bad_kind = reverse.clone();
        bad_kind[0] = 3;
        assert!(ClassBuilderOwner::decode(&bad_kind).is_err());
        let mut bad_slot = reverse;
        bad_slot[11] = 1;
        assert!(ClassBuilderOwner::decode(&bad_slot).is_err());
    }
}
