//! The permanent callee descriptor on an unmapped arguments object.

use super::{corrupt, property_key, Heap, Native, ObjectId, ObjectKind, OwnProperty, Value};
use crate::{
    compiler::ScriptProfile,
    store::{PointKey, StoreError, StoreGroup},
};

pub(crate) fn callee_key(id: ObjectId) -> PointKey {
    property_key(id, &b"callee".map(u16::from))
}

pub(crate) fn callee_record(profile: ScriptProfile) -> Result<Vec<u8>, StoreError> {
    let thrower = profile
        .manifest()
        .intrinsic("ThrowTypeError")
        .ok_or_else(|| corrupt("arguments profile lacks the restricted accessor"))?;
    let thrower = Value::Native(Native::from_manifest_id(thrower));
    Ok(OwnProperty::encode_accessor(
        Some(thrower.clone()),
        Some(thrower),
        false,
        false,
    ))
}

impl<G: StoreGroup> Heap<'_, G> {
    pub(crate) fn validate_arguments_callee(&mut self, id: ObjectId) -> Result<(), StoreError> {
        if self.kind(id)? != ObjectKind::Arguments {
            return Err(corrupt(
                "saved arguments binding has the wrong object brand",
            ));
        }
        let expected = callee_record(self.script_profile())?;
        let stored = self.group.read_bounded(&callee_key(id), expected.len())?;
        if stored.as_deref() != Some(expected.as_slice()) {
            return Err(corrupt("invalid arguments callee descriptor"));
        }
        Ok(())
    }
}

#[cfg(feature = "checkpoint-transfer")]
pub(crate) fn validate_transfer(
    points: &std::collections::BTreeMap<PointKey, Vec<u8>>,
    profile: ScriptProfile,
) -> Result<(), StoreError> {
    use super::ARGUMENTS_OBJECT_TAG;
    use crate::store::Space;

    let metadata_prefix = |prefix| PointKey {
        space: Space::Heap,
        key: vec![prefix],
    };
    for (key, record) in points.range(metadata_prefix(1)..metadata_prefix(2)) {
        if record.first() != Some(&ARGUMENTS_OBJECT_TAG) {
            continue;
        }
        if record.as_slice() != [ARGUMENTS_OBJECT_TAG] || !profile.supports_arguments_object() {
            return Err(corrupt("invalid arguments metadata in transfer"));
        }
        let id = ObjectId::read(&key.key[1..])?;
        let descriptor = callee_record(profile)?;
        if points.get(&callee_key(id)) != Some(&descriptor) {
            return Err(corrupt("invalid arguments callee descriptor in transfer"));
        }
    }
    Ok(())
}
