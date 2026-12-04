//! Canonical execution points for lexical private class elements.

use crate::{
    compiler::ScriptProfile,
    store::{PointKey, Space, StoreError, StoreGroup},
};

use super::{
    compartment, corrupt, decode_value_for_profile, encode_value, object_key,
    promise::resolver_key,
    promise_aggregate::{element_key, executor_key},
    Heap, Native, Object, ObjectId, Value, MAX_STRING_UNITS,
};

impl<G: StoreGroup> Heap<'_, G> {
    /// Authenticate a suspended Script callee without performing guest dispatch.
    pub(crate) fn validate_saved_private_callee<E: From<StoreError>>(
        &mut self,
        id: ObjectId,
        is_method: bool,
        mut before_read: impl FnMut() -> Result<(), E>,
    ) -> Result<(), E> {
        before_read()?;
        let kind = self.object(id)?;
        if !matches!(
            (kind, is_method),
            (Object::Function, false) | (Object::MethodFunction, true)
        ) {
            return Err(corrupt("invalid saved private builder callee kind").into());
        }
        for key in [
            object_key(id, compartment::CONSTRUCTOR),
            resolver_key(id),
            executor_key(id),
            element_key(id),
        ] {
            before_read()?;
            if self.group.read_bounded(&key, 0)?.is_some() {
                return Err(corrupt("invalid saved private builder callable brand").into());
            }
        }
        Ok(())
    }
}

pub(crate) const PRIVATE_CLASS_SCOPE_PREFIX: &[u8] = b"script-private-class-scope/";
pub(crate) const PRIVATE_CLASS_METHOD_PREFIX: &[u8] = b"script-private-class-method/";
pub(crate) const PRIVATE_ELEMENT_PREFIX: &[u8] = b"script-private-element/";
pub(crate) const MAX_PRIVATE_RECEIVER_BYTES: usize = 130;
pub(crate) const MAX_PRIVATE_ELEMENT_BYTES: usize = 2 + 2 * MAX_STRING_UNITS;

fn point(prefix: &[u8], suffix: &[u8]) -> PointKey {
    PointKey {
        space: Space::Execution,
        key: [prefix, suffix].concat(),
    }
}

pub(crate) fn private_class_scope_key(scope: ObjectId) -> PointKey {
    point(PRIVATE_CLASS_SCOPE_PREFIX, &scope.to_bytes())
}

pub(crate) fn decode_private_class_scope_key(suffix: &[u8]) -> Result<ObjectId, StoreError> {
    ObjectId::read(suffix)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct PrivateClassScope {
    pub constructor: ObjectId,
    pub abandonment: u32,
}

impl PrivateClassScope {
    pub const WIDTH: usize = 12;
    pub const ACTIVE: u32 = u32::MAX;

    pub fn encode(self) -> Vec<u8> {
        [
            self.constructor.to_bytes().as_slice(),
            &self.abandonment.to_be_bytes(),
        ]
        .concat()
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, StoreError> {
        let (constructor, abandonment) = decode_private_class_method_key(bytes)?;
        Ok(Self {
            constructor,
            abandonment,
        })
    }
}

pub(crate) fn private_class_method_key(scope: ObjectId, offset: u32) -> PointKey {
    point(
        PRIVATE_CLASS_METHOD_PREFIX,
        &[scope.to_bytes().as_slice(), &offset.to_be_bytes()].concat(),
    )
}

pub(crate) fn decode_private_class_method_key(
    suffix: &[u8],
) -> Result<(ObjectId, u32), StoreError> {
    if suffix.len() != 12 {
        return Err(corrupt(
            "invalid private class scope or method record length",
        ));
    }
    Ok((ObjectId::read(&suffix[..8])?, read_ordinal(&suffix[8..])))
}

fn read_ordinal(bytes: &[u8]) -> u32 {
    u32::from_be_bytes(bytes.try_into().unwrap())
}

pub(crate) fn private_element_key(
    receiver: &Value,
    scope: ObjectId,
    ordinal: u32,
    profile: ScriptProfile,
) -> Result<PointKey, StoreError> {
    if !profile.supports_private_class_elements() {
        return Err(corrupt("private element key requires profile 38"));
    }
    let receiver = match receiver {
        Value::Object(_) | Value::Native(Native::ByteOut { .. }) => encode_value(receiver),
        Value::Native(native) => {
            let id = native
                .intrinsic_identity()
                .and_then(|id| profile.manifest().intrinsic(id.name()))
                .ok_or_else(|| corrupt("private receiver intrinsic outside manifest"))?;
            encode_value(&Value::Native(Native::from_manifest_id(id)))
        }
        _ => return Err(corrupt("invalid private element receiver")),
    };
    if receiver.len() > MAX_PRIVATE_RECEIVER_BYTES {
        return Err(corrupt("invalid private receiver length"));
    }
    let length = (receiver.len() as u16).to_be_bytes();
    Ok(point(
        PRIVATE_ELEMENT_PREFIX,
        &[
            length.as_slice(),
            &receiver,
            &scope.to_bytes(),
            &ordinal.to_be_bytes(),
        ]
        .concat(),
    ))
}

pub(super) fn private_element_key_fields(suffix: &[u8]) -> Result<(&[u8], &[u8]), StoreError> {
    let Some(length) = suffix.get(..2) else {
        return Err(corrupt("missing private receiver length"));
    };
    let width = u16::from_be_bytes(length.try_into().unwrap()) as usize;
    if width > MAX_PRIVATE_RECEIVER_BYTES || suffix.len() != 2 + width + 12 {
        return Err(corrupt("invalid private receiver key length"));
    }
    Ok(suffix[2..].split_at(width))
}

pub(crate) fn decode_private_element_key(
    suffix: &[u8],
    profile: ScriptProfile,
) -> Result<(Value, ObjectId, u32), StoreError> {
    let (receiver, method_key) = private_element_key_fields(suffix)?;
    let receiver = decode_value_for_profile(receiver, profile)?;
    let (scope, ordinal) = decode_private_class_method_key(method_key)?;
    let key = private_element_key(&receiver, scope, ordinal, profile)?;
    if &key.key[PRIVATE_ELEMENT_PREFIX.len()..] != suffix {
        return Err(corrupt("noncanonical private receiver key"));
    }
    Ok((receiver, scope, ordinal))
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum PrivateElement {
    Field(Value),
    Method,
    Accessor,
}

impl PrivateElement {
    pub fn encode(&self) -> Vec<u8> {
        match self {
            Self::Field(value) => [vec![0], encode_value(value)].concat(),
            Self::Method => vec![1],
            Self::Accessor => vec![2],
        }
    }

    pub fn decode(bytes: &[u8], profile: ScriptProfile) -> Result<Self, StoreError> {
        if !profile.supports_private_class_elements() {
            return Err(corrupt("private element value requires profile 38"));
        }
        match bytes {
            [0, payload @ ..] if bytes.len() <= MAX_PRIVATE_ELEMENT_BYTES => {
                let value = decode_value_for_profile(payload, profile)?;
                if encode_value(&value) != payload {
                    return Err(corrupt("noncanonical private field Value"));
                }
                Ok(Self::Field(value))
            }
            [1] => Ok(Self::Method),
            [2] => Ok(Self::Accessor),
            _ => Err(corrupt("invalid private element record")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PROFILE: ScriptProfile = ScriptProfile::PrivateClassElements;

    #[test]
    fn reviewed_private_point_vectors() {
        let scope = ObjectId::read(&2_u64.to_be_bytes()).unwrap();
        let constructor = ObjectId::read(&3_u64.to_be_bytes()).unwrap();
        let method = ObjectId::read(&4_u64.to_be_bytes()).unwrap();
        let receiver = Value::Object(ObjectId::read(&5_u64.to_be_bytes()).unwrap());
        let authority = PrivateClassScope {
            constructor,
            abandonment: PrivateClassScope::ACTIVE,
        };
        assert_eq!(
            &private_class_scope_key(scope).key[PRIVATE_CLASS_SCOPE_PREFIX.len()..],
            &[0, 0, 0, 0, 0, 0, 0, 2],
        );
        assert_eq!(
            authority.encode(),
            [0, 0, 0, 0, 0, 0, 0, 3, 255, 255, 255, 255]
        );
        assert_eq!(
            PrivateClassScope::decode(&authority.encode()).unwrap(),
            authority
        );
        assert_eq!(
            PrivateClassScope {
                abandonment: 2,
                ..authority
            }
            .encode(),
            [0, 0, 0, 0, 0, 0, 0, 3, 0, 0, 0, 2],
        );
        assert_eq!(
            &private_class_method_key(scope, 0x23).key[PRIVATE_CLASS_METHOD_PREFIX.len()..],
            &[0, 0, 0, 0, 0, 0, 0, 2, 0, 0, 0, 0x23],
        );
        assert_eq!(method.to_bytes(), [0, 0, 0, 0, 0, 0, 0, 4]);
        let field_key = private_element_key(&receiver, scope, 0, PROFILE).unwrap();
        let field_suffix = &field_key.key[PRIVATE_ELEMENT_PREFIX.len()..];
        assert_eq!(
            field_suffix,
            &[0, 9, 6, 0, 0, 0, 0, 0, 0, 0, 5, 0, 0, 0, 0, 0, 0, 0, 2, 0, 0, 0, 0]
        );
        assert_eq!(
            decode_private_element_key(field_suffix, PROFILE).unwrap(),
            (receiver, scope, 0),
        );
        assert_eq!(PrivateElement::Field(Value::Undefined).encode(), [0, 0]);
        let native = Value::Native(Native::Map);
        let native_key = private_element_key(&native, scope, 1, PROFILE).unwrap();
        let map_alias = Value::Native(Native::Intrinsic(
            pigiron_intrinsic_manifest::intrinsic("Map").unwrap(),
        ));
        assert_eq!(
            private_element_key(&map_alias, scope, 1, PROFILE).unwrap(),
            native_key,
        );
        let native_suffix = &native_key.key[PRIVATE_ELEMENT_PREFIX.len()..];
        assert_eq!(
            native_suffix,
            &[0, 2, 7, 1, 0, 0, 0, 0, 0, 0, 0, 2, 0, 0, 0, 1]
        );
        assert_eq!(
            decode_private_element_key(native_suffix, PROFILE).unwrap(),
            (native, scope, 1),
        );
        let alias = [&[0, 5, 7, 0x11, b'M', b'a', b'p'][..], &native_suffix[4..]].concat();
        assert!(decode_private_element_key(&alias, PROFILE).is_err());
        assert_eq!(PrivateElement::Method.encode(), [1]);
        assert_eq!(PrivateElement::Accessor.encode(), [2]);
        for invalid in [
            vec![],
            vec![0],
            vec![0, 0, 0],
            vec![1, 0],
            vec![3],
            [vec![0, 5], vec![0; MAX_PRIVATE_ELEMENT_BYTES]].concat(),
        ] {
            assert!(PrivateElement::decode(&invalid, PROFILE).is_err());
        }
    }
}
