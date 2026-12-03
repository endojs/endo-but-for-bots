//! Bounded, adapter-independent projection facts for registered checkpoint formats.

use pigiron_intrinsic_manifest::SymbolId;

use crate::{
    compiler::ScriptProfile,
    program_wire::profile_for_format,
    store::{
        incompatible_format, PointKey, Space, StoreError,
        ARRAY_PROTOTYPE_TO_STRING_CONSUMER_MESSAGE_DELIVERY_FORMAT,
        ARRAY_PROTOTYPE_TO_STRING_FORMAT, BIGINT_COMPARISONS_CONSUMER_MESSAGE_DELIVERY_FORMAT,
        BIGINT_OBJECTS_CONSUMER_MESSAGE_DELIVERY_FORMAT, BIGINT_OBJECTS_FORMAT,
        OBJECT_METHODS_FORMAT, STRING_FROM_CODE_POINT_CONSUMER_MESSAGE_DELIVERY_FORMAT,
        STRING_FROM_CODE_POINT_FORMAT,
    },
};

use super::{
    bigint_wrapper::{validate_slot, WRAPPER_PREFIX, WRAPPER_TAG},
    corrupt, decode_admitted_object, decode_value_for_profile,
    inventory::{classify_scope_or_value_slot, AsyncFrameSlotCandidate},
    promise::MAX_VALUE_BYTES,
    property::{
        OwnProperty, DYNAMIC_SYMBOL_PREFIX, PROTOTYPE_PREFIX, STRING_PROPERTY_PREFIX, SYMBOL_PREFIX,
    },
    property_index::{self, OwnKey},
    value::{is_manifest_native_reference, MAX_REFERENCE_BYTES},
    DynamicSymbolId, Native, Object, ObjectId, Value, NAMED_ROOT_PREFIX,
};

pub mod targets;

const PROFILE: ScriptProfile = ScriptProfile::ObjectMethods;
const OBJECT_PREFIX: u8 = 1;
const SPECIES_PROPERTY_PREFIX: u8 = 6;

/// Maximum number of references in any admitted local fact.
pub const MAX_PROJECTION_EDGES: usize = 3;

/// Maximum canonical encoding width of a reference in a projection fact.
#[cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]
pub(crate) const MAX_PROJECTION_REFERENCE_BYTES: usize = MAX_REFERENCE_BYTES;

/// A persisted reference within the supported projection families.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ProjectionEdge {
    Object(ObjectId),
    Endowment { identity: ObjectId, tag: u32 },
    Intrinsic(Native),
    WellKnownSymbol(SymbolId),
    DynamicSymbol(DynamicSymbolId),
}

/// Identity of an own descriptor's key, independent of storage layout.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ProjectionPropertyKey {
    String(Vec<u16>),
    Symbol(SymbolId),
    DynamicSymbol(DynamicSymbolId),
}

/// Local role of a stored own descriptor.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProjectionDescriptorKind {
    Data,
    /// Present getters and setters precede the optional symbol-key edge.
    Accessor {
        getter: bool,
        setter: bool,
    },
}

/// Information from a single point. Ownership, target existence and agreement
/// with other records require separate verification.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ProjectionFact {
    NamedRoot {
        name: String,
        edges: Vec<ProjectionEdge>,
    },
    OrdinaryObject {
        owner: ObjectId,
    },
    BigIntWrapper {
        owner: ObjectId,
    },
    /// Immutable scalar owned by the recorded wrapper, with no outgoing guest edge.
    BigIntData {
        owner: ObjectId,
    },
    Prototype {
        owner: ObjectId,
        edges: Vec<ProjectionEdge>,
    },
    Property {
        owner: ObjectId,
        key: ProjectionPropertyKey,
        kind: ProjectionDescriptorKind,
        edges: Vec<ProjectionEdge>,
    },
    /// A validated local payload whose frame membership and target are unverified.
    AsyncFrameSlot {
        candidate: AsyncFrameSlotCandidate,
        record: Vec<u8>,
    },
    /// The source point belongs to a family outside local projection coverage.
    CoverageBlocker,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ProjectionClassification {
    Insufficient { required: usize },
    Fact(ProjectionFact),
}

/// Decode one point without consulting the store. The logical-byte allowance
/// covers the namespace and both supplied byte strings before decoding starts.
pub fn classify_projection_point(
    format: &str,
    key: &PointKey,
    record: &[u8],
    allowance: usize,
) -> Result<ProjectionClassification, StoreError> {
    let profile = projection_profile(format)?;
    let required = 1usize
        .checked_add(key.key.len())
        .and_then(|width| width.checked_add(record.len()))
        .ok_or_else(|| corrupt("projection point width exceeds address space"))?;
    if required > allowance {
        return Ok(ProjectionClassification::Insufficient { required });
    }

    if profile == ScriptProfile::BigIntComparisons58 {
        return classify_positive_object_point(key, record, profile)
            .map(ProjectionClassification::Fact);
    }
    if profile.has_bigint_objects() {
        return classify_bigint_wrapper_point(key, record).map(ProjectionClassification::Fact);
    }
    let fact = match key.space {
        Space::Root => classify_root(&key.key, record, profile)?,
        Space::Heap => classify_heap(&key.key, record, profile)?,
        Space::Execution => projection_async_frame_slot(format, key, record)?
            .unwrap_or(ProjectionFact::CoverageBlocker),
        _ => ProjectionFact::CoverageBlocker,
    };
    Ok(ProjectionClassification::Fact(fact))
}

pub(crate) fn projection_profile(format: &str) -> Result<ScriptProfile, StoreError> {
    match format {
        OBJECT_METHODS_FORMAT
        | STRING_FROM_CODE_POINT_FORMAT
        | STRING_FROM_CODE_POINT_CONSUMER_MESSAGE_DELIVERY_FORMAT
        | ARRAY_PROTOTYPE_TO_STRING_FORMAT
        | ARRAY_PROTOTYPE_TO_STRING_CONSUMER_MESSAGE_DELIVERY_FORMAT
        | BIGINT_OBJECTS_FORMAT
        | BIGINT_OBJECTS_CONSUMER_MESSAGE_DELIVERY_FORMAT
        | BIGINT_COMPARISONS_CONSUMER_MESSAGE_DELIVERY_FORMAT => {
            profile_for_format(format).ok_or_else(incompatible_format)
        }
        _ => Err(incompatible_format()),
    }
}

#[cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]
pub(crate) fn projection_source_cap(profile: ScriptProfile, point: &PointKey) -> Option<usize> {
    if !profile.has_bigint_objects() {
        return None;
    }
    if point.key.starts_with(WRAPPER_PREFIX) {
        Some(super::bigint_wrapper::MAX_SLOT_BYTES)
    } else if point.space == Space::Heap && point.key.first() == Some(&OBJECT_PREFIX) {
        Some(targets::MAX_TARGET_HEADER_BYTES)
    } else if profile == ScriptProfile::BigIntComparisons58 {
        match point.space {
            Space::Root if point.key.starts_with(NAMED_ROOT_PREFIX) => Some(MAX_VALUE_BYTES),
            Space::Heap if point.key.first() == Some(&STRING_PROPERTY_PREFIX) => {
                Some(2 + MAX_VALUE_BYTES)
            }
            _ => None,
        }
    } else {
        None
    }
}

fn classify_bigint_wrapper_point(
    point: &PointKey,
    record: &[u8],
) -> Result<ProjectionFact, StoreError> {
    if let Some(identity) = point.key.strip_prefix(WRAPPER_PREFIX) {
        if point.space != Space::Execution {
            return Err(corrupt("misplaced projected BigIntData"));
        }
        let owner = ObjectId::read(identity)?;
        validate_slot(record)?;
        return Ok(ProjectionFact::BigIntData { owner });
    }
    if point.space == Space::Heap
        && point.key.first() == Some(&OBJECT_PREFIX)
        && record.first() == Some(&WRAPPER_TAG)
    {
        let owner = ObjectId::read(&point.key[1..])?;
        if record != [WRAPPER_TAG] {
            return Err(corrupt("invalid projected BigInt wrapper header"));
        }
        return Ok(ProjectionFact::BigIntWrapper { owner });
    }
    Ok(ProjectionFact::CoverageBlocker)
}

fn classify_positive_object_point(
    point: &PointKey,
    record: &[u8],
    profile: ScriptProfile,
) -> Result<ProjectionFact, StoreError> {
    use ProjectionFact::{CoverageBlocker, NamedRoot, Property};

    let fact = classify_bigint_wrapper_point(point, record)?;
    if !matches!(fact, CoverageBlocker) {
        return Ok(fact);
    }
    match (point.space, point.key.first().copied()) {
        (Space::Root, _) => {
            let fact = classify_root(&point.key, record, profile)?;
            match &fact {
                NamedRoot { edges, .. }
                    if matches!(edges.as_slice(), [] | [ProjectionEdge::Object(_)]) =>
                {
                    Ok(fact)
                }
                _ => Ok(CoverageBlocker),
            }
        }
        (Space::Heap, Some(OBJECT_PREFIX)) => classify_heap(&point.key, record, profile),
        (Space::Heap, Some(STRING_PROPERTY_PREFIX)) => {
            let fact = classify_heap(&point.key, record, profile)?;
            match &fact {
                Property {
                    kind: ProjectionDescriptorKind::Data,
                    edges,
                    ..
                } if matches!(edges.as_slice(), [ProjectionEdge::Object(_)]) => Ok(fact),
                _ => Ok(CoverageBlocker),
            }
        }
        _ => Ok(CoverageBlocker),
    }
}

pub(crate) fn projection_async_frame_slot(
    format: &str,
    point: &PointKey,
    record: &[u8],
) -> Result<Option<ProjectionFact>, StoreError> {
    Ok(
        classify_scope_or_value_slot(format, point, record)?.map(|candidate| {
            ProjectionFact::AsyncFrameSlot {
                candidate,
                record: record.to_vec(),
            }
        }),
    )
}

pub(crate) fn projection_named_root_name(point: &PointKey) -> Result<String, StoreError> {
    let (Space::Root, Some(name)) = (point.space, point.key.strip_prefix(NAMED_ROOT_PREFIX)) else {
        return Err(corrupt("invalid named heap root address"));
    };
    decode_root_name(name).map(str::to_owned)
}

fn decode_root_name(name: &[u8]) -> Result<&str, StoreError> {
    str::from_utf8(name).map_err(|_| corrupt("invalid named heap root key"))
}

fn classify_root(
    key: &[u8],
    record: &[u8],
    profile: ScriptProfile,
) -> Result<ProjectionFact, StoreError> {
    let Some(name) = key.strip_prefix(NAMED_ROOT_PREFIX) else {
        return Ok(ProjectionFact::CoverageBlocker);
    };
    let name = decode_root_name(name)?;
    if record.len() > MAX_VALUE_BYTES {
        return Err(corrupt("named heap root exceeds heap bounds"));
    }
    Ok(ProjectionFact::NamedRoot {
        name: name.to_owned(),
        edges: value_edge(decode_value_for_profile(record, profile)?)
            .into_iter()
            .collect(),
    })
}

fn classify_heap(
    key: &[u8],
    record: &[u8],
    profile: ScriptProfile,
) -> Result<ProjectionFact, StoreError> {
    let Some((&prefix, rest)) = key.split_first() else {
        return Ok(ProjectionFact::CoverageBlocker);
    };
    let supported = matches!(
        prefix,
        OBJECT_PREFIX
            | PROTOTYPE_PREFIX
            | STRING_PROPERTY_PREFIX
            | SPECIES_PROPERTY_PREFIX
            | SYMBOL_PREFIX
    ) || (prefix == DYNAMIC_SYMBOL_PREFIX && profile.has_guest_symbols());
    if !supported {
        return Ok(ProjectionFact::CoverageBlocker);
    }

    let (identity, suffix) = rest
        .split_at_checked(8)
        .ok_or_else(|| corrupt("short projection heap key"))?;
    let owner = ObjectId::read(identity)?;
    match (prefix, suffix) {
        (OBJECT_PREFIX, []) => classify_header(owner, record, profile),
        (PROTOTYPE_PREFIX, []) => classify_prototype(owner, record, profile),
        (
            STRING_PROPERTY_PREFIX
            | SPECIES_PROPERTY_PREFIX
            | SYMBOL_PREFIX
            | DYNAMIC_SYMBOL_PREFIX,
            _,
        ) => classify_property(owner, prefix, suffix, record, profile),
        _ => Err(corrupt("invalid projection heap point address")),
    }
}

fn classify_header(
    owner: ObjectId,
    record: &[u8],
    profile: ScriptProfile,
) -> Result<ProjectionFact, StoreError> {
    match decode_projection_header_for_profile(record, profile)? {
        Object::Ordinary => Ok(ProjectionFact::OrdinaryObject { owner }),
        _ => Ok(ProjectionFact::CoverageBlocker),
    }
}

fn decode_projection_header_for_profile(
    record: &[u8],
    profile: ScriptProfile,
) -> Result<Object, StoreError> {
    if record.len() > targets::MAX_TARGET_HEADER_BYTES {
        return Err(corrupt("projection object header exceeds profile bounds"));
    }
    decode_admitted_object(record, profile)
}

fn classify_prototype(
    owner: ObjectId,
    record: &[u8],
    profile: ScriptProfile,
) -> Result<ProjectionFact, StoreError> {
    if record.len() > MAX_REFERENCE_BYTES {
        return Err(corrupt("invalid projection prototype width"));
    }
    let value = decode_value_for_profile(record, profile)?;
    match value {
        Value::Object(id) | Value::Native(Native::ByteOut { identity: id, .. }) if id != owner => {}
        Value::Native(native)
            if is_manifest_native_reference(record) && native.intrinsic_identity().is_some() => {}
        Value::Null => {}
        _ => return Err(corrupt("invalid projection prototype")),
    }
    Ok(ProjectionFact::Prototype {
        owner,
        edges: value_edge(value).into_iter().collect(),
    })
}

fn classify_property(
    owner: ObjectId,
    prefix: u8,
    suffix: &[u8],
    record: &[u8],
    profile: ScriptProfile,
) -> Result<ProjectionFact, StoreError> {
    if record.len() > 2 + MAX_VALUE_BYTES {
        return Err(corrupt("invalid projection property record width"));
    }
    let key = decode_property_key(prefix, suffix, profile)?;

    let (kind, mut edges): (_, Vec<_>) = match OwnProperty::decode(record, profile)? {
        OwnProperty::Accessor { get, set, .. } => (
            ProjectionDescriptorKind::Accessor {
                getter: get.is_some(),
                setter: set.is_some(),
            },
            get.into_iter().chain(set).filter_map(value_edge).collect(),
        ),
        property => (
            ProjectionDescriptorKind::Data,
            property
                .into_data()
                .and_then(value_edge)
                .into_iter()
                .collect(),
        ),
    };
    match key {
        ProjectionPropertyKey::Symbol(symbol) => {
            edges.push(ProjectionEdge::WellKnownSymbol(symbol))
        }
        ProjectionPropertyKey::DynamicSymbol(symbol) => {
            edges.push(ProjectionEdge::DynamicSymbol(symbol))
        }
        ProjectionPropertyKey::String(_) => (),
    }
    Ok(ProjectionFact::Property {
        owner,
        key,
        kind,
        edges,
    })
}

pub(crate) fn projection_property_key(
    point: &PointKey,
) -> Result<ProjectionPropertyKey, StoreError> {
    match (point.space, point.key.as_slice()) {
        (Space::Heap, [prefix, rest @ ..]) => {
            let (identity, suffix) = rest
                .split_at_checked(8)
                .ok_or_else(|| corrupt("short projection heap key"))?;
            ObjectId::read(identity)?;
            decode_property_key(*prefix, suffix, PROFILE)
        }
        _ => Err(corrupt("invalid projection property address")),
    }
}

fn decode_property_key(
    prefix: u8,
    suffix: &[u8],
    profile: ScriptProfile,
) -> Result<ProjectionPropertyKey, StoreError> {
    match prefix {
        STRING_PROPERTY_PREFIX if suffix.len().is_multiple_of(2) => {
            Ok(ProjectionPropertyKey::String(
                suffix
                    .chunks_exact(2)
                    .map(|unit| u16::from_be_bytes([unit[0], unit[1]]))
                    .collect(),
            ))
        }
        SPECIES_PROPERTY_PREFIX | SYMBOL_PREFIX | DYNAMIC_SYMBOL_PREFIX
            if suffix.len() <= super::value::MAX_MANIFEST_NAME_BYTES =>
        {
            let encoded = [&[prefix], suffix].concat();
            match property_index::decode_key(&encoded, profile)? {
                OwnKey::Symbol(symbol) => Ok(ProjectionPropertyKey::Symbol(symbol)),
                OwnKey::DynamicSymbol(symbol) => Ok(ProjectionPropertyKey::DynamicSymbol(symbol)),
                OwnKey::String(_) => Err(corrupt("invalid projection symbol key")),
            }
        }
        _ => Err(corrupt("invalid projection property key")),
    }
}

fn value_edge(value: Value) -> Option<ProjectionEdge> {
    match value {
        Value::Object(id) => Some(ProjectionEdge::Object(id)),
        Value::Native(Native::ByteOut { identity, tag }) => {
            Some(ProjectionEdge::Endowment { identity, tag })
        }
        Value::Native(native) => Some(ProjectionEdge::Intrinsic(native)),
        Value::Symbol(symbol) => Some(ProjectionEdge::WellKnownSymbol(symbol)),
        Value::Undefined
        | Value::Null
        | Value::Bool(_)
        | Value::Number(_)
        | Value::String(_)
        | Value::BigInt(_) => None,
        Value::DynamicSymbol(symbol) => Some(ProjectionEdge::DynamicSymbol(symbol)),
    }
}

#[cfg(test)]
mod tests;
