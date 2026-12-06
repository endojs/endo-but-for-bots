//! Execute trusted Script programs in the private checkpoint overlay.

mod array_methods;
mod async_from_sync;
mod async_functions;
mod async_generators;
#[cfg(feature = "checkpoint-transfer")]
pub(crate) use async_generators::validate_async_generator_frame;
mod bindings;
mod bound_functions;
#[cfg(any(
    feature = "checkpoint-transfer",
    all(feature = "native-sqlite", not(target_arch = "wasm32"))
))]
pub(crate) mod class_transfer;
#[cfg(feature = "checkpoint-transfer")]
pub(crate) use class_transfer::validate_new_target_transfer;
mod classes;
pub(crate) mod closures;
mod derived;
mod descriptor_keys;
mod json_usage;
mod private_classes;
#[cfg(feature = "checkpoint-transfer")]
pub(crate) use closures::{transfer_closure_entry, CLOSURE_PREFIX};
mod compartment;
pub(crate) use closures::{arrow_this_key, closure_key, MAX_CLOSURE_BYTES};
pub use compartment::admit_guest_compartment;
pub(crate) use compartment::is_guest_compartment;
mod consumer_delivery;
mod consumer_pins;
pub use consumer_delivery::{
    run_resolver_delivery, Scalar, AGGREGATE_ERROR_CONSUMER_INVOKE_SCHEDULE,
    ARGUMENTS_OBJECT_CONSUMER_INVOKE_SCHEDULE, ARRAY_CALLBACK_METHODS_CONSUMER_INVOKE_SCHEDULE,
    ARRAY_PROTOTYPE_TO_STRING_CONSUMER_INVOKE_SCHEDULE, ARRAY_REDUCTION_CONSUMER_INVOKE_SCHEDULE,
    ASSIGNMENT_PATTERNS_CONSUMER_INVOKE_SCHEDULE, ASYNC_GENERATORS_CONSUMER_INVOKE_SCHEDULE,
    ASYNC_ITERATION_CONSUMER_INVOKE_SCHEDULE, BASE_CLASSES_CONSUMER_INVOKE_SCHEDULE,
    BIGINT_ARITHMETIC_CONSUMER_INVOKE_SCHEDULE, BIGINT_COMPARISONS_CONSUMER_INVOKE_SCHEDULE,
    BIGINT_OBJECTS_CONSUMER_INVOKE_SCHEDULE, BIGINT_OPERATORS_CONSUMER_INVOKE_SCHEDULE,
    BIGINT_PRIMITIVE_CONSUMER_INVOKE_SCHEDULE, BITWISE_CONSUMER_INVOKE_SCHEDULE,
    BOXED_SCALARS_CONSUMER_INVOKE_SCHEDULE, CONSUMER_INVOKE_SCHEDULE,
    DERIVED_CLASSES_CONSUMER_INVOKE_SCHEDULE, DURABLE_SET_CONSUMER_INVOKE_SCHEDULE,
    GENERATORS_CONSUMER_INVOKE_SCHEDULE, JSON_CONSUMER_INVOKE_SCHEDULE,
    LARGE_BYTE_VIEWS_CONSUMER_INVOKE_SCHEDULE, NAMED_ASYNC_FUNCTIONS_CONSUMER_INVOKE_SCHEDULE,
    NATIVE_ERRORS_CONSUMER_INVOKE_SCHEDULE, NEW_TARGET_CONSUMER_INVOKE_SCHEDULE,
    OBJECT_DESCRIPTORS_CONSUMER_INVOKE_SCHEDULE,
    OPTIONAL_CHAINS_AND_LOGICAL_ASSIGNMENT_CONSUMER_INVOKE_SCHEDULE,
    PRIVATE_CLASS_ELEMENTS_CONSUMER_INVOKE_SCHEDULE, PROMISE_COMBINATORS_CONSUMER_INVOKE_SCHEDULE,
    PROXY_CONSUMER_INVOKE_SCHEDULE, PUBLIC_CLASS_ELEMENTS_CONSUMER_INVOKE_SCHEDULE,
    REFLECT_CALL_CONSUMER_INVOKE_SCHEDULE, REGEXP_CONSUMER_INVOKE_SCHEDULE,
    REGEXP_LOOKAHEAD_CONSUMER_INVOKE_SCHEDULE, REGEXP_PROPERTIES_CONSUMER_INVOKE_SCHEDULE,
    SET_COMPOSITION_CONSUMER_INVOKE_SCHEDULE, STRING_CHAR_CODE_AT_CONSUMER_INVOKE_SCHEDULE,
    STRING_CODE_UNITS_CONSUMER_INVOKE_SCHEDULE, STRING_FROM_CODE_POINT_CONSUMER_INVOKE_SCHEDULE,
    TEMPLATE_LITERALS_CONSUMER_INVOKE_SCHEDULE, TYPED_ARRAY_SET_CONSUMER_INVOKE_SCHEDULE,
    UINT8ARRAY_ITERATION_CONSUMER_INVOKE_SCHEDULE,
};
#[cfg(feature = "checkpoint-transfer")]
pub(crate) use consumer_pins::check_live_pin;
pub use consumer_pins::{
    initialize_consumer, initialize_consumer_for_profile, open_consumer, recover_resolver,
    release_resolver, retain_resolver, Lineage, Origin, PendingPin, PinEntropy, PinToken,
};
#[cfg(all(feature = "gc-queries", not(target_arch = "wasm32")))]
mod finalization_input;
#[cfg(all(feature = "gc-queries", not(target_arch = "wasm32")))]
pub use finalization_input::{CleanupDeliveryInput, CollectionInput, FinalizationPayloadError};
#[cfg(all(
    any(test, feature = "native-finalization"),
    feature = "gc-queries",
    not(target_arch = "wasm32")
))]
mod finalizer_job;
#[cfg(all(feature = "native-finalization", not(target_arch = "wasm32")))]
pub(crate) use finalizer_job::native::dispatch as dispatch_finalization;
#[cfg(all(feature = "native-finalization", not(target_arch = "wasm32")))]
#[doc(hidden)]
pub use finalizer_job::native::Input as FinalizationInput;
mod for_await;
mod for_in;
mod for_of;
mod generators;
#[cfg(feature = "checkpoint-transfer")]
pub(crate) use generators::validate_generator_frame;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use generators::verified_generator_site;
mod iterators;
mod math;
mod native;
#[cfg(all(feature = "gc-queries", not(target_arch = "wasm32")))]
pub(crate) use native::index_key_for_profile;
mod new_target;
mod object_literal;
mod patterns;
mod promise_aggregate;
mod promise_combinators;
mod promise_methods;
mod promises;
mod protected;
mod realm;
mod reflect_call;
mod regexp;
mod regexp_exec;
#[cfg(feature = "conformance-cli")]
pub use realm::native_errors::thrown_native_error_type;
mod bigint;
mod bigint_bits;
mod bigint_comparisons;
mod bigint_conversions;
mod bigint_objects;
mod bigint_power;
mod bigint_wrappers;
mod spread;
mod super_reference;
mod symbols;
mod template_literals;
mod values;

use std::{
    collections::{BTreeMap, BTreeSet},
    rc::Rc,
};

use crate::{
    compiler::{Binding, Op, ScriptProgram},
    heap::{
        compartment_key, continuation::PendingKind, decode_value_for_profile, encode_value,
        promise::endowment_home_key, ErrorKind, Heap, Native, ObjectId, ObjectKind, Value,
        MAX_STRING_UNITS,
    },
    program_wire::{
        execution_profile, initialize_profile, read_granted_code, resolve_for_profile,
        ProgramError, ScriptProfile, WireError,
    },
    store::{problem, Change, PointKey, Space, StoreError, StoreErrorKind, StoreGroup},
};

pub const SCHEDULE: &str = ScriptProfile::Core.schedule();
pub const PROMISE_SCHEDULE: &str = ScriptProfile::Promise.schedule();
pub const ASYNC_SCHEDULE: &str = ScriptProfile::Async.schedule();
pub const EXCEPTION_SCHEDULE: &str = ScriptProfile::Exception.schedule();
pub const BINDINGS_SCHEDULE: &str = ScriptProfile::Bindings.schedule();
pub const ITERATORS_SCHEDULE: &str = ScriptProfile::Iterators.schedule();
const STACK_LIMIT: usize = 1_024;
pub(crate) const MAX_CALL_DEPTH: u32 = 64;
const MAX_CELL_BYTES: usize = 2 + 2 * MAX_STRING_UNITS;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Endowment {
    pub name: String,
    pub tag: u32,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FuelAccounting {
    pub schedule: &'static str,
    pub initial: u64,
    pub consumed: u64,
    pub remaining: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DeliveryProgress {
    Quiescent {
        fuel: FuelAccounting,
    },
    FuelExhausted {
        fuel: FuelAccounting,
    },
    ResourceExhausted {
        resource: &'static str,
        fuel: FuelAccounting,
    },
    Rejected,
}

const IMMUTABLE_GLOBALS: [&str; 3] = ["undefined", "Infinity", "NaN"];
const RESERVED_ENDOWMENTS: [&str; 4] = ["globalThis", "eval", "Function", "__proto__"];

/// Provision a compartment in the group before beginning a delivery.
pub fn create_compartment(
    group: &mut impl StoreGroup,
    compartment: u64,
    endowments: &[Endowment],
) -> Result<(), StoreError> {
    provision_compartment(group, compartment, endowments, ScriptProfile::Core)
}

/// Provision a compartment with the Promise execution extension.
pub fn create_promise_compartment(
    group: &mut impl StoreGroup,
    compartment: u64,
    endowments: &[Endowment],
) -> Result<(), StoreError> {
    provision_compartment(group, compartment, endowments, ScriptProfile::Promise)
}

/// Provision a compartment with persistent async functions.
pub fn create_async_compartment(
    group: &mut impl StoreGroup,
    compartment: u64,
    endowments: &[Endowment],
) -> Result<(), StoreError> {
    provision_compartment(group, compartment, endowments, ScriptProfile::Async)
}

/// Provision a compartment with protected regions and persistent async functions.
pub fn create_exception_compartment(
    group: &mut impl StoreGroup,
    compartment: u64,
    endowments: &[Endowment],
) -> Result<(), StoreError> {
    provision_compartment(group, compartment, endowments, ScriptProfile::Exception)
}

/// Provision a compartment with Script bindings and ordinary constructors.
pub fn create_bindings_compartment(
    group: &mut impl StoreGroup,
    compartment: u64,
    endowments: &[Endowment],
) -> Result<(), StoreError> {
    provision_compartment(group, compartment, endowments, ScriptProfile::Bindings)
}

/// Provision a compartment with the iterator development profile.
pub fn create_iterator_compartment(
    group: &mut impl StoreGroup,
    compartment: u64,
    endowments: &[Endowment],
) -> Result<(), StoreError> {
    provision_compartment(group, compartment, endowments, ScriptProfile::Iterators)
}

/// Provision a compartment with indexed Map traversal.
pub fn create_map_iteration_compartment(
    group: &mut impl StoreGroup,
    compartment: u64,
    endowments: &[Endowment],
) -> Result<(), StoreError> {
    provision_compartment(group, compartment, endowments, ScriptProfile::MapIteration)
}

/// Provision a compartment with the binding-pattern development profile.
pub fn create_binding_pattern_compartment(
    group: &mut impl StoreGroup,
    compartment: u64,
    endowments: &[Endowment],
) -> Result<(), StoreError> {
    provision_compartment(
        group,
        compartment,
        endowments,
        ScriptProfile::BindingPatterns,
    )
}

/// Provision a compartment with persistent String iterators.
pub fn create_string_iterator_compartment(
    group: &mut impl StoreGroup,
    compartment: u64,
    endowments: &[Endowment],
) -> Result<(), StoreError> {
    provision_compartment(
        group,
        compartment,
        endowments,
        ScriptProfile::StringIterators,
    )
}

/// Provision a compartment with generic Promise methods.
pub fn create_promise_methods_compartment(
    group: &mut impl StoreGroup,
    compartment: u64,
    endowments: &[Endowment],
) -> Result<(), StoreError> {
    provision_compartment(
        group,
        compartment,
        endowments,
        ScriptProfile::PromiseMethods,
    )
}

/// Provision a compartment with persistent strict property enumeration.
pub fn create_for_in_compartment(
    group: &mut impl StoreGroup,
    compartment: u64,
    endowments: &[Endowment],
) -> Result<(), StoreError> {
    provision_compartment(group, compartment, endowments, ScriptProfile::ForIn)
}

/// Provision a compartment with Object own-key reflection.
pub fn create_reflection_keys_compartment(
    group: &mut impl StoreGroup,
    compartment: u64,
    endowments: &[Endowment],
) -> Result<(), StoreError> {
    provision_compartment(
        group,
        compartment,
        endowments,
        ScriptProfile::ReflectionKeys,
    )
}

/// Provision a compartment with durable bound functions.
pub fn create_bound_functions_compartment(
    group: &mut impl StoreGroup,
    compartment: u64,
    endowments: &[Endowment],
) -> Result<(), StoreError> {
    provision_compartment(
        group,
        compartment,
        endowments,
        ScriptProfile::BoundFunctions,
    )
}

/// Provision a compartment with iterable spread in calls, construction and Array literals.
pub fn create_spread_compartment(
    group: &mut impl StoreGroup,
    compartment: u64,
    endowments: &[Endowment],
) -> Result<(), StoreError> {
    provision_compartment(
        group,
        compartment,
        endowments,
        ScriptProfile::IterableSpread,
    )
}

/// Provision a compartment with strict nullish coalescing.
pub fn create_coalescing_compartment(
    group: &mut impl StoreGroup,
    compartment: u64,
    endowments: &[Endowment],
) -> Result<(), StoreError> {
    provision_compartment(group, compartment, endowments, ScriptProfile::Coalescing)
}

/// Provision a compartment with Number exponentiation.
pub fn create_exponentiation_compartment(
    group: &mut impl StoreGroup,
    compartment: u64,
    endowments: &[Endowment],
) -> Result<(), StoreError> {
    provision_compartment(
        group,
        compartment,
        endowments,
        ScriptProfile::Exponentiation,
    )
}

/// Provision a compartment with Number bitwise operators.
pub fn create_bitwise_compartment(
    group: &mut impl StoreGroup,
    compartment: u64,
    endowments: &[Endowment],
) -> Result<(), StoreError> {
    provision_compartment(group, compartment, endowments, ScriptProfile::Bitwise)
}

/// Provision a compartment with boxed Number and Boolean.
pub fn create_boxed_scalars_compartment(
    group: &mut impl StoreGroup,
    compartment: u64,
    endowments: &[Endowment],
) -> Result<(), StoreError> {
    provision_compartment(group, compartment, endowments, ScriptProfile::BoxedScalars)
}
/// Provision a compartment with durable Set.
pub fn create_durable_set_compartment(
    group: &mut impl StoreGroup,
    compartment: u64,
    endowments: &[Endowment],
) -> Result<(), StoreError> {
    provision_compartment(group, compartment, endowments, ScriptProfile::DurableSet)
}
/// Provision a compartment with Set composition.
pub fn create_set_composition_compartment(
    group: &mut impl StoreGroup,
    compartment: u64,
    endowments: &[Endowment],
) -> Result<(), StoreError> {
    provision_compartment(
        group,
        compartment,
        endowments,
        ScriptProfile::SetComposition,
    )
}
/// Provision a compartment with native Errors.
pub fn create_native_errors_compartment(
    group: &mut impl StoreGroup,
    compartment: u64,
    endowments: &[Endowment],
) -> Result<(), StoreError> {
    provision_compartment(group, compartment, endowments, ScriptProfile::NativeErrors)
}
/// Provision a compartment with AggregateError.
pub fn create_aggregate_error_compartment(
    group: &mut impl StoreGroup,
    compartment: u64,
    endowments: &[Endowment],
) -> Result<(), StoreError> {
    provision_compartment(
        group,
        compartment,
        endowments,
        ScriptProfile::AggregateError,
    )
}
/// Provision a compartment with Generators.
pub fn create_generators_compartment(
    group: &mut impl StoreGroup,
    compartment: u64,
    endowments: &[Endowment],
) -> Result<(), StoreError> {
    provision_compartment(group, compartment, endowments, ScriptProfile::Generators)
}
/// Provision a compartment with Promise combinators.
pub fn create_promise_combinators_compartment(
    group: &mut impl StoreGroup,
    compartment: u64,
    endowments: &[Endowment],
) -> Result<(), StoreError> {
    provision_compartment(
        group,
        compartment,
        endowments,
        ScriptProfile::PromiseCombinators,
    )
}
/// Provision a compartment with template literals.
pub fn create_template_literals_compartment(
    group: &mut impl StoreGroup,
    compartment: u64,
    endowments: &[Endowment],
) -> Result<(), StoreError> {
    provision_compartment(
        group,
        compartment,
        endowments,
        ScriptProfile::TemplateLiterals,
    )
}
/// Provision a compartment with Uint8Array iteration.
pub fn create_uint8array_iteration_compartment(
    group: &mut impl StoreGroup,
    compartment: u64,
    endowments: &[Endowment],
) -> Result<(), StoreError> {
    provision_compartment(
        group,
        compartment,
        endowments,
        ScriptProfile::Uint8ArrayIteration,
    )
}
/// Provision a compartment with public base classes.
pub fn create_base_classes_compartment(
    group: &mut impl StoreGroup,
    compartment: u64,
    endowments: &[Endowment],
) -> Result<(), StoreError> {
    provision_compartment(group, compartment, endowments, ScriptProfile::BaseClasses)
}
/// Provision a compartment with lexical new.target.
pub fn create_new_target_compartment(
    group: &mut impl StoreGroup,
    compartment: u64,
    endowments: &[Endowment],
) -> Result<(), StoreError> {
    provision_compartment(group, compartment, endowments, ScriptProfile::NewTarget)
}
/// Provision a compartment with public derived classes.
pub fn create_derived_classes_compartment(
    group: &mut impl StoreGroup,
    compartment: u64,
    endowments: &[Endowment],
) -> Result<(), StoreError> {
    provision_compartment(
        group,
        compartment,
        endowments,
        ScriptProfile::DerivedClasses,
    )
}
/// Provision a compartment with reflective calls and construction.
pub fn create_reflect_call_compartment(
    group: &mut impl StoreGroup,
    compartment: u64,
    endowments: &[Endowment],
) -> Result<(), StoreError> {
    provision_compartment(group, compartment, endowments, ScriptProfile::ReflectCall)
}
/// Provision a compartment with strict arguments objects.
pub fn create_arguments_object_compartment(
    group: &mut impl StoreGroup,
    compartment: u64,
    endowments: &[Endowment],
) -> Result<(), StoreError> {
    provision_compartment(
        group,
        compartment,
        endowments,
        ScriptProfile::ArgumentsObject,
    )
}
/// Provision a compartment with public class elements.
pub fn create_public_class_elements_compartment(
    group: &mut impl StoreGroup,
    compartment: u64,
    endowments: &[Endowment],
) -> Result<(), StoreError> {
    provision_compartment(
        group,
        compartment,
        endowments,
        ScriptProfile::PublicClassElements,
    )
}
/// Provision a compartment with private class elements.
pub fn create_private_class_elements_compartment(
    group: &mut impl StoreGroup,
    compartment: u64,
    endowments: &[Endowment],
) -> Result<(), StoreError> {
    provision_compartment(
        group,
        compartment,
        endowments,
        ScriptProfile::PrivateClassElements,
    )
}
/// Provision a compartment with optional chains and logical assignment.
pub fn create_optional_chains_and_logical_assignment_compartment(
    group: &mut impl StoreGroup,
    compartment: u64,
    endowments: &[Endowment],
) -> Result<(), StoreError> {
    provision_compartment(
        group,
        compartment,
        endowments,
        ScriptProfile::OptionalChainsAndLogicalAssignment,
    )
}
/// Provision a compartment with asynchronous iteration.
pub fn create_async_iteration_compartment(
    group: &mut impl StoreGroup,
    compartment: u64,
    endowments: &[Endowment],
) -> Result<(), StoreError> {
    provision_compartment(
        group,
        compartment,
        endowments,
        ScriptProfile::AsyncIteration,
    )
}

/// Provision a compartment with async generators.
pub fn create_async_generators_compartment(
    group: &mut impl StoreGroup,
    compartment: u64,
    endowments: &[Endowment],
) -> Result<(), StoreError> {
    provision_compartment(
        group,
        compartment,
        endowments,
        ScriptProfile::AsyncGenerators,
    )
}
/// Provision a compartment with assignment patterns.
pub fn create_assignment_patterns_compartment(
    group: &mut impl StoreGroup,
    compartment: u64,
    endowments: &[Endowment],
) -> Result<(), StoreError> {
    provision_compartment(
        group,
        compartment,
        endowments,
        ScriptProfile::AssignmentPatterns,
    )
}

/// Provision a compartment with the profile 43 realm.
pub fn create_regexp_compartment(
    group: &mut impl StoreGroup,
    compartment: u64,
    endowments: &[Endowment],
) -> Result<(), StoreError> {
    provision_compartment(group, compartment, endowments, ScriptProfile::RegExp43)
}

/// Provision a compartment with profile 44 lookahead and numeric references.
pub fn create_regexp_lookahead_compartment(
    group: &mut impl StoreGroup,
    compartment: u64,
    endowments: &[Endowment],
) -> Result<(), StoreError> {
    provision_compartment(
        group,
        compartment,
        endowments,
        ScriptProfile::RegExpLookahead44,
    )
}

/// Provision a compartment with the profile 45 String methods.
pub fn create_string_code_units_compartment(
    group: &mut impl StoreGroup,
    compartment: u64,
    endowments: &[Endowment],
) -> Result<(), StoreError> {
    provision_compartment(
        group,
        compartment,
        endowments,
        ScriptProfile::StringCodeUnits45,
    )
}

/// Provision a native compartment with the profile 46 BigInt primitive.
pub fn create_bigint_primitive_compartment(
    group: &mut impl StoreGroup,
    compartment: u64,
    endowments: &[Endowment],
) -> Result<(), StoreError> {
    provision_compartment(
        group,
        compartment,
        endowments,
        ScriptProfile::BigIntPrimitive46,
    )
}
/// Provision a native compartment with the profile 47 BigInt arithmetic.
pub fn create_bigint_arithmetic_compartment(
    group: &mut impl StoreGroup,
    compartment: u64,
    endowments: &[Endowment],
) -> Result<(), StoreError> {
    provision_compartment(
        group,
        compartment,
        endowments,
        ScriptProfile::BigIntArithmetic47,
    )
}

/// Provision a native compartment with the profile 48 String.prototype.charCodeAt.
pub fn create_string_char_code_at_compartment(
    group: &mut impl StoreGroup,
    compartment: u64,
    endowments: &[Endowment],
) -> Result<(), StoreError> {
    provision_compartment(
        group,
        compartment,
        endowments,
        ScriptProfile::StringCharCodeAt48,
    )
}

/// Provision a native compartment with the profile 49 Array callback methods.
pub fn create_array_callback_methods_compartment(
    group: &mut impl StoreGroup,
    compartment: u64,
    endowments: &[Endowment],
) -> Result<(), StoreError> {
    provision_compartment(
        group,
        compartment,
        endowments,
        ScriptProfile::ArrayCallbackMethods49,
    )
}

/// Provision a native compartment with profile 50 fixed byte views.
pub fn create_large_byte_views_compartment(
    group: &mut impl StoreGroup,
    compartment: u64,
    endowments: &[Endowment],
) -> Result<(), StoreError> {
    provision_compartment(
        group,
        compartment,
        endowments,
        ScriptProfile::LargeByteViews50,
    )
}

/// Provision a native compartment with profile 51 typed array set.
pub fn create_typed_array_set_compartment(
    group: &mut impl StoreGroup,
    compartment: u64,
    endowments: &[Endowment],
) -> Result<(), StoreError> {
    provision_compartment(
        group,
        compartment,
        endowments,
        ScriptProfile::TypedArraySet51,
    )
}

/// Provision a compartment with profile 52 named async function expressions.
pub fn create_named_async_functions_compartment(
    group: &mut impl StoreGroup,
    compartment: u64,
    endowments: &[Endowment],
) -> Result<(), StoreError> {
    provision_compartment(
        group,
        compartment,
        endowments,
        ScriptProfile::NamedAsyncFunctions52,
    )
}

/// Provision a compartment with profile 53 Array reduction methods.
pub fn create_array_reduction_compartment(
    group: &mut impl StoreGroup,
    compartment: u64,
    endowments: &[Endowment],
) -> Result<(), StoreError> {
    provision_compartment(
        group,
        compartment,
        endowments,
        ScriptProfile::ArrayReduction53,
    )
}

/// Provision a compartment with profile 54 Unicode RegExp property escapes.
pub fn create_regexp_properties_compartment(
    group: &mut impl StoreGroup,
    compartment: u64,
    endowments: &[Endowment],
) -> Result<(), StoreError> {
    provision_compartment(
        group,
        compartment,
        endowments,
        ScriptProfile::RegExpProperties54,
    )
}

/// Provision a compartment with profile 55 String.fromCodePoint.
pub fn create_string_from_code_point_compartment(
    group: &mut impl StoreGroup,
    compartment: u64,
    endowments: &[Endowment],
) -> Result<(), StoreError> {
    provision_compartment(
        group,
        compartment,
        endowments,
        ScriptProfile::StringFromCodePoint55,
    )
}

/// Provision a compartment with profile 56 Array.prototype.toString and TypedArray.prototype.join.
pub fn create_array_prototype_to_string_compartment(
    group: &mut impl StoreGroup,
    compartment: u64,
    endowments: &[Endowment],
) -> Result<(), StoreError> {
    provision_compartment(
        group,
        compartment,
        endowments,
        ScriptProfile::ArrayPrototypeToString56,
    )
}

/// Provision a compartment with BigInt wrappers and the BigInt constructor.
pub fn create_bigint_objects_compartment(
    group: &mut impl StoreGroup,
    compartment: u64,
    endowments: &[Endowment],
) -> Result<(), StoreError> {
    provision_compartment(
        group,
        compartment,
        endowments,
        ScriptProfile::BigIntObjects57,
    )
}

/// Provision a compartment with exact BigInt equality and relational comparisons.
pub fn create_bigint_comparisons_compartment(
    group: &mut impl StoreGroup,
    compartment: u64,
    endowments: &[Endowment],
) -> Result<(), StoreError> {
    provision_compartment(
        group,
        compartment,
        endowments,
        ScriptProfile::BigIntComparisons58,
    )
}
/// Provision a compartment with metered BigInt bitwise operations, shifts and powers.
pub fn create_bigint_operators_compartment(
    group: &mut impl StoreGroup,
    compartment: u64,
    endowments: &[Endowment],
) -> Result<(), StoreError> {
    provision_compartment(
        group,
        compartment,
        endowments,
        ScriptProfile::BigIntOperators59,
    )
}
/// Provision a compartment with native bulk property descriptor operations.
pub fn create_object_descriptors_compartment(
    group: &mut impl StoreGroup,
    compartment: u64,
    endowments: &[Endowment],
) -> Result<(), StoreError> {
    provision_compartment(
        group,
        compartment,
        endowments,
        ScriptProfile::ObjectDescriptors60,
    )
}
/// Provision a compartment with native JSON parsing and serialization.
pub fn create_json_compartment(
    group: &mut impl StoreGroup,
    compartment: u64,
    endowments: &[Endowment],
) -> Result<(), StoreError> {
    provision_compartment(group, compartment, endowments, ScriptProfile::Json61)
}
/// Provision a compartment with native Proxy and Reflect.
pub fn create_proxy_compartment(
    group: &mut impl StoreGroup,
    compartment: u64,
    endowments: &[Endowment],
) -> Result<(), StoreError> {
    provision_compartment(group, compartment, endowments, ScriptProfile::Proxy62)
}

/// Provision a native base compartment with Object.entries and Object.values.
#[cfg(not(target_arch = "wasm32"))]
pub fn create_object_enumeration_compartment(
    group: &mut impl StoreGroup,
    compartment: u64,
    endowments: &[Endowment],
) -> Result<(), StoreError> {
    provision_compartment(
        group,
        compartment,
        endowments,
        ScriptProfile::ObjectEnumeration63,
    )
}

/// Provision a native base compartment with scoped RegExp modifiers.
#[cfg(not(target_arch = "wasm32"))]
pub fn create_regexp_modifiers_compartment(
    group: &mut impl StoreGroup,
    compartment: u64,
    endowments: &[Endowment],
) -> Result<(), StoreError> {
    provision_compartment(
        group,
        compartment,
        endowments,
        ScriptProfile::RegExpModifiers64,
    )
}

/// Provision a native base compartment with Array search methods.
#[cfg(not(target_arch = "wasm32"))]
pub fn create_array_search_compartment(
    group: &mut impl StoreGroup,
    compartment: u64,
    endowments: &[Endowment],
) -> Result<(), StoreError> {
    provision_compartment(group, compartment, endowments, ScriptProfile::ArraySearch65)
}

/// Provision a native base compartment with numeric globals.
#[cfg(not(target_arch = "wasm32"))]
pub fn create_numeric_globals_compartment(
    group: &mut impl StoreGroup,
    compartment: u64,
    endowments: &[Endowment],
) -> Result<(), StoreError> {
    provision_compartment(
        group,
        compartment,
        endowments,
        ScriptProfile::NumericGlobals66,
    )
}

/// Provision a native base compartment with weak collections.
#[cfg(not(target_arch = "wasm32"))]
pub fn create_weak_collections_compartment(
    group: &mut impl StoreGroup,
    compartment: u64,
    endowments: &[Endowment],
) -> Result<(), StoreError> {
    provision_compartment(
        group,
        compartment,
        endowments,
        ScriptProfile::WeakCollections67,
    )
}

/// Provision native synchronous FinalizationRegistry operations on a development store.
#[cfg(not(target_arch = "wasm32"))]
pub fn create_finalization_cells_compartment(
    group: &mut impl StoreGroup,
    compartment: u64,
    endowments: &[Endowment],
) -> Result<(), StoreError> {
    provision_compartment(
        group,
        compartment,
        endowments,
        ScriptProfile::FinalizationRegistry68,
    )
}

/// Provision a native compartment with logical GC and separately submitted finalizers.
#[cfg(all(feature = "native-finalization", not(target_arch = "wasm32")))]
pub fn create_finalization_registry_compartment(
    group: &mut impl StoreGroup,
    compartment: u64,
    endowments: &[Endowment],
) -> Result<(), StoreError> {
    match execution_profile(group)? {
        ScriptProfile::Core => (),
        ScriptProfile::FinalizationRegistry69 if group.native_finalization_enabled() => (),
        _ => return Err(crate::store::incompatible_format()),
    }
    provision_compartment(
        group,
        compartment,
        endowments,
        ScriptProfile::FinalizationRegistry69,
    )
}

/// Provision a compartment inside a preselected native cleanup trial writer.
#[cfg(all(test, feature = "gc-queries", not(target_arch = "wasm32")))]
pub(crate) fn provision_cleanup_trial(
    group: &mut impl StoreGroup,
    compartment: u64,
    endowments: &[Endowment],
) -> Result<(), StoreError> {
    if group.checkpoint_format() != crate::store::FINALIZATION_CLEANUP_FORMAT {
        return Err(crate::store::incompatible_format());
    }
    provision_compartment(
        group,
        compartment,
        endowments,
        ScriptProfile::FinalizationRegistry69,
    )
}

/// Provision a compartment with durable guest Symbols.
pub fn create_guest_symbols_compartment(
    group: &mut impl StoreGroup,
    compartment: u64,
    endowments: &[Endowment],
) -> Result<(), StoreError> {
    provision_compartment(group, compartment, endowments, ScriptProfile::GuestSymbols)
}

/// Provision a compartment with the v8 Array methods.
pub fn create_array_methods_compartment(
    group: &mut impl StoreGroup,
    compartment: u64,
    endowments: &[Endowment],
) -> Result<(), StoreError> {
    provision_compartment(group, compartment, endowments, ScriptProfile::ArrayMethods)
}

/// Provision a compartment with the deterministic Math namespace.
pub fn create_exact_math_compartment(
    group: &mut impl StoreGroup,
    compartment: u64,
    endowments: &[Endowment],
) -> Result<(), StoreError> {
    provision_compartment(group, compartment, endowments, ScriptProfile::ExactMath)
}

/// Provision a compartment with computed definitions and lexically homed object methods.
pub fn create_object_methods_compartment(
    group: &mut impl StoreGroup,
    compartment: u64,
    endowments: &[Endowment],
) -> Result<(), StoreError> {
    provision_compartment(group, compartment, endowments, ScriptProfile::ObjectMethods)
}

/// Provision a compartment with object spread and object-rest bindings.
pub fn create_object_rest_spread_compartment(
    group: &mut impl StoreGroup,
    compartment: u64,
    endowments: &[Endowment],
) -> Result<(), StoreError> {
    provision_compartment(
        group,
        compartment,
        endowments,
        ScriptProfile::ObjectRestSpread,
    )
}

fn provision_compartment(
    group: &mut impl StoreGroup,
    compartment: u64,
    endowments: &[Endowment],
    profile: ScriptProfile,
) -> Result<(), StoreError> {
    let promises = profile.has_promises();
    let mut bindings = BTreeMap::from([
        ("undefined", Value::Undefined),
        ("Infinity", Value::Number(f64::INFINITY)),
        ("NaN", Value::Number(f64::NAN)),
        ("Map", Value::Native(Native::Map)),
        ("Uint8Array", Value::Native(Native::Uint8Array)),
    ]);
    if promises {
        bindings.insert("Promise", Value::Native(Native::Promise));
        for kind in [
            ErrorKind::TypeError,
            ErrorKind::ReferenceError,
            ErrorKind::RangeError,
            ErrorKind::SyntaxError,
        ] {
            bindings.insert(kind.name(), Value::Native(Native::ErrorConstructor(kind)));
        }
    }
    let mut names = BTreeSet::new();
    for endowment in endowments {
        let name = endowment.name.as_str();
        let valid_name = if profile.has_bindings() {
            realm::valid_compartment_binding_name(profile, name, &key_units(name))
        } else {
            !name.is_empty()
                && name.len() <= MAX_STRING_UNITS
                && !RESERVED_ENDOWMENTS.contains(&name)
        };
        if !valid_name || bindings.contains_key(name) || !names.insert(name) {
            return Err(problem(StoreErrorKind::Conflict, "invalid endowment name"));
        }
    }
    let key = compartment_key(compartment);
    if read_point(group, key.clone(), 8)?.is_some() {
        return Err(problem(
            StoreErrorKind::Conflict,
            "compartment already exists",
        ));
    }
    let previous_profile = execution_profile(group)?;
    initialize_profile(group, profile)?;
    let mut heap = Heap::for_initialization(group);
    if promises {
        let initialize_queue = previous_profile != profile;
        // Private trial writers can select the tuple without its queue.
        #[cfg(all(test, feature = "gc-queries", not(target_arch = "wasm32")))]
        let initialize_queue = initialize_queue || profile == ScriptProfile::FinalizationRegistry69;
        if initialize_queue {
            heap.initialize_promise_queue()?;
        } else if heap.promise_queue()?.count != 0 {
            return Err(corrupt(
                "nonempty Promise queue while provisioning compartment",
            ));
        }
    }
    let global = heap.allocate(ObjectKind::Ordinary)?;
    if profile.has_bindings() {
        compartment::install_initial_globals(&mut heap, global, profile)?;
    } else {
        for (name, value) in bindings {
            heap.set_property(global, &key_units(name), &value)?;
        }
    }
    for endowment in endowments {
        let identity = heap.allocate(ObjectKind::Function)?;
        let value = Value::Native(Native::ByteOut {
            identity,
            tag: endowment.tag,
        });
        heap.set_property(global, &key_units(&endowment.name), &value)?;
        if promises {
            heap.group().stage_group(&[Change::Put(
                endowment_home_key(identity, endowment.tag),
                compartment.to_be_bytes().to_vec(),
            )])?;
        }
    }
    if !profile.has_bindings() {
        heap.set_property(global, &key_units("globalThis"), &Value::Object(global))?;
    }
    heap.group().stage_group(&[
        Change::Put(key, global.to_bytes().to_vec()),
        Change::Put(global_identity_key(global), vec![1]),
    ])
}

/// Resolve the persistent global object for trusted administrative initialization.
pub fn compartment_global(
    group: &mut impl StoreGroup,
    compartment: u64,
) -> Result<Option<ObjectId>, StoreError> {
    let global = read_point(group, compartment_key(compartment), 8)?
        .as_deref()
        .map(ObjectId::read)
        .transpose()?;
    if let Some(id) = global {
        if execution_profile(group)?.has_guest_symbols()
            && !Heap::new(group).is_bare_ordinary(id)?
        {
            return Err(corrupt("invalid compartment global object brand"));
        }
    }
    Ok(global)
}

/// Complete logical collection without invoking the guest. Publication is caller-owned.
#[cfg(all(feature = "native-finalization", not(target_arch = "wasm32")))]
pub fn run_collection(
    group: &mut impl StoreGroup,
    input: CollectionInput,
    budget: u64,
) -> Result<DeliveryProgress, StoreError> {
    run_native_input(group, FinalizationInput::Collect(input), budget)
}

/// Invoke eligible finalizers and drain their jobs to quiescence in one delivery.
#[cfg(all(feature = "native-finalization", not(target_arch = "wasm32")))]
pub fn run_cleanup_delivery(
    group: &mut impl StoreGroup,
    input: CleanupDeliveryInput,
    budget: u64,
) -> Result<DeliveryProgress, StoreError> {
    run_native_input(group, FinalizationInput::Cleanup(input), budget)
}

#[cfg(all(feature = "native-finalization", not(target_arch = "wasm32")))]
fn run_native_input(
    group: &mut impl StoreGroup,
    input: FinalizationInput<'_>,
    budget: u64,
) -> Result<DeliveryProgress, StoreError> {
    if group.checkpoint_format() != crate::store::FINALIZATION_CLEANUP_FORMAT
        || !group.native_finalization_enabled()
    {
        return Err(crate::store::incompatible_format());
    }
    group.run_finalization_input(input, budget)
}

/// Run one Script input. A storage or engine failure closes the unpublished group.
/// The caller owns publication. JavaScript completion stays inside the VM.
pub fn run_delivery(
    group: &mut impl StoreGroup,
    compartment: u64,
    source: &str,
    budget: u64,
) -> Result<DeliveryProgress, StoreError> {
    #[cfg(all(feature = "native-finalization", not(target_arch = "wasm32")))]
    if group.native_finalization_enabled() {
        return run_native_input(
            group,
            FinalizationInput::Script {
                compartment,
                source,
            },
            budget,
        );
    }
    evaluate_delivery(group, compartment, source, budget).map(|(progress, _)| progress)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum GuestError {
    TypeError,
    ReferenceError,
    RangeError,
    SyntaxError,
    Unsupported,
}

#[cfg(feature = "conformance-cli")]
#[derive(Debug)]
pub enum Evaluation {
    Completed(Value),
    Abrupt(GuestError),
    Thrown(Value),
}

/// The conformance runner can observe Script completion inside its own test store.
#[cfg(feature = "conformance-cli")]
pub fn evaluate(
    group: &mut impl StoreGroup,
    compartment: u64,
    source: &str,
    budget: u64,
) -> Result<(DeliveryProgress, Option<Evaluation>), StoreError> {
    #[cfg(all(feature = "native-finalization", not(target_arch = "wasm32")))]
    if group.native_finalization_enabled() {
        let mut completion = None;
        let progress = run_native_input(
            group,
            FinalizationInput::Evaluate {
                compartment,
                source,
                completion: &mut completion,
            },
            budget,
        )?;
        return Ok((progress, completion));
    }
    let (progress, completion) = evaluate_delivery(group, compartment, source, budget)?;
    Ok((progress, completion.map(evaluation)))
}

#[cfg(feature = "conformance-cli")]
fn evaluation(value: Result<Value, GuestAbrupt>) -> Evaluation {
    match value {
        Ok(value) => Evaluation::Completed(value),
        Err(GuestAbrupt::Error(error)) => Evaluation::Abrupt(error),
        Err(GuestAbrupt::Throw(value)) => Evaluation::Thrown(value),
    }
}

#[cfg_attr(not(feature = "conformance-cli"), allow(dead_code))]
enum GuestAbrupt {
    Error(GuestError),
    Throw(Value),
}

fn evaluate_delivery(
    group: &mut impl StoreGroup,
    compartment: u64,
    source: &str,
    budget: u64,
) -> Result<(DeliveryProgress, Option<Result<Value, GuestAbrupt>>), StoreError> {
    // A caller may present an unenrolled consumer handle. Reject that at the
    // API boundary, before the engine takes responsibility for the group.
    let profile = execution_profile(group)?;
    #[cfg(all(feature = "native-finalization", not(target_arch = "wasm32")))]
    if profile == ScriptProfile::FinalizationRegistry69
        && (!cfg!(test) || group.native_finalization_enabled())
    {
        return Err(crate::store::incompatible_format());
    }
    let result = execute_granted_delivery(group, compartment, source, budget, profile, Heap::new);
    if result.is_err() {
        group.fail_group();
    }
    result
}

fn execute_granted_delivery<'a, G: StoreGroup + 'a>(
    group: &'a mut G,
    compartment: u64,
    source: &str,
    budget: u64,
    profile: ScriptProfile,
    make_heap: impl FnOnce(&'a mut G) -> Heap<'a, G>,
) -> Result<(DeliveryProgress, Option<Result<Value, GuestAbrupt>>), StoreError> {
    let Some(global) = compartment_global(group, compartment)? else {
        return Ok((DeliveryProgress::Rejected, None));
    };
    if source.len() > crate::compiler::MAX_SOURCE_BYTES {
        return Ok((DeliveryProgress::Rejected, None));
    }
    let mut fuel = FuelAccounting {
        schedule: profile.schedule(),
        initial: budget,
        consumed: 0,
        remaining: budget,
    };
    let mut depleted = false;
    let code = if profile.supports_bigint_primitive() {
        read_granted_code(group, compartment, source, profile).and_then(|code| {
            code.verify_with_bigint_debit(profile, |bytes| {
                if Vm::<G>::debit(&mut fuel, bytes).is_err() {
                    depleted = true;
                    return Err(WireError::Bounds);
                }
                Ok(())
            })
        })
    } else {
        resolve_for_profile(group, compartment, source, profile)
    };
    if depleted {
        return Ok((DeliveryProgress::FuelExhausted { fuel }, None));
    }
    let program = match code {
        Ok(program) => Rc::new(program),
        Err(ProgramError::Ungranted) => return Ok((DeliveryProgress::Rejected, None)),
        Err(ProgramError::Store(error)) => return Err(error),
        Err(_) => return Err(corrupt("invalid admitted Script")),
    };
    let identity = program
        .identity()
        .ok_or_else(|| corrupt("missing admitted Script identity"))?;
    let promises = profile.has_promises();
    group.begin_delivery()?;
    let mut vm = Vm {
        heap: make_heap(group),
        frame: Frame::new(
            compartment,
            global,
            Value::Object(global),
            program.identity(),
            Vec::new(),
        ),
        call_depth: 0,
        private_live_owners: Default::default(),
        active_array_iterators: Vec::new(),
        executing_generators: Vec::new(),
        aggregate_error_list: Default::default(),
        reflect_list: Default::default(),
        descriptor_keys: Default::default(),
        json_usage: Default::default(),
        code_cache: BTreeMap::from([(identity, Rc::clone(&program))]),
        meter_artifact_loads: false,
        fuel,
        profile,
        script_association: promises::ActiveScript::Unbound {
            code: identity,
            compartment,
        },
        output_records: 0,
        output_bytes: 0,
    };
    let result = if promises {
        vm.execute_promise_delivery(&program)
    } else {
        vm.execute(&program, 0)
    };
    let fuel = vm.fuel;
    complete_delivery(vm.heap.group(), fuel, result.map(Some), promises)
}

fn complete_delivery(
    group: &mut impl StoreGroup,
    fuel: FuelAccounting,
    result: VmResult<Option<Value>>,
    reject_unsupported: bool,
) -> Result<(DeliveryProgress, Option<Result<Value, GuestAbrupt>>), StoreError> {
    match result {
        Ok(value) => {
            group.finish_delivery()?;
            Ok((DeliveryProgress::Quiescent { fuel }, value.map(Ok)))
        }
        Err(Stop::Abrupt(GuestError::Unsupported)) if reject_unsupported => {
            group.discard_delivery()?;
            Ok((
                DeliveryProgress::Rejected,
                Some(Err(GuestAbrupt::Error(GuestError::Unsupported))),
            ))
        }
        Err(Stop::Abrupt(error)) => {
            group.finish_delivery()?;
            Ok((
                DeliveryProgress::Quiescent { fuel },
                Some(Err(GuestAbrupt::Error(error))),
            ))
        }
        Err(Stop::Throw(value)) => {
            group.finish_delivery()?;
            Ok((
                DeliveryProgress::Quiescent { fuel },
                Some(Err(GuestAbrupt::Throw(value))),
            ))
        }
        Err(Stop::Rejected) => {
            group.discard_delivery()?;
            Ok((DeliveryProgress::Rejected, None))
        }
        Err(Stop::Fuel) => {
            group.discard_delivery()?;
            Ok((DeliveryProgress::FuelExhausted { fuel }, None))
        }
        Err(Stop::Resource(resource)) => {
            group.discard_delivery()?;
            Ok((DeliveryProgress::ResourceExhausted { resource, fuel }, None))
        }
        Err(Stop::Store(error)) => Err(error),
        Err(Stop::Suspended) => Err(corrupt("suspension escaped an async activation")),
    }
}

#[derive(Debug)]
enum Stop {
    Abrupt(GuestError),
    Throw(Value),
    Rejected,
    Fuel,
    Resource(&'static str),
    Store(StoreError),
    Suspended,
}

impl Stop {
    const TYPE_ERROR: Self = Self::Abrupt(GuestError::TypeError);
    const REFERENCE_ERROR: Self = Self::Abrupt(GuestError::ReferenceError);
    const RANGE_ERROR: Self = Self::Abrupt(GuestError::RangeError);
    const SYNTAX_ERROR: Self = Self::Abrupt(GuestError::SyntaxError);
    const UNSUPPORTED: Self = Self::Abrupt(GuestError::Unsupported);
}

impl From<StoreError> for Stop {
    fn from(error: StoreError) -> Self {
        Self::Store(error)
    }
}

impl From<crate::heap::SetHeapError> for Stop {
    fn from(error: crate::heap::SetHeapError) -> Self {
        match error {
            crate::heap::SetHeapError::Store(error) => Self::Store(error),
            crate::heap::SetHeapError::ScratchLimit => Self::Resource("set-composition-scratch"),
            crate::heap::SetHeapError::Fuel => Self::Fuel,
        }
    }
}

enum Instruction {
    Next,
    Suspend(Value),
    Return(Value),
    EndPhase(u32),
    Transfer(PendingKind),
}

type VmResult<T> = Result<T, Stop>;

pub(crate) struct Cell {
    mutable: bool,
    pub(crate) value: Option<Value>,
}

struct Frame {
    compartment: u64,
    global: ObjectId,
    receiver: Value,
    new_target: Value,
    derived: Option<derived::DerivedContext>,
    method_home: Option<ObjectId>,
    element_origin: Option<ObjectId>,
    field_key: Option<realm::PropertyKey>,
    code: Option<[u8; 32]>,
    operands: Vec<Value>,
    scopes: Vec<Option<ObjectId>>,
    completion: Option<Value>,
    saved_completions: Vec<Option<Value>>,
    async_activation: Option<async_functions::Activation>,
    generator_activation: Option<generators::Activation>,
    protected: protected::ProtectedFrame,
    loops: Vec<for_of::LiveLoop>,
    spreads: Vec<spread::ActiveSpread>,
    object_literals: Vec<crate::compiler::ActiveObjectLiteral>,
    classes: Vec<classes::ClassSlot>,
    patterns: Vec<patterns::LivePattern>,
    references: Vec<patterns::LiveReference>,
    formal_arguments: Option<patterns::FormalArguments>,
}

impl Frame {
    fn new(
        compartment: u64,
        global: ObjectId,
        receiver: Value,
        code: Option<[u8; 32]>,
        scopes: Vec<ObjectId>,
    ) -> Self {
        let protected = protected::ProtectedFrame::with_scope_prefix(scopes.len());
        Self {
            compartment,
            global,
            receiver,
            new_target: Value::Undefined,
            derived: None,
            method_home: None,
            element_origin: None,
            field_key: None,
            code,
            operands: Vec::new(),
            scopes: scopes.into_iter().map(Some).collect(),
            completion: None,
            saved_completions: Vec::new(),
            async_activation: None,
            generator_activation: None,
            protected,
            loops: Vec::new(),
            spreads: Vec::new(),
            object_literals: Vec::new(),
            classes: Vec::new(),
            patterns: Vec::new(),
            references: Vec::new(),
            formal_arguments: None,
        }
    }
}

struct Vm<'a, G: StoreGroup> {
    heap: Heap<'a, G>,
    frame: Frame,
    call_depth: u32,
    private_live_owners: BTreeMap<ObjectId, private_classes::LivePrivateOwner>,
    active_array_iterators: Vec<ObjectId>,
    executing_generators: Vec<ObjectId>,
    aggregate_error_list: realm::native_errors::ListUsage,
    reflect_list: reflect_call::ListUsage,
    descriptor_keys: descriptor_keys::KeyUsage,
    json_usage: json_usage::JsonUsage,
    code_cache: BTreeMap<[u8; 32], Rc<ScriptProgram>>,
    meter_artifact_loads: bool,
    fuel: FuelAccounting,
    profile: ScriptProfile,
    script_association: promises::ActiveScript,
    output_records: u32,
    output_bytes: u32,
}

pub(crate) fn global_identity_key(global: ObjectId) -> PointKey {
    PointKey {
        space: Space::Root,
        key: [b"script-global-identity/".as_slice(), &global.to_bytes()].concat(),
    }
}

pub(crate) fn lexical_key(compartment: u64, name: &str) -> PointKey {
    PointKey {
        space: Space::Execution,
        key: [
            b"script-lexical/".as_slice(),
            &compartment.to_be_bytes(),
            name.as_bytes(),
        ]
        .concat(),
    }
}

pub(crate) fn scoped_key(scope: ObjectId, name: &str) -> PointKey {
    PointKey {
        space: Space::Execution,
        key: [
            b"script-scope/".as_slice(),
            &scope.to_bytes(),
            name.as_bytes(),
        ]
        .concat(),
    }
}

fn corrupt(message: &str) -> StoreError {
    problem(StoreErrorKind::Corrupt, message)
}

fn invalid_code(message: &str) -> Stop {
    Stop::Store(corrupt(message))
}

fn read_point(
    group: &mut impl StoreGroup,
    key: PointKey,
    max_bytes: usize,
) -> Result<Option<Vec<u8>>, StoreError> {
    group.read_bounded(&key, max_bytes)
}

fn key_units(name: &str) -> Vec<u16> {
    name.encode_utf16().collect()
}

fn immutable_global(key: &[u16]) -> bool {
    IMMUTABLE_GLOBALS
        .iter()
        .any(|name| name.encode_utf16().eq(key.iter().copied()))
}

impl Cell {
    pub(crate) fn decode(data: &[u8], profile: ScriptProfile) -> Result<Self, StoreError> {
        let (flags, rest) = data
            .split_first()
            .ok_or_else(|| corrupt("empty lexical cell"))?;
        let value = match flags {
            0 | 1 if rest.is_empty() => None,
            2 | 3 => Some(decode_value_for_profile(rest, profile)?),
            _ => return Err(corrupt("invalid lexical cell encoding")),
        };
        Ok(Self {
            mutable: flags & 1 != 0,
            value,
        })
    }

    fn encode(&self) -> Vec<u8> {
        let mut flags = u8::from(self.mutable);
        if let Some(value) = &self.value {
            flags |= 2;
            let mut bytes = vec![flags];
            bytes.extend(encode_value(value));
            bytes
        } else {
            vec![flags]
        }
    }

    fn assign(&mut self, value: Value, initialize: bool) -> VmResult<()> {
        if initialize {
            if self.value.is_some() {
                return Err(invalid_code("initializing an initialized binding"));
            }
        } else if self.value.is_none() {
            return Err(Stop::REFERENCE_ERROR);
        } else if !self.mutable {
            return Err(Stop::TYPE_ERROR);
        }
        self.value = Some(value);
        Ok(())
    }
}

impl<G: StoreGroup> Vm<'_, G> {
    fn with_call_depth<T>(&mut self, call: impl FnOnce(&mut Self) -> VmResult<T>) -> VmResult<T> {
        if self.call_depth == MAX_CALL_DEPTH {
            return Err(Stop::Resource("call-depth"));
        }
        self.call_depth += 1;
        let result = call(self);
        self.call_depth -= 1;
        result
    }

    fn charge(&mut self, work: u64) -> VmResult<()> {
        Self::debit(&mut self.fuel, work)
    }

    fn debit(fuel: &mut FuelAccounting, work: u64) -> VmResult<()> {
        if !pigiron_fuel_balance::debit(&mut fuel.remaining, work) {
            return Err(Stop::Fuel);
        }
        fuel.consumed = fuel.initial - fuel.remaining;
        Ok(())
    }

    fn charge_units(&mut self, count: usize) -> VmResult<()> {
        self.charge((count as u64).div_ceil(64))
    }

    fn push(&mut self, value: Value) -> VmResult<()> {
        self.meter_retained_value(&value)?;
        self.push_prepaid(value)
    }

    fn push_prepaid(&mut self, value: Value) -> VmResult<()> {
        if self.frame.operands.len() == STACK_LIMIT {
            return Err(Stop::Resource("operands"));
        }
        self.frame.operands.push(value);
        Ok(())
    }

    fn pop(&mut self) -> VmResult<Value> {
        self.frame
            .operands
            .pop()
            .ok_or_else(|| invalid_code("operand underflow"))
    }

    fn take(&mut self, count: usize) -> VmResult<Vec<Value>> {
        let start = self
            .frame
            .operands
            .len()
            .checked_sub(count)
            .ok_or_else(|| invalid_code("operand underflow"))?;
        Ok(self.frame.operands.split_off(start))
    }

    fn read_cell(&mut self, key: PointKey) -> VmResult<Option<Cell>> {
        let record = self.read_bigint_value_point(&key, MAX_CELL_BYTES, 1)?;
        record
            .map(|data| Cell::decode(&data, self.profile).map_err(Stop::from))
            .transpose()
    }

    fn enter_scope(&mut self, bindings: &[Binding], global: bool) -> VmResult<()> {
        self.charge(bindings.len() as u64)?;
        let scope = if global {
            None
        } else {
            let scope = if bindings.is_empty() {
                None
            } else {
                if self.profile.has_bindings() {
                    self.charge(1)?;
                }
                Some(self.heap.allocate(ObjectKind::Ordinary)?)
            };
            self.frame.scopes.push(scope);
            scope
        };
        let mut changes = Vec::with_capacity(bindings.len());
        for binding in bindings {
            if self.profile.has_bindings() {
                self.charge(1)?;
            }
            let key = if let Some(scope) = scope {
                scoped_key(scope, &binding.name)
            } else {
                let key = lexical_key(self.frame.compartment, &binding.name);
                if IMMUTABLE_GLOBALS.contains(&binding.name.as_str())
                    || self.read_cell(key.clone())?.is_some()
                    || read_point(
                        self.heap.group(),
                        closures::global_function_key(self.frame.compartment, &binding.name),
                        1,
                    )?
                    .is_some()
                {
                    return Err(Stop::SYNTAX_ERROR);
                }
                key
            };
            let cell = Cell {
                mutable: binding.mutable,
                value: None,
            };
            changes.push(Change::Put(key, cell.encode()));
        }
        if !changes.is_empty() {
            self.heap.group().stage(&changes, &[])?;
        }
        Ok(())
    }

    fn find_binding(&mut self, name: &str) -> VmResult<Option<(PointKey, Cell)>> {
        Ok(self
            .find_binding_base(name)?
            .map(|(_, key, cell)| (key, cell)))
    }

    fn find_binding_base(
        &mut self,
        name: &str,
    ) -> VmResult<Option<(patterns::BindingBase, PointKey, Cell)>> {
        for index in (0..self.frame.scopes.len()).rev() {
            let Some(scope) = self.frame.scopes[index] else {
                continue;
            };
            self.charge(1)?;
            let key = scoped_key(scope, name);
            if let Some(cell) = self.read_cell(key.clone())? {
                return Ok(Some((patterns::BindingBase::Scope(scope), key, cell)));
            }
        }
        let key = lexical_key(self.frame.compartment, name);
        Ok(self
            .read_cell(key.clone())?
            .map(|cell| (patterns::BindingBase::ScriptLexical, key, cell)))
    }

    fn load(&mut self, name: &str) -> VmResult<Option<Value>> {
        if let Some((_, cell)) = self.find_binding(name)? {
            return cell.value.map(Some).ok_or(Stop::REFERENCE_ERROR);
        }
        let key = key_units(name);
        if self.profile.has_bindings() {
            let receiver = Value::Object(self.frame.global);
            return if self.has_binding_property(&receiver, &key)? {
                self.get_property(&receiver, &key).map(Some)
            } else {
                Ok(None)
            };
        }
        if self.heap.has_property(self.frame.global, &key)? {
            let global = self.frame.global;
            if self.profile.has_promises() {
                return self.get_property(&Value::Object(global), &key).map(Some);
            }
            return Ok(Some(self.heap.get_property(global, &key)?));
        }
        Ok(None)
    }

    fn leave_scope(&mut self) -> VmResult<()> {
        self.frame
            .scopes
            .pop()
            .ok_or_else(|| invalid_code("scope underflow"))?;
        Ok(())
    }

    fn put_member(&mut self, receiver: &Value, key: &Value, value: &Value) -> VmResult<()> {
        if matches!(receiver, Value::Undefined | Value::Null) {
            return Err(Stop::TYPE_ERROR);
        }
        if self.profile.has_bindings() {
            let key = self.binding_property_key(key)?;
            self.set_binding_property(receiver, &key, value)
        } else {
            let key = self.property_key(key)?;
            self.set_property(receiver, &key, value)
        }
    }

    fn write_binding(&mut self, name: &str, value: Value, initialize: bool) -> VmResult<()> {
        let target = if initialize {
            let key = match self.frame.scopes.last() {
                Some(Some(scope)) => scoped_key(*scope, name),
                Some(None) => return Err(invalid_code("initialization in an empty block")),
                None => lexical_key(self.frame.compartment, name),
            };
            let cell = self
                .read_cell(key.clone())?
                .ok_or_else(|| invalid_code("missing declaration"))?;
            Some((key, cell))
        } else {
            self.find_binding(name)?
        };
        if let Some((key, mut cell)) = target {
            cell.assign(value, initialize)?;
            self.meter_cell_write(&key, &cell)?;
            self.heap
                .group()
                .stage(&[Change::Put(key, cell.encode())], &[])?;
            return Ok(());
        }
        let key = key_units(name);
        let global = self.frame.global;
        let receiver = Value::Object(global);
        let exists = if self.profile.has_bindings() {
            self.has_binding_property(&receiver, &key)?
        } else {
            self.heap.has_property(global, &key)?
        };
        if !exists {
            return Err(Stop::REFERENCE_ERROR);
        }
        self.set_property(&receiver, &key, &value)
    }

    fn execute(&mut self, program: &ScriptProgram, function: usize) -> VmResult<Value> {
        self.execute_at(program, function, 0)
    }

    fn execute_at(
        &mut self,
        program: &ScriptProgram,
        function: usize,
        mut pc: usize,
    ) -> VmResult<Value> {
        let ops = if function == 0 {
            program.ops()
        } else {
            &program.functions()[function - 1].ops
        };
        loop {
            let index = pc;
            let op = ops
                .get(index)
                .ok_or_else(|| invalid_code("invalid instruction address"))?;
            pc += 1;
            self.charge(1)?;
            let step = match self.execute_instruction(program, function, ops, op, index, &mut pc) {
                Ok(Instruction::Next) => None,
                Ok(Instruction::Suspend(value)) => return Ok(value),
                Ok(Instruction::Return(value))
                    if !self.profile.has_protected() || function == 0 =>
                {
                    Some(value)
                }
                Ok(Instruction::Return(value)) => self.route_to_pc(
                    program,
                    function,
                    index,
                    &mut pc,
                    PendingKind::Return,
                    Some(value),
                )?,
                Ok(Instruction::EndPhase(region)) => {
                    self.end_phase(program, function, index, &mut pc, region)?
                }
                Ok(Instruction::Transfer(kind)) => {
                    self.route_transfer(program, function, index, &mut pc, kind)?
                }
                Err(stop) if self.profile.has_protected() => {
                    self.route_guest_throw(program, function, index, &mut pc, stop)?
                }
                Err(stop) => return Err(stop),
            };
            if let Some(value) = step {
                return Ok(value);
            }
        }
    }

    fn execute_instruction(
        &mut self,
        program: &ScriptProgram,
        function: usize,
        ops: &[Op],
        op: &Op,
        index: usize,
        pc: &mut usize,
    ) -> VmResult<Instruction> {
        // Keep the opcode families out of line so guest reentry only retains the
        // locals of the active family, including in unoptimized builds.
        match op {
            Op::Undefined
            | Op::Null
            | Op::Bool(..)
            | Op::Number(..)
            | Op::BigInt(..)
            | Op::String(..)
            | Op::RegExpLiteral(..)
            | Op::TemplateToString
            | Op::TemplateConcat(..)
            | Op::TemplateObject(..) => {
                self.execute_literal_instruction(program, function, op, index)
            }
            Op::This
            | Op::LoadNewTarget
            | Op::Load(..)
            | Op::GetNameReference(..)
            | Op::SetNameReference(..)
            | Op::ResolveTypeof(..)
            | Op::Object
            | Op::Array(..) => self.execute_binding_instruction(ops, op, index),
            Op::Key
            | Op::Get
            | Op::GetMemberReference
            | Op::SetMemberReference
            | Op::Delete
            | Op::Set
            | Op::Define(..)
            | Op::Initialize(..)
            | Op::Store(..) => self.execute_property_instruction(op),
            Op::Unary(..) | Op::Binary(..) => self.execute_operator_instruction(op),
            Op::Call(..) | Op::Construct(..) => self.execute_call_instruction(op),
            Op::ClassBegin { .. }
            | Op::DerivedClassBegin { .. }
            | Op::DerivedClassHeritage
            | Op::SuperCallBegin { .. }
            | Op::SuperCall(..)
            | Op::SuperReceiverBegin { .. }
            | Op::ClassKey
            | Op::ClassMethod { .. }
            | Op::ClassPrivateMethod { .. }
            | Op::ClassPrivateField { .. }
            | Op::PrivateGet(..)
            | Op::PrivateSet { .. }
            | Op::PrivateIn(..)
            | Op::PrivateUpdate { .. }
            | Op::ClassField { .. }
            | Op::ClassStaticBlock(..)
            | Op::ClassFieldMakeNamed(..)
            | Op::ClassEnd => self.execute_class_instruction(program, function, ops, op, index),
            Op::ObjectLiteralBegin(..)
            | Op::ObjectLiteralDefine(..)
            | Op::ObjectLiteralSpread
            | Op::ObjectLiteralSetPrototype
            | Op::ObjectLiteralEnd
            | Op::ObjectLiteralKey
            | Op::ObjectLiteralDefineComputed
            | Op::ObjectLiteralMakeNamed(..)
            | Op::ObjectLiteralMethod(..) => {
                self.execute_object_literal_instruction(program, function, op, index)
            }
            Op::SuperReference(..)
            | Op::SuperGet(..)
            | Op::SuperFinish(..)
            | Op::SuperHeadBegin => {
                self.execute_super_property_instruction(program, function, op, index)
            }
            Op::SpreadBegin(..)
            | Op::SpreadAppend
            | Op::SpreadIterate
            | Op::SpreadHoles(..)
            | Op::SpreadEnd => self.execute_spread_instruction(program, function, op, index),
            Op::Dup
            | Op::Dup2
            | Op::Pop
            | Op::InstantiateBody(..)
            | Op::UpdateName(..)
            | Op::UpdateMember(..)
            | Op::EnterScope(..)
            | Op::LeaveScope => self.execute_scope_instruction(program, function, ops, op, index),
            Op::Jump(..)
            | Op::JumpIfNotNullish(..)
            | Op::LogicalMemberBranch { .. }
            | Op::JumpIfFalse(..)
            | Op::JumpIfTrue(..) => self.execute_jump_instruction(op, pc),
            Op::PushCompletion
            | Op::MergeCompletion
            | Op::ResetCompletion
            | Op::SetCompletion
            | Op::ReturnScript
            | Op::ReturnFunction
            | Op::Throw
            | Op::EnterTry(..)
            | Op::CatchEntry(..)
            | Op::EndPhase(..)
            | Op::Break(..)
            | Op::Continue(..)
            | Op::FinallyEntry(..)
            | Op::ReceiveTransfer(..)
            | Op::Nop => self.execute_completion_instruction(program, function, op),
            Op::ForOfAcquire(..)
            | Op::ForOfStep
            | Op::ForOfRepeat
            | Op::ForAwaitAcquire(..)
            | Op::ForAwaitStep
            | Op::ForAwaitRepeat
            | Op::ForInAcquire(..)
            | Op::ForInStep
            | Op::ForInRepeat
            | Op::ForOfHeadName(..)
            | Op::ForOfSetMember => self.execute_loop_instruction(program, function, op, index, pc),
            Op::PatternAcquire(..)
            | Op::PatternNext(..)
            | Op::PatternArrayRest
            | Op::PatternEnd
            | Op::PatternObject
            | Op::PatternKey
            | Op::PatternGet(..)
            | Op::PatternObjectRest(..)
            | Op::PatternGetWithReference(..)
            | Op::PatternObjectRestWithReference(..)
            | Op::PatternResolve(..)
            | Op::PatternBind
            | Op::FormalValue
            | Op::FormalRest
            | Op::FinishFormals => self.execute_pattern_instruction(ops, op, index),
            Op::AsyncGeneratorStart
            | Op::AsyncGeneratorYield
            | Op::AsyncGeneratorDelegate
            | Op::AsyncGeneratorReturn
            | Op::GeneratorStart
            | Op::Yield
            | Op::YieldDelegate
            | Op::Await => self.execute_suspend_instruction(program, op, index),
            Op::MakeFunction(..) | Op::DeclareGlobalFunction(..) => {
                self.execute_function_instruction(op)
            }
        }
    }

    #[inline(never)]
    fn execute_literal_instruction(
        &mut self,
        program: &ScriptProgram,
        function: usize,
        op: &Op,
        index: usize,
    ) -> VmResult<Instruction> {
        let value = match op {
            Op::Undefined => Value::Undefined,
            Op::Null => Value::Null,
            Op::Bool(value) => Value::Bool(*value),
            Op::Number(value) => Value::Number(*value),
            Op::BigInt(payload) => {
                self.charge_bigint_width(payload)?;
                Value::BigInt(crate::heap::BigInt::from_shared(payload.clone())?)
            }
            Op::String(value) => {
                self.charge_units(value.len())?;
                Value::String(value.clone())
            }
            Op::RegExpLiteral(literal) => self.regexp_literal(literal.body(), literal.flags())?,
            Op::TemplateToString => {
                let value = self.pop()?;
                let primitive = self.primitive(&value, true)?;
                Value::String(self.string(&primitive)?)
            }
            Op::TemplateConcat(segments) => self.template_concat(*segments)?,
            Op::TemplateObject(segments) => {
                self.template_object(program, function, index, segments)?
            }
            _ => return Err(invalid_code("instruction dispatched to wrong family")),
        };
        if matches!(op, Op::BigInt(_)) {
            self.push_prepaid(value)?;
        } else {
            self.push(value)?;
        }
        Ok(Instruction::Next)
    }

    #[inline(never)]
    fn execute_binding_instruction(
        &mut self,
        ops: &[Op],
        op: &Op,
        index: usize,
    ) -> VmResult<Instruction> {
        let value = match op {
            Op::This => {
                if self.frame.derived.is_some() {
                    self.load_derived_receiver()?
                } else {
                    self.frame.receiver.clone()
                }
            }
            Op::LoadNewTarget => self.frame.new_target.clone(),
            Op::Load(name) => self.load(name)?.ok_or(Stop::REFERENCE_ERROR)?,
            Op::GetNameReference(name) => {
                let (base, old) = self.read_compound_name(name)?;
                self.push(old)?;
                self.frame.references.push(patterns::LiveReference {
                    compound: true,
                    resolve: index,
                    base,
                });
                return Ok(Instruction::Next);
            }
            Op::SetNameReference(get) => {
                let value = self.pop()?;
                let reference = self
                    .frame
                    .references
                    .pop()
                    .filter(|reference| reference.compound && reference.resolve == *get as usize)
                    .ok_or_else(|| invalid_code("missing compound assignment reference"))?;
                let Some(Op::GetNameReference(name)) = ops.get(reference.resolve) else {
                    return Err(invalid_code("invalid compound assignment reference origin"));
                };
                self.write_compound_name(reference.base, name, &value)?;
                value
            }
            Op::ResolveTypeof(name) => {
                let value = self.load(name)?.unwrap_or(Value::Undefined);
                self.type_of(&value)?
            }
            Op::Object => Value::Object(self.heap.allocate(ObjectKind::Ordinary)?),
            Op::Array(length) => Value::Object(self.heap.allocate_array(*length)?),
            _ => return Err(invalid_code("instruction dispatched to wrong family")),
        };
        self.push(value)?;
        Ok(Instruction::Next)
    }

    #[inline(never)]
    fn execute_property_instruction(&mut self, op: &Op) -> VmResult<Instruction> {
        let value = match op {
            Op::Key => {
                let value = self.pop()?;
                if self.profile.has_bindings() {
                    self.binding_property_key(&value)?.into_value()
                } else {
                    Value::String(self.property_key(&value)?)
                }
            }
            Op::Get => {
                let key = self.pop()?;
                let receiver = self.pop()?;
                if matches!(receiver, Value::Undefined | Value::Null) {
                    return Err(Stop::TYPE_ERROR);
                }
                if self.profile.has_bindings() {
                    let key = self.binding_property_key(&key)?;
                    self.get_binding_property(&receiver, &key, false)?
                } else {
                    let key = self.property_key(&key)?;
                    self.get_property(&receiver, &key)?
                }
            }
            Op::GetMemberReference => {
                let raw = self.pop()?;
                let receiver = self.pop()?;
                if matches!(receiver, Value::Undefined | Value::Null) {
                    return Err(Stop::TYPE_ERROR);
                }
                let key = self.binding_property_key(&raw)?;
                let prior = self.get_binding_property(&receiver, &key, false)?;
                self.push(receiver)?;
                self.push(key.into_value())?;
                prior
            }
            Op::SetMemberReference => {
                let value = self.pop()?;
                let raw = self.pop()?;
                let receiver = self.pop()?;
                let key = realm::PropertyKey::from_value(raw)?;
                self.set_binding_property(&receiver, &key, &value)?;
                value
            }
            Op::Delete => {
                let key = self.pop()?;
                let receiver = self.pop()?;
                if matches!(receiver, Value::Undefined | Value::Null) {
                    return Err(Stop::TYPE_ERROR);
                }
                if self.profile.has_bindings() {
                    let key = self.binding_property_key(&key)?;
                    self.delete_binding_property(&receiver, &key)?;
                } else {
                    let key = self.property_key(&key)?;
                    self.delete_property(&receiver, &key)?;
                }
                Value::Bool(true)
            }
            Op::Set => {
                let value = self.pop()?;
                let key = self.pop()?;
                let receiver = self.pop()?;
                self.put_member(&receiver, &key, &value)?;
                value
            }
            Op::Define(key) => {
                let value = self.pop()?;
                let receiver = self.pop()?;
                let Value::Object(id) = receiver else {
                    return Err(invalid_code("invalid literal receiver"));
                };
                self.charge_units(key.len())?;
                self.heap.set_property(id, key, &value)?;
                receiver
            }
            Op::Initialize(name) | Op::Store(name) => {
                let value = self.pop()?;
                self.write_binding(name, value.clone(), matches!(op, Op::Initialize(_)))?;
                value
            }
            _ => return Err(invalid_code("instruction dispatched to wrong family")),
        };
        self.push(value)?;
        Ok(Instruction::Next)
    }

    #[inline(never)]
    fn execute_operator_instruction(&mut self, op: &Op) -> VmResult<Instruction> {
        let value = match op {
            Op::Unary(operator) => {
                let value = self.pop()?;
                self.unary(*operator, &value)?
            }
            Op::Binary(operator) => {
                let right = self.pop()?;
                let left = self.pop()?;
                self.binary(*operator, &left, &right)?
            }
            _ => return Err(invalid_code("instruction dispatched to wrong family")),
        };
        if matches!(op, Op::Unary(crate::compiler::Unary::Minus))
            && !self.profile.supports_bigint_arithmetic()
        {
            self.push_prepaid(value)?;
        } else {
            self.push(value)?;
        }
        Ok(Instruction::Next)
    }

    #[inline(never)]
    fn execute_call_instruction(&mut self, op: &Op) -> VmResult<Instruction> {
        let value = match op {
            Op::Call(arity) => {
                let args = self.take(*arity as usize)?;
                let callee = self.pop()?;
                let receiver = self.pop()?;
                self.call(&receiver, &callee, &args)?
            }
            Op::Construct(arity) => {
                let args = self.take(*arity as usize)?;
                let callee = self.pop()?;
                self.construct(&callee, &args)?
            }
            _ => return Err(invalid_code("instruction dispatched to wrong family")),
        };
        self.push(value)?;
        Ok(Instruction::Next)
    }

    #[inline(never)]
    fn execute_class_instruction(
        &mut self,
        program: &ScriptProgram,
        function: usize,
        ops: &[Op],
        op: &Op,
        index: usize,
    ) -> VmResult<Instruction> {
        let value = match op {
            Op::ClassBegin {
                end,
                constructor,
                binding,
                name,
            } => {
                let offset = program
                    .class_site_offset(function, index)
                    .ok_or_else(|| invalid_code("missing verified class begin"))?;
                self.class_begin(
                    program,
                    (function as u32, index, offset),
                    *end as usize,
                    *constructor,
                    binding.as_deref(),
                    name,
                )?;
                return Ok(Instruction::Next);
            }
            Op::DerivedClassBegin { end, binding, .. } => {
                let offset = program
                    .class_site_offset(function, index)
                    .ok_or_else(|| invalid_code("missing verified derived class begin"))?;
                self.class_scope(
                    (function as u32, index, offset),
                    *end as usize,
                    binding.as_deref(),
                    true,
                )?;
                return Ok(Instruction::Next);
            }
            Op::DerivedClassHeritage => {
                self.class_heritage(program, function, index, ops)?;
                return Ok(Instruction::Next);
            }
            Op::SuperCallBegin { .. } => {
                let constructor = self
                    .frame
                    .derived
                    .as_ref()
                    .ok_or_else(|| invalid_code("super call lacks a derived context"))?
                    .constructor;
                self.super_class_snapshot(constructor)?
            }
            Op::SuperCall(arity) => {
                let args = self.take(*arity as usize)?;
                let superclass = self.pop()?;
                self.super_call(superclass, &args)?
            }
            Op::SuperReceiverBegin { .. } => self.load_derived_receiver()?,
            Op::ClassKey => {
                self.class_key()?;
                return Ok(Instruction::Next);
            }
            Op::ClassMethod {
                function: entry,
                is_static,
                key,
            } => {
                let offset = program
                    .class_site_offset(function, index)
                    .ok_or_else(|| invalid_code("missing verified class member"))?;
                self.class_method(*entry, offset, *is_static, key.as_deref())?;
                return Ok(Instruction::Next);
            }
            Op::ClassPrivateMethod {
                function: entry,
                is_static,
                name,
            } => {
                let offset = program
                    .class_site_offset(function, index)
                    .ok_or_else(|| invalid_code("missing verified private class member"))?;
                self.class_private_method(*entry, offset, *is_static, name)?;
                return Ok(Instruction::Next);
            }
            Op::ClassPrivateField { .. } => {
                self.class_element_declaration()?;
                return Ok(Instruction::Next);
            }
            Op::PrivateGet(_) => {
                let receiver = self.pop()?;
                let selection = self.select_private(program, function, index, &receiver)?;
                self.private_get(program, &selection, &receiver)?
            }
            Op::PrivateSet { mode, .. } => {
                let top = self.pop()?;
                let bottom = self.pop()?;
                let (receiver, value) = if *mode == 0 {
                    (bottom, top)
                } else {
                    (top, bottom)
                };
                let selection = self.select_private(program, function, index, &receiver)?;
                if *mode == 0 {
                    self.private_set(program, &selection, &receiver, value.clone())?;
                    value
                } else {
                    self.private_set(program, &selection, &receiver, value)?;
                    return Ok(Instruction::Next);
                }
            }
            Op::PrivateIn(_) => {
                let receiver = self.pop()?;
                let selection = self.select_private(program, function, index, &receiver)?;
                self.private_in(&selection)?
            }
            Op::PrivateUpdate { mode, .. } => {
                use crate::compiler::UpdateMode;
                let mode = match mode {
                    0 => UpdateMode::PrefixIncrement,
                    1 => UpdateMode::PrefixDecrement,
                    2 => UpdateMode::PostfixIncrement,
                    3 => UpdateMode::PostfixDecrement,
                    _ => return Err(invalid_code("invalid private update mode")),
                };
                let receiver = self.pop()?;
                let selection = self.select_private(program, function, index, &receiver)?;
                self.private_update(program, &selection, &receiver, mode)?
            }
            Op::ClassField { key, .. } => {
                let offset = program
                    .class_site_offset(function, index)
                    .ok_or_else(|| invalid_code("missing verified class field"))?;
                self.class_field(offset, key.is_none())?;
                return Ok(Instruction::Next);
            }
            Op::ClassStaticBlock(_) => {
                self.class_element_declaration()?;
                return Ok(Instruction::Next);
            }
            Op::ClassFieldMakeNamed(entry) => self.class_field_make_named(*entry)?,
            Op::ClassEnd => self.class_end(program, function, index, ops)?,
            _ => return Err(invalid_code("instruction dispatched to wrong family")),
        };
        self.push(value)?;
        Ok(Instruction::Next)
    }

    #[inline(never)]
    fn execute_object_literal_instruction(
        &mut self,
        program: &ScriptProgram,
        function: usize,
        op: &Op,
        index: usize,
    ) -> VmResult<Instruction> {
        match op {
            Op::ObjectLiteralBegin(end) => {
                let offset = program
                    .object_literal_begin_offset(function, index)
                    .ok_or_else(|| invalid_code("missing verified object literal begin"))?;
                self.object_literal_begin(index, offset, *end as usize)?;
                Ok(Instruction::Next)
            }
            Op::ObjectLiteralDefine(key) => {
                self.object_literal_define(key)?;
                Ok(Instruction::Next)
            }
            Op::ObjectLiteralSpread => {
                self.object_literal_spread()?;
                Ok(Instruction::Next)
            }
            Op::ObjectLiteralSetPrototype => {
                self.object_literal_set_prototype()?;
                Ok(Instruction::Next)
            }
            Op::ObjectLiteralEnd => {
                self.object_literal_end(index)?;
                Ok(Instruction::Next)
            }
            Op::ObjectLiteralKey => {
                self.object_literal_key()?;
                Ok(Instruction::Next)
            }
            Op::ObjectLiteralDefineComputed => {
                self.object_literal_define_computed()?;
                Ok(Instruction::Next)
            }
            Op::ObjectLiteralMakeNamed(function) => {
                self.object_literal_make_named(*function)?;
                Ok(Instruction::Next)
            }
            Op::ObjectLiteralMethod(function) => {
                self.object_literal_method(*function)?;
                Ok(Instruction::Next)
            }
            _ => Err(invalid_code("instruction dispatched to wrong family")),
        }
    }

    #[inline(never)]
    fn execute_super_property_instruction(
        &mut self,
        program: &ScriptProgram,
        function: usize,
        op: &Op,
        index: usize,
    ) -> VmResult<Instruction> {
        match op {
            Op::SuperReference(mode) => {
                self.super_reference(*mode)?;
                Ok(Instruction::Next)
            }
            Op::SuperGet(mode) => {
                self.super_get(*mode, program.super_key_is_canonical(function, index))?;
                Ok(Instruction::Next)
            }
            Op::SuperFinish(mode) => {
                self.super_finish(*mode, program.super_key_is_canonical(function, index))?;
                Ok(Instruction::Next)
            }
            Op::SuperHeadBegin => Ok(Instruction::Next),
            _ => Err(invalid_code("instruction dispatched to wrong family")),
        }
    }

    #[inline(never)]
    fn execute_spread_instruction(
        &mut self,
        program: &ScriptProgram,
        function: usize,
        op: &Op,
        index: usize,
    ) -> VmResult<Instruction> {
        let value = match op {
            Op::SpreadBegin(kind, end) => {
                let offset = program
                    .spread_begin_offset(function, index)
                    .ok_or_else(|| invalid_code("missing verified spread begin"))?;
                self.spread_begin(*kind, index, offset, *end as usize)?;
                return Ok(Instruction::Next);
            }
            Op::SpreadAppend => {
                self.spread_append()?;
                return Ok(Instruction::Next);
            }
            Op::SpreadIterate => {
                self.spread_iterate()?;
                return Ok(Instruction::Next);
            }
            Op::SpreadHoles(count) => {
                self.spread_holes(*count)?;
                return Ok(Instruction::Next);
            }
            Op::SpreadEnd => self.spread_end(index)?,
            _ => return Err(invalid_code("instruction dispatched to wrong family")),
        };
        self.push(value)?;
        Ok(Instruction::Next)
    }

    #[inline(never)]
    fn execute_scope_instruction(
        &mut self,
        program: &ScriptProgram,
        function: usize,
        ops: &[Op],
        op: &Op,
        index: usize,
    ) -> VmResult<Instruction> {
        let script = function == 0;
        let value = match op {
            Op::Dup | Op::Dup2 => {
                let count = if matches!(op, Op::Dup) { 1 } else { 2 };
                let start = self
                    .frame
                    .operands
                    .len()
                    .checked_sub(count)
                    .ok_or_else(|| invalid_code("operand underflow"))?;
                for i in start..start + count {
                    let value = self.frame.operands[i].clone();
                    self.push(value)?;
                }
                return Ok(Instruction::Next);
            }
            Op::Pop => {
                self.pop()?;
                return Ok(Instruction::Next);
            }
            Op::InstantiateBody(bindings, functions, vars) => {
                if function != 0
                    && program.functions()[function - 1].class_role
                        == Some(crate::compiler::ClassRole::FieldInitializer)
                {
                    self.frame.scopes.push(None);
                    return Ok(Instruction::Next);
                }
                let separate_vars = function != 0
                    && program.functions()[function - 1]
                        .formals
                        .is_some_and(|formals| formals.contains_expression);
                self.instantiate_body(script, separate_vars, bindings, functions, vars)?;
                return Ok(Instruction::Next);
            }
            Op::UpdateName(mode, name) => self.update_name(*mode, name)?,
            Op::UpdateMember(mode) => {
                let key = self.pop()?;
                let receiver = self.pop()?;
                self.update_member(*mode, &receiver, &key)?
            }
            Op::EnterScope(bindings) => {
                if index == 0 && script {
                    for next in &ops[1..] {
                        match next {
                            Op::MakeFunction(_) => {}
                            Op::DeclareGlobalFunction(name) => {
                                self.charge(1)?;
                                self.ensure_function_name(name)?;
                            }
                            _ => break,
                        }
                    }
                }
                self.enter_scope(bindings, index == 0 && script)?;
                return Ok(Instruction::Next);
            }
            Op::LeaveScope => {
                self.leave_scope()?;
                return Ok(Instruction::Next);
            }
            _ => return Err(invalid_code("instruction dispatched to wrong family")),
        };
        self.push(value)?;
        Ok(Instruction::Next)
    }

    #[inline(never)]
    fn execute_jump_instruction(&mut self, op: &Op, pc: &mut usize) -> VmResult<Instruction> {
        match op {
            Op::Jump(target) => {
                *pc = *target as usize;
                Ok(Instruction::Next)
            }
            Op::JumpIfNotNullish(target) => {
                let value = self
                    .frame
                    .operands
                    .last()
                    .ok_or_else(|| invalid_code("operand underflow"))?;
                if !matches!(value, Value::Undefined | Value::Null) {
                    *pc = *target as usize;
                }
                Ok(Instruction::Next)
            }
            Op::LogicalMemberBranch { mode, target } => {
                let references = match mode / 3 {
                    0 => 2,
                    1 => 2 + usize::from(self.frame.derived.is_some()),
                    2 => 1,
                    _ => return Err(invalid_code("invalid logical member branch mode")),
                };
                let operands = &mut self.frame.operands;
                let floor = operands
                    .len()
                    .checked_sub(references + 1)
                    .ok_or_else(|| invalid_code("logical member operand underflow"))?;
                let old = operands.pop().expect("checked logical member operands");
                let write = match mode % 3 {
                    0 => values::truthy(&old),
                    1 => !values::truthy(&old),
                    _ => matches!(old, Value::Undefined | Value::Null),
                };
                if !write {
                    operands.truncate(floor);
                    operands.push(old);
                    *pc = *target as usize;
                }
                Ok(Instruction::Next)
            }
            Op::JumpIfFalse(target) | Op::JumpIfTrue(target) => {
                let value = self.pop()?;
                let expected = matches!(op, Op::JumpIfTrue(_));
                if values::truthy(&value) == expected {
                    *pc = *target as usize;
                }
                Ok(Instruction::Next)
            }
            _ => Err(invalid_code("instruction dispatched to wrong family")),
        }
    }

    #[inline(never)]
    fn execute_completion_instruction(
        &mut self,
        program: &ScriptProgram,
        function: usize,
        op: &Op,
    ) -> VmResult<Instruction> {
        match op {
            Op::PushCompletion => {
                self.frame
                    .saved_completions
                    .push(self.frame.completion.take());
                Ok(Instruction::Next)
            }
            Op::MergeCompletion => {
                let previous = self
                    .frame
                    .saved_completions
                    .pop()
                    .ok_or_else(|| invalid_code("completion underflow"))?;
                self.frame.completion = self.frame.completion.take().or(previous);
                Ok(Instruction::Next)
            }
            Op::ResetCompletion => {
                self.frame.completion = Some(Value::Undefined);
                Ok(Instruction::Next)
            }
            Op::SetCompletion => {
                let value = self.pop()?;
                self.meter_retained_value(&value)?;
                self.frame.completion = Some(value);
                Ok(Instruction::Next)
            }
            Op::ReturnScript => {
                if !self.frame.operands.is_empty()
                    || !self.frame.saved_completions.is_empty()
                    || !self.frame.scopes.is_empty()
                    || !self.frame.loops.is_empty()
                    || !self.frame.spreads.is_empty()
                    || !self.frame.object_literals.is_empty()
                    || !self.frame.classes.is_empty()
                    || !self.frame.patterns.is_empty()
                    || !self.frame.references.is_empty()
                {
                    return Err(invalid_code("unbalanced Script exit"));
                }
                Ok(Instruction::Return(
                    self.frame.completion.take().unwrap_or(Value::Undefined),
                ))
            }
            Op::ReturnFunction => self.pop().map(Instruction::Return),
            Op::Throw => Err(Stop::Throw(self.pop()?)),
            Op::EnterTry(region) => {
                self.enter_try(*region);
                Ok(Instruction::Next)
            }
            Op::CatchEntry(region) => {
                self.enter_catch(program, function, *region)?;
                Ok(Instruction::Next)
            }
            Op::EndPhase(region) => Ok(Instruction::EndPhase(*region)),
            Op::Break(target) => Ok(Instruction::Transfer(PendingKind::Break(*target))),
            Op::Continue(target) => Ok(Instruction::Transfer(PendingKind::Continue(*target))),
            Op::FinallyEntry(_) | Op::ReceiveTransfer(..) | Op::Nop => Ok(Instruction::Next),
            _ => Err(invalid_code("instruction dispatched to wrong family")),
        }
    }

    #[inline(never)]
    fn execute_loop_instruction(
        &mut self,
        program: &ScriptProgram,
        function: usize,
        op: &Op,
        index: usize,
        pc: &mut usize,
    ) -> VmResult<Instruction> {
        let value = match op {
            Op::ForOfAcquire(_) => {
                self.for_of_acquire(index)?;
                return Ok(Instruction::Next);
            }
            Op::ForOfStep => {
                self.for_of_step(program, function, pc)?;
                return Ok(Instruction::Next);
            }
            Op::ForOfRepeat => {
                self.loop_repeat(program, function, pc, crate::compiler::LoopKind::ForOf)?;
                return Ok(Instruction::Next);
            }
            Op::ForAwaitAcquire(_) => {
                self.for_await_acquire(index)?;
                return Ok(Instruction::Next);
            }
            Op::ForAwaitStep => {
                self.for_await_step(function, index)?;
                return Err(Stop::Suspended);
            }
            Op::ForAwaitRepeat => {
                self.loop_repeat(program, function, pc, crate::compiler::LoopKind::ForAwait)?;
                return Ok(Instruction::Next);
            }
            Op::ForInAcquire(_) => {
                self.for_in_acquire(program, function, index, pc)?;
                return Ok(Instruction::Next);
            }
            Op::ForInStep => {
                self.for_in_step(program, function, pc)?;
                return Ok(Instruction::Next);
            }
            Op::ForInRepeat => {
                self.loop_repeat(program, function, pc, crate::compiler::LoopKind::ForIn)?;
                return Ok(Instruction::Next);
            }
            Op::ForOfHeadName(name) => {
                if let Some((_, cell)) = self.find_binding(name)? {
                    self.leave_scope()?;
                    cell.value.ok_or(Stop::REFERENCE_ERROR)?
                } else {
                    let receiver = Value::Object(self.frame.global);
                    let key = key_units(name);
                    let resolved = self.has_binding_property(&receiver, &key)?;
                    self.leave_scope()?;
                    if !resolved {
                        return Err(Stop::REFERENCE_ERROR);
                    }
                    self.get_property(&receiver, &key)?
                }
            }
            Op::ForOfSetMember => {
                let key = self.pop()?;
                let receiver = self.pop()?;
                let value = self.pop()?;
                self.put_member(&receiver, &key, &value)?;
                return Ok(Instruction::Next);
            }
            _ => return Err(invalid_code("instruction dispatched to wrong family")),
        };
        self.push(value)?;
        Ok(Instruction::Next)
    }

    #[inline(never)]
    fn execute_pattern_instruction(
        &mut self,
        ops: &[Op],
        op: &Op,
        index: usize,
    ) -> VmResult<Instruction> {
        let value = match op {
            Op::PatternAcquire(_) => {
                self.pattern_acquire(index)?;
                return Ok(Instruction::Next);
            }
            Op::PatternNext(elision) => {
                let value = self.pattern_step(!elision)?;
                if *elision {
                    return Ok(Instruction::Next);
                }
                value.unwrap_or(Value::Undefined)
            }
            Op::PatternArrayRest => self.pattern_array_rest()?,
            Op::PatternEnd => {
                let mut pattern = self.pop_pattern()?;
                self.iterator_close(&mut pattern.iterator, Ok(()))?;
                return Ok(Instruction::Next);
            }
            Op::PatternObject => {
                let source = self
                    .frame
                    .operands
                    .last()
                    .ok_or_else(|| invalid_code("missing binding pattern source"))?;
                if matches!(source, Value::Null | Value::Undefined) {
                    self.pop()?;
                    return Err(Stop::TYPE_ERROR);
                }
                return Ok(Instruction::Next);
            }
            Op::PatternKey => self.pattern_key()?,
            Op::PatternGet(count, retain) => self.pattern_get(*count, *retain)?,
            Op::PatternObjectRest(count) => self.pattern_object_rest(*count)?,
            Op::PatternGetWithReference(count, retain, reference) => self
                .with_pattern_assignment_reference(*reference, |vm| {
                    vm.pattern_get(*count, *retain)
                })?,
            Op::PatternObjectRestWithReference(count, reference) => self
                .with_pattern_assignment_reference(*reference, |vm| {
                    vm.pattern_object_rest(*count)
                })?,
            Op::PatternResolve(mode, name) => {
                self.pattern_resolve(index, *mode, name)?;
                return Ok(Instruction::Next);
            }
            Op::PatternBind => {
                self.pattern_bind(ops)?;
                return Ok(Instruction::Next);
            }
            Op::FormalValue => self.formal_value()?,
            Op::FormalRest => self.formal_rest()?,
            Op::FinishFormals => {
                self.frame
                    .formal_arguments
                    .take()
                    .ok_or_else(|| invalid_code("missing formal argument cursor"))?;
                return Ok(Instruction::Next);
            }
            _ => return Err(invalid_code("instruction dispatched to wrong family")),
        };
        self.push(value)?;
        Ok(Instruction::Next)
    }

    #[inline(never)]
    fn execute_suspend_instruction(
        &mut self,
        program: &ScriptProgram,
        op: &Op,
        index: usize,
    ) -> VmResult<Instruction> {
        match op {
            Op::AsyncGeneratorStart => self.async_generator_start(program, index),
            Op::AsyncGeneratorYield | Op::AsyncGeneratorDelegate | Op::AsyncGeneratorReturn => {
                let value = self.pop()?;
                self.async_generator_instruction(program, index, op, value)
            }
            Op::GeneratorStart => self.generator_start(program, index),
            Op::Yield => {
                let value = self.pop()?;
                self.generator_yield(program, index, value)
            }
            Op::YieldDelegate => {
                let value = self.pop()?;
                self.generator_yield_delegate(program, index, value)
            }
            Op::Await => {
                let operand = self.pop()?;
                self.suspend_async(index, &operand)?;
                Err(Stop::Suspended)
            }
            _ => Err(invalid_code("instruction dispatched to wrong family")),
        }
    }

    #[inline(never)]
    fn execute_function_instruction(&mut self, op: &Op) -> VmResult<Instruction> {
        let value = match op {
            Op::MakeFunction(index) => self.make_function(*index)?,
            Op::DeclareGlobalFunction(name) => {
                let value = self.pop()?;
                self.declare_global_function(name, &value)?;
                return Ok(Instruction::Next);
            }
            _ => return Err(invalid_code("instruction dispatched to wrong family")),
        };
        self.push(value)?;
        Ok(Instruction::Next)
    }
}
