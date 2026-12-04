use pigiron_intrinsic_manifest::{self as manifest, Id, SymbolId};

use crate::{compiler::ScriptProfile, realm_manifest::Id as ManifestId, store::StoreError};

use super::corrupt;

#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct ObjectId(u64);

impl ObjectId {
    pub(crate) fn nonzero(self) -> Option<core::num::NonZeroU64> {
        core::num::NonZeroU64::new(self.0)
    }

    pub fn to_bytes(self) -> [u8; 8] {
        self.0.to_be_bytes()
    }

    pub fn from_bytes(bytes: [u8; 8]) -> Self {
        Self(u64::from_be_bytes(bytes))
    }

    pub(crate) fn read(bytes: &[u8]) -> Result<Self, StoreError> {
        let id = Self::from_bytes(
            bytes
                .try_into()
                .map_err(|_| corrupt("invalid object identity"))?,
        );
        if id.0 == 0 {
            return Err(corrupt("zero object identity"));
        }
        Ok(id)
    }
}

impl From<core::num::NonZeroU64> for ObjectId {
    fn from(id: core::num::NonZeroU64) -> Self {
        Self(id.get())
    }
}

#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct DynamicSymbolId(core::num::NonZeroU64);

impl DynamicSymbolId {
    pub fn new(id: u64) -> Option<Self> {
        core::num::NonZeroU64::new(id).map(Self)
    }

    pub fn get(self) -> u64 {
        self.0.get()
    }

    pub fn to_bytes(self) -> [u8; 8] {
        self.get().to_be_bytes()
    }

    pub(crate) fn read(bytes: &[u8]) -> Result<Self, StoreError> {
        Self::new(super::u64_record(bytes)?).ok_or_else(|| corrupt("zero dynamic Symbol ID"))
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ErrorKind {
    TypeError,
    ReferenceError,
    RangeError,
    SyntaxError,
    Error,
    EvalError,
    URIError,
    AggregateError,
}

impl ErrorKind {
    pub fn name(self) -> &'static str {
        match self {
            Self::TypeError => "TypeError",
            Self::ReferenceError => "ReferenceError",
            Self::RangeError => "RangeError",
            Self::SyntaxError => "SyntaxError",
            Self::Error => "Error",
            Self::EvalError => "EvalError",
            Self::URIError => "URIError",
            Self::AggregateError => "AggregateError",
        }
    }

    pub(crate) fn prototype_name(self) -> &'static str {
        match self {
            Self::TypeError => "TypeError.prototype",
            Self::ReferenceError => "ReferenceError.prototype",
            Self::RangeError => "RangeError.prototype",
            Self::SyntaxError => "SyntaxError.prototype",
            Self::Error => "Error.prototype",
            Self::EvalError => "EvalError.prototype",
            Self::URIError => "URIError.prototype",
            Self::AggregateError => "AggregateError.prototype",
        }
    }

    pub(super) fn selector(self) -> Option<u8> {
        match self {
            Self::TypeError => Some(1),
            Self::ReferenceError => Some(2),
            Self::RangeError => Some(3),
            Self::SyntaxError => Some(4),
            _ => None,
        }
    }

    pub(super) fn extended_object_tag(self) -> Option<u8> {
        match self {
            Self::Error => Some(0x16),
            Self::EvalError => Some(0x17),
            Self::URIError => Some(0x18),
            Self::AggregateError => Some(0x19),
            _ => None,
        }
    }

    pub(super) fn read(selector: u8) -> Result<Self, StoreError> {
        match selector {
            1 => Ok(Self::TypeError),
            2 => Ok(Self::ReferenceError),
            3 => Ok(Self::RangeError),
            4 => Ok(Self::SyntaxError),
            _ => Err(corrupt("invalid Error kind selector")),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AdditionalIntrinsic(pub(crate) ManifestId);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Native {
    Map,
    MapGet,
    MapHas,
    MapSet,
    MapDelete,
    Uint8Array,
    Uint8ArraySubarray,
    ByteOut { identity: ObjectId, tag: u32 },
    ObjectToString,
    ObjectValueOf,
    Promise,
    PromiseThen,
    PromiseSpecies,
    PromisePrototype,
    ErrorConstructor(ErrorKind),
    ErrorPrototype(ErrorKind),
    Intrinsic(Id),
    AdditionalIntrinsic(AdditionalIntrinsic),
}

impl Native {
    // Resolve an admitted manifest identity to the same Native used by guest globals
    // and property descriptors, including intrinsics with legacy compact selectors.
    pub(crate) fn from_manifest_id(id: ManifestId) -> Self {
        use ErrorKind::*;
        match id.name() {
            "Map" => Self::Map,
            "Map.prototype.get" => Self::MapGet,
            "Map.prototype.has" => Self::MapHas,
            "Map.prototype.set" => Self::MapSet,
            "Map.prototype.delete" => Self::MapDelete,
            "Uint8Array" => Self::Uint8Array,
            "TypedArray.prototype.subarray" => Self::Uint8ArraySubarray,
            "Object.prototype.toString" => Self::ObjectToString,
            "Object.prototype.valueOf" => Self::ObjectValueOf,
            "Promise" => Self::Promise,
            "Promise.prototype.then" => Self::PromiseThen,
            "Promise.get [@@species]" => Self::PromiseSpecies,
            "Promise.prototype" => Self::PromisePrototype,
            "TypeError" => Self::ErrorConstructor(TypeError),
            "RangeError" => Self::ErrorConstructor(RangeError),
            "ReferenceError" => Self::ErrorConstructor(ReferenceError),
            "SyntaxError" => Self::ErrorConstructor(SyntaxError),
            "TypeError.prototype" => Self::ErrorPrototype(TypeError),
            "RangeError.prototype" => Self::ErrorPrototype(RangeError),
            "ReferenceError.prototype" => Self::ErrorPrototype(ReferenceError),
            "SyntaxError.prototype" => Self::ErrorPrototype(SyntaxError),
            _ => Self::manifest_reference(id),
        }
    }

    fn manifest_reference(id: ManifestId) -> Self {
        match manifest::v2::intrinsic(id.name()) {
            Some(shared) => Self::Intrinsic(shared),
            None => Self::AdditionalIntrinsic(AdditionalIntrinsic(id)),
        }
    }

    // Identity of a name-backed Native variant for manifest dispatch.
    pub(crate) fn manifest_id(self) -> Option<ManifestId> {
        match self {
            Self::Intrinsic(shared) => Some(shared.into()),
            Self::AdditionalIntrinsic(additional) => Some(additional.0),
            _ => None,
        }
    }

    pub(crate) fn intrinsic_identity(self) -> Option<ManifestId> {
        let name = match self {
            Self::Intrinsic(_) | Self::AdditionalIntrinsic(_) => return self.manifest_id(),
            Self::ByteOut { .. } => return None,
            Self::Map => "Map",
            Self::MapGet => "Map.prototype.get",
            Self::MapHas => "Map.prototype.has",
            Self::MapSet => "Map.prototype.set",
            Self::MapDelete => "Map.prototype.delete",
            Self::Uint8Array => "Uint8Array",
            Self::Uint8ArraySubarray => "TypedArray.prototype.subarray",
            Self::ObjectToString => "Object.prototype.toString",
            Self::ObjectValueOf => "Object.prototype.valueOf",
            Self::Promise => "Promise",
            Self::PromiseThen => "Promise.prototype.then",
            Self::PromiseSpecies => "Promise.get [@@species]",
            Self::PromisePrototype => "Promise.prototype",
            Self::ErrorConstructor(kind) => kind.name(),
            Self::ErrorPrototype(kind) => kind.prototype_name(),
        };
        manifest::intrinsic(name).map(ManifestId::from)
    }

    pub(crate) fn error_constructor_kind(self, profile: ScriptProfile) -> Option<ErrorKind> {
        match self {
            Self::ErrorConstructor(ErrorKind::AggregateError)
                if !profile.supports_aggregate_error() =>
            {
                None
            }
            Self::ErrorConstructor(kind) => Some(kind),
            _ => match self.manifest_id()?.name() {
                "Error" => Some(ErrorKind::Error),
                "EvalError" => Some(ErrorKind::EvalError),
                "URIError" => Some(ErrorKind::URIError),
                "AggregateError" if profile.supports_aggregate_error() => {
                    Some(ErrorKind::AggregateError)
                }
                _ => None,
            },
        }
    }

    pub(crate) fn is_callable(self, profile: ScriptProfile) -> bool {
        match self {
            Self::PromisePrototype | Self::ErrorPrototype(_) => false,
            Self::Intrinsic(_) | Self::AdditionalIntrinsic(_) => {
                profile.has_bindings()
                    && profile
                        .manifest()
                        .object(self.manifest_id().expect("manifest intrinsic"))
                        .is_some_and(|object| object.call != manifest::Dispatch::Absent)
            }
            _ => true,
        }
    }
}

/// Immutable signed magnitude in the canonical checkpoint representation.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BigInt(std::sync::Arc<[u8]>);

impl BigInt {
    pub(super) fn validate(payload: &[u8]) -> Result<(), StoreError> {
        if payload.len() > crate::compiler::bigint_literal::MAX_BIGINT_PAYLOAD {
            return Err(corrupt("oversized BigInt Value payload"));
        }
        pigiron_bigint_representation::view_payload(payload)
            .map(|_| ())
            .map_err(|_| corrupt("noncanonical BigInt Value payload"))
    }

    /// Read a sign byte and minimal big-endian magnitude. Validate before copying.
    pub fn from_payload(payload: &[u8]) -> Result<Self, StoreError> {
        Self::validate(payload)?;
        Ok(Self(payload.into()))
    }

    pub(crate) fn from_shared(payload: std::sync::Arc<[u8]>) -> Result<Self, StoreError> {
        Self::validate(&payload)?;
        Ok(Self(payload))
    }

    pub(crate) fn negated(&self) -> Self {
        if self.len() == 1 {
            return self.clone();
        }
        let mut result = self.to_vec();
        result[0] ^= 1;
        Self(result.into())
    }
}

impl std::ops::Deref for BigInt {
    type Target = [u8];

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Undefined,
    Null,
    Bool(bool),
    Number(f64),
    BigInt(BigInt),
    String(Vec<u16>),
    Object(ObjectId),
    Native(Native),
    Symbol(SymbolId),
    DynamicSymbol(DynamicSymbolId),
}

impl From<&str> for Value {
    fn from(text: &str) -> Self {
        Self::String(text.encode_utf16().collect())
    }
}

// Stable canonical manifest names avoid renumbering persisted values when the
// generated graph inserts, removes or rearranges an unrelated entry.
pub(super) const MAX_MANIFEST_NAME_BYTES: usize = 128;
pub(super) const MAX_REFERENCE_BYTES: usize = 2 + MAX_MANIFEST_NAME_BYTES;
pub(super) const INTRINSIC_SELECTOR: u8 = 17;

pub(super) fn encode_intrinsic_reference(id: ManifestId) -> Vec<u8> {
    let mut record = vec![7, INTRINSIC_SELECTOR];
    record.extend(id.name().as_bytes());
    record
}

pub(super) fn is_manifest_native_reference(record: &[u8]) -> bool {
    matches!(record, [7, INTRINSIC_SELECTOR, ..])
}
pub(super) const SYMBOL_TAG: u8 = 11;
pub(super) const DYNAMIC_SYMBOL_TAG: u8 = 12;
pub(crate) const BIGINT_TAG: u8 = 13;

#[cfg(any(feature = "checkpoint-transfer", test))]
pub(super) fn is_profiled_transfer_reference(record: &[u8], profile: ScriptProfile) -> bool {
    // req: STRCCA-ABI-1, INTRINSIC-ARRCB-ID-1
    // Validate the native tag even if a malformed selector no longer marks a named reference.
    (profile.includes(ScriptProfile::StringCharCodeAt48) && matches!(record, [7, ..]))
        || (profile.has_proxy() && matches!(record, [6 | SYMBOL_TAG, ..]))
        || is_manifest_native_reference(record)
        || matches!(record.first(), Some(&DYNAMIC_SYMBOL_TAG | &BIGINT_TAG))
}

fn manifest_name(bytes: &[u8]) -> Result<&str, StoreError> {
    if bytes.is_empty() || bytes.len() > MAX_MANIFEST_NAME_BYTES {
        return Err(corrupt("invalid manifest identity length"));
    }
    core::str::from_utf8(bytes).map_err(|_| corrupt("invalid manifest identity encoding"))
}

const NAN: u64 = 0x7ff8_0000_0000_0000;

pub(super) fn encode_number(number: f64) -> [u8; 8] {
    let bits = if number.is_nan() {
        NAN
    } else {
        number.to_bits()
    };
    bits.to_be_bytes()
}

pub(super) fn decode_number(bytes: [u8; 8]) -> Result<f64, StoreError> {
    let bits = u64::from_be_bytes(bytes);
    let number = f64::from_bits(bits);
    if number.is_nan() && bits != NAN {
        return Err(corrupt("noncanonical Number NaN"));
    }
    Ok(number)
}

pub fn encode_value(value: &Value) -> Vec<u8> {
    let mut record = Vec::new();
    match value {
        Value::Undefined => record.push(0),
        Value::Null => record.push(1),
        Value::Bool(false) => record.push(2),
        Value::Bool(true) => record.push(3),
        Value::Number(number) => {
            record.push(4);
            record.extend(encode_number(*number));
        }
        Value::BigInt(payload) => {
            record.push(BIGINT_TAG);
            record.extend_from_slice(payload);
        }
        Value::String(string) => {
            record.push(5);
            record.extend(string.iter().flat_map(|unit| unit.to_be_bytes()));
        }
        Value::Object(id) => {
            record.push(6);
            record.extend(id.to_bytes());
        }
        Value::Native(native) => {
            record.push(7);
            match native {
                Native::Map => record.push(1),
                Native::MapGet => record.push(2),
                Native::MapHas => record.push(3),
                Native::MapSet => record.push(4),
                Native::MapDelete => record.push(5),
                Native::Uint8Array => record.push(6),
                Native::Uint8ArraySubarray => record.push(7),
                Native::ByteOut { identity, tag } => {
                    record.push(8);
                    record.extend(identity.to_bytes());
                    record.extend(tag.to_be_bytes());
                }
                Native::ObjectToString => record.push(9),
                Native::ObjectValueOf => record.push(10),
                Native::Promise => record.push(11),
                Native::PromiseThen => record.push(12),
                Native::PromiseSpecies => record.push(13),
                Native::PromisePrototype => record.push(14),
                Native::ErrorConstructor(kind) | Native::ErrorPrototype(kind) => {
                    if let Some(selector) = kind.selector() {
                        let role = if matches!(native, Native::ErrorConstructor(_)) {
                            15
                        } else {
                            16
                        };
                        record.extend([role, selector]);
                    } else {
                        let id = native
                            .intrinsic_identity()
                            .expect("Error intrinsic identity");
                        return encode_intrinsic_reference(id);
                    }
                }
                Native::Intrinsic(_) | Native::AdditionalIntrinsic(_) => {
                    let id = native.manifest_id().expect("manifest intrinsic");
                    return encode_intrinsic_reference(id);
                }
            }
        }
        Value::DynamicSymbol(id) => {
            record.push(DYNAMIC_SYMBOL_TAG);
            record.extend(id.to_bytes());
        }
        Value::Symbol(id) => {
            record.push(SYMBOL_TAG);
            record.extend(id.name().as_bytes());
        }
    }
    record
}

/// Width of the canonical Heap Value, without materializing its encoding.
pub(crate) fn encoded_value_width(value: &Value) -> usize {
    match value {
        Value::Undefined | Value::Null | Value::Bool(_) => 1,
        Value::Number(_) | Value::Object(_) | Value::DynamicSymbol(_) => 9,
        Value::String(units) => 1 + 2 * units.len(),
        Value::BigInt(payload) => 1 + payload.len(),
        Value::Symbol(id) => 1 + id.name().len(),
        Value::Native(native) => match native {
            Native::ByteOut { .. } => 14,
            Native::ErrorConstructor(kind) | Native::ErrorPrototype(kind)
                if kind.selector().is_some() =>
            {
                3
            }
            Native::ErrorConstructor(_)
            | Native::ErrorPrototype(_)
            | Native::Intrinsic(_)
            | Native::AdditionalIntrinsic(_) => {
                2 + native
                    .intrinsic_identity()
                    .expect("intrinsic identity")
                    .name()
                    .len()
            }
            Native::Map
            | Native::MapGet
            | Native::MapHas
            | Native::MapSet
            | Native::MapDelete
            | Native::Uint8Array
            | Native::Uint8ArraySubarray
            | Native::ObjectToString
            | Native::ObjectValueOf
            | Native::Promise
            | Native::PromiseThen
            | Native::PromiseSpecies
            | Native::PromisePrototype => 2,
        },
    }
}

pub(super) fn encode_map_key(value: &Value) -> Vec<u8> {
    match value {
        Value::Number(number) if *number == 0.0 => encode_value(&Value::Number(0.0)),
        Value::Native(native) => encode_value(&Value::Native(
            native
                .manifest_id()
                .map_or(*native, Native::from_manifest_id),
        )),
        _ => encode_value(value),
    }
}

pub fn decode_value(record: &[u8]) -> Result<Value, StoreError> {
    decode_value_for_profile(record, ScriptProfile::Bindings)
}

pub(crate) fn decode_value_for_profile(
    record: &[u8],
    profile: ScriptProfile,
) -> Result<Value, StoreError> {
    if !profile.has_bindings() && matches!(record, [SYMBOL_TAG, ..] | [7, INTRINSIC_SELECTOR, ..]) {
        return Err(corrupt("value requires the Script bindings profile"));
    }
    let manifest = profile.manifest();
    match record {
        [0] => Ok(Value::Undefined),
        [1] => Ok(Value::Null),
        [2] => Ok(Value::Bool(false)),
        [3] => Ok(Value::Bool(true)),
        [4, rest @ ..] if rest.len() == 8 => {
            decode_number(rest.try_into().expect("eight bytes")).map(Value::Number)
        }
        [5, rest @ ..] if rest.len() % 2 == 0 => Ok(Value::String(
            rest.chunks_exact(2)
                .map(|unit| u16::from_be_bytes([unit[0], unit[1]]))
                .collect(),
        )),
        [6, rest @ ..] => Ok(Value::Object(ObjectId::read(rest)?)),
        [7, rest @ ..] => Ok(Value::Native(match rest {
            [1] => Native::Map,
            [2] => Native::MapGet,
            [3] => Native::MapHas,
            [4] => Native::MapSet,
            [5] => Native::MapDelete,
            [6] => Native::Uint8Array,
            [7] => Native::Uint8ArraySubarray,
            [8, authority @ .., a, b, c, d] if authority.len() == 8 => Native::ByteOut {
                identity: ObjectId::read(authority)?,
                tag: u32::from_be_bytes([*a, *b, *c, *d]),
            },
            [9] => Native::ObjectToString,
            [10] => Native::ObjectValueOf,
            [11] => Native::Promise,
            [12] => Native::PromiseThen,
            [13] => Native::PromiseSpecies,
            [14] => Native::PromisePrototype,
            [15, kind] => Native::ErrorConstructor(ErrorKind::read(*kind)?),
            [16, kind] => Native::ErrorPrototype(ErrorKind::read(*kind)?),
            [INTRINSIC_SELECTOR, name @ ..] => Native::from_manifest_id(
                manifest
                    .intrinsic(manifest_name(name)?)
                    .ok_or_else(|| corrupt("unknown intrinsic identity"))?,
            ),
            _ => return Err(corrupt("invalid native selector")),
        })),
        [DYNAMIC_SYMBOL_TAG, id @ ..] if profile.has_guest_symbols() => {
            Ok(Value::DynamicSymbol(DynamicSymbolId::read(id)?))
        }
        [BIGINT_TAG, payload @ ..] if profile.supports_bigint_primitive() => {
            BigInt::from_payload(payload).map(Value::BigInt)
        }
        [SYMBOL_TAG, name @ ..] => manifest
            .symbol(manifest_name(name)?)
            .map(Value::Symbol)
            .ok_or_else(|| corrupt("unknown symbol identity")),
        _ => Err(corrupt("invalid value record")),
    }
}

#[cfg(test)]
#[path = "value/string_code_units_tests.rs"]
mod string_code_units_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::heap::{Heap, ObjectKind};
    use crate::store::{MemoryStore, Store, StoreGroup};

    #[test]
    fn saved_typed_array_set_is_admitted_only_by_its_manifest() {
        let name = "TypedArray.prototype.set";
        let mut record = vec![7, 17];
        record.extend_from_slice(name.as_bytes());
        let profile = ScriptProfile::TypedArraySet51;
        let id = profile.manifest().intrinsic(name).unwrap();
        let method = Value::Native(Native::from_manifest_id(id));
        assert_eq!(encode_value(&method), record);
        assert_eq!(decode_value_for_profile(&record, profile).unwrap(), method);

        for id in 1..profile as u16 {
            let earlier = ScriptProfile::from_id(id).unwrap();
            assert!(earlier.manifest().intrinsic(name).is_none());
            assert!(decode_value_for_profile(&record, earlier).is_err());
        }
        record.push(0);
        assert!(decode_value_for_profile(&record, profile).is_err());
        assert!(decode_value_for_profile(&[7, 51], profile).is_err());
    }

    #[test]
    fn compact_intrinsics_share_name_identity_in_bindings_profiles() {
        for profile in [
            ScriptProfile::Bindings,
            ScriptProfile::Iterators,
            ScriptProfile::MapIteration,
            ScriptProfile::BindingPatterns,
            ScriptProfile::StringIterators,
            ScriptProfile::PromiseMethods,
            ScriptProfile::ForIn,
            ScriptProfile::ReflectionKeys,
        ] {
            for (name, native) in [
                ("Map", Native::Map),
                ("Map.prototype.get", Native::MapGet),
                ("Map.prototype.has", Native::MapHas),
                ("Map.prototype.set", Native::MapSet),
                ("Map.prototype.delete", Native::MapDelete),
                ("Uint8Array", Native::Uint8Array),
                ("TypedArray.prototype.subarray", Native::Uint8ArraySubarray),
                ("Object.prototype.toString", Native::ObjectToString),
                ("Object.prototype.valueOf", Native::ObjectValueOf),
                ("Promise", Native::Promise),
                ("Promise.prototype.then", Native::PromiseThen),
                ("Promise.get [@@species]", Native::PromiseSpecies),
                ("Promise.prototype", Native::PromisePrototype),
            ] {
                let id = profile.manifest().intrinsic(name).unwrap();
                let alias = Value::Native(Native::manifest_reference(id));
                let canonical = Value::Native(native);
                let named = encode_value(&alias);
                let compact = encode_value(&canonical);
                assert_ne!(named, compact);
                assert_eq!(
                    decode_value_for_profile(&named, profile).unwrap(),
                    canonical
                );
                assert_eq!(
                    decode_value_for_profile(&compact, profile).unwrap(),
                    canonical
                );
                assert_eq!(encode_map_key(&alias), compact);
            }
        }
    }

    #[test]
    fn native_error_value_selectors_are_stable() {
        for (constructor, prototype) in [
            ("Error", "Error.prototype"),
            ("EvalError", "EvalError.prototype"),
            ("URIError", "URIError.prototype"),
        ] {
            for name in [constructor, prototype] {
                let named = [&[7, 17][..], name.as_bytes()].concat();
                for profile in [ScriptProfile::SetComposition, ScriptProfile::NativeErrors] {
                    let decoded = decode_value_for_profile(&named, profile).unwrap();
                    assert_eq!(encode_value(&decoded), named);
                    assert_eq!(encode_map_key(&decoded), named);
                }
            }
        }
        for (selector, kind) in [
            (1, ErrorKind::TypeError),
            (2, ErrorKind::ReferenceError),
            (3, ErrorKind::RangeError),
            (4, ErrorKind::SyntaxError),
        ] {
            for (role, name, native) in [
                (15, kind.name(), Native::ErrorConstructor(kind)),
                (16, kind.prototype_name(), Native::ErrorPrototype(kind)),
            ] {
                let named = [&[7, 17][..], name.as_bytes()].concat();
                let canonical = Value::Native(native);
                let compact = [7, role, selector];
                assert_eq!(encode_value(&canonical), compact);
                assert_eq!(
                    decode_value_for_profile(&named, ScriptProfile::NativeErrors).unwrap(),
                    canonical
                );
                assert_eq!(
                    decode_value_for_profile(&compact, ScriptProfile::NativeErrors).unwrap(),
                    canonical
                );
                assert!(
                    decode_value_for_profile(&[7, role, 5], ScriptProfile::NativeErrors).is_err()
                );
            }
        }
    }

    #[test]
    fn promise_methods_require_the_declaring_manifest() {
        let profile = ScriptProfile::PromiseMethods;
        for name in ["Promise.prototype.catch", "Promise.prototype.finally"] {
            let id = profile.manifest().intrinsic(name).unwrap();
            let encoded = encode_intrinsic_reference(id);
            let value = decode_value_for_profile(&encoded, profile).unwrap();
            assert_eq!(encode_value(&value), encoded);
            for old in [
                ScriptProfile::Core,
                ScriptProfile::Promise,
                ScriptProfile::Async,
                ScriptProfile::Exception,
                ScriptProfile::Bindings,
                ScriptProfile::Iterators,
                ScriptProfile::MapIteration,
                ScriptProfile::BindingPatterns,
                ScriptProfile::StringIterators,
            ] {
                assert!(old.manifest().intrinsic(name).is_none());
                assert!(old.manifest().object(id).is_none());
                assert!(decode_value_for_profile(&encoded, old).is_err());
            }
        }
    }

    #[test]
    fn string_iterator_references_require_their_declared_profile() {
        for name in [
            "String.prototype[@@iterator]",
            "StringIteratorPrototype",
            "StringIteratorPrototype.next",
        ] {
            let current = ScriptProfile::StringIterators;
            let id = current.manifest().intrinsic(name).unwrap();
            let encoded = encode_intrinsic_reference(id);
            let reference = decode_value_for_profile(&encoded, current).unwrap();
            assert_eq!(encode_value(&reference), encoded);
            for old in [
                ScriptProfile::Core,
                ScriptProfile::Promise,
                ScriptProfile::Async,
                ScriptProfile::Exception,
                ScriptProfile::Bindings,
                ScriptProfile::Iterators,
                ScriptProfile::MapIteration,
                ScriptProfile::BindingPatterns,
            ] {
                assert!(old.manifest().intrinsic(name).is_none());
                assert!(old.manifest().object(id).is_none());
                assert!(decode_value_for_profile(&encoded, old).is_err());
            }
        }
    }

    #[test]
    fn exact_math_names_use_only_the_v7_manifest() {
        let profile = ScriptProfile::ExactMath;
        let predecessor = ScriptProfile::ObjectMethods;
        for id in pigiron_intrinsic_manifest_v7::objects()
            .iter()
            .filter(|id| id.as_v6().is_none())
        {
            let name = id.name();
            let canonical = profile.manifest().intrinsic(name).unwrap();
            let encoded = encode_intrinsic_reference(canonical);
            assert_eq!(encoded, [b"\x07\x11".as_slice(), name.as_bytes()].concat());
            let restored = decode_value_for_profile(&encoded, profile).unwrap();
            let Value::Native(native) = restored else {
                panic!("Math reference did not restore a native identity");
            };
            assert_eq!(native.intrinsic_identity(), Some(canonical));
            assert_eq!(native.is_callable(profile), name != "Math");
            assert_eq!(encode_value(&Value::Native(native)), encoded);
            assert!(predecessor.manifest().intrinsic(name).is_none());
            assert!(predecessor.manifest().object(canonical).is_none());
            assert!(decode_value_for_profile(&encoded, predecessor).is_err());
        }
        for reserved_or_unknown in [
            b"\x07\x11Math.random".as_slice(),
            b"\x07\x11Math.hypot",
            b"\x07\x11Math.max\0",
        ] {
            assert!(decode_value_for_profile(reserved_or_unknown, profile).is_err());
        }
        let predecessor_intrinsic = b"\x07\x11Object.getOwnPropertyNames";
        assert_eq!(
            decode_value_for_profile(predecessor_intrinsic, predecessor).unwrap(),
            decode_value_for_profile(predecessor_intrinsic, profile).unwrap()
        );
    }

    #[test]
    fn typed_iterator_checkpoint_names_follow_the_selected_manifest() {
        let old = ScriptProfile::TemplateLiterals;
        let current = ScriptProfile::Uint8ArrayIteration;
        for name in [
            "TypedArray.prototype.entries",
            "TypedArray.prototype.keys",
            "TypedArray.prototype.values",
        ] {
            let encoded = [b"\x07\x11".as_slice(), name.as_bytes()].concat();
            let id = current.manifest().intrinsic(name).unwrap();
            let method = Value::Native(Native::from_manifest_id(id));
            assert_eq!(encode_value(&method), encoded);
            assert_eq!(decode_value_for_profile(&encoded, current).unwrap(), method);
            assert!(decode_value_for_profile(&encoded, old).is_err());
        }
        let alias = b"\x07\x11TypedArray.prototype.Symbol.iterator";
        assert!(decode_value_for_profile(alias, current).is_err());
        let inherited = b"\x07\x11Array.prototype.values";
        assert_eq!(
            decode_value_for_profile(inherited, current).unwrap(),
            decode_value_for_profile(inherited, old).unwrap()
        );
    }

    #[test]
    fn array_method_names_use_only_the_v8_manifest() {
        let profile = ScriptProfile::ArrayMethods;
        let predecessor = ScriptProfile::ExactMath;
        for name in [
            "Array.isArray",
            "Array.prototype.forEach",
            "Array.prototype.pop",
            "Array.prototype.push",
        ] {
            let id = profile.manifest().intrinsic(name).unwrap();
            let encoded = encode_intrinsic_reference(id);
            assert_eq!(encoded, [b"\x07\x11".as_slice(), name.as_bytes()].concat());
            let restored = decode_value_for_profile(&encoded, profile).unwrap();
            let Value::Native(native) = restored else {
                panic!("Array method did not restore as a native identity");
            };
            assert_eq!(native.intrinsic_identity(), Some(id));
            assert!(native.is_callable(profile));
            assert_eq!(encode_value(&Value::Native(native)), encoded);
            assert!(predecessor.manifest().intrinsic(name).is_none());
            assert!(predecessor.manifest().object(id).is_none());
            assert!(decode_value_for_profile(&encoded, predecessor).is_err());
        }
        for name in [
            b"\x07\x11Array.prototype.foreach".as_slice(),
            b"\x07\x11Array.prototype.push\0",
        ] {
            assert!(decode_value_for_profile(name, profile).is_err());
        }
        for name in [
            b"\x07\x11Array".as_slice(),
            b"\x07\x11Array.prototype",
            b"\x07\x11Array.prototype.values",
            b"\x07\x11Math.max",
        ] {
            assert_eq!(
                decode_value_for_profile(name, predecessor).unwrap(),
                decode_value_for_profile(name, profile).unwrap()
            );
        }
    }

    #[test]
    fn canonical_manifest_keys_are_bounded_and_distinct() {
        for id in manifest::objects() {
            let value = Value::Native(Native::Intrinsic(*id));
            let encoded = encode_value(&value);
            assert!(encoded.len() <= MAX_REFERENCE_BYTES);
            let decoded = decode_value(&encoded).unwrap();
            let Value::Native(native) = decoded else {
                panic!("manifest name did not decode to a Native");
            };
            assert_eq!(native.intrinsic_identity().unwrap().name(), id.name());
            assert_eq!(encode_map_key(&decoded), encode_map_key(&value));
        }
        for id in manifest::symbols() {
            let value = Value::Symbol(*id);
            let encoded = encode_value(&value);
            assert!(encoded.len() <= MAX_REFERENCE_BYTES);
            assert_eq!(decode_value(&encoded).unwrap(), value);
        }

        let intrinsic = Value::Native(Native::Intrinsic(manifest::intrinsic("Object").unwrap()));
        let symbol = Value::Symbol(manifest::symbol("hasInstance").unwrap());
        assert_eq!(
            encode_value(&intrinsic),
            [b"\x07\x11".as_slice(), b"Object"].concat()
        );
        assert_eq!(encode_value(&symbol), b"\x0bhasInstance");
        assert!(decode_value_for_profile(&encode_value(&intrinsic), ScriptProfile::Core).is_err());
        assert!(decode_value_for_profile(&encode_value(&symbol), ScriptProfile::Core).is_err());
        assert_eq!(encode_value(&Value::Native(Native::Map)), [7, 1]);
        assert_eq!(
            encode_value(&Value::Native(Native::PromisePrototype)),
            [7, 14]
        );

        for malformed in [
            &[7, 17][..],
            b"\x07\x11Object\0",
            b"\x07\x11\xff",
            b"\x0bSymbol.hasInstance",
            &[11; MAX_MANIFEST_NAME_BYTES + 2],
        ] {
            assert!(decode_value(malformed).is_err());
        }

        let store = MemoryStore::new();
        let mut group = store.begin(None).unwrap();
        group.enable_bindings_format().unwrap();
        group.begin_delivery().unwrap();
        let mut heap = Heap::new(&mut group);
        let map = heap.allocate(ObjectKind::Map).unwrap();
        let strings = [Value::from("Symbol.hasInstance"), Value::from("Object")];
        let keys = [symbol, intrinsic];
        for (key, spelling) in keys.iter().zip(strings.iter()) {
            heap.map_set(map, key, spelling).unwrap();
            assert_eq!(heap.map_get(map, key).unwrap(), *spelling);
            assert!(!heap.map_has(map, spelling).unwrap());
        }
        assert_eq!(heap.map_size(map).unwrap(), 2);
    }
}
