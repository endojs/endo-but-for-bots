//! Durable points for derived construction and suspended heritage.

use super::{
    arrow_new_target::decode_arrow_new_target,
    corrupt, decode_value_for_profile, encode_value, encoded_value_width,
    value::{INTRINSIC_SELECTOR, MAX_REFERENCE_BYTES},
    Heap, Object, ObjectId, Value,
};
use crate::{
    compiler::ScriptProfile,
    store::{Change, PointKey, Space, StoreError, StoreGroup},
};

pub(crate) const DERIVED_SCOPE_TAG: u8 = 0x1c;
pub(crate) const DERIVED_BINDING_PREFIX: &[u8] = b"script-derived-binding/";
pub(crate) const DERIVED_ARROW_PREFIX: &[u8] = b"script-derived-arrow/";
pub(crate) const DERIVED_HERITAGE_PREFIX: &[u8] = b"script-derived-heritage/";
pub(crate) const DERIVED_HERITAGE_OWNER_PREFIX: &[u8] = b"script-derived-heritage-owner/";
pub(crate) const MAX_DERIVED_BINDING_BYTES: usize = 9 + 2 * MAX_REFERENCE_BYTES;

fn execution_key(prefix: &[u8], suffix: &[u8]) -> PointKey {
    PointKey {
        space: Space::Execution,
        key: [prefix, suffix].concat(),
    }
}

pub(crate) fn derived_binding_key(scope: ObjectId) -> PointKey {
    execution_key(DERIVED_BINDING_PREFIX, &scope.to_bytes())
}

pub(crate) fn derived_arrow_key(arrow: ObjectId) -> PointKey {
    execution_key(DERIVED_ARROW_PREFIX, &arrow.to_bytes())
}

pub(crate) fn derived_heritage_key(owner: super::classes::ClassBuilderOwner) -> PointKey {
    execution_key(DERIVED_HERITAGE_PREFIX, &owner.encode())
}

pub(crate) fn derived_heritage_owner_key(scope: ObjectId) -> PointKey {
    execution_key(DERIVED_HERITAGE_OWNER_PREFIX, &scope.to_bytes())
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct DerivedBinding {
    pub(crate) constructor: ObjectId,
    pub(crate) target: Value,
    pub(crate) receiver: Option<Value>,
}

impl DerivedBinding {
    pub(crate) fn width(&self) -> usize {
        9 + encoded_value_width(&self.target)
            + self.receiver.as_ref().map_or(0, encoded_value_width)
    }

    pub(crate) fn encode(&self) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(self.width());
        bytes.extend(self.constructor.to_bytes());
        bytes.extend(encode_value(&self.target));
        bytes.push(u8::from(self.receiver.is_some()));
        if let Some(receiver) = &self.receiver {
            bytes.extend(encode_value(receiver));
        }
        bytes
    }

    pub(crate) fn decode(bytes: &[u8], profile: ScriptProfile) -> Result<Self, StoreError> {
        if !profile.supports_derived_classes() {
            return Err(corrupt("invalid derived receiver binding width"));
        }
        let (target, state, rest) = binding_value_fields(bytes)?;
        let constructor = ObjectId::read(&bytes[..8])?;
        let target = decode_arrow_new_target(target, profile)?;
        let receiver = match (state, rest) {
            (0, []) => None,
            (1, [6 | 7, ..]) if rest.len() <= MAX_REFERENCE_BYTES => {
                let receiver = decode_value_for_profile(rest, profile)?;
                if encode_value(&receiver) != rest {
                    return Err(corrupt("noncanonical derived receiver"));
                }
                Some(receiver)
            }
            _ => return Err(corrupt("invalid derived receiver state")),
        };
        Ok(Self {
            constructor,
            target,
            receiver,
        })
    }
}

pub(super) fn binding_value_fields(bytes: &[u8]) -> Result<(&[u8], u8, &[u8]), StoreError> {
    if !(11..=MAX_DERIVED_BINDING_BYTES).contains(&bytes.len()) {
        return Err(corrupt("invalid derived receiver binding width"));
    }
    let value = &bytes[8..];
    // Object IDs and compact native selectors have fixed widths. Named native
    // references contain printable ASCII and terminate at the state byte.
    let width = match value {
        [6, ..] => 9,
        [7, 15 | 16, ..] => 3,
        [7, INTRINSIC_SELECTOR, rest @ ..] => {
            2 + rest
                .iter()
                .position(|byte| *byte <= 1)
                .ok_or_else(|| corrupt("missing derived receiver state"))?
        }
        [7, ..] => 2,
        _ => return Err(corrupt("invalid derived effective target")),
    };
    let [state, receiver @ ..] = value.get(width..).unwrap_or_default() else {
        return Err(corrupt("missing derived receiver state"));
    };
    Ok((&value[..width], *state, receiver))
}

#[derive(Clone, Copy)]
pub(crate) struct SavedHeritage {
    pub(crate) scope: ObjectId,
    pub(crate) opener: u32,
}

impl SavedHeritage {
    pub(crate) const WIDTH: usize = 12;

    pub(crate) fn encode(self) -> Vec<u8> {
        [self.scope.to_bytes().as_slice(), &self.opener.to_be_bytes()].concat()
    }

    pub(crate) fn decode(bytes: &[u8]) -> Result<Self, StoreError> {
        if bytes.len() != Self::WIDTH {
            return Err(corrupt("invalid suspended heritage width"));
        }
        Ok(Self {
            scope: ObjectId::read(&bytes[..8])?,
            opener: u32::from_be_bytes(bytes[8..].try_into().expect("four offset bytes")),
        })
    }
}

impl<G: StoreGroup> Heap<'_, G> {
    pub(crate) fn allocate_derived_scope(
        &mut self,
        binding: &DerivedBinding,
    ) -> Result<ObjectId, StoreError> {
        if !self.script_profile().supports_derived_classes() {
            return Err(corrupt("derived scope requires profile 34"));
        }
        self.allocate_object_with(Object::DerivedScope, |scope| {
            vec![Change::Put(derived_binding_key(scope), binding.encode())]
        })
    }

    pub(crate) fn derived_object_frontier(&mut self) -> Result<ObjectId, StoreError> {
        let frontier = match self.last_allocated {
            Some(frontier) => frontier,
            None => {
                let point = PointKey {
                    space: Space::Allocation,
                    key: b"object".to_vec(),
                };
                let bytes = self
                    .group
                    .read_bounded(&point, 8)?
                    .ok_or_else(|| corrupt("missing derived object allocation frontier"))?;
                super::u64_record(&bytes)?
            }
        };
        ObjectId::read(&frontier.to_be_bytes())
    }

    pub(crate) fn is_derived_scope(&mut self, id: ObjectId) -> Result<bool, StoreError> {
        Ok(matches!(self.object(id)?, Object::DerivedScope))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn binding_records_are_canonical_and_profile_gated() {
        let profile = ScriptProfile::DerivedClasses;
        let constructor = ObjectId::from_bytes(257u64.to_be_bytes());
        let receiver = ObjectId::from_bytes(260u64.to_be_bytes());
        let before = [0, 0, 0, 0, 0, 0, 1, 1, 6, 0, 0, 0, 0, 0, 0, 1, 1, 0];
        let mut after = before.to_vec();
        *after.last_mut().unwrap() = 1;
        after.extend([6, 0, 0, 0, 0, 0, 0, 1, 4]);

        for (record, expected) in [
            (before.as_slice(), None),
            (after.as_slice(), Some(Value::Object(receiver))),
        ] {
            let binding = DerivedBinding {
                constructor,
                target: Value::Object(constructor),
                receiver: expected,
            };
            assert_eq!(binding.encode(), record);
            assert_eq!(DerivedBinding::decode(record, profile).unwrap(), binding);
            assert!(DerivedBinding::decode(record, ScriptProfile::NewTarget).is_err());
        }

        let native = profile
            .manifest()
            .intrinsic("Array")
            .expect("Array constructor");
        let binding = DerivedBinding {
            constructor,
            target: Value::Native(super::super::Native::from_manifest_id(native)),
            receiver: Some(Value::Native(super::super::Native::PromisePrototype)),
        };
        let bytes = binding.encode();
        assert_eq!(DerivedBinding::decode(&bytes, profile).unwrap(), binding);
        assert!(DerivedBinding::decode(&after[..after.len() - 1], profile).is_err());
        after.push(0);
        assert!(DerivedBinding::decode(&after, profile).is_err());
        let mut invalid_state = before;
        *invalid_state.last_mut().unwrap() = 2;
        assert!(DerivedBinding::decode(&invalid_state, profile).is_err());
    }
}
