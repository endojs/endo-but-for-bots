#![forbid(unsafe_code)]

//! TEST262-RUN-1. This executable is a test host for the implemented PigIron slices.
use pigiron::{
    compiler::CompileError,
    heap::{Heap, ObjectId, ObjectKind, Value as GuestValue},
    program_wire::{
        compile_artifact_for_profile, install_for_profile, CompiledArtifact, ProgramError,
        ScriptProfile, WireError,
    },
    store::{MemoryStore, Store, StoreGroup},
    syntax::{classify_script, ParseStatus},
    vm::{
        compartment_global, create_aggregate_error_compartment,
        create_arguments_object_compartment, create_array_callback_methods_compartment,
        create_array_methods_compartment, create_array_prototype_to_string_compartment,
        create_array_reduction_compartment, create_assignment_patterns_compartment,
        create_async_generators_compartment, create_async_iteration_compartment,
        create_base_classes_compartment, create_bigint_arithmetic_compartment,
        create_bigint_comparisons_compartment, create_bigint_objects_compartment,
        create_bigint_operators_compartment, create_bigint_primitive_compartment,
        create_binding_pattern_compartment, create_bitwise_compartment,
        create_bound_functions_compartment, create_boxed_scalars_compartment,
        create_coalescing_compartment, create_derived_classes_compartment,
        create_durable_set_compartment, create_exact_math_compartment,
        create_exponentiation_compartment, create_for_in_compartment,
        create_generators_compartment, create_guest_symbols_compartment, create_json_compartment,
        create_large_byte_views_compartment, create_named_async_functions_compartment,
        create_native_errors_compartment, create_new_target_compartment,
        create_object_descriptors_compartment, create_object_methods_compartment,
        create_object_rest_spread_compartment,
        create_optional_chains_and_logical_assignment_compartment,
        create_private_class_elements_compartment, create_promise_combinators_compartment,
        create_promise_methods_compartment, create_proxy_compartment,
        create_public_class_elements_compartment, create_reflect_call_compartment,
        create_reflection_keys_compartment, create_regexp_compartment,
        create_regexp_lookahead_compartment, create_regexp_properties_compartment,
        create_set_composition_compartment, create_spread_compartment,
        create_string_char_code_at_compartment, create_string_code_units_compartment,
        create_string_from_code_point_compartment, create_string_iterator_compartment,
        create_template_literals_compartment, create_typed_array_set_compartment,
        create_uint8array_iteration_compartment, evaluate, DeliveryProgress, Evaluation,
        GuestError,
    },
};
use serde_json::{json, Value};
use std::io::{self, Read};

const COMPARTMENT: u64 = 1;
const SCRIPT_FUEL: u64 = 1_000_000;

fn harness_error(detail: impl std::fmt::Display) -> Value {
    json!({"status":"harness-error","detail":detail.to_string()})
}

fn compile(source: &str, profile: ScriptProfile) -> Result<CompiledArtifact, Value> {
    let early_error =
        || json!({"status":"throw","phase":"parse","type":"SyntaxError","harnessEvaluated":0});
    compile_artifact_for_profile(source, profile).map_err(|error| match error {
        ProgramError::Compile(
            CompileError::ArrowSyntax
            | CompileError::AssignmentTargetSyntax
            | CompileError::NumericLiteralSyntax
            | CompileError::StringLiteralSyntax
            | CompileError::HashbangSyntax
            | CompileError::BindingSyntax
            | CompileError::AssignmentPatternSyntax
            | CompileError::SwitchSyntax
            | CompileError::OptionalChainSyntax
            | CompileError::LogicalAssignmentSyntax
            | CompileError::CoalescingSyntax
            | CompileError::BitwiseSyntax
            | CompileError::ExponentiationSyntax
            | CompileError::ForInSyntax { .. }
            | CompileError::AsyncIterationSyntax
            | CompileError::AwaitSyntax
            | CompileError::ObjectMethodSyntax
            | CompileError::GeneratorSyntax
            | CompileError::ClassSyntax
            | CompileError::NewTargetSyntax
            | CompileError::ImportMetaSyntax
            | CompileError::ReturnContextSyntax
            | CompileError::TemplateSyntax
            | CompileError::RegExpSyntax
            | CompileError::DuplicateProtoSetter { .. },
        ) => early_error(),
        ProgramError::Compile(CompileError::Syntax | CompileError::Unsupported) => {
            // General lowering failures include unsupported grammar. The strict-delete
            // classifier can establish an early error independently of the lowering.
            if classify_script(source) == ParseStatus::SyntaxError {
                early_error()
            } else {
                json!({"status":"unimplemented"})
            }
        }
        ProgramError::Compile(CompileError::RegExpUnsupported) => json!({"status":"unimplemented"}),
        ProgramError::Compile(CompileError::SourceLimit) => harness_error("source limit"),
        ProgramError::Wire(WireError::Bounds) => harness_error("artifact limit"),
        error => harness_error(format!("Script compilation failed: {error:?}")),
    })
}

fn runtime_throw(name: Option<&str>, harness_evaluated: usize) -> Value {
    json!({"status":"throw","phase":"runtime","type":name,"harnessEvaluated":harness_evaluated})
}

fn thrown_error_type(
    group: &mut impl StoreGroup,
    value: GuestValue,
    profile: ScriptProfile,
) -> Result<Option<&'static str>, Value> {
    if profile.supports_native_errors() {
        return pigiron::vm::thrown_native_error_type(group, COMPARTMENT, &value)
            .map_err(harness_error);
    }
    let GuestValue::Object(id) = value else {
        return Ok(None);
    };
    let mut heap = Heap::new(group);
    let ObjectKind::Error(kind) = heap.kind(id).map_err(harness_error)? else {
        return Ok(None);
    };
    // Trust the intrinsic constructor only while its inherited binding is visible.
    let constructor: Vec<_> = "constructor".encode_utf16().collect();
    if heap.has_property(id, &constructor).map_err(harness_error)? {
        return Ok(None);
    }
    Ok(Some(kind.name()))
}

fn execute(
    group: &mut impl StoreGroup,
    source: &str,
    artifact: &CompiledArtifact,
    harness_evaluated: usize,
    profile: ScriptProfile,
    fuel: u64,
) -> Result<Value, Value> {
    install_for_profile(group, COMPARTMENT, artifact, profile)
        .map_err(|error| harness_error(format!("Script installation failed: {error:?}")))?;
    let (progress, completion) =
        evaluate(group, COMPARTMENT, source, fuel).map_err(harness_error)?;
    match (progress, completion) {
        (DeliveryProgress::Rejected, Some(Evaluation::Abrupt(GuestError::Unsupported))) => {
            Ok(json!({"status":"unimplemented"}))
        }
        (DeliveryProgress::Quiescent { .. }, Some(Evaluation::Completed(_))) => Ok(
            json!({"status":"normal","harnessEvaluated":harness_evaluated,"asyncComplete":false}),
        ),
        (DeliveryProgress::Quiescent { .. }, Some(Evaluation::Abrupt(error))) => {
            let name = match error {
                GuestError::TypeError => "TypeError",
                GuestError::ReferenceError => "ReferenceError",
                GuestError::RangeError => "RangeError",
                GuestError::SyntaxError => "SyntaxError",
                GuestError::Unsupported => return Ok(json!({"status":"unimplemented"})),
            };
            Ok(runtime_throw(Some(name), harness_evaluated))
        }
        (DeliveryProgress::Quiescent { .. }, Some(Evaluation::Thrown(value))) => Ok(runtime_throw(
            thrown_error_type(group, value, profile)?,
            harness_evaluated,
        )),
        (DeliveryProgress::FuelExhausted { .. }, _) => Err(harness_error("fuel exhausted")),
        (DeliveryProgress::ResourceExhausted { resource, .. }, _) => {
            Err(harness_error(format!("resource exhausted: {resource}")))
        }
        _ => Err(harness_error("Script did not produce an evaluation")),
    }
}

// Only the function crosses into the test compartment. Its home global and the
// print protocol state remain private even if a test replaces its own print binding.
const PRINT_COMPARTMENT: u64 = 2;
const PRINT_HOST: &str = r#"
    globalThis.completion = 0;
    function print(message) {
        if (typeof message !== 'string') return;
        if (message === 'Test262:AsyncTestComplete') {
            globalThis.completion = globalThis.completion === 0 ? 1 : 2;
            return;
        }
        let prefix = 'Test262:AsyncTestFailure:';
        if (message.length < prefix.length) return;
        for (let i = 0; i < prefix.length; i = i + 1) {
            if (message[i] !== prefix[i]) return;
        }
        globalThis.completion = 2;
    }
"#;

fn install_print(group: &mut impl StoreGroup, profile: ScriptProfile) -> Result<ObjectId, Value> {
    create_compartment(group, PRINT_COMPARTMENT, profile)?;
    let artifact = compile_artifact_for_profile(PRINT_HOST, profile)
        .map_err(|error| harness_error(format!("print host compilation: {error:?}")))?;
    install_for_profile(group, PRINT_COMPARTMENT, &artifact, profile)
        .map_err(|error| harness_error(format!("print host installation: {error:?}")))?;
    let result =
        evaluate(group, PRINT_COMPARTMENT, PRINT_HOST, SCRIPT_FUEL).map_err(harness_error)?;
    if !matches!(
        result,
        (
            DeliveryProgress::Quiescent { .. },
            Some(Evaluation::Completed(_))
        )
    ) {
        return Err(harness_error("print host initialization failed"));
    }
    let home = compartment_global(group, PRINT_COMPARTMENT)
        .map_err(harness_error)?
        .ok_or_else(|| harness_error("missing print compartment"))?;
    let guest = compartment_global(group, COMPARTMENT)
        .map_err(harness_error)?
        .ok_or_else(|| harness_error("missing test compartment"))?;
    let key: Vec<_> = "print".encode_utf16().collect();
    let mut heap = Heap::for_initialization(group);
    let print = heap.get_property(home, &key).map_err(harness_error)?;
    heap.set_property(guest, &key, &print)
        .map_err(harness_error)?;
    Ok(home)
}

fn completion_signal(group: &mut impl StoreGroup, home: ObjectId) -> Result<u8, Value> {
    let key: Vec<_> = "completion".encode_utf16().collect();
    let state = Heap::new(group)
        .get_property(home, &key)
        .map_err(harness_error)?;
    match state {
        GuestValue::Number(0.0) => Ok(0),
        GuestValue::Number(1.0) => Ok(1),
        GuestValue::Number(2.0) => Ok(2),
        _ => Err(harness_error("invalid print host state")),
    }
}

fn create_compartment(
    group: &mut impl StoreGroup,
    compartment: u64,
    profile: ScriptProfile,
) -> Result<(), Value> {
    match profile {
        ScriptProfile::BindingPatterns => {
            create_binding_pattern_compartment(group, compartment, &[])
        }
        ScriptProfile::StringIterators => {
            create_string_iterator_compartment(group, compartment, &[])
        }
        ScriptProfile::PromiseMethods => {
            create_promise_methods_compartment(group, compartment, &[])
        }
        ScriptProfile::ForIn => create_for_in_compartment(group, compartment, &[]),
        ScriptProfile::IterableSpread => create_spread_compartment(group, compartment, &[]),
        ScriptProfile::ArrayMethods => create_array_methods_compartment(group, compartment, &[]),
        ScriptProfile::GuestSymbols => create_guest_symbols_compartment(group, compartment, &[]),
        ScriptProfile::Coalescing => create_coalescing_compartment(group, compartment, &[]),
        ScriptProfile::Bitwise => create_bitwise_compartment(group, compartment, &[]),
        ScriptProfile::BoxedScalars => create_boxed_scalars_compartment(group, compartment, &[]),
        ScriptProfile::DurableSet => create_durable_set_compartment(group, compartment, &[]),
        ScriptProfile::SetComposition => {
            create_set_composition_compartment(group, compartment, &[])
        }
        ScriptProfile::NativeErrors => create_native_errors_compartment(group, compartment, &[]),
        ScriptProfile::AggregateError => {
            create_aggregate_error_compartment(group, compartment, &[])
        }
        ScriptProfile::Generators => create_generators_compartment(group, compartment, &[]),
        ScriptProfile::PromiseCombinators => {
            create_promise_combinators_compartment(group, compartment, &[])
        }
        ScriptProfile::TemplateLiterals => {
            create_template_literals_compartment(group, compartment, &[])
        }
        ScriptProfile::Uint8ArrayIteration => {
            create_uint8array_iteration_compartment(group, compartment, &[])
        }
        ScriptProfile::BaseClasses => create_base_classes_compartment(group, compartment, &[]),
        ScriptProfile::NewTarget => create_new_target_compartment(group, compartment, &[]),
        ScriptProfile::DerivedClasses => {
            create_derived_classes_compartment(group, compartment, &[])
        }
        ScriptProfile::ReflectCall => create_reflect_call_compartment(group, compartment, &[]),
        ScriptProfile::ArgumentsObject => {
            create_arguments_object_compartment(group, compartment, &[])
        }
        ScriptProfile::PublicClassElements => {
            create_public_class_elements_compartment(group, compartment, &[])
        }
        ScriptProfile::PrivateClassElements => {
            create_private_class_elements_compartment(group, compartment, &[])
        }
        ScriptProfile::OptionalChainsAndLogicalAssignment => {
            create_optional_chains_and_logical_assignment_compartment(group, compartment, &[])
        }
        ScriptProfile::AsyncIteration => {
            create_async_iteration_compartment(group, compartment, &[])
        }
        ScriptProfile::AsyncGenerators => {
            create_async_generators_compartment(group, compartment, &[])
        }
        ScriptProfile::AssignmentPatterns => {
            create_assignment_patterns_compartment(group, compartment, &[])
        }
        ScriptProfile::RegExp43 => create_regexp_compartment(group, compartment, &[]),
        ScriptProfile::RegExpLookahead44 => {
            create_regexp_lookahead_compartment(group, compartment, &[])
        }
        ScriptProfile::StringCodeUnits45 => {
            create_string_code_units_compartment(group, compartment, &[])
        }
        ScriptProfile::BigIntPrimitive46 => {
            create_bigint_primitive_compartment(group, compartment, &[])
        }
        ScriptProfile::BigIntArithmetic47 => {
            create_bigint_arithmetic_compartment(group, compartment, &[])
        }
        ScriptProfile::StringCharCodeAt48 => {
            create_string_char_code_at_compartment(group, compartment, &[])
        }
        ScriptProfile::ArrayCallbackMethods49 => {
            create_array_callback_methods_compartment(group, compartment, &[])
        }
        ScriptProfile::LargeByteViews50 => {
            create_large_byte_views_compartment(group, compartment, &[])
        }
        ScriptProfile::TypedArraySet51 => {
            create_typed_array_set_compartment(group, compartment, &[])
        }
        ScriptProfile::NamedAsyncFunctions52 => {
            create_named_async_functions_compartment(group, compartment, &[])
        }
        ScriptProfile::ArrayReduction53 => {
            create_array_reduction_compartment(group, compartment, &[])
        }
        ScriptProfile::RegExpProperties54 => {
            create_regexp_properties_compartment(group, compartment, &[])
        }
        ScriptProfile::StringFromCodePoint55 => {
            create_string_from_code_point_compartment(group, compartment, &[])
        }
        ScriptProfile::ArrayPrototypeToString56 => {
            create_array_prototype_to_string_compartment(group, compartment, &[])
        }
        ScriptProfile::BigIntObjects57 => {
            create_bigint_objects_compartment(group, compartment, &[])
        }
        ScriptProfile::BigIntComparisons58 => {
            create_bigint_comparisons_compartment(group, compartment, &[])
        }
        ScriptProfile::BigIntOperators59 => {
            create_bigint_operators_compartment(group, compartment, &[])
        }
        ScriptProfile::ObjectDescriptors60 => {
            create_object_descriptors_compartment(group, compartment, &[])
        }
        ScriptProfile::Json61 => create_json_compartment(group, compartment, &[]),
        ScriptProfile::Proxy62 => create_proxy_compartment(group, compartment, &[]),
        #[cfg(not(target_arch = "wasm32"))]
        ScriptProfile::ObjectEnumeration63 => {
            pigiron::vm::create_object_enumeration_compartment(group, compartment, &[])
        }
        #[cfg(not(target_arch = "wasm32"))]
        ScriptProfile::RegExpModifiers64 => {
            pigiron::vm::create_regexp_modifiers_compartment(group, compartment, &[])
        }
        #[cfg(not(target_arch = "wasm32"))]
        ScriptProfile::ArraySearch65 => {
            pigiron::vm::create_array_search_compartment(group, compartment, &[])
        }
        #[cfg(not(target_arch = "wasm32"))]
        ScriptProfile::NumericGlobals66 => {
            pigiron::vm::create_numeric_globals_compartment(group, compartment, &[])
        }
        #[cfg(not(target_arch = "wasm32"))]
        ScriptProfile::WeakCollections67 => {
            pigiron::vm::create_weak_collections_compartment(group, compartment, &[])
        }
        #[cfg(not(target_arch = "wasm32"))]
        ScriptProfile::FinalizationRegistry68 => {
            pigiron::vm::create_finalization_cells_compartment(group, compartment, &[])
        }
        #[cfg(all(feature = "native-finalization", not(target_arch = "wasm32")))]
        ScriptProfile::FinalizationRegistry69 => {
            pigiron::vm::create_finalization_registry_compartment(group, compartment, &[])
        }
        ScriptProfile::Exponentiation => create_exponentiation_compartment(group, compartment, &[]),
        ScriptProfile::ExactMath => create_exact_math_compartment(group, compartment, &[]),
        ScriptProfile::ObjectMethods => create_object_methods_compartment(group, compartment, &[]),
        ScriptProfile::ObjectRestSpread => {
            create_object_rest_spread_compartment(group, compartment, &[])
        }
        ScriptProfile::BoundFunctions => {
            create_bound_functions_compartment(group, compartment, &[])
        }
        ScriptProfile::ReflectionKeys => {
            create_reflection_keys_compartment(group, compartment, &[])
        }
        _ => unreachable!("unsupported conformance profile"),
    }
    .map_err(harness_error)
}

#[cfg(test)]
fn run(request: &Value) -> Result<Value, Value> {
    run_with_fuel(request, SCRIPT_FUEL)
}

fn run_with_fuel(request: &Value, fuel: u64) -> Result<Value, Value> {
    let malformed = || harness_error("invalid request");
    let source = request["source"].as_str().ok_or_else(malformed)?;
    let harness = request["harness"].as_array().ok_or_else(malformed)?;

    let profile = match request.get("scriptProfile") {
        None => ScriptProfile::BindingPatterns,
        Some(value) if value.as_u64() == Some(8) => ScriptProfile::BindingPatterns,
        Some(value) if value.as_u64() == Some(9) => ScriptProfile::StringIterators,
        Some(value) if value.as_u64() == Some(10) => ScriptProfile::PromiseMethods,
        Some(value) if value.as_u64() == Some(11) => ScriptProfile::ForIn,
        Some(value) if value.as_u64() == Some(12) => ScriptProfile::ReflectionKeys,
        Some(value) if value.as_u64() == Some(13) => ScriptProfile::BoundFunctions,
        Some(value) if value.as_u64() == Some(14) => ScriptProfile::IterableSpread,
        Some(value) if value.as_u64() == Some(18) => ScriptProfile::ArrayMethods,
        Some(value) if value.as_u64() == Some(19) => ScriptProfile::GuestSymbols,
        Some(value) if value.as_u64() == Some(20) => ScriptProfile::Coalescing,
        Some(value) if value.as_u64() == Some(22) => ScriptProfile::Bitwise,
        Some(value) if value.as_u64() == Some(23) => ScriptProfile::BoxedScalars,
        Some(value) if value.as_u64() == Some(24) => ScriptProfile::DurableSet,
        Some(value) if value.as_u64() == Some(25) => ScriptProfile::SetComposition,
        Some(value) if value.as_u64() == Some(26) => ScriptProfile::NativeErrors,
        Some(value) if value.as_u64() == Some(27) => ScriptProfile::AggregateError,
        Some(value) if value.as_u64() == Some(28) => ScriptProfile::Generators,
        Some(value) if value.as_u64() == Some(29) => ScriptProfile::PromiseCombinators,
        Some(value) if value.as_u64() == Some(30) => ScriptProfile::TemplateLiterals,
        Some(value) if value.as_u64() == Some(31) => ScriptProfile::Uint8ArrayIteration,
        Some(value) if value.as_u64() == Some(32) => ScriptProfile::BaseClasses,
        Some(value) if value.as_u64() == Some(33) => ScriptProfile::NewTarget,
        Some(value) if value.as_u64() == Some(34) => ScriptProfile::DerivedClasses,
        Some(value) if value.as_u64() == Some(35) => ScriptProfile::ReflectCall,
        Some(value) if value.as_u64() == Some(36) => ScriptProfile::ArgumentsObject,
        Some(value) if value.as_u64() == Some(37) => ScriptProfile::PublicClassElements,
        Some(value) if value.as_u64() == Some(38) => ScriptProfile::PrivateClassElements,
        Some(value) if value.as_u64() == Some(39) => {
            ScriptProfile::OptionalChainsAndLogicalAssignment
        }
        Some(value) if value.as_u64() == Some(40) => ScriptProfile::AsyncIteration,
        Some(value) if value.as_u64() == Some(41) => ScriptProfile::AsyncGenerators,
        Some(value) if value.as_u64() == Some(42) => ScriptProfile::AssignmentPatterns,
        Some(value) if value.as_u64() == Some(43) => ScriptProfile::RegExp43,
        Some(value) if value.as_u64() == Some(44) => ScriptProfile::RegExpLookahead44,
        Some(value) if value.as_u64() == Some(45) => ScriptProfile::StringCodeUnits45,
        Some(value) if value.as_u64() == Some(46) => ScriptProfile::BigIntPrimitive46,
        Some(value) if value.as_u64() == Some(47) => ScriptProfile::BigIntArithmetic47,
        Some(value) if value.as_u64() == Some(48) => ScriptProfile::StringCharCodeAt48,
        Some(value) if value.as_u64() == Some(49) => ScriptProfile::ArrayCallbackMethods49,
        Some(value) if value.as_u64() == Some(50) => ScriptProfile::LargeByteViews50,
        Some(value) if value.as_u64() == Some(51) => ScriptProfile::TypedArraySet51,
        Some(value) if value.as_u64() == Some(52) => ScriptProfile::NamedAsyncFunctions52,
        Some(value) if value.as_u64() == Some(53) => ScriptProfile::ArrayReduction53,
        Some(value) if value.as_u64() == Some(54) => ScriptProfile::RegExpProperties54,
        Some(value) if value.as_u64() == Some(55) => ScriptProfile::StringFromCodePoint55,
        Some(value) if value.as_u64() == Some(56) => ScriptProfile::ArrayPrototypeToString56,
        Some(value) if value.as_u64() == Some(57) => ScriptProfile::BigIntObjects57,
        Some(value) if value.as_u64() == Some(58) => ScriptProfile::BigIntComparisons58,
        Some(value) if value.as_u64() == Some(59) => ScriptProfile::BigIntOperators59,
        Some(value) if value.as_u64() == Some(60) => ScriptProfile::ObjectDescriptors60,
        Some(value) if value.as_u64() == Some(61) => ScriptProfile::Json61,
        Some(value) if value.as_u64() == Some(62) => ScriptProfile::Proxy62,
        #[cfg(not(target_arch = "wasm32"))]
        Some(value) if value.as_u64() == Some(63) => ScriptProfile::ObjectEnumeration63,
        #[cfg(not(target_arch = "wasm32"))]
        Some(value) if value.as_u64() == Some(64) => ScriptProfile::RegExpModifiers64,
        #[cfg(not(target_arch = "wasm32"))]
        Some(value) if value.as_u64() == Some(65) => ScriptProfile::ArraySearch65,
        #[cfg(not(target_arch = "wasm32"))]
        Some(value) if value.as_u64() == Some(66) => ScriptProfile::NumericGlobals66,
        #[cfg(not(target_arch = "wasm32"))]
        Some(value) if value.as_u64() == Some(67) => ScriptProfile::WeakCollections67,
        #[cfg(not(target_arch = "wasm32"))]
        Some(value) if value.as_u64() == Some(68) => ScriptProfile::FinalizationRegistry68,
        #[cfg(all(feature = "native-finalization", not(target_arch = "wasm32")))]
        Some(value) if value.as_u64() == Some(69) => ScriptProfile::FinalizationRegistry69,
        Some(value) if value.as_u64() == Some(21) => ScriptProfile::Exponentiation,
        Some(value) if value.as_u64() == Some(17) => ScriptProfile::ExactMath,
        Some(value) if value.as_u64() == Some(16) => ScriptProfile::ObjectMethods,
        Some(value) if value.as_u64() == Some(15) => ScriptProfile::ObjectRestSpread,
        Some(_) => return Err(harness_error("unsupported Script profile")),
    };

    // Compile before initializing the Realm or allowing harness side effects.
    let artifact = compile(source, profile)?;
    if request["negativePhase"] == "parse" {
        return Ok(json!({"status":"normal","phase":"parse","harnessEvaluated":0}));
    }

    let store = MemoryStore::new();
    let mut group = store.begin(None).map_err(harness_error)?;
    create_compartment(&mut group, COMPARTMENT, profile)?;
    let print_home = if request["async"].as_bool() == Some(true) {
        Some(install_print(&mut group, profile)?)
    } else {
        None
    };
    for (index, script) in harness.iter().enumerate() {
        let script = script.as_str().ok_or_else(malformed)?;
        let result = compile(script, profile)
            .and_then(|artifact| execute(&mut group, script, &artifact, index, profile, fuel))
            .unwrap_or_else(|result| result);
        match result["status"].as_str() {
            Some("normal") => {}
            Some("unimplemented") => return Ok(result),
            _ => {
                return Err(harness_error(format!(
                    "harness script {index} failed: {result}"
                )));
            }
        }
    }
    if let Some(home) = print_home {
        if completion_signal(&mut group, home)? != 0 {
            return Err(harness_error(
                "harness signaled async completion before test execution",
            ));
        }
    }
    let mut result = execute(&mut group, source, &artifact, harness.len(), profile, fuel)?;
    if let Some(home) = print_home {
        if result["status"] == "normal" || result["status"] == "throw" {
            result["asyncComplete"] = json!(completion_signal(&mut group, home)? == 1);
        }
    }
    Ok(result)
}

fn main() {
    let mut args = std::env::args().skip(1);
    let fuel = match (args.next(), args.next()) {
        (None, None) => SCRIPT_FUEL,
        (Some(option), None) => option
            .strip_prefix("--fuel=")
            .and_then(|amount| amount.parse::<u64>().ok())
            .unwrap_or_else(|| {
                eprintln!("expected --fuel=<unsigned 64-bit integer>");
                std::process::exit(2);
            }),
        _ => {
            eprintln!("expected at most one --fuel=<unsigned 64-bit integer> argument");
            std::process::exit(2);
        }
    };
    let mut input = String::new();
    let result = io::stdin()
        .read_to_string(&mut input)
        .ok()
        .and_then(|_| serde_json::from_str(&input).ok())
        .map(|request| run_with_fuel(&request, fuel).unwrap_or_else(|err| err))
        .unwrap_or_else(|| harness_error("invalid input"));
    println!("{result}");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn finalization_registry_is_explicit_native_development() {
        const TRIAL: &str = r#"
            if (typeof WeakRef !== 'undefined') throw 1;
            const registry = new FinalizationRegistry(() => {});
            const token = {};
            registry.register({}, undefined, token);
            if (!registry.unregister(token) || registry.unregister(token)) throw 2;
        "#;
        for profile in [68, 69] {
            let request = json!({"scriptProfile":profile,"source":TRIAL,"harness":[]});
            let reply = run_with_fuel(&request, SCRIPT_FUEL);
            if profile == 69 && !cfg!(feature = "native-finalization") {
                assert_eq!(reply, Err(harness_error("unsupported Script profile")));
            } else {
                let reply = reply.unwrap();
                assert_eq!(reply["status"], "normal", "profile {profile}: {reply}");
                assert_eq!(reply["harnessEvaluated"], 0);
            }
        }

        let request = json!({
            "scriptProfile":67,
            "source":"if ('FinalizationRegistry' in globalThis) throw 1;",
            "harness":[],
        });
        let reply = run_with_fuel(&request, SCRIPT_FUEL).unwrap();
        assert_eq!(reply["status"], "normal", "{reply}");
    }

    #[test]
    fn strict_assignment_targets_are_checked_before_execution() {
        let syntax =
            json!({"status":"throw","phase":"parse","type":"SyntaxError","harnessEvaluated":0});
        for source in [
            "make() = 1;",
            "make() += 1;",
            "++make();",
            "(make())--;",
            "for (make() of []) {}",
            "for (make() in {}) {}",
            "if (false) { ((arguments)) = 1; }",
            r"++ev\u0061l;",
            "x + y = 1;",
            "(1, x) = 1;",
            "(async () => 0)++;",
            "function *iter() { (yield 1)++; }",
            "[x] += 2;",
            "({x}) = obj;",
            "(obj?.value)++;",
            "() => {} = 1;",
            "async () => {} = 1;",
            "function * () {} = 1;",
            "{} = 1;",
            "if (true) { } += 1;",
            "function nested() { return import.meta; }",
            "(import.meta) = 1;",
        ] {
            let request = json!({
                "scriptProfile": 51,
                "source": source,
                "harness": ["throw 42;"],
            });
            assert_eq!(run(&request), Err(syntax.clone()), "{source}");
        }
    }

    #[test]
    fn strict_assignments_preserve_references_and_destructuring() {
        for source in [
            "let x = 1; ((x))++; if (x !== 2) throw 0;",
            "let x = 0; [(x)] = [3]; if (x !== 3) throw 0;",
            "let x = 0; ([...[x]] = [4]); if (x !== 4) throw 0;",
            "const obj = {x: {y: 1}}; (obj?.x).y++; if (obj.x.y !== 2) throw 0;",
            "const obj = {}; ({eval: obj.arguments} = {eval: 5}); if (obj.arguments !== 5) throw 0;",
            "let x = 0; for ((x) of [6]) {} if (x !== 6) throw 0;",
            "let x = 0; for ((x = 0); x < 3; x++) {} if (x !== 3) throw 0;",
            "let x = 0; x\n++x; if (x !== 1) throw 0;",
            "let x = 0; const f = () => x = 4; f(); if (x !== 4) throw 0;",
            "let f = () => {}\n/=/.test('=') || (() => { throw 0; })(); f();",
            "let x = 0; {} ({x} = {x: 8}); if (x !== 8) throw 0;",
            "let o = {import: {meta: 1}}; o.import.meta++; if (o.import.meta !== 2) throw 0;",
            "let await = 0; await = 3; if (await !== 3) throw 0;",
            "let async = 0; for ((async) of [7]) {} if (async !== 7) throw 0;",
        ] {
            let request = json!({"scriptProfile":51,"source":source,"harness":[]});
            assert_eq!(run(&request).unwrap()["status"], "normal", "{source}");
        }
    }

    #[test]
    fn strict_assignment_diagnostics_preserve_profile_gated_grammar() {
        let parse = |profile, source| {
            run(
                &json!({"scriptProfile":profile,"source":source,"negativePhase":"parse","harness":[]}),
            )
        };
        for source in ["[x] = [1];", "for ([x] of [[1]]) {}"] {
            assert_eq!(parse(41, source), Err(json!({"status":"unimplemented"})));
            assert_eq!(parse(42, source).unwrap()["status"], "normal");
        }
        let dynamic_member = parse(51, "import('x').meta = 1;");
        assert!(
            dynamic_member == Err(json!({"status":"unimplemented"}))
                || dynamic_member.is_ok_and(|reply| reply["status"] == "normal")
        );
    }

    #[test]
    fn strict_function_binding_names_are_parse_errors_before_the_harness() {
        let parse = |source| {
            run(&json!({
                "scriptProfile": 16,
                "source": source,
                "negativePhase": "parse",
                "harness": ["throw 42;"],
            }))
        };
        let syntax =
            json!({"status":"throw","phase":"parse","type":"SyntaxError","harnessEvaluated":0});
        let unsupported = json!({"status":"unimplemented"});
        let normal = json!({"status":"normal","phase":"parse","harnessEvaluated":0});
        for source in [
            "\"use strict\"; $DONOTEVALUATE(); (async function eval () {})",
            "$DONOTEVALUATE(); async function arguments () {}",
            "(async function* eval() {});",
            "async /* trivia */ function * arguments() {}",
            "(function arguments() { 'use strict'; });",
            r"function ev\u0061l() {}",
            r"function * arg\u{75}ments() {}",
            "function outer() { (async function eval() {}); }",
        ] {
            assert_eq!(parse(source), Err(syntax.clone()), "{source}");
        }
        for source in [
            "$DONOTEVALUATE(); (async function ordinary () {})",
            "(async function evalLater() {});",
            "(async function* ordinary() {});",
        ] {
            let result = parse(source);
            assert!(
                result == Ok(normal.clone()) || result == Err(unsupported.clone()),
                "{source}: {result:?}"
            );
        }
        assert_eq!(parse("function ordinary() { debugger; }"), Err(unsupported));
        for source in [
            "'function eval() {}'; /* function arguments() {} */",
            "({eval() {}, arguments() {}});",
            "(function () { return arguments; });",
        ] {
            assert_eq!(parse(source), Ok(normal.clone()), "{source}");
        }
    }

    #[test]
    fn strict_string_literal_errors_are_certified_in_profile_62() {
        let syntax =
            json!({"status":"throw","phase":"parse","type":"SyntaxError","harnessEvaluated":0});
        let normal = json!({"status":"normal","phase":"parse","harnessEvaluated":0});
        let unsupported = json!({"status":"unimplemented"});
        let parse = |profile, source| {
            run(&json!({
                "scriptProfile": profile,
                "source": source,
                "negativePhase": "parse",
                "harness": ["throw 42;"],
            }))
        };
        for source in [
            "'unterminated",
            "\"literal\nnewline\";",
            "'literal\rnewline';",
            r#""\x1";"#,
            r"'\u009';",
            r"'\u{}';",
            r"'\u{1_00}';",
            r"'\u{110000}';",
            r"'\08';",
            r"'\9';",
            r#"function f() { "\052"; "use strict"; }"#,
            r#"`${"\8"}`;"#,
            r#"/* "\8" */ ((a = /["\\]/) => a)(); "\u{}";"#,
            r#"(() => /["\\]/)(); "\u{}";"#,
            r#"((s => s)`"\8"`); '\u{}';"#,
        ] {
            assert!(
                matches!(
                    compile_artifact_for_profile(source, ScriptProfile::Proxy62),
                    Err(ProgramError::Compile(CompileError::StringLiteralSyntax))
                ),
                "{source:?}"
            );
            assert_eq!(parse(62, source), Err(syntax.clone()), "{source:?}");
        }
        for source in [r"'\09';", r"'\xQ0';", "'unterminated"] {
            assert_eq!(parse(61, source), Err(unsupported.clone()), "{source:?}");
        }
        for source in [
            r#"/* "\9" */ /"\\u"/;"#,
            r#"(strings => strings.raw[0])`\8`;"#,
            r#"let obj = { "\q": 1 }; obj["q"];"#,
            r#"/* "\8" */ ((a = /["\\]/) => a)(); "\u{41}";"#,
            r#"((s => s)`"\8"`); '\u{41}';"#,
        ] {
            assert_eq!(parse(62, source), Ok(normal.clone()), "{source:?}");
        }
        for source in ["if () {}", r#"if () {} "\8";"#] {
            assert_eq!(parse(62, source), Err(unsupported.clone()), "{source:?}");
        }
        for source in [r#"a?.b = "\8";"#, r#"a?.b = 0; "\8";"#] {
            assert!(
                matches!(
                    compile_artifact_for_profile(source, ScriptProfile::Proxy62),
                    Err(ProgramError::Compile(CompileError::OptionalChainSyntax))
                ),
                "{source:?}"
            );
        }
    }

    #[test]
    fn strict_string_literal_values_preserve_utf16_and_line_continuations() {
        let source = [
            r#"if ("\0z" !== "\x00z") throw 1;"#,
            r#"if ('\q\'\\"' !== "q'\\\"") throw 2;"#,
            r#"if ("\u{10FFFF}" !== '\uDBFF\uDFFF') throw 3;"#,
            r#"if ("\u{D800}".length !== 1 || '\u{D800}' !== '\uD800') throw 4;"#,
            "if ('a\\\nb\\\rc\\\r\nd\\\u{2028}e\\\u{2029}f' !== 'abcdef') throw 5;",
            "if ('\u{2028}\u{2029}' !== \"\\u2028\\u2029\") throw 6;",
        ]
        .join("\n");
        for profile in [61, 62] {
            let reply = run(&json!({"scriptProfile": profile, "source": source, "harness": []}));
            assert_eq!(
                reply,
                Ok(json!({"status":"normal","harnessEvaluated":0,"asyncComplete":false}))
            );
        }
    }

    #[test]
    fn script_hashbang_comments_preserve_source_and_lexical_goals() {
        let normal = json!({"status":"normal","harnessEvaluated":0,"asyncComplete":false});
        let syntax =
            json!({"status":"throw","phase":"parse","type":"SyntaxError","harnessEvaluated":0});
        let run_source = |profile, source: &str| {
            run(&json!({"scriptProfile": profile, "source": source, "harness": []}))
        };
        let runtime_error = json!({
            "status":"throw","phase":"runtime","type":"TypeError","harnessEvaluated":0
        });
        for separator in ["\n", "\r", "\r\n", "\u{2028}", "\u{2029}"] {
            let source = format!("#!/* \\u000a throw 1; ` ' \"{separator}const v = 42; v();");
            assert_eq!(
                run_source(62, &source),
                Ok(runtime_error.clone()),
                "{source:?}"
            );
        }
        for source in [
            "#!",
            "#! comment at EOF",
            "#!/*\nif ('#!' !== `#!` || !/#!/.test('#!')) throw 3;",
            "#! private names\nclass C { #x = 42; getX() { return this.#x; } }\n\
             if (new C().getX() !== 42) throw 4;",
        ] {
            assert_eq!(run_source(62, source), Ok(normal.clone()), "{source:?}");
            assert_eq!(
                run_source(61, source),
                Err(json!({"status":"unimplemented"}))
            );
        }
        for source in [
            "#!\n#! another",
            "#!\r\n#! another",
            "\u{feff}#! after BOM",
            " #! after space",
            "/* comment */#! after comment",
            "// comment\n#! after comment",
            ";#! after a statement",
            "function f() {\n#! inside a function\n}",
            "`template with ${#! a substitution}`",
        ] {
            let reply = run(&json!({
                "scriptProfile": 62,
                "source": source,
                "negativePhase": "parse",
                "harness": ["throw 42;"],
            }));
            assert_eq!(reply, Err(syntax.clone()), "{source:?}");
        }
        let program =
            |source| compile_artifact_for_profile(source, ScriptProfile::Proxy62).unwrap();
        assert_ne!(
            &program("#! alpha\n42;").bytes()[24..56],
            &program("#! bravo\n42;").bytes()[24..56]
        );
        let source = "#!/*\r\n/* ordinary trivia */\n20 + 22;";
        let profile = ScriptProfile::Proxy62;
        let store = MemoryStore::new();
        let mut group = store.begin(None).unwrap();
        create_compartment(&mut group, COMPARTMENT, profile).unwrap();
        install_for_profile(&mut group, COMPARTMENT, &program(source), profile).unwrap();
        assert!(matches!(
            evaluate(&mut group, COMPARTMENT, source, SCRIPT_FUEL).unwrap(),
            (
                DeliveryProgress::Quiescent { .. },
                Some(Evaluation::Completed(GuestValue::Number(42.0)))
            )
        ));
    }

    #[test]
    fn numeric_literal_errors_retain_parse_phase_in_profile_46() {
        let syntax =
            json!({"status":"throw","phase":"parse","type":"SyntaxError","harnessEvaluated":0});
        let unsupported = json!({"status":"unimplemented"});
        let normal = json!({"status":"normal","phase":"parse","harnessEvaluated":0});
        let parse = |profile, source| {
            run(&json!({
                "scriptProfile": profile,
                "source": source,
                "negativePhase": "parse",
                "harness": ["throw 42;"],
            }))
        };
        for source in [
            "00n;",
            "0_0n;",
            "0b_1n;",
            "0b2n;",
            "0b12n;",
            "0o8n;",
            "0xGn;",
            "1__2n;",
            "1_n;",
            "1.0n;",
            "1e0n;",
            "1N;",
            "1nx;",
            "1n2;",
            r"1n\u0061;",
            "`${00n}`;",
        ] {
            assert!(
                matches!(
                    compile_artifact_for_profile(source, ScriptProfile::BigIntPrimitive46),
                    Err(ProgramError::Compile(CompileError::NumericLiteralSyntax))
                ),
                "{source}"
            );
            assert_eq!(parse(46, source), Err(syntax.clone()), "{source}");
        }
        for source in ["0b1_01n;", "0x00n;", ".1;", "1.e2;", "/00n/;", "'0b2n';"] {
            assert_eq!(parse(46, source), Ok(normal.clone()), "{source}");
        }
        for source in ["1n;", "00n;", "0b2n;"] {
            assert_eq!(parse(45, source), Err(unsupported.clone()), "{source}");
        }
        assert_eq!(parse(46, "#!/bin/js\n1n;"), Err(unsupported));
    }

    #[test]
    fn cover_grammar_keeps_await_early_errors_and_deferred_class_keys_distinct() {
        let early =
            json!({"status":"throw","phase":"parse","type":"SyntaxError","harnessEvaluated":0});
        let deferred = json!({"status":"unimplemented"});
        for (source, expected) in [
            ("async() => { (a = await/r/g) => {} };", &early),
            ("async()=>{({x:[a=await /[)]/]},b=/[}]/)=>{}};", &early),
            ("class D{static #k; static #k; 128n=0;}", &early),
            ("class D{static prototype=0; 128n=0;}", &early),
            ("class D{128n=class{};}", &deferred),
        ] {
            let request = json!({
                "scriptProfile":43,"source":source,"phase":"parse",
                "harness":["throw 43;"],"includes":[],
            });
            assert_eq!(
                run(&request).unwrap_or_else(|reply| reply),
                *expected,
                "{source}"
            );
        }
    }

    #[test]
    fn regexp_parse_errors_are_certified_before_harness_execution() {
        for (source, result) in [
            (
                "if (false) /(/;",
                json!({"status":"throw","phase":"parse","type":"SyntaxError","harnessEvaluated":0}),
            ),
            (
                "function dormant() { return /a/ii; }",
                json!({"status":"throw","phase":"parse","type":"SyntaxError","harnessEvaluated":0}),
            ),
            (
                r"$DONOTEVALUATE(); /./\u0067;",
                json!({"status":"throw","phase":"parse","type":"SyntaxError","harnessEvaluated":0}),
            ),
            (r"/(?=a)/ \u0067;", json!({"status":"unimplemented"})),
            ("if (false) /(?=a)/;", json!({"status":"unimplemented"})),
            ("if (false) /(?<name>/;", json!({"status":"unimplemented"})),
        ] {
            assert_eq!(
                run(&json!({
                    "scriptProfile": 43,
                    "negativePhase": "parse",
                    "source": source,
                    "harness": ["throw new Error('harness ran');"]
                })),
                Err(result),
                "{source}",
            );
        }
    }

    #[test]
    fn harness_and_test_share_only_their_cases_realm() {
        assert_eq!(
            run(&json!({
                "harness": ["let shared = 7;", "shared = shared + 1;"],
                "source": "if (shared !== 8) { missing(); }"
            })),
            Ok(json!({"status":"normal","harnessEvaluated":2,"asyncComplete":false}))
        );
        assert_eq!(
            run(&json!({"harness":[],"source":"shared"})),
            Ok(json!({
                "status":"throw","phase":"runtime","type":"ReferenceError","harnessEvaluated":0
            }))
        );
    }

    #[test]
    fn async_requires_one_success_after_drain_and_no_failure_signal() {
        for (source, expected) in [
            (
                "async function done() { await 0; print('Test262:AsyncTestComplete'); } done();",
                true,
            ),
            ("print('Test262:AsyncTestComplete!');", false),
            (
                "print('Test262:AsyncTestFailure:x'); print('Test262:AsyncTestComplete');",
                false,
            ),
            (
                "print('Test262:AsyncTestComplete'); print('Test262:AsyncTestFailure:x');",
                false,
            ),
            (
                "print('Test262:AsyncTestComplete'); print('Test262:AsyncTestComplete');",
                false,
            ),
            ("globalThis.completion = 1;", false),
        ] {
            let result = run(&json!({"async":true, "source":source, "harness":[]})).unwrap();
            assert_eq!(result["status"], "normal", "{source}: {result}");
            assert_eq!(result["asyncComplete"], expected, "{source}: {result}");
        }
        assert_eq!(
            run(&json!({"async":true, "harness":["print('Test262:AsyncTestComplete');"], "source":"0;"}))
                .unwrap_err()["status"],
            "harness-error"
        );
    }

    #[test]
    fn string_iterators_require_explicit_profile_selection() {
        let mut request = json!({
            "async": true,
            "harness": ["let iter = 'x'[Symbol.iterator]();"],
            "source": "if (iter.next().value === 'x') print('Test262:AsyncTestComplete');"
        });
        assert_eq!(run(&request).unwrap_err()["status"], "harness-error");
        request["scriptProfile"] = json!(8);
        assert_eq!(run(&request).unwrap_err()["status"], "harness-error");
        request["scriptProfile"] = json!(9);
        assert_eq!(
            run(&request),
            Ok(json!({"status":"normal","harnessEvaluated":1,"asyncComplete":true}))
        );
        request["scriptProfile"] = json!(0);
        assert_eq!(
            run(&request),
            Err(harness_error("unsupported Script profile"))
        );
    }

    #[test]
    fn regexp_manifest_requires_explicit_profile_43() {
        let mut request = json!({
            "harness": [],
            "source": "if (typeof RegExp !== 'function') throw 1;"
        });
        assert_eq!(run(&request).unwrap()["status"], "throw");
        request["scriptProfile"] = json!(42);
        assert_eq!(run(&request).unwrap()["status"], "throw");
        request["scriptProfile"] = json!(43);
        assert_eq!(run(&request).unwrap()["status"], "normal");
    }

    #[test]
    fn rest_binding_get_follows_the_primitive_wrapper_prototype() {
        let source = "for (const v of [42, true, Symbol.iterator]) {
            const {hasOwnProperty: f, ...rest} = v;
            if (f !== Object.prototype.hasOwnProperty || Object.getOwnPropertyNames(rest).length) throw 1;
        }";
        let request = json!({"scriptProfile":15,"harness":[],"source":source});
        assert_eq!(run(&request).unwrap()["status"], "normal");
        let previous = json!({"scriptProfile":14,"harness":[],"source":source});
        assert_eq!(run(&previous).unwrap()["status"], "throw");
    }

    #[test]
    fn duplicate_object_prototype_setter_fails_before_harness() {
        let request = json!({
            "scriptProfile": 15,
            "harness": ["throw 42;"],
            "source": "if (false) { ({__proto__: null, ...{}, '__proto__': {}}); }"
        });
        assert_eq!(
            run(&request),
            Err(
                json!({"status":"throw", "phase":"parse", "type":"SyntaxError", "harnessEvaluated":0})
            )
        );
    }

    #[test]
    fn switch_case_block_early_errors_precede_harness() {
        for source in [
            "switch (0) { default: break; default: }",
            "switch (0) { case 0: let x; break; default: const x = 1; }",
            "switch (0) { case 0: let x; break; default: { var x; } }",
        ] {
            let request = json!({
                "scriptProfile": 22,
                "negativePhase": "parse",
                "harness": ["throw 42;"],
                "source": source,
            });
            assert_eq!(
                run(&request),
                Err(
                    json!({"status":"throw","phase":"parse","type":"SyntaxError","harnessEvaluated":0})
                ),
                "{source}"
            );
        }
    }

    #[test]
    fn switch_case_blocks_keep_separate_nested_scopes_and_runtime_errors() {
        let source = "
            let seen = 0;
            switch (1) {
                case 1:
                    let x = 3;
                    function inner() { var x = 4; return x; }
                    { let x = 5; seen += x; }
                    seen += x + inner();
                    var y = 1;
                default:
                    var y;
                    seen += y;
            }
            if (seen !== 13) throw 42;
        ";
        for profile in [8, 22] {
            let request =
                json!({"scriptProfile":profile,"harness":["let control = 1;"],"source":source});
            assert_eq!(
                run(&request),
                Ok(json!({"status":"normal","harnessEvaluated":1,"asyncComplete":false}))
            );
        }

        let request = json!({
            "scriptProfile":22,
            "harness":["let x = 1;"],
            "source":"switch (x) { case x: break; default: let x; }"
        });
        assert_eq!(
            run(&request),
            Ok(
                json!({"status":"throw","phase":"runtime","type":"ReferenceError","harnessEvaluated":1})
            )
        );
    }

    #[test]
    fn reflection_profile_drains_async_work_and_reopens_for_in_frames() {
        let request = json!({
            "scriptProfile": 12,
            "async": true,
            "harness": ["let obj = {a: 0, b: 0};"],
            "source": "async function visit() { let s = ''; await 0; for (const key in obj) { await 0; s += key; } return s; } visit().then(function(s) { if (s === Object.getOwnPropertyNames(obj).join('')) print('Test262:AsyncTestComplete'); });"
        });
        assert_eq!(
            run(&request),
            Ok(json!({"status":"normal","harnessEvaluated":1,"asyncComplete":true}))
        );
    }

    #[test]
    fn profile_eleven_enumerates_keys_through_the_official_adapter() {
        let mut request = json!({
            "scriptProfile": 11,
            "harness": ["let input = {a: 0, b: 0};"],
            "source": "let keys = ''; for (const key in input) keys += key; if (keys !== 'ab') throw 1;"
        });
        assert_eq!(
            run(&request),
            Ok(json!({"status":"normal","harnessEvaluated":1,"asyncComplete":false}))
        );
        request["source"] = json!("for (let a = 1 in {}) {}");
        let parse = run(&request).unwrap_err();
        assert_eq!(parse["phase"], "parse");
        assert_eq!(parse["harnessEvaluated"], 0);
    }

    #[test]
    fn profile_ten_runs_cleanup_before_reporting_completion() {
        let request = json!({
            "scriptProfile": 10,
            "async": true,
            "harness": ["let trace = '';"],
            "source": "Promise.reject(7).finally(() => { trace += 'f'; }).catch(e => { if (e === 7 && trace === 'f') print('Test262:AsyncTestComplete'); });"
        });
        assert_eq!(
            run(&request),
            Ok(json!({"status":"normal","harnessEvaluated":1,"asyncComplete":true}))
        );
    }

    #[test]
    fn promise_jobs_drain_before_the_next_script() {
        assert_eq!(
            run(&json!({
                "harness": [
                    "let observed = 0; new Promise(function (resolve) { resolve(7); }).then(function (value) { observed = value; });",
                    "if (observed !== 7) { throw new RangeError('reaction did not run'); } observed = observed + 1;"
                ],
                "source": "if (observed !== 8) { throw new RangeError('harness did not run'); }"
            })),
            Ok(json!({"status":"normal","harnessEvaluated":2,"asyncComplete":false}))
        );
    }

    #[test]
    fn runtime_throw_identifies_intrinsic_error_instances() {
        for (source, kind) in [
            ("throw new RangeError('guest');", "RangeError"),
            ("let x; x.missing;", "TypeError"),
            (
                "let error = new RangeError(); error.constructor = TypeError;",
                "TypeError",
            ),
        ] {
            assert_eq!(
                run(&json!({"source":source,"harness":[]})),
                Ok(runtime_throw(Some(kind), 0)),
                "{source}"
            );
        }
        for source in [
            "throw 'TypeError';",
            "throw {name: 'TypeError', constructor: TypeError};",
            "throw TypeError.prototype;",
            "let error = new TypeError(); Object.defineProperty(error, 'constructor', {value: RangeError}); throw error;",
        ] {
            assert_eq!(
                run(&json!({"source":source,"harness":[]})),
                Ok(runtime_throw(None, 0)),
                "{source}"
            );
        }
    }

    #[test]
    fn runtime_throw_remains_observable_after_promise_jobs_drain() {
        let store = MemoryStore::new();
        let mut group = store.begin(None).unwrap();
        create_binding_pattern_compartment(&mut group, COMPARTMENT, &[]).unwrap();
        let profile = ScriptProfile::BindingPatterns;
        let throwing = "
            let observed = 0;
            let p = new Promise(function (resolve) { resolve(7); });
            p.then(function (value) { observed = value; });
            throw new SyntaxError('guest');
        ";
        assert_eq!(
            execute(
                &mut group,
                throwing,
                &compile(throwing, profile).unwrap(),
                0,
                profile,
                SCRIPT_FUEL
            ),
            Ok(runtime_throw(Some("SyntaxError"), 0))
        );
        let checking = "if (observed !== 7) { throw new RangeError('reaction did not run'); }";
        assert_eq!(
            execute(
                &mut group,
                checking,
                &compile(checking, profile).unwrap(),
                0,
                profile,
                SCRIPT_FUEL
            ),
            Ok(json!({"status":"normal","harnessEvaluated":0,"asyncComplete":false}))
        );
    }

    #[test]
    fn parse_negative_stops_before_execution() {
        let harness = ["mustNotExecute()"];
        assert_eq!(
            run(&json!({
                "harness":harness,"source":"'use strict'; delete x;","negativePhase":"parse"
            })),
            Err(json!({
                "status":"throw","phase":"parse","type":"SyntaxError","harnessEvaluated":0
            }))
        );
        assert_eq!(
            run(&json!({
                "harness":harness,"source":"mustNotExecute();","negativePhase":"parse"
            })),
            Ok(json!({"status":"normal","phase":"parse","harnessEvaluated":0}))
        );
        assert_eq!(
            run(&json!({
                "harness":harness,"source":"const { x } = { x: 1 };","negativePhase":"parse"
            })),
            Ok(json!({"status":"normal","phase":"parse","harnessEvaluated":0}))
        );
        assert_eq!(
            run(&json!({
                "harness":harness,"source":"({ x } = { x: 1 });","negativePhase":"parse"
            })),
            Err(json!({"status":"unimplemented"}))
        );
    }

    #[test]
    fn arrow_early_errors_require_a_recognized_arrow_head() {
        for source in ["(x, x) => x;", "async (eval) => 1;"] {
            assert_eq!(
                run(
                    &json!({"harness":["mustNotExecute()"],"source":source,"negativePhase":"parse"})
                ),
                Err(
                    json!({"status":"throw","phase":"parse","type":"SyntaxError","harnessEvaluated":0})
                )
            );
        }
        for source in ["(x = 2) => x;", "({x}) => x;"] {
            assert_eq!(
                run(
                    &json!({"harness":["mustNotExecute()"],"source":source,"negativePhase":"parse"})
                ),
                Ok(json!({"status":"normal","phase":"parse","harnessEvaluated":0}))
            );
        }
        assert_eq!(
            run(&json!({"harness":[],"source":"async(x, x);","negativePhase":"parse"})),
            Ok(json!({"status":"normal","phase":"parse","harnessEvaluated":0}))
        );
    }

    #[test]
    fn coalescing_reports_only_proved_errors_before_running_the_harness() {
        let parse = |profile, source| {
            run(&json!({
                "scriptProfile":profile, "source":source,
                "harness":["mustNotExecute()"], "negativePhase":"parse",
            }))
        };
        let syntax = Err(json!({
            "status":"throw","phase":"parse","type":"SyntaxError","harnessEvaluated":0
        }));
        for source in [
            "a ?? b && c",
            "a ?? b || c",
            "a && b ?? c",
            "a || b ?? c",
            "x ?? y = 1",
            "(1 ?? 2) = 1",
            "(a ?? b)++",
            "--(a ?? b)",
            "function f() { return a ?? async x => x; }",
        ] {
            assert_eq!(parse(20, source), syntax, "{source}");
        }
        for source in [
            "a ?? (b && c)",
            "(a || b) ?? c",
            "(a ?? b).x = 1",
            "a ?? b++",
            "a ?? (async x => x)",
            "a ?? async\nx => x",
        ] {
            assert_eq!(
                parse(20, source),
                Ok(json!({"status":"normal","phase":"parse","harnessEvaluated":0})),
                "{source}"
            );
        }
        for (profile, source) in [
            (19, "a ?? b && c"),
            (20, "a ?? b | c"),
            (20, "a ?? b?.c"),
            (20, "a ??= b"),
            (20, "a ?? /validButUnsupported/"),
        ] {
            assert_eq!(
                parse(profile, source),
                Err(json!({"status":"unimplemented"})),
                "{source}"
            );
        }
    }

    #[test]
    fn exponentiation_reports_only_proved_errors_before_running_the_harness() {
        let parse = |profile, source| {
            run(&json!({
                "scriptProfile":profile, "source":source,
                "harness":["mustNotExecute()"], "negativePhase":"parse",
            }))
        };
        let syntax = Err(json!({
            "status":"throw","phase":"parse","type":"SyntaxError","harnessEvaluated":0
        }));
        for source in [
            "-2 ** 2",
            "~x ** y",
            "x ** y = 1",
            "(x ** y) = 1",
            "(x ** y)++",
            "f() **= 2",
        ] {
            assert_eq!(parse(21, source), syntax, "{source}");
        }
        for source in ["(-2) ** 2", "2 ** -2", "o[k] **= 2", "Math.pow(2, 3)"] {
            assert_eq!(
                parse(21, source),
                Ok(json!({"status":"normal","phase":"parse","harnessEvaluated":0})),
                "{source}"
            );
        }
        for (profile, source) in [(20, "-2 ** 2"), (21, "1n ** 2n"), (21, "~x")] {
            assert_eq!(
                parse(profile, source),
                Err(json!({"status":"unimplemented"})),
                "{source}"
            );
        }
        assert_eq!(
            run(&json!({
                "scriptProfile":21,"harness":[],
                "source":"if (Math.pow(2, 3) !== 8) throw 0;",
            })),
            Ok(json!({"status":"normal","harnessEvaluated":0,"asyncComplete":false}))
        );
    }

    #[test]
    fn bitwise_reports_only_proved_errors_before_running_the_harness() {
        let parse = |profile, source| {
            run(&json!({
                "scriptProfile":profile, "source":source,
                "harness":["mustNotExecute()"], "negativePhase":"parse",
            }))
        };
        let syntax = Err(json!({
            "status":"throw","phase":"parse","type":"SyntaxError","harnessEvaluated":0
        }));
        for source in [
            "~x = 1",
            "(x & y)++",
            "x >>> y = 1",
            "eval |= 1",
            "f() ^= 1",
            "x ?? y | z && w",
            "~x ** y",
        ] {
            assert_eq!(parse(22, source), syntax, "{source}");
        }
        for source in [
            "x ?? y | z",
            "x ?? y << z",
            "(~x) ** y",
            "x ** ~y",
            "o[k] >>>= 2",
        ] {
            assert_eq!(
                parse(22, source),
                Ok(json!({"status":"normal","phase":"parse","harnessEvaluated":0})),
                "{source}"
            );
        }
        for (profile, source) in [(21, "x | y"), (22, "1n | 2n"), (22, "o.#x |= 1")] {
            assert_eq!(
                parse(profile, source),
                Err(json!({"status":"unimplemented"})),
                "{source}"
            );
        }
        assert_eq!(
            run(&json!({
                "scriptProfile":22,"harness":[],
                "source":"let x = -1; if ((x >>>= 0) !== 4294967295) throw 0;",
            })),
            Ok(json!({"status":"normal","harnessEvaluated":0,"asyncComplete":false}))
        );
    }

    #[test]
    fn unsupported_execution_does_not_produce_a_guest_throw() {
        assert_eq!(
            run(&json!({
                "harness":[],"source":"Object.create(null, {});",
                "negativePhase":"runtime"
            })),
            Ok(json!({"status":"unimplemented"}))
        );
    }

    #[test]
    fn harness_traps_and_fuel_exhaustion_are_harness_failures() {
        assert_eq!(
            run(&json!({
                "harness":["missing()"],"source":"1","negativePhase":"runtime"
            }))
            .unwrap_err()["status"],
            "harness-error"
        );
        assert_eq!(
            run(&json!({
                "harness":[],"source":"while (true) {}","negativePhase":"runtime"
            })),
            Err(harness_error("fuel exhausted"))
        );
    }

    fn parse_return_context_source(profile: u32, source: &str) -> Result<Value, Value> {
        run(&json!({
            "scriptProfile": profile,
            "source": source,
            "negativePhase": "parse",
            "harness": ["throw 42;"],
        }))
    }

    #[test]
    fn strict_return_context_is_inherited_and_restored() {
        let syntax =
            json!({"status":"throw","phase":"parse","type":"SyntaxError","harnessEvaluated":0});
        for source in [
            "return",
            "'use strict'; return;",
            "if (false) return 1;",
            "outer: { return; }",
            "while (false) return;",
            "switch (0) { case 1: return; }",
            "try {} finally { return; }",
            "function f() { return 1; } return;",
            "function f() { class C { static { if (false) return; } } }",
            "class C { static { (() => { return 1; })(); return; } }",
        ] {
            assert_eq!(
                parse_return_context_source(63, source),
                Err(syntax.clone()),
                "{source}"
            );
        }

        let normal = json!({"status":"normal","phase":"parse","harnessEvaluated":0});
        for source in [
            "function f() { class C { static { function g() { return 1; } g(); } } return 2; }",
            "function f() { outer: { try { while (true) { switch (1) { case 1: return 2; } } } finally {} } }",
            "(function () { return; }); function* g() { return 1; } async function a() { return 2; } async function* ag() { return 3; }",
            "(() => { return 1; }); (async () => { return 2; });",
            "({ return() { return 1; }, get x() { return 2; }, set x(v) { return; }, *g() { return 3; }, async a() { return 4; }, async *ag() { return 5; } });",
            "class C { constructor() { return; } #m() { return 1; } m() { return this.#m(); } static m() { return 2; } field = () => { return 3; }; }",
        ] {
            assert_eq!(
                parse_return_context_source(63, source),
                Ok(normal.clone()),
                "{source}"
            );
        }
    }

    #[test]
    fn strict_return_context_requires_the_statement_keyword() {
        let normal = json!({"status":"normal","phase":"parse","harnessEvaluated":0});
        for source in [
            r#"/* return; */ "return"; /return/.test("return"); `return`;"#,
            r"({return: 1}).return; ({r\u0065turn: 1}).return;",
        ] {
            assert_eq!(
                parse_return_context_source(63, source),
                Ok(normal.clone()),
                "{source}"
            );
        }
        let unimplemented = json!({"status":"unimplemented"});
        for source in ["function f() { return: 1; }", r"r\u0065turn;"] {
            // These sources fail through the existing expression or reserved-word rules.
            assert_eq!(
                parse_return_context_source(63, source),
                parse_return_context_source(62, source),
                "{source}"
            );
            assert_eq!(
                parse_return_context_source(62, source),
                Err(unimplemented.clone()),
                "{source}"
            );
        }
    }

    #[test]
    fn strict_return_context_preserves_the_first_parse_outcome() {
        let syntax =
            json!({"status":"throw","phase":"parse","type":"SyntaxError","harnessEvaluated":0});
        let unimplemented = json!({"status":"unimplemented"});
        for source in ["return;", "return import('x');"] {
            assert_eq!(
                parse_return_context_source(63, source),
                Err(syntax.clone()),
                "{source}"
            );
            assert_eq!(
                parse_return_context_source(62, source),
                Err(unimplemented.clone()),
                "{source}"
            );
        }
        for profile in [62, 63] {
            assert_eq!(
                parse_return_context_source(profile, "import('x'); return;"),
                Err(unimplemented.clone()),
                "profile {profile}"
            );
        }

        let source = "return 'unterminated";
        for profile in [62, 63] {
            assert_eq!(
                parse_return_context_source(profile, source),
                Err(syntax.clone())
            );
        }
        assert!(matches!(
            compile_artifact_for_profile(source, ScriptProfile::ObjectEnumeration63),
            Err(ProgramError::Compile(CompileError::ReturnContextSyntax))
        ));
        assert!(matches!(
            compile_artifact_for_profile(source, ScriptProfile::Proxy62),
            Err(ProgramError::Compile(CompileError::StringLiteralSyntax))
        ));
    }

    #[test]
    fn strict_return_asi_preserves_function_completion() {
        let source = "function f() { return\n1; }
            function g() { return/*\n*/1; }
            function h() { return/*same line*/1 }
            if (!(f() === undefined && g() === undefined && h() === 1)) throw 0;";
        assert_eq!(
            parse_return_context_source(63, source),
            Ok(json!({"status":"normal","phase":"parse","harnessEvaluated":0}))
        );
        assert_eq!(
            run(&json!({"scriptProfile":63,"source":source,"harness":[]})),
            Ok(json!({"status":"normal","harnessEvaluated":0,"asyncComplete":false}))
        );
    }
}
