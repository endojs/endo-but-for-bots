//! The profile-33 lexical new.target companion.

use super::{
    corrupt, decode_value_for_profile, encode_value, value::MAX_REFERENCE_BYTES, Native, ObjectId,
    Value,
};
use crate::{
    program_wire::ScriptProfile,
    store::{PointKey, Space, StoreError},
};

pub(crate) const ARROW_NEW_TARGET_PREFIX: &[u8] = b"script-arrow-new-target/";
pub(crate) const MAX_ARROW_NEW_TARGET_BYTES: usize = MAX_REFERENCE_BYTES;

pub(crate) fn arrow_new_target_key(id: ObjectId) -> PointKey {
    PointKey {
        space: Space::Execution,
        key: [ARROW_NEW_TARGET_PREFIX, &id.to_bytes()].concat(),
    }
}

pub(crate) fn is_manifest_constructor(native: Native, profile: ScriptProfile) -> bool {
    native
        .intrinsic_identity()
        .and_then(|id| profile.manifest().object(id))
        .is_some_and(|descriptor| {
            descriptor.construct != pigiron_intrinsic_manifest::Dispatch::Absent
        })
}

pub(crate) fn decode_arrow_new_target(
    record: &[u8],
    profile: ScriptProfile,
) -> Result<Value, StoreError> {
    if !profile.supports_new_target()
        || record.len() > MAX_ARROW_NEW_TARGET_BYTES
        || !matches!(record, [0] | [6, ..] | [7, ..])
    {
        return Err(corrupt("invalid arrow new.target record"));
    }
    let value = decode_value_for_profile(record, profile)?;
    match value {
        Value::Undefined | Value::Object(_) => {}
        Value::Native(native) if is_manifest_constructor(native, profile) => {}
        _ => return Err(corrupt("invalid arrow new.target value")),
    }
    if encode_value(&value) != record {
        return Err(corrupt("noncanonical arrow new.target value"));
    }
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capture_has_a_canonical_bounded_value_and_exact_constructor_role() {
        let profile = ScriptProfile::NewTarget;
        let id = ObjectId::from_bytes(258_u64.to_be_bytes());
        assert_eq!(
            arrow_new_target_key(id).key,
            [ARROW_NEW_TARGET_PREFIX, &[0, 0, 0, 0, 0, 0, 1, 2]].concat()
        );
        for (record, value) in [
            (&[0][..], Value::Undefined),
            (&[6, 0, 0, 0, 0, 0, 0, 1, 2], Value::Object(id)),
            (&[7, 1], Value::Native(Native::Map)),
        ] {
            assert_eq!(decode_arrow_new_target(record, profile).unwrap(), value);
            assert!(decode_arrow_new_target(record, ScriptProfile::BaseClasses).is_err());
        }
        for record in [
            &[][..],
            &[0, 0],
            &[6, 0, 0, 0, 0, 0, 0, 0, 0],
            &[7, 2],                    // Map.prototype.get
            &[7, 17, b'M', b'a', b'p'], // Noncanonical alias
            &[7, 17, b'x'],             // Unknown intrinsic
        ] {
            assert!(decode_arrow_new_target(record, profile).is_err());
        }
    }
}
