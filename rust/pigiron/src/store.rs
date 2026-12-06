//! Logical checkpoint storage shared by native and WebAssembly adapters.

#[cfg(feature = "browser-cli")]
pub mod browser;
#[cfg(all(feature = "gc-queries", not(target_arch = "wasm32")))]
pub mod ephemeron;
#[cfg(all(feature = "gc-queries", not(target_arch = "wasm32")))]
pub mod finalization_eligibility;
#[cfg(all(feature = "gc-queries", not(target_arch = "wasm32")))]
pub mod finalization_inventory;
#[cfg(all(feature = "gc-queries", not(target_arch = "wasm32")))]
pub mod finalization_projection;
#[cfg(all(feature = "gc-queries", not(target_arch = "wasm32")))]
pub mod gc_queries;
#[cfg(all(
    any(feature = "gc-queries", feature = "native-sqlite"),
    not(target_arch = "wasm32")
))]
pub(crate) mod mark_source;
pub mod memory;
#[cfg(feature = "checkpoint-transfer")]
pub mod transfer;
#[doc(hidden)]
pub use crate::heap::finalization_cells::TokenRange as FinalizationTokenRange;
pub use memory::MemoryStore;

/// A checkpoint's committed identity and metadata.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Head {
    pub revision: String,
    pub format_version: String,
    pub frontier: String,
    pub consumer: Vec<u8>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Checkpoint {
    pub revision: String,
    pub format_version: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NextHead {
    pub revision: String,
    pub format_version: String,
    pub consumer: Vec<u8>,
}

/// Physical namespace numbers are part of format version 1.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
#[repr(u8)]
pub enum Space {
    Root = 0,
    Heap = 1,
    Code = 2,
    Execution = 3,
    Allocation = 4,
}

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct PointKey {
    pub space: Space,
    pub key: Vec<u8>,
}

/// A bounded token index row awaiting its matched-cell validation.
#[doc(hidden)]
pub struct FinalizationTokenIndexHit {
    pub(crate) key: PointKey,
    pub(crate) marker: Vec<u8>,
}

impl FinalizationTokenIndexHit {
    /// The exact byte width of a token index marker.
    pub const MARKER_WIDTH: usize = crate::heap::finalization_cells::TOKEN_INDEX_MARKER.len();

    /// Validate the physical row returned from a bounded seek.
    ///
    /// The adapter checks both lengths before copying any payload. The typed
    /// consumer validates the marker byte and issued cell identity after
    /// charging the matched-cell work.
    pub fn from_bounded_row(
        range: &FinalizationTokenRange,
        key: PointKey,
        marker: Vec<u8>,
    ) -> Result<Self, StoreError> {
        if key.space != Space::Heap
            || key.key.len() != range.index_key_width()
            || !key.key.starts_with(&range.start().key)
            || marker.len() != Self::MARKER_WIDTH
        {
            return Err(problem(
                StoreErrorKind::Corrupt,
                "invalid finalization token index row",
            ));
        }
        Ok(Self { key, marker })
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Change {
    Put(PointKey, Vec<u8>),
    Delete(PointKey),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Output {
    pub tag: u32,
    pub payload: Vec<u8>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OutboundRecord {
    pub revision: String,
    pub ordinal: u64,
    pub tag: u32,
    pub payload: Vec<u8>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StoreErrorKind {
    Stale,
    Conflict,
    Contention,
    UnsupportedFormat,
    Corrupt,
    Storage,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StoreError {
    pub kind: StoreErrorKind,
    pub diagnostic: String,
}

impl std::fmt::Display for StoreError {
    fn fmt(&self, output: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(output, "{:?}: {}", self.kind, self.diagnostic)
    }
}

impl std::error::Error for StoreError {}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Publication {
    Committed(Checkpoint),
    Conflict,
    Contention(StoreError),
    Failed(StoreError),
    Indeterminate(StoreError),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Reconciliation {
    Committed(Checkpoint),
    Unpublished,
    Unresolved,
}

pub(crate) const FORMAT: &str = "1";
/// Checkpoint format for the Script Promise execution profile.
pub const PROMISE_FORMAT: &str = "2";
/// Checkpoint format for the Script async execution profile.
pub const ASYNC_FORMAT: &str = "3";
/// Checkpoint format for Script protected regions.
pub const EXCEPTION_FORMAT: &str = "4";
/// Checkpoint format for Script declaration instantiation and ordinary constructors.
pub const BINDINGS_FORMAT: &str = "5";
/// Checkpoint format for the iterator development profile.
pub const ITERATORS_FORMAT: &str = "6";
/// Checkpoint format for the indexed Map iteration profile.
pub const MAP_ITERATION_FORMAT: &str = "7";
/// Checkpoint format for strict binding patterns.
pub const BINDING_PATTERNS_FORMAT: &str = "8";
/// Checkpoint format for persistent String iterators.
pub const STRING_ITERATORS_FORMAT: &str = "9";
/// Checkpoint format for Promise methods and generic reaction capabilities.
pub const PROMISE_METHODS_FORMAT: &str = "10";
/// Checkpoint format for persistent property enumeration.
pub const FOR_IN_FORMAT: &str = "11";
/// Checkpoint format for own-key reflection.
pub const REFLECTION_KEYS_FORMAT: &str = "12";
/// Checkpoint format for durable bound functions.
pub const BOUND_FUNCTIONS_FORMAT: &str = "13";
/// Checkpoint format for synchronous iterable spread and suspended builders.
pub const SPREAD_FORMAT: &str = "14";
/// Checkpoint format for object spread and object-rest bindings.
pub const OBJECT_REST_SPREAD_FORMAT: &str = "15";
/// Checkpoint format for computed property definitions and lexically homed methods.
pub const OBJECT_METHODS_FORMAT: &str = "16";
/// Checkpoint format with the v7 frozen Math intrinsics.
pub const EXACT_MATH_FORMAT: &str = "17";
/// Checkpoint format with the v8 Array intrinsics.
pub const ARRAY_METHODS_FORMAT: &str = "18";
/// Checkpoint format with durable guest Symbols.
pub const GUEST_SYMBOLS_FORMAT: &str = "19";
/// Checkpoint format with strict nullish coalescing.
pub const COALESCING_FORMAT: &str = "20";
/// Checkpoint format for Number exponentiation and its persistent member reference.
pub const EXPONENTIATION_FORMAT: &str = "21";
/// Checkpoint format for strict Number bitwise operators.
pub const BITWISE_FORMAT: &str = "22";
/// Checkpoint format for boxed Number and Boolean.
pub const BOXED_SCALARS_FORMAT: &str = "23";
/// Checkpoint format for durable Set.
pub const DURABLE_SET_FORMAT: &str = "24";
/// Checkpoint format for Set composition.
pub const SET_COMPOSITION_FORMAT: &str = "25";
/// Checkpoint format for native Errors.
pub const NATIVE_ERRORS_FORMAT: &str = "26";
/// Checkpoint format for AggregateError.
pub const AGGREGATE_ERROR_FORMAT: &str = "27";
/// Checkpoint format for Generators.
pub const GENERATORS_FORMAT: &str = "28";
/// Checkpoint format for Promise combinators.
pub const PROMISE_COMBINATORS_FORMAT: &str = "29";
/// Checkpoint format for template literals.
pub const TEMPLATE_LITERALS_FORMAT: &str = "30";
/// Checkpoint format for Uint8Array iteration.
pub const UINT8ARRAY_ITERATION_FORMAT: &str = "31";
/// Checkpoint format for public base classes.
pub const BASE_CLASSES_FORMAT: &str = "32";
/// Checkpoint format for lexical new.target.
pub const NEW_TARGET_FORMAT: &str = "33";
/// Checkpoint format for public derived classes.
pub const DERIVED_CLASSES_FORMAT: &str = "34";
/// Checkpoint format for reflective calls and construction.
pub const REFLECT_CALL_FORMAT: &str = "35";
/// Checkpoint format for strict arguments objects.
pub const ARGUMENTS_OBJECT_FORMAT: &str = "36";
/// Checkpoint format for public class elements.
pub const PUBLIC_CLASS_ELEMENTS_FORMAT: &str = "37";
/// Checkpoint format for private class elements.
pub const PRIVATE_CLASS_ELEMENTS_FORMAT: &str = "38";
/// Checkpoint format for optional chains and logical assignment.
pub const OPTIONAL_CHAINS_AND_LOGICAL_ASSIGNMENT_FORMAT: &str = "39";
/// Checkpoint format for asynchronous iteration.
pub const ASYNC_ITERATION_FORMAT: &str = "40";
/// Checkpoint format for async generators.
pub const ASYNC_GENERATORS_FORMAT: &str = "41";
/// Checkpoint format for assignment patterns.
pub const ASSIGNMENT_PATTERNS_FORMAT: &str = "42";
/// Checkpoint format for the RegExp Script profile.
pub const REGEXP_FORMAT: &str = "43";
pub const REGEXP_LOOKAHEAD_FORMAT: &str = "44";
/// Checkpoint format for the native String code-unit methods.
pub const STRING_CODE_UNITS_FORMAT: &str = "45";
/// Checkpoint format for the native BigInt primitive development profile.
pub const BIGINT_PRIMITIVE_FORMAT: &str = "46";
pub const BIGINT_ARITHMETIC_FORMAT: &str = "47";
pub const STRING_CHAR_CODE_AT_FORMAT: &str = "48";
pub const ARRAY_CALLBACK_METHODS_FORMAT: &str = "49";
pub const LARGE_BYTE_VIEWS_FORMAT: &str = "50";
pub const TYPED_ARRAY_SET_FORMAT: &str = "51";
pub const NAMED_ASYNC_FUNCTIONS_FORMAT: &str = "52";
pub const ARRAY_REDUCTION_FORMAT: &str = "53";
pub const REGEXP_PROPERTIES_FORMAT: &str = "54";
pub const STRING_FROM_CODE_POINT_FORMAT: &str = "55";
pub const ARRAY_PROTOTYPE_TO_STRING_FORMAT: &str = "56";
pub const BIGINT_OBJECTS_FORMAT: &str = "57";
pub const BIGINT_COMPARISONS_FORMAT: &str = "58";
pub const BIGINT_OPERATORS_FORMAT: &str = "59";
pub const OBJECT_DESCRIPTORS_FORMAT: &str = "60";
pub const JSON_FORMAT: &str = "61";
pub const PROXY_FORMAT: &str = "62";
/// Native development base format for Object.entries and Object.values.
pub const OBJECT_ENUMERATION_FORMAT: &str = "63";
/// Native base format for scoped RegExp modifiers.
pub const REGEXP_MODIFIERS_FORMAT: &str = "64";
/// Native base format for Array search.
pub const ARRAY_SEARCH_FORMAT: &str = "65";
/// Native base format for numeric globals.
pub const NUMERIC_GLOBALS_FORMAT: &str = "66";
/// Native base format for weak collections.
pub const WEAK_COLLECTIONS_FORMAT: &str = "67";

/// Checkpoint format reserved for the native finalization-cell trial.
pub const FINALIZATION_CELLS_FORMAT: &str = "68";
#[cfg(any(
    feature = "native-sqlite",
    all(feature = "gc-queries", not(target_arch = "wasm32"))
))]
/// Native logical collection and consumer-submitted cleanup.
pub const FINALIZATION_CLEANUP_FORMAT: &str = "69";
/// Number exponentiation with retained consumer invocation.
pub const CONSUMER_MESSAGE_DELIVERY_FORMAT: &str = "21+consumer-invoke-1";
/// Number bitwise operators with retained consumer invocation.
pub const BITWISE_CONSUMER_MESSAGE_DELIVERY_FORMAT: &str = "22+consumer-invoke-1";
/// Boxed Number and Boolean with retained consumer invocation.
pub const BOXED_SCALARS_CONSUMER_MESSAGE_DELIVERY_FORMAT: &str = "23+consumer-invoke-1";
/// Durable Set with retained consumer invocation.
pub const DURABLE_SET_CONSUMER_MESSAGE_DELIVERY_FORMAT: &str = "24+consumer-invoke-1";
/// Set composition with retained consumer invocation.
pub const SET_COMPOSITION_CONSUMER_MESSAGE_DELIVERY_FORMAT: &str = "25+consumer-invoke-1";
/// native Errors with retained consumer invocation.
pub const NATIVE_ERRORS_CONSUMER_MESSAGE_DELIVERY_FORMAT: &str = "26+consumer-invoke-1";
/// AggregateError with retained consumer invocation.
pub const AGGREGATE_ERROR_CONSUMER_MESSAGE_DELIVERY_FORMAT: &str = "27+consumer-invoke-1";
/// Generators with retained consumer invocation.
pub const GENERATORS_CONSUMER_MESSAGE_DELIVERY_FORMAT: &str = "28+consumer-invoke-1";
/// Promise combinators with retained consumer invocation.
pub const PROMISE_COMBINATORS_CONSUMER_MESSAGE_DELIVERY_FORMAT: &str = "29+consumer-invoke-1";
/// template literals with retained consumer invocation.
pub const TEMPLATE_LITERALS_CONSUMER_MESSAGE_DELIVERY_FORMAT: &str = "30+consumer-invoke-1";
/// Uint8Array iteration with retained consumer invocation.
pub const UINT8ARRAY_ITERATION_CONSUMER_MESSAGE_DELIVERY_FORMAT: &str = "31+consumer-invoke-1";
/// public base classes with retained consumer invocation.
pub const BASE_CLASSES_CONSUMER_MESSAGE_DELIVERY_FORMAT: &str = "32+consumer-invoke-1";
/// lexical new.target with retained consumer invocation.
pub const NEW_TARGET_CONSUMER_MESSAGE_DELIVERY_FORMAT: &str = "33+consumer-invoke-1";
/// public derived classes with retained consumer invocation.
pub const DERIVED_CLASSES_CONSUMER_MESSAGE_DELIVERY_FORMAT: &str = "34+consumer-invoke-1";
/// reflective calls and construction with retained consumer invocation.
pub const REFLECT_CALL_CONSUMER_MESSAGE_DELIVERY_FORMAT: &str = "35+consumer-invoke-1";
/// strict arguments objects with retained consumer invocation.
pub const ARGUMENTS_OBJECT_CONSUMER_MESSAGE_DELIVERY_FORMAT: &str = "36+consumer-invoke-1";
/// public class elements with retained consumer invocation.
pub const PUBLIC_CLASS_ELEMENTS_CONSUMER_MESSAGE_DELIVERY_FORMAT: &str = "37+consumer-invoke-1";
/// private class elements with retained consumer invocation.
pub const PRIVATE_CLASS_ELEMENTS_CONSUMER_MESSAGE_DELIVERY_FORMAT: &str = "38+consumer-invoke-1";
/// optional chains and logical assignment with retained consumer invocation.
pub const OPTIONAL_CHAINS_AND_LOGICAL_ASSIGNMENT_CONSUMER_MESSAGE_DELIVERY_FORMAT: &str =
    "39+consumer-invoke-1";
/// asynchronous iteration with retained consumer invocation.
pub const ASYNC_ITERATION_CONSUMER_MESSAGE_DELIVERY_FORMAT: &str = "40+consumer-invoke-1";
/// Async generators with retained consumer invocation.
pub const ASYNC_GENERATORS_CONSUMER_MESSAGE_DELIVERY_FORMAT: &str = "41+consumer-invoke-1";
/// Assignment patterns with retained consumer invocation.
pub const ASSIGNMENT_PATTERNS_CONSUMER_MESSAGE_DELIVERY_FORMAT: &str = "42+consumer-invoke-1";
pub const REGEXP_CONSUMER_MESSAGE_DELIVERY_FORMAT: &str = "43+consumer-invoke-1";
pub const REGEXP_LOOKAHEAD_CONSUMER_MESSAGE_DELIVERY_FORMAT: &str = "44+consumer-invoke-1";
/// String code-unit methods with retained consumer invocation.
pub const STRING_CODE_UNITS_CONSUMER_MESSAGE_DELIVERY_FORMAT: &str = "45+consumer-invoke-1";
/// Native BigInt primitive development profile with retained consumer invocation.
pub const BIGINT_PRIMITIVE_CONSUMER_MESSAGE_DELIVERY_FORMAT: &str = "46+consumer-invoke-1";
pub const BIGINT_ARITHMETIC_CONSUMER_MESSAGE_DELIVERY_FORMAT: &str = "47+consumer-invoke-1";
pub const STRING_CHAR_CODE_AT_CONSUMER_MESSAGE_DELIVERY_FORMAT: &str = "48+consumer-invoke-1";
pub const ARRAY_CALLBACK_METHODS_CONSUMER_MESSAGE_DELIVERY_FORMAT: &str = "49+consumer-invoke-1";
pub const LARGE_BYTE_VIEWS_CONSUMER_MESSAGE_DELIVERY_FORMAT: &str = "50+consumer-invoke-1";
pub const TYPED_ARRAY_SET_CONSUMER_MESSAGE_DELIVERY_FORMAT: &str = "51+consumer-invoke-1";
pub const NAMED_ASYNC_FUNCTIONS_CONSUMER_MESSAGE_DELIVERY_FORMAT: &str = "52+consumer-invoke-1";
pub const ARRAY_REDUCTION_CONSUMER_MESSAGE_DELIVERY_FORMAT: &str = "53+consumer-invoke-1";
pub const REGEXP_PROPERTIES_CONSUMER_MESSAGE_DELIVERY_FORMAT: &str = "54+consumer-invoke-1";
pub const STRING_FROM_CODE_POINT_CONSUMER_MESSAGE_DELIVERY_FORMAT: &str = "55+consumer-invoke-1";
pub const ARRAY_PROTOTYPE_TO_STRING_CONSUMER_MESSAGE_DELIVERY_FORMAT: &str = "56+consumer-invoke-1";
pub const BIGINT_OBJECTS_CONSUMER_MESSAGE_DELIVERY_FORMAT: &str = "57+consumer-invoke-1";
pub const BIGINT_COMPARISONS_CONSUMER_MESSAGE_DELIVERY_FORMAT: &str = "58+consumer-invoke-1";
pub const BIGINT_OPERATORS_CONSUMER_MESSAGE_DELIVERY_FORMAT: &str = "59+consumer-invoke-1";
pub const OBJECT_DESCRIPTORS_CONSUMER_MESSAGE_DELIVERY_FORMAT: &str = "60+consumer-invoke-1";
pub const JSON_CONSUMER_MESSAGE_DELIVERY_FORMAT: &str = "61+consumer-invoke-1";
pub const PROXY_CONSUMER_MESSAGE_DELIVERY_FORMAT: &str = "62+consumer-invoke-1";

pub(crate) const CONSUMER_INVOKE_SCHEDULE: &str = "pigiron-script-work-21+consumer-invoke-1";
pub(crate) const BITWISE_CONSUMER_INVOKE_SCHEDULE: &str =
    "pigiron-script-work-22+consumer-invoke-1";
pub(crate) const BOXED_SCALARS_CONSUMER_INVOKE_SCHEDULE: &str =
    "pigiron-script-work-23+consumer-invoke-1";
pub(crate) const DURABLE_SET_CONSUMER_INVOKE_SCHEDULE: &str =
    "pigiron-script-work-24+consumer-invoke-1";
pub(crate) const SET_COMPOSITION_CONSUMER_INVOKE_SCHEDULE: &str =
    "pigiron-script-work-25+consumer-invoke-1";
pub(crate) const NATIVE_ERRORS_CONSUMER_INVOKE_SCHEDULE: &str =
    "pigiron-script-work-26+consumer-invoke-1";
pub(crate) const AGGREGATE_ERROR_CONSUMER_INVOKE_SCHEDULE: &str =
    "pigiron-script-work-27+consumer-invoke-1";
pub(crate) const GENERATORS_CONSUMER_INVOKE_SCHEDULE: &str =
    "pigiron-script-work-28+consumer-invoke-1";
pub(crate) const PROMISE_COMBINATORS_CONSUMER_INVOKE_SCHEDULE: &str =
    "pigiron-script-work-29+consumer-invoke-1";
pub(crate) const TEMPLATE_LITERALS_CONSUMER_INVOKE_SCHEDULE: &str =
    "pigiron-script-work-30+consumer-invoke-1";
pub(crate) const UINT8ARRAY_ITERATION_CONSUMER_INVOKE_SCHEDULE: &str =
    "pigiron-script-work-31+consumer-invoke-1";
pub(crate) const BASE_CLASSES_CONSUMER_INVOKE_SCHEDULE: &str =
    "pigiron-script-work-32+consumer-invoke-1";
pub(crate) const NEW_TARGET_CONSUMER_INVOKE_SCHEDULE: &str =
    "pigiron-script-work-33+consumer-invoke-1";
pub(crate) const DERIVED_CLASSES_CONSUMER_INVOKE_SCHEDULE: &str =
    "pigiron-script-work-34+consumer-invoke-1";
pub(crate) const REFLECT_CALL_CONSUMER_INVOKE_SCHEDULE: &str =
    "pigiron-script-work-35+consumer-invoke-1";
pub(crate) const ARGUMENTS_OBJECT_CONSUMER_INVOKE_SCHEDULE: &str =
    "pigiron-script-work-36+consumer-invoke-1";
pub(crate) const PUBLIC_CLASS_ELEMENTS_CONSUMER_INVOKE_SCHEDULE: &str =
    "pigiron-script-work-37+consumer-invoke-1";
pub(crate) const PRIVATE_CLASS_ELEMENTS_CONSUMER_INVOKE_SCHEDULE: &str =
    "pigiron-script-work-38+consumer-invoke-1";
pub(crate) const OPTIONAL_CHAINS_AND_LOGICAL_ASSIGNMENT_CONSUMER_INVOKE_SCHEDULE: &str =
    "pigiron-script-work-39+consumer-invoke-1";
pub(crate) const ASYNC_ITERATION_CONSUMER_INVOKE_SCHEDULE: &str =
    "pigiron-script-work-40+consumer-invoke-1";
pub(crate) const ASYNC_GENERATORS_CONSUMER_INVOKE_SCHEDULE: &str =
    "pigiron-script-work-41+consumer-invoke-1";
pub(crate) const ASSIGNMENT_PATTERNS_CONSUMER_INVOKE_SCHEDULE: &str =
    "pigiron-script-work-42+consumer-invoke-1";
pub(crate) const REGEXP_CONSUMER_INVOKE_SCHEDULE: &str = "pigiron-script-work-43+consumer-invoke-1";
pub(crate) const REGEXP_LOOKAHEAD_CONSUMER_INVOKE_SCHEDULE: &str =
    "pigiron-script-work-44+consumer-invoke-1";
pub(crate) const STRING_CODE_UNITS_CONSUMER_INVOKE_SCHEDULE: &str =
    "pigiron-script-work-45+consumer-invoke-1";
pub(crate) const BIGINT_PRIMITIVE_CONSUMER_INVOKE_SCHEDULE: &str =
    "pigiron-script-work-46+consumer-invoke-1";
pub(crate) const BIGINT_ARITHMETIC_CONSUMER_INVOKE_SCHEDULE: &str =
    "pigiron-script-work-47+consumer-invoke-1";
pub(crate) const STRING_CHAR_CODE_AT_CONSUMER_INVOKE_SCHEDULE: &str =
    "pigiron-script-work-48+consumer-invoke-1";
pub(crate) const ARRAY_CALLBACK_METHODS_CONSUMER_INVOKE_SCHEDULE: &str =
    "pigiron-script-work-49+consumer-invoke-1";
pub(crate) const LARGE_BYTE_VIEWS_CONSUMER_INVOKE_SCHEDULE: &str =
    "pigiron-script-work-50+consumer-invoke-1";
pub(crate) const TYPED_ARRAY_SET_CONSUMER_INVOKE_SCHEDULE: &str =
    "pigiron-script-work-51+consumer-invoke-1";
pub(crate) const NAMED_ASYNC_FUNCTIONS_CONSUMER_INVOKE_SCHEDULE: &str =
    "pigiron-script-work-52+consumer-invoke-1";
pub(crate) const ARRAY_REDUCTION_CONSUMER_INVOKE_SCHEDULE: &str =
    "pigiron-script-work-53+consumer-invoke-1";
pub(crate) const REGEXP_PROPERTIES_CONSUMER_INVOKE_SCHEDULE: &str =
    "pigiron-script-work-54+consumer-invoke-1";
pub(crate) const STRING_FROM_CODE_POINT_CONSUMER_INVOKE_SCHEDULE: &str =
    "pigiron-script-work-55+consumer-invoke-1";
pub(crate) const ARRAY_PROTOTYPE_TO_STRING_CONSUMER_INVOKE_SCHEDULE: &str =
    "pigiron-script-work-56+consumer-invoke-1";
pub(crate) const BIGINT_OBJECTS_CONSUMER_INVOKE_SCHEDULE: &str =
    "pigiron-script-work-57+consumer-invoke-1";
pub(crate) const BIGINT_COMPARISONS_CONSUMER_INVOKE_SCHEDULE: &str =
    "pigiron-script-work-58+consumer-invoke-1";
pub(crate) const BIGINT_OPERATORS_CONSUMER_INVOKE_SCHEDULE: &str =
    "pigiron-script-work-59+consumer-invoke-1";
pub(crate) const OBJECT_DESCRIPTORS_CONSUMER_INVOKE_SCHEDULE: &str =
    "pigiron-script-work-60+consumer-invoke-1";
pub(crate) const JSON_CONSUMER_INVOKE_SCHEDULE: &str = "pigiron-script-work-61+consumer-invoke-1";
pub(crate) const PROXY_CONSUMER_INVOKE_SCHEDULE: &str = "pigiron-script-work-62+consumer-invoke-1";

pub(crate) struct ConsumerFormat {
    format: &'static str,
    pub(crate) base: &'static str,
    pub(crate) schedule: &'static str,
}

pub(crate) fn consumer_format(format: &str) -> Option<ConsumerFormat> {
    Some(match format {
        CONSUMER_MESSAGE_DELIVERY_FORMAT => ConsumerFormat {
            format: CONSUMER_MESSAGE_DELIVERY_FORMAT,
            base: EXPONENTIATION_FORMAT,
            schedule: CONSUMER_INVOKE_SCHEDULE,
        },
        BITWISE_CONSUMER_MESSAGE_DELIVERY_FORMAT => ConsumerFormat {
            format: BITWISE_CONSUMER_MESSAGE_DELIVERY_FORMAT,
            base: BITWISE_FORMAT,
            schedule: BITWISE_CONSUMER_INVOKE_SCHEDULE,
        },
        BOXED_SCALARS_CONSUMER_MESSAGE_DELIVERY_FORMAT => ConsumerFormat {
            format: BOXED_SCALARS_CONSUMER_MESSAGE_DELIVERY_FORMAT,
            base: BOXED_SCALARS_FORMAT,
            schedule: BOXED_SCALARS_CONSUMER_INVOKE_SCHEDULE,
        },
        DURABLE_SET_CONSUMER_MESSAGE_DELIVERY_FORMAT => ConsumerFormat {
            format: DURABLE_SET_CONSUMER_MESSAGE_DELIVERY_FORMAT,
            base: DURABLE_SET_FORMAT,
            schedule: DURABLE_SET_CONSUMER_INVOKE_SCHEDULE,
        },
        SET_COMPOSITION_CONSUMER_MESSAGE_DELIVERY_FORMAT => ConsumerFormat {
            format: SET_COMPOSITION_CONSUMER_MESSAGE_DELIVERY_FORMAT,
            base: SET_COMPOSITION_FORMAT,
            schedule: SET_COMPOSITION_CONSUMER_INVOKE_SCHEDULE,
        },
        NATIVE_ERRORS_CONSUMER_MESSAGE_DELIVERY_FORMAT => ConsumerFormat {
            format: NATIVE_ERRORS_CONSUMER_MESSAGE_DELIVERY_FORMAT,
            base: NATIVE_ERRORS_FORMAT,
            schedule: NATIVE_ERRORS_CONSUMER_INVOKE_SCHEDULE,
        },
        AGGREGATE_ERROR_CONSUMER_MESSAGE_DELIVERY_FORMAT => ConsumerFormat {
            format: AGGREGATE_ERROR_CONSUMER_MESSAGE_DELIVERY_FORMAT,
            base: AGGREGATE_ERROR_FORMAT,
            schedule: AGGREGATE_ERROR_CONSUMER_INVOKE_SCHEDULE,
        },
        GENERATORS_CONSUMER_MESSAGE_DELIVERY_FORMAT => ConsumerFormat {
            format: GENERATORS_CONSUMER_MESSAGE_DELIVERY_FORMAT,
            base: GENERATORS_FORMAT,
            schedule: GENERATORS_CONSUMER_INVOKE_SCHEDULE,
        },
        PROMISE_COMBINATORS_CONSUMER_MESSAGE_DELIVERY_FORMAT => ConsumerFormat {
            format: PROMISE_COMBINATORS_CONSUMER_MESSAGE_DELIVERY_FORMAT,
            base: PROMISE_COMBINATORS_FORMAT,
            schedule: PROMISE_COMBINATORS_CONSUMER_INVOKE_SCHEDULE,
        },
        TEMPLATE_LITERALS_CONSUMER_MESSAGE_DELIVERY_FORMAT => ConsumerFormat {
            format: TEMPLATE_LITERALS_CONSUMER_MESSAGE_DELIVERY_FORMAT,
            base: TEMPLATE_LITERALS_FORMAT,
            schedule: TEMPLATE_LITERALS_CONSUMER_INVOKE_SCHEDULE,
        },
        UINT8ARRAY_ITERATION_CONSUMER_MESSAGE_DELIVERY_FORMAT => ConsumerFormat {
            format: UINT8ARRAY_ITERATION_CONSUMER_MESSAGE_DELIVERY_FORMAT,
            base: UINT8ARRAY_ITERATION_FORMAT,
            schedule: UINT8ARRAY_ITERATION_CONSUMER_INVOKE_SCHEDULE,
        },
        BASE_CLASSES_CONSUMER_MESSAGE_DELIVERY_FORMAT => ConsumerFormat {
            format: BASE_CLASSES_CONSUMER_MESSAGE_DELIVERY_FORMAT,
            base: BASE_CLASSES_FORMAT,
            schedule: BASE_CLASSES_CONSUMER_INVOKE_SCHEDULE,
        },
        NEW_TARGET_CONSUMER_MESSAGE_DELIVERY_FORMAT => ConsumerFormat {
            format: NEW_TARGET_CONSUMER_MESSAGE_DELIVERY_FORMAT,
            base: NEW_TARGET_FORMAT,
            schedule: NEW_TARGET_CONSUMER_INVOKE_SCHEDULE,
        },
        DERIVED_CLASSES_CONSUMER_MESSAGE_DELIVERY_FORMAT => ConsumerFormat {
            format: DERIVED_CLASSES_CONSUMER_MESSAGE_DELIVERY_FORMAT,
            base: DERIVED_CLASSES_FORMAT,
            schedule: DERIVED_CLASSES_CONSUMER_INVOKE_SCHEDULE,
        },
        REFLECT_CALL_CONSUMER_MESSAGE_DELIVERY_FORMAT => ConsumerFormat {
            format: REFLECT_CALL_CONSUMER_MESSAGE_DELIVERY_FORMAT,
            base: REFLECT_CALL_FORMAT,
            schedule: REFLECT_CALL_CONSUMER_INVOKE_SCHEDULE,
        },
        ARGUMENTS_OBJECT_CONSUMER_MESSAGE_DELIVERY_FORMAT => ConsumerFormat {
            format: ARGUMENTS_OBJECT_CONSUMER_MESSAGE_DELIVERY_FORMAT,
            base: ARGUMENTS_OBJECT_FORMAT,
            schedule: ARGUMENTS_OBJECT_CONSUMER_INVOKE_SCHEDULE,
        },
        PUBLIC_CLASS_ELEMENTS_CONSUMER_MESSAGE_DELIVERY_FORMAT => ConsumerFormat {
            format: PUBLIC_CLASS_ELEMENTS_CONSUMER_MESSAGE_DELIVERY_FORMAT,
            base: PUBLIC_CLASS_ELEMENTS_FORMAT,
            schedule: PUBLIC_CLASS_ELEMENTS_CONSUMER_INVOKE_SCHEDULE,
        },
        PRIVATE_CLASS_ELEMENTS_CONSUMER_MESSAGE_DELIVERY_FORMAT => ConsumerFormat {
            format: PRIVATE_CLASS_ELEMENTS_CONSUMER_MESSAGE_DELIVERY_FORMAT,
            base: PRIVATE_CLASS_ELEMENTS_FORMAT,
            schedule: PRIVATE_CLASS_ELEMENTS_CONSUMER_INVOKE_SCHEDULE,
        },
        OPTIONAL_CHAINS_AND_LOGICAL_ASSIGNMENT_CONSUMER_MESSAGE_DELIVERY_FORMAT => ConsumerFormat {
            format: OPTIONAL_CHAINS_AND_LOGICAL_ASSIGNMENT_CONSUMER_MESSAGE_DELIVERY_FORMAT,
            base: OPTIONAL_CHAINS_AND_LOGICAL_ASSIGNMENT_FORMAT,
            schedule: OPTIONAL_CHAINS_AND_LOGICAL_ASSIGNMENT_CONSUMER_INVOKE_SCHEDULE,
        },
        ASYNC_ITERATION_CONSUMER_MESSAGE_DELIVERY_FORMAT => ConsumerFormat {
            format: ASYNC_ITERATION_CONSUMER_MESSAGE_DELIVERY_FORMAT,
            base: ASYNC_ITERATION_FORMAT,
            schedule: ASYNC_ITERATION_CONSUMER_INVOKE_SCHEDULE,
        },
        ASYNC_GENERATORS_CONSUMER_MESSAGE_DELIVERY_FORMAT => ConsumerFormat {
            format: ASYNC_GENERATORS_CONSUMER_MESSAGE_DELIVERY_FORMAT,
            base: ASYNC_GENERATORS_FORMAT,
            schedule: ASYNC_GENERATORS_CONSUMER_INVOKE_SCHEDULE,
        },
        ASSIGNMENT_PATTERNS_CONSUMER_MESSAGE_DELIVERY_FORMAT => ConsumerFormat {
            format: ASSIGNMENT_PATTERNS_CONSUMER_MESSAGE_DELIVERY_FORMAT,
            base: ASSIGNMENT_PATTERNS_FORMAT,
            schedule: ASSIGNMENT_PATTERNS_CONSUMER_INVOKE_SCHEDULE,
        },
        REGEXP_CONSUMER_MESSAGE_DELIVERY_FORMAT => ConsumerFormat {
            format: REGEXP_CONSUMER_MESSAGE_DELIVERY_FORMAT,
            base: REGEXP_FORMAT,
            schedule: REGEXP_CONSUMER_INVOKE_SCHEDULE,
        },
        REGEXP_LOOKAHEAD_CONSUMER_MESSAGE_DELIVERY_FORMAT => ConsumerFormat {
            format: REGEXP_LOOKAHEAD_CONSUMER_MESSAGE_DELIVERY_FORMAT,
            base: REGEXP_LOOKAHEAD_FORMAT,
            schedule: REGEXP_LOOKAHEAD_CONSUMER_INVOKE_SCHEDULE,
        },
        STRING_CODE_UNITS_CONSUMER_MESSAGE_DELIVERY_FORMAT => ConsumerFormat {
            format: STRING_CODE_UNITS_CONSUMER_MESSAGE_DELIVERY_FORMAT,
            base: STRING_CODE_UNITS_FORMAT,
            schedule: STRING_CODE_UNITS_CONSUMER_INVOKE_SCHEDULE,
        },
        BIGINT_PRIMITIVE_CONSUMER_MESSAGE_DELIVERY_FORMAT => ConsumerFormat {
            format: BIGINT_PRIMITIVE_CONSUMER_MESSAGE_DELIVERY_FORMAT,
            base: BIGINT_PRIMITIVE_FORMAT,
            schedule: BIGINT_PRIMITIVE_CONSUMER_INVOKE_SCHEDULE,
        },
        BIGINT_ARITHMETIC_CONSUMER_MESSAGE_DELIVERY_FORMAT => ConsumerFormat {
            format: BIGINT_ARITHMETIC_CONSUMER_MESSAGE_DELIVERY_FORMAT,
            base: BIGINT_ARITHMETIC_FORMAT,
            schedule: BIGINT_ARITHMETIC_CONSUMER_INVOKE_SCHEDULE,
        },
        STRING_CHAR_CODE_AT_CONSUMER_MESSAGE_DELIVERY_FORMAT => ConsumerFormat {
            format: STRING_CHAR_CODE_AT_CONSUMER_MESSAGE_DELIVERY_FORMAT,
            base: STRING_CHAR_CODE_AT_FORMAT,
            schedule: STRING_CHAR_CODE_AT_CONSUMER_INVOKE_SCHEDULE,
        },
        ARRAY_CALLBACK_METHODS_CONSUMER_MESSAGE_DELIVERY_FORMAT => ConsumerFormat {
            format: ARRAY_CALLBACK_METHODS_CONSUMER_MESSAGE_DELIVERY_FORMAT,
            base: ARRAY_CALLBACK_METHODS_FORMAT,
            schedule: ARRAY_CALLBACK_METHODS_CONSUMER_INVOKE_SCHEDULE,
        },
        LARGE_BYTE_VIEWS_CONSUMER_MESSAGE_DELIVERY_FORMAT => ConsumerFormat {
            format: LARGE_BYTE_VIEWS_CONSUMER_MESSAGE_DELIVERY_FORMAT,
            base: LARGE_BYTE_VIEWS_FORMAT,
            schedule: LARGE_BYTE_VIEWS_CONSUMER_INVOKE_SCHEDULE,
        },
        TYPED_ARRAY_SET_CONSUMER_MESSAGE_DELIVERY_FORMAT => ConsumerFormat {
            format: TYPED_ARRAY_SET_CONSUMER_MESSAGE_DELIVERY_FORMAT,
            base: TYPED_ARRAY_SET_FORMAT,
            schedule: TYPED_ARRAY_SET_CONSUMER_INVOKE_SCHEDULE,
        },
        NAMED_ASYNC_FUNCTIONS_CONSUMER_MESSAGE_DELIVERY_FORMAT => ConsumerFormat {
            format: NAMED_ASYNC_FUNCTIONS_CONSUMER_MESSAGE_DELIVERY_FORMAT,
            base: NAMED_ASYNC_FUNCTIONS_FORMAT,
            schedule: NAMED_ASYNC_FUNCTIONS_CONSUMER_INVOKE_SCHEDULE,
        },
        ARRAY_REDUCTION_CONSUMER_MESSAGE_DELIVERY_FORMAT => ConsumerFormat {
            format: ARRAY_REDUCTION_CONSUMER_MESSAGE_DELIVERY_FORMAT,
            base: ARRAY_REDUCTION_FORMAT,
            schedule: ARRAY_REDUCTION_CONSUMER_INVOKE_SCHEDULE,
        },
        REGEXP_PROPERTIES_CONSUMER_MESSAGE_DELIVERY_FORMAT => ConsumerFormat {
            format: REGEXP_PROPERTIES_CONSUMER_MESSAGE_DELIVERY_FORMAT,
            base: REGEXP_PROPERTIES_FORMAT,
            schedule: REGEXP_PROPERTIES_CONSUMER_INVOKE_SCHEDULE,
        },
        STRING_FROM_CODE_POINT_CONSUMER_MESSAGE_DELIVERY_FORMAT => ConsumerFormat {
            format: STRING_FROM_CODE_POINT_CONSUMER_MESSAGE_DELIVERY_FORMAT,
            base: STRING_FROM_CODE_POINT_FORMAT,
            schedule: STRING_FROM_CODE_POINT_CONSUMER_INVOKE_SCHEDULE,
        },
        ARRAY_PROTOTYPE_TO_STRING_CONSUMER_MESSAGE_DELIVERY_FORMAT => ConsumerFormat {
            format: ARRAY_PROTOTYPE_TO_STRING_CONSUMER_MESSAGE_DELIVERY_FORMAT,
            base: ARRAY_PROTOTYPE_TO_STRING_FORMAT,
            schedule: ARRAY_PROTOTYPE_TO_STRING_CONSUMER_INVOKE_SCHEDULE,
        },
        BIGINT_OBJECTS_CONSUMER_MESSAGE_DELIVERY_FORMAT => ConsumerFormat {
            format: BIGINT_OBJECTS_CONSUMER_MESSAGE_DELIVERY_FORMAT,
            base: BIGINT_OBJECTS_FORMAT,
            schedule: BIGINT_OBJECTS_CONSUMER_INVOKE_SCHEDULE,
        },
        BIGINT_COMPARISONS_CONSUMER_MESSAGE_DELIVERY_FORMAT => ConsumerFormat {
            format: BIGINT_COMPARISONS_CONSUMER_MESSAGE_DELIVERY_FORMAT,
            base: BIGINT_COMPARISONS_FORMAT,
            schedule: BIGINT_COMPARISONS_CONSUMER_INVOKE_SCHEDULE,
        },
        BIGINT_OPERATORS_CONSUMER_MESSAGE_DELIVERY_FORMAT => ConsumerFormat {
            format: BIGINT_OPERATORS_CONSUMER_MESSAGE_DELIVERY_FORMAT,
            base: BIGINT_OPERATORS_FORMAT,
            schedule: BIGINT_OPERATORS_CONSUMER_INVOKE_SCHEDULE,
        },
        OBJECT_DESCRIPTORS_CONSUMER_MESSAGE_DELIVERY_FORMAT => ConsumerFormat {
            format: OBJECT_DESCRIPTORS_CONSUMER_MESSAGE_DELIVERY_FORMAT,
            base: OBJECT_DESCRIPTORS_FORMAT,
            schedule: OBJECT_DESCRIPTORS_CONSUMER_INVOKE_SCHEDULE,
        },
        JSON_CONSUMER_MESSAGE_DELIVERY_FORMAT => ConsumerFormat {
            format: JSON_CONSUMER_MESSAGE_DELIVERY_FORMAT,
            base: JSON_FORMAT,
            schedule: JSON_CONSUMER_INVOKE_SCHEDULE,
        },
        PROXY_CONSUMER_MESSAGE_DELIVERY_FORMAT => ConsumerFormat {
            format: PROXY_CONSUMER_MESSAGE_DELIVERY_FORMAT,
            base: PROXY_FORMAT,
            schedule: PROXY_CONSUMER_INVOKE_SCHEDULE,
        },
        _ => return None,
    })
}

pub(crate) fn validate_artifact_key(key: &PointKey) -> Result<(), StoreError> {
    if key.space == Space::Code && key.key.len() == 32 {
        Ok(())
    } else {
        Err(problem(
            StoreErrorKind::Corrupt,
            "invalid code artifact point key",
        ))
    }
}

pub(crate) fn bounded_artifact_len(
    len: Option<usize>,
    max_bytes: usize,
) -> Result<Option<usize>, StoreError> {
    if len.is_some_and(|len| len > max_bytes) {
        Err(problem(
            StoreErrorKind::Corrupt,
            "code artifact exceeds encoded length bound",
        ))
    } else {
        Ok(len)
    }
}

pub(crate) fn selected_format(head: Option<&Head>) -> &'static str {
    match head.map(|head| head.format_version.as_str()) {
        Some(BOUND_FUNCTIONS_FORMAT) => BOUND_FUNCTIONS_FORMAT,
        Some(SPREAD_FORMAT) => SPREAD_FORMAT,
        Some(ARRAY_METHODS_FORMAT) => ARRAY_METHODS_FORMAT,
        Some(GUEST_SYMBOLS_FORMAT) => GUEST_SYMBOLS_FORMAT,
        Some(COALESCING_FORMAT) => COALESCING_FORMAT,
        Some(BITWISE_FORMAT) => BITWISE_FORMAT,
        Some(BOXED_SCALARS_FORMAT) => BOXED_SCALARS_FORMAT,
        Some(DURABLE_SET_FORMAT) => DURABLE_SET_FORMAT,
        Some(SET_COMPOSITION_FORMAT) => SET_COMPOSITION_FORMAT,
        Some(NATIVE_ERRORS_FORMAT) => NATIVE_ERRORS_FORMAT,
        Some(AGGREGATE_ERROR_FORMAT) => AGGREGATE_ERROR_FORMAT,
        Some(GENERATORS_FORMAT) => GENERATORS_FORMAT,
        Some(PROMISE_COMBINATORS_FORMAT) => PROMISE_COMBINATORS_FORMAT,
        Some(TEMPLATE_LITERALS_FORMAT) => TEMPLATE_LITERALS_FORMAT,
        Some(UINT8ARRAY_ITERATION_FORMAT) => UINT8ARRAY_ITERATION_FORMAT,
        Some(BASE_CLASSES_FORMAT) => BASE_CLASSES_FORMAT,
        Some(NEW_TARGET_FORMAT) => NEW_TARGET_FORMAT,
        Some(DERIVED_CLASSES_FORMAT) => DERIVED_CLASSES_FORMAT,
        Some(REFLECT_CALL_FORMAT) => REFLECT_CALL_FORMAT,
        Some(ARGUMENTS_OBJECT_FORMAT) => ARGUMENTS_OBJECT_FORMAT,
        Some(PUBLIC_CLASS_ELEMENTS_FORMAT) => PUBLIC_CLASS_ELEMENTS_FORMAT,
        Some(PRIVATE_CLASS_ELEMENTS_FORMAT) => PRIVATE_CLASS_ELEMENTS_FORMAT,
        Some(OPTIONAL_CHAINS_AND_LOGICAL_ASSIGNMENT_FORMAT) => {
            OPTIONAL_CHAINS_AND_LOGICAL_ASSIGNMENT_FORMAT
        }
        Some(ASYNC_ITERATION_FORMAT) => ASYNC_ITERATION_FORMAT,
        Some(ASYNC_GENERATORS_FORMAT) => ASYNC_GENERATORS_FORMAT,
        Some(ASSIGNMENT_PATTERNS_FORMAT) => ASSIGNMENT_PATTERNS_FORMAT,
        Some(REGEXP_FORMAT) => REGEXP_FORMAT,
        Some(REGEXP_LOOKAHEAD_FORMAT) => REGEXP_LOOKAHEAD_FORMAT,
        Some(STRING_CODE_UNITS_FORMAT) => STRING_CODE_UNITS_FORMAT,
        Some(BIGINT_PRIMITIVE_FORMAT) => BIGINT_PRIMITIVE_FORMAT,
        Some(BIGINT_ARITHMETIC_FORMAT) => BIGINT_ARITHMETIC_FORMAT,
        Some(STRING_CHAR_CODE_AT_FORMAT) => STRING_CHAR_CODE_AT_FORMAT,
        Some(ARRAY_CALLBACK_METHODS_FORMAT) => ARRAY_CALLBACK_METHODS_FORMAT,
        Some(LARGE_BYTE_VIEWS_FORMAT) => LARGE_BYTE_VIEWS_FORMAT,
        Some(TYPED_ARRAY_SET_FORMAT) => TYPED_ARRAY_SET_FORMAT,
        Some(NAMED_ASYNC_FUNCTIONS_FORMAT) => NAMED_ASYNC_FUNCTIONS_FORMAT,
        Some(ARRAY_REDUCTION_FORMAT) => ARRAY_REDUCTION_FORMAT,
        Some(REGEXP_PROPERTIES_FORMAT) => REGEXP_PROPERTIES_FORMAT,
        Some(STRING_FROM_CODE_POINT_FORMAT) => STRING_FROM_CODE_POINT_FORMAT,
        Some(ARRAY_PROTOTYPE_TO_STRING_FORMAT) => ARRAY_PROTOTYPE_TO_STRING_FORMAT,
        Some(BIGINT_OBJECTS_FORMAT) => BIGINT_OBJECTS_FORMAT,
        Some(BIGINT_COMPARISONS_FORMAT) => BIGINT_COMPARISONS_FORMAT,
        Some(BIGINT_OPERATORS_FORMAT) => BIGINT_OPERATORS_FORMAT,
        Some(OBJECT_DESCRIPTORS_FORMAT) => OBJECT_DESCRIPTORS_FORMAT,
        Some(JSON_FORMAT) => JSON_FORMAT,
        Some(PROXY_FORMAT) => PROXY_FORMAT,
        Some(OBJECT_ENUMERATION_FORMAT) => OBJECT_ENUMERATION_FORMAT,
        Some(REGEXP_MODIFIERS_FORMAT) => REGEXP_MODIFIERS_FORMAT,
        Some(ARRAY_SEARCH_FORMAT) => ARRAY_SEARCH_FORMAT,
        Some(NUMERIC_GLOBALS_FORMAT) => NUMERIC_GLOBALS_FORMAT,
        Some(WEAK_COLLECTIONS_FORMAT) => WEAK_COLLECTIONS_FORMAT,
        Some(FINALIZATION_CELLS_FORMAT) => FINALIZATION_CELLS_FORMAT,
        #[cfg(all(
            any(test, feature = "native-finalization"),
            feature = "gc-queries",
            not(target_arch = "wasm32")
        ))]
        Some(FINALIZATION_CLEANUP_FORMAT) => FINALIZATION_CLEANUP_FORMAT,
        Some(EXPONENTIATION_FORMAT) => EXPONENTIATION_FORMAT,
        Some(EXACT_MATH_FORMAT) => EXACT_MATH_FORMAT,
        Some(OBJECT_METHODS_FORMAT) => OBJECT_METHODS_FORMAT,
        Some(OBJECT_REST_SPREAD_FORMAT) => OBJECT_REST_SPREAD_FORMAT,
        Some(REFLECTION_KEYS_FORMAT) => REFLECTION_KEYS_FORMAT,
        Some(FOR_IN_FORMAT) => FOR_IN_FORMAT,
        Some(PROMISE_METHODS_FORMAT) => PROMISE_METHODS_FORMAT,
        Some(STRING_ITERATORS_FORMAT) => STRING_ITERATORS_FORMAT,
        Some(BINDING_PATTERNS_FORMAT) => BINDING_PATTERNS_FORMAT,
        Some(MAP_ITERATION_FORMAT) => MAP_ITERATION_FORMAT,
        Some(ITERATORS_FORMAT) => ITERATORS_FORMAT,
        Some(BINDINGS_FORMAT) => BINDINGS_FORMAT,
        Some(EXCEPTION_FORMAT) => EXCEPTION_FORMAT,
        Some(ASYNC_FORMAT) => ASYNC_FORMAT,
        Some(PROMISE_FORMAT) => PROMISE_FORMAT,
        Some(format) => consumer_format(format).map_or(FORMAT, |tuple| tuple.format),
        None => FORMAT,
    }
}

pub(crate) fn incompatible_format() -> StoreError {
    problem(
        StoreErrorKind::UnsupportedFormat,
        "cannot change the execution format on an existing checkpoint or staged group",
    )
}

pub(crate) fn problem(kind: StoreErrorKind, message: impl Into<String>) -> StoreError {
    StoreError {
        kind,
        diagnostic: message.into(),
    }
}

#[cfg(feature = "checkpoint-transfer")]
pub(crate) fn corrupt(message: impl Into<String>) -> StoreError {
    problem(StoreErrorKind::Corrupt, message)
}

#[cfg(any(
    feature = "browser-cli",
    all(
        any(feature = "gc-queries", feature = "native-sqlite"),
        not(target_arch = "wasm32")
    )
))]
pub(crate) fn is_canonical_frontier(frontier: &str) -> bool {
    !frontier.is_empty()
        && (frontier.len() == 1 || !frontier.starts_with('0'))
        && frontier.bytes().all(|byte| byte.is_ascii_digit())
}

// Decimal input-byte encoding preserves the entire frontier across checkpoints.
pub(crate) fn add_frontier(initial: &str, increment: u64) -> String {
    let mut carry = u128::from(increment);
    let mut result: Vec<_> = initial
        .bytes()
        .rev()
        .map(|byte| {
            carry += u128::from(byte - b'0');
            let digit = char::from(b'0' + (carry % 10) as u8);
            carry /= 10;
            digit
        })
        .collect();
    while carry > 0 {
        result.push(char::from(b'0' + (carry % 10) as u8));
        carry /= 10;
    }
    result.into_iter().rev().collect()
}

/// Open and read committed snapshots and start private checkpoint groups.
///
/// A head is a snapshot token scoped to this store's lineage. Reads through an
/// old token may return [StoreErrorKind::Stale]. Dropping the token releases it.
pub trait Store {
    type Group<'a>: StoreGroup
    where
        Self: 'a;

    /// Return `None` for fresh storage, after validating its format.
    fn snapshot(&self) -> Result<Option<Head>, StoreError>;

    /// Return one point result per key, preserving order and duplicates.
    fn read(&self, snapshot: &Head, keys: &[PointKey]) -> Result<Vec<Option<Vec<u8>>>, StoreError>;

    fn batch(
        &self,
        snapshot: &Head,
        revision: &str,
    ) -> Result<Option<Vec<OutboundRecord>>, StoreError>;

    fn begin(&self, expected: Option<&str>) -> Result<Self::Group<'_>, StoreError>;

    /// Set `settled` only once the original attempt can no longer publish.
    fn reconcile(&self, expected: Option<&str>, attempt: &str, settled: bool) -> Reconciliation {
        if !settled {
            return Reconciliation::Unresolved;
        }
        reconcile_head(self, expected, attempt)
    }
}

fn reconcile_head(
    store: &(impl Store + ?Sized),
    expected: Option<&str>,
    attempt: &str,
) -> Reconciliation {
    match store.snapshot() {
        Ok(Some(head)) if head.revision == attempt => Reconciliation::Committed(Checkpoint {
            revision: head.revision,
            format_version: head.format_version,
        }),
        Ok(head) if head.as_ref().map(|head| head.revision.as_str()) == expected => {
            Reconciliation::Unpublished
        }
        _ => Reconciliation::Unresolved,
    }
}

/// Evidence that trusted initialization or reopen verified the lineage for a group.
pub struct ConsumerEnrollment([u8; 32]);

impl ConsumerEnrollment {
    pub(crate) fn new(lineage: [u8; 32]) -> Self {
        Self(lineage)
    }

    /// Consume the enrollment evidence and obtain the verified lineage.
    pub fn into_lineage(self) -> [u8; 32] {
        self.0
    }
}

/// Outcome of a selected read whose body is copied only after approval.
pub enum PrecopyRead {
    Missing,
    Refused,
    Present(Vec<u8>),
}

/// Selected point metadata and byte probes that do not copy its whole body.
pub trait PrecopyPoint {
    /// Encoded point length within the selected view.
    fn len(&self) -> usize;

    fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Read one byte from that view, or return `None` for an out-of-range offset.
    fn byte(&mut self, offset: usize) -> Result<Option<u8>, StoreError>;
}

struct BorrowedPrecopyPoint<'a>(&'a [u8]);

impl PrecopyPoint for BorrowedPrecopyPoint<'_> {
    fn len(&self) -> usize {
        self.0.len()
    }

    fn byte(&mut self, offset: usize) -> Result<Option<u8>, StoreError> {
        Ok(self.0.get(offset).copied())
    }
}

/// A private checkpoint group with a rollback boundary per delivery.
///
/// Staging, read or rollback failures invalidate the group. Dropping a live
/// group aborts the entire group. All publication outcomes consume the group.
pub trait StoreGroup {
    /// The format selected for this group's next publication.
    fn checkpoint_format(&self) -> &str {
        FORMAT
    }

    /// Select the Promise format at a fresh administrative safe point.
    /// Implementations that support it must publish the format with the records.
    fn enable_promise_format(&mut self) -> Result<(), StoreError> {
        Err(incompatible_format())
    }

    /// Select the async format at a fresh administrative safe point.
    /// Implementations that support it must publish the format with the records.
    fn enable_async_format(&mut self) -> Result<(), StoreError> {
        Err(incompatible_format())
    }

    /// Select the protected-region format at a fresh administrative safe point.
    fn enable_exception_format(&mut self) -> Result<(), StoreError> {
        Err(incompatible_format())
    }

    /// Select the Script bindings format at a fresh administrative safe point.
    fn enable_bindings_format(&mut self) -> Result<(), StoreError> {
        Err(incompatible_format())
    }

    /// Select the iterator format at a fresh administrative safe point.
    fn enable_iterators_format(&mut self) -> Result<(), StoreError> {
        Err(incompatible_format())
    }

    /// Select indexed Map records at a fresh administrative safe point.
    fn enable_map_iteration_format(&mut self) -> Result<(), StoreError> {
        Err(incompatible_format())
    }

    /// Select the binding-pattern format at a fresh administrative safe point.
    fn enable_binding_patterns_format(&mut self) -> Result<(), StoreError> {
        Err(incompatible_format())
    }

    /// Select the String iterator format at a fresh administrative safe point.
    fn enable_string_iterators_format(&mut self) -> Result<(), StoreError> {
        Err(incompatible_format())
    }

    /// Select Promise methods on a fresh administrative group.
    fn enable_promise_methods_format(&mut self) -> Result<(), StoreError> {
        Err(incompatible_format())
    }

    /// Select the property enumeration format at a fresh administrative safe point.
    fn enable_for_in_format(&mut self) -> Result<(), StoreError> {
        Err(incompatible_format())
    }

    /// Select own-key reflection at a fresh administrative safe point.
    fn enable_reflection_keys_format(&mut self) -> Result<(), StoreError> {
        Err(incompatible_format())
    }

    /// Select bound-function records at a fresh administrative safe point.
    fn enable_bound_functions_format(&mut self) -> Result<(), StoreError> {
        Err(incompatible_format())
    }

    /// Select iterable spread at a fresh administrative safe point.
    fn enable_spread_format(&mut self) -> Result<(), StoreError> {
        Err(incompatible_format())
    }

    /// Select Number bitwise operators at a fresh administrative safe point.
    fn enable_bitwise_format(&mut self) -> Result<(), StoreError> {
        Err(incompatible_format())
    }

    /// Select boxed Number and Boolean at a fresh administrative safe point.
    fn enable_boxed_scalars_format(&mut self) -> Result<(), StoreError> {
        Err(incompatible_format())
    }
    /// Select durable Set at a fresh administrative safe point.
    fn enable_durable_set_format(&mut self) -> Result<(), StoreError> {
        Err(incompatible_format())
    }
    /// Select Set composition at a fresh administrative safe point.
    fn enable_set_composition_format(&mut self) -> Result<(), StoreError> {
        Err(incompatible_format())
    }
    /// Select native Errors at a fresh administrative safe point.
    fn enable_native_errors_format(&mut self) -> Result<(), StoreError> {
        Err(incompatible_format())
    }
    /// Select AggregateError at a fresh administrative safe point.
    fn enable_aggregate_error_format(&mut self) -> Result<(), StoreError> {
        Err(incompatible_format())
    }
    /// Select Generators at a fresh administrative safe point.
    fn enable_generators_format(&mut self) -> Result<(), StoreError> {
        Err(incompatible_format())
    }
    /// Select Promise combinators at a fresh administrative safe point.
    fn enable_promise_combinators_format(&mut self) -> Result<(), StoreError> {
        Err(incompatible_format())
    }
    /// Select template literals at a fresh administrative safe point.
    fn enable_template_literals_format(&mut self) -> Result<(), StoreError> {
        Err(incompatible_format())
    }
    /// Select Uint8Array iteration at a fresh administrative safe point.
    fn enable_uint8array_iteration_format(&mut self) -> Result<(), StoreError> {
        Err(incompatible_format())
    }
    /// Select public base classes at a fresh administrative safe point.
    fn enable_base_classes_format(&mut self) -> Result<(), StoreError> {
        Err(incompatible_format())
    }
    /// Select lexical new.target at a fresh administrative safe point.
    fn enable_new_target_format(&mut self) -> Result<(), StoreError> {
        Err(incompatible_format())
    }
    /// Select public derived classes at a fresh administrative safe point.
    fn enable_derived_classes_format(&mut self) -> Result<(), StoreError> {
        Err(incompatible_format())
    }
    /// Select reflective calls and construction at a fresh administrative safe point.
    fn enable_reflect_call_format(&mut self) -> Result<(), StoreError> {
        Err(incompatible_format())
    }
    /// Select strict arguments objects at a fresh administrative safe point.
    fn enable_arguments_object_format(&mut self) -> Result<(), StoreError> {
        Err(incompatible_format())
    }
    /// Select public class elements at a fresh administrative safe point.
    fn enable_public_class_elements_format(&mut self) -> Result<(), StoreError> {
        Err(incompatible_format())
    }
    /// Select private class elements at a fresh administrative safe point.
    fn enable_private_class_elements_format(&mut self) -> Result<(), StoreError> {
        Err(incompatible_format())
    }
    /// Select optional chains and logical assignment at a fresh administrative safe point.
    fn enable_optional_chains_and_logical_assignment_format(&mut self) -> Result<(), StoreError> {
        Err(incompatible_format())
    }
    /// Select asynchronous iteration at a fresh administrative safe point.
    fn enable_async_iteration_format(&mut self) -> Result<(), StoreError> {
        Err(incompatible_format())
    }
    /// Select async generators at a fresh administrative safe point.
    fn enable_async_generators_format(&mut self) -> Result<(), StoreError> {
        Err(incompatible_format())
    }
    /// Select assignment patterns at a fresh administrative safe point.
    fn enable_assignment_patterns_format(&mut self) -> Result<(), StoreError> {
        Err(incompatible_format())
    }
    /// Select RegExp at a fresh administrative safe point.
    fn enable_regexp_format(&mut self) -> Result<(), StoreError> {
        Err(incompatible_format())
    }

    fn enable_regexp_lookahead_format(&mut self) -> Result<(), StoreError> {
        Err(incompatible_format())
    }
    /// Select the native String code-unit methods at a fresh administrative safe point.
    fn enable_string_code_units_format(&mut self) -> Result<(), StoreError> {
        Err(incompatible_format())
    }

    fn enable_bigint_primitive_format(&mut self) -> Result<(), StoreError> {
        Err(incompatible_format())
    }
    fn enable_bigint_arithmetic_format(&mut self) -> Result<(), StoreError> {
        Err(incompatible_format())
    }

    fn enable_string_char_code_at_format(&mut self) -> Result<(), StoreError> {
        Err(incompatible_format())
    }

    fn enable_array_callback_methods_format(&mut self) -> Result<(), StoreError> {
        Err(incompatible_format())
    }

    fn enable_large_byte_views_format(&mut self) -> Result<(), StoreError> {
        Err(incompatible_format())
    }

    fn enable_typed_array_set_format(&mut self) -> Result<(), StoreError> {
        Err(incompatible_format())
    }

    fn enable_named_async_functions_format(&mut self) -> Result<(), StoreError> {
        Err(incompatible_format())
    }
    fn enable_array_reduction_format(&mut self) -> Result<(), StoreError> {
        Err(incompatible_format())
    }
    fn enable_regexp_properties_format(&mut self) -> Result<(), StoreError> {
        Err(incompatible_format())
    }
    fn enable_string_from_code_point_format(&mut self) -> Result<(), StoreError> {
        Err(incompatible_format())
    }
    fn enable_array_prototype_to_string_format(&mut self) -> Result<(), StoreError> {
        Err(incompatible_format())
    }
    fn enable_bigint_objects_format(&mut self) -> Result<(), StoreError> {
        Err(incompatible_format())
    }
    fn enable_bigint_comparisons_format(&mut self) -> Result<(), StoreError> {
        Err(incompatible_format())
    }
    fn enable_bigint_operators_format(&mut self) -> Result<(), StoreError> {
        Err(incompatible_format())
    }
    fn enable_object_descriptors_format(&mut self) -> Result<(), StoreError> {
        Err(incompatible_format())
    }
    fn enable_json_format(&mut self) -> Result<(), StoreError> {
        Err(incompatible_format())
    }
    fn enable_proxy_format(&mut self) -> Result<(), StoreError> {
        Err(incompatible_format())
    }

    /// Select native Object enumeration at a fresh administrative safe point.
    fn enable_object_enumeration_format(&mut self) -> Result<(), StoreError> {
        Err(incompatible_format())
    }

    /// Select scoped RegExp modifiers on a fresh native base store.
    fn enable_regexp_modifiers_format(&mut self) -> Result<(), StoreError> {
        Err(incompatible_format())
    }

    /// Select Array search on a fresh native base store.
    fn enable_array_search_format(&mut self) -> Result<(), StoreError> {
        Err(incompatible_format())
    }

    /// Select numeric globals on a fresh native base store.
    fn enable_numeric_globals_format(&mut self) -> Result<(), StoreError> {
        Err(incompatible_format())
    }

    /// Select weak collections on a fresh native base store.
    fn enable_weak_collections_format(&mut self) -> Result<(), StoreError> {
        Err(incompatible_format())
    }

    /// Select logical collection and cleanup on an empty native lineage.
    #[cfg(all(feature = "native-finalization", not(target_arch = "wasm32")))]
    fn enable_finalization_registry_format(&mut self) -> Result<(), StoreError> {
        Err(incompatible_format())
    }

    /// Only an exclusive writer with its own bound eligibility history is admitted.
    #[cfg(all(feature = "native-finalization", not(target_arch = "wasm32")))]
    #[doc(hidden)]
    fn native_finalization_enabled(&self) -> bool {
        false
    }

    #[cfg(all(feature = "native-finalization", not(target_arch = "wasm32")))]
    #[doc(hidden)]
    fn run_finalization_input(
        &mut self,
        _input: crate::vm::FinalizationInput<'_>,
        _budget: u64,
    ) -> Result<crate::vm::DeliveryProgress, StoreError> {
        Err(incompatible_format())
    }

    /// Select synchronous registry operations on an empty native development store.
    fn enable_finalization_cells_format(&mut self) -> Result<(), StoreError> {
        Err(incompatible_format())
    }

    /// Select Number exponentiation at a fresh administrative safe point.
    fn enable_exponentiation_format(&mut self) -> Result<(), StoreError> {
        Err(incompatible_format())
    }

    /// Opt in to retained consumer invocation. An opted-in group must
    /// implement exact artifact length lookup and noncommittable invalidation.
    /// Callers must check this capability even when reopening an extension head.
    fn supports_consumer_message_delivery(&self) -> bool {
        false
    }

    /// Invalidate this group and discard all of its unpublished changes.
    /// This operation is idempotent, including after an adapter has aborted itself.
    fn fail_group(&mut self);

    /// The verified lineage for this open group, if it has been enrolled.
    fn consumer_lineage(&self) -> Option<[u8; 32]> {
        None
    }

    /// Bind the verified lineage for this group only.
    fn bind_consumer_lineage(&mut self, _enrollment: ConsumerEnrollment) -> Result<(), StoreError> {
        Err(incompatible_format())
    }

    /// Select retained consumer invocation on a fresh administrative group.
    fn enable_consumer_message_delivery_format(&mut self) -> Result<(), StoreError> {
        Err(incompatible_format())
    }

    /// Select Number bitwise operators and retained consumer invocation on a fresh group.
    fn enable_bitwise_consumer_message_delivery_format(&mut self) -> Result<(), StoreError> {
        Err(incompatible_format())
    }

    /// Select boxed Number and Boolean and retained consumer invocation on a fresh group.
    fn enable_boxed_scalars_consumer_message_delivery_format(&mut self) -> Result<(), StoreError> {
        Err(incompatible_format())
    }
    /// Select durable Set and retained consumer invocation on a fresh group.
    fn enable_durable_set_consumer_message_delivery_format(&mut self) -> Result<(), StoreError> {
        Err(incompatible_format())
    }
    /// Select Set composition and retained consumer invocation on a fresh group.
    fn enable_set_composition_consumer_message_delivery_format(
        &mut self,
    ) -> Result<(), StoreError> {
        Err(incompatible_format())
    }
    /// Select native Errors and retained consumer invocation on a fresh group.
    fn enable_native_errors_consumer_message_delivery_format(&mut self) -> Result<(), StoreError> {
        Err(incompatible_format())
    }
    /// Select AggregateError and retained consumer invocation on a fresh group.
    fn enable_aggregate_error_consumer_message_delivery_format(
        &mut self,
    ) -> Result<(), StoreError> {
        Err(incompatible_format())
    }
    /// Select Generators and retained consumer invocation on a fresh group.
    fn enable_generators_consumer_message_delivery_format(&mut self) -> Result<(), StoreError> {
        Err(incompatible_format())
    }
    /// Select Promise combinators and retained consumer invocation on a fresh group.
    fn enable_promise_combinators_consumer_message_delivery_format(
        &mut self,
    ) -> Result<(), StoreError> {
        Err(incompatible_format())
    }
    /// Select template literals and retained consumer invocation on a fresh group.
    fn enable_template_literals_consumer_message_delivery_format(
        &mut self,
    ) -> Result<(), StoreError> {
        Err(incompatible_format())
    }
    /// Select Uint8Array iteration and retained consumer invocation on a fresh group.
    fn enable_uint8array_iteration_consumer_message_delivery_format(
        &mut self,
    ) -> Result<(), StoreError> {
        Err(incompatible_format())
    }
    /// Select public base classes and retained consumer invocation on a fresh group.
    fn enable_base_classes_consumer_message_delivery_format(&mut self) -> Result<(), StoreError> {
        Err(incompatible_format())
    }
    /// Select lexical new.target and retained consumer invocation on a fresh group.
    fn enable_new_target_consumer_message_delivery_format(&mut self) -> Result<(), StoreError> {
        Err(incompatible_format())
    }
    /// Select public derived classes and retained invocation on a fresh group.
    fn enable_derived_classes_consumer_message_delivery_format(
        &mut self,
    ) -> Result<(), StoreError> {
        Err(incompatible_format())
    }
    /// Select reflective calls and construction and retained invocation on a fresh group.
    fn enable_reflect_call_consumer_message_delivery_format(&mut self) -> Result<(), StoreError> {
        Err(incompatible_format())
    }
    /// Select strict arguments objects and retained invocation on a fresh group.
    fn enable_arguments_object_consumer_message_delivery_format(
        &mut self,
    ) -> Result<(), StoreError> {
        Err(incompatible_format())
    }
    /// Select public class elements and retained invocation on a fresh group.
    fn enable_public_class_elements_consumer_message_delivery_format(
        &mut self,
    ) -> Result<(), StoreError> {
        Err(incompatible_format())
    }
    /// Select private class elements and retained invocation on a fresh group.
    fn enable_private_class_elements_consumer_message_delivery_format(
        &mut self,
    ) -> Result<(), StoreError> {
        Err(incompatible_format())
    }
    /// Select optional chains and logical assignment and retained invocation on a fresh group.
    fn enable_optional_chains_and_logical_assignment_consumer_message_delivery_format(
        &mut self,
    ) -> Result<(), StoreError> {
        Err(incompatible_format())
    }
    /// Select asynchronous iteration and retained invocation on a fresh group.
    fn enable_async_iteration_consumer_message_delivery_format(
        &mut self,
    ) -> Result<(), StoreError> {
        Err(incompatible_format())
    }
    /// Select async generators and retained invocation on a fresh group.
    fn enable_async_generators_consumer_message_delivery_format(
        &mut self,
    ) -> Result<(), StoreError> {
        Err(incompatible_format())
    }
    /// Select assignment patterns and retained invocation on a fresh group.
    fn enable_assignment_patterns_consumer_message_delivery_format(
        &mut self,
    ) -> Result<(), StoreError> {
        Err(incompatible_format())
    }
    /// Select RegExp and retained invocation on a fresh group.
    fn enable_regexp_consumer_message_delivery_format(&mut self) -> Result<(), StoreError> {
        Err(incompatible_format())
    }

    fn enable_regexp_lookahead_consumer_message_delivery_format(
        &mut self,
    ) -> Result<(), StoreError> {
        Err(incompatible_format())
    }
    /// Select the native String code-unit methods and retained invocation on a fresh group.
    fn enable_string_code_units_consumer_message_delivery_format(
        &mut self,
    ) -> Result<(), StoreError> {
        Err(incompatible_format())
    }

    fn enable_bigint_primitive_consumer_message_delivery_format(
        &mut self,
    ) -> Result<(), StoreError> {
        Err(incompatible_format())
    }
    fn enable_bigint_arithmetic_consumer_message_delivery_format(
        &mut self,
    ) -> Result<(), StoreError> {
        Err(incompatible_format())
    }

    fn enable_string_char_code_at_consumer_message_delivery_format(
        &mut self,
    ) -> Result<(), StoreError> {
        Err(incompatible_format())
    }

    fn enable_array_callback_methods_consumer_message_delivery_format(
        &mut self,
    ) -> Result<(), StoreError> {
        Err(incompatible_format())
    }

    fn enable_large_byte_views_consumer_message_delivery_format(
        &mut self,
    ) -> Result<(), StoreError> {
        Err(incompatible_format())
    }

    fn enable_typed_array_set_consumer_message_delivery_format(
        &mut self,
    ) -> Result<(), StoreError> {
        Err(incompatible_format())
    }

    fn enable_named_async_functions_consumer_message_delivery_format(
        &mut self,
    ) -> Result<(), StoreError> {
        Err(incompatible_format())
    }
    fn enable_array_reduction_consumer_message_delivery_format(
        &mut self,
    ) -> Result<(), StoreError> {
        Err(incompatible_format())
    }
    fn enable_regexp_properties_consumer_message_delivery_format(
        &mut self,
    ) -> Result<(), StoreError> {
        Err(incompatible_format())
    }
    fn enable_string_from_code_point_consumer_message_delivery_format(
        &mut self,
    ) -> Result<(), StoreError> {
        Err(incompatible_format())
    }
    fn enable_array_prototype_to_string_consumer_message_delivery_format(
        &mut self,
    ) -> Result<(), StoreError> {
        Err(incompatible_format())
    }
    fn enable_bigint_objects_consumer_message_delivery_format(&mut self) -> Result<(), StoreError> {
        Err(incompatible_format())
    }
    fn enable_bigint_comparisons_consumer_message_delivery_format(
        &mut self,
    ) -> Result<(), StoreError> {
        Err(incompatible_format())
    }
    fn enable_bigint_operators_consumer_message_delivery_format(
        &mut self,
    ) -> Result<(), StoreError> {
        Err(incompatible_format())
    }
    fn enable_object_descriptors_consumer_message_delivery_format(
        &mut self,
    ) -> Result<(), StoreError> {
        Err(incompatible_format())
    }
    fn enable_json_consumer_message_delivery_format(&mut self) -> Result<(), StoreError> {
        Err(incompatible_format())
    }
    fn enable_proxy_consumer_message_delivery_format(&mut self) -> Result<(), StoreError> {
        Err(incompatible_format())
    }

    /// Select nullish coalescing at a fresh administrative safe point.
    fn enable_coalescing_format(&mut self) -> Result<(), StoreError> {
        Err(incompatible_format())
    }

    /// Select durable guest Symbols at a fresh administrative safe point.
    fn enable_guest_symbols_format(&mut self) -> Result<(), StoreError> {
        Err(incompatible_format())
    }

    /// Select Array methods at a fresh administrative safe point.
    fn enable_array_methods_format(&mut self) -> Result<(), StoreError> {
        Err(incompatible_format())
    }

    /// Select deterministic Math at a fresh administrative safe point.
    fn enable_exact_math_format(&mut self) -> Result<(), StoreError> {
        Err(incompatible_format())
    }

    /// Select object methods at a fresh administrative safe point.
    fn enable_object_methods_format(&mut self) -> Result<(), StoreError> {
        Err(incompatible_format())
    }

    /// Select object rest and spread at a fresh administrative safe point.
    fn enable_object_rest_spread_format(&mut self) -> Result<(), StoreError> {
        Err(incompatible_format())
    }

    fn stage_group(&mut self, changes: &[Change]) -> Result<(), StoreError>;
    fn begin_delivery(&mut self) -> Result<(), StoreError>;
    fn stage(&mut self, changes: &[Change], outputs: &[Output]) -> Result<(), StoreError>;
    fn read(&mut self, keys: &[PointKey]) -> Result<Vec<Option<Vec<u8>>>, StoreError>;
    /// Read one point from the same view as [Self::read].
    /// An absent point returns `None`. The byte limit is inclusive.
    /// An oversized value returns [StoreErrorKind::Corrupt] and invalidates the group
    /// before copying the payload into the result.
    fn read_bounded(
        &mut self,
        key: &PointKey,
        max_bytes: usize,
    ) -> Result<Option<Vec<u8>>, StoreError>;

    /// Seek one visible index row within an exact format-68 owner/token range.
    /// Resuming after a cell excludes its key, even if it has been deleted.
    /// Both key and marker widths are checked before copying the selected row.
    #[doc(hidden)]
    fn seek_finalization_token(
        &mut self,
        _range: &FinalizationTokenRange,
        _after: Option<core::num::NonZeroU64>,
    ) -> Result<Option<FinalizationTokenIndexHit>, StoreError> {
        Err(incompatible_format())
    }

    /// Probe a registry's framed owner state without loading the callback.
    /// Use the same delivery overlay as the following bounded read.
    #[doc(hidden)]
    fn read_finalization_owner_len(
        &mut self,
        _owner: core::num::NonZeroU64,
    ) -> Result<Option<usize>, StoreError> {
        Err(incompatible_format())
    }

    /// Read only the width of an exact format-68 held companion.
    #[doc(hidden)]
    fn read_finalization_held_len(&mut self, _key: &PointKey) -> Result<Option<usize>, StoreError> {
        Err(incompatible_format())
    }

    /// Inspect the selected ordinary point as borrowed storage before copying it.
    /// The adapter validates the bound and selects the current overlay/revision
    /// before invoking `approve`. A refusal leaves the group usable for rollback.
    fn read_bounded_with(
        &mut self,
        _key: &PointKey,
        _max_bytes: usize,
        _approve: &mut dyn FnMut(&[u8]) -> bool,
    ) -> Result<PrecopyRead, StoreError> {
        Err(problem(
            StoreErrorKind::UnsupportedFormat,
            "store group does not support pre-copy point reads",
        ))
    }

    /// Inspect a selected point's length and individual bytes before approving a body copy.
    /// A refusal leaves the group usable for rollback.
    fn read_bounded_with_probe(
        &mut self,
        key: &PointKey,
        max_bytes: usize,
        approve: &mut dyn FnMut(&mut dyn PrecopyPoint) -> Result<bool, StoreError>,
    ) -> Result<PrecopyRead, StoreError> {
        let mut failure = None;
        let result = self.read_bounded_with(key, max_bytes, &mut |body| match approve(
            &mut BorrowedPrecopyPoint(body),
        ) {
            Ok(approved) => approved,
            Err(error) => {
                failure = Some(error);
                false
            }
        })?;
        match failure {
            Some(error) => {
                self.fail_group();
                Err(error)
            }
            None => Ok(result),
        }
    }

    /// Return a code artifact's exact length in the same view as [Self::read].
    /// An absent artifact returns `None`. The byte limit is inclusive.
    /// Implementations must not load the payload. Invalid keys and oversized
    /// values return [StoreErrorKind::Corrupt] and invalidate the group.
    fn read_artifact_len(
        &mut self,
        _key: &PointKey,
        _max_bytes: usize,
    ) -> Result<Option<usize>, StoreError> {
        Err(problem(
            StoreErrorKind::UnsupportedFormat,
            "store group does not support code artifact length lookup",
        ))
    }
    fn finish_delivery(&mut self) -> Result<(), StoreError>;
    fn discard_delivery(&mut self) -> Result<(), StoreError>;
    /// Consume the handle. Discard also succeeds when failure already closed the group.
    fn discard(self) -> Result<(), StoreError>;
    fn commit(self, next: NextHead, retire: &[String]) -> Publication;
}

#[cfg(test)]
mod precopy_tests {
    use super::*;
    use std::panic::{catch_unwind, AssertUnwindSafe};

    #[test]
    fn callback_error_invalidates_group_but_refusal_allows_rollback() {
        let store = MemoryStore::new();
        let key = PointKey {
            space: Space::Heap,
            key: b"probe".to_vec(),
        };
        let mut group = store.begin(None).unwrap();
        group.begin_delivery().unwrap();
        group
            .stage(&[Change::Put(key.clone(), vec![42])], &[])
            .unwrap();
        let refused = group.read_bounded_with_probe(&key, 1, &mut |point| {
            assert_eq!(point.byte(0)?, Some(42));
            Ok(false)
        });
        assert!(matches!(refused, Ok(PrecopyRead::Refused)));
        group.discard_delivery().unwrap();

        group.begin_delivery().unwrap();
        group
            .stage(&[Change::Put(key.clone(), vec![42])], &[])
            .unwrap();
        let failure = problem(StoreErrorKind::Storage, "failed probe");
        let result = group.read_bounded_with_probe(&key, 1, &mut |_| Err(failure.clone()));
        assert!(matches!(result, Err(error) if error == failure));
        assert!(catch_unwind(AssertUnwindSafe(|| group.read(&[key]))).is_err());
        assert!(store.snapshot().unwrap().is_none());
    }
}
