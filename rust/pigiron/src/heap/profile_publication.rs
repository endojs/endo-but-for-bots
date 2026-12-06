//! Validate native Code, grants, and intrinsic references in changed typed points.

use pigiron_proxy_record::{ObjectReference, ProxyRecord, PROXY_TAG, REVOKER_TAG};
use pigiron_proxy_slots::ProxyLinks;

use crate::{
    compiler::{ScriptProfile, ScriptProgram},
    program_wire::{code_key, load_for_profile, MAX_BYTES},
    store::{PointKey, Space, StoreError},
};

use super::{
    array_iterator::{self, ArrayIteratorCursor},
    arrow_new_target::{decode_arrow_new_target, ARROW_NEW_TARGET_PREFIX},
    async_from_sync, async_generators, bound_function, continuation, corrupt,
    decode_value_for_profile,
    derived::{DerivedBinding, DERIVED_BINDING_PREFIX},
    for_in::{ForInCursor, CURSOR as FOR_IN_CURSOR},
    indexed_map::{decode_entry_fields, decode_indexed_key, ENTRY_PREFIX, ORDER_PREFIX},
    private_classes::{decode_private_element_key, PrivateElement, PRIVATE_ELEMENT_PREFIX},
    promise::VALUE_PREFIX,
    property::{
        self, DYNAMIC_SYMBOL_PREFIX, PROTOTYPE_PREFIX, STRING_PROPERTY_PREFIX, SYMBOL_PREFIX,
    },
    proxy, set, spread, NAMED_ROOT_PREFIX,
};

mod legacy;

const GRANT: &[u8] = b"admit:";
const GUEST_GRANT: &[u8] = b"admit-guest:";
const ASYNC_GENERATOR: &[u8] = b"script-async-generator-";

pub(crate) fn checks_code_and_grants(profile: ScriptProfile) -> bool {
    profile.includes(ScriptProfile::ArraySearch65)
}

fn grant_source(key: &PointKey) -> Option<&[u8]> {
    if key.space != Space::Execution {
        return None;
    }
    key.key
        .strip_prefix(GRANT)
        .or_else(|| key.key.strip_prefix(GUEST_GRANT))
}

#[cfg(feature = "native-sqlite")]
pub(crate) fn is_grant(key: &PointKey) -> bool {
    grant_source(key).is_some()
}

pub(super) fn artifact(
    identity: &[u8],
    record: &[u8],
    profile: ScriptProfile,
) -> Result<ScriptProgram, StoreError> {
    let program = load_for_profile(record, profile)
        .map_err(|_| corrupt("invalid publication artifact for checkpoint profile"))?;
    if program.identity().as_ref().map(<[u8; 32]>::as_slice) != Some(identity) {
        return Err(corrupt(
            "publication artifact identity disagrees with its key",
        ));
    }
    Ok(program)
}

/// Grants are the only changed points here that require an overlay read.
pub(crate) fn validate_grant(
    profile: ScriptProfile,
    key: &PointKey,
    record: &[u8],
    mut read: impl FnMut(&PointKey, usize) -> Result<Option<Vec<u8>>, StoreError>,
) -> Result<(), StoreError> {
    if !checks_code_and_grants(profile) {
        return Ok(());
    }
    let Some(address) = grant_source(key) else {
        return Ok(());
    };
    let identity = record
        .try_into()
        .map_err(|_| corrupt("invalid publication grant identity"))?;
    let bytes = read(&code_key(&identity), MAX_BYTES)?
        .ok_or_else(|| corrupt("publication grant has no Code point"))?;
    let program = artifact(&identity, &bytes, profile)?;
    if program.source_digest().as_ref().map(<[u8; 32]>::as_slice) != address.get(8..) {
        return Err(corrupt("publication grant source disagrees with its Code"));
    }
    Ok(())
}

pub(crate) fn validate_point(
    profile: ScriptProfile,
    key: &PointKey,
    record: &[u8],
    read: impl FnMut(&PointKey, usize) -> Result<Option<Vec<u8>>, StoreError>,
) -> Result<(), StoreError> {
    validate_local_point(profile, key, record)?;
    validate_grant(profile, key, record, read)
}

fn native_value(profile: ScriptProfile, record: &[u8]) -> Result<(), StoreError> {
    if matches!(record, [7, ..]) {
        decode_value_for_profile(record, profile)?;
    }
    Ok(())
}

fn indexed_native_key(profile: ScriptProfile, bytes: &[u8]) -> Result<(), StoreError> {
    if matches!(bytes, [7, ..]) {
        decode_indexed_key(bytes, profile)?;
    }
    Ok(())
}

fn spread_native_value(profile: ScriptProfile, bytes: &[u8]) -> Result<(), StoreError> {
    if matches!(bytes, [7, ..]) {
        spread::decode_spread_value(bytes, profile)?;
    }
    Ok(())
}

fn heap_point(profile: ScriptProfile, key: &[u8], record: &[u8]) -> Result<(), StoreError> {
    super::weak::validate_local_point(profile, key, record)?;
    let [kind, _, _, _, _, _, _, _, _, suffix @ ..] = key else {
        return Ok(());
    };
    match (*kind, suffix) {
        (STRING_PROPERTY_PREFIX | SYMBOL_PREFIX | DYNAMIC_SYMBOL_PREFIX, _) | (6, []) => {
            property::validate_native_reference(record, profile)
        }
        (PROTOTYPE_PREFIX, []) => native_value(profile, record),
        (array_iterator::CURSOR_PREFIX, []) => {
            ArrayIteratorCursor::decode(record, profile)?;
            Ok(())
        }
        (ENTRY_PREFIX, _) => {
            let entry_key = if profile.has_indexed_maps() {
                let Some(entry_key) = suffix.get(8..) else {
                    return Ok(());
                };
                entry_key
            } else {
                suffix
            };
            indexed_native_key(profile, entry_key)?;
            native_value(profile, decode_entry_fields(record)?.1)
        }
        (set::MEMBER, [_, _, _, _, _, _, _, _, entry_key @ ..]) => {
            indexed_native_key(profile, entry_key)
        }
        (ORDER_PREFIX | set::ORDER, _) => indexed_native_key(profile, record),
        (1, []) if matches!(record, [PROXY_TAG | REVOKER_TAG, ..]) => {
            if let ProxyRecord::Proxy(slots) = proxy::decode(record)? {
                if let ProxyLinks::Live { target, handler } = slots.links {
                    for reference in [target, handler] {
                        if let ObjectReference::Intrinsic(name) = reference {
                            proxy::intrinsic_reference(profile, name)?;
                        }
                    }
                }
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

fn frame_native_value(
    profile: ScriptProfile,
    record: &[u8],
    canonical: bool,
) -> Result<(), StoreError> {
    if matches!(record, [7, ..]) {
        let value = decode_value_for_profile(record, profile)?;
        if canonical {
            continuation::check_canonical_frame_encoding(&value, record)?;
        }
    }
    Ok(())
}

fn suspension_point(
    profile: ScriptProfile,
    async_generator: bool,
    family: &[u8],
    record: &[u8],
) -> Result<(), StoreError> {
    if family.starts_with(b"value/") {
        return frame_native_value(
            profile,
            record.strip_prefix(&[1]).unwrap_or(record),
            async_generator,
        );
    }

    let close = family.starts_with(b"close/") || family.starts_with(b"iterator-close/");
    if close || family.starts_with(b"pending/") {
        if let Some([1, value @ ..]) = record.get(continuation::PENDING_PREFIX_BYTES..) {
            return frame_native_value(profile, value, async_generator || close);
        }
    } else if family.starts_with(b"request/") {
        if matches!(record.get(9..), Some([7, ..])) {
            async_generators::Request::decode(record, profile)?;
        }
    } else if family.starts_with(b"delegate/") && !async_generator {
        let (iterator, next) = continuation::generator_delegate_payload(record)?;
        for payload in [iterator, next] {
            if matches!(payload, [7, ..]) {
                let value = decode_value_for_profile(payload, profile)?;
                continuation::check_delegate_value_encoding(&value, payload)?;
            }
        }
    } else if family.starts_with(b"delegate/")
        || family.starts_with(b"for-of/")
        || family.starts_with(b"binding-iterator/")
    {
        let binding_pattern = family.starts_with(b"binding-iterator/");
        if let Some((iterator, next)) =
            continuation::publication_iterator_payload(record, binding_pattern)?
        {
            // Async delegation always uses canonical iterator Values. Other
            // loops with an adapter are necessarily for-await loops.
            let canonical = family.starts_with(b"delegate/") || record[4] == 1;
            frame_native_value(profile, iterator, canonical)?;
            return frame_native_value(profile, next, canonical);
        }
    }
    Ok(())
}

fn validate_arrow_receiver(profile: ScriptProfile, record: &[u8]) -> Result<(), StoreError> {
    match record {
        [5, units @ ..] if units.len() % 2 == 0 && units.len() / 2 <= super::MAX_STRING_UNITS => {
            Ok(())
        }
        [super::BIGINT_TAG, payload @ ..] => super::BigInt::validate(payload),
        _ if record.len() <= super::value::MAX_REFERENCE_BYTES => {
            decode_value_for_profile(record, profile).map(|_| ())
        }
        _ => Err(corrupt("invalid weak reference arrow receiver")),
    }
}

fn execution_point(profile: ScriptProfile, key: &[u8], record: &[u8]) -> Result<(), StoreError> {
    if let Some([_, _, _, _, _, _, _, _, slot, ..]) = key.strip_prefix(bound_function::KEY_PREFIX) {
        if *slot != bound_function::HEADER && matches!(record, [7, ..]) {
            bound_function::decode_capture(record, profile)?;
        }
        return Ok(());
    }
    if key.starts_with(VALUE_PREFIX) {
        return native_value(profile, record);
    }
    if key.starts_with(crate::vm::closures::ARROW_RECEIVER_PREFIX) {
        return if profile.has_weak_collections() {
            validate_arrow_receiver(profile, record)
        } else {
            native_value(profile, record)
        };
    }
    if profile.has_weak_collections() && key.starts_with(super::classes::CLASS_FIELD_KEY_PREFIX) {
        return match record {
            [5, units @ ..]
                if units.len() % 2 == 0 && units.len() / 2 <= super::MAX_STRING_UNITS =>
            {
                Ok(())
            }
            _ if record.len() <= super::value::MAX_REFERENCE_BYTES => {
                super::classes::decode_class_field_key(record, profile).map(|_| ())
            }
            _ => Err(corrupt("invalid weak reference computed field key")),
        };
    }
    if key.starts_with(spread::SPREAD_CALLEE_PREFIX)
        || key.starts_with(spread::SPREAD_RECEIVER_PREFIX)
    {
        return spread_native_value(profile, record);
    }
    if key.starts_with(b"script-lexical/") || key.starts_with(b"script-scope/") {
        if let [2 | 3, value @ ..] = record {
            return native_value(profile, value);
        }
    } else if let Some(suffix) = key.strip_prefix(PRIVATE_ELEMENT_PREFIX) {
        decode_private_element_key(suffix, profile)?;
        if matches!(record, [0, 7, ..]) {
            PrivateElement::decode(record, profile)?;
        }
    } else if key.starts_with(spread::SPREAD_ENTRY_PREFIX) {
        if let Some(value) = record.get(4..) {
            return spread_native_value(profile, value);
        }
    } else if key.starts_with(DERIVED_BINDING_PREFIX) {
        DerivedBinding::decode(record, profile)?;
    } else if key.starts_with(ARROW_NEW_TARGET_PREFIX) {
        decode_arrow_new_target(record, profile)?;
    } else if key.starts_with(async_from_sync::PREFIX) {
        async_from_sync::Handler::decode(record, profile)?;
    } else if let Some(id) = key.strip_prefix(FOR_IN_CURSOR) {
        ForInCursor::decode(super::u64_record(id)?, record, profile)?;
    } else if let Some(family) = key.strip_prefix(ASYNC_GENERATOR) {
        return suspension_point(profile, true, family, record);
    } else if let Some(family) = key
        .strip_prefix(b"script-generator-")
        .or_else(|| key.strip_prefix(b"script-async-"))
    {
        return suspension_point(profile, false, family, record);
    }
    Ok(())
}

/// Validate the relevant fields of a changed record without looking up other points.
/// Canonical scalar and byte-page payloads never enter native reference decoding.
// req: ARRSEARCH65-STATE-1, ARRSEARCH65-PROFILE-1, NUMGLOBAL66-STATE-1
pub(crate) fn validate_local_point(
    profile: ScriptProfile,
    key: &PointKey,
    record: &[u8],
) -> Result<(), StoreError> {
    if !checks_code_and_grants(profile) {
        return legacy::point(profile, key, record);
    }
    super::finalization_cells::validate_point(profile, key, record)?;
    match key.space {
        Space::Code => {
            artifact(&key.key, record, profile)?;
            Ok(())
        }
        Space::Execution => {
            if let Some(address) = grant_source(key) {
                if address.len() != 40 || record.len() != 32 {
                    return Err(corrupt("invalid publication grant framing"));
                }
                return Ok(());
            }
            execution_point(profile, &key.key, record)
        }
        Space::Root if key.key.starts_with(NAMED_ROOT_PREFIX) => native_value(profile, record),
        Space::Heap => heap_point(profile, &key.key, record),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests;
