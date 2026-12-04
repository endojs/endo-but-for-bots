//! Check only the profile-66 identities newly reserved in legacy publications.

use pigiron_proxy_record::{ObjectReference, ProxyRecord, PROXY_TAG};
use pigiron_proxy_slots::ProxyLinks;

use super::*;
use crate::heap::{
    derived::binding_value_fields, for_in::for_in_cursor_fields,
    private_classes::private_element_key_fields, value::INTRINSIC_SELECTOR,
};

fn check_name(name: &[u8]) -> Result<(), StoreError> {
    if matches!(
        name,
        b"isFinite"
            | b"isNaN"
            | b"parseFloat"
            | b"parseInt"
            | b"Number.parseFloat"
            | b"Number.parseInt"
    ) {
        return Err(corrupt(
            "numeric global intrinsic outside checkpoint profile",
        ));
    }
    Ok(())
}

fn value(record: &[u8]) -> Result<(), StoreError> {
    if let [7, INTRINSIC_SELECTOR, name @ ..] = record {
        check_name(name)?;
    }
    Ok(())
}

fn descriptor(profile: ScriptProfile, record: &[u8]) -> Result<(), StoreError> {
    if let Ok((first, second)) = property::native_reference_fields(record, profile) {
        value(first)?;
        value(second)?;
    }
    Ok(())
}

fn heap(profile: ScriptProfile, key: &[u8], record: &[u8]) -> Result<(), StoreError> {
    let [kind, _, _, _, _, _, _, _, _, suffix @ ..] = key else {
        return Ok(());
    };
    if key[1..9] == [0; 8] {
        return Ok(());
    }
    match (*kind, suffix) {
        (STRING_PROPERTY_PREFIX, name) if name.len() % 2 == 0 => descriptor(profile, record),
        (6, []) => descriptor(profile, record),
        (SYMBOL_PREFIX, name) if profile.has_bindings() && !name.is_empty() => {
            descriptor(profile, record)
        }
        (DYNAMIC_SYMBOL_PREFIX, id) if profile.has_guest_symbols() && id.len() == 8 => {
            descriptor(profile, record)
        }
        (PROTOTYPE_PREFIX, []) => value(record),
        (array_iterator::CURSOR_PREFIX, []) if profile.has_iterators() => {
            if let [1, _, _, _, _, _, _, _, _, receiver @ ..] = record {
                value(receiver)?;
            }
            Ok(())
        }
        (ENTRY_PREFIX, _) => {
            let key = if profile.has_indexed_maps() {
                suffix.get(8..)
            } else {
                Some(suffix)
            };
            if let Some(key) = key.filter(|key| !key.is_empty()) {
                value(key)?;
                if let Ok((_, payload)) = decode_entry_fields(record) {
                    value(payload)?;
                }
            }
            Ok(())
        }
        (set::MEMBER, suffix) if profile.supports_durable_set() && suffix.len() > 8 => {
            value(&suffix[8..])
        }
        (ORDER_PREFIX, suffix)
            if suffix.len() == if profile.has_indexed_maps() { 16 } else { 8 } =>
        {
            value(record)
        }
        (set::ORDER, suffix) if profile.supports_durable_set() && suffix.len() == 16 => {
            value(record)
        }
        (1, []) if profile.has_proxy() && record.starts_with(&[PROXY_TAG]) => {
            if let Ok(ProxyRecord::Proxy(slots)) = proxy::decode(record) {
                if let ProxyLinks::Live { target, handler } = slots.links {
                    for reference in [target, handler] {
                        if let ObjectReference::Intrinsic(name) = reference {
                            check_name(name.as_bytes())?;
                        }
                    }
                }
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

fn suffix<'a>(key: &'a [u8], prefix: &[u8], width: usize) -> Option<&'a [u8]> {
    key.strip_prefix(prefix)
        .filter(|suffix| suffix.len() == width)
}

fn execution(profile: ScriptProfile, key: &[u8], record: &[u8]) -> Result<(), StoreError> {
    if profile.has_bound_functions() {
        if let Some(address) = key.strip_prefix(bound_function::KEY_PREFIX) {
            if matches!(
                address.get(8..),
                Some([bound_function::TARGET | bound_function::RECEIVER])
                    | Some([bound_function::ARGUMENT, _, _, _, _])
            ) {
                return value(record);
            }
        }
    }
    if (profile.has_promises() && suffix(key, VALUE_PREFIX, 8).is_some())
        || (profile.has_bindings() && suffix(key, b"script-arrow-this/", 8).is_some())
    {
        return value(record);
    }
    if [b"script-lexical/".as_slice(), b"script-scope/"]
        .iter()
        .any(|prefix| key.strip_prefix(*prefix).is_some_and(|name| name.len() > 8))
    {
        if let [2 | 3, payload @ ..] = record {
            return value(payload);
        }
    }
    if profile.has_spread() {
        if suffix(key, spread::SPREAD_CALLEE_PREFIX, 8).is_some()
            || suffix(key, spread::SPREAD_RECEIVER_PREFIX, 8).is_some()
        {
            return value(record);
        }
        if suffix(key, spread::SPREAD_ENTRY_PREFIX, 12).is_some() {
            return value(record.get(4..).unwrap_or_default());
        }
    }
    if profile.supports_private_class_elements() {
        if let Some((receiver, _)) = key
            .strip_prefix(PRIVATE_ELEMENT_PREFIX)
            .and_then(|address| private_element_key_fields(address).ok())
        {
            value(receiver)?;
            if let [0, field @ ..] = record {
                return value(field);
            }
        }
    }
    if profile.supports_derived_classes() && suffix(key, DERIVED_BINDING_PREFIX, 8).is_some() {
        if let Ok((target, state, receiver)) = binding_value_fields(record) {
            value(target)?;
            if state == 1 {
                return value(receiver);
            }
        }
    }
    if profile.supports_new_target() && suffix(key, ARROW_NEW_TARGET_PREFIX, 8).is_some() {
        return value(record);
    }
    if profile.supports_async_iteration() && suffix(key, async_from_sync::PREFIX, 8).is_some() {
        if record.starts_with(&[1]) {
            return value(record.get(async_from_sync::HEADER..).unwrap_or_default());
        }
    }
    if profile.has_for_in() && suffix(key, FOR_IN_CURSOR, 8).is_some() {
        if let Ok((_, _, _, object)) = for_in_cursor_fields(record, profile) {
            return value(object);
        }
    }
    for (enabled, prefix) in [
        (profile.supports_async_generators(), ASYNC_GENERATOR),
        (
            profile.supports_generators(),
            b"script-generator-".as_slice(),
        ),
        (profile.has_async(), b"script-async-"),
    ] {
        if enabled {
            if let Some(family) = key.strip_prefix(prefix) {
                return suspension(profile, prefix, family, record);
            }
        }
    }
    Ok(())
}

fn suspension(
    profile: ScriptProfile,
    prefix: &[u8],
    family: &[u8],
    record: &[u8],
) -> Result<(), StoreError> {
    let async_generator = prefix == ASYNC_GENERATOR;
    let generator = prefix == b"script-generator-";
    if suffix(family, b"value/", 12).is_some() {
        return value(record.strip_prefix(&[1]).unwrap_or(record));
    }
    if suffix(family, b"pending/", 12).is_some()
        || (async_generator && suffix(family, b"close/", 8).is_some())
        || (!generator
            && !async_generator
            && profile.supports_async_iteration()
            && suffix(family, b"iterator-close/", 8).is_some())
    {
        if let Some([1, payload @ ..]) = record.get(continuation::PENDING_PREFIX_BYTES..) {
            return value(payload);
        }
    } else if async_generator && suffix(family, b"request/", 16).is_some() {
        return value(record.get(9..).unwrap_or_default());
    } else if generator && suffix(family, b"delegate/", 8).is_some() {
        if let Ok((iterator, next)) = continuation::generator_delegate_payload(record) {
            value(iterator)?;
            return value(next);
        }
    } else {
        let binding = profile.has_patterns() && suffix(family, b"binding-iterator/", 12).is_some();
        if binding
            || (profile.has_iterators() && suffix(family, b"for-of/", 12).is_some())
            || (async_generator && suffix(family, b"delegate/", 8).is_some())
        {
            if let Ok(Some((iterator, next))) =
                continuation::publication_iterator_payload(record, binding)
            {
                value(iterator)?;
                return value(next);
            }
        }
    }
    Ok(())
}

pub(super) fn point(
    profile: ScriptProfile,
    key: &PointKey,
    record: &[u8],
) -> Result<(), StoreError> {
    match key.space {
        Space::Heap => heap(profile, &key.key, record),
        Space::Execution => execution(profile, &key.key, record),
        Space::Root if key.key.starts_with(NAMED_ROOT_PREFIX) => value(record),
        _ => Ok(()),
    }
}
