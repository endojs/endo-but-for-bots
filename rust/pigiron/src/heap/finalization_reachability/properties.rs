//! Native-68 property and object-shape roles. Only the descriptor supplies
//! property key and value edges. Shape points describe the index of a live
//! descriptor and need separate bidirectional checks against that descriptor.

use crate::store::{PointKey, Space, StoreError};

use super::{Identity, PROFILE};
use crate::heap::{
    corrupt, decode_value_for_profile,
    promise::MAX_VALUE_BYTES,
    property::{
        native_reference_fields, OwnProperty, ARRAY_LENGTH_PREFIX, DYNAMIC_SYMBOL_PREFIX,
        ENUMERABLE_PREFIX, EXTENSIBILITY_PREFIX, PROTOTYPE_PREFIX, STRING_PROPERTY_PREFIX,
        SYMBOL_PREFIX,
    },
    property_index::{self, OwnKey},
    u64_record,
    value::{is_manifest_native_reference, MAX_REFERENCE_BYTES},
    Native, ObjectId, Value, MAX_STRING_UNITS,
};

// Symbol.species uses a dedicated compact property key.
const SPECIES_PROPERTY_PREFIX: u8 = 6;

#[derive(Debug, Eq, PartialEq)]
pub(super) enum Role {
    Property {
        owner: ObjectId,
        key: OwnKey,
        symbol_key: Option<Identity>,
        descriptor: Descriptor,
        enumerable: bool,
        configurable: bool,
    },
    Enumerable {
        owner: ObjectId,
        key: OwnKey,
        enumerable: bool,
    },
    KeyCount {
        owner: ObjectId,
        count: u64,
        next_ordinal: u64,
    },
    KeySlot {
        owner: ObjectId,
        position: u64,
        ordinal: u64,
        key: OwnKey,
    },
    KeyPosition {
        owner: ObjectId,
        key: OwnKey,
        position: u64,
    },
    Prototype {
        owner: ObjectId,
        target: Option<Identity>,
    },
    NonExtensible(ObjectId),
    NonWritableArrayLength(ObjectId),
}

#[derive(Debug, Eq, PartialEq)]
pub(super) enum Descriptor {
    Data {
        value: Option<Identity>,
        writable: bool,
    },
    FunctionMetadata,
    Accessor {
        get: Option<Identity>,
        set: Option<Identity>,
    },
}

fn descriptor_key(prefix: u8, suffix: &[u8]) -> Result<OwnKey, StoreError> {
    if suffix.len() > 2 * MAX_STRING_UNITS {
        return Err(corrupt("oversized property reachability key"));
    }
    property_index::decode_key(&[&[prefix], suffix].concat(), PROFILE)
}

fn indexed_key(suffix: &[u8]) -> Result<OwnKey, StoreError> {
    if suffix.len() > MAX_VALUE_BYTES {
        return Err(corrupt("oversized property reachability index key"));
    }
    property_index::decode_key(suffix, PROFILE)
}

fn property(owner: ObjectId, key: OwnKey, record: &[u8]) -> Result<Role, StoreError> {
    if record.len() > 2 + MAX_VALUE_BYTES {
        return Err(corrupt("oversized property reachability descriptor"));
    }
    let (first, second) = native_reference_fields(record, PROFILE)?;
    if first.len() > MAX_VALUE_BYTES || second.len() > MAX_VALUE_BYTES {
        return Err(corrupt("oversized property reachability Value"));
    }
    let symbol_key = match &key {
        OwnKey::String(_) => None,
        OwnKey::Symbol(id) => Some(Identity::WellKnownSymbol(*id)),
        OwnKey::DynamicSymbol(id) => Some(Identity::DynamicSymbol(*id)),
    };
    let property = OwnProperty::decode(record, PROFILE)?;
    let enumerable = property.enumerable();
    let configurable = property.configurable();
    let writable = property.writable();
    let descriptor = match property {
        OwnProperty::Data(value) | OwnProperty::DataDescriptor { value, .. } => Descriptor::Data {
            value: Identity::from_value(value)?,
            writable,
        },
        OwnProperty::FunctionMetadata(value) => {
            let valid = match (&key, value) {
                (OwnKey::String(name), Value::String(_)) => {
                    name.iter().copied().eq("name".encode_utf16())
                }
                (OwnKey::String(name), Value::Number(_)) => {
                    name.iter().copied().eq("length".encode_utf16())
                }
                _ => false,
            };
            if !valid {
                return Err(corrupt("invalid name or length for function metadata"));
            }
            Descriptor::FunctionMetadata
        }
        OwnProperty::Accessor { get, set, .. } => Descriptor::Accessor {
            get: get.map(Identity::from_value).transpose()?.flatten(),
            set: set.map(Identity::from_value).transpose()?.flatten(),
        },
    };
    Ok(Role::Property {
        owner,
        key,
        symbol_key,
        descriptor,
        enumerable,
        configurable,
    })
}

fn prototype(owner: ObjectId, record: &[u8]) -> Result<Role, StoreError> {
    if record.len() > MAX_REFERENCE_BYTES {
        return Err(corrupt("oversized property reachability prototype"));
    }
    let value = decode_value_for_profile(record, PROFILE)?;
    match value {
        Value::Object(id) | Value::Native(Native::ByteOut { identity: id, .. }) if id != owner => {}
        Value::Native(native)
            if is_manifest_native_reference(record) && native.intrinsic_identity().is_some() => {}
        Value::Null => {}
        _ => return Err(corrupt("invalid property reachability prototype")),
    }
    Ok(Role::Prototype {
        owner,
        target: Identity::from_value(value)?,
    })
}

pub(super) fn decode_point(key: &PointKey, record: &[u8]) -> Result<Option<Role>, StoreError> {
    if key.space != Space::Heap {
        return Ok(None);
    }
    let Some((&prefix, address)) = key.key.split_first() else {
        return Ok(None);
    };
    if !matches!(
        prefix,
        STRING_PROPERTY_PREFIX
            | SPECIES_PROPERTY_PREFIX
            | SYMBOL_PREFIX
            | DYNAMIC_SYMBOL_PREFIX
            | ENUMERABLE_PREFIX
            | property_index::COUNT
            | property_index::SLOT
            | property_index::POSITION
            | PROTOTYPE_PREFIX
            | ARRAY_LENGTH_PREFIX
            | EXTENSIBILITY_PREFIX
    ) {
        return Ok(None);
    }
    let (owner, suffix) = address
        .split_at_checked(8)
        .ok_or_else(|| corrupt("short property reachability address"))?;
    let owner = ObjectId::read(owner)?;
    let role = match (prefix, suffix) {
        (
            STRING_PROPERTY_PREFIX
            | SPECIES_PROPERTY_PREFIX
            | SYMBOL_PREFIX
            | DYNAMIC_SYMBOL_PREFIX,
            _,
        ) => property(owner, descriptor_key(prefix, suffix)?, record)?,
        (ENUMERABLE_PREFIX, _) => {
            let [value @ (0 | 1)] = record else {
                return Err(corrupt("invalid property Enumerable flag"));
            };
            Role::Enumerable {
                owner,
                key: descriptor_key(STRING_PROPERTY_PREFIX, suffix)?,
                enumerable: *value == 1,
            }
        }
        (property_index::COUNT, []) => {
            let (count, next) = record
                .split_at_checked(8)
                .ok_or_else(|| corrupt("short own key shape header"))?;
            let count = u64_record(count)?;
            let next_ordinal = u64_record(next)?;
            if count == 0 || count > next_ordinal {
                return Err(corrupt("invalid own key shape header"));
            }
            Role::KeyCount {
                owner,
                count,
                next_ordinal,
            }
        }
        (property_index::SLOT, _) if record.len() <= property_index::MAX_SLOT_BYTES => {
            let position = u64_record(suffix)?;
            let (ordinal, suffix) = record
                .split_at_checked(8)
                .ok_or_else(|| corrupt("short own key shape slot"))?;
            Role::KeySlot {
                owner,
                position,
                ordinal: u64_record(ordinal)?,
                key: indexed_key(suffix)?,
            }
        }
        (property_index::POSITION, _) => Role::KeyPosition {
            owner,
            key: indexed_key(suffix)?,
            position: u64_record(record)?,
        },
        (PROTOTYPE_PREFIX, []) => prototype(owner, record)?,
        (EXTENSIBILITY_PREFIX, []) if record == [1] => Role::NonExtensible(owner),
        (ARRAY_LENGTH_PREFIX, []) if record == [1] => Role::NonWritableArrayLength(owner),
        _ => return Err(corrupt("invalid property reachability point")),
    };
    Ok(Some(role))
}

#[cfg(all(test, feature = "gc-queries", not(target_arch = "wasm32")))]
mod tests;
