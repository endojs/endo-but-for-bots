//! Local graph roles for native registration inventories.
//!
//! The caller supplies records from one bound registration view. Decoding one
//! point does not validate its owner, endpoints, issuer, or companions, and
//! never establishes that the view or a mark is complete.

use core::num::NonZeroU64;

use crate::{
    compiler::ScriptProfile,
    realm_manifest::{Id as ManifestId, SymbolId},
    store::{PointKey, Space, StoreError},
};

use super::{
    corrupt, decode_admitted_object,
    finalization_cells::{self as cells, CellFrame},
    weak, DynamicSymbolId, Native, Object, ObjectId, Value, FINALIZATION_REGISTRY_TAG,
};

// The two tuples share v34 value encodings. Code and its dependent joins
// must use the exact writer profile instead of this common codec selection.
const PROFILE: ScriptProfile = ScriptProfile::FinalizationRegistry68;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) enum RegistrationProfile {
    #[default]
    Active,
    Cleanup,
}

impl RegistrationProfile {
    pub(crate) fn script(self) -> ScriptProfile {
        match self {
            Self::Active => ScriptProfile::FinalizationRegistry68,
            Self::Cleanup => ScriptProfile::FinalizationRegistry69,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Identity {
    Object(ObjectId),
    DynamicSymbol(DynamicSymbolId),
    WellKnownSymbol(SymbolId),
    Intrinsic(ManifestId),
    ByteOut { authority: ObjectId, operation: u32 },
}

impl Identity {
    pub(crate) fn from_value(value: Value) -> Result<Option<Self>, StoreError> {
        Ok(Some(match value {
            Value::Object(id) => Self::Object(id),
            Value::DynamicSymbol(id) => Self::DynamicSymbol(id),
            Value::Symbol(id) => Self::WellKnownSymbol(id),
            Value::Native(Native::ByteOut { identity, tag }) => Self::ByteOut {
                authority: identity,
                operation: tag,
            },
            Value::Native(native) => Self::Intrinsic(
                native
                    .intrinsic_identity()
                    .and_then(|id| PROFILE.manifest().intrinsic(id.name()))
                    .ok_or_else(|| corrupt("unadmitted reachability intrinsic"))?,
            ),
            Value::Undefined
            | Value::Null
            | Value::Bool(_)
            | Value::Number(_)
            | Value::String(_)
            | Value::BigInt(_) => return Ok(None),
        }))
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum OwnerKind {
    WeakMap,
    WeakSet,
    FinalizationRegistry,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum PointRole {
    CellAllocationFloor(NonZeroU64),
    OwnerHeader {
        owner: ObjectId,
        kind: OwnerKind,
    },
    WeakMapMembership {
        owner: ObjectId,
        key: Identity,
        value_width: u32,
    },
    // Only a verified membership/value pair with a WeakMap owner yields the
    // conditional edge. The key is a guard, not a strong successor.
    WeakMapValue {
        owner: ObjectId,
        key: Identity,
        value: Option<Identity>,
        width: usize,
    },
    WeakSetMembership {
        owner: ObjectId,
        key: Identity,
    },
    // Strong successors of the registry. Object callbacks still need a
    // matching callable header, and realm IDs need their registration.
    RegistryState {
        owner: ObjectId,
        realm: u64,
        callback: Identity,
    },
    // The distinct fields are weak even when they name the same identity.
    Registration {
        owner: ObjectId,
        cell: NonZeroU64,
        target: Identity,
        token: Option<Identity>,
        held_width: usize,
    },
    // A strong successor of the registry once the active cell and width agree.
    Held {
        owner: ObjectId,
        cell: NonZeroU64,
        value: Option<Identity>,
        width: usize,
    },
    // Index evidence only. No edge goes from this row to an owner or token.
    TokenIndex {
        owner: ObjectId,
        cell: NonZeroU64,
        token: Identity,
    },
}

pub(crate) fn weak_identity(record: &[u8]) -> Result<Identity, StoreError> {
    Identity::from_value(weak::decode_key(PROFILE, record)?)?
        .ok_or_else(|| corrupt("weak reachability endpoint has no identity"))
}

fn callback_identity(record: &[u8]) -> Result<Identity, StoreError> {
    let value = weak::canonical_payload(PROFILE, record)?;
    match value {
        Value::Object(_) => (),
        Value::Native(native) if native.is_callable(PROFILE) => (),
        _ => return Err(corrupt("non-callable finalization registry callback")),
    }
    Identity::from_value(value)?.ok_or_else(|| corrupt("callback has no identity"))
}

fn classify_weak_entry(prefix: u8, address: &[u8], record: &[u8]) -> Result<PointRole, StoreError> {
    let (owner, suffix) = weak::address(address)?;
    let key = weak_identity(suffix)?;
    Ok(match prefix {
        weak::MAP_MEMBERSHIP => PointRole::WeakMapMembership {
            owner,
            key,
            value_width: weak::map_width(record)?,
        },
        weak::MAP_VALUE => PointRole::WeakMapValue {
            owner,
            key,
            value: Identity::from_value(weak::canonical_payload(PROFILE, record)?)?,
            width: record.len(),
        },
        weak::SET_MEMBERSHIP => {
            weak::check_set_frame(record)?;
            PointRole::WeakSetMembership { owner, key }
        }
        _ => unreachable!("matched weak collection point prefix"),
    })
}

/// Decode a single local role. A missing role remains for another classifier
/// to interpret and cannot be counted as a verified edge-free record.
pub(crate) fn decode_point(key: &PointKey, record: &[u8]) -> Result<Option<PointRole>, StoreError> {
    if key.space == Space::Allocation && key.key == cells::ALLOCATION_KEY {
        return Ok(Some(PointRole::CellAllocationFloor(cells::decode_cell_id(
            record,
        )?)));
    }
    if key.space != Space::Heap {
        return Ok(None);
    }
    let Some(&prefix) = key.key.first() else {
        return Ok(None);
    };
    let role = match prefix {
        1 if matches!(
            record.first(),
            Some(&weak::MAP_TAG | &weak::SET_TAG | &FINALIZATION_REGISTRY_TAG)
        ) =>
        {
            let owner = ObjectId::read(&key.key[1..])?;
            let kind = match decode_admitted_object(record, PROFILE)? {
                Object::WeakMap => OwnerKind::WeakMap,
                Object::WeakSet => OwnerKind::WeakSet,
                Object::FinalizationRegistry => OwnerKind::FinalizationRegistry,
                _ => unreachable!("matched weak owner tag"),
            };
            PointRole::OwnerHeader { owner, kind }
        }
        weak::MAP_MEMBERSHIP | weak::MAP_VALUE | weak::SET_MEMBERSHIP => {
            classify_weak_entry(prefix, &key.key, record)?
        }
        cells::OWNER_STATE => {
            let owner = cells::decode_owner_state_key(&key.key)?;
            let (realm, callback) = cells::decode_owner_state(record)?;
            PointRole::RegistryState {
                owner,
                realm,
                callback: callback_identity(callback)?,
            }
        }
        cells::ACTIVE_CELL => {
            let (owner, cell) = cells::decode_cell_key(&key.key, prefix)?;
            let frame = CellFrame::decode(record)?;
            PointRole::Registration {
                owner,
                cell,
                target: weak_identity(frame.target)?,
                token: frame.token.map(weak_identity).transpose()?,
                held_width: frame.held_width,
            }
        }
        cells::HELD => {
            let (owner, cell) = cells::decode_cell_key(&key.key, prefix)?;
            PointRole::Held {
                owner,
                cell,
                value: Identity::from_value(weak::canonical_payload(PROFILE, record)?)?,
                width: record.len(),
            }
        }
        cells::TOKEN_INDEX => {
            let (owner, token, cell) = cells::decode_token_index_key(&key.key)?;
            if record != cells::TOKEN_INDEX_MARKER {
                return Err(corrupt("invalid finalization token marker"));
            }
            PointRole::TokenIndex {
                owner,
                cell,
                token: weak_identity(token)?,
            }
        }
        _ => return Ok(None),
    };
    Ok(Some(role))
}

#[cfg(all(feature = "gc-queries", not(target_arch = "wasm32")))]
pub(crate) mod aggregate_relationships;
#[cfg(all(feature = "gc-queries", not(target_arch = "wasm32")))]
mod async_frames;
#[cfg(all(feature = "gc-queries", not(target_arch = "wasm32")))]
pub(crate) mod async_from_sync;
#[cfg(all(feature = "gc-queries", not(target_arch = "wasm32")))]
pub(crate) mod async_relationships;
#[cfg(all(feature = "gc-queries", not(target_arch = "wasm32")))]
pub(crate) mod async_sites;
#[cfg(all(feature = "gc-queries", not(target_arch = "wasm32")))]
pub(crate) mod authority;
#[cfg(all(feature = "gc-queries", not(target_arch = "wasm32")))]
pub(crate) mod binary_relationships;
#[cfg(all(feature = "gc-queries", not(target_arch = "wasm32")))]
mod classes;
#[cfg(all(feature = "gc-queries", not(target_arch = "wasm32")))]
pub(crate) mod closure_relationships;
#[cfg(all(feature = "gc-queries", not(target_arch = "wasm32")))]
pub(crate) mod verified_slots;

#[cfg(all(feature = "gc-queries", not(target_arch = "wasm32")))]
pub(crate) mod class_relationships;
#[cfg(all(feature = "gc-queries", not(target_arch = "wasm32")))]
mod closures;
#[cfg(all(feature = "gc-queries", not(target_arch = "wasm32")))]
pub(crate) mod collections;
#[cfg(all(feature = "gc-queries", not(target_arch = "wasm32")))]
mod combinators;
#[cfg(all(feature = "gc-queries", not(target_arch = "wasm32")))]
pub(crate) mod drain_relationships;
#[cfg(all(feature = "gc-queries", not(target_arch = "wasm32")))]
pub(crate) mod enumerations;
#[cfg(all(feature = "gc-queries", not(target_arch = "wasm32")))]
pub(crate) mod finally;
#[cfg(all(feature = "gc-queries", not(target_arch = "wasm32")))]
pub(crate) mod generator_relationships;
#[cfg(all(feature = "gc-queries", not(target_arch = "wasm32")))]
mod generator_slots;
#[cfg(all(feature = "gc-queries", not(target_arch = "wasm32")))]
pub(crate) mod iterator_relationships;
#[cfg(all(feature = "gc-queries", not(target_arch = "wasm32")))]
mod iterators;
#[cfg(all(feature = "gc-queries", not(target_arch = "wasm32")))]
mod maps;
#[cfg(all(feature = "gc-queries", not(target_arch = "wasm32")))]
mod objects;
#[cfg(all(feature = "gc-queries", not(target_arch = "wasm32")))]
pub(crate) mod promise_relationships;
#[cfg(all(feature = "gc-queries", not(target_arch = "wasm32")))]
mod promises;
#[cfg(all(feature = "gc-queries", not(target_arch = "wasm32")))]
mod properties;
#[cfg(all(feature = "gc-queries", not(target_arch = "wasm32")))]
pub(crate) mod property_relationships;
#[cfg(all(feature = "gc-queries", not(target_arch = "wasm32")))]
pub(crate) mod proxy_relationships;
#[cfg(all(feature = "gc-queries", not(target_arch = "wasm32")))]
mod roots;
#[cfg(all(feature = "gc-queries", not(target_arch = "wasm32")))]
pub(crate) mod scalar_relationships;
#[cfg(all(feature = "gc-queries", not(target_arch = "wasm32")))]
mod sets;
#[cfg(all(feature = "gc-queries", not(target_arch = "wasm32")))]
pub(crate) mod spreads;
#[cfg(all(feature = "gc-queries", not(target_arch = "wasm32")))]
pub(crate) mod templates;

#[cfg(all(feature = "gc-queries", not(target_arch = "wasm32")))]
pub(crate) mod references;
#[cfg(all(feature = "gc-queries", not(target_arch = "wasm32")))]
pub(crate) mod relationships;

#[cfg(test)]
mod tests;

#[cfg(all(test, feature = "gc-queries", not(target_arch = "wasm32")))]
mod guest_tests;
