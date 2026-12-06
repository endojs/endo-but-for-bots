//! Point-addressed guest records staged in the active checkpoint group.

pub(crate) mod arguments;
mod array_iterator;
pub(crate) mod arrow_new_target;
pub(crate) mod async_from_sync;
pub(crate) mod async_generators;
pub(crate) mod bigint_wrapper;
pub(crate) mod bound_function;
mod boxed_scalar;
mod bytes;
#[cfg(feature = "checkpoint-transfer")]
pub(crate) mod class_transfer;
pub(crate) mod classes;
mod compartment;
pub(crate) mod continuation;
pub(crate) mod derived;
#[cfg(feature = "checkpoint-transfer")]
mod expression_transfer;
pub(crate) mod finalization_cells;
pub(crate) mod finalization_reachability;
pub(crate) mod for_in;
#[cfg(feature = "checkpoint-transfer")]
pub(crate) mod generator_transfer;
mod indexed_map;
#[cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]
pub(crate) mod inventory;
mod map;
mod map_iterator;
pub(crate) mod method_home;
#[cfg(feature = "checkpoint-transfer")]
pub(crate) mod method_transfer;
pub(crate) mod private_classes;
pub(crate) mod profile_publication;
#[cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]
pub mod projection;
pub(crate) mod promise;
pub(crate) mod promise_aggregate;
pub(crate) mod promise_combinators;
pub(crate) mod promise_finally;
mod property;
mod property_index;
mod proxy;
pub(crate) mod regexp;
mod set;
pub(crate) mod spread;
mod string_iterator;
mod string_object;
pub(crate) mod symbol;
pub(crate) mod template_literals;
#[cfg(test)]
mod test_trace;
mod value;
pub(crate) mod weak;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) mod weak_publication;

pub(crate) use array_iterator::{ArrayIterationKind, ArrayIteratorCursor, MAX_ITERATION_LENGTH};
#[cfg(feature = "checkpoint-transfer")]
pub(crate) use boxed_scalar::validate_transfer_point as validate_boxed_scalar_transfer_point;
pub(crate) use boxed_scalar::BoxedScalarData;
pub use bytes::Uint8View;
pub(crate) use compartment::{compartment_key, guest_key, GuestCompartment};
pub(crate) use indexed_map::{MapOp, MapWorkError};
pub(crate) use map_iterator::{MapIterationKind, MapIteratorCursor};
pub(crate) use property::WritebackWork;
pub(crate) use property::{
    DescriptorValueRead, OwnKeyData, OwnProperty, PropertyReadWork, SymbolKey,
};
pub(crate) use property_index::{KeyScanWork, OwnKey};
#[cfg(all(
    feature = "checkpoint-transfer",
    feature = "native-sqlite",
    not(target_arch = "wasm32")
))]
pub(crate) use proxy::transfer::reject_proxy_headers as reject_proxy_transfer_headers;
#[cfg(feature = "checkpoint-transfer")]
pub(crate) use proxy::transfer::validate_transfer as validate_proxy_transfer;
#[cfg(feature = "checkpoint-transfer")]
pub(crate) use set::validate_transfer as validate_set_transfer;
pub(crate) use set::{
    SetBuilder, SetCapture, SetData, SetHeapError, SetIterationKind, SetIteratorCursor, SetScratch,
    SetValueKey,
};
#[cfg(feature = "checkpoint-transfer")]
pub(crate) use string_iterator::validate_transfer_point as validate_string_iterator_transfer_point;
pub(crate) use string_object::{
    string_index, string_index_descriptor, string_length_descriptor, MAX_STRING_UNITS,
};
pub(crate) use value::BIGINT_TAG;
pub use value::{
    decode_value, encode_value, BigInt, DynamicSymbolId, ErrorKind, Native, ObjectId, Value,
};
pub(crate) use value::{decode_value_for_profile, encoded_value_width};

use crate::store::{problem, Change, PointKey, Space, StoreError, StoreErrorKind, StoreGroup};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ObjectKind {
    Ordinary,
    Arguments,
    SymbolWrapper,
    BooleanWrapper,
    NumberWrapper,
    BigIntWrapper,
    Map,
    Set,
    WeakMap,
    WeakSet,
    FinalizationRegistry,
    Array,
    Function,
    Uint8Array,
    ArrayBuffer,
    Promise,
    Error(ErrorKind),
    String,
    ArrayIterator,
    MapIterator,
    SetIterator,
    StringIterator,
    Generator,
    RegExp,
    Proxy,
    ProxyRevoker,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum GeneratorStatus {
    Start = 0,
    Yield = 1,
    Completed = 2,
}

pub(crate) const CONSTRUCTIBLE_CLOSURE_TAG: u8 = 0x0e;
const ARGUMENTS_OBJECT_TAG: u8 = 0x1d;
pub(crate) const FINALIZATION_REGISTRY_TAG: u8 = 0x27;

#[derive(Clone, Copy)]
enum Object {
    Ordinary,
    Arguments,
    DerivedScope,
    SymbolWrapper,
    BigIntWrapper,
    BoxedScalar(BoxedScalarData),
    Map { size: u64, next_ordinal: u64 },
    IndexedMap(indexed_map::MapMetadata),
    Set(set::SetMetadata),
    WeakMap,
    WeakSet,
    FinalizationRegistry,
    Array(u32),
    Function,
    PromiseFinallyFunction,
    PromiseCombinatorElement,
    ConstructibleClosure,
    MethodFunction,
    BoundFunction { constructible: bool },
    Uint8Array(Uint8View),
    ArrayBuffer(u32),
    Promise,
    Error(ErrorKind),
    String(u32),
    ArrayIterator(ArrayIterationKind),
    MapIterator(MapIterationKind),
    SetIterator(SetIterationKind),
    StringIterator,
    Generator(GeneratorStatus),
    AsyncGenerator,
    RegExp,
    Proxy(pigiron_proxy_slots::ProxyKind),
    ProxyRevoker,
}

impl Object {
    fn kind(self) -> ObjectKind {
        match self {
            Self::Ordinary | Self::DerivedScope | Self::AsyncGenerator => ObjectKind::Ordinary,
            Self::RegExp => ObjectKind::RegExp,
            Self::Proxy(_) => ObjectKind::Proxy,
            Self::ProxyRevoker => ObjectKind::ProxyRevoker,
            Self::Arguments => ObjectKind::Arguments,
            Self::Generator(_) => ObjectKind::Generator,
            Self::SymbolWrapper => ObjectKind::SymbolWrapper,
            Self::BigIntWrapper => ObjectKind::BigIntWrapper,
            Self::BoxedScalar(BoxedScalarData::Boolean(_)) => ObjectKind::BooleanWrapper,
            Self::BoxedScalar(BoxedScalarData::Number(_)) => ObjectKind::NumberWrapper,
            Self::Map { .. } | Self::IndexedMap(_) => ObjectKind::Map,
            Self::Set(_) => ObjectKind::Set,
            Self::WeakMap => ObjectKind::WeakMap,
            Self::WeakSet => ObjectKind::WeakSet,
            Self::FinalizationRegistry => ObjectKind::FinalizationRegistry,
            Self::Array(_) => ObjectKind::Array,
            Self::Function
            | Self::PromiseFinallyFunction
            | Self::PromiseCombinatorElement
            | Self::ConstructibleClosure
            | Self::MethodFunction
            | Self::BoundFunction { .. } => ObjectKind::Function,
            Self::Uint8Array(_) => ObjectKind::Uint8Array,
            Self::ArrayBuffer(_) => ObjectKind::ArrayBuffer,
            Self::Promise => ObjectKind::Promise,
            Self::Error(kind) => ObjectKind::Error(kind),
            Self::String(_) => ObjectKind::String,
            Self::ArrayIterator(_) => ObjectKind::ArrayIterator,
            Self::MapIterator(_) => ObjectKind::MapIterator,
            Self::StringIterator => ObjectKind::StringIterator,
            Self::SetIterator(_) => ObjectKind::SetIterator,
        }
    }

    fn is_callable(self) -> bool {
        match self {
            Self::Proxy(kind) => kind.is_callable(),
            Self::ProxyRevoker => true,
            _ => self.kind() == ObjectKind::Function,
        }
    }

    fn encode(self) -> Vec<u8> {
        match self {
            Self::Ordinary => vec![1],
            Self::AsyncGenerator => vec![async_generators::OBJECT_TAG],
            Self::RegExp => vec![regexp::OBJECT_TAG],
            Self::Proxy(_) | Self::ProxyRevoker => {
                unreachable!("Proxy metadata must be encoded with its slot state")
            }
            Self::DerivedScope => vec![derived::DERIVED_SCOPE_TAG],
            Self::Arguments => vec![ARGUMENTS_OBJECT_TAG],
            Self::Generator(status) => vec![0x1a, status as u8],
            Self::SymbolWrapper => vec![symbol::WRAPPER_TAG],
            Self::BigIntWrapper => vec![bigint_wrapper::WRAPPER_TAG],
            Self::BoxedScalar(data) => data.encode(),
            Self::Map { size, next_ordinal } => {
                let mut record = vec![2];
                record.extend(size.to_be_bytes());
                record.extend(next_ordinal.to_be_bytes());
                record
            }
            Self::IndexedMap(metadata) => metadata.encode(),
            Self::Set(metadata) => metadata.encode(),
            Self::WeakMap => vec![weak::MAP_TAG],
            Self::WeakSet => vec![weak::SET_TAG],
            Self::FinalizationRegistry => vec![FINALIZATION_REGISTRY_TAG],
            Self::Array(length) => tagged(3, length.to_be_bytes()),
            Self::Function => vec![4],
            Self::ConstructibleClosure => vec![CONSTRUCTIBLE_CLOSURE_TAG],
            Self::MethodFunction => vec![method_home::METHOD_FUNCTION_TAG],
            Self::BoundFunction { constructible } => {
                vec![bound_function::OBJECT_TAG, u8::from(constructible)]
            }
            Self::PromiseCombinatorElement => vec![promise_combinators::OBJECT_TAG],
            Self::PromiseFinallyFunction => vec![promise_finally::OBJECT_TAG],
            Self::Uint8Array(view) => {
                let mut record = tagged(5, view.buffer.to_bytes());
                record.extend(view.offset.to_be_bytes());
                record.extend(view.length.to_be_bytes());
                record
            }
            Self::ArrayBuffer(length) => tagged(6, length.to_be_bytes()),
            Self::Promise => vec![7],
            Self::Error(kind) => match kind.extended_object_tag() {
                Some(tag) => vec![tag],
                None => vec![8, kind.selector().expect("compact Error kind")],
            },
            Self::String(length) => tagged(9, length.to_be_bytes()),
            Self::ArrayIterator(kind) => vec![10, kind as u8],
            Self::MapIterator(kind) => vec![11, kind as u8],
            Self::StringIterator => vec![string_iterator::OBJECT_TAG],
            Self::SetIterator(kind) => vec![set::ITERATOR_TAG, kind as u8],
        }
    }

    fn decode(
        record: &[u8],
        indexed_maps: bool,
        profile: crate::compiler::ScriptProfile,
    ) -> Result<Self, StoreError> {
        match record {
            [1] => Ok(Self::Ordinary),
            [weak::MAP_TAG] if profile.has_weak_collections() => Ok(Self::WeakMap),
            [weak::SET_TAG] if profile.has_weak_collections() => Ok(Self::WeakSet),
            [FINALIZATION_REGISTRY_TAG] if finalization_cells::admits_registry(profile) => {
                Ok(Self::FinalizationRegistry)
            }
            [pigiron_proxy_record::PROXY_TAG | pigiron_proxy_record::REVOKER_TAG, ..]
                if profile.has_proxy() =>
            {
                match proxy::decode(record)? {
                    pigiron_proxy_record::ProxyRecord::Proxy(slots) => Ok(Self::Proxy(slots.kind)),
                    pigiron_proxy_record::ProxyRecord::Revoker(_) => Ok(Self::ProxyRevoker),
                }
            }
            [regexp::OBJECT_TAG] if profile.has_regexp() => Ok(Self::RegExp),
            [async_generators::OBJECT_TAG] if profile.supports_async_generators() => {
                Ok(Self::AsyncGenerator)
            }
            [ARGUMENTS_OBJECT_TAG] if profile.supports_arguments_object() => Ok(Self::Arguments),
            [derived::DERIVED_SCOPE_TAG] if profile.supports_derived_classes() => {
                Ok(Self::DerivedScope)
            }
            [0x1a, status] if profile.supports_generators() => Ok(Self::Generator(match status {
                0 => GeneratorStatus::Start,
                1 => GeneratorStatus::Yield,
                2 => GeneratorStatus::Completed,
                _ => return Err(corrupt("invalid generator status")),
            })),
            [symbol::WRAPPER_TAG] => Ok(Self::SymbolWrapper),
            [bigint_wrapper::WRAPPER_TAG] if profile.has_bigint_objects() => {
                Ok(Self::BigIntWrapper)
            }
            [boxed_scalar::BOOLEAN_TAG | boxed_scalar::NUMBER_TAG, ..] => {
                BoxedScalarData::decode(record).map(Self::BoxedScalar)
            }
            [2, rest @ ..] if indexed_maps => {
                indexed_map::MapMetadata::decode(rest).map(Self::IndexedMap)
            }
            [2, rest @ ..] if rest.len() == 16 => {
                let size = u64_record(&rest[..8])?;
                let next_ordinal = u64_record(&rest[8..])?;
                if size > next_ordinal {
                    return Err(corrupt("Map size exceeds allocated positions"));
                }
                Ok(Self::Map { size, next_ordinal })
            }
            [3, rest @ ..] => Ok(Self::Array(u32_record(rest)?)),
            [4] => Ok(Self::Function),
            [CONSTRUCTIBLE_CLOSURE_TAG] => Ok(Self::ConstructibleClosure),
            [method_home::METHOD_FUNCTION_TAG] => Ok(Self::MethodFunction),
            [bound_function::OBJECT_TAG, constructible @ (0 | 1)] => Ok(Self::BoundFunction {
                constructible: *constructible == 1,
            }),
            [promise_combinators::OBJECT_TAG] if profile.has_promise_combinators() => {
                Ok(Self::PromiseCombinatorElement)
            }
            [promise_finally::OBJECT_TAG] => Ok(Self::PromiseFinallyFunction),
            [5, rest @ ..] if rest.len() == 16 => {
                let buffer = ObjectId::read(&rest[..8])?;
                let offset = u32_record(&rest[8..12])?;
                let length = u32_record(&rest[12..])?;
                offset
                    .checked_add(length)
                    .ok_or_else(|| corrupt("invalid byte view range"))?;
                Ok(Self::Uint8Array(Uint8View {
                    buffer,
                    offset,
                    length,
                }))
            }
            [6, rest @ ..] => Ok(Self::ArrayBuffer(u32_record(rest)?)),
            [7] => Ok(Self::Promise),
            [8, kind] => Ok(Self::Error(ErrorKind::read(*kind)?)),
            [0x16] if profile.supports_native_errors() => Ok(Self::Error(ErrorKind::Error)),
            [0x17] if profile.supports_native_errors() => Ok(Self::Error(ErrorKind::EvalError)),
            [0x18] if profile.supports_native_errors() => Ok(Self::Error(ErrorKind::URIError)),
            [0x19] if profile.supports_aggregate_error() => {
                Ok(Self::Error(ErrorKind::AggregateError))
            }
            [9, rest @ ..] => {
                let length = u32_record(rest)?;
                if length as usize > MAX_STRING_UNITS {
                    return Err(corrupt("StringData length exceeds limit"));
                }
                Ok(Self::String(length))
            }
            [10, kind] => Ok(Self::ArrayIterator(ArrayIterationKind::decode(*kind)?)),
            [11, kind] if indexed_maps => Ok(Self::MapIterator(MapIterationKind::decode(*kind)?)),
            [string_iterator::OBJECT_TAG] => Ok(Self::StringIterator),
            [set::SET_TAG, rest @ ..] => set::SetMetadata::decode(rest).map(Self::Set),
            [set::ITERATOR_TAG, kind] => Ok(Self::SetIterator(SetIterationKind::decode(*kind)?)),
            _ => Err(corrupt("invalid object metadata")),
        }
    }
}

fn decode_admitted_object(
    record: &[u8],
    profile: crate::compiler::ScriptProfile,
) -> Result<Object, StoreError> {
    let object = Object::decode(record, profile.has_indexed_maps(), profile)?;
    if matches!(object, Object::String(_)) && !profile.has_bindings() {
        return Err(corrupt("String object requires checkpoint format 5"));
    }
    if matches!(object, Object::ArrayIterator(_)) && !profile.has_iterators() {
        return Err(corrupt("Array Iterator requires checkpoint format 6"));
    }
    if matches!(object, Object::StringIterator) && !profile.has_string_iterators() {
        return Err(corrupt("String Iterator requires checkpoint format 9"));
    }
    if matches!(
        object,
        Object::PromiseFinallyFunction | Object::ConstructibleClosure
    ) && !profile.has_promise_methods()
    {
        return Err(corrupt("function metadata requires checkpoint format 10"));
    }
    if matches!(object, Object::BoundFunction { .. }) && !profile.has_bound_functions() {
        return Err(corrupt("bound function requires checkpoint format 13"));
    }
    if matches!(object, Object::MethodFunction) && !profile.has_object_methods() {
        return Err(corrupt("method function requires checkpoint format 16"));
    }
    if matches!(object, Object::SymbolWrapper) && !profile.has_guest_symbols() {
        return Err(corrupt("Symbol wrapper requires checkpoint format 19"));
    }
    if matches!(object, Object::BoxedScalar(_)) {
        boxed_scalar::check_profile(profile)?;
    }
    if matches!(object, Object::Set(_) | Object::SetIterator(_)) {
        set::check_profile(profile)?;
    }
    Ok(object)
}

// check: FINALIZE68-OWNER-1
#[cfg(all(test, not(target_arch = "wasm32")))]
#[test]
fn finalization_registry_brand_is_exact_and_profile_bound() {
    use crate::compiler::ScriptProfile;

    let profile = ScriptProfile::FinalizationRegistry68;
    assert_eq!(Object::FinalizationRegistry.encode(), [0x27]);
    assert_eq!(
        decode_admitted_object(&[0x27], profile).unwrap().kind(),
        ObjectKind::FinalizationRegistry
    );
    assert!(decode_admitted_object(&[0x27, 0], profile).is_err());
    assert!(decode_admitted_object(&[0x27], ScriptProfile::WeakCollections67).is_err());
}

#[cfg(all(
    not(target_arch = "wasm32"),
    feature = "native-sqlite",
    feature = "gc-queries"
))]
pub(crate) fn check_admitted_object_header(
    record: &[u8],
    profile: crate::compiler::ScriptProfile,
) -> Result<(), StoreError> {
    decode_admitted_object(record, profile).map(|_| ())
}

#[cfg(feature = "checkpoint-transfer")]
pub(crate) fn validate_native_error_transfer_point(
    key: &PointKey,
    record: &[u8],
    profile: crate::compiler::ScriptProfile,
) -> Result<(), StoreError> {
    if key.space == Space::Heap
        && matches!(key.key.as_slice(), [1, id @ ..] if id.len() == 8)
        && matches!(record.first(), Some(0x08 | 0x16..=0x19))
    {
        ObjectId::read(&key.key[1..])?;
        Object::decode(record, profile.has_indexed_maps(), profile)?;
    }
    Ok(())
}

#[cfg(feature = "checkpoint-transfer")]
fn transfer_object(
    record: &[u8],
    profile: crate::compiler::ScriptProfile,
) -> Result<Object, StoreError> {
    if record.len() > transfer_header_bound(profile) {
        return Err(corrupt("oversized object header in transfer"));
    }
    let object = Object::decode(record, true, profile)?;
    if matches!(object, Object::BoundFunction { .. }) && !profile.has_bound_functions() {
        return Err(corrupt("bound function requires checkpoint format 13"));
    }
    if matches!(object, Object::MethodFunction) && !profile.has_object_methods() {
        return Err(corrupt("method function requires checkpoint format 16"));
    }
    if matches!(object, Object::SymbolWrapper) && !profile.has_guest_symbols() {
        return Err(corrupt("Symbol wrapper requires checkpoint format 19"));
    }
    if matches!(object, Object::BoxedScalar(_)) {
        boxed_scalar::check_profile(profile)?;
    }
    if matches!(object, Object::Set(_) | Object::SetIterator(_)) {
        set::check_profile(profile)?;
    }
    Ok(object)
}

#[cfg(any(feature = "checkpoint-transfer", test))]
fn transfer_header_bound(profile: crate::compiler::ScriptProfile) -> usize {
    if profile.has_proxy() {
        pigiron_proxy_record::MAX_RECORD_BYTES
    } else {
        25
    }
}

#[cfg(feature = "checkpoint-transfer")]
fn transfer_is_callable(
    value: &Value,
    object: Option<Object>,
    profile: crate::compiler::ScriptProfile,
) -> bool {
    match value {
        Value::Native(native) => native.is_callable(profile),
        Value::Object(_) => object.is_some_and(Object::is_callable),
        _ => false,
    }
}

#[cfg(feature = "checkpoint-transfer")]
fn transfer_is_constructor(
    value: &Value,
    object: Option<Object>,
    points: &std::collections::BTreeMap<PointKey, Vec<u8>>,
    profile: crate::compiler::ScriptProfile,
) -> Result<bool, StoreError> {
    is_constructor_value(value, object, profile, |id| {
        points
            .get(&object_key(id, compartment::CONSTRUCTOR))
            .map(Vec::as_slice)
    })
}

#[cfg(any(
    feature = "checkpoint-transfer",
    all(feature = "native-sqlite", not(target_arch = "wasm32"))
))]
fn is_constructor_value<'a>(
    value: &Value,
    object: Option<Object>,
    profile: crate::compiler::ScriptProfile,
    marker: impl FnOnce(ObjectId) -> Option<&'a [u8]>,
) -> Result<bool, StoreError> {
    Ok(match (value, object) {
        (Value::Object(_), Some(Object::BoundFunction { constructible })) => constructible,
        (Value::Object(_), Some(Object::Proxy(kind))) => kind.is_constructible(),
        (Value::Object(id), Some(object)) if object.kind() == ObjectKind::Function => {
            compartment::check_constructor_marker(marker(*id), || Ok(true))?
                || matches!(object, Object::ConstructibleClosure)
        }
        (Value::Native(native), _) => native
            .intrinsic_identity()
            .and_then(|id| profile.manifest().object(id))
            .is_some_and(|object| object.construct != crate::realm_manifest::Dispatch::Absent),
        _ => false,
    })
}

/// Borrow a checkpoint group while doing point operations in one staging scope.
/// Drop this borrow before finishing or rolling back the delivery.
pub struct Heap<'a, G> {
    group: &'a mut G,
    initialization: bool,
    last_allocated: Option<u64>,
    // A persisted enumerating header is valid only while this VM is driving it.
    enumerating_combinators: std::collections::BTreeSet<u64>,
    set_captures: set::CaptureJournal,
    // Only an unpublished successor fixture can attach pending eligibility.
    #[cfg(all(
        any(test, feature = "native-finalization"),
        feature = "gc-queries",
        not(target_arch = "wasm32")
    ))]
    pub(crate) cleanup_index:
        Option<&'a mut dyn crate::store::finalization_eligibility::CurrentIndex<G>>,
}

impl<'a, G: StoreGroup> Heap<'a, G> {
    pub fn new(group: &'a mut G) -> Self {
        Self {
            group,
            initialization: false,
            last_allocated: None,
            enumerating_combinators: Default::default(),
            set_captures: set::CaptureJournal::default(),
            #[cfg(all(
                any(test, feature = "native-finalization"),
                feature = "gc-queries",
                not(target_arch = "wasm32")
            ))]
            cleanup_index: None,
        }
    }

    /// In the group staging scope, allocations leave the delivery frontier unchanged.
    pub fn for_initialization(group: &'a mut G) -> Self {
        Self {
            group,
            initialization: true,
            last_allocated: None,
            enumerating_combinators: Default::default(),
            set_captures: set::CaptureJournal::default(),
            #[cfg(all(
                any(test, feature = "native-finalization"),
                feature = "gc-queries",
                not(target_arch = "wasm32")
            ))]
            cleanup_index: None,
        }
    }

    pub fn group(&mut self) -> &mut G {
        // The caller may change the staging scope or allocation record directly.
        self.last_allocated = None;
        self.group
    }

    pub(crate) fn allocate_async_generator(&mut self) -> Result<ObjectId, StoreError> {
        self.allocate_object(Object::AsyncGenerator)
    }

    pub(crate) fn is_async_generator(&mut self, id: ObjectId) -> Result<bool, StoreError> {
        Ok(matches!(self.object(id)?, Object::AsyncGenerator))
    }

    pub(crate) fn private_handler_tag(&mut self, id: ObjectId) -> Result<Option<u8>, StoreError> {
        let max_bytes = if self.script_profile().has_proxy() {
            pigiron_proxy_record::MAX_RECORD_BYTES
        } else {
            25
        };
        let record = self.group.read_bounded(&object_key(id, 1), max_bytes)?;
        match record.as_deref() {
            Some([tag @ (async_from_sync::OBJECT_TAG | async_generators::HANDLER_TAG)]) => {
                Ok(Some(*tag))
            }
            Some(
                bytes @ [pigiron_proxy_record::PROXY_TAG | pigiron_proxy_record::REVOKER_TAG, ..],
            ) if self.script_profile().has_proxy() => {
                proxy::decode(bytes)?;
                Ok(None)
            }
            Some(bytes) if bytes.len() > 25 => Err(corrupt("oversized private handler header")),
            _ => Ok(None),
        }
    }

    pub(crate) fn allocate_async_generator_handler(
        &mut self,
        handler: async_generators::Handler,
    ) -> Result<Option<u64>, StoreError> {
        let (next, allocation) = self.next_object_allocation()?;
        if next & async_from_sync::INTERNAL_CALLABLE_BIT != 0 {
            return Ok(None);
        }
        let id = ObjectId::from_bytes(next.to_be_bytes());
        self.stage(&[
            allocation,
            Change::Put(object_key(id, 1), vec![async_generators::HANDLER_TAG]),
            handler.change(next),
        ])?;
        self.last_allocated = Some(next);
        Ok(Some(next))
    }

    pub(crate) fn allocate_generator(&mut self) -> Result<ObjectId, StoreError> {
        if !self.script_profile().supports_generators() {
            return Err(corrupt("generator requires profile 28"));
        }
        self.allocate_object(Object::Generator(GeneratorStatus::Start))
    }

    pub(crate) fn generator_status(
        &mut self,
        id: ObjectId,
    ) -> Result<Option<GeneratorStatus>, StoreError> {
        match self.object(id)? {
            Object::Generator(status) => Ok(Some(status)),
            _ => Ok(None),
        }
    }

    pub(crate) fn generator_status_change(id: ObjectId, status: GeneratorStatus) -> Change {
        Change::Put(object_key(id, 1), Object::Generator(status).encode())
    }

    pub fn allocate(&mut self, kind: ObjectKind) -> Result<ObjectId, StoreError> {
        let object = match kind {
            ObjectKind::Ordinary => Object::Ordinary,
            ObjectKind::Arguments if self.script_profile().supports_arguments_object() => {
                Object::Arguments
            }
            ObjectKind::Arguments => {
                return Err(corrupt("arguments object requires checkpoint format 36"));
            }
            ObjectKind::Generator => return Err(corrupt("missing generator status")),
            ObjectKind::RegExp => return Err(corrupt("missing RegExp slots")),
            ObjectKind::Proxy | ObjectKind::ProxyRevoker => {
                return Err(corrupt("missing Proxy or revoker slots"));
            }
            ObjectKind::SymbolWrapper => return Err(corrupt("missing SymbolData")),
            ObjectKind::BigIntWrapper => return Err(corrupt("missing BigIntData")),
            ObjectKind::BooleanWrapper => return Err(corrupt("missing BooleanData")),
            ObjectKind::NumberWrapper => return Err(corrupt("missing NumberData")),
            ObjectKind::Map if self.is_indexed_map_format() => {
                Object::IndexedMap(indexed_map::MapMetadata::default())
            }
            ObjectKind::Map => Object::Map {
                size: 0,
                next_ordinal: 0,
            },
            ObjectKind::Set => {
                set::check_profile(self.script_profile())?;
                Object::Set(set::SetMetadata::default())
            }
            ObjectKind::WeakMap | ObjectKind::WeakSet => {
                weak::check_profile(self.script_profile())?;
                if kind == ObjectKind::WeakMap {
                    Object::WeakMap
                } else {
                    Object::WeakSet
                }
            }
            ObjectKind::FinalizationRegistry => {
                return Err(corrupt("missing FinalizationRegistry owner state"));
            }
            ObjectKind::Array => Object::Array(0),
            ObjectKind::Function => Object::Function,
            ObjectKind::Uint8Array => return self.allocate_uint8_array(0),
            ObjectKind::ArrayBuffer => Object::ArrayBuffer(0),
            ObjectKind::Promise => Object::Promise,
            ObjectKind::Error(kind) => {
                if kind == ErrorKind::AggregateError
                    && !self.script_profile().supports_aggregate_error()
                {
                    return Err(corrupt("AggregateError requires checkpoint format 27"));
                }
                if kind.extended_object_tag().is_some()
                    && !self.script_profile().supports_native_errors()
                {
                    return Err(corrupt("Error kind requires checkpoint format 26"));
                }
                Object::Error(kind)
            }
            ObjectKind::String => return self.allocate_string_object(&[]),
            ObjectKind::ArrayIterator => return Err(corrupt("missing Array Iterator slots")),
            ObjectKind::MapIterator => return Err(corrupt("missing Map Iterator slots")),
            ObjectKind::SetIterator => return Err(corrupt("missing Set Iterator slots")),
            ObjectKind::StringIterator => return Err(corrupt("missing String Iterator slots")),
        };
        self.allocate_object(object)
    }

    pub(crate) fn allocate_finalization_registry(
        &mut self,
        realm: u64,
        callback: &Value,
        prototype: Option<&Value>,
    ) -> Result<ObjectId, StoreError> {
        let profile = self.script_profile();
        if !finalization_cells::admits_registry(profile) {
            return Err(crate::store::incompatible_format());
        }
        let callback = weak::encode_payload(profile, callback)?;
        let state = finalization_cells::encode_owner_state(realm, &callback)?;
        let (next, allocation) = self.next_object_allocation()?;
        let id = ObjectId::from_bytes(next.to_be_bytes());
        let mut changes = vec![
            allocation,
            object_change(id, Object::FinalizationRegistry),
            Change::Put(finalization_cells::owner_state_key(id), state),
        ];
        if let Some(prototype) = prototype {
            self.check_prototype(id, prototype)?;
            changes.push(property::prototype_override_change(id, prototype));
        }
        self.stage(&changes)?;
        self.last_allocated = Some(next);
        Ok(id)
    }

    pub(crate) fn allocate_guest_function(
        &mut self,
        constructible: bool,
    ) -> Result<ObjectId, StoreError> {
        let object = if constructible && self.script_profile().has_promise_methods() {
            Object::ConstructibleClosure
        } else {
            Object::Function
        };
        self.allocate_object(object)
    }

    pub(crate) fn is_constructible_guest_function(
        &mut self,
        id: ObjectId,
    ) -> Result<bool, StoreError> {
        Ok(matches!(self.object(id)?, Object::ConstructibleClosure))
    }

    pub fn allocate_array(&mut self, length: u32) -> Result<ObjectId, StoreError> {
        self.allocate_object(Object::Array(length))
    }

    fn is_bindings_format(&self) -> bool {
        self.script_profile().has_bindings()
    }

    fn script_profile(&self) -> crate::compiler::ScriptProfile {
        crate::program_wire::execution_profile_for_format(self.group.checkpoint_format())
            .unwrap_or(crate::compiler::ScriptProfile::Core)
    }

    pub(crate) fn is_iterators_format(&self) -> bool {
        self.script_profile().has_iterators()
    }

    pub fn kind(&mut self, id: ObjectId) -> Result<ObjectKind, StoreError> {
        Ok(self.object(id)?.kind())
    }

    fn check_value_profile(&self, value: &Value) -> Result<(), StoreError> {
        if matches!(value, Value::BigInt(_)) && !self.script_profile().supports_bigint_primitive() {
            return Err(problem(
                StoreErrorKind::UnsupportedFormat,
                "BigInt requires a compatible heap format",
            ));
        }
        Ok(())
    }

    pub fn get_root(&mut self, name: &str) -> Result<Value, StoreError> {
        self.read_value(root_key(name))
    }

    pub fn set_root(&mut self, name: &str, value: &Value) -> Result<(), StoreError> {
        self.check_value_profile(value)?;
        self.stage(&[Change::Put(root_key(name), encode_value(value))])
    }

    pub fn get_property(&mut self, id: ObjectId, name: &[u16]) -> Result<Value, StoreError> {
        if is_length(name) || self.is_bindings_format() {
            match self.object(id)? {
                Object::Array(length) if is_length(name) => {
                    return Ok(Value::Number(f64::from(length)));
                }
                Object::String(length) => {
                    if let Some(property) = self.string_exotic_property(id, length, name)? {
                        return Ok(property.into_data().expect("String exotic data property"));
                    }
                }
                _ => {}
            }
        }
        self.get_own_property_value(property_key(id, name))
    }

    pub fn has_property(&mut self, id: ObjectId, name: &[u16]) -> Result<bool, StoreError> {
        if self.is_bindings_format() {
            return Ok(self.own_property(id, name)?.is_some());
        }
        if is_length(name) && matches!(self.object(id)?, Object::Array(_)) {
            return Ok(true);
        }
        Ok(self.read(property_key(id, name))?.is_some())
    }

    pub fn set_property(
        &mut self,
        id: ObjectId,
        name: &[u16],
        value: &Value,
    ) -> Result<(), StoreError> {
        self.check_value_profile(value)?;
        let object = self.object(id)?;
        if let Object::Array(length) = object {
            if is_length(name) {
                if !self.array_length_writable(id)? {
                    return Err(problem(
                        StoreErrorKind::Storage,
                        "array length is not writable",
                    ));
                }
                let new_length = match value {
                    Value::Number(number)
                        if number.fract() == 0.0
                            && *number >= 0.0
                            && *number <= f64::from(u32::MAX) =>
                    {
                        *number as u32
                    }
                    _ => return Err(problem(StoreErrorKind::Storage, "invalid array length")),
                };
                if new_length < length {
                    return Err(problem(
                        StoreErrorKind::Storage,
                        "array length reduction is outside the heap slice",
                    ));
                }
                return self.stage(&[object_change(id, Object::Array(new_length))]);
            }
        }
        if self.is_bindings_format() {
            let current = self.own_property(id, name)?;
            let writable = current.as_ref().is_none_or(OwnProperty::writable);
            if writable
                && self.define_data_property(
                    id,
                    name,
                    value,
                    writable,
                    current.as_ref().is_none_or(OwnProperty::enumerable),
                    current.as_ref().is_none_or(OwnProperty::configurable),
                )?
            {
                return Ok(());
            }
            return Err(problem(
                StoreErrorKind::Storage,
                "cannot write own data property",
            ));
        }
        if let Object::Array(length) = object {
            if let Some(index) = array_index(name).filter(|index| *index >= length) {
                return self.stage(&[
                    object_change(id, Object::Array(index + 1)),
                    Change::Put(property_key(id, name), encode_value(value)),
                ]);
            }
        }
        self.stage(&[Change::Put(property_key(id, name), encode_value(value))])
    }

    fn allocate_object(&mut self, object: Object) -> Result<ObjectId, StoreError> {
        self.allocate_object_with(object, |_| Vec::new())
    }

    fn allocate_object_with(
        &mut self,
        object: Object,
        extra: impl FnOnce(ObjectId) -> Vec<Change>,
    ) -> Result<ObjectId, StoreError> {
        self.allocate_object_record(object.encode(), |id| Ok(extra(id)))
    }

    fn allocate_object_record<E: From<StoreError>>(
        &mut self,
        record: Vec<u8>,
        extra: impl FnOnce(ObjectId) -> Result<Vec<Change>, E>,
    ) -> Result<ObjectId, E> {
        let (next, allocation) = self.next_object_allocation()?;
        let id = ObjectId::from_bytes(next.to_be_bytes());
        let header = [allocation, Change::Put(object_key(id, 1), record)];
        let mut extra = extra(id)?;
        if extra.is_empty() {
            self.stage(&header)?;
        } else {
            extra.extend(header);
            self.stage(&extra)?;
        }
        self.last_allocated = Some(next);
        Ok(id)
    }

    fn next_object_allocation(&mut self) -> Result<(u64, Change), StoreError> {
        let counter = PointKey {
            space: Space::Allocation,
            key: OBJECT_ALLOCATION_KEY.to_vec(),
        };
        let last = match self.last_allocated {
            Some(last) => last,
            None => self
                .read(counter.clone())?
                .as_deref()
                .map(u64_record)
                .transpose()?
                .unwrap_or(0),
        };
        let next = last
            .checked_add(1)
            .ok_or_else(|| problem(StoreErrorKind::Storage, "object identity exhausted"))?;
        Ok((next, Change::Put(counter, next.to_be_bytes().to_vec())))
    }

    fn reserve_object_identity(&mut self) -> Result<ObjectId, StoreError> {
        let (next, allocation) = self.next_object_allocation()?;
        self.stage(&[allocation])?;
        self.last_allocated = Some(next);
        Ok(ObjectId::from_bytes(next.to_be_bytes()))
    }

    fn object_header_bound(&self) -> usize {
        if self.script_profile().has_proxy() {
            pigiron_proxy_record::MAX_RECORD_BYTES
        } else if self.is_indexed_map_format() {
            25
        } else {
            17
        }
    }

    fn object_header(&mut self, id: ObjectId, bound: usize) -> Result<Vec<u8>, StoreError> {
        self.group
            .read_bounded(&object_key(id, 1), bound)?
            .ok_or_else(|| corrupt("missing object record"))
    }

    pub(crate) fn raw_kind(&mut self, id: ObjectId) -> Result<ObjectKind, StoreError> {
        Ok(self.raw_object(id)?.kind())
    }

    fn raw_object(&mut self, id: ObjectId) -> Result<Object, StoreError> {
        let record = self.object_header(id, self.object_header_bound())?;
        if self.script_profile().has_proxy() && id.nonzero().is_none() {
            return Err(corrupt("zero object identity"));
        }
        decode_admitted_object(&record, self.script_profile())
    }

    fn object(&mut self, id: ObjectId) -> Result<Object, StoreError> {
        if self.script_profile().has_proxy() {
            let record = self.object_header(id, self.object_header_bound())?;
            if let Some(object) = self.admit_proxy_header(id, &record)? {
                return Ok(object);
            }
            return decode_admitted_object(&record, self.script_profile());
        }
        self.raw_object(id)
    }

    fn read_value(&mut self, key: PointKey) -> Result<Value, StoreError> {
        let bindings = self.is_bindings_format();
        let record = if bindings {
            self.group.read_bounded(&key, promise::MAX_VALUE_BYTES)?
        } else {
            self.read(key)?
        };
        record
            .as_deref()
            .map(|record| decode_value_for_profile(record, self.script_profile()))
            .transpose()
            .map(|value| value.unwrap_or(Value::Undefined))
    }

    fn read(&mut self, key: PointKey) -> Result<Option<Vec<u8>>, StoreError> {
        let mut records = self.group.read(&[key])?;
        match records.len() {
            1 => Ok(records.pop().expect("one point result")),
            _ => Err(corrupt("store returned incorrect point result count")),
        }
    }

    fn stage(&mut self, changes: &[Change]) -> Result<(), StoreError> {
        debug_assert!(!self.set_captures.has_covered_change(changes));
        self.stage_points(changes)
    }

    // All writes to existing Set points enter here. The optional hints are
    // exact prior records that validation already read from this staging scope.
    fn stage_with_set_before(
        &mut self,
        changes: &[Change],
        before: Option<set::BeforePoints>,
    ) -> Result<(), SetHeapError> {
        if self.set_captures.is_active() {
            self.set_captures
                .retain_before(self.group, changes, before)?;
        }
        Ok(self.stage_points(changes)?)
    }

    fn stage_points(&mut self, changes: &[Change]) -> Result<(), StoreError> {
        if self.initialization {
            self.group.stage_group(changes)
        } else {
            self.group.stage(changes, &[])
        }
    }
}

fn is_length(name: &[u16]) -> bool {
    const LENGTH: &[u16] = &[108, 101, 110, 103, 116, 104];
    name == LENGTH
}

pub(crate) fn array_index(name: &[u16]) -> Option<u32> {
    if name.is_empty() || (name.len() > 1 && name[0] == u16::from(b'0')) {
        return None;
    }
    let mut index = 0_u32;
    for unit in name {
        let byte = u8::try_from(*unit).ok()?;
        if !byte.is_ascii_digit() {
            return None;
        }
        index = index.checked_mul(10)?.checked_add(u32::from(byte - b'0'))?;
    }
    (index != u32::MAX).then_some(index)
}

pub(crate) fn object_key(id: ObjectId, prefix: u8) -> PointKey {
    PointKey {
        space: Space::Heap,
        key: tagged(prefix, id.to_bytes()),
    }
}

const NAMED_ROOT_PREFIX: &[u8] = b"heap:";
pub(crate) const OBJECT_ALLOCATION_KEY: &[u8] = b"object";

fn root_key(name: &str) -> PointKey {
    let mut key = NAMED_ROOT_PREFIX.to_vec();
    key.extend_from_slice(name.as_bytes());
    PointKey {
        space: Space::Root,
        key,
    }
}

fn property_key(id: ObjectId, name: &[u16]) -> PointKey {
    let mut point = object_key(id, property::STRING_PROPERTY_PREFIX);
    point
        .key
        .extend(name.iter().flat_map(|unit| unit.to_be_bytes()));
    point
}

fn object_change(id: ObjectId, object: Object) -> Change {
    Change::Put(object_key(id, 1), object.encode())
}

fn tagged(prefix: u8, payload: impl IntoIterator<Item = u8>) -> Vec<u8> {
    let mut bytes = vec![prefix];
    bytes.extend(payload);
    bytes
}

fn u32_record(bytes: &[u8]) -> Result<u32, StoreError> {
    Ok(u32::from_be_bytes(
        bytes
            .try_into()
            .map_err(|_| corrupt("invalid u32 record"))?,
    ))
}

pub(crate) fn u64_record(bytes: &[u8]) -> Result<u64, StoreError> {
    Ok(u64::from_be_bytes(
        bytes
            .try_into()
            .map_err(|_| corrupt("invalid u64 record"))?,
    ))
}

fn corrupt(message: &str) -> StoreError {
    problem(StoreErrorKind::Corrupt, message)
}

#[cfg(test)]
mod object_header_tests {
    use super::*;
    use crate::compiler::ScriptProfile;
    use crate::store::{MemoryStore, Store};

    #[test]
    fn arguments_metadata_is_a_single_bounded_ordinary_object_point() {
        let store = MemoryStore::new();
        let mut group = store.begin(None).unwrap();
        crate::vm::create_arguments_object_compartment(&mut group, 1, &[]).unwrap();
        let mut group = test_trace::Traced::new(group);
        group.begin_delivery().unwrap();

        let mut heap = Heap::new(&mut group);
        let arguments = heap.allocate(ObjectKind::Arguments).unwrap();
        let length: Vec<u16> = "length".encode_utf16().collect();
        let zero: Vec<u16> = "0".encode_utf16().collect();
        heap.set_property(arguments, &zero, &Value::Bool(true))
            .unwrap();
        heap.set_property(arguments, &length, &Value::Number(0.0))
            .unwrap();
        assert_eq!(
            heap.get_property(arguments, &zero).unwrap(),
            Value::Bool(true)
        );
        assert_eq!(heap.own_key_count(arguments).unwrap(), 2);

        group.reset();
        assert_eq!(
            Heap::new(&mut group)
                .get_property(arguments, &zero)
                .unwrap(),
            Value::Bool(true)
        );
        let small_read = group.reads.clone();

        let mut heap = Heap::new(&mut group);
        let unrelated = Value::String(vec![0xd800; 4096]);
        for index in 1..256 {
            let key: Vec<u16> = index.to_string().encode_utf16().collect();
            heap.set_property(arguments, &key, &unrelated).unwrap();
        }
        assert_eq!(heap.own_key_count(arguments).unwrap(), 257);
        group.reset();
        assert_eq!(
            Heap::new(&mut group)
                .get_property(arguments, &zero)
                .unwrap(),
            Value::Bool(true)
        );
        assert_eq!(group.reads, small_read);

        let metadata = object_key(arguments, 1);
        group.reset();
        assert_eq!(
            Heap::new(&mut group).kind(arguments).unwrap(),
            ObjectKind::Arguments
        );
        assert_eq!(group.reads, [(metadata.clone(), 25)]);
        assert_eq!(group.read_bounded(&metadata, 25).unwrap().unwrap(), [0x1d]);

        for malformed in [vec![0x1d, 0], vec![0x1d; 26]] {
            group
                .stage(&[Change::Put(metadata.clone(), malformed)], &[])
                .unwrap();
            assert_eq!(
                Heap::new(&mut group).kind(arguments).unwrap_err().kind,
                StoreErrorKind::Corrupt
            );
        }
    }

    #[test]
    fn arguments_callee_proof_reads_only_metadata_and_its_exact_descriptor_bound() {
        let store = MemoryStore::new();
        let mut group = store.begin(None).unwrap();
        crate::vm::create_arguments_object_compartment(&mut group, 1, &[]).unwrap();
        let mut group = test_trace::Traced::new(group);
        group.begin_delivery().unwrap();
        let id = Heap::new(&mut group)
            .allocate(ObjectKind::Arguments)
            .unwrap();
        let callee = arguments::callee_key(id);
        let descriptor = arguments::callee_record(ScriptProfile::ArgumentsObject).unwrap();
        let bound = descriptor.len();
        let expected_reads = [(object_key(id, 1), 25), (callee.clone(), bound)];

        group
            .stage(&[Change::Put(callee.clone(), descriptor)], &[])
            .unwrap();
        group.reset();
        Heap::new(&mut group).validate_arguments_callee(id).unwrap();
        assert_eq!(group.reads, expected_reads);

        group
            .stage(&[Change::Put(callee, vec![0; bound + 1])], &[])
            .unwrap();
        group.reset();
        let error = Heap::new(&mut group)
            .validate_arguments_callee(id)
            .unwrap_err();
        assert_eq!(error.kind, StoreErrorKind::Corrupt);
        assert_eq!(
            error.diagnostic,
            "point record exceeds encoded length bound"
        );
        assert_eq!(group.reads, expected_reads);
    }

    #[test]
    fn predecessor_cannot_allocate_or_read_an_arguments_object() {
        let store = MemoryStore::new();
        let mut group = store.begin(None).unwrap();
        crate::vm::create_reflect_call_compartment(&mut group, 1, &[]).unwrap();
        group.begin_delivery().unwrap();

        let mut heap = Heap::new(&mut group);
        assert_eq!(
            heap.allocate(ObjectKind::Arguments).unwrap_err().kind,
            StoreErrorKind::Corrupt
        );
        let id = heap.allocate(ObjectKind::Ordinary).unwrap();
        group
            .stage(&[Change::Put(object_key(id, 1), vec![0x1d])], &[])
            .unwrap();
        assert_eq!(
            Heap::new(&mut group).kind(id).unwrap_err().kind,
            StoreErrorKind::Corrupt
        );
    }

    #[test]
    fn aggregate_error_header_is_scoped_to_its_profile() {
        let profile = ScriptProfile::AggregateError;
        let object = Object::Error(ErrorKind::AggregateError);
        assert_eq!(object.encode(), [0x19]);
        assert_eq!(
            Object::decode(&[0x19], true, profile).unwrap().kind(),
            object.kind()
        );
        assert!(Object::decode(&[0x19, 0], true, profile).is_err());
        assert!(Object::decode(&[8, 5], true, profile).is_err());
        let older = ScriptProfile::NativeErrors;
        assert!(Object::decode(&[0x19], true, older).is_err());
        let store = MemoryStore::new();
        let mut group = store.begin(None).unwrap();
        crate::vm::create_native_errors_compartment(&mut group, 1, &[]).unwrap();
        group.begin_delivery().unwrap();
        assert!(Heap::new(&mut group).allocate(object.kind()).is_err());
    }

    #[test]
    fn native_errors_use_exact_profile_specific_headers() {
        for (bytes, kind) in [
            ([0x16], ErrorKind::Error),
            ([0x17], ErrorKind::EvalError),
            ([0x18], ErrorKind::URIError),
        ] {
            let object = Object::Error(kind);
            assert_eq!(object.encode(), bytes);
            assert_eq!(
                Object::decode(&bytes, true, ScriptProfile::NativeErrors)
                    .unwrap()
                    .kind(),
                object.kind()
            );
            assert!(Object::decode(&bytes, true, ScriptProfile::SetComposition).is_err());
            assert!(Object::decode(&[bytes[0], 0], true, ScriptProfile::NativeErrors).is_err());
            assert!(Object::decode(&[8, 5], true, ScriptProfile::NativeErrors).is_err());
        }
        let store = MemoryStore::new();
        let mut group = store.begin(None).unwrap();
        crate::vm::create_set_composition_compartment(&mut group, 1, &[]).unwrap();
        group.begin_delivery().unwrap();
        let mut heap = Heap::new(&mut group);
        assert!(heap.allocate(ObjectKind::Error(ErrorKind::Error)).is_err());
    }
}
