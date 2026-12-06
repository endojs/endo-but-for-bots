//! Trusted Script source lowering for the current guest execution milestone.

pub(crate) mod bigint_literal;
mod lexer;
mod protected;
mod regexp_literal;
pub(crate) use parser::{strict_binding_name, strict_reference_name};
pub use protected::*;
pub use regexp_literal::VerifiedRegExpLiteral;
mod parser;

use std::{collections::BTreeMap, sync::Arc};

use lexer::Lexer;
use parser::Parser;

pub const MAX_SOURCE_BYTES: usize = 65_536;
// A tagged call reserves two operand slots for its receiver and callee.
pub(crate) const MAX_TAGGED_TEMPLATE_SEGMENTS: usize = 1022;
// An untagged template retains 2n - 1 parts before concatenation.
pub(crate) const MAX_UNTAGGED_TEMPLATE_SEGMENTS: usize = 512;

/// The Script artifact profile determines the instruction set and work schedule.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u16)]
pub enum ScriptProfile {
    Core = 1,
    Promise = 2,
    Async = 3,
    Exception = 4,
    Bindings = 5,
    Iterators = 6,
    MapIteration = 7,
    BindingPatterns = 8,
    StringIterators = 9,
    PromiseMethods = 10,
    ForIn = 11,
    ReflectionKeys = 12,
    BoundFunctions = 13,
    IterableSpread = 14,
    ObjectRestSpread = 15,
    ObjectMethods = 16,
    ExactMath = 17,
    ArrayMethods = 18,
    GuestSymbols = 19,
    Coalescing = 20,
    Exponentiation = 21,
    Bitwise = 22,
    BoxedScalars = 23,
    DurableSet = 24,
    SetComposition = 25,
    NativeErrors = 26,
    AggregateError = 27,
    Generators = 28,
    PromiseCombinators = 29,
    TemplateLiterals = 30,
    Uint8ArrayIteration = 31,
    BaseClasses = 32,
    NewTarget = 33,
    DerivedClasses = 34,
    ReflectCall = 35,
    ArgumentsObject = 36,
    PublicClassElements = 37,
    PrivateClassElements = 38,
    OptionalChainsAndLogicalAssignment = 39,
    AsyncIteration = 40,
    AsyncGenerators = 41,
    AssignmentPatterns = 42,
    RegExp43 = 43,
    RegExpLookahead44 = 44,
    StringCodeUnits45 = 45,
    BigIntPrimitive46 = 46,
    BigIntArithmetic47 = 47,
    StringCharCodeAt48 = 48,
    ArrayCallbackMethods49 = 49,
    LargeByteViews50 = 50,
    TypedArraySet51 = 51,
    NamedAsyncFunctions52 = 52,
    ArrayReduction53 = 53,
    RegExpProperties54 = 54,
    StringFromCodePoint55 = 55,
    ArrayPrototypeToString56 = 56,
    BigIntObjects57 = 57,
    BigIntComparisons58 = 58,
    BigIntOperators59 = 59,
    ObjectDescriptors60 = 60,
    Json61 = 61,
    Proxy62 = 62,
    ObjectEnumeration63 = 63,
    RegExpModifiers64 = 64,
    ArraySearch65 = 65,
    NumericGlobals66 = 66,
    WeakCollections67 = 67,
    FinalizationRegistry68 = 68,
    FinalizationRegistry69 = 69,
}

impl ScriptProfile {
    pub const fn from_id(id: u16) -> Option<Self> {
        Some(match id {
            1 => Self::Core,
            2 => Self::Promise,
            3 => Self::Async,
            4 => Self::Exception,
            5 => Self::Bindings,
            6 => Self::Iterators,
            7 => Self::MapIteration,
            8 => Self::BindingPatterns,
            9 => Self::StringIterators,
            10 => Self::PromiseMethods,
            11 => Self::ForIn,
            12 => Self::ReflectionKeys,
            13 => Self::BoundFunctions,
            14 => Self::IterableSpread,
            15 => Self::ObjectRestSpread,
            16 => Self::ObjectMethods,
            17 => Self::ExactMath,
            18 => Self::ArrayMethods,
            19 => Self::GuestSymbols,
            20 => Self::Coalescing,
            21 => Self::Exponentiation,
            22 => Self::Bitwise,
            23 => Self::BoxedScalars,
            24 => Self::DurableSet,
            25 => Self::SetComposition,
            26 => Self::NativeErrors,
            27 => Self::AggregateError,
            28 => Self::Generators,
            29 => Self::PromiseCombinators,
            30 => Self::TemplateLiterals,
            31 => Self::Uint8ArrayIteration,
            32 => Self::BaseClasses,
            33 => Self::NewTarget,
            34 => Self::DerivedClasses,
            35 => Self::ReflectCall,
            36 => Self::ArgumentsObject,
            37 => Self::PublicClassElements,
            38 => Self::PrivateClassElements,
            39 => Self::OptionalChainsAndLogicalAssignment,
            40 => Self::AsyncIteration,
            41 => Self::AsyncGenerators,
            42 => Self::AssignmentPatterns,
            43 => Self::RegExp43,
            44 => Self::RegExpLookahead44,
            45 => Self::StringCodeUnits45,
            46 => Self::BigIntPrimitive46,
            47 => Self::BigIntArithmetic47,
            48 => Self::StringCharCodeAt48,
            49 => Self::ArrayCallbackMethods49,
            50 => Self::LargeByteViews50,
            51 => Self::TypedArraySet51,
            52 => Self::NamedAsyncFunctions52,
            53 => Self::ArrayReduction53,
            54 => Self::RegExpProperties54,
            55 => Self::StringFromCodePoint55,
            56 => Self::ArrayPrototypeToString56,
            57 => Self::BigIntObjects57,
            58 => Self::BigIntComparisons58,
            59 => Self::BigIntOperators59,
            60 => Self::ObjectDescriptors60,
            61 => Self::Json61,
            62 => Self::Proxy62,
            #[cfg(not(target_arch = "wasm32"))]
            63 => Self::ObjectEnumeration63,
            #[cfg(not(target_arch = "wasm32"))]
            64 => Self::RegExpModifiers64,
            #[cfg(not(target_arch = "wasm32"))]
            65 => Self::ArraySearch65,
            #[cfg(not(target_arch = "wasm32"))]
            66 => Self::NumericGlobals66,
            #[cfg(not(target_arch = "wasm32"))]
            67 => Self::WeakCollections67,
            #[cfg(not(target_arch = "wasm32"))]
            68 => Self::FinalizationRegistry68,
            #[cfg(not(target_arch = "wasm32"))]
            69 => Self::FinalizationRegistry69,
            _ => return None,
        })
    }

    pub const fn supports_bigint_primitive(self) -> bool {
        self.includes(Self::BigIntPrimitive46)
    }
    pub const fn supports_bigint_arithmetic(self) -> bool {
        self.includes(Self::BigIntArithmetic47)
    }

    // Each Script artifact ABI inherits every feature of the previous ABI.
    pub(crate) const fn includes(self, first: Self) -> bool {
        self as u16 >= first as u16
    }

    pub const fn has_promises(self) -> bool {
        self.includes(Self::Promise)
    }

    pub const fn has_async(self) -> bool {
        self.includes(Self::Async)
    }

    pub const fn has_protected(self) -> bool {
        self.includes(Self::Exception)
    }

    pub const fn has_bindings(self) -> bool {
        self.includes(Self::Bindings)
    }

    pub const fn has_iterators(self) -> bool {
        self.includes(Self::Iterators)
    }

    pub const fn has_indexed_maps(self) -> bool {
        self.includes(Self::MapIteration)
    }

    pub const fn has_patterns(self) -> bool {
        self.includes(Self::BindingPatterns)
    }

    pub const fn has_string_iterators(self) -> bool {
        self.includes(Self::StringIterators)
    }

    pub const fn has_promise_methods(self) -> bool {
        self.includes(Self::PromiseMethods)
    }

    pub const fn has_for_in(self) -> bool {
        self.includes(Self::ForIn)
    }

    pub const fn has_reflection_keys(self) -> bool {
        self.includes(Self::ReflectionKeys)
    }

    pub const fn has_bound_functions(self) -> bool {
        self.includes(Self::BoundFunctions)
    }

    pub const fn has_spread(self) -> bool {
        self.includes(Self::IterableSpread)
    }

    pub const fn has_object_rest_spread(self) -> bool {
        self.includes(Self::ObjectRestSpread)
    }

    pub const fn has_object_methods(self) -> bool {
        self.includes(Self::ObjectMethods)
    }

    pub const fn has_exact_math(self) -> bool {
        self.includes(Self::ExactMath)
    }

    pub const fn has_array_methods(self) -> bool {
        self.includes(Self::ArrayMethods)
    }

    pub const fn has_guest_symbols(self) -> bool {
        self.includes(Self::GuestSymbols)
    }

    pub const fn has_coalescing(self) -> bool {
        self.includes(Self::Coalescing)
    }

    pub const fn has_exponentiation(self) -> bool {
        self.includes(Self::Exponentiation)
    }

    pub const fn has_bitwise(self) -> bool {
        self.includes(Self::Bitwise)
    }

    pub const fn has_boxed_scalars(self) -> bool {
        self.includes(Self::BoxedScalars)
    }

    pub const fn supports_durable_set(self) -> bool {
        self.includes(Self::DurableSet)
    }
    pub const fn supports_set_composition(self) -> bool {
        self.includes(Self::SetComposition)
    }
    pub const fn supports_native_errors(self) -> bool {
        self.includes(Self::NativeErrors)
    }
    pub const fn supports_aggregate_error(self) -> bool {
        self.includes(Self::AggregateError)
    }
    pub const fn supports_generators(self) -> bool {
        self.includes(Self::Generators)
    }

    pub const fn has_promise_combinators(self) -> bool {
        self.includes(Self::PromiseCombinators)
    }

    pub const fn supports_template_literals(self) -> bool {
        self.includes(Self::TemplateLiterals)
    }
    pub const fn supports_uint8array_iteration(self) -> bool {
        self.includes(Self::Uint8ArrayIteration)
    }

    pub const fn supports_base_classes(self) -> bool {
        self.includes(Self::BaseClasses)
    }

    pub const fn supports_new_target(self) -> bool {
        self.includes(Self::NewTarget)
    }

    pub const fn supports_derived_classes(self) -> bool {
        self.includes(Self::DerivedClasses)
    }
    pub const fn supports_reflect_call(self) -> bool {
        self.includes(Self::ReflectCall)
    }
    pub const fn supports_arguments_object(self) -> bool {
        self.includes(Self::ArgumentsObject)
    }

    pub const fn supports_public_class_elements(self) -> bool {
        self.includes(Self::PublicClassElements)
    }

    pub const fn supports_private_class_elements(self) -> bool {
        self.includes(Self::PrivateClassElements)
    }

    pub const fn supports_optional_chains_and_logical_assignment(self) -> bool {
        self.includes(Self::OptionalChainsAndLogicalAssignment)
    }

    pub const fn supports_async_iteration(self) -> bool {
        self.includes(Self::AsyncIteration)
    }

    pub const fn supports_async_generators(self) -> bool {
        self.includes(Self::AsyncGenerators)
    }

    pub const fn supports_named_async_functions(self) -> bool {
        self.includes(Self::NamedAsyncFunctions52)
    }
    pub const fn supports_array_reduction(self) -> bool {
        self.includes(Self::ArrayReduction53)
    }
    pub const fn supports_regexp_properties(self) -> bool {
        self.includes(Self::RegExpProperties54)
    }
    pub const fn supports_string_from_code_point(self) -> bool {
        self.includes(Self::StringFromCodePoint55)
    }
    pub const fn supports_array_prototype_to_string(self) -> bool {
        self.includes(Self::ArrayPrototypeToString56)
    }
    pub const fn has_bigint_objects(self) -> bool {
        self.includes(Self::BigIntObjects57)
    }
    pub const fn has_bigint_comparisons(self) -> bool {
        self.includes(Self::BigIntComparisons58)
    }
    pub const fn has_bigint_operators(self) -> bool {
        self.includes(Self::BigIntOperators59)
    }
    pub const fn has_object_descriptors(self) -> bool {
        self.includes(Self::ObjectDescriptors60)
    }
    pub const fn has_object_enumeration(self) -> bool {
        self.includes(Self::ObjectEnumeration63)
    }
    pub const fn has_proxy(self) -> bool {
        self.includes(Self::Proxy62)
    }

    pub const fn has_json(self) -> bool {
        self.includes(Self::Json61)
    }

    pub const fn supports_assignment_patterns(self) -> bool {
        self.includes(Self::AssignmentPatterns)
    }

    pub const fn has_regexp(self) -> bool {
        self.includes(Self::RegExp43)
    }

    pub(crate) const fn has_weak_collections(self) -> bool {
        self.includes(Self::WeakCollections67)
    }

    pub(crate) const fn manifest(self) -> crate::realm_manifest::RealmManifest {
        if self.includes(Self::FinalizationRegistry68) {
            crate::realm_manifest::RealmManifest::V34
        } else if self.has_weak_collections() {
            crate::realm_manifest::RealmManifest::V33
        } else if self.includes(Self::NumericGlobals66) {
            crate::realm_manifest::RealmManifest::V32
        } else if self.includes(Self::ArraySearch65) {
            crate::realm_manifest::RealmManifest::V31
        } else if self.has_object_enumeration() {
            crate::realm_manifest::RealmManifest::V30
        } else if self.has_proxy() {
            crate::realm_manifest::RealmManifest::V29
        } else if self.has_json() {
            crate::realm_manifest::RealmManifest::V28
        } else if self.has_object_descriptors() {
            crate::realm_manifest::RealmManifest::V27
        } else if self.has_bigint_objects() {
            crate::realm_manifest::RealmManifest::V26
        } else if self.supports_array_prototype_to_string() {
            crate::realm_manifest::RealmManifest::V25
        } else if self.supports_string_from_code_point() {
            crate::realm_manifest::RealmManifest::V24
        } else if self.supports_array_reduction() {
            crate::realm_manifest::RealmManifest::V23
        } else if self.includes(Self::TypedArraySet51) {
            crate::realm_manifest::RealmManifest::V22
        } else if self.includes(Self::ArrayCallbackMethods49) {
            crate::realm_manifest::RealmManifest::V21
        } else if self.includes(Self::StringCharCodeAt48) {
            crate::realm_manifest::RealmManifest::V20
        } else if self.includes(Self::StringCodeUnits45) {
            crate::realm_manifest::RealmManifest::V19
        } else if self.has_regexp() {
            crate::realm_manifest::RealmManifest::V18
        } else if self.supports_async_generators() {
            crate::realm_manifest::RealmManifest::V17
        } else if self.supports_reflect_call() {
            crate::realm_manifest::RealmManifest::V16
        } else if self.supports_uint8array_iteration() {
            crate::realm_manifest::RealmManifest::V15
        } else if self.has_promise_combinators() {
            crate::realm_manifest::RealmManifest::V14
        } else if self.supports_generators() {
            crate::realm_manifest::RealmManifest::V13
        } else if self.supports_set_composition() {
            crate::realm_manifest::RealmManifest::V12
        } else if self.supports_durable_set() {
            crate::realm_manifest::RealmManifest::V11
        } else if self.has_boxed_scalars() {
            crate::realm_manifest::RealmManifest::V10
        } else if self.has_exponentiation() {
            crate::realm_manifest::RealmManifest::V9
        } else if self.has_array_methods() {
            crate::realm_manifest::RealmManifest::V8
        } else if self.has_exact_math() {
            crate::realm_manifest::RealmManifest::V7
        } else if self.has_reflection_keys() {
            crate::realm_manifest::RealmManifest::V6
        } else if self.has_promise_methods() {
            crate::realm_manifest::RealmManifest::V5
        } else if self.has_string_iterators() {
            crate::realm_manifest::RealmManifest::V4
        } else if self.has_indexed_maps() {
            crate::realm_manifest::RealmManifest::V3
        } else if self.has_iterators() {
            crate::realm_manifest::RealmManifest::V2
        } else {
            crate::realm_manifest::RealmManifest::V1
        }
    }

    pub const fn schedule(self) -> &'static str {
        match self {
            Self::Core => "pigiron-script-work-1",
            Self::Promise => "pigiron-script-work-2",
            Self::Async => "pigiron-script-work-3",
            Self::Exception => "pigiron-script-work-4",
            Self::Bindings => "pigiron-script-work-5",
            Self::Iterators => "pigiron-script-work-6",
            Self::MapIteration => "pigiron-script-work-7",
            Self::BindingPatterns => "pigiron-script-work-8",
            Self::StringIterators => "pigiron-script-work-9",
            Self::PromiseMethods => "pigiron-script-work-10",
            Self::ForIn => "pigiron-script-work-11",
            Self::ReflectionKeys => "pigiron-script-work-12",
            Self::BoundFunctions => "pigiron-script-work-13",
            Self::IterableSpread => "pigiron-script-work-14",
            Self::ObjectRestSpread => "pigiron-script-work-15",
            Self::ObjectMethods => "pigiron-script-work-16",
            Self::ExactMath => "pigiron-script-work-17",
            Self::ArrayMethods => "pigiron-script-work-18",
            Self::GuestSymbols => "pigiron-script-work-19",
            Self::Coalescing => "pigiron-script-work-20",
            Self::Exponentiation => "pigiron-script-work-21",
            Self::Bitwise => "pigiron-script-work-22",
            Self::BoxedScalars => "pigiron-script-work-23",
            Self::DurableSet => "pigiron-script-work-24",
            Self::SetComposition => "pigiron-script-work-25",
            Self::NativeErrors => "pigiron-script-work-26",
            Self::AggregateError => "pigiron-script-work-27",
            Self::Generators => "pigiron-script-work-28",
            Self::PromiseCombinators => "pigiron-script-work-29",
            Self::TemplateLiterals => "pigiron-script-work-30",
            Self::Uint8ArrayIteration => "pigiron-script-work-31",
            Self::BaseClasses => "pigiron-script-work-32",
            Self::NewTarget => "pigiron-script-work-33",
            Self::DerivedClasses => "pigiron-script-work-34",
            Self::ReflectCall => "pigiron-script-work-35",
            Self::ArgumentsObject => "pigiron-script-work-36",
            Self::PublicClassElements => "pigiron-script-work-37",
            Self::PrivateClassElements => "pigiron-script-work-38",
            Self::OptionalChainsAndLogicalAssignment => "pigiron-script-work-39",
            Self::AsyncIteration => "pigiron-script-work-40",
            Self::AsyncGenerators => "pigiron-script-work-41",
            Self::AssignmentPatterns => "pigiron-script-work-42",
            Self::RegExp43 => "pigiron-script-work-43",
            Self::RegExpLookahead44 => "pigiron-script-work-44",
            Self::StringCodeUnits45 => "pigiron-script-work-45",
            Self::BigIntPrimitive46 => "pigiron-script-work-46",
            Self::BigIntArithmetic47 => "pigiron-script-work-47",
            Self::StringCharCodeAt48 => "pigiron-script-work-48",
            Self::ArrayCallbackMethods49 => "pigiron-script-work-49",
            Self::LargeByteViews50 => "pigiron-script-work-50",
            Self::TypedArraySet51 => "pigiron-script-work-51",
            Self::NamedAsyncFunctions52 => "pigiron-script-work-52",
            Self::ArrayReduction53 => "pigiron-script-work-53",
            Self::RegExpProperties54 => "pigiron-script-work-54",
            Self::StringFromCodePoint55 => "pigiron-script-work-55",
            Self::ArrayPrototypeToString56 => "pigiron-script-work-56",
            Self::BigIntObjects57 => "pigiron-script-work-57",
            Self::BigIntComparisons58 => "pigiron-script-work-58",
            Self::BigIntOperators59 => "pigiron-script-work-59",
            Self::ObjectDescriptors60 => "pigiron-script-work-60",
            Self::Json61 => "pigiron-script-work-61",
            Self::Proxy62 => "pigiron-script-work-62",
            Self::ObjectEnumeration63 => "pigiron-script-work-63",
            Self::RegExpModifiers64 => "pigiron-script-work-64",
            Self::ArraySearch65 => "pigiron-script-work-65",
            Self::NumericGlobals66 => "pigiron-script-work-66",
            Self::WeakCollections67 => "pigiron-script-work-67",
            Self::FinalizationRegistry68 => "pigiron-script-work-68",
            Self::FinalizationRegistry69 => "pigiron-script-work-69",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum CompileError {
    Syntax,
    /// A missing or invalid target in a recognized strict assignment, update, or for-of head.
    AssignmentTargetSyntax,
    /// A lexical error proved by the strict NumericLiteral grammar.
    NumericLiteralSyntax,
    /// A lexical or strict early error proved by the StringLiteral grammar.
    StringLiteralSyntax,
    HashbangSyntax,
    /// A parse error proved by the recognized destructuring assignment grammar.
    AssignmentPatternSyntax,
    /// A parse error proved by the recognized template grammar.
    TemplateSyntax,
    /// A parse error proved by the recognized new.target grammar.
    NewTargetSyntax,
    /// An import.meta expression is outside its permitted Module goal.
    ImportMetaSyntax,
    /// A return statement is outside a function body or inside a class static block.
    ReturnContextSyntax,
    /// A syntax error proved by the recognized arrow production.
    ArrowSyntax,
    /// A parse error proved by the recognized coalescing production.
    CoalescingSyntax,
    /// A parse error proved by the recognized optional-chain grammar.
    OptionalChainSyntax,
    /// A strict early error proved by the recognized logical-assignment grammar.
    LogicalAssignmentSyntax,
    /// A strict early error in the recognized exponentiation production.
    ExponentiationSyntax,
    /// A strict early error proved by the bitwise grammar.
    BitwiseSyntax,
    /// A syntax error proved by the recognized binding or formal grammar.
    BindingSyntax,
    /// A grammar or declaration conflict proved in a recognized switch CaseBlock.
    SwitchSyntax,
    /// A strict early error in a recognized production and its half-open source byte span.
    ForInSyntax {
        rule: ForInError,
        start: usize,
        end: usize,
    },
    /// A strict early error proved in a recognized for-await-of head.
    AsyncIterationSyntax,
    /// A syntax error proved in the AwaitExpression or await identifier grammar.
    AwaitSyntax,
    /// The second ProtoSetter key in a recognized object initializer.
    DuplicateProtoSetter {
        start: usize,
        end: usize,
    },
    /// An early error in a recognized method or Super production.
    ObjectMethodSyntax,
    /// An early error proved by the public base class grammar.
    ClassSyntax,
    GeneratorSyntax,
    /// A lexical, flags, or pattern error proved by the RegExp frontend.
    RegExpSyntax,
    /// A RegExp pattern whose validity or execution is outside this profile.
    RegExpUnsupported,
    /// A trusted RegExp leaf returned an impossible result.
    RegExpInvariant,
    Unsupported,
    SourceLimit,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ForInError {
    DeclarationInitializer,
    MultipleDeclarations,
    InvalidAssignmentTarget,
    InvalidBinding,
    DuplicateLexicalName,
    LexicalBodyConflict,
    InvalidLabelledTransfer,
    InvalidAwait,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unary {
    Not,
    Plus,
    Minus,
    Void,
    Typeof,
    BitNot,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Binary {
    Add,
    Subtract,
    Multiply,
    Divide,
    Remainder,
    Less,
    LessEqual,
    Greater,
    GreaterEqual,
    StrictEqual,
    StrictNotEqual,
    Equal,
    NotEqual,
    Instanceof,
    In,
    Exponentiate,
    BitAnd,
    BitOr,
    BitXor,
    ShiftLeft,
    ShiftRight,
    UnsignedShiftRight,
}

impl Binary {
    fn is_basic_arithmetic(self) -> bool {
        matches!(
            self,
            Self::Add | Self::Subtract | Self::Multiply | Self::Divide | Self::Remainder
        )
    }

    pub(crate) const fn is_bitwise(self) -> bool {
        matches!(
            self,
            Self::BitAnd
                | Self::BitOr
                | Self::BitXor
                | Self::ShiftLeft
                | Self::ShiftRight
                | Self::UnsignedShiftRight
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UpdateMode {
    PrefixIncrement,
    PrefixDecrement,
    PostfixIncrement,
    PostfixDecrement,
}

impl UpdateMode {
    fn super_finish_mode(self) -> u8 {
        match self {
            Self::PrefixIncrement => 5,
            Self::PrefixDecrement => 6,
            Self::PostfixIncrement => 7,
            Self::PostfixDecrement => 8,
        }
    }

    pub(crate) fn from_super_finish_mode(mode: u8) -> Option<Self> {
        match mode {
            5 => Some(Self::PrefixIncrement),
            6 => Some(Self::PrefixDecrement),
            7 => Some(Self::PostfixIncrement),
            8 => Some(Self::PostfixDecrement),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Binding {
    pub name: String,
    pub mutable: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BindingMode {
    Initialize,
    Assign,
}

/// Suffix operands held live across an object assignment-pattern extraction.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum PatternAssignmentReference {
    Private = 1,
    Public = 2,
    Super = 3,
}

impl PatternAssignmentReference {
    pub const fn width(self, derived_receiver: bool) -> usize {
        match self {
            Self::Private => 1,
            Self::Public => 2,
            Self::Super => 2 + derived_receiver as usize,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FormalLayout {
    pub arity: usize,
    pub fixed: usize,
    pub has_rest: bool,
    pub contains_expression: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpreadKind {
    Call,
    Construct,
    Array,
    SuperCall,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MethodKind {
    Ordinary,
    Getter,
    Setter,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClassRole {
    ExplicitConstructor,
    DefaultConstructor,
    ExplicitDerivedConstructor,
    DefaultDerivedConstructor,
    Member,
    FieldInitializer,
    StaticBlock,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ClassName {
    FieldKey,
    Binding,
    Inferred(Vec<u16>),
    Computed,
}

/// Codec selector for a private async-generator frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum AsyncGeneratorMode {
    Entry = 0x00,
    PlainValue = 0x01,
    PlainRequest = 0x02,
    PlainReturn = 0x03,
    DelegatedNext = 0x04,
    DelegatedThrow = 0x05,
    DelegatedReturn = 0x06,
    DelegatedRequest = 0x07,
    DelegatedUnwrap = 0x08,
    DelegatedAbsentReturn = 0x09,
    DelegatedMissingThrowClose = 0x0a,
    BodyReturn = 0x0b,
    BodyAwait = 0x0c,
    LoopStep = 0x0d,
    LoopClose = 0x0e,
}

impl TryFrom<u8> for AsyncGeneratorMode {
    type Error = ();

    fn try_from(value: u8) -> Result<Self, Self::Error> {
        match value {
            0x00 => Ok(Self::Entry),
            0x01 => Ok(Self::PlainValue),
            0x02 => Ok(Self::PlainRequest),
            0x03 => Ok(Self::PlainReturn),
            0x04 => Ok(Self::DelegatedNext),
            0x05 => Ok(Self::DelegatedThrow),
            0x06 => Ok(Self::DelegatedReturn),
            0x07 => Ok(Self::DelegatedRequest),
            0x08 => Ok(Self::DelegatedUnwrap),
            0x09 => Ok(Self::DelegatedAbsentReturn),
            0x0a => Ok(Self::DelegatedMissingThrowClose),
            0x0b => Ok(Self::BodyReturn),
            0x0c => Ok(Self::BodyAwait),
            0x0d => Ok(Self::LoopStep),
            0x0e => Ok(Self::LoopClose),
            _ => Err(()),
        }
    }
}

impl AsyncGeneratorMode {
    fn matches(self, op: &Op) -> bool {
        match self {
            Self::Entry => matches!(op, Op::AsyncGeneratorStart),
            Self::PlainValue | Self::PlainRequest | Self::PlainReturn => {
                matches!(op, Op::AsyncGeneratorYield)
            }
            Self::DelegatedNext
            | Self::DelegatedThrow
            | Self::DelegatedReturn
            | Self::DelegatedRequest
            | Self::DelegatedUnwrap
            | Self::DelegatedAbsentReturn
            | Self::DelegatedMissingThrowClose => matches!(op, Op::AsyncGeneratorDelegate),
            Self::BodyReturn => matches!(op, Op::AsyncGeneratorReturn),
            Self::BodyAwait => matches!(op, Op::Await),
            Self::LoopStep => matches!(op, Op::ForAwaitStep),
            // Close requires an additional verified acquire and unwind selector.
            Self::LoopClose => false,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Op {
    TemplateToString,
    TemplateConcat(u32),
    TemplateObject(Vec<TemplateSegment>),
    Undefined,
    Null,
    Bool(bool),
    Number(f64),
    BigInt(Arc<[u8]>),
    String(Vec<u16>),
    RegExpLiteral(VerifiedRegExpLiteral),
    This,
    LoadNewTarget,
    EnterScope(Vec<Binding>),
    /// Lexical declarations, selected hoisted functions, and remaining var names.
    InstantiateBody(Vec<Binding>, Vec<(String, u32)>, Vec<String>),
    UpdateName(UpdateMode, String),
    UpdateMember(UpdateMode),
    LeaveScope,
    Load(String),
    ResolveTypeof(String),
    Initialize(String),
    Store(String),
    Object,
    Array(u32),
    Key,
    Get,
    Set,
    GetMemberReference,
    SetMemberReference,
    Delete,
    Define(Vec<u16>),
    Dup,
    Dup2,
    Pop,
    Unary(Unary),
    Binary(Binary),
    Jump(u32),
    JumpIfFalse(u32),
    JumpIfTrue(u32),
    JumpIfNotNullish(u32),
    LogicalMemberBranch {
        mode: u8,
        target: u32,
    },
    Call(u32),
    Construct(u32),
    PushCompletion,
    MergeCompletion,
    ResetCompletion,
    SetCompletion,
    ReturnScript,
    MakeFunction(u32),
    DeclareGlobalFunction(String),
    ReturnFunction,
    Throw,
    Await,
    GeneratorStart,
    AsyncGeneratorStart,
    AsyncGeneratorYield,
    AsyncGeneratorDelegate,
    AsyncGeneratorReturn,
    Yield,
    YieldDelegate,
    EnterTry(u32),
    CatchEntry(u32),
    FinallyEntry(u32),
    EndPhase(u32),
    Break(u32),
    Continue(u32),
    ReceiveTransfer(u32, TransferKind),
    ForOfAcquire(u32),
    ForOfStep,
    ForOfRepeat,
    ForAwaitAcquire(u32),
    ForAwaitStep,
    ForAwaitRepeat,
    ForInAcquire(u32),
    ForInStep,
    ForInRepeat,
    ForOfHeadName(String),
    ForOfSetMember,
    PatternAcquire(u32),
    PatternNext(bool),
    PatternArrayRest,
    PatternEnd,
    PatternObject,
    PatternKey,
    PatternGet(u32, bool),
    PatternGetWithReference(u32, bool, PatternAssignmentReference),
    PatternObjectRest(u32),
    PatternObjectRestWithReference(u32, PatternAssignmentReference),
    GetNameReference(String),
    SetNameReference(u32),
    PatternResolve(BindingMode, String),
    PatternBind,
    FormalValue,
    FormalRest,
    FinishFormals,
    /// Open a private list builder with the matching SpreadEnd instruction index.
    SpreadBegin(SpreadKind, u32),
    SpreadAppend,
    SpreadIterate,
    SpreadHoles(u32),
    SpreadEnd,
    /// Open a private object literal with the matching End instruction index.
    ObjectLiteralBegin(u32),
    ObjectLiteralDefine(Vec<u16>),
    ObjectLiteralSpread,
    ObjectLiteralSetPrototype,
    ObjectLiteralEnd,
    ObjectLiteralKey,
    ObjectLiteralDefineComputed,
    ObjectLiteralMakeNamed(u32),
    ObjectLiteralMethod(u32),
    SuperReference(u8),
    SuperGet(u8),
    SuperFinish(u8),
    SuperHeadBegin,
    ClassBegin {
        end: u32,
        constructor: u32,
        binding: Option<String>,
        name: ClassName,
    },
    DerivedClassBegin {
        end: u32,
        constructor: u32,
        binding: Option<String>,
        name: ClassName,
        heritage: u32,
    },
    DerivedClassHeritage,
    SuperCallBegin {
        end: u32,
    },
    SuperCall(u32),
    SuperReceiverBegin {
        end: u32,
    },
    ClassKey,
    ClassMethod {
        function: u32,
        is_static: bool,
        key: Option<Vec<u16>>,
    },
    ClassField {
        initializer: Option<u32>,
        is_static: bool,
        key: Option<Vec<u16>>,
    },
    ClassPrivateMethod {
        function: u32,
        is_static: bool,
        name: Vec<u16>,
    },
    ClassPrivateField {
        initializer: Option<u32>,
        is_static: bool,
        name: Vec<u16>,
    },
    PrivateGet(Vec<u16>),
    PrivateSet {
        name: Vec<u16>,
        mode: u8,
    },
    PrivateIn(Vec<u16>),
    PrivateUpdate {
        name: Vec<u16>,
        mode: u8,
    },
    ClassStaticBlock(u32),
    ClassFieldMakeNamed(u32),
    ClassEnd,
    Nop,
}

impl Op {
    pub(crate) fn pattern_assignment_reference(&self) -> Option<PatternAssignmentReference> {
        match self {
            Self::PatternGetWithReference(_, _, reference)
            | Self::PatternObjectRestWithReference(_, reference) => Some(*reference),
            _ => None,
        }
    }
}

/// A template's cooked text, or Undefined for an invalid escape, and its raw text.
pub type TemplateSegment = (Option<Vec<u16>>, Vec<u16>);

/// A guest function body with its compiled strict parameter names.
#[derive(Clone, Debug, PartialEq)]
pub struct Function {
    /// The display name for async-capable profiles in JavaScript string code units.
    pub name: Vec<u16>,
    pub parameters: Vec<String>,
    pub formals: Option<FormalLayout>,
    pub is_async: bool,
    pub is_generator: bool,
    /// Whether calls use the lexical receiver and omit an implicit arguments binding.
    pub is_arrow: bool,
    /// Whether an arrow needs the enclosing activation’s new.target value.
    pub captures_new_target: bool,
    /// Whether an arrow uses or forwards a derived activation receiver binding.
    pub captures_derived_receiver: bool,
    /// Whether the name creates an immutable binding in the closure's capture.
    pub has_self_binding: bool,
    pub method: Option<MethodKind>,
    pub inherits_home: bool,
    pub class_role: Option<ClassRole>,
    pub ops: Vec<Op>,
}

/// Verified layout of an activation at a suspension instruction.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AwaitSite {
    pub op_index: usize,
    /// The current statement completion must be Empty at this site.
    pub requires_empty_completion: bool,
    pub byte_offset: u32,
    pub operand_count: usize,
    pub saved_completion_count: usize,
    /// Local scope openers, outermost first. The call's parameter scope is implicit.
    /// A separate formal var scope has synthetic opener `function.ops.len() + 1`.
    pub scope_entries: Vec<usize>,
    pub active_regions: Vec<ActiveRegion>,
    /// Live enumeration and iterator records, outermost first.
    pub active_loops: Vec<ActiveLoop>,
    pub active_patterns: Vec<ActivePattern>,
    pub active_spreads: Vec<ActiveSpread>,
    pub active_object_literals: Vec<ActiveObjectLiteral>,
    pub active_classes: Vec<ActiveClass>,
    pub expression_operands: Vec<(usize, ExpressionOperandKind)>,
    /// Outstanding private resolves in oldest-first order.
    pub binding_references: Vec<BindingReference>,
    /// Refined operand kinds indexed from the bottom of the ordinary operand stack.
    pub operand_kinds: Vec<(usize, PatternOperandKind)>,
    /// Retained operands proved to be Strings at every incoming edge.
    pub string_operands: Vec<usize>,
    pending: Option<PendingRelation>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Suspension {
    pub(crate) op_index: usize,
    pub(crate) requires_empty_completion: bool,
    pub(crate) byte_offset: u32,
    pub(crate) operand_count: usize,
    pub(crate) saved_completion_count: usize,
    pub(crate) scope: Option<usize>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct SuspensionMap {
    pub(crate) sites: Vec<Suspension>,
    /// Each close has a layout key distinct from the decoded op indexes.
    pub(crate) close_sites: BTreeMap<CloseSelector, (usize, Suspension)>,
    pub(crate) protected: BTreeMap<usize, (Option<usize>, PendingRelation)>,
    pub(crate) phase_layouts: Vec<Option<(Option<usize>, ActiveRegion)>>,
    pub(crate) loop_paths: BTreeMap<usize, usize>,
    pub(crate) loop_layouts: BTreeMap<usize, (Option<usize>, ActiveLoop)>,
    pub(crate) expression_layouts: BTreeMap<usize, Vec<(usize, ExpressionOperandKind)>>,
    pub(crate) object_literal_layouts: BTreeMap<usize, Vec<ActiveObjectLiteral>>,
    pub(crate) class_layouts: BTreeMap<usize, Vec<ActiveClass>>,
    pub(crate) spread_layouts: BTreeMap<usize, Vec<ActiveSpread>>,
    pub(crate) binding_layouts: BTreeMap<usize, BindingSuspension>,
    pub(crate) string_layouts: BTreeMap<usize, Vec<usize>>,
    pub(crate) scope_parents: BTreeMap<usize, Option<usize>>,
}

/// Instruction and loop acquire indexes, followed by the pending completion selector.
pub(crate) type CloseSelector = (usize, usize, CompletionKind, Option<usize>);

impl SuspensionMap {
    fn materialize(&self, site: &Suspension, key: usize) -> AwaitSite {
        let mut scope = site.scope;
        let mut scope_entries = Vec::new();
        while let Some(entry) = scope {
            scope_entries.push(entry);
            scope = self.scope_parents[&entry];
        }
        scope_entries.reverse();
        let protected = self.protected.get(&key);
        let mut phase = protected.and_then(|(phase, _)| *phase);
        let mut active_regions = Vec::new();
        while let Some(id) = phase {
            let (parent, region) = self.phase_layouts[id].unwrap();
            active_regions.push(region);
            phase = parent;
        }
        active_regions.reverse();
        let mut active_loops = Vec::new();
        let mut path = self.loop_paths.get(&key).copied();
        while let Some(id) = path {
            let (parent, layout) = self.loop_layouts[&id];
            active_loops.push(layout);
            path = parent;
        }
        active_loops.reverse();
        let binding = self.binding_layouts.get(&key);
        AwaitSite {
            op_index: site.op_index,
            requires_empty_completion: site.requires_empty_completion,
            byte_offset: site.byte_offset,
            operand_count: site.operand_count,
            saved_completion_count: site.saved_completion_count,
            scope_entries,
            active_regions,
            active_loops,
            expression_operands: self
                .expression_layouts
                .get(&key)
                .cloned()
                .unwrap_or_default(),
            active_object_literals: self
                .object_literal_layouts
                .get(&key)
                .cloned()
                .unwrap_or_default(),
            active_classes: self.class_layouts.get(&key).cloned().unwrap_or_default(),
            active_spreads: self.spread_layouts.get(&key).cloned().unwrap_or_default(),
            active_patterns: binding.map_or_else(Vec::new, |b| b.patterns.clone()),
            binding_references: binding.map_or_else(Vec::new, |b| b.references.clone()),
            operand_kinds: binding.map_or_else(Vec::new, |b| b.operands.clone()),
            string_operands: self.string_layouts.get(&key).cloned().unwrap_or_default(),
            pending: protected.map(|(_, relation)| relation.clone()),
        }
    }
}

/// Script instructions and their artifact-local function bodies.
#[derive(Clone, Debug, PartialEq)]
pub struct ScriptProgram {
    ops: Vec<Op>,
    functions: Vec<Function>,
    identity: Option<[u8; 32]>,
    source_digest: Option<[u8; 32]>,
    profile: ScriptProfile,
    suspensions: BTreeMap<usize, SuspensionMap>,
    protected: Vec<Protection>,
    template_offsets: Vec<Vec<u32>>,
    derived_arrow_sites: Vec<Option<DerivedArrowSite>>,
    class_element_indexes: ClassElementIndexes,
    bigint_literal_width: u64,
}

/// Verified lexical creation site and explicit derived constructor of an arrow.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DerivedArrowSite {
    pub owner: u32,
    pub op_index: usize,
    pub constructor: u32,
}

/// Verified instruction indexes for one class evaluation site.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ClassElementPlan {
    pub discovery: Vec<usize>,
    pub instance_fields: Vec<usize>,
    pub static_elements: Vec<usize>,
    pub computed_fields: Vec<usize>,
    pub computed_static_fields: Vec<usize>,
    pub(crate) computed_prefix_lengths: Vec<usize>,
    pub private_declarations: Vec<PrivateDeclaration>,
    pub private_method_halves: Vec<usize>,
    pub instance_private_methods: Vec<u32>,
    pub static_private_methods: Vec<u32>,
    pub(crate) private_method_prefix_lengths: Vec<usize>,
}

impl ClassElementPlan {
    pub fn computed_prefix(&self, ordinal: usize) -> Option<&[usize]> {
        self.computed_fields
            .get(..*self.computed_prefix_lengths.get(ordinal)?)
    }

    pub fn private_method_prefix(&self, ordinal: usize) -> Option<&[usize]> {
        self.private_method_halves
            .get(..*self.private_method_prefix_lengths.get(ordinal)?)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrivateDeclaration {
    pub name: Vec<u16>,
    pub is_static: bool,
    pub field: Option<usize>,
    pub method: Option<usize>,
    pub getter: Option<usize>,
    pub setter: Option<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct PrivateOwner {
    pub entry: u32,
    pub opener: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PrivateUse {
    pub owner: PrivateOwner,
    pub capture: usize,
    pub frame_slot: usize,
    pub ordinal: u32,
    pub(crate) local_scope: Option<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PrivateCapture {
    pub owner: PrivateOwner,
    pub position: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct PrivateCaptureLink {
    pub(crate) capture: PrivateCapture,
    pub(crate) parent: Option<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct PrivateFrameScopeLink {
    pub(crate) slot: usize,
    pub(crate) parent: Option<usize>,
}

/// Exact class declaration site of a private entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClassElementSite {
    pub owner: u32,
    pub opener: usize,
    pub site: usize,
    pub is_static: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct ClassElementIndexes {
    pub(crate) plans: BTreeMap<(u32, usize), ClassElementPlan>,
    pub(crate) owners: BTreeMap<(u32, usize), usize>,
    pub(crate) private_sites: Vec<Option<ClassElementSite>>,
    pub(crate) arrow_homes: Vec<Option<ClassElementSite>>,
    pub(crate) synthetic_new_targets: Vec<bool>,
    pub(crate) private_declaration_sites: BTreeMap<(u32, usize), u32>,
    pub(crate) private_uses: BTreeMap<(u32, usize), PrivateUse>,
    pub(crate) private_capture_links: Vec<PrivateCaptureLink>,
    pub(crate) private_capture_heads: Vec<Option<usize>>,
    pub(crate) private_capture_counts: Vec<usize>,
    pub(crate) private_frame_scope_links: Vec<PrivateFrameScopeLink>,
    #[cfg(all(feature = "gc-queries", not(target_arch = "wasm32")))]
    pub(crate) capture_path_heads: Vec<Option<usize>>,
    #[cfg(all(feature = "gc-queries", not(target_arch = "wasm32")))]
    pub(crate) capture_path_links: Vec<CapturePathLink>,
}

#[cfg(all(feature = "gc-queries", not(target_arch = "wasm32")))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct CapturePathLink {
    pub(crate) parent: Option<usize>,
    pub(crate) position: usize,
    pub(crate) entry: u32,
    pub(crate) anchor: usize,
}

impl ScriptProgram {
    pub(crate) fn from_parts(
        ops: Vec<Op>,
        functions: Vec<Function>,
        profile: ScriptProfile,
        suspensions: BTreeMap<usize, SuspensionMap>,
        protected: Vec<Protection>,
    ) -> Self {
        let bigint_literal_width = ops
            .iter()
            .chain(functions.iter().flat_map(|function| &function.ops))
            .filter_map(|op| match op {
                Op::BigInt(payload) => Some(bigint_literal::operand_width(payload.len())),
                _ => None,
            })
            .sum();
        Self {
            ops,
            functions,
            bigint_literal_width,
            identity: None,
            source_digest: None,
            profile,
            suspensions,
            protected,
            template_offsets: Vec::new(),
            derived_arrow_sites: Vec::new(),
            class_element_indexes: ClassElementIndexes::default(),
        }
    }

    pub(crate) fn with_wire_proofs(
        mut self,
        suspensions: BTreeMap<usize, SuspensionMap>,
        protected: Vec<Protection>,
    ) -> Self {
        self.suspensions = suspensions;
        self.protected = protected;
        self
    }

    pub(crate) fn with_template_offsets(mut self, offsets: Vec<Vec<u32>>) -> Self {
        self.template_offsets = offsets;
        self
    }

    pub(crate) fn with_derived_arrow_sites(mut self, sites: Vec<Option<DerivedArrowSite>>) -> Self {
        self.derived_arrow_sites = sites;
        self
    }

    /// Find the verified creation site of a receiver-capturing arrow.
    pub fn derived_arrow_site(&self, entry: u32) -> Option<DerivedArrowSite> {
        self.derived_arrow_sites
            .get(entry as usize)
            .copied()
            .flatten()
    }

    pub(crate) fn with_class_element_indexes(mut self, indexes: ClassElementIndexes) -> Self {
        self.class_element_indexes = indexes;
        self
    }

    pub fn class_element_plan(&self, owner: u32, opener: usize) -> Option<&ClassElementPlan> {
        self.class_element_indexes.plans.get(&(owner, opener))
    }

    pub fn class_element_owner(&self, owner: u32, site: usize) -> Option<usize> {
        self.class_element_indexes
            .owners
            .get(&(owner, site))
            .copied()
    }

    pub fn class_private_declaration(&self, owner: u32, site: usize) -> Option<u32> {
        self.class_element_indexes
            .private_declaration_sites
            .get(&(owner, site))
            .copied()
    }

    pub fn private_use(&self, entry: u32, pc: usize) -> Option<PrivateUse> {
        self.class_element_indexes
            .private_uses
            .get(&(entry, pc))
            .copied()
    }

    /// Iterate over the captured private owners, starting at the innermost.
    pub fn private_captures(&self, entry: u32) -> impl Iterator<Item = PrivateCapture> + '_ {
        let indexes = &self.class_element_indexes;
        let mut head = indexes
            .private_capture_heads
            .get(entry as usize)
            .copied()
            .flatten();
        std::iter::from_fn(move || {
            let link = indexes.private_capture_links[head?];
            head = link.parent;
            Some(link.capture)
        })
    }

    pub fn private_capture_count(&self, entry: u32) -> Option<usize> {
        self.class_element_indexes
            .private_capture_counts
            .get(entry as usize)
            .copied()
    }

    /// Innermost materialized capture in this verified native finalization Code entry.
    #[cfg(all(feature = "gc-queries", not(target_arch = "wasm32")))]
    pub(crate) fn capture_path_head(&self, entry: u32) -> Option<usize> {
        self.class_element_indexes
            .capture_path_heads
            .get(entry as usize)
            .copied()
            .flatten()
    }

    /// Resolve one shared capture link and borrow its ordinary declarations.
    /// Other materialized scopes still occupy their physical positions.
    #[cfg(all(feature = "gc-queries", not(target_arch = "wasm32")))]
    pub(crate) fn capture_path_link(
        &self,
        id: usize,
    ) -> Option<(Option<usize>, usize, &[Binding])> {
        let link = self
            .class_element_indexes
            .capture_path_links
            .get(id.checked_sub(1)?)?;
        let ops = match link.entry.checked_sub(1) {
            Some(function) => &self.functions.get(function as usize)?.ops,
            None => &self.ops,
        };
        let declarations: &[Binding] = match ops.get(link.anchor) {
            Some(Op::InstantiateBody(bindings, ..) | Op::EnterScope(bindings)) => bindings,
            _ => &[],
        };
        Some((link.parent, link.position, declarations))
    }

    /// Visit the materialized prefix through the selected class scope, in
    /// descending frame-slot order.
    pub fn private_frame_scope_slots(
        &self,
        entry: u32,
        use_site: PrivateUse,
    ) -> impl Iterator<Item = usize> + '_ {
        let mut head = use_site.local_scope;
        let inherited = if head.is_some() {
            self.private_capture_count(entry).unwrap_or(0)
        } else {
            use_site.capture + 1
        };
        std::iter::from_fn(move || {
            let link = self.class_element_indexes.private_frame_scope_links[head?];
            head = link.parent;
            Some(link.slot)
        })
        .chain((0..inherited).rev())
    }

    pub fn class_private_site(&self, entry: u32) -> Option<ClassElementSite> {
        self.class_element_indexes
            .private_sites
            .get(entry as usize)
            .copied()
            .flatten()
    }

    pub fn class_arrow_home(&self, entry: u32) -> Option<ClassElementSite> {
        self.class_element_indexes
            .arrow_homes
            .get(entry as usize)
            .copied()
            .flatten()
    }

    pub fn class_arrow_new_target_is_synthetic(&self, entry: u32) -> bool {
        self.class_element_indexes
            .synthetic_new_targets
            .get(entry as usize)
            .copied()
            .unwrap_or(false)
    }

    fn function_ops(&self, function: u32) -> Option<&[Op]> {
        if function == 0 {
            Some(&self.ops)
        } else {
            Some(&self.functions.get((function - 1) as usize)?.ops)
        }
    }

    /// Find the function-relative wire offset of a verified tagged template.
    pub fn template_site_offset(&self, function: u32, op_index: usize) -> Option<u32> {
        let offsets = self.template_offsets.get(function as usize)?;
        let offset = *offsets.get(op_index)?;
        matches!(
            self.function_ops(function)?.get(op_index)?,
            Op::TemplateObject(_)
        )
        .then_some(offset)
    }

    /// Find the decoded text of a verified tagged template at a wire offset.
    pub fn template_at_offset(
        &self,
        function: u32,
        byte_offset: u32,
    ) -> Option<&[TemplateSegment]> {
        let offsets = self.template_offsets.get(function as usize)?;
        let index = offsets.binary_search(&byte_offset).ok()?;
        let Op::TemplateObject(segments) = self.function_ops(function)?.get(index)? else {
            return None;
        };
        Some(segments)
    }

    pub(crate) fn with_identity(mut self, identity: [u8; 32], source: [u8; 32]) -> Self {
        self.identity = Some(identity);
        self.source_digest = Some(source);
        self
    }

    pub(crate) fn source_digest(&self) -> Option<[u8; 32]> {
        self.source_digest
    }

    pub fn identity(&self) -> Option<[u8; 32]> {
        self.identity
    }

    pub fn profile(&self) -> ScriptProfile {
        self.profile
    }

    pub fn functions(&self) -> &[Function] {
        &self.functions
    }

    /// Find a suspension in a verified artifact by its one-based function index and
    /// instruction index.
    pub fn await_site(&self, function: usize, op_index: usize) -> Option<AwaitSite> {
        let entry = self.functions.get(function.checked_sub(1)?)?;
        if !entry.is_async {
            return None;
        }
        if !matches!(entry.ops.get(op_index), Some(Op::Await)) {
            return None;
        }
        self.suspension_site(function, op_index)
    }

    /// Find the verified pre-head suspension of an async iterator step.
    pub fn for_await_step_site(&self, function: usize, op_index: usize) -> Option<AwaitSite> {
        let entry = self.functions.get(function.checked_sub(1)?)?;
        if !entry.is_async || !matches!(entry.ops.get(op_index), Some(Op::ForAwaitStep)) {
            return None;
        }
        self.suspension_site(function, op_index)
    }

    /// Find a step consumer by its function-relative wire offset.
    pub fn for_await_step_site_at_offset(
        &self,
        function: usize,
        byte_offset: u32,
    ) -> Option<AwaitSite> {
        let offsets = self.template_offsets.get(function)?;
        let index = offsets.binary_search(&byte_offset).ok()?;
        self.for_await_step_site(function, index)
    }

    /// Find the suspension after the closing iterator and its child state are consumed.
    pub fn for_await_close_site(
        &self,
        function: usize,
        origin: usize,
        acquire: usize,
        kind: CompletionKind,
        target: Option<usize>,
    ) -> Option<AwaitSite> {
        let suspensions = self.suspensions.get(&function)?;
        let (key, site) = suspensions
            .close_sites
            .get(&(origin, acquire, kind, target))?;
        Some(suspensions.materialize(site, *key))
    }

    /// Find a close proof by untagged origin and acquire wire offsets.
    pub fn for_await_close_site_at_offset(
        &self,
        function: usize,
        origin_offset: u32,
        acquire_offset: u32,
        kind: CompletionKind,
        target: Option<usize>,
    ) -> Option<AwaitSite> {
        let offsets = self.template_offsets.get(function)?;
        let origin = offsets.binary_search(&origin_offset).ok()?;
        let acquire = offsets.binary_search(&acquire_offset).ok()?;
        self.for_await_close_site(function, origin, acquire, kind, target)
    }

    fn suspension_site(&self, function: usize, op_index: usize) -> Option<AwaitSite> {
        let suspensions = self.suspensions.get(&function)?;
        let index = suspensions
            .sites
            .binary_search_by_key(&op_index, |site| site.op_index)
            .ok()?;
        let site = &suspensions.sites[index];
        Some(suspensions.materialize(site, site.op_index))
    }

    /// Find a suspension in a verified artifact by its function-relative wire offset.
    pub fn await_site_at_offset(&self, function: usize, byte_offset: u32) -> Option<AwaitSite> {
        let entry = self.functions.get(function.checked_sub(1)?)?;
        if !entry.is_async {
            return None;
        }
        let site = self.suspension_site_at_offset(function, byte_offset)?;
        matches!(entry.ops.get(site.op_index), Some(Op::Await)).then_some(site)
    }

    /// Find the proven site for an async generator's private suspension mode.
    /// Use `for_await_close_site` for LoopClose, which also needs the acquire and
    /// unwind selectors.
    pub fn async_generator_site(
        &self,
        function: usize,
        op_index: usize,
        mode: AsyncGeneratorMode,
    ) -> Option<AwaitSite> {
        let entry = self.functions.get(function.checked_sub(1)?)?;
        if !entry.is_async || !entry.is_generator || !mode.matches(entry.ops.get(op_index)?) {
            return None;
        }
        self.suspension_site(function, op_index)
    }

    /// Find the proven site for a private mode at a function-relative wire offset.
    pub fn async_generator_site_at_offset(
        &self,
        function: usize,
        byte_offset: u32,
        mode: AsyncGeneratorMode,
    ) -> Option<AwaitSite> {
        let entry = self.functions.get(function.checked_sub(1)?)?;
        if !entry.is_async || !entry.is_generator {
            return None;
        }
        let site = self.suspension_site_at_offset(function, byte_offset)?;
        mode.matches(entry.ops.get(site.op_index)?).then_some(site)
    }

    /// Find a verified generator suspension by its one-based function index and instruction index.
    pub fn generator_site(&self, function: usize, op_index: usize) -> Option<AwaitSite> {
        let entry = self.functions.get(function.checked_sub(1)?)?;
        if !entry.is_generator || entry.is_async {
            return None;
        }
        self.suspension_site(function, op_index)
    }

    /// Find a verified generator suspension by its function-relative wire offset.
    pub fn generator_site_at_offset(&self, function: usize, byte_offset: u32) -> Option<AwaitSite> {
        let entry = self.functions.get(function.checked_sub(1)?)?;
        if !entry.is_generator || entry.is_async {
            return None;
        }
        self.suspension_site_at_offset(function, byte_offset)
    }

    fn suspension_site_at_offset(&self, function: usize, byte_offset: u32) -> Option<AwaitSite> {
        let suspensions = self.suspensions.get(&function)?;
        let index = suspensions
            .sites
            .binary_search_by_key(&byte_offset, |site| site.byte_offset)
            .ok()?;
        let site = &suspensions.sites[index];
        Some(suspensions.materialize(site, site.op_index))
    }

    pub fn regions(&self, function: usize) -> &[Region] {
        self.protected
            .get(function)
            .map_or(&[], |tables| &tables.regions)
    }

    pub fn for_of_loop(&self, function: usize, acquire: usize) -> Option<&ForOfLoop> {
        self.loop_interval(function, acquire)
            .filter(|interval| interval.kind == LoopKind::ForOf)
    }

    pub fn super_key_is_canonical(&self, function: usize, index: usize) -> bool {
        self.protected
            .get(function)
            .is_some_and(|protection| protection.canonical_super_keys.contains(&index))
    }

    pub fn object_literal_begin_offset(&self, function: usize, begin: usize) -> Option<u32> {
        self.protected
            .get(function)?
            .object_literal_offsets
            .get(&begin)
            .copied()
    }

    pub fn class_site_offset(&self, function: usize, index: usize) -> Option<u32> {
        self.protected
            .get(function)?
            .class_offsets
            .get(&index)
            .copied()
    }

    pub fn class_site_at_offset(&self, function: u32, byte_offset: u32) -> Option<(usize, &Op)> {
        let offsets = self.template_offsets.get(function as usize)?;
        let index = offsets.binary_search(&byte_offset).ok()?;
        self.class_site_offset(function as usize, index)?;
        Some((index, self.function_ops(function)?.get(index)?))
    }

    pub fn class_method_owner(&self, function: usize, method: usize) -> Option<usize> {
        self.protected
            .get(function)?
            .class_method_owners
            .get(&method)
            .copied()
    }

    pub fn spread_begin_offset(&self, function: usize, begin: usize) -> Option<u32> {
        self.protected
            .get(function)?
            .spread_offsets
            .get(&begin)
            .copied()
    }

    pub fn loop_interval(&self, function: usize, acquire: usize) -> Option<&LoopInterval> {
        self.protected.get(function)?.loops.get(&acquire)
    }

    pub fn destinations(&self, function: usize) -> &[Destination] {
        self.protected
            .get(function)
            .map_or(&[], |tables| &tables.destinations)
    }

    pub fn destination_scope_depth(&self, function: usize, destination: usize) -> Option<usize> {
        self.protected
            .get(function)?
            .destination_depths
            .get(destination)
            .copied()
            .flatten()
    }

    pub fn bigint_literal_width(&self) -> u64 {
        self.bigint_literal_width
    }

    pub fn ops(&self) -> &[Op] {
        &self.ops
    }
}

pub fn compile_script(source: &str) -> Result<ScriptProgram, CompileError> {
    compile_script_for_profile(source, ScriptProfile::Core)
}

pub fn compile_script_for_profile(
    source: &str,
    profile: ScriptProfile,
) -> Result<ScriptProgram, CompileError> {
    if source.len() > MAX_SOURCE_BYTES {
        return Err(CompileError::SourceLimit);
    }
    let lexer = Lexer::new(source)
        .with_private_identifiers(profile.supports_private_class_elements())
        .with_bigint(profile.supports_bigint_primitive())
        .with_string_literal_diagnostics(profile.includes(ScriptProfile::Proxy62))
        .with_script_hashbang(profile.includes(ScriptProfile::Proxy62));
    let parser = if profile.has_regexp() {
        Parser::new_regexp(source, lexer, profile)
    } else {
        Parser::new(
            lexer.tokenize(profile.supports_template_literals())?,
            profile,
        )
    };
    let (ops, functions, protected) = parser.script()?;
    let program = ScriptProgram::from_parts(ops, functions, profile, BTreeMap::new(), protected);
    if program.bigint_literal_width() > bigint_literal::MAX_BIGINT_LITERAL_WIDTH {
        return Err(CompileError::SourceLimit);
    }
    Ok(program)
}
