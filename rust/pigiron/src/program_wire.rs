//! Portable AOT compiler output, structural verification and persistent compartment grants.
//! See spec/registries/script-wire.md.
#[cfg(test)]
mod object_method_header_tests {
    use super::*;

    #[test]
    fn method_flags_preserve_accessor_arity_and_exclude_ambiguous_homes() {
        for (flags, count, rest, expected) in [
            (METHOD_FLAG, 3, true, (Some(MethodKind::Ordinary), false)),
            (
                METHOD_FLAG | ASYNC_FLAG,
                0,
                false,
                (Some(MethodKind::Ordinary), false),
            ),
            (
                METHOD_FLAG | 128,
                0,
                false,
                (Some(MethodKind::Getter), false),
            ),
            (
                METHOD_FLAG | 256 | FORMALS_FLAG | EXPRESSIONS_FLAG,
                1,
                false,
                (Some(MethodKind::Setter), false),
            ),
            (ARROW_FLAG | INHERITS_HOME_FLAG, 0, false, (None, true)),
        ] {
            assert_eq!(decode_method_flags(flags, count, rest), Ok(expected));
        }
        for (flags, count, rest) in [
            (METHOD_FLAG | ARROW_FLAG, 0, false),
            (METHOD_FLAG | SELF_FLAG, 0, false),
            (METHOD_FLAG | INHERITS_HOME_FLAG, 0, false),
            (METHOD_FLAG | ACCESSOR_FLAGS, 0, false),
            (METHOD_FLAG | 128, 1, false),
            (METHOD_FLAG | 128 | ASYNC_FLAG, 0, false),
            (METHOD_FLAG | 256, 0, false),
            (METHOD_FLAG | 256, 1, true),
            (128, 0, false),
            (INHERITS_HOME_FLAG, 0, false),
        ] {
            assert_eq!(
                decode_method_flags(flags, count, rest),
                Err(WireError::Format)
            );
        }
    }

    #[test]
    fn creation_edges_validate_every_target_and_required_lexical_home() {
        let program = compile_script_for_profile(
            "({ m() { return () => super.x; } }); let f = () => {}; (() => {});",
            ScriptProfile::ObjectMethods,
        )
        .unwrap();
        let entries = program.functions();
        assert_eq!(entries.len(), 4);
        assert_eq!(
            verify_creation_edges(
                &[Op::ObjectLiteralMethod(1), Op::ObjectLiteralMakeNamed(4)],
                entries,
                false
            ),
            Ok(())
        );
        assert_eq!(
            verify_creation_edges(&[Op::MakeFunction(2)], entries, true),
            Ok(())
        );
        for invalid in [
            Op::MakeFunction(1),
            Op::MakeFunction(2),
            Op::ObjectLiteralMakeNamed(2),
            Op::ObjectLiteralMakeNamed(3),
            Op::ObjectLiteralMakeNamed(1),
            Op::ObjectLiteralMethod(4),
            Op::ObjectLiteralMethod(0),
            Op::ObjectLiteralMethod(5),
        ] {
            assert_eq!(
                verify_creation_edges(&[Op::ReturnFunction, invalid], entries, false),
                Err(WireError::Format)
            );
        }
    }
}

#[cfg(test)]
mod assignment_pattern_tests;
#[cfg(test)]
mod async_generator_tests;
#[cfg(test)]
mod async_iteration_tests;
#[cfg(test)]
mod binding_pattern_tests;
#[cfg(test)]
mod bitwise_tests;
#[cfg(test)]
mod boxed_scalar_tests;
mod class_elements;
#[cfg(test)]
mod class_elements_tests;
#[cfg(test)]
mod classes32_tests;
#[cfg(test)]
mod coalescing_tests;
mod derived_arrows;
#[cfg(test)]
mod derived_classes_tests;
#[cfg(test)]
mod durable_set_tests;
#[cfg(test)]
mod exponentiation_tests;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod finalization_cleanup_tests;
mod flow;
#[cfg(test)]
mod for_in_tests;
#[cfg(test)]
mod generator_tests;
mod instructions;
#[cfg(test)]
mod named_async_function_tests;
#[cfg(test)]
mod new_target_tests;
#[cfg(test)]
mod object_literal_tests;
#[cfg(test)]
mod object_method_role_tests;
mod private_class_elements;
#[cfg(test)]
mod private_class_elements_tests;
mod protected_flow;
mod protection;
#[cfg(test)]
mod spread_tests;
#[cfg(test)]
mod template_literal_tests;

use crate::artifact::sha256;
pub use crate::compiler::ScriptProfile;
use crate::compiler::{
    compile_script_for_profile, strict_binding_name, strict_reference_name, BindingMode,
    ClassElementIndexes, ClassRole, CompileError, DerivedArrowSite, FormalLayout, Function,
    MethodKind, Op, ScriptProgram, SuspensionMap,
};
use crate::store::{
    incompatible_format, problem, Change, PointKey, Space, StoreError, StoreErrorKind, StoreGroup,
    AGGREGATE_ERROR_FORMAT, ARGUMENTS_OBJECT_FORMAT, ARRAY_CALLBACK_METHODS_FORMAT,
    ARRAY_METHODS_FORMAT, ARRAY_PROTOTYPE_TO_STRING_FORMAT, ARRAY_REDUCTION_FORMAT,
    ASSIGNMENT_PATTERNS_FORMAT, ASYNC_FORMAT, ASYNC_GENERATORS_FORMAT, ASYNC_ITERATION_FORMAT,
    BASE_CLASSES_FORMAT, BIGINT_ARITHMETIC_FORMAT, BIGINT_COMPARISONS_FORMAT,
    BIGINT_OBJECTS_FORMAT, BIGINT_OPERATORS_FORMAT, BIGINT_PRIMITIVE_FORMAT, BINDINGS_FORMAT,
    BINDING_PATTERNS_FORMAT, BITWISE_FORMAT, BOUND_FUNCTIONS_FORMAT, BOXED_SCALARS_FORMAT,
    COALESCING_FORMAT, DERIVED_CLASSES_FORMAT, DURABLE_SET_FORMAT, EXACT_MATH_FORMAT,
    EXCEPTION_FORMAT, EXPONENTIATION_FORMAT, FORMAT, FOR_IN_FORMAT, GENERATORS_FORMAT,
    GUEST_SYMBOLS_FORMAT, ITERATORS_FORMAT, JSON_FORMAT, LARGE_BYTE_VIEWS_FORMAT,
    MAP_ITERATION_FORMAT, NAMED_ASYNC_FUNCTIONS_FORMAT, NATIVE_ERRORS_FORMAT, NEW_TARGET_FORMAT,
    OBJECT_DESCRIPTORS_FORMAT, OBJECT_METHODS_FORMAT, OBJECT_REST_SPREAD_FORMAT,
    OPTIONAL_CHAINS_AND_LOGICAL_ASSIGNMENT_FORMAT, PRIVATE_CLASS_ELEMENTS_FORMAT,
    PROMISE_COMBINATORS_FORMAT, PROMISE_FORMAT, PROMISE_METHODS_FORMAT, PROXY_FORMAT,
    PUBLIC_CLASS_ELEMENTS_FORMAT, REFLECTION_KEYS_FORMAT, REFLECT_CALL_FORMAT, REGEXP_FORMAT,
    REGEXP_LOOKAHEAD_FORMAT, REGEXP_PROPERTIES_FORMAT, SET_COMPOSITION_FORMAT, SPREAD_FORMAT,
    STRING_CHAR_CODE_AT_FORMAT, STRING_CODE_UNITS_FORMAT, STRING_FROM_CODE_POINT_FORMAT,
    STRING_ITERATORS_FORMAT, TEMPLATE_LITERALS_FORMAT, TYPED_ARRAY_SET_FORMAT,
    UINT8ARRAY_ITERATION_FORMAT,
};
use derived_arrows::verify_derived_arrows;
#[cfg(test)]
use instructions::decode_code;
use instructions::{collect_constants, encode_code};
use std::collections::BTreeMap;

pub(crate) const MAX_BYTES: usize = 1 << 20;
const MAX_OPS: usize = 65536;
const MAX_CONSTANTS: usize = 8192;
const MAGIC: &[u8] = b"PIGIRON\0";
const CORE_HEADER: [u8; 12] = [1, 0, 1, 0, 1, 0, 0, 0, 1, 0, 0, 0];
const PROMISE_HEADER: [u8; 12] = [1, 0, 2, 0, 1, 0, 0, 0, 3, 0, 0, 0];
const ASYNC_HEADER: [u8; 12] = [1, 0, 3, 0, 1, 0, 0, 0, 7, 0, 0, 0];
const EXCEPTION_HEADER: [u8; 12] = [1, 0, 4, 0, 1, 0, 0, 0, 15, 0, 0, 0];
const BINDINGS_HEADER: [u8; 12] = [1, 0, 5, 0, 1, 0, 0, 0, 31, 0, 0, 0];
const ITERATORS_HEADER: [u8; 12] = [1, 0, 6, 0, 1, 0, 0, 0, 63, 0, 0, 0];
const MAP_ITERATION_HEADER: [u8; 12] = [1, 0, 7, 0, 1, 0, 0, 0, 127, 0, 0, 0];
const BINDING_PATTERNS_HEADER: [u8; 12] = [1, 0, 8, 0, 1, 0, 0, 0, 255, 0, 0, 0];
const STRING_ITERATORS_HEADER: [u8; 12] = [1, 0, 9, 0, 1, 0, 0, 0, 255, 1, 0, 0];
const PROMISE_METHODS_HEADER: [u8; 12] = [1, 0, 10, 0, 1, 0, 0, 0, 255, 3, 0, 0];
const BOUND_FUNCTIONS_HEADER: [u8; 12] = [1, 0, 13, 0, 1, 0, 0, 0, 255, 31, 0, 0];
const SPREAD_HEADER: [u8; 12] = [1, 0, 14, 0, 1, 0, 0, 0, 255, 63, 0, 0];
const COALESCING_HEADER: [u8; 12] = [1, 0, 20, 0, 1, 0, 0, 0, 255, 255, 15, 0];
const EXPONENTIATION_HEADER: [u8; 12] = [1, 0, 21, 0, 1, 0, 0, 0, 255, 255, 31, 0];
const BITWISE_HEADER: [u8; 12] = [1, 0, 22, 0, 1, 0, 0, 0, 255, 255, 63, 0];
const BOXED_SCALARS_HEADER: [u8; 12] = [1, 0, 23, 0, 1, 0, 0, 0, 255, 255, 127, 0];
const DURABLE_SET_HEADER: [u8; 12] = [1, 0, 24, 0, 1, 0, 0, 0, 255, 255, 255, 0];
const SET_COMPOSITION_HEADER: [u8; 12] = [1, 0, 25, 0, 1, 0, 0, 0, 255, 255, 255, 1];
const NATIVE_ERRORS_HEADER: [u8; 12] = [1, 0, 26, 0, 1, 0, 0, 0, 255, 255, 255, 3];
const AGGREGATE_ERROR_HEADER: [u8; 12] = [1, 0, 27, 0, 1, 0, 0, 0, 255, 255, 255, 7];
const GENERATORS_HEADER: [u8; 12] = [1, 0, 28, 0, 1, 0, 0, 0, 255, 255, 255, 15];
const PROMISE_COMBINATORS_HEADER: [u8; 12] = [1, 0, 29, 0, 1, 0, 0, 0, 255, 255, 255, 31];
const TEMPLATE_LITERALS_HEADER: [u8; 12] = [1, 0, 30, 0, 1, 0, 0, 0, 255, 255, 255, 63];
const UINT8ARRAY_ITERATION_HEADER: [u8; 12] = [1, 0, 31, 0, 1, 0, 0, 0, 255, 255, 255, 127];
const NEW_TARGET_HEADER: [u8; 12] = [2, 0, 33, 0, 1, 0, 0, 0, 0, 0, 0, 0];
const DERIVED_CLASSES_HEADER: [u8; 12] = [2, 0, 34, 0, 1, 0, 0, 0, 0, 0, 0, 0];
const REFLECT_CALL_HEADER: [u8; 12] = [2, 0, 35, 0, 1, 0, 0, 0, 0, 0, 0, 0];
const ARGUMENTS_OBJECT_HEADER: [u8; 12] = [2, 0, 36, 0, 1, 0, 0, 0, 0, 0, 0, 0];
const PUBLIC_CLASS_ELEMENTS_HEADER: [u8; 12] = [2, 0, 37, 0, 1, 0, 0, 0, 0, 0, 0, 0];
const PRIVATE_CLASS_ELEMENTS_HEADER: [u8; 12] = [2, 0, 38, 0, 1, 0, 0, 0, 0, 0, 0, 0];
const OPTIONAL_CHAINS_AND_LOGICAL_ASSIGNMENT_HEADER: [u8; 12] =
    [2, 0, 39, 0, 1, 0, 0, 0, 0, 0, 0, 0];
const ASYNC_ITERATION_HEADER: [u8; 12] = [2, 0, 40, 0, 1, 0, 0, 0, 0, 0, 0, 0];
const ASSIGNMENT_PATTERNS_HEADER: [u8; 12] = [2, 0, 42, 0, 1, 0, 0, 0, 0, 0, 0, 0];
const REGEXP_HEADER: [u8; 12] = [2, 0, 43, 0, 1, 0, 0, 0, 0, 0, 0, 0];
const REGEXP_LOOKAHEAD_HEADER: [u8; 12] = [2, 0, 44, 0, 1, 0, 0, 0, 0, 0, 0, 0];
const BIGINT_PRIMITIVE_HEADER: [u8; 12] = [2, 0, 46, 0, 1, 0, 0, 0, 0, 0, 0, 0];
const BIGINT_ARITHMETIC_HEADER: [u8; 12] = [2, 0, 47, 0, 1, 0, 0, 0, 0, 0, 0, 0];
// req: STRCCA-ABI-1
const STRING_CHAR_CODE_AT_HEADER: [u8; 12] = [2, 0, 48, 0, 1, 0, 0, 0, 0, 0, 0, 0];
// req: INTRINSIC-ARRCB-ID-1
const ARRAY_CALLBACK_METHODS_HEADER: [u8; 12] = [2, 0, 49, 0, 1, 0, 0, 0, 0, 0, 0, 0];
const LARGE_BYTE_VIEWS_HEADER: [u8; 12] = [2, 0, 50, 0, 1, 0, 0, 0, 0, 0, 0, 0];
const TYPED_ARRAY_SET_HEADER: [u8; 12] = [2, 0, 51, 0, 1, 0, 0, 0, 0, 0, 0, 0];
const NAMED_ASYNC_FUNCTIONS_HEADER: [u8; 12] = [2, 0, 52, 0, 1, 0, 0, 0, 0, 0, 0, 0];
const ARRAY_REDUCTION_HEADER: [u8; 12] = [2, 0, 53, 0, 1, 0, 0, 0, 0, 0, 0, 0];
const REGEXP_PROPERTIES_HEADER: [u8; 12] = [2, 0, 54, 0, 1, 0, 0, 0, 0, 0, 0, 0];
const STRING_FROM_CODE_POINT_HEADER: [u8; 12] = [2, 0, 55, 0, 1, 0, 0, 0, 0, 0, 0, 0];
const ARRAY_PROTOTYPE_TO_STRING_HEADER: [u8; 12] = [2, 0, 56, 0, 1, 0, 0, 0, 0, 0, 0, 0];
const BIGINT_OBJECTS_HEADER: [u8; 12] = [2, 0, 57, 0, 1, 0, 0, 0, 0, 0, 0, 0];
const BIGINT_COMPARISONS_HEADER: [u8; 12] = [2, 0, 58, 0, 1, 0, 0, 0, 0, 0, 0, 0];
const BIGINT_OPERATORS_HEADER: [u8; 12] = [2, 0, 59, 0, 1, 0, 0, 0, 0, 0, 0, 0];
const OBJECT_DESCRIPTORS_HEADER: [u8; 12] = [2, 0, 60, 0, 1, 0, 0, 0, 0, 0, 0, 0];
const JSON_HEADER: [u8; 12] = [2, 0, 61, 0, 1, 0, 0, 0, 0, 0, 0, 0];
const PROXY_HEADER: [u8; 12] = [2, 0, 62, 0, 1, 0, 0, 0, 0, 0, 0, 0];
const OBJECT_ENUMERATION_HEADER: [u8; 12] = [2, 0, 63, 0, 1, 0, 0, 0, 0, 0, 0, 0];
const REGEXP_MODIFIERS_HEADER: [u8; 12] = [2, 0, 64, 0, 1, 0, 0, 0, 0, 0, 0, 0];
const ARRAY_SEARCH_HEADER: [u8; 12] = [2, 0, 65, 0, 1, 0, 0, 0, 0, 0, 0, 0];
const NUMERIC_GLOBALS_HEADER: [u8; 12] = [2, 0, 66, 0, 1, 0, 0, 0, 0, 0, 0, 0];
const WEAK_COLLECTIONS_HEADER: [u8; 12] = [2, 0, 67, 0, 1, 0, 0, 0, 0, 0, 0, 0];
const FINALIZATION_REGISTRY_HEADER: [u8; 12] = [2, 0, 68, 0, 1, 0, 0, 0, 0, 0, 0, 0];
// req: CLEANUP69-TUPLE-1
const FINALIZATION_CLEANUP_HEADER: [u8; 12] = [2, 0, 69, 0, 1, 0, 0, 0, 0, 0, 0, 0];
const STRING_CODE_UNITS_HEADER: [u8; 12] = [2, 0, 45, 0, 1, 0, 0, 0, 0, 0, 0, 0];
const ASYNC_GENERATORS_HEADER: [u8; 12] = [2, 0, 41, 0, 1, 0, 0, 0, 0, 0, 0, 0];
const BASE_CLASSES_HEADER: [u8; 12] = [1, 0, 32, 0, 1, 0, 0, 0, 255, 255, 255, 255];
const GUEST_SYMBOLS_HEADER: [u8; 12] = [1, 0, 19, 0, 1, 0, 0, 0, 255, 255, 7, 0];
const ARRAY_METHODS_HEADER: [u8; 12] = [1, 0, 18, 0, 1, 0, 0, 0, 255, 255, 3, 0];
const EXACT_MATH_HEADER: [u8; 12] = [1, 0, 17, 0, 1, 0, 0, 0, 255, 255, 1, 0];
const OBJECT_METHODS_HEADER: [u8; 12] = [1, 0, 16, 0, 1, 0, 0, 0, 255, 255, 0, 0];
const OBJECT_REST_SPREAD_HEADER: [u8; 12] = [1, 0, 15, 0, 1, 0, 0, 0, 255, 127, 0, 0];
const REFLECTION_KEYS_HEADER: [u8; 12] = [1, 0, 12, 0, 1, 0, 0, 0, 255, 15, 0, 0];
const FOR_IN_HEADER: [u8; 12] = [1, 0, 11, 0, 1, 0, 0, 0, 255, 7, 0, 0];
const FORMALS_FLAG: u16 = 8;
const EXPRESSIONS_FLAG: u16 = 16;
const REST_FLAG: u16 = 32;
const ASYNC_FLAG: u16 = 1;
const SELF_FLAG: u16 = 2;
const ARROW_FLAG: u16 = 4;
const METHOD_FLAG: u16 = 1 << 6;
const ACCESSOR_SHIFT: u16 = 7;
const ACCESSOR_FLAGS: u16 = 3 << ACCESSOR_SHIFT;
const INHERITS_HOME_FLAG: u16 = 1 << 9;
const GENERATOR_FLAG: u16 = 1 << 10;

const EXPLICIT_CONSTRUCTOR_FLAG: u16 = 1 << 11;
const DEFAULT_CONSTRUCTOR_FLAG: u16 = 1 << 12;
const CLASS_MEMBER_FLAG: u16 = 1 << 13;
const NEW_TARGET_FLAG: u16 = 1 << 14;
const DERIVED_RECEIVER_FLAG: u16 = 1 << 15;
const CLASS_FLAGS: u16 = EXPLICIT_CONSTRUCTOR_FLAG | DEFAULT_CONSTRUCTOR_FLAG | CLASS_MEMBER_FLAG;
const DEFAULT_CONSTRUCTOR_BODY: [u8; 15] = [0x3e, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x10, 0x31];

fn is_explicit_constructor(role: Option<ClassRole>) -> bool {
    matches!(
        role,
        Some(ClassRole::ExplicitConstructor | ClassRole::ExplicitDerivedConstructor)
    )
}

fn is_default_constructor(role: Option<ClassRole>) -> bool {
    matches!(
        role,
        Some(ClassRole::DefaultConstructor | ClassRole::DefaultDerivedConstructor)
    )
}

fn class_flag(role: Option<ClassRole>) -> u16 {
    match role {
        None => 0,
        Some(ClassRole::ExplicitConstructor) => EXPLICIT_CONSTRUCTOR_FLAG,
        Some(ClassRole::DefaultConstructor) => DEFAULT_CONSTRUCTOR_FLAG,
        Some(ClassRole::Member) => CLASS_MEMBER_FLAG,
        Some(ClassRole::FieldInitializer | ClassRole::StaticBlock) => 0,
        Some(ClassRole::ExplicitDerivedConstructor) => {
            EXPLICIT_CONSTRUCTOR_FLAG | DERIVED_RECEIVER_FLAG
        }
        Some(ClassRole::DefaultDerivedConstructor) => {
            DEFAULT_CONSTRUCTOR_FLAG | DERIVED_RECEIVER_FLAG
        }
    }
}

fn decode_class_flags(flags: u16, has_name: bool) -> Result<Option<ClassRole>, WireError> {
    let derived = flags & DERIVED_RECEIVER_FLAG != 0;
    let role = match flags & CLASS_FLAGS {
        0 if !derived || flags & ARROW_FLAG != 0 => return Ok(None),
        EXPLICIT_CONSTRUCTOR_FLAG
            if flags
                & !(EXPLICIT_CONSTRUCTOR_FLAG
                    | FORMALS_FLAG
                    | EXPRESSIONS_FLAG
                    | REST_FLAG
                    | DERIVED_RECEIVER_FLAG)
                == 0 =>
        {
            if derived {
                ClassRole::ExplicitDerivedConstructor
            } else {
                ClassRole::ExplicitConstructor
            }
        }
        DEFAULT_CONSTRUCTOR_FLAG if flags & !DERIVED_RECEIVER_FLAG == DEFAULT_CONSTRUCTOR_FLAG => {
            if derived {
                ClassRole::DefaultDerivedConstructor
            } else {
                ClassRole::DefaultConstructor
            }
        }
        CLASS_MEMBER_FLAG if !derived && flags & METHOD_FLAG != 0 => ClassRole::Member,
        _ => return Err(WireError::Format),
    };
    if has_name {
        return Err(WireError::Format);
    }
    Ok(Some(role))
}

fn verify_class_references(program: &ScriptProgram) -> Result<(), WireError> {
    let mut used = std::collections::BTreeSet::new();
    let functions = program.functions();
    for ops in std::iter::once(program.ops()).chain(functions.iter().map(|f| f.ops.as_slice())) {
        for op in ops {
            let id = match op {
                Op::ClassBegin { constructor, .. } | Op::DerivedClassBegin { constructor, .. } => {
                    *constructor
                }
                Op::ClassMethod { function, .. } | Op::ClassPrivateMethod { function, .. } => {
                    *function
                }
                Op::ClassField {
                    initializer: Some(entry),
                    ..
                }
                | Op::ClassPrivateField {
                    initializer: Some(entry),
                    ..
                }
                | Op::ClassStaticBlock(entry) => *entry,
                _ => continue,
            };
            let role = id
                .checked_sub(1)
                .and_then(|i| functions.get(i as usize))
                .and_then(|f| f.class_role);
            let valid = match op {
                Op::ClassBegin { .. } => matches!(
                    role,
                    Some(ClassRole::ExplicitConstructor | ClassRole::DefaultConstructor)
                ),
                Op::DerivedClassBegin { .. } => {
                    program.profile().supports_derived_classes()
                        && matches!(
                            role,
                            Some(
                                ClassRole::ExplicitDerivedConstructor
                                    | ClassRole::DefaultDerivedConstructor
                            )
                        )
                }
                Op::ClassMethod { .. } | Op::ClassPrivateMethod { .. } => {
                    role == Some(ClassRole::Member)
                }
                Op::ClassField { .. } | Op::ClassPrivateField { .. } => {
                    role == Some(ClassRole::FieldInitializer)
                }
                Op::ClassStaticBlock(_) => role == Some(ClassRole::StaticBlock),
                _ => unreachable!(),
            };
            if !valid || !used.insert(id) {
                return Err(WireError::Format);
            }
        }
    }
    if used.len() != functions.iter().filter(|f| f.class_role.is_some()).count() {
        return Err(WireError::Format);
    }
    Ok(())
}

fn method_flags(method: Option<MethodKind>, inherits_home: bool) -> u16 {
    match method {
        Some(MethodKind::Ordinary) => METHOD_FLAG,
        Some(MethodKind::Getter) => METHOD_FLAG | (1 << ACCESSOR_SHIFT),
        Some(MethodKind::Setter) => METHOD_FLAG | (2 << ACCESSOR_SHIFT),
        None if inherits_home => INHERITS_HOME_FLAG,
        None => 0,
    }
}

fn verify_generator_flags(profile: ScriptProfile, flags: u16) -> Result<(), WireError> {
    if flags & GENERATOR_FLAG == 0 {
        return Ok(());
    }
    let async_generator = flags & ASYNC_FLAG != 0;
    if flags & (ARROW_FLAG | ACCESSOR_FLAGS | INHERITS_HOME_FLAG) != 0
        || async_generator
            && (!profile.supports_async_generators()
                || flags
                    & (EXPLICIT_CONSTRUCTOR_FLAG
                        | DEFAULT_CONSTRUCTOR_FLAG
                        | DERIVED_RECEIVER_FLAG)
                    != 0)
    {
        return Err(WireError::Format);
    }
    Ok(())
}

fn decode_method_flags(
    flags: u16,
    syntactic_count: usize,
    has_rest: bool,
) -> Result<(Option<MethodKind>, bool), WireError> {
    let inherits_home = flags & INHERITS_HOME_FLAG != 0;
    let subtype = flags & ACCESSOR_FLAGS;
    let method = if flags & METHOD_FLAG != 0 {
        if flags & (ARROW_FLAG | SELF_FLAG | INHERITS_HOME_FLAG) != 0 {
            return Err(WireError::Format);
        }
        let accessor = flags & ASYNC_FLAG == 0 && !has_rest;
        Some(match subtype >> ACCESSOR_SHIFT {
            0 => MethodKind::Ordinary,
            1 if accessor && syntactic_count == 0 => MethodKind::Getter,
            2 if accessor && syntactic_count == 1 => MethodKind::Setter,
            _ => return Err(WireError::Format),
        })
    } else {
        if subtype != 0 || inherits_home && flags & ARROW_FLAG == 0 {
            return Err(WireError::Format);
        }
        None
    };
    Ok((method, inherits_home))
}

fn verify_creation_edges(
    ops: &[Op],
    functions: &[Function],
    has_home: bool,
) -> Result<(), WireError> {
    for op in ops {
        let index = match op {
            Op::MakeFunction(index)
            | Op::ObjectLiteralMakeNamed(index)
            | Op::ClassFieldMakeNamed(index)
            | Op::ObjectLiteralMethod(index) => *index,
            _ => continue,
        };
        let target = index
            .checked_sub(1)
            .and_then(|i| functions.get(i as usize))
            .ok_or(WireError::Format)?;
        if target.class_role.is_some()
            || target.inherits_home && !has_home
            || match op {
                Op::MakeFunction(_) => target.method.is_some(),
                Op::ObjectLiteralMakeNamed(_) | Op::ClassFieldMakeNamed(_) => {
                    target.method.is_some() || target.has_self_binding || !target.name.is_empty()
                }
                Op::ObjectLiteralMethod(_) => target.method.is_none(),
                _ => unreachable!(),
            }
        {
            return Err(WireError::Format);
        }
    }
    Ok(())
}

pub(crate) fn execution_profile(group: &mut impl StoreGroup) -> Result<ScriptProfile, StoreError> {
    if crate::store::consumer_format(group.checkpoint_format()).is_some()
        && group.consumer_lineage().is_none()
    {
        return Err(problem(
            StoreErrorKind::UnsupportedFormat,
            "consumer lineage has not been verified for this group",
        ));
    }
    execution_profile_for_format(group.checkpoint_format()).ok_or_else(|| {
        problem(
            StoreErrorKind::UnsupportedFormat,
            "unknown Script checkpoint profile",
        )
    })
}

// Native cleanup has its own admission gate. Keep it out of the shared
// profile map used by transfer and ordinary provisioning.
pub(crate) fn execution_profile_for_format(format: &str) -> Option<ScriptProfile> {
    #[cfg(all(
        any(test, feature = "native-finalization"),
        feature = "gc-queries",
        not(target_arch = "wasm32")
    ))]
    if format == crate::store::FINALIZATION_CLEANUP_FORMAT {
        return Some(ScriptProfile::FinalizationRegistry69);
    }
    profile_for_format(format)
}

pub(crate) fn profile_for_format(format: &str) -> Option<ScriptProfile> {
    let format = crate::store::consumer_format(format).map_or(format, |tuple| tuple.base);
    Some(match format {
        FORMAT => ScriptProfile::Core,
        PROMISE_FORMAT => ScriptProfile::Promise,
        ASYNC_FORMAT => ScriptProfile::Async,
        EXCEPTION_FORMAT => ScriptProfile::Exception,
        BINDINGS_FORMAT => ScriptProfile::Bindings,
        ITERATORS_FORMAT => ScriptProfile::Iterators,
        MAP_ITERATION_FORMAT => ScriptProfile::MapIteration,
        FOR_IN_FORMAT => ScriptProfile::ForIn,
        BOUND_FUNCTIONS_FORMAT => ScriptProfile::BoundFunctions,
        SPREAD_FORMAT => ScriptProfile::IterableSpread,
        ARRAY_METHODS_FORMAT => ScriptProfile::ArrayMethods,
        GUEST_SYMBOLS_FORMAT => ScriptProfile::GuestSymbols,
        COALESCING_FORMAT => ScriptProfile::Coalescing,
        EXPONENTIATION_FORMAT => ScriptProfile::Exponentiation,
        BITWISE_FORMAT => ScriptProfile::Bitwise,
        BOXED_SCALARS_FORMAT => ScriptProfile::BoxedScalars,
        DURABLE_SET_FORMAT => ScriptProfile::DurableSet,
        SET_COMPOSITION_FORMAT => ScriptProfile::SetComposition,
        NATIVE_ERRORS_FORMAT => ScriptProfile::NativeErrors,
        AGGREGATE_ERROR_FORMAT => ScriptProfile::AggregateError,
        GENERATORS_FORMAT => ScriptProfile::Generators,
        PROMISE_COMBINATORS_FORMAT => ScriptProfile::PromiseCombinators,
        TEMPLATE_LITERALS_FORMAT => ScriptProfile::TemplateLiterals,
        UINT8ARRAY_ITERATION_FORMAT => ScriptProfile::Uint8ArrayIteration,
        EXACT_MATH_FORMAT => ScriptProfile::ExactMath,
        OBJECT_METHODS_FORMAT => ScriptProfile::ObjectMethods,
        OBJECT_REST_SPREAD_FORMAT => ScriptProfile::ObjectRestSpread,
        REFLECTION_KEYS_FORMAT => ScriptProfile::ReflectionKeys,
        PROMISE_METHODS_FORMAT => ScriptProfile::PromiseMethods,
        STRING_ITERATORS_FORMAT => ScriptProfile::StringIterators,
        BASE_CLASSES_FORMAT => ScriptProfile::BaseClasses,
        NEW_TARGET_FORMAT => ScriptProfile::NewTarget,
        DERIVED_CLASSES_FORMAT => ScriptProfile::DerivedClasses,
        REFLECT_CALL_FORMAT => ScriptProfile::ReflectCall,
        ARGUMENTS_OBJECT_FORMAT => ScriptProfile::ArgumentsObject,
        PUBLIC_CLASS_ELEMENTS_FORMAT => ScriptProfile::PublicClassElements,
        PRIVATE_CLASS_ELEMENTS_FORMAT => ScriptProfile::PrivateClassElements,
        OPTIONAL_CHAINS_AND_LOGICAL_ASSIGNMENT_FORMAT => {
            ScriptProfile::OptionalChainsAndLogicalAssignment
        }
        ASYNC_ITERATION_FORMAT => ScriptProfile::AsyncIteration,
        ASYNC_GENERATORS_FORMAT => ScriptProfile::AsyncGenerators,
        ASSIGNMENT_PATTERNS_FORMAT => ScriptProfile::AssignmentPatterns,
        REGEXP_FORMAT => ScriptProfile::RegExp43,
        REGEXP_LOOKAHEAD_FORMAT => ScriptProfile::RegExpLookahead44,
        STRING_CODE_UNITS_FORMAT => ScriptProfile::StringCodeUnits45,
        BIGINT_PRIMITIVE_FORMAT => ScriptProfile::BigIntPrimitive46,
        BIGINT_ARITHMETIC_FORMAT => ScriptProfile::BigIntArithmetic47,
        STRING_CHAR_CODE_AT_FORMAT => ScriptProfile::StringCharCodeAt48,
        ARRAY_CALLBACK_METHODS_FORMAT => ScriptProfile::ArrayCallbackMethods49,
        LARGE_BYTE_VIEWS_FORMAT => ScriptProfile::LargeByteViews50,
        TYPED_ARRAY_SET_FORMAT => ScriptProfile::TypedArraySet51,
        NAMED_ASYNC_FUNCTIONS_FORMAT => ScriptProfile::NamedAsyncFunctions52,
        ARRAY_REDUCTION_FORMAT => ScriptProfile::ArrayReduction53,
        REGEXP_PROPERTIES_FORMAT => ScriptProfile::RegExpProperties54,
        STRING_FROM_CODE_POINT_FORMAT => ScriptProfile::StringFromCodePoint55,
        ARRAY_PROTOTYPE_TO_STRING_FORMAT => ScriptProfile::ArrayPrototypeToString56,
        BIGINT_OBJECTS_FORMAT => ScriptProfile::BigIntObjects57,
        BIGINT_COMPARISONS_FORMAT => ScriptProfile::BigIntComparisons58,
        BIGINT_OPERATORS_FORMAT => ScriptProfile::BigIntOperators59,
        OBJECT_DESCRIPTORS_FORMAT => ScriptProfile::ObjectDescriptors60,
        JSON_FORMAT => ScriptProfile::Json61,
        PROXY_FORMAT => ScriptProfile::Proxy62,
        #[cfg(not(target_arch = "wasm32"))]
        crate::store::OBJECT_ENUMERATION_FORMAT => ScriptProfile::ObjectEnumeration63,
        #[cfg(not(target_arch = "wasm32"))]
        crate::store::REGEXP_MODIFIERS_FORMAT => ScriptProfile::RegExpModifiers64,
        #[cfg(not(target_arch = "wasm32"))]
        crate::store::ARRAY_SEARCH_FORMAT => ScriptProfile::ArraySearch65,
        #[cfg(not(target_arch = "wasm32"))]
        crate::store::NUMERIC_GLOBALS_FORMAT => ScriptProfile::NumericGlobals66,
        #[cfg(not(target_arch = "wasm32"))]
        crate::store::WEAK_COLLECTIONS_FORMAT => ScriptProfile::WeakCollections67,
        #[cfg(not(target_arch = "wasm32"))]
        crate::store::FINALIZATION_CELLS_FORMAT => ScriptProfile::FinalizationRegistry68,
        BINDING_PATTERNS_FORMAT => ScriptProfile::BindingPatterns,
        _ => return None,
    })
}

pub(crate) fn initialize_profile(
    group: &mut impl StoreGroup,
    profile: ScriptProfile,
) -> Result<(), StoreError> {
    let current = execution_profile(group)?;
    if current == profile {
        return Ok(());
    }
    match (current, profile) {
        (ScriptProfile::Core, ScriptProfile::Promise) => group.enable_promise_format(),
        (ScriptProfile::Core, ScriptProfile::Async) => group.enable_async_format(),
        (ScriptProfile::Core, ScriptProfile::Exception) => group.enable_exception_format(),
        (ScriptProfile::Core, ScriptProfile::Bindings) => group.enable_bindings_format(),
        (ScriptProfile::Core, ScriptProfile::Iterators) => group.enable_iterators_format(),
        (ScriptProfile::Core, ScriptProfile::MapIteration) => group.enable_map_iteration_format(),
        (ScriptProfile::Core, ScriptProfile::BoundFunctions) => {
            group.enable_bound_functions_format()
        }
        (ScriptProfile::Core, ScriptProfile::IterableSpread) => group.enable_spread_format(),
        (ScriptProfile::Core, ScriptProfile::BaseClasses) => group.enable_base_classes_format(),
        (ScriptProfile::Core, ScriptProfile::NewTarget) => group.enable_new_target_format(),
        (ScriptProfile::Core, ScriptProfile::DerivedClasses) => {
            group.enable_derived_classes_format()
        }
        (ScriptProfile::Core, ScriptProfile::ReflectCall) => group.enable_reflect_call_format(),
        (ScriptProfile::Core, ScriptProfile::ArgumentsObject) => {
            group.enable_arguments_object_format()
        }
        (ScriptProfile::Core, ScriptProfile::PublicClassElements) => {
            group.enable_public_class_elements_format()
        }
        (ScriptProfile::Core, ScriptProfile::PrivateClassElements) => {
            group.enable_private_class_elements_format()
        }
        (ScriptProfile::Core, ScriptProfile::OptionalChainsAndLogicalAssignment) => {
            group.enable_optional_chains_and_logical_assignment_format()
        }
        (ScriptProfile::Core, ScriptProfile::AsyncIteration) => {
            group.enable_async_iteration_format()
        }
        (ScriptProfile::Core, ScriptProfile::AsyncGenerators) => {
            group.enable_async_generators_format()
        }
        (ScriptProfile::Core, ScriptProfile::AssignmentPatterns) => {
            group.enable_assignment_patterns_format()
        }
        (ScriptProfile::Core, ScriptProfile::RegExp43) => group.enable_regexp_format(),
        (ScriptProfile::Core, ScriptProfile::RegExpLookahead44) => {
            group.enable_regexp_lookahead_format()
        }
        (ScriptProfile::Core, ScriptProfile::StringCodeUnits45) => {
            group.enable_string_code_units_format()
        }
        (ScriptProfile::Core, ScriptProfile::BigIntPrimitive46) => {
            group.enable_bigint_primitive_format()
        }
        (ScriptProfile::Core, ScriptProfile::BigIntArithmetic47) => {
            group.enable_bigint_arithmetic_format()
        }
        (ScriptProfile::Core, ScriptProfile::StringCharCodeAt48) => {
            group.enable_string_char_code_at_format()
        }
        (ScriptProfile::Core, ScriptProfile::ArrayCallbackMethods49) => {
            group.enable_array_callback_methods_format()
        }
        (ScriptProfile::Core, ScriptProfile::LargeByteViews50) => {
            group.enable_large_byte_views_format()
        }
        (ScriptProfile::Core, ScriptProfile::TypedArraySet51) => {
            group.enable_typed_array_set_format()
        }
        (ScriptProfile::Core, ScriptProfile::NamedAsyncFunctions52) => {
            group.enable_named_async_functions_format()
        }
        (ScriptProfile::Core, ScriptProfile::ArrayReduction53) => {
            group.enable_array_reduction_format()
        }
        (ScriptProfile::Core, ScriptProfile::RegExpProperties54) => {
            group.enable_regexp_properties_format()
        }
        (ScriptProfile::Core, ScriptProfile::StringFromCodePoint55) => {
            group.enable_string_from_code_point_format()
        }
        (ScriptProfile::Core, ScriptProfile::ArrayPrototypeToString56) => {
            group.enable_array_prototype_to_string_format()
        }
        (ScriptProfile::Core, ScriptProfile::BigIntObjects57) => {
            group.enable_bigint_objects_format()
        }
        (ScriptProfile::Core, ScriptProfile::BigIntComparisons58) => {
            group.enable_bigint_comparisons_format()
        }
        (ScriptProfile::Core, ScriptProfile::BigIntOperators59) => {
            group.enable_bigint_operators_format()
        }
        (ScriptProfile::Core, ScriptProfile::ObjectDescriptors60) => {
            group.enable_object_descriptors_format()
        }
        (ScriptProfile::Core, ScriptProfile::Json61) => group.enable_json_format(),
        (ScriptProfile::Core, ScriptProfile::Proxy62) => group.enable_proxy_format(),
        #[cfg(not(target_arch = "wasm32"))]
        (ScriptProfile::Core, ScriptProfile::ObjectEnumeration63) => {
            group.enable_object_enumeration_format()
        }
        #[cfg(not(target_arch = "wasm32"))]
        (ScriptProfile::Core, ScriptProfile::RegExpModifiers64) => {
            group.enable_regexp_modifiers_format()
        }
        #[cfg(not(target_arch = "wasm32"))]
        (ScriptProfile::Core, ScriptProfile::ArraySearch65) => group.enable_array_search_format(),
        #[cfg(not(target_arch = "wasm32"))]
        (ScriptProfile::Core, ScriptProfile::NumericGlobals66) => {
            group.enable_numeric_globals_format()
        }
        #[cfg(not(target_arch = "wasm32"))]
        (ScriptProfile::Core, ScriptProfile::WeakCollections67) => {
            group.enable_weak_collections_format()
        }
        #[cfg(not(target_arch = "wasm32"))]
        (ScriptProfile::Core, ScriptProfile::FinalizationRegistry68) => {
            group.enable_finalization_cells_format()
        }
        #[cfg(all(feature = "native-finalization", not(target_arch = "wasm32")))]
        (ScriptProfile::Core, ScriptProfile::FinalizationRegistry69) => {
            group.enable_finalization_registry_format()
        }
        (ScriptProfile::Core, ScriptProfile::ArrayMethods) => group.enable_array_methods_format(),
        (ScriptProfile::Core, ScriptProfile::Coalescing) => group.enable_coalescing_format(),
        (ScriptProfile::Core, ScriptProfile::Exponentiation) => {
            group.enable_exponentiation_format()
        }
        (ScriptProfile::Core, ScriptProfile::Bitwise) => group.enable_bitwise_format(),
        (ScriptProfile::Core, ScriptProfile::BoxedScalars) => group.enable_boxed_scalars_format(),
        (ScriptProfile::Core, ScriptProfile::DurableSet) => group.enable_durable_set_format(),
        (ScriptProfile::Core, ScriptProfile::SetComposition) => {
            group.enable_set_composition_format()
        }
        (ScriptProfile::Core, ScriptProfile::NativeErrors) => group.enable_native_errors_format(),
        (ScriptProfile::Core, ScriptProfile::AggregateError) => {
            group.enable_aggregate_error_format()
        }
        (ScriptProfile::Core, ScriptProfile::Generators) => group.enable_generators_format(),
        (ScriptProfile::Core, ScriptProfile::PromiseCombinators) => {
            group.enable_promise_combinators_format()
        }
        (ScriptProfile::Core, ScriptProfile::TemplateLiterals) => {
            group.enable_template_literals_format()
        }
        (ScriptProfile::Core, ScriptProfile::Uint8ArrayIteration) => {
            group.enable_uint8array_iteration_format()
        }
        (ScriptProfile::Core, ScriptProfile::GuestSymbols) => group.enable_guest_symbols_format(),
        (ScriptProfile::Core, ScriptProfile::ExactMath) => group.enable_exact_math_format(),
        (ScriptProfile::Core, ScriptProfile::ObjectMethods) => group.enable_object_methods_format(),
        (ScriptProfile::Core, ScriptProfile::ObjectRestSpread) => {
            group.enable_object_rest_spread_format()
        }
        (ScriptProfile::Core, ScriptProfile::ReflectionKeys) => {
            group.enable_reflection_keys_format()
        }
        (ScriptProfile::Core, ScriptProfile::ForIn) => group.enable_for_in_format(),
        (ScriptProfile::Core, ScriptProfile::PromiseMethods) => {
            group.enable_promise_methods_format()
        }
        (ScriptProfile::Core, ScriptProfile::StringIterators) => {
            group.enable_string_iterators_format()
        }
        (ScriptProfile::Core, ScriptProfile::BindingPatterns) => {
            group.enable_binding_patterns_format()
        }
        _ => Err(incompatible_format()),
    }
}

fn profile_header(profile: ScriptProfile) -> &'static [u8; 12] {
    match profile {
        ScriptProfile::Core => &CORE_HEADER,
        ScriptProfile::Promise => &PROMISE_HEADER,
        ScriptProfile::Async => &ASYNC_HEADER,
        ScriptProfile::Exception => &EXCEPTION_HEADER,
        ScriptProfile::Bindings => &BINDINGS_HEADER,
        ScriptProfile::Iterators => &ITERATORS_HEADER,
        ScriptProfile::MapIteration => &MAP_ITERATION_HEADER,
        ScriptProfile::BindingPatterns => &BINDING_PATTERNS_HEADER,
        ScriptProfile::StringIterators => &STRING_ITERATORS_HEADER,
        ScriptProfile::BaseClasses => &BASE_CLASSES_HEADER,
        ScriptProfile::NewTarget => &NEW_TARGET_HEADER,
        ScriptProfile::DerivedClasses => &DERIVED_CLASSES_HEADER,
        ScriptProfile::ReflectCall => &REFLECT_CALL_HEADER,
        ScriptProfile::ArgumentsObject => &ARGUMENTS_OBJECT_HEADER,
        ScriptProfile::PublicClassElements => &PUBLIC_CLASS_ELEMENTS_HEADER,
        ScriptProfile::PrivateClassElements => &PRIVATE_CLASS_ELEMENTS_HEADER,
        ScriptProfile::OptionalChainsAndLogicalAssignment => {
            &OPTIONAL_CHAINS_AND_LOGICAL_ASSIGNMENT_HEADER
        }
        ScriptProfile::AsyncIteration => &ASYNC_ITERATION_HEADER,
        ScriptProfile::AsyncGenerators => &ASYNC_GENERATORS_HEADER,
        ScriptProfile::AssignmentPatterns => &ASSIGNMENT_PATTERNS_HEADER,
        ScriptProfile::RegExp43 => &REGEXP_HEADER,
        ScriptProfile::RegExpLookahead44 => &REGEXP_LOOKAHEAD_HEADER,
        ScriptProfile::StringCodeUnits45 => &STRING_CODE_UNITS_HEADER,
        ScriptProfile::BigIntPrimitive46 => &BIGINT_PRIMITIVE_HEADER,
        ScriptProfile::BigIntArithmetic47 => &BIGINT_ARITHMETIC_HEADER,
        ScriptProfile::StringCharCodeAt48 => &STRING_CHAR_CODE_AT_HEADER,
        ScriptProfile::ArrayCallbackMethods49 => &ARRAY_CALLBACK_METHODS_HEADER,
        ScriptProfile::LargeByteViews50 => &LARGE_BYTE_VIEWS_HEADER,
        ScriptProfile::TypedArraySet51 => &TYPED_ARRAY_SET_HEADER,
        ScriptProfile::NamedAsyncFunctions52 => &NAMED_ASYNC_FUNCTIONS_HEADER,
        ScriptProfile::ArrayReduction53 => &ARRAY_REDUCTION_HEADER,
        ScriptProfile::RegExpProperties54 => &REGEXP_PROPERTIES_HEADER,
        ScriptProfile::StringFromCodePoint55 => &STRING_FROM_CODE_POINT_HEADER,
        ScriptProfile::ArrayPrototypeToString56 => &ARRAY_PROTOTYPE_TO_STRING_HEADER,
        ScriptProfile::BigIntObjects57 => &BIGINT_OBJECTS_HEADER,
        ScriptProfile::BigIntComparisons58 => &BIGINT_COMPARISONS_HEADER,
        ScriptProfile::BigIntOperators59 => &BIGINT_OPERATORS_HEADER,
        ScriptProfile::ObjectDescriptors60 => &OBJECT_DESCRIPTORS_HEADER,
        ScriptProfile::Json61 => &JSON_HEADER,
        ScriptProfile::Proxy62 => &PROXY_HEADER,
        ScriptProfile::ObjectEnumeration63 => &OBJECT_ENUMERATION_HEADER,
        ScriptProfile::RegExpModifiers64 => &REGEXP_MODIFIERS_HEADER,
        ScriptProfile::ArraySearch65 => &ARRAY_SEARCH_HEADER,
        ScriptProfile::NumericGlobals66 => &NUMERIC_GLOBALS_HEADER,
        ScriptProfile::WeakCollections67 => &WEAK_COLLECTIONS_HEADER,
        ScriptProfile::FinalizationRegistry68 => &FINALIZATION_REGISTRY_HEADER,
        ScriptProfile::FinalizationRegistry69 => &FINALIZATION_CLEANUP_HEADER,
        ScriptProfile::PromiseMethods => &PROMISE_METHODS_HEADER,
        ScriptProfile::ForIn => &FOR_IN_HEADER,
        ScriptProfile::ReflectionKeys => &REFLECTION_KEYS_HEADER,
        ScriptProfile::BoundFunctions => &BOUND_FUNCTIONS_HEADER,
        ScriptProfile::IterableSpread => &SPREAD_HEADER,
        ScriptProfile::ObjectRestSpread => &OBJECT_REST_SPREAD_HEADER,
        ScriptProfile::ObjectMethods => &OBJECT_METHODS_HEADER,
        ScriptProfile::ExactMath => &EXACT_MATH_HEADER,
        ScriptProfile::ArrayMethods => &ARRAY_METHODS_HEADER,
        ScriptProfile::GuestSymbols => &GUEST_SYMBOLS_HEADER,
        ScriptProfile::Coalescing => &COALESCING_HEADER,
        ScriptProfile::Exponentiation => &EXPONENTIATION_HEADER,
        ScriptProfile::Bitwise => &BITWISE_HEADER,
        ScriptProfile::BoxedScalars => &BOXED_SCALARS_HEADER,
        ScriptProfile::DurableSet => &DURABLE_SET_HEADER,
        ScriptProfile::SetComposition => &SET_COMPOSITION_HEADER,
        ScriptProfile::NativeErrors => &NATIVE_ERRORS_HEADER,
        ScriptProfile::AggregateError => &AGGREGATE_ERROR_HEADER,
        ScriptProfile::Generators => &GENERATORS_HEADER,
        ScriptProfile::PromiseCombinators => &PROMISE_COMBINATORS_HEADER,
        ScriptProfile::TemplateLiterals => &TEMPLATE_LITERALS_HEADER,
        ScriptProfile::Uint8ArrayIteration => &UINT8ARRAY_ITERATION_HEADER,
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WireError {
    Format,
    Incompatible,
    Bounds,
    ControlFlow,
    Noncanonical,
}

#[derive(Debug)]
pub enum ProgramError {
    Compile(CompileError),
    Wire(WireError),
    Store(StoreError),
    Ungranted,
    MissingCode,
}

impl From<WireError> for ProgramError {
    fn from(e: WireError) -> Self {
        Self::Wire(e)
    }
}
impl From<StoreError> for ProgramError {
    fn from(e: StoreError) -> Self {
        Self::Store(e)
    }
}

struct Reader<'a>(&'a [u8]);
impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], WireError> {
        let (head, tail) = self.0.split_at_checked(n).ok_or(WireError::Format)?;
        self.0 = tail;
        Ok(head)
    }
    fn byte(&mut self) -> Result<u8, WireError> {
        Ok(self.take(1)?[0])
    }
    fn u32(&mut self) -> Result<u32, WireError> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }
    fn u16(&mut self) -> Result<u16, WireError> {
        Ok(u16::from_le_bytes(self.take(2)?.try_into().unwrap()))
    }
    fn section(&mut self) -> Result<Reader<'a>, WireError> {
        let len = self.u32()? as usize;
        Ok(Reader(self.take(len)?))
    }
    fn end(self) -> Result<(), WireError> {
        if self.0.is_empty() {
            Ok(())
        } else {
            Err(WireError::Format)
        }
    }
}

fn count(output: &mut Vec<u8>, n: usize) {
    output.extend_from_slice(&(n as u32).to_le_bytes());
}
fn section(output: &mut Vec<u8>, bytes: &[u8]) {
    count(output, bytes.len());
    output.extend_from_slice(bytes);
}

fn source_digest(source: &str, profile: ScriptProfile) -> Result<[u8; 32], WireError> {
    source_digest_for_header(source, profile_header(profile))
}

fn source_digest_for_header(source: &str, header: &[u8; 12]) -> Result<[u8; 32], WireError> {
    let n = source.encode_utf16().take(262145).count();
    if n > 262144 {
        return Err(WireError::Bounds);
    }
    let mut bytes = b"pigiron-source-v1\0".to_vec();
    bytes.extend_from_slice(&header[2..6]);
    count(&mut bytes, n);
    for unit in source.encode_utf16() {
        bytes.extend_from_slice(&unit.to_le_bytes())
    }
    Ok(sha256(&bytes))
}

/// Immutable compiler-established source to bytecode binding. Installing one is a host power.
pub struct CompiledArtifact {
    bytes: Vec<u8>,
    source: [u8; 32],
    identity: [u8; 32],
}
impl CompiledArtifact {
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }
    pub fn identity(&self) -> [u8; 32] {
        self.identity
    }
}

/// req: AOT-LOWERING-1, AOT-FORMAT-1, AOT-VERIFY-1
pub fn compile_artifact(source: &str) -> Result<CompiledArtifact, ProgramError> {
    compile_artifact_for_profile(source, ScriptProfile::Core)
}

pub fn compile_artifact_for_profile(
    source: &str,
    profile: ScriptProfile,
) -> Result<CompiledArtifact, ProgramError> {
    let program = compile_script_for_profile(source, profile).map_err(ProgramError::Compile)?;
    let source = source_digest(source, profile)?;
    let (bytes, _) = encode(&program, &source)?;
    let identity = sha256(&bytes);
    Ok(CompiledArtifact {
        bytes,
        source,
        identity,
    })
}

fn valid_self_binding(
    profile: ScriptProfile,
    units: &[u16],
    is_async: bool,
    is_generator: bool,
    is_arrow: bool,
) -> bool {
    use crate::syntax::{identifier_part, identifier_start};
    if is_arrow || is_async && !is_generator && !profile.supports_named_async_functions() {
        return false;
    }
    String::from_utf16(units).is_ok_and(|name| {
        let mut chars = name.chars();
        chars.next().is_some_and(identifier_start)
            && chars.all(identifier_part)
            && strict_binding_name(&name, is_async)
    })
}

fn verify_body_bindings(
    ops: &[Op],
    parameters: &[String],
    is_async: bool,
    functions: &[Function],
    selected: &mut std::collections::BTreeSet<u32>,
    body: usize,
    has_assignment_patterns: bool,
) -> Result<(), WireError> {
    let Some(Op::InstantiateBody(bindings, hoisted, vars)) = ops.get(body) else {
        return Err(WireError::ControlFlow);
    };
    if bindings.len() + hoisted.len() + vars.len() > 1024 {
        return Err(WireError::Bounds);
    }
    let parameters: std::collections::BTreeSet<_> = parameters.iter().collect();
    let mut names = std::collections::BTreeSet::new();
    let strict = |name: &str| strict_binding_name(name, is_async);
    if parameters.iter().any(|name| !strict(name)) {
        return Err(WireError::Format);
    }
    for binding in bindings {
        if !strict(&binding.name)
            || parameters.contains(&binding.name)
            || !names.insert(&binding.name)
        {
            return Err(WireError::Format);
        }
    }
    let mut var_names = std::collections::BTreeSet::new();
    for (name, id) in hoisted {
        let function = id
            .checked_sub(1)
            .and_then(|index| functions.get(index as usize))
            .ok_or(WireError::Format)?;
        if !strict(name)
            || !names.insert(name)
            || !selected.insert(*id)
            || function.has_self_binding
            || function.is_arrow
            || function.method.is_some()
            || function.class_role.is_some()
            || !function.name.iter().copied().eq(name.encode_utf16())
        {
            return Err(WireError::Format);
        }
        var_names.insert(name);
    }
    for name in vars {
        if !strict(name) || !names.insert(name) {
            return Err(WireError::Format);
        }
        var_names.insert(name);
    }
    let mut async_loop_end = 0;
    for (pc, op) in ops.iter().enumerate() {
        match op {
            Op::ForAwaitAcquire(exit) => {
                // The protected-flow verifier independently checks that the
                // interval and every use inside it have the required roles.
                async_loop_end = async_loop_end.max(*exit as usize);
            }
            Op::InstantiateBody(..) if pc != body => return Err(WireError::ControlFlow),
            Op::PatternResolve(BindingMode::Assign, name)
                if !has_assignment_patterns
                    && pc >= async_loop_end
                    && !var_names.contains(name) =>
            {
                // Ordinary declaration patterns assign only a declared var.
                return Err(WireError::ControlFlow);
            }
            Op::ClassBegin {
                binding: Some(name),
                ..
            }
            | Op::DerivedClassBegin {
                binding: Some(name),
                ..
            } if !strict(name) => {
                return Err(WireError::Format);
            }
            Op::ForOfHeadName(name) if !strict_reference_name(name, is_async) => {
                return Err(WireError::Format);
            }
            Op::EnterScope(bindings) if bindings.iter().any(|binding| !strict(&binding.name)) => {
                return Err(WireError::Format);
            }
            Op::UpdateName(_, name)
            | Op::Store(name)
            | Op::Initialize(name)
            | Op::GetNameReference(name)
            | Op::PatternResolve(_, name)
                if !strict(name) =>
            {
                return Err(WireError::Format);
            }
            _ => {}
        }
    }
    Ok(())
}

fn validate_formals(layout: FormalLayout) -> Result<(), WireError> {
    if layout.fixed > 1024 - usize::from(layout.has_rest) {
        return Err(WireError::Bounds);
    }
    if layout.arity > layout.fixed {
        return Err(WireError::Format);
    }
    Ok(())
}

fn body_index(ops: &[Op], formals: Option<FormalLayout>) -> Result<usize, WireError> {
    if formals.is_some() {
        let finish = ops
            .iter()
            .position(|op| matches!(op, Op::FinishFormals))
            .ok_or(WireError::ControlFlow)?;
        Ok(finish + 1)
    } else {
        Ok(0)
    }
}

/// Prove arrow ownership using the decoded instructions, including unreachable code.
fn verify_new_target(program: &ScriptProgram) -> Result<(), WireError> {
    let functions = program.functions();
    if !program.profile().supports_new_target() {
        return if functions.iter().any(|entry| entry.captures_new_target) {
            Err(WireError::Incompatible)
        } else {
            Ok(())
        };
    }

    // Indices here are entry indices, including zero for Script.
    let entries = std::iter::once((program.ops(), None)).chain(
        functions
            .iter()
            .map(|entry| (entry.ops.as_slice(), Some(entry))),
    );
    let mut owners = vec![None; functions.len() + 1];
    for (owner, (ops, entry)) in entries.enumerate() {
        let is_arrow = entry.is_some_and(|function| function.is_arrow);
        let captures = entry.is_some_and(|function| function.captures_new_target);
        let has_context = entry.is_some_and(|function| {
            !is_default_constructor(function.class_role) && (!function.is_arrow || captures)
        });
        let mut needs_capture = false;
        for op in ops {
            match op {
                Op::LoadNewTarget => {
                    if !has_context {
                        return Err(WireError::Format);
                    }
                    needs_capture = true;
                }
                Op::MakeFunction(child)
                | Op::ObjectLiteralMakeNamed(child)
                | Op::ClassFieldMakeNamed(child) => {
                    let child = *child as usize;
                    let target = child
                        .checked_sub(1)
                        .and_then(|index| functions.get(index))
                        .ok_or(WireError::Format)?;
                    if target.captures_new_target {
                        if !has_context || owners[child].replace(owner).is_some() {
                            return Err(WireError::Format);
                        }
                        needs_capture = true;
                    }
                }
                _ => (),
            }
        }
        if captures != (is_arrow && needs_capture)
            || captures && entry.is_some_and(|function| function.is_generator)
        {
            return Err(WireError::Format);
        }
    }

    // Unvisited arrows follow their unique parent edge. A left-behind mark
    // from the current walk signals a cycle. Completed walks are reusable.
    let mut checked = vec![false; owners.len()];
    let mut current_walk = vec![0; owners.len()];
    for (index, entry) in functions.iter().enumerate() {
        if !entry.captures_new_target {
            continue;
        }
        let start = index + 1;
        let mut next = start;
        while functions[next - 1].captures_new_target && !checked[next] {
            if current_walk[next] == start {
                return Err(WireError::Format);
            }
            current_walk[next] = start;
            next = owners[next].ok_or(WireError::Format)?;
        }
        let mut next = start;
        while current_walk[next] == start && !checked[next] {
            checked[next] = true;
            next = owners[next].ok_or(WireError::Format)?;
        }
    }
    Ok(())
}

struct ArtifactIndexes {
    derived_arrow_sites: Vec<Option<DerivedArrowSite>>,
    class_elements: ClassElementIndexes,
    runtime: Option<RuntimeProofs>,
}

struct RuntimeProofs {
    protected: Vec<crate::compiler::Protection>,
    suspensions: BTreeMap<usize, SuspensionMap>,
}

fn encode(
    program: &ScriptProgram,
    source: &[u8; 32],
) -> Result<(Vec<u8>, ArtifactIndexes), WireError> {
    encode_with_proofs(program, source, None)
}

fn encode_with_proofs(
    program: &ScriptProgram,
    source: &[u8; 32],
    wire_depths: Option<&[u16]>,
) -> Result<(Vec<u8>, ArtifactIndexes), WireError> {
    if program.bigint_literal_width() > crate::compiler::bigint_literal::MAX_BIGINT_LITERAL_WIDTH {
        return Err(WireError::Bounds);
    }
    let bodies = std::iter::once((
        &[][..],
        program.ops(),
        false,
        false,
        false,
        false,
        false,
        false,
        &[][..],
        None,
        None,
        false,
        None,
    ))
    .chain(program.functions().iter().map(|f| {
        (
            f.parameters.as_slice(),
            f.ops.as_slice(),
            f.is_async,
            f.is_generator,
            f.has_self_binding,
            f.is_arrow,
            f.captures_new_target,
            f.captures_derived_receiver,
            f.name.as_slice(),
            f.formals,
            f.method,
            f.inherits_home,
            f.class_role,
        )
    }));
    let entries = 1 + program.functions().len();
    if entries > 1024 {
        return Err(WireError::Bounds);
    }
    if program.profile().supports_base_classes() {
        verify_class_references(program)?;
    } else if program.functions().iter().any(|f| f.class_role.is_some()) {
        return Err(WireError::Incompatible);
    }
    let mut keys = std::collections::BTreeSet::new();
    let mut op_total = 0;
    let mut selected = std::collections::BTreeSet::new();
    for (
        index,
        (
            params,
            ops,
            is_async,
            is_generator,
            has_self_binding,
            is_arrow,
            _captures_new_target,
            _captures_derived_receiver,
            name,
            formals,
            method,
            inherits_home,
            class_role,
        ),
    ) in bodies.clone().enumerate()
    {
        let has_home = method.is_some()
            || inherits_home
            || is_explicit_constructor(class_role)
            || class_elements::is_private(class_role);
        if is_generator && !program.profile().supports_generators() {
            return Err(WireError::Incompatible);
        }
        if params.len() > 1024 {
            return Err(WireError::Bounds);
        }
        if let Some(layout) = formals {
            if !program.profile().has_patterns() || index == 0 {
                return Err(WireError::Incompatible);
            }
            validate_formals(layout)?;
        }
        if program.profile().has_bindings() {
            if has_self_binding
                && !valid_self_binding(program.profile(), name, is_async, is_generator, is_arrow)
            {
                return Err(WireError::Format);
            }
            let body = body_index(ops, formals)?;
            verify_body_bindings(
                ops,
                params,
                is_async,
                program.functions(),
                &mut selected,
                body,
                program.profile().supports_assignment_patterns(),
            )?;
        }
        class_elements::verify_body(program, index, class_role, ops)?;
        if program.profile().has_object_methods() {
            verify_creation_edges(ops, program.functions(), has_home)?;
        } else if method.is_some() || inherits_home {
            return Err(WireError::Incompatible);
        }
        keys.extend(
            params
                .iter()
                .map(|p| instructions::text_key(p.encode_utf16())),
        );
        if !name.is_empty() {
            keys.insert(instructions::text_key(name.iter().copied()));
        }
        keys.extend(collect_constants(ops)?);
        keys.extend(program.regions(index).iter().filter_map(|r| {
            r.binding
                .as_ref()
                .map(|name| instructions::text_key(name.encode_utf16()))
        }));
        op_total += ops.len();
        if keys.len() > MAX_CONSTANTS || op_total > MAX_OPS {
            return Err(WireError::Bounds);
        }
    }
    verify_new_target(program)?;
    let derived_arrow_sites = verify_derived_arrows(program)?;
    let mut class_elements = class_elements::index(program)?;
    let lexical_scopes = private_class_elements::index(program, &mut class_elements)?;
    let mut constants = Vec::new();
    count(&mut constants, keys.len());
    let mut indexes = BTreeMap::new();
    for (i, k) in keys.into_iter().enumerate() {
        constants.extend_from_slice(&k);
        indexes.insert(k, i as u32);
    }
    let mut functions = Vec::new();
    count(&mut functions, entries);
    let mut code = Vec::new();
    let mut budget = protected_flow::MAX_STATES;
    let mut runtime = wire_depths.map(|_| RuntimeProofs {
        protected: Vec::new(),
        suspensions: BTreeMap::new(),
    });
    for (
        index,
        (
            params,
            ops,
            is_async,
            is_generator,
            has_self_binding,
            is_arrow,
            captures_new_target,
            captures_derived_receiver,
            name,
            formals,
            method,
            inherits_home,
            class_role,
        ),
    ) in bodies.enumerate()
    {
        if (is_async || !name.is_empty()) && !program.profile().has_async() {
            return Err(WireError::Incompatible);
        }
        if is_arrow && !program.profile().has_bindings() {
            return Err(WireError::Incompatible);
        }
        let (body, offsets) = encode_code(ops, &indexes, program.profile())?;
        let offsets_for_proof = wire_depths.map(|_| offsets.as_slice());
        let (depth, sites) = if program.profile().has_protected() {
            let verified = protected_flow::verify(
                ops,
                program.regions(index),
                program.destinations(index),
                protected_flow::FunctionContext {
                    public_class_elements: program.profile().supports_public_class_elements(),
                    private_lexical_scopes: lexical_scopes.get(index),
                    index,
                    functions: entries - 1,
                    is_async,
                    is_generator,
                    has_templates: program.profile().supports_template_literals(),
                    has_patterns: program.profile().has_patterns(),
                    has_assignment_patterns: program.profile().supports_assignment_patterns(),
                    has_spread: program.profile().has_spread(),
                    has_object_rest_spread: program.profile().has_object_rest_spread(),
                    has_object_methods: program.profile().has_object_methods(),
                    has_base_classes: program.profile().supports_base_classes(),
                    has_derived_classes: program.profile().supports_derived_classes(),
                    derived_receiver: captures_derived_receiver
                        || class_role == Some(ClassRole::ExplicitDerivedConstructor),
                    has_home: method.is_some()
                        || inherits_home
                        || is_explicit_constructor(class_role)
                        || class_elements::is_private(class_role),
                    formals,
                    parameters: params,
                },
                offsets_for_proof,
                &mut budget,
            )?;
            if let Some(runtime) = &mut runtime {
                runtime.protected.push(crate::compiler::Protection {
                    regions: program.regions(index).to_vec(),
                    destinations: program.destinations(index).to_vec(),
                    destination_depths: verified.destination_depths,
                    loops: verified.loops,
                    spread_offsets: verified.spread_offsets,
                    object_literal_offsets: verified.object_literal_offsets,
                    class_offsets: verified.class_offsets,
                    class_method_owners: verified.class_method_owners,
                    canonical_super_keys: verified.canonical_super_keys,
                });
            }
            (verified.max_operands, verified.suspensions)
        } else {
            flow::verify(ops, index, entries - 1, is_async, offsets_for_proof)?
        };
        if wire_depths.is_some_and(|depths| depths[index] != depth) {
            return Err(WireError::ControlFlow);
        }
        if let Some(runtime) = &mut runtime {
            if !sites.sites.is_empty() || !sites.close_sites.is_empty() {
                runtime.suspensions.insert(index, sites);
            }
        }
        count(&mut functions, code.len());
        count(&mut functions, body.len());
        let arity = formals.map_or(params.len(), |layout| layout.arity);
        functions.extend_from_slice(&(arity as u16).to_le_bytes());
        let name = if name.is_empty() {
            0
        } else {
            indexes[&instructions::text_key(name.iter().copied())] + 1
        };
        functions.extend_from_slice(&name.to_le_bytes());
        functions.extend_from_slice(&depth.to_le_bytes());
        let private_role = class_elements::role_word(class_role);
        functions.extend_from_slice(&private_role.to_le_bytes());
        let flags = (u16::from(is_async) * ASYNC_FLAG)
            | (u16::from(is_generator) * GENERATOR_FLAG)
            | (u16::from(has_self_binding) * SELF_FLAG)
            | (u16::from(is_arrow) * ARROW_FLAG)
            | (u16::from(captures_new_target) * NEW_TARGET_FLAG)
            | (u16::from(captures_derived_receiver) * DERIVED_RECEIVER_FLAG)
            | formals.map_or(0, |layout| {
                FORMALS_FLAG
                    | (u16::from(layout.contains_expression) * EXPRESSIONS_FLAG)
                    | (u16::from(layout.has_rest) * REST_FLAG)
            });
        let flags = flags | method_flags(method, inherits_home) | class_flag(class_role);
        verify_generator_flags(program.profile(), flags)?;
        let (decoded_method, decoded_home) = decode_method_flags(
            flags,
            formals.map_or(params.len(), |layout| layout.fixed),
            formals.is_some_and(|layout| layout.has_rest),
        )?;
        if class_elements::decode_role(program.profile(), index, private_role, flags, name, arity)?
            .or(decode_class_flags(flags, name != 0)?)
            != class_role
            || is_default_constructor(class_role)
                && (arity != 0
                    || depth != 1
                    || body != DEFAULT_CONSTRUCTOR_BODY
                    || !program.regions(index).is_empty()
                    || !program.destinations(index).is_empty())
            || decoded_method != method
            || decoded_home != inherits_home
        {
            return Err(WireError::Format);
        }
        functions.extend_from_slice(&flags.to_le_bytes());
        if let Some(layout) = formals {
            count(&mut functions, layout.fixed);
            count(&mut functions, params.len());
        }
        for p in params {
            functions.extend_from_slice(
                &indexes[&instructions::text_key(p.encode_utf16())].to_le_bytes(),
            );
        }
        if program.profile().has_protected() {
            protection::encode(
                &mut functions,
                program.regions(index),
                program.destinations(index),
                &offsets,
                &indexes,
            );
        }
        code.extend_from_slice(&body);
    }
    let mut body = Vec::new();
    for field in [&constants[..], &functions[..], &[0; 4], &code[..]] {
        section(&mut body, field);
    }
    let envelope = encode_envelope(profile_header(program.profile()), source, &body)?;
    Ok((
        envelope,
        ArtifactIndexes {
            derived_arrow_sites,
            class_elements,
            runtime,
        },
    ))
}

fn encode_envelope(
    header: &[u8; 12],
    source: &[u8; 32],
    body: &[u8],
) -> Result<Vec<u8>, WireError> {
    if body.len() + 56 > MAX_BYTES {
        return Err(WireError::Bounds);
    }
    let mut out = MAGIC.to_vec();
    out.extend_from_slice(header);
    count(&mut out, body.len());
    out.extend_from_slice(source);
    out.extend_from_slice(body);
    Ok(out)
}

fn read_envelope<T>(
    bytes: &[u8],
    lookup: impl FnOnce(u16) -> Option<(T, &'static [u8; 12])>,
) -> Result<(T, &[u8; 32], Reader<'_>), WireError> {
    if bytes.len() > MAX_BYTES {
        return Err(WireError::Bounds);
    }
    let mut r = Reader(bytes);
    if r.take(8)? != MAGIC {
        return Err(WireError::Incompatible);
    }
    let header = r.take(12)?;
    let id = u16::from_le_bytes([header[2], header[3]]);
    let (profile, canonical_header) = lookup(id).ok_or(WireError::Incompatible)?;
    if header != canonical_header {
        return Err(WireError::Incompatible);
    }
    let body = r.u32()? as usize;
    let source: &[u8; 32] = r.take(32)?.try_into().unwrap();
    if r.0.len() != body {
        return Err(WireError::Format);
    }
    Ok((profile, source, r))
}

/// req: AOT-EXECUTION-1, AOT-VERIFY-1. An arbitrary header can never establish an admission.
pub fn load_artifact(bytes: &[u8]) -> Result<ScriptProgram, WireError> {
    decode_artifact(bytes, None)
}

fn decode_artifact(
    bytes: &[u8],
    expected: Option<ScriptProfile>,
) -> Result<ScriptProgram, WireError> {
    decode_artifact_with_bigint_debit(bytes, expected, |_| Ok(()))
}

// req: BIGINT-GUEST-CODE-1, BIGINT-GUEST-BOUNDS-1
fn decode_artifact_with_bigint_debit(
    bytes: &[u8],
    expected: Option<ScriptProfile>,
    debit: impl FnOnce(u64) -> Result<(), WireError>,
) -> Result<ScriptProgram, WireError> {
    let (profile, source, mut r) = read_envelope(bytes, |id| {
        let profile = ScriptProfile::from_id(id)?;
        if expected.is_some_and(|expected| expected != profile) {
            return None;
        }
        Some((profile, profile_header(profile)))
    })?;
    let mut constants = r.section()?;
    let n = constants.u32()? as usize;
    if n > MAX_CONSTANTS {
        return Err(WireError::Bounds);
    }
    let mut table = Vec::new();
    for _ in 0..n {
        let initial = constants.0;
        match constants.byte()? {
            1 => {
                constants.take(8)?;
            }
            2 => {
                let n = constants.u32()? as usize;
                constants.take(n.checked_mul(2).ok_or(WireError::Bounds)?)?;
            }
            3 if profile.supports_bigint_primitive() => {
                let payload = constants.section()?.0;
                instructions::validate_bigint_payload(payload)?;
            }
            _ => return Err(WireError::Format),
        }
        table.push(&initial[..initial.len() - constants.0.len()]);
    }
    constants.end()?;
    let mut f = r.section()?;
    let entries = f.u32()? as usize;
    if !(1..=1024).contains(&entries) {
        return Err(WireError::Bounds);
    }
    let mut remaining = MAX_BYTES;
    let mut ranges = Vec::new();
    let mut offset = 0usize;
    for id in 0..entries {
        if f.u32()? as usize != offset {
            return Err(WireError::Format);
        }
        let len = f.u32()? as usize;
        let end = offset.checked_add(len).ok_or(WireError::Bounds)?;
        let arity = f.u16()? as usize;
        if len == 0 || arity > 1024 || (id == 0 && arity != 0) {
            return Err(WireError::Format);
        }
        let name_index = f.u32()?;
        let name = match name_index {
            0 => Vec::new(),
            index if id != 0 && profile.has_async() => {
                let key = table.get((index - 1) as usize).ok_or(WireError::Format)?;
                instructions::read_string(key, &mut remaining)?
            }
            _ => return Err(WireError::Format),
        };
        let depth = f.u16()?;
        let private_role = f.u16()?;
        let flags = f.u16()?;
        let mut allowed_flags = if profile.has_patterns() {
            ASYNC_FLAG | SELF_FLAG | ARROW_FLAG | FORMALS_FLAG | EXPRESSIONS_FLAG | REST_FLAG
        } else if profile.has_bindings() {
            ASYNC_FLAG | SELF_FLAG | ARROW_FLAG
        } else {
            ASYNC_FLAG
        };
        if profile.has_object_methods() {
            allowed_flags |= METHOD_FLAG | ACCESSOR_FLAGS | INHERITS_HOME_FLAG;
        }
        if profile.supports_generators() {
            allowed_flags |= GENERATOR_FLAG;
        }
        if profile.supports_base_classes() {
            allowed_flags |= CLASS_FLAGS;
        }
        if profile.supports_new_target() {
            allowed_flags |= NEW_TARGET_FLAG;
        }
        if profile.supports_derived_classes() {
            allowed_flags |= DERIVED_RECEIVER_FLAG;
        }
        if flags & !allowed_flags != 0 || flags != 0 && (id == 0 || !profile.has_async()) {
            return Err(WireError::Format);
        }
        verify_generator_flags(profile, flags)?;
        let class_role =
            class_elements::decode_role(profile, id, private_role, flags, name_index, arity)?
                .or(decode_class_flags(flags, name_index != 0)?);
        let is_async = flags & ASYNC_FLAG != 0;
        let is_generator = flags & GENERATOR_FLAG != 0;
        let has_self_binding = flags & SELF_FLAG != 0;
        let is_arrow = flags & ARROW_FLAG != 0;
        let captures_new_target = flags & NEW_TARGET_FLAG != 0;
        let captures_derived_receiver = is_arrow && flags & DERIVED_RECEIVER_FLAG != 0;
        if captures_new_target && !is_arrow {
            return Err(WireError::Format);
        }
        if has_self_binding && !valid_self_binding(profile, &name, is_async, is_generator, is_arrow)
        {
            return Err(WireError::Format);
        }
        let (formals, parameter_count) = if flags & FORMALS_FLAG != 0 {
            let layout = FormalLayout {
                arity,
                fixed: f.u32()? as usize,
                has_rest: flags & REST_FLAG != 0,
                contains_expression: flags & EXPRESSIONS_FLAG != 0,
            };
            validate_formals(layout)?;
            let count = f.u32()? as usize;
            if count > 1024 {
                return Err(WireError::Bounds);
            }
            (Some(layout), count)
        } else {
            if flags & (REST_FLAG | EXPRESSIONS_FLAG) != 0 {
                return Err(WireError::Format);
            }
            (None, arity)
        };
        let (method, inherits_home) = decode_method_flags(
            flags,
            formals.map_or(parameter_count, |layout| layout.fixed),
            formals.is_some_and(|layout| layout.has_rest),
        )?;
        let mut parameters = Vec::new();
        let mut names = std::collections::BTreeSet::new();
        for _ in 0..parameter_count {
            let key = table.get(f.u32()? as usize).ok_or(WireError::Format)?;
            let name = instructions::read_name(key, &mut remaining)?;
            if !names.insert(name.clone()) {
                return Err(WireError::Format);
            }
            parameters.push(name);
        }
        let protected = if profile.has_protected() {
            protection::WireProtection::read(&mut f, len)?
        } else {
            protection::WireProtection::default()
        };
        ranges.push((
            offset..end,
            parameters,
            depth,
            is_async,
            is_generator,
            has_self_binding,
            is_arrow,
            captures_new_target,
            captures_derived_receiver,
            name,
            formals,
            method,
            inherits_home,
            class_role,
            protected,
        ));
        offset = end;
    }
    f.end()?;
    if r.section()?.0 != [0; 4] {
        return Err(WireError::Format);
    }
    let code = r.section()?.0;
    r.end()?;
    if code.len() != offset {
        return Err(WireError::Format);
    }
    let mut script = Vec::new();
    let mut functions = Vec::new();
    let mut template_offsets = Vec::new();
    let mut depths = Vec::with_capacity(entries);
    let mut total = 0;
    let mut regexp_fuel = crate::regexp::TRUSTED_EVENT_LIMIT;
    let mut bigint_width = 0;
    let mut bigint_bodies = Vec::new();
    let mut protected = Vec::new();
    for (
        index,
        (
            range,
            parameters,
            depth,
            is_async,
            is_generator,
            has_self_binding,
            is_arrow,
            captures_new_target,
            captures_derived_receiver,
            name,
            formals,
            method,
            inherits_home,
            class_role,
            wire_tables,
        ),
    ) in ranges.into_iter().enumerate()
    {
        if is_default_constructor(class_role)
            && (!parameters.is_empty()
                || depth != 1
                || code[range.clone()] != DEFAULT_CONSTRUCTOR_BODY)
        {
            return Err(WireError::Format);
        }
        let mut bigint_operands = instructions::BigIntOperands::starting_at(bigint_width);
        let (ops, offsets) = instructions::decode_code_deferred(
            &code[range],
            &table,
            &mut remaining,
            profile,
            &mut regexp_fuel,
            &mut bigint_operands,
        )?;
        bigint_width = bigint_operands.width;
        if profile.supports_bigint_primitive() {
            bigint_bodies.push(bigint_operands);
        }
        total += ops.len();
        if total > MAX_OPS {
            return Err(WireError::Bounds);
        }
        depths.push(depth);
        if profile.has_protected() {
            protected.push(wire_tables.decode(
                &offsets,
                &table,
                &mut remaining,
                is_async,
                profile.has_patterns(),
            )?);
        }
        if profile.supports_template_literals() {
            template_offsets.push(
                if ops.iter().any(|op| {
                    matches!(
                        op,
                        Op::TemplateObject(_)
                            | Op::ForAwaitStep
                            | Op::ClassBegin { .. }
                            | Op::DerivedClassBegin { .. }
                            | Op::ClassMethod { .. }
                            | Op::ClassField { .. }
                            | Op::ClassPrivateMethod { .. }
                            | Op::ClassPrivateField { .. }
                            | Op::ClassStaticBlock(_)
                    )
                }) {
                    offsets
                } else {
                    Vec::new()
                },
            );
        }
        if index == 0 {
            script = ops
        } else {
            functions.push(Function {
                name,
                parameters,
                formals,
                ops,
                is_async,
                is_generator,
                has_self_binding,
                is_arrow,
                captures_new_target,
                captures_derived_receiver,
                method,
                inherits_home,
                class_role,
            });
        }
    }
    if profile.supports_bigint_primitive() {
        debit(bigint_width)?;
        for (operands, ops) in bigint_bodies.into_iter().zip(
            std::iter::once(&mut script).chain(functions.iter_mut().map(|entry| &mut entry.ops)),
        ) {
            operands.materialize(ops);
        }
    }
    let program = ScriptProgram::from_parts(script, functions, profile, BTreeMap::new(), protected);
    let (canonical, indexes) = encode_with_proofs(&program, source, Some(&depths))?;
    if canonical != bytes {
        return Err(WireError::Noncanonical);
    }
    let runtime = indexes
        .runtime
        .expect("wire verification produces runtime proofs");
    Ok(program
        .with_wire_proofs(runtime.suspensions, runtime.protected)
        .with_class_element_indexes(indexes.class_elements)
        .with_derived_arrow_sites(indexes.derived_arrow_sites)
        .with_template_offsets(template_offsets)
        .with_identity(sha256(bytes), *source))
}

pub(crate) fn compartment_grant_key(compartment: u64, source: &[u8; 32], guest: bool) -> PointKey {
    let namespace: &[u8] = if guest { b"admit-guest:" } else { b"admit:" };
    PointKey {
        space: Space::Execution,
        key: [namespace, &compartment.to_be_bytes(), source].concat(),
    }
}

fn target_grant_key(
    group: &mut impl StoreGroup,
    compartment: u64,
    source: &[u8; 32],
    profile: ScriptProfile,
) -> Result<PointKey, StoreError> {
    let guest = profile.has_bindings() && crate::vm::is_guest_compartment(group, compartment)?;
    Ok(compartment_grant_key(compartment, source, guest))
}

pub(crate) fn code_key(identity: &[u8; 32]) -> PointKey {
    PointKey {
        space: Space::Code,
        key: identity.to_vec(),
    }
}

/// Install at a trusted administrative safe point with no active delivery.
pub fn install(
    group: &mut impl StoreGroup,
    compartment: u64,
    artifact: &CompiledArtifact,
) -> Result<(), StoreError> {
    install_for_profile(group, compartment, artifact, ScriptProfile::Core).map_err(|error| {
        match error {
            ProgramError::Store(error) => error,
            error => problem(StoreErrorKind::UnsupportedFormat, format!("{error:?}")),
        }
    })
}

pub(crate) fn load_for_profile(
    bytes: &[u8],
    profile: ScriptProfile,
) -> Result<ScriptProgram, WireError> {
    decode_artifact(bytes, Some(profile))
}

/// Install a verified artifact compatible with the isolate's execution profile.
pub fn install_for_profile(
    group: &mut impl StoreGroup,
    compartment: u64,
    artifact: &CompiledArtifact,
    profile: ScriptProfile,
) -> Result<(), ProgramError> {
    if execution_profile(group)? != profile {
        return Err(WireError::Incompatible.into());
    }
    let key = target_grant_key(group, compartment, &artifact.source, profile)?;
    if key.key.starts_with(b"admit-guest:") {
        return Err(problem(
            StoreErrorKind::Conflict,
            "guest compartment requires receiver admission",
        )
        .into());
    }
    install_at_key(group, key, artifact, profile)
}

pub(crate) fn install_guest_artifact(
    group: &mut impl StoreGroup,
    compartment: u64,
    artifact: &CompiledArtifact,
) -> Result<(), ProgramError> {
    let key = compartment_grant_key(compartment, &artifact.source, true);
    let profile = execution_profile(group)?;
    install_at_key(group, key, artifact, profile)
}

fn install_at_key(
    group: &mut impl StoreGroup,
    key: PointKey,
    artifact: &CompiledArtifact,
    profile: ScriptProfile,
) -> Result<(), ProgramError> {
    load_for_profile(&artifact.bytes, profile)?;
    group.stage_group(&[
        Change::Put(code_key(&artifact.identity), artifact.bytes.clone()),
        Change::Put(key, artifact.identity.to_vec()),
    ])?;
    Ok(())
}

/// Resolve the authentic compiler binding, then verify its exact code on a cold load.
pub fn resolve(
    group: &mut impl StoreGroup,
    compartment: u64,
    source: &str,
) -> Result<ScriptProgram, ProgramError> {
    resolve_for_profile(group, compartment, source, ScriptProfile::Core)
}

pub fn resolve_for_profile(
    group: &mut impl StoreGroup,
    compartment: u64,
    source: &str,
    profile: ScriptProfile,
) -> Result<ScriptProgram, ProgramError> {
    read_granted_code(group, compartment, source, profile)?.verify(profile)
}

pub(crate) struct GrantedCode {
    digest: [u8; 32],
    id: [u8; 32],
    pub(crate) bytes: Vec<u8>,
}

impl GrantedCode {
    pub(crate) fn identity(&self) -> [u8; 32] {
        self.id
    }

    /// Authenticate this source binding and the exact artifact bytes before
    /// reusing an already-paid executable in the current delivery.
    pub(crate) fn authenticate(&self) -> Result<(), ProgramError> {
        if self.bytes.get(24..56) != Some(&self.digest[..]) || sha256(&self.bytes) != self.id {
            return Err(ProgramError::MissingCode);
        }
        Ok(())
    }

    pub(crate) fn verify(self, profile: ScriptProfile) -> Result<ScriptProgram, ProgramError> {
        self.verify_with_bigint_debit(profile, |_| Ok(()))
    }

    pub(crate) fn verify_with_bigint_debit(
        self,
        profile: ScriptProfile,
        debit: impl FnOnce(u64) -> Result<(), WireError>,
    ) -> Result<ScriptProgram, ProgramError> {
        self.authenticate()?;
        Ok(decode_artifact_with_bigint_debit(
            &self.bytes,
            Some(profile),
            debit,
        )?)
    }
}

pub(crate) struct GrantedArtifact {
    digest: [u8; 32],
    id: [u8; 32],
}

impl GrantedArtifact {
    pub(crate) fn identity(&self) -> &[u8; 32] {
        &self.id
    }

    pub(crate) fn read(self, group: &mut impl StoreGroup) -> Result<GrantedCode, ProgramError> {
        let bytes = group
            .read_bounded(&code_key(&self.id), MAX_BYTES)?
            .ok_or(ProgramError::MissingCode)?;
        Ok(GrantedCode {
            digest: self.digest,
            id: self.id,
            bytes,
        })
    }
}

pub(crate) fn read_artifact_len(
    group: &mut impl StoreGroup,
    identity: &[u8; 32],
) -> Result<usize, ProgramError> {
    group
        .read_artifact_len(&code_key(identity), MAX_BYTES)?
        .ok_or(ProgramError::MissingCode)
}

pub(crate) fn resolve_grant(
    group: &mut impl StoreGroup,
    compartment: u64,
    source: &str,
    profile: ScriptProfile,
) -> Result<GrantedArtifact, ProgramError> {
    if execution_profile(group)? != profile {
        return Err(WireError::Incompatible.into());
    }
    let digest = source_digest(source, profile)?;
    let key = target_grant_key(group, compartment, &digest, profile)?;
    let id = group
        .read_bounded(&key, 32)?
        .ok_or(ProgramError::Ungranted)?;
    let id: [u8; 32] = id.try_into().map_err(|_| ProgramError::MissingCode)?;
    Ok(GrantedArtifact { digest, id })
}

/// Check the exact source grant of a verified closure's defining compartment.
pub(crate) fn validate_closure_grant(
    group: &mut impl StoreGroup,
    compartment: u64,
    program: &ScriptProgram,
) -> Result<(), ProgramError> {
    let profile = program.profile();
    if execution_profile(group)? != profile {
        return Err(WireError::Incompatible.into());
    }
    let digest = program.source_digest().ok_or(ProgramError::MissingCode)?;
    let id = program.identity().ok_or(ProgramError::MissingCode)?;
    let key = target_grant_key(group, compartment, &digest, profile)?;
    let grant = group.read_bounded(&key, id.len())?;
    if grant.as_deref() != Some(id.as_slice()) {
        return Err(ProgramError::Ungranted);
    }
    Ok(())
}

pub(crate) fn read_granted_code(
    group: &mut impl StoreGroup,
    compartment: u64,
    source: &str,
    profile: ScriptProfile,
) -> Result<GrantedCode, ProgramError> {
    resolve_grant(group, compartment, source, profile)?.read(group)
}

/// Recover verified executable code for an existing durable closure.
pub(crate) fn resolve_identity_for_profile(
    group: &mut impl StoreGroup,
    id: &[u8; 32],
    profile: ScriptProfile,
) -> Result<ScriptProgram, ProgramError> {
    resolve_identity_with_bigint_debit(group, id, profile, |_| Ok(()))
}

pub(crate) fn resolve_identity_with_bigint_debit(
    group: &mut impl StoreGroup,
    id: &[u8; 32],
    profile: ScriptProfile,
    debit: impl FnOnce(u64) -> Result<(), WireError>,
) -> Result<ScriptProgram, ProgramError> {
    if execution_profile(group)? != profile {
        return Err(WireError::Incompatible.into());
    }
    let code = group
        .read_bounded(&code_key(id), MAX_BYTES)?
        .ok_or(ProgramError::MissingCode)?;
    if sha256(&code) != *id {
        return Err(ProgramError::MissingCode);
    }
    Ok(decode_artifact_with_bigint_debit(
        &code,
        Some(profile),
        debit,
    )?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        compiler::Op,
        store::{MemoryStore, NextHead, Publication, Store},
    };

    fn async_artifact(source: &str) -> CompiledArtifact {
        compile_artifact_for_profile(source, ScriptProfile::Async).unwrap()
    }

    #[test]
    fn async_context_is_lexical_and_respects_line_terminators() {
        let fixture = r"
            let async = 1, await = 2;
            async
            function ordinary(await) { return await; }
            async /* no line break */ function outer(value) {
                function inner(await) { return await; }
                const expression = async function (arg) { return await arg; };
                return await expression(inner(value));
            }
            ordinary(await);
        ";
        let artifact = async_artifact(fixture);
        let program = load_artifact(artifact.bytes()).unwrap();
        assert_eq!(&artifact.bytes()[8..20], &ASYNC_HEADER);
        assert_eq!(program.profile().schedule(), "pigiron-script-work-3");
        assert_eq!(
            program
                .functions()
                .iter()
                .map(|f| f.is_async)
                .collect::<Vec<_>>(),
            [false, true, false, true]
        );
        assert!(!program.ops().contains(&Op::Await));
        for (index, function) in program.functions().iter().enumerate() {
            assert_eq!(function.ops.contains(&Op::Await), index == 1 || index == 3);
        }
        for trivia in [
            "\n",
            "\r\n",
            "\u{2028}",
            "\u{2029}",
            "/*\n*/",
            "// comment\n",
        ] {
            let split = async_artifact(&format!("async{trivia}function ordinary() {{}}"));
            assert!(!load_artifact(split.bytes()).unwrap().functions()[0].is_async);
        }
        for source in [
            "await 1;",
            "async function f(await) {}",
            r"async function f(\u0061wait) {}",
            "async function f() { let await = 1; }",
            r"async function f() { return \u0061wait 1; }",
            "async function f() { function await() {} }",
            "async function f() { function g() { return await 1; } }",
            "async function f() { return new await value; }",
            "if (true) async function f() {}",
        ] {
            assert!(
                matches!(
                    compile_artifact_for_profile(source, ScriptProfile::Async),
                    Err(ProgramError::Compile(CompileError::Syntax))
                ),
                "{source:?}"
            );
        }
        for source in [
            "async function* f() {}",
            "const f = async (arg) => arg;",
            "const object = { async f() {} };",
        ] {
            assert!(
                compile_artifact_for_profile(source, ScriptProfile::Async).is_err(),
                "{source:?}"
            );
        }
        assert!(
            compile_artifact_for_profile("async function f() {}", ScriptProfile::Promise).is_err()
        );
        let ordinary = async_artifact("async function await() { return ({await: 1}).await; }");
        assert!(load_artifact(ordinary.bytes()).is_ok());
    }

    #[test]
    fn await_metadata_describes_the_consumed_operand_and_scope_path() {
        let artifact = async_artifact("async function f() { { let x = 1; return x + await x; } }");
        let program = load_artifact(artifact.bytes()).unwrap();
        let ops = &program.functions()[0].ops;
        let pc = ops.iter().position(|op| *op == Op::Await).unwrap();
        let site = program.await_site(1, pc).unwrap();
        assert_eq!(site.op_index, pc);
        assert_eq!(site.operand_count, 1);
        assert_eq!(site.saved_completion_count, 1);
        assert_eq!(site.scope_entries.len(), 2);
        assert_eq!(site.scope_entries[0], 0);
        assert!(matches!(ops[site.scope_entries[1]], Op::EnterScope(_)));
        assert!(matches!(ops[site.op_index + 1], Op::Binary(_)));
        assert_eq!(
            program.await_site_at_offset(1, site.byte_offset),
            Some(site.clone())
        );
        assert_eq!(program.await_site_at_offset(1, site.byte_offset + 1), None);
        assert_eq!(program.await_site(0, pc), None);
        assert_eq!(program.await_site(1, 0), None);
    }

    #[test]
    fn switch_await_metadata_keeps_test_operands_and_clause_bindings() {
        let artifact = async_artifact(
            "async function f() {
                switch (1) {
                    case 0: break;
                    case await 1: let x = 2; { await x; } break;
                }
            }",
        );
        let program = load_artifact(artifact.bytes()).unwrap();
        let ops = &program.functions()[0].ops;
        let mut sites = ops
            .iter()
            .enumerate()
            .filter(|(_, op)| **op == Op::Await)
            .map(|(pc, _)| program.await_site(1, pc).unwrap());
        let selector = sites.next().unwrap();
        let clause = sites.next().unwrap();
        assert!(sites.next().is_none());
        assert_eq!(selector.operand_count, 2);
        assert_eq!(selector.saved_completion_count, 0);
        assert_eq!(selector.scope_entries.len(), 2);
        assert!(matches!(
            &ops[selector.scope_entries[1]],
            Op::EnterScope(bindings) if bindings.len() == 1 && bindings[0].name == "x"
        ));
        assert_eq!(clause.operand_count, 0);
        assert_eq!(clause.saved_completion_count, 1);
        assert_eq!(clause.scope_entries.len(), 3);
        assert_eq!(&clause.scope_entries[..2], &selector.scope_entries);
    }

    #[test]
    fn profile_three_function_names_use_canonical_text_references() {
        let artifact = async_artifact("async function first(one, two) { return 42; }");
        let bytes = artifact.bytes();
        let entry = 60 + u32::from_le_bytes(bytes[56..60].try_into().unwrap()) as usize + 8;
        let entry_name = entry + 10;
        let function_name = entry_name + 20;
        let program = load_artifact(bytes).unwrap();
        assert_eq!(
            program.functions()[0].name,
            "first".encode_utf16().collect::<Vec<_>>()
        );
        assert_eq!(program.functions()[0].parameters.len(), 2);
        // Number constants sort before strings, so one is an invalid name reference here.
        for (offset, index) in [
            (entry_name, 1u32),
            (function_name, 1),
            (function_name, u32::MAX),
        ] {
            let mut invalid = bytes.to_vec();
            invalid[offset..offset + 4].copy_from_slice(&index.to_le_bytes());
            assert_eq!(load_artifact(&invalid), Err(WireError::Format));
        }
        for profile in [ScriptProfile::Core, ScriptProfile::Promise] {
            let artifact =
                compile_artifact_for_profile("function first(one, two) {}", profile).unwrap();
            assert!(load_artifact(artifact.bytes()).unwrap().functions()[0]
                .name
                .is_empty());
        }
    }

    #[test]
    fn verifier_checks_async_flags_placement_and_await_flow() {
        let artifact = async_artifact("(async function () { return await null; });");
        let bytes = artifact.bytes();
        let constants_len = u32::from_le_bytes(bytes[56..60].try_into().unwrap()) as usize;
        let entry_flags = 60 + constants_len + 4 + 4 + 18;
        let function_flags = entry_flags + 20;
        assert_eq!(&bytes[entry_flags..entry_flags + 2], &[0, 0]);
        assert_eq!(&bytes[function_flags..function_flags + 2], &[1, 0]);
        assert!(bytes.ends_with(&[0x11, 0x35, 0x31]));
        let mut invalid = bytes.to_vec();
        invalid[entry_flags] = 1;
        assert_eq!(load_artifact(&invalid), Err(WireError::Format));
        invalid[entry_flags] = 0;
        invalid[function_flags + 1] = 1;
        assert_eq!(load_artifact(&invalid), Err(WireError::Format));
        invalid[function_flags + 1] = 0;
        invalid[function_flags] = 0;
        assert_eq!(load_artifact(&invalid), Err(WireError::ControlFlow));
        for header in [CORE_HEADER, PROMISE_HEADER] {
            invalid[8..20].copy_from_slice(&header);
            assert_eq!(load_artifact(&invalid), Err(WireError::Incompatible));
            invalid[function_flags] = 1;
            assert_eq!(load_artifact(&invalid), Err(WireError::Format));
            invalid[function_flags] = 0;
        }
        invalid.copy_from_slice(bytes);
        invalid[16] = 3;
        assert_eq!(load_artifact(&invalid), Err(WireError::Incompatible));
        let len = bytes.len();
        invalid.copy_from_slice(bytes);
        invalid[len - 3] = 0x2d; // ResetCompletion leaves no operand for Await.
        assert_eq!(load_artifact(&invalid), Err(WireError::ControlFlow));
        invalid.copy_from_slice(bytes);
        invalid[len - 1] = 0x35; // A final Await lacks a successor.
        assert_eq!(load_artifact(&invalid), Err(WireError::ControlFlow));
        invalid[function_flags] = 0;
        invalid[len - 2] = 0x31; // Await is unreachable and still forbidden here.
        assert_eq!(load_artifact(&invalid), Err(WireError::ControlFlow));
    }

    #[test]
    fn async_source_and_cold_artifacts_require_format_three() {
        let store = MemoryStore::new();
        let mut group = store.begin(None).unwrap();
        let source = "function ordinary() {}";
        let artifact = async_artifact(source);
        let promise = compile_artifact_for_profile(source, ScriptProfile::Promise).unwrap();
        assert_ne!(artifact.source, promise.source);
        assert_ne!(artifact.identity(), promise.identity());
        assert!(install_for_profile(&mut group, 1, &artifact, ScriptProfile::Async).is_err());
        initialize_profile(&mut group, ScriptProfile::Async).unwrap();
        assert!(initialize_profile(&mut group, ScriptProfile::Promise).is_err());
        assert!(group.enable_promise_format().is_err());
        assert!(install_for_profile(&mut group, 1, &promise, ScriptProfile::Async).is_err());
        install_for_profile(&mut group, 1, &artifact, ScriptProfile::Async).unwrap();
        assert!(matches!(
            group.commit(
                NextHead {
                    revision: "async".to_owned(),
                    format_version: ASYNC_FORMAT.to_owned(),
                    consumer: Vec::new(),
                },
                &[],
            ),
            Publication::Committed(_)
        ));
        let mut group = store.begin(Some("async")).unwrap();
        let resolved = resolve_for_profile(&mut group, 1, source, ScriptProfile::Async).unwrap();
        assert_eq!(resolved.identity(), Some(artifact.identity()));
        assert!(resolve_for_profile(&mut group, 1, source, ScriptProfile::Promise).is_err());
        assert!(resolve_for_profile(
            &mut group,
            1,
            "function ordinary() { }",
            ScriptProfile::Async
        )
        .is_err());
        group
            .stage_group(&[Change::Put(
                code_key(&promise.identity()),
                promise.bytes().to_vec(),
            )])
            .unwrap();
        assert!(matches!(
            resolve_identity_for_profile(&mut group, &promise.identity(), ScriptProfile::Async),
            Err(ProgramError::Wire(WireError::Incompatible))
        ));
        group
            .stage_group(&[Change::Put(
                code_key(&artifact.identity()),
                promise.bytes().to_vec(),
            )])
            .unwrap();
        assert!(matches!(
            resolve_identity_for_profile(&mut group, &artifact.identity(), ScriptProfile::Async),
            Err(ProgramError::MissingCode)
        ));
    }

    #[test]
    fn promise_throw_is_terminal_inside_script_and_function_scopes() {
        let source = "function f() { { throw 1, 2 } } { throw f() } 99;";
        let artifact = compile_artifact_for_profile(source, ScriptProfile::Promise).unwrap();
        let program = load_artifact(artifact.bytes()).unwrap();
        assert_eq!(program.profile(), ScriptProfile::Promise);
        assert_eq!(program.ops().last(), Some(&Op::Throw));
        assert_eq!(program.functions()[0].ops.last(), Some(&Op::Throw));
        assert!(!program.ops().contains(&Op::Number(99.0)));
        assert!(matches!(
            compile_artifact(source),
            Err(ProgramError::Compile(CompileError::Unsupported))
        ));

        for whitespace in [
            "\n",
            "\r\n",
            "\u{2028}",
            "\u{2029}",
            "/*\n*/",
            "// comment\n",
        ] {
            let source = format!("throw{whitespace}1;");
            assert!(
                matches!(
                    compile_artifact_for_profile(&source, ScriptProfile::Promise),
                    Err(ProgramError::Compile(CompileError::Syntax))
                ),
                "{source:?}"
            );
        }
        assert!(
            compile_artifact_for_profile("throw /* trivia */ 1", ScriptProfile::Promise).is_ok()
        );
    }

    #[test]
    fn promise_opcode_checks_profile_and_operands_during_verification() {
        let artifact = compile_artifact_for_profile("throw null;", ScriptProfile::Promise).unwrap();
        let mut bytes = artifact.bytes().to_vec();
        assert!(bytes.ends_with(&[0x11, 0x33]));
        bytes[8..20].copy_from_slice(&CORE_HEADER);
        assert_eq!(load_artifact(&bytes), Err(WireError::Incompatible));
        bytes[8..20].copy_from_slice(&PROMISE_HEADER);
        let len = bytes.len();
        // ReturnScript terminates the flow before this Throw opcode.
        bytes[len - 2] = 0x2f;
        assert_eq!(load_artifact(&bytes), Err(WireError::ControlFlow));
        bytes[8..20].copy_from_slice(&CORE_HEADER);
        assert_eq!(load_artifact(&bytes), Err(WireError::Incompatible));
        bytes[8..20].copy_from_slice(&PROMISE_HEADER);
        bytes[len - 2] = 0x2d;
        assert_eq!(load_artifact(&bytes), Err(WireError::ControlFlow));
        bytes[16] = 1;
        assert_eq!(load_artifact(&bytes), Err(WireError::Incompatible));
    }

    #[test]
    fn member_delete_preserves_base_and_raw_key_order() {
        let source = "delete (base()[key()]);";
        let artifact = compile_artifact_for_profile(source, ScriptProfile::Promise).unwrap();
        let program = load_artifact(artifact.bytes()).unwrap();
        assert_eq!(
            program.ops(),
            &[
                Op::EnterScope(Vec::new()),
                Op::Undefined,
                Op::Load("base".to_owned()),
                Op::Call(0),
                Op::Undefined,
                Op::Load("key".to_owned()),
                Op::Call(0),
                Op::Delete,
                Op::SetCompletion,
                Op::ReturnScript,
            ]
        );
        assert!(artifact.bytes().ends_with(&[0x34, 0x2e, 0x2f]));
        let mut bytes = artifact.bytes().to_vec();
        bytes[8..20].copy_from_slice(&CORE_HEADER);
        assert_eq!(load_artifact(&bytes), Err(WireError::Incompatible));
        assert!(matches!(
            compile_artifact(source),
            Err(ProgramError::Compile(CompileError::Unsupported))
        ));
        assert!(matches!(
            compile_artifact_for_profile("delete (((name)));", ScriptProfile::Promise),
            Err(ProgramError::Compile(CompileError::Syntax))
        ));
    }

    #[test]
    fn artifact_grants_and_cold_code_use_the_isolate_profile() {
        let store = MemoryStore::new();
        let mut group = store.begin(None).unwrap();
        let source = "1;";
        let core = compile_artifact(source).unwrap();
        let promise = compile_artifact_for_profile(source, ScriptProfile::Promise).unwrap();
        assert_ne!(core.source, promise.source);
        assert_ne!(core.identity(), promise.identity());
        assert!(install_for_profile(&mut group, 1, &promise, ScriptProfile::Promise).is_err());
        initialize_profile(&mut group, ScriptProfile::Promise).unwrap();
        assert!(initialize_profile(&mut group, ScriptProfile::Core).is_err());
        assert!(install(&mut group, 1, &core).is_err());
        assert!(install_for_profile(&mut group, 1, &core, ScriptProfile::Promise).is_err());
        install_for_profile(&mut group, 1, &promise, ScriptProfile::Promise).unwrap();
        assert!(matches!(
            group.commit(
                NextHead {
                    revision: "1".to_owned(),
                    format_version: PROMISE_FORMAT.to_owned(),
                    consumer: Vec::new(),
                },
                &[],
            ),
            Publication::Committed(_)
        ));
        let mut group = store.begin(Some("1")).unwrap();
        assert_eq!(
            resolve_for_profile(&mut group, 1, source, ScriptProfile::Promise)
                .unwrap()
                .identity(),
            Some(promise.identity())
        );
        assert!(resolve(&mut group, 1, source).is_err());
        assert_eq!(
            resolve_identity_for_profile(&mut group, &promise.identity(), ScriptProfile::Promise)
                .unwrap()
                .identity(),
            Some(promise.identity())
        );
        assert!(matches!(
            resolve_identity_for_profile(&mut group, &promise.identity(), ScriptProfile::Core),
            Err(ProgramError::Wire(WireError::Incompatible))
        ));
        // A corrupt closure can carry a real content address for the wrong profile.
        group
            .stage_group(&[Change::Put(
                code_key(&core.identity()),
                core.bytes().to_vec(),
            )])
            .unwrap();
        assert!(matches!(
            resolve_identity_for_profile(&mut group, &core.identity(), ScriptProfile::Promise),
            Err(ProgramError::Wire(WireError::Incompatible))
        ));
    }

    #[test]
    fn reflection_and_bound_functions_keep_independent_artifacts_and_grants() {
        let older = ScriptProfile::ReflectionKeys;
        let newer = ScriptProfile::BoundFunctions;
        let source = "function f() {} f.bind(null);";
        let first = compile_artifact_for_profile(source, older).unwrap();
        let second = compile_artifact_for_profile(source, newer).unwrap();
        assert_ne!(first.source, second.source);
        assert_ne!(first.identity(), second.identity());
        assert_eq!(
            &second.bytes()[8..20],
            &[1, 0, 13, 0, 1, 0, 0, 0, 255, 31, 0, 0]
        );

        let mut bad_mask = second.bytes().to_vec();
        bad_mask[17] = 15;
        assert!(matches!(
            load_artifact(&bad_mask),
            Err(WireError::Incompatible)
        ));

        for (profile, admitted, other_profile, other, format) in [
            (older, &first, newer, &second, REFLECTION_KEYS_FORMAT),
            (newer, &second, older, &first, BOUND_FUNCTIONS_FORMAT),
        ] {
            let store = MemoryStore::new();
            let mut group = store.begin(None).unwrap();
            initialize_profile(&mut group, profile).unwrap();
            assert!(matches!(
                install_for_profile(&mut group, 1, other, profile),
                Err(ProgramError::Wire(WireError::Incompatible))
            ));
            install_for_profile(&mut group, 1, admitted, profile).unwrap();
            assert!(matches!(
                group.commit(
                    NextHead {
                        revision: "ready".into(),
                        format_version: format.into(),
                        consumer: Vec::new(),
                    },
                    &[]
                ),
                Publication::Committed(_)
            ));
            let mut group = store.begin(Some("ready")).unwrap();
            assert!(initialize_profile(&mut group, other_profile).is_err());
            assert!(matches!(
                resolve_for_profile(&mut group, 1, source, other_profile),
                Err(ProgramError::Wire(WireError::Incompatible))
            ));
            assert_eq!(
                resolve_for_profile(&mut group, 1, source, profile)
                    .unwrap()
                    .identity(),
                Some(admitted.identity())
            );
        }
    }

    // check: WEAK67-TUPLE-1
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn weak_collections_bind_exact_profile_even_without_weak_instructions() {
        let source = "0;";
        let numeric =
            compile_artifact_for_profile(source, ScriptProfile::NumericGlobals66).unwrap();
        let weak = compile_artifact_for_profile(source, ScriptProfile::WeakCollections67).unwrap();
        let mut header = *b"PIGIRON\0\x02\0\x42\0\x01\0\0\0\0\0\0\0";
        assert_eq!(&numeric.bytes()[..20], &header);
        header[10] = 67;
        assert_eq!(&weak.bytes()[..20], &header);
        assert_eq!(
            weak.source,
            [
                36, 241, 154, 77, 98, 131, 138, 177, 209, 101, 181, 53, 27, 65, 87, 187, 39, 71,
                130, 170, 109, 88, 3, 111, 23, 17, 158, 175, 46, 12, 182, 32,
            ]
        );
        assert_ne!(weak.source, numeric.source);

        let store = MemoryStore::new();
        let mut group = store.begin(None).unwrap();
        initialize_profile(&mut group, ScriptProfile::NumericGlobals66).unwrap();
        assert!(matches!(
            install_for_profile(&mut group, 1, &weak, ScriptProfile::NumericGlobals66),
            Err(ProgramError::Wire(WireError::Incompatible))
        ));
        install_for_profile(&mut group, 1, &numeric, ScriptProfile::NumericGlobals66).unwrap();
        assert!(matches!(
            group.commit(
                NextHead {
                    revision: "numeric".into(),
                    format_version: crate::store::NUMERIC_GLOBALS_FORMAT.into(),
                    consumer: Vec::new(),
                },
                &[]
            ),
            Publication::Committed(_)
        ));
        let mut group = store.begin(Some("numeric")).unwrap();
        assert!(initialize_profile(&mut group, ScriptProfile::WeakCollections67).is_err());
        assert!(matches!(
            resolve_for_profile(&mut group, 1, source, ScriptProfile::WeakCollections67),
            Err(ProgramError::Wire(WireError::Incompatible))
        ));
        assert_eq!(
            resolve_for_profile(&mut group, 1, source, ScriptProfile::NumericGlobals66)
                .unwrap()
                .identity(),
            Some(numeric.identity())
        );
    }

    // check: FINALIZE68-TUPLE-1
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn finalization_registry_artifact_requires_explicit_store_admission() {
        let source = "'😀';";
        let profile = ScriptProfile::FinalizationRegistry68;
        let predecessor = ScriptProfile::WeakCollections67;
        assert_eq!(ScriptProfile::from_id(68), Some(profile));
        assert_eq!(profile.schedule(), "pigiron-script-work-68");
        let candidate = compile_artifact_for_profile(source, profile).unwrap();
        let weak = compile_artifact_for_profile(source, predecessor).unwrap();
        assert_eq!(
            &candidate.bytes()[..20],
            b"PIGIRON\0\x02\0\x44\0\x01\0\0\0\0\0\0\0"
        );
        assert_eq!(
            &candidate.bytes()[24..56],
            &[
                0x67, 0xba, 0xa1, 0x72, 0xaf, 0x0c, 0xba, 0x37, 0xb6, 0x7e, 0x15, 0x07, 0x7f, 0x3c,
                0x15, 0x72, 0x2f, 0xb4, 0x64, 0x15, 0x5b, 0x37, 0xec, 0x63, 0xdb, 0x34, 0xd3, 0xb2,
                0xf1, 0x3d, 0x0b, 0x49,
            ]
        );
        assert_ne!(candidate.source, weak.source);
        assert_eq!(&candidate.bytes()[56..], &weak.bytes()[56..]);
        assert_eq!(load_artifact(candidate.bytes()).unwrap().profile(), profile);
        assert!(matches!(
            load_for_profile(candidate.bytes(), predecessor),
            Err(WireError::Incompatible)
        ));
        assert!(matches!(
            load_for_profile(weak.bytes(), profile),
            Err(WireError::Incompatible)
        ));

        for index in [8, 9, 11, 12, 13, 14, 19] {
            let mut crossed = candidate.bytes().to_vec();
            crossed[index] ^= 0x01;
            assert!(matches!(
                load_artifact(&crossed),
                Err(WireError::Incompatible)
            ));
        }

        let scoped = compile_artifact_for_profile("/(?i:a)/.test('A');", profile).unwrap();
        assert_eq!(load_artifact(scoped.bytes()).unwrap().profile(), profile);

        assert_eq!(
            profile_for_format(crate::store::FINALIZATION_CELLS_FORMAT),
            Some(profile)
        );
        let store = MemoryStore::new();
        let mut group = store.begin(None).unwrap();
        assert!(matches!(
            install_for_profile(&mut group, 1, &candidate, profile),
            Err(ProgramError::Wire(WireError::Incompatible))
        ));
        assert_eq!(execution_profile(&mut group).unwrap(), ScriptProfile::Core);
        initialize_profile(&mut group, profile).unwrap();
        install_for_profile(&mut group, 1, &candidate, profile).unwrap();
        assert_eq!(execution_profile(&mut group).unwrap(), profile);
    }

    #[test]
    fn existing_core_grants_pin_the_checkpoint_format() {
        let store = MemoryStore::new();
        let mut group = store.begin(None).unwrap();
        install(&mut group, 1, &compile_artifact("1;").unwrap()).unwrap();
        assert!(initialize_profile(&mut group, ScriptProfile::Promise).is_err());
        assert!(initialize_profile(&mut group, ScriptProfile::Async).is_err());
        assert!(matches!(
            group.commit(
                NextHead {
                    revision: "core".to_owned(),
                    format_version: FORMAT.to_owned(),
                    consumer: Vec::new(),
                },
                &[],
            ),
            Publication::Committed(_)
        ));
        let mut group = store.begin(Some("core")).unwrap();
        assert!(initialize_profile(&mut group, ScriptProfile::Promise).is_err());
        assert!(initialize_profile(&mut group, ScriptProfile::Async).is_err());
        assert!(resolve(&mut group, 1, "1;").is_ok());
    }
}
