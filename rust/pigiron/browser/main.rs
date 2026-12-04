#![forbid(unsafe_code)]

use pigiron::{
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    store::{
        browser::{read_frame, write_frame, BrowserStore},
        transfer::LogicalCheckpoint,
        Change, MemoryStore, NextHead, PointKey, Publication, Space, Store, StoreErrorKind,
        StoreGroup, AGGREGATE_ERROR_CONSUMER_MESSAGE_DELIVERY_FORMAT, AGGREGATE_ERROR_FORMAT,
        ARGUMENTS_OBJECT_CONSUMER_MESSAGE_DELIVERY_FORMAT, ARGUMENTS_OBJECT_FORMAT,
        ARRAY_METHODS_FORMAT, ARRAY_PROTOTYPE_TO_STRING_CONSUMER_MESSAGE_DELIVERY_FORMAT,
        ARRAY_PROTOTYPE_TO_STRING_FORMAT, ARRAY_REDUCTION_CONSUMER_MESSAGE_DELIVERY_FORMAT,
        ARRAY_REDUCTION_FORMAT, ASSIGNMENT_PATTERNS_CONSUMER_MESSAGE_DELIVERY_FORMAT,
        ASSIGNMENT_PATTERNS_FORMAT, ASYNC_FORMAT,
        ASYNC_GENERATORS_CONSUMER_MESSAGE_DELIVERY_FORMAT, ASYNC_GENERATORS_FORMAT,
        ASYNC_ITERATION_CONSUMER_MESSAGE_DELIVERY_FORMAT, ASYNC_ITERATION_FORMAT,
        BASE_CLASSES_CONSUMER_MESSAGE_DELIVERY_FORMAT, BASE_CLASSES_FORMAT,
        BIGINT_COMPARISONS_CONSUMER_MESSAGE_DELIVERY_FORMAT, BIGINT_COMPARISONS_FORMAT,
        BIGINT_OBJECTS_CONSUMER_MESSAGE_DELIVERY_FORMAT, BIGINT_OBJECTS_FORMAT,
        BIGINT_OPERATORS_CONSUMER_MESSAGE_DELIVERY_FORMAT, BIGINT_OPERATORS_FORMAT,
        BINDINGS_FORMAT, BINDING_PATTERNS_FORMAT, BITWISE_CONSUMER_MESSAGE_DELIVERY_FORMAT,
        BITWISE_FORMAT, BOUND_FUNCTIONS_FORMAT, BOXED_SCALARS_CONSUMER_MESSAGE_DELIVERY_FORMAT,
        BOXED_SCALARS_FORMAT, COALESCING_FORMAT, CONSUMER_MESSAGE_DELIVERY_FORMAT,
        DERIVED_CLASSES_CONSUMER_MESSAGE_DELIVERY_FORMAT, DERIVED_CLASSES_FORMAT,
        DURABLE_SET_CONSUMER_MESSAGE_DELIVERY_FORMAT, DURABLE_SET_FORMAT, EXACT_MATH_FORMAT,
        EXCEPTION_FORMAT, EXPONENTIATION_FORMAT, FOR_IN_FORMAT,
        GENERATORS_CONSUMER_MESSAGE_DELIVERY_FORMAT, GENERATORS_FORMAT, GUEST_SYMBOLS_FORMAT,
        ITERATORS_FORMAT, JSON_CONSUMER_MESSAGE_DELIVERY_FORMAT, JSON_FORMAT,
        LARGE_BYTE_VIEWS_CONSUMER_MESSAGE_DELIVERY_FORMAT, LARGE_BYTE_VIEWS_FORMAT,
        MAP_ITERATION_FORMAT, NAMED_ASYNC_FUNCTIONS_CONSUMER_MESSAGE_DELIVERY_FORMAT,
        NAMED_ASYNC_FUNCTIONS_FORMAT, NATIVE_ERRORS_CONSUMER_MESSAGE_DELIVERY_FORMAT,
        NATIVE_ERRORS_FORMAT, NEW_TARGET_CONSUMER_MESSAGE_DELIVERY_FORMAT, NEW_TARGET_FORMAT,
        OBJECT_DESCRIPTORS_CONSUMER_MESSAGE_DELIVERY_FORMAT, OBJECT_DESCRIPTORS_FORMAT,
        OBJECT_METHODS_FORMAT, OBJECT_REST_SPREAD_FORMAT,
        OPTIONAL_CHAINS_AND_LOGICAL_ASSIGNMENT_CONSUMER_MESSAGE_DELIVERY_FORMAT,
        OPTIONAL_CHAINS_AND_LOGICAL_ASSIGNMENT_FORMAT,
        PRIVATE_CLASS_ELEMENTS_CONSUMER_MESSAGE_DELIVERY_FORMAT, PRIVATE_CLASS_ELEMENTS_FORMAT,
        PROMISE_COMBINATORS_CONSUMER_MESSAGE_DELIVERY_FORMAT, PROMISE_COMBINATORS_FORMAT,
        PROMISE_METHODS_FORMAT, PROXY_CONSUMER_MESSAGE_DELIVERY_FORMAT, PROXY_FORMAT,
        PUBLIC_CLASS_ELEMENTS_CONSUMER_MESSAGE_DELIVERY_FORMAT, PUBLIC_CLASS_ELEMENTS_FORMAT,
        REFLECT_CALL_CONSUMER_MESSAGE_DELIVERY_FORMAT, REFLECT_CALL_FORMAT,
        REGEXP_CONSUMER_MESSAGE_DELIVERY_FORMAT,
        REGEXP_PROPERTIES_CONSUMER_MESSAGE_DELIVERY_FORMAT, REGEXP_PROPERTIES_FORMAT,
        SET_COMPOSITION_CONSUMER_MESSAGE_DELIVERY_FORMAT, SET_COMPOSITION_FORMAT, SPREAD_FORMAT,
        STRING_FROM_CODE_POINT_CONSUMER_MESSAGE_DELIVERY_FORMAT, STRING_FROM_CODE_POINT_FORMAT,
        STRING_ITERATORS_FORMAT, TEMPLATE_LITERALS_CONSUMER_MESSAGE_DELIVERY_FORMAT,
        TEMPLATE_LITERALS_FORMAT, UINT8ARRAY_ITERATION_CONSUMER_MESSAGE_DELIVERY_FORMAT,
        UINT8ARRAY_ITERATION_FORMAT,
    },
    vm::{
        admit_guest_compartment, create_aggregate_error_compartment,
        create_arguments_object_compartment, create_array_methods_compartment,
        create_array_prototype_to_string_compartment, create_array_reduction_compartment,
        create_assignment_patterns_compartment, create_async_compartment,
        create_async_generators_compartment, create_async_iteration_compartment,
        create_base_classes_compartment, create_bigint_comparisons_compartment,
        create_bigint_objects_compartment, create_bigint_operators_compartment,
        create_binding_pattern_compartment, create_bindings_compartment,
        create_bitwise_compartment, create_bound_functions_compartment,
        create_boxed_scalars_compartment, create_coalescing_compartment,
        create_derived_classes_compartment, create_durable_set_compartment,
        create_exact_math_compartment, create_exception_compartment,
        create_exponentiation_compartment, create_for_in_compartment,
        create_generators_compartment, create_guest_symbols_compartment,
        create_iterator_compartment, create_json_compartment, create_large_byte_views_compartment,
        create_map_iteration_compartment, create_named_async_functions_compartment,
        create_native_errors_compartment, create_new_target_compartment,
        create_object_descriptors_compartment, create_object_methods_compartment,
        create_object_rest_spread_compartment,
        create_optional_chains_and_logical_assignment_compartment,
        create_private_class_elements_compartment, create_promise_combinators_compartment,
        create_promise_methods_compartment, create_proxy_compartment,
        create_public_class_elements_compartment, create_reflect_call_compartment,
        create_regexp_compartment, create_regexp_properties_compartment,
        create_set_composition_compartment, create_spread_compartment,
        create_string_from_code_point_compartment, create_string_iterator_compartment,
        create_template_literals_compartment, create_uint8array_iteration_compartment,
        initialize_consumer_for_profile, open_consumer, recover_resolver, release_resolver,
        retain_resolver, run_delivery, run_resolver_delivery, DeliveryProgress, Endowment,
        FuelAccounting, Lineage, Origin, PinEntropy, Scalar,
    },
};
use serde_json::{json, Value};

#[path = "dense-byte-hardening-fixture.rs"]
mod dense_byte_hardening;

#[path = "large-byte-views-fixture.rs"]
mod large_byte_views;

#[path = "regexp-consumer-fixture.rs"]
mod regexp_consumer;

#[path = "array-string-fixture.rs"]
mod array_string;
#[path = "bigint-comparisons-fixture.rs"]
mod bigint_comparisons;
#[path = "bigint-objects-fixture.rs"]
mod bigint_objects;
#[path = "bigint-operators-fixture.rs"]
mod bigint_operators;
#[path = "json-fixture.rs"]
mod json_guest;

#[path = "object-descriptors-fixture.rs"]
mod object_descriptors;
#[path = "regexp-properties-fixture.rs"]
mod regexp_properties;
#[path = "string-from-code-point-fixture.rs"]
mod string_from_code_point;

mod asynchronous {
    include!("async-fixture.rs");
}

mod protected {
    include!("protected-fixture.rs");
}

mod bindings {
    include!("bindings-fixture.rs");
}

mod iterators {
    include!("iterators-fixture.rs");
}

mod binary {
    include!("binary-fixture.rs");
}

mod map {
    include!("map-fixture.rs");
}

mod patterns {
    include!("pattern-fixture.rs");
}

mod string_iterators {
    include!("string-iterator-fixture.rs");
}

mod promise_methods {
    include!("promise-methods-fixture.rs");
}

mod for_in {
    include!("for-in-fixture.rs");
}

mod bound_functions {
    include!("bound-functions-fixture.rs");
}

mod spread {
    include!("spread-fixture.rs");
}

mod object_rest_spread {
    include!("object-rest-spread-fixture.rs");
}

mod object_methods {
    include!("object-methods-fixture.rs");
}

mod exact_math {
    include!("exact-math-fixture.rs");
}

mod array_methods {
    include!("array-methods-fixture.rs");
}

mod array_reduction {
    include!("array-reduction-fixture.rs");
}

mod guest_symbols {
    include!("guest-symbols-fixture.rs");
}

mod coalescing {
    include!("coalescing-fixture.rs");
}
mod exponentiation {
    include!("exponentiation-fixture.rs");
}

mod bitwise {
    include!("bitwise-fixture.rs");
}

struct Fixture {
    profile: ScriptProfile,
    format: &'static str,
    setup: &'static str,
    settle: &'static str,
    verify: &'static str,
}

const ASYNC: Fixture = Fixture {
    profile: ScriptProfile::Async,
    format: ASYNC_FORMAT,
    setup: asynchronous::SETUP,
    settle: asynchronous::SETTLE,
    verify: asynchronous::VERIFY,
};
const PROTECTED: Fixture = Fixture {
    profile: ScriptProfile::Exception,
    format: EXCEPTION_FORMAT,
    setup: protected::SETUP,
    settle: protected::SETTLE,
    verify: protected::VERIFY,
};
const BINDINGS: Fixture = Fixture {
    profile: ScriptProfile::Bindings,
    format: BINDINGS_FORMAT,
    setup: bindings::SETUP,
    settle: bindings::SETTLE,
    verify: bindings::VERIFY,
};
const ITERATORS: Fixture = Fixture {
    profile: ScriptProfile::Iterators,
    format: ITERATORS_FORMAT,
    setup: iterators::SETUP,
    settle: iterators::SETTLE,
    verify: iterators::VERIFY,
};
const BINARY: Fixture = Fixture {
    profile: ScriptProfile::Iterators,
    format: ITERATORS_FORMAT,
    setup: binary::SETUP,
    settle: binary::SETTLE,
    verify: binary::VERIFY,
};

const INDEXED_MAP: Fixture = Fixture {
    profile: ScriptProfile::MapIteration,
    format: MAP_ITERATION_FORMAT,
    setup: map::SETUP,
    settle: map::SETTLE,
    verify: map::VERIFY,
};

const PATTERNS: Fixture = Fixture {
    profile: ScriptProfile::BindingPatterns,
    format: BINDING_PATTERNS_FORMAT,
    setup: patterns::SETUP,
    settle: patterns::SETTLE,
    verify: patterns::VERIFY,
};

const STRING_ITERATORS: Fixture = Fixture {
    profile: ScriptProfile::StringIterators,
    format: STRING_ITERATORS_FORMAT,
    setup: string_iterators::SETUP,
    settle: string_iterators::SETTLE,
    verify: string_iterators::VERIFY,
};

const PROMISE_METHODS: Fixture = Fixture {
    profile: ScriptProfile::PromiseMethods,
    format: PROMISE_METHODS_FORMAT,
    setup: "",
    settle: promise_methods::SETTLE,
    verify: promise_methods::VERIFY,
};

const FOR_IN: Fixture = Fixture {
    profile: ScriptProfile::ForIn,
    format: FOR_IN_FORMAT,
    setup: for_in::SETUP,
    settle: for_in::SETTLE,
    verify: for_in::VERIFY,
};

const BOUND_FUNCTIONS: Fixture = Fixture {
    profile: ScriptProfile::BoundFunctions,
    format: BOUND_FUNCTIONS_FORMAT,
    setup: bound_functions::SETUP,
    settle: bound_functions::SETTLE,
    verify: bound_functions::VERIFY,
};

const SPREAD: Fixture = Fixture {
    profile: ScriptProfile::IterableSpread,
    format: SPREAD_FORMAT,
    setup: spread::SETUP,
    settle: spread::SETTLE,
    verify: spread::VERIFY,
};

const OBJECT_REST_SPREAD: Fixture = Fixture {
    profile: ScriptProfile::ObjectRestSpread,
    format: OBJECT_REST_SPREAD_FORMAT,
    setup: object_rest_spread::SETUP,
    settle: object_rest_spread::SETTLE,
    verify: object_rest_spread::VERIFY,
};

const OBJECT_METHODS: Fixture = Fixture {
    profile: ScriptProfile::ObjectMethods,
    format: OBJECT_METHODS_FORMAT,
    setup: object_methods::SETUP,
    settle: object_methods::SETTLE,
    verify: object_methods::VERIFY,
};

const EXACT_MATH: Fixture = Fixture {
    profile: ScriptProfile::ExactMath,
    format: EXACT_MATH_FORMAT,
    setup: exact_math::SETUP,
    settle: exact_math::SETTLE,
    verify: exact_math::VERIFY,
};

const ARRAY_METHODS: Fixture = Fixture {
    profile: ScriptProfile::ArrayMethods,
    format: ARRAY_METHODS_FORMAT,
    setup: array_methods::SETUP,
    settle: array_methods::SETTLE,
    verify: array_methods::VERIFY,
};

const GUEST_SYMBOLS: Fixture = Fixture {
    profile: ScriptProfile::GuestSymbols,
    format: GUEST_SYMBOLS_FORMAT,
    setup: guest_symbols::SETUP,
    settle: guest_symbols::SETTLE,
    verify: guest_symbols::VERIFY,
};

const COALESCING: Fixture = Fixture {
    profile: ScriptProfile::Coalescing,
    format: COALESCING_FORMAT,
    setup: coalescing::SETUP,
    settle: coalescing::SETTLE,
    verify: coalescing::VERIFY,
};
const EXPONENTIATION: Fixture = Fixture {
    profile: ScriptProfile::Exponentiation,
    format: EXPONENTIATION_FORMAT,
    setup: exponentiation::SETUP,
    settle: exponentiation::SETTLE,
    verify: exponentiation::VERIFY,
};

const BITWISE: Fixture = Fixture {
    profile: ScriptProfile::Bitwise,
    format: BITWISE_FORMAT,
    setup: bitwise::SETUP,
    settle: bitwise::SETTLE,
    verify: bitwise::VERIFY,
};

const DURABLE_SET: Fixture = Fixture {
    profile: ScriptProfile::DurableSet,
    format: DURABLE_SET_FORMAT,
    setup: "
        let resumeSet;
        const ready = new Promise(resolve => { resumeSet = resolve; });
        const member = {};
        const set = new Set([member]);
        const cursor = set.entries();
        const first = cursor.next();
        (async function () {
            await ready;
            set.clear();
            set.add(set);
            const pair = cursor.next();
            out(first.value[0] === member && !pair.done && pair.value[0] === set
                && pair.value[1] === set && cursor.next().done ? 25 : 99);
        })();
        out(24);
    ",
    settle: "resumeSet();",
    verify: "out(set.has(set) && !set.has(member) && cursor.next().done ? 26 : 99);",
};

const SET_COMPOSITION: Fixture = Fixture {
    profile: ScriptProfile::SetComposition,
    format: SET_COMPOSITION_FORMAT,
    setup: "
        let resumeSet;
        const ready = new Promise(resolve => { resumeSet = resolve; });
        const member = {};
        const left = new Set([member, 2]);
        const right = new Set([2, 1, 3]);
        const result = left.symmetricDifference(right);
        const cursor = result.values();
        const first = cursor.next();
        (async function () {
            await ready;
            left.clear();
            right.add(member);
            const selected = result.intersection(right);
            const second = cursor.next();
            out(first.value === member && !second.done && second.value === 1
                && selected.size === 3 && selected.has(member) ? 31 : 99);
        })();
        out(30);
    ",
    settle: "resumeSet();",
    verify: "
        const third = cursor.next();
        out(!third.done && third.value === 3 && cursor.next().done &&
            result.has(member) && !result.has(2) ? 32 : 99);
    ",
};

const NATIVE_ERRORS: Fixture = Fixture {
    profile: ScriptProfile::NativeErrors,
    format: NATIVE_ERRORS_FORMAT,
    setup: r#"
        let rejectError;
        const pending = new Promise((_, reject) => { rejectError = reject; });
        const cause = {};
        const error = Object.setPrototypeOf(Error('\ud800', { cause }), RangeError.prototype);
        cause.back = error;
        harden(error);
        let caught;
        (async function () {
            try { await pending; }
            catch (reason) {
                caught = reason;
                out(reason === error && reason.cause.back === reason ? 34 : 99);
            }
        })();
        out(33);
    "#,
    settle: "rejectError(error);",
    verify: r#"
        const descriptor = Object.getOwnPropertyDescriptor(caught, 'cause');
        out(Object.prototype.toString.call(caught) === '[object Error]' &&
            Object.getPrototypeOf(caught) === RangeError.prototype &&
            caught.message === '\ud800' && descriptor.value === cause &&
            !descriptor.enumerable && !descriptor.writable && Object.isFrozen(cause) ? 35 : 99);
    "#,
};

const AGGREGATE_ERROR: Fixture = Fixture {
    profile: ScriptProfile::AggregateError,
    format: AGGREGATE_ERROR_FORMAT,
    setup: "
        let finish;
        const gate = new Promise(resolve => { finish = resolve; });
        const member = {};
        const error = AggregateError([member, member], 'saved', { cause: member });
        member.back = error;
        const list = error.errors;
        let caught;
        (async function () {
            await gate;
            try { throw error; }
            catch (e) { caught = e; out(e.errors === list && list[0] === e.cause ? 37 : 99); }
        })();
        out(36);
    ",
    settle: "finish();",
    verify: "
        out(caught === error && caught instanceof AggregateError && list[1] === member
            && caught.cause.back === caught && list.length === 2 ? 38 : 99);
    ",
};

const ASYNC_GENERATORS: Fixture = Fixture {
    profile: ScriptProfile::AsyncGenerators,
    format: ASYNC_GENERATORS_FORMAT,
    setup: "
        let finish, yielded, completed;
        const gate = new Promise(resolve => { finish = resolve; });
        async function* run() {
            yield await gate;
            return 43;
        }
        const iterator = run();
        iterator.next().then(result => {
            yielded = !result.done && result.value === 42;
        });
        iterator.next().then(result => {
            completed = result.done && result.value === 43;
            out(yielded && completed ? 89 : 99);
        });
        out(yielded === undefined && completed === undefined ? 88 : 99);
    ",
    settle: "finish(42);",
    verify: "out(yielded && completed ? 90 : 99);",
};

const LARGE_BYTE_VIEWS: Fixture = Fixture {
    profile: ScriptProfile::LargeByteViews50,
    format: LARGE_BYTE_VIEWS_FORMAT,
    setup: large_byte_views::SETUP,
    settle: large_byte_views::SETTLE,
    verify: large_byte_views::VERIFY,
};

const NAMED_ASYNC_FUNCTIONS: Fixture = Fixture {
    profile: ScriptProfile::NamedAsyncFunctions52,
    format: NAMED_ASYNC_FUNCTIONS_FORMAT,
    setup: "
        let finish, observed;
        const gate = new Promise(resolve => { finish = resolve; });
        let evaluate = async function recurse(depth) {
            if (depth === 2) await gate;
            if (depth > 0) return recurse(depth - 1);
            return recurse;
        };
        const saved = evaluate;
        evaluate(2).then(result => {
            observed = result;
            out(result === saved && result.name === 'recurse' ? 101 : 99);
        });
        evaluate = undefined;
        out(observed === undefined && typeof recurse === 'undefined' ? 100 : 99);
    ",
    settle: "finish(42);",
    verify: "out(observed === saved ? 102 : 99);",
};

const REGEXP_PROPERTIES: Fixture = Fixture {
    profile: ScriptProfile::RegExpProperties54,
    format: REGEXP_PROPERTIES_FORMAT,
    setup: regexp_properties::SETUP,
    settle: regexp_properties::SETTLE,
    verify: regexp_properties::VERIFY,
};

const STRING_FROM_CODE_POINT: Fixture = Fixture {
    profile: ScriptProfile::StringFromCodePoint55,
    format: STRING_FROM_CODE_POINT_FORMAT,
    setup: string_from_code_point::SETUP,
    settle: string_from_code_point::SETTLE,
    verify: string_from_code_point::VERIFY,
};
const ARRAY_PROTOTYPE_TO_STRING: Fixture = Fixture {
    profile: ScriptProfile::ArrayPrototypeToString56,
    format: ARRAY_PROTOTYPE_TO_STRING_FORMAT,
    setup: array_string::SETUP,
    settle: array_string::SETTLE,
    verify: array_string::VERIFY,
};
const JSON_GUEST: Fixture = Fixture {
    profile: ScriptProfile::Json61,
    format: JSON_FORMAT,
    setup: json_guest::SETUP,
    settle: json_guest::SETTLE,
    verify: json_guest::VERIFY,
};
const OBJECT_DESCRIPTORS: Fixture = Fixture {
    profile: ScriptProfile::ObjectDescriptors60,
    format: OBJECT_DESCRIPTORS_FORMAT,
    setup: object_descriptors::SETUP,
    settle: object_descriptors::SETTLE,
    verify: object_descriptors::VERIFY,
};
const BIGINT_OPERATORS: Fixture = Fixture {
    profile: ScriptProfile::BigIntOperators59,
    format: BIGINT_OPERATORS_FORMAT,
    setup: bigint_operators::SETUP,
    settle: bigint_operators::SETTLE,
    verify: bigint_operators::VERIFY,
};
const BIGINT_COMPARISONS: Fixture = Fixture {
    profile: ScriptProfile::BigIntComparisons58,
    format: BIGINT_COMPARISONS_FORMAT,
    setup: bigint_comparisons::SETUP,
    settle: bigint_comparisons::SETTLE,
    verify: bigint_comparisons::VERIFY,
};
const BIGINT_OBJECTS: Fixture = Fixture {
    profile: ScriptProfile::BigIntObjects57,
    format: BIGINT_OBJECTS_FORMAT,
    setup: bigint_objects::SETUP,
    settle: bigint_objects::SETTLE,
    verify: bigint_objects::VERIFY,
};

const ARRAY_REDUCTION: Fixture = Fixture {
    profile: ScriptProfile::ArrayReduction53,
    format: ARRAY_REDUCTION_FORMAT,
    setup: array_reduction::SETUP,
    settle: array_reduction::SETTLE,
    verify: array_reduction::VERIFY,
};

const ASSIGNMENT_PATTERNS: Fixture = Fixture {
    profile: ScriptProfile::AssignmentPatterns,
    format: ASSIGNMENT_PATTERNS_FORMAT,
    setup: "
        let finish, target = 0, result;
        const gate = new Promise(resolve => { finish = resolve; });
        const source = { value: undefined };
        (async function () {
            result = ({ value: target = await gate } = source);
            out(target === 42 && result === source ? 93 : 99);
        })();
        out(target === 0 && result === undefined ? 92 : 99);
    ",
    settle: "finish(42);",
    verify: "out(target === 42 && result === source ? 94 : 99);",
};

const ASYNC_ITERATION: Fixture = Fixture {
    profile: ScriptProfile::AsyncIteration,
    format: ASYNC_ITERATION_FORMAT,
    setup: "
        let finish, steps = 0, closes = 0, value;
        const gate = new Promise(resolve => { finish = resolve; });
        const it = {
            [Symbol.asyncIterator]() { return this; },
            next() { steps++; return gate; },
            return() { closes++; return {}; }
        };
        async function run() { for await (const x of it) { value = x; break; } out(85); }
        run(); out(steps === 1 && closes === 0 ? 84 : 99);
    ",
    settle: "finish({ done: false, value: 42 });",
    verify: "out(steps === 1 && closes === 1 && value === 42 ? 86 : 99);",
};

const OPTIONAL_CHAINS_AND_LOGICAL_ASSIGNMENT: Fixture = Fixture {
    profile: ScriptProfile::OptionalChainsAndLogicalAssignment,
    format: OPTIONAL_CHAINS_AND_LOGICAL_ASSIGNMENT_FORMAT,
    setup: "
        let finish, holder, selected, probe, keys = 0;
        const gate = new Promise(resolve => { finish = resolve; });
        const key = { toString() { keys++; return 'n'; } };
        selected = { n: 0, method() { return this.n; } };
        holder = selected;
        async function write() { holder[key] ||= await gate; out(selected.method?.() === 1 ? 81 : 99); }
        write();
        probe = null;
        out(probe?.[keys++] === undefined && keys === 1 ? 80 : 99);
    ",
    settle: "holder = {}; finish(1);",
    verify: "out(keys === 1 && (selected?.method)() === 1 && holder.n === undefined ? 82 : 99);",
};

const PRIVATE_CLASS_ELEMENTS: Fixture = Fixture {
    profile: ScriptProfile::PrivateClassElements,
    format: PRIVATE_CLASS_ELEMENTS_FORMAT,
    setup: "
        let finish, D, stamped;
        const gate = new Promise(resolve => { finish = resolve; });
        class Base { constructor() { return Object; } }
        D = class extends Base {
            #n = 41;
            #read() { return this.#n; }
            static has(o) { return #n in o; }
            static bump(o) { return ++o.#n; }
            static read(o) { return o.#read(); }
        };
        stamped = new D();
        async function observe() { await gate; out(D.bump(stamped) === 42 ? 77 : 99); }
        observe(); out(D.has(Object) && !D.has({}) ? 76 : 99);
    ",
    settle: "finish();",
    verify: "out(stamped === Object && D.read(Object) === 42 && Object.getOwnPropertyDescriptor(Object, '#n') === undefined ? 78 : 99);",
};

const PUBLIC_CLASS_ELEMENTS: Fixture = Fixture {
    profile: ScriptProfile::PublicClassElements,
    format: PUBLIC_CLASS_ELEMENTS_FORMAT,
    setup: "
        let finish, C, early, key = Symbol('read');
        const gate = new Promise(resolve => { finish = resolve; });
        class Base { get value() { return this.n; } }
        C = class extends Base {
            static { early = new this(); }
            n = 42;
            [key] = () => super.value;
        };
        async function verifyPending() { await gate; out(early[key]() === 42 ? 73 : 99); }
        verifyPending(); out(early instanceof C ? 72 : 99);
    ",
    settle: "finish();",
    verify: "const another = new C(); out(another[key]() === 42 && another[key] !== early[key] ? 74 : 99);",
};
const ARGUMENTS_OBJECT: Fixture = Fixture {
    profile: ScriptProfile::ArgumentsObject,
    format: ARGUMENTS_OBJECT_FORMAT,
    setup: "
        let finish, saved, read, iterator;
        const gate = new Promise(resolve => { finish = resolve; });
        async function start(a) {
            saved = arguments;
            read = () => arguments;
            iterator = saved[Symbol.iterator]();
            iterator.next();
            await gate;
            const descriptor = Object.getOwnPropertyDescriptor(saved, 'callee');
            out(read() === saved && descriptor.get === descriptor.set
                && iterator.next().value === 42 ? 69 : 99);
        }
        start(40, 41);
        out(Object.prototype.toString.call(saved) === '[object Arguments]' ? 68 : 99);
    ",
    settle: "saved[1] = 42; finish();",
    verify: "out(read() === saved && iterator.next().done && Object.keys(saved).join(',') === '0,1' ? 70 : 99);",
};
const REFLECT_CALL: Fixture = Fixture {
    profile: ScriptProfile::ReflectCall,
    format: REFLECT_CALL_FORMAT,
    setup: "
        let finish, result;
        const gate = new Promise(resolve => { finish = resolve; });
        const apply = Reflect.apply;
        const construct = Reflect.construct.bind(undefined);
        function Box(value) { this.value = value; this.target = new.target; }
        function Target() {}
        const receiver = {};
        async function consume(value) {
            await gate;
            result = construct(Box, {0: value, length: 1}, Target);
            out(this === receiver && result.value === 41 ? 65 : 99);
        }
        apply(consume, receiver, {0: 41, length: 1});
        out(apply === Reflect.apply ? 64 : 99);
    ",
    settle: "finish();",
    verify: "out(result instanceof Target && result.target === Target ? 66 : 99);",
};

const DERIVED_CLASSES: Fixture = Fixture {
    profile: ScriptProfile::DerivedClasses,
    format: DERIVED_CLASSES_FORMAT,
    setup: "
        let finish, read, instance;
        const gate = new Promise(resolve => { finish = resolve; });
        class Base { constructor(value) { this.value = value; this.target = new.target; } }
        class Other { constructor() { this.value = 0; } }
        class Child extends Base {
            constructor() {
                read = () => this;
                const later = async () => {
                    instance = super(await gate);
                    out(read() === instance && instance.value === 41 ? 61 : 99);
                };
                later();
                return {};
            }
        }
        new Child();
        Object.setPrototypeOf(Child, Other);
        try { read(); out(99); } catch (error) { out(error instanceof ReferenceError ? 60 : 99); }
    ",
    settle: "finish(41);",
    verify: "out(read() === instance && instance.target === Child
        && Object.getPrototypeOf(instance) === Child.prototype ? 62 : 99);",
};

const NEW_TARGET: Fixture = Fixture {
    profile: ScriptProfile::NewTarget,
    format: NEW_TARGET_FORMAT,
    setup: "
        let finish, resumed;
        const gate = new Promise(resolve => { finish = resolve; });
        function Factory() { return { capture: () => new.target }; }
        function Maker() { return async () => { await gate; resumed = () => new.target;
            out(resumed() === Maker ? 57 : 99); }; }
        const plain = Factory(), made = new (Factory.bind(null))();
        const continuation = new Maker(); continuation();
        out(plain.capture() === undefined && made.capture() === Factory ? 56 : 99);
    ",
    settle: "finish();",
    verify: "out(resumed() === Maker && made.capture() === Factory && plain.capture() === undefined ? 58 : 99);",
};

const BASE_CLASSES: Fixture = Fixture {
    profile: ScriptProfile::BaseClasses,
    format: BASE_CLASSES_FORMAT,
    setup: "
        let finish, escaped, defined;
        const gate = new Promise(resolve => { finish = resolve; });
        class Ready { method() { return 17; } }
        let abandoned;
        try {
            class Unfinished {
                [(abandoned = () => Unfinished, 'first')]() {}
                static ['prototype']() {}
            }
        } catch (error) { if (!(error instanceof TypeError)) throw error; }
        (async function () {
            class Saved {
                [(escaped = () => Saved, 'first')]() { return Ready; }
                [await gate]() { return this.first(); }
            }
            defined = Saved;
            out(Saved === escaped() && new Saved().last() === Ready ? 53 : 99);
        })();
        out(52);
    ",
    settle: "finish('last');",
    verify: "
        let tdz = false;
        try { abandoned(); } catch (e) { tdz = e instanceof ReferenceError; }
        const value = new defined();
        const pick = value.last();
        out(tdz && defined === escaped() && pick === Ready && new pick().method() === 17 ? 54 : 99);
    ",
};

const UINT8ARRAY_ITERATION: Fixture = Fixture {
    profile: ScriptProfile::Uint8ArrayIteration,
    format: UINT8ARRAY_ITERATION_FORMAT,
    setup: "
        let finish, second;
        const gate = new Promise(resolve => { finish = resolve; });
        const store = new ArrayBuffer(4097);
        const all = new Uint8Array(store), view = new Uint8Array(store, 4095, 2);
        all[4095] = 7;
        const makeEntries = view.entries;
        const it = makeEntries.call(view), first = it.next().value;
        Object.defineProperty(view, 'length', { get() { throw 99; } });
        (async function () {
            await gate;
            second = it.next().value;
            out(first[0] === 0 && first[1] === 7 && second[0] === 1 && second[1] === 23 ? 49 : 99);
        })();
        out(48);
    ",
    settle: "all[4096] = 23; finish();",
    verify: "
        const p = Object.getPrototypeOf(Uint8Array.prototype);
        const later = view.values();
        out(it.next().done && first !== second && makeEntries === p.entries
            && p.values === p[Symbol.iterator] && later.next().value === 7
            && later.next().value === 23 && later.next().done ? 50 : 99);
    ",
};

const TEMPLATE_LITERALS: Fixture = Fixture {
    profile: ScriptProfile::TemplateLiterals,
    format: TEMPLATE_LITERALS_FORMAT,
    setup: r#"
        let finish, cooked, raw, latest, count = 0;
        const gate = new Promise(resolve => { finish = resolve; });
        const token = {};
        const receiver = { tag(parts, reference, value) {
            if (this !== receiver || reference !== token) throw new Error();
            return {parts, value};
        }};
        async function atSite(value) {
            return receiver.tag`a${(++count, token)}b${await value}c`;
        }
        atSite(7).then(row => { cooked = row.parts; raw = row.parts.raw; });
        atSite(gate).then(row => {
            latest = row;
            out(row.parts === cooked && row.parts.raw === raw && row.value === token ? 46 : 99);
        });
        out(45);
    "#,
    settle: "finish(token);",
    verify: "
        const descriptor = Object.getOwnPropertyDescriptor(cooked, 'raw');
        out(latest.parts === cooked && descriptor.value === raw && !descriptor.writable
            && !descriptor.configurable && !descriptor.enumerable && count === 2
            && Object.isFrozen(raw) && cooked[1] === 'b' && raw[2] === 'c' ? 47 : 99);
    ",
};

const PROMISE_COMBINATORS: Fixture = Fixture {
    profile: ScriptProfile::PromiseCombinators,
    format: PROMISE_COMBINATORS_FORMAT,
    setup: "
        let finish, snapshots, caught;
        const gate = new Promise(resolve => { finish = resolve; });
        const member = {};
        member.self = member;
        const failure = Promise.reject(member);
        Promise.any([failure, gate.then(() => { throw member; })]).catch(e => { caught = e; });
        (async function () {
            snapshots = await Promise.allSettled([gate, failure]);
            out(snapshots[0].status === 'fulfilled' && snapshots[1].status === 'rejected'
                && snapshots[0].value === snapshots[1].reason ? 43 : 99);
        })();
        out(42);
    ",
    settle: "finish(member);",
    verify: "
        out(caught instanceof AggregateError && caught.errors.length === 2
            && caught.errors[0] === caught.errors[1] && snapshots[0].value === member
            && caught.errors[0].self === snapshots[1].reason ? 44 : 99);
    ",
};

const GENERATORS: Fixture = Fixture {
    profile: ScriptProfile::Generators,
    format: GENERATORS_FORMAT,
    setup: "
        let finish, last;
        const gate = new Promise(resolve => { finish = resolve; });
        const token = {};
        let visits = 0;
        function* sequence() {
            try { yield* [token]; }
            finally { visits++; yield token; }
        }
        const iterator = sequence(), alias = iterator;
        const first = iterator.next();
        const closing = iterator.return(token);
        (async function () {
            await gate;
            last = alias.next();
            out(alias === iterator && first.value === token && !closing.done ? 40 : 99);
        })();
        out(39);
    ",
    settle: "finish();",
    verify: "
        out(last.done && last.value === token && closing.value === token && visits === 1
            && iterator.next().done ? 41 : 99);
    ",
};

const BOXED_SCALARS: Fixture = Fixture {
    profile: ScriptProfile::BoxedScalars,
    format: BOXED_SCALARS_FORMAT,
    setup: "
        let resumeBox;
        const ready = new Promise(resolve => { resumeBox = resolve; });
        const box = new Number(-0);
        const alias = box;
        const read = Number.prototype.valueOf.bind(box);
        const flag = new Boolean(false);
        Object.setPrototypeOf(box, null);
        const entries = new Map([[box, flag]]);
        async function verifyBox() {
            await ready;
            out(alias === box && entries.get(alias) === flag && flag &&
                !flag.valueOf() && 1 / read() === -Infinity &&
                Object.getPrototypeOf(box) === null ? 23 : 99);
        }
        verifyBox();
        out(22);
    ",
    settle: "resumeBox();",
    verify: "out((255).toString(16) === 'ff' ? 24 : 99);",
};

const PROXY: Fixture = Fixture {
    profile: ScriptProfile::Proxy62,
    format: PROXY_FORMAT,
    setup: "
        let visits = 0;
        const target = x => x + 1;
        const handler = {
            apply(t, receiver, args) {
                visits++;
                return t === target && this === handler && receiver === pair
                    ? Reflect.apply(t, receiver, args) : 99;
            }
        };
        const pair = Proxy.revocable(target, handler);
        const alias = pair.proxy, revoke = pair.revoke;
        const roots = new Map([[alias, revoke]]);
        out(41);
    ",
    settle: "
        const live = alias === pair.proxy && roots.get(alias) === revoke
            && revoke === pair.revoke && typeof alias === 'function';
        const value = Reflect.apply(alias, pair, [41]);
        revoke();
        out(live && visits === 1 ? value : 99);
    ",
    verify: "
        let dead = false;
        try { alias(0); } catch (error) { dead = error instanceof TypeError; }
        out(dead && typeof alias === 'function' && visits === 1
            && alias === pair.proxy && roots.get(alias) === pair.revoke
            && revoke() === undefined ? 43 : 99);
    ",
};

const COMPARTMENT: u64 = 1;
const BUDGET: u64 = 10_000;
const EARLIER: &str = "out(8);";
const OUT: &str = "function out(x) { emit(new Uint8Array([x])); }";

fn fixture_budget(fixture: &Fixture) -> u64 {
    match fixture.profile {
        ScriptProfile::BigIntObjects57 => bigint_objects::BUDGET,
        ScriptProfile::BigIntComparisons58 => bigint_comparisons::BUDGET,
        _ => BUDGET,
    }
}

fn fuel_json(fuel: FuelAccounting) -> Value {
    json!({
        "schedule": fuel.schedule,
        "initial": fuel.initial,
        "consumed": fuel.consumed,
        "remaining": fuel.remaining,
    })
}

fn execute(group: &mut impl StoreGroup, source: &str) -> FuelAccounting {
    execute_with_budget(group, source, BUDGET)
}

fn execute_with_budget(group: &mut impl StoreGroup, source: &str, budget: u64) -> FuelAccounting {
    let progress = run_delivery(group, COMPARTMENT, source, budget).unwrap();
    let DeliveryProgress::Quiescent { fuel } = progress else {
        panic!("fixture delivery did not quiesce: {progress:?}");
    };
    fuel
}

fn publish(group: impl StoreGroup, revision: &str, format: &str, consumer: &[u8]) {
    let result = publish_attempt(group, revision, format, consumer);
    assert!(matches!(result, Publication::Committed(_)), "{result:?}");
}

fn publish_attempt(
    group: impl StoreGroup,
    revision: &str,
    format: &str,
    consumer: &[u8],
) -> Publication {
    group.commit(
        NextHead {
            revision: revision.into(),
            format_version: format.into(),
            consumer: consumer.into(),
        },
        &[],
    )
}

fn inspect(store: &impl Store, retained: &[&str]) -> Value {
    let head = store.snapshot().unwrap().unwrap();
    let batches: Vec<_> = retained
        .iter()
        .map(|revision| {
            store
                .batch(&head, revision)
                .unwrap()
                .unwrap()
                .into_iter()
                .map(|record| {
                    json!({
                        "revision": record.revision, "ordinal": record.ordinal,
                        "tag": record.tag, "payload": record.payload,
                    })
                })
                .collect::<Vec<_>>()
        })
        .collect();
    json!({
        "revision": head.revision, "formatVersion": head.format_version,
        "frontier": head.frontier, "consumer": head.consumer, "batches": batches,
    })
}

fn seed(store: &impl Store, fixture: &Fixture, short_setup_budget: Option<u64>) -> Value {
    let mut group = store.begin(None).unwrap();
    let endowments = [Endowment {
        name: "emit".into(),
        tag: 7,
    }];
    match fixture.profile {
        ScriptProfile::Proxy62 => create_proxy_compartment(&mut group, COMPARTMENT, &endowments),
        ScriptProfile::StringFromCodePoint55 => {
            create_string_from_code_point_compartment(&mut group, COMPARTMENT, &endowments)
        }
        ScriptProfile::ArrayPrototypeToString56 => {
            create_array_prototype_to_string_compartment(&mut group, COMPARTMENT, &endowments)
        }
        ScriptProfile::BigIntOperators59 => {
            create_bigint_operators_compartment(&mut group, COMPARTMENT, &endowments)
        }
        ScriptProfile::Json61 => create_json_compartment(&mut group, COMPARTMENT, &endowments),
        ScriptProfile::ObjectDescriptors60 => {
            create_object_descriptors_compartment(&mut group, COMPARTMENT, &endowments)
        }
        ScriptProfile::BigIntComparisons58 => {
            create_bigint_comparisons_compartment(&mut group, COMPARTMENT, &endowments)
        }
        ScriptProfile::BigIntObjects57 => {
            create_bigint_objects_compartment(&mut group, COMPARTMENT, &endowments)
        }
        ScriptProfile::RegExpProperties54 => {
            create_regexp_properties_compartment(&mut group, COMPARTMENT, &endowments)
        }
        ScriptProfile::ArrayReduction53 => {
            create_array_reduction_compartment(&mut group, COMPARTMENT, &endowments)
        }
        ScriptProfile::NamedAsyncFunctions52 => {
            create_named_async_functions_compartment(&mut group, COMPARTMENT, &endowments)
        }
        ScriptProfile::LargeByteViews50 => {
            create_large_byte_views_compartment(&mut group, COMPARTMENT, &endowments)
        }
        ScriptProfile::Async => create_async_compartment(&mut group, COMPARTMENT, &endowments),
        ScriptProfile::Exception => {
            create_exception_compartment(&mut group, COMPARTMENT, &endowments)
        }
        ScriptProfile::Bindings => {
            create_bindings_compartment(&mut group, COMPARTMENT, &endowments)
        }
        ScriptProfile::Iterators => {
            create_iterator_compartment(&mut group, COMPARTMENT, &endowments)
        }
        ScriptProfile::MapIteration => {
            create_map_iteration_compartment(&mut group, COMPARTMENT, &endowments)
        }
        ScriptProfile::BindingPatterns => {
            create_binding_pattern_compartment(&mut group, COMPARTMENT, &endowments)
        }
        ScriptProfile::StringIterators => {
            create_string_iterator_compartment(&mut group, COMPARTMENT, &endowments)
        }
        ScriptProfile::PromiseMethods => {
            create_promise_methods_compartment(&mut group, COMPARTMENT, &endowments)
        }
        ScriptProfile::ForIn => create_for_in_compartment(&mut group, COMPARTMENT, &endowments),
        ScriptProfile::BoundFunctions => {
            create_bound_functions_compartment(&mut group, COMPARTMENT, &endowments)
        }
        ScriptProfile::IterableSpread => {
            create_spread_compartment(&mut group, COMPARTMENT, &endowments)
        }
        ScriptProfile::ObjectRestSpread => {
            create_object_rest_spread_compartment(&mut group, COMPARTMENT, &endowments)
        }
        ScriptProfile::ObjectMethods => {
            create_object_methods_compartment(&mut group, COMPARTMENT, &endowments)
        }
        ScriptProfile::ExactMath => {
            create_exact_math_compartment(&mut group, COMPARTMENT, &endowments)
        }
        ScriptProfile::ArrayMethods => {
            create_array_methods_compartment(&mut group, COMPARTMENT, &endowments)
        }
        ScriptProfile::GuestSymbols => {
            create_guest_symbols_compartment(&mut group, COMPARTMENT, &endowments)
        }
        ScriptProfile::Coalescing => {
            create_coalescing_compartment(&mut group, COMPARTMENT, &endowments)
        }
        ScriptProfile::Exponentiation => {
            create_exponentiation_compartment(&mut group, COMPARTMENT, &endowments)
        }
        ScriptProfile::Bitwise => create_bitwise_compartment(&mut group, COMPARTMENT, &endowments),
        ScriptProfile::DurableSet => {
            create_durable_set_compartment(&mut group, COMPARTMENT, &endowments)
        }
        ScriptProfile::BoxedScalars => {
            create_boxed_scalars_compartment(&mut group, COMPARTMENT, &endowments)
        }
        ScriptProfile::SetComposition => {
            create_set_composition_compartment(&mut group, COMPARTMENT, &endowments)
        }
        ScriptProfile::NativeErrors => {
            create_native_errors_compartment(&mut group, COMPARTMENT, &endowments)
        }
        ScriptProfile::AggregateError => {
            create_aggregate_error_compartment(&mut group, COMPARTMENT, &endowments)
        }
        ScriptProfile::TemplateLiterals => {
            create_template_literals_compartment(&mut group, COMPARTMENT, &endowments)
        }
        ScriptProfile::ReflectCall => {
            create_reflect_call_compartment(&mut group, COMPARTMENT, &endowments)
        }
        ScriptProfile::ArgumentsObject => {
            create_arguments_object_compartment(&mut group, COMPARTMENT, &endowments)
        }
        ScriptProfile::PublicClassElements => {
            create_public_class_elements_compartment(&mut group, COMPARTMENT, &endowments)
        }
        ScriptProfile::PrivateClassElements => {
            create_private_class_elements_compartment(&mut group, COMPARTMENT, &endowments)
        }
        ScriptProfile::OptionalChainsAndLogicalAssignment => {
            create_optional_chains_and_logical_assignment_compartment(
                &mut group,
                COMPARTMENT,
                &endowments,
            )
        }
        ScriptProfile::AsyncIteration => {
            create_async_iteration_compartment(&mut group, COMPARTMENT, &endowments)
        }
        ScriptProfile::AssignmentPatterns => {
            create_assignment_patterns_compartment(&mut group, COMPARTMENT, &endowments)
        }
        ScriptProfile::AsyncGenerators => {
            create_async_generators_compartment(&mut group, COMPARTMENT, &endowments)
        }
        ScriptProfile::DerivedClasses => {
            create_derived_classes_compartment(&mut group, COMPARTMENT, &endowments)
        }
        ScriptProfile::NewTarget => {
            create_new_target_compartment(&mut group, COMPARTMENT, &endowments)
        }
        ScriptProfile::BaseClasses => {
            create_base_classes_compartment(&mut group, COMPARTMENT, &endowments)
        }
        ScriptProfile::Uint8ArrayIteration => {
            create_uint8array_iteration_compartment(&mut group, COMPARTMENT, &endowments)
        }
        ScriptProfile::PromiseCombinators => {
            create_promise_combinators_compartment(&mut group, COMPARTMENT, &endowments)
        }
        ScriptProfile::Generators => {
            create_generators_compartment(&mut group, COMPARTMENT, &endowments)
        }
        _ => unreachable!(),
    }
    .unwrap();
    let promise_setup;
    let setup_source = if fixture.profile == ScriptProfile::PromiseMethods {
        promise_setup = promise_methods::setup();
        promise_setup.as_str()
    } else {
        fixture.setup
    };
    for source in [OUT, setup_source, EARLIER, fixture.settle, fixture.verify] {
        let artifact = compile_artifact_for_profile(source, fixture.profile).unwrap();
        install_for_profile(&mut group, COMPARTMENT, &artifact, fixture.profile).unwrap();
    }
    let define = execute(&mut group, OUT);
    if matches!(
        fixture.profile,
        ScriptProfile::Exception
            | ScriptProfile::Bindings
            | ScriptProfile::Iterators
            | ScriptProfile::MapIteration
            | ScriptProfile::BindingPatterns
            | ScriptProfile::StringIterators
            | ScriptProfile::PromiseMethods
            | ScriptProfile::ForIn
            | ScriptProfile::BoundFunctions
            | ScriptProfile::IterableSpread
            | ScriptProfile::ObjectRestSpread
            | ScriptProfile::ObjectMethods
            | ScriptProfile::ExactMath
            | ScriptProfile::ArrayMethods
            | ScriptProfile::GuestSymbols
            | ScriptProfile::Coalescing
            | ScriptProfile::Exponentiation
            | ScriptProfile::Bitwise
            | ScriptProfile::BoxedScalars
            | ScriptProfile::DurableSet
    ) {
        publish(group, "ready", fixture.format, &[0]);
        group = store.begin(Some("ready")).unwrap();
    }
    let mut compile_count = 5;
    if fixture.profile == ScriptProfile::PromiseMethods {
        let create =
            compile_artifact_for_profile(promise_methods::CREATE, fixture.profile).unwrap();
        install_for_profile(&mut group, COMPARTMENT, &create, fixture.profile).unwrap();
        execute(&mut group, promise_methods::CREATE);
        let child = compile_artifact_for_profile(promise_methods::CHILD, fixture.profile).unwrap();
        admit_guest_compartment(&mut group, COMPARTMENT, "child", &child).unwrap();
        compile_count += 2;
    }
    let (setup, setup_exhausted) = match short_setup_budget {
        Some(short) => {
            let exhausted = exhaust(&mut group, setup_source, short);
            let fuel = execute_with_budget(&mut group, setup_source, short.checked_add(1).unwrap());
            assert_eq!(
                fuel.remaining, 0,
                "setup retry must consume exactly its budget"
            );
            (fuel, exhausted)
        }
        None => {
            let budget = match fixture.profile {
                ScriptProfile::LargeByteViews50 => large_byte_views::SETUP_BUDGET,
                ScriptProfile::StringIterators => 40_000,
                _ => fixture_budget(fixture),
            };
            (
                execute_with_budget(&mut group, setup_source, budget),
                Value::Null,
            )
        }
    };
    if fixture.profile == ScriptProfile::Bindings {
        let artifact = compile_artifact_for_profile(bindings::CHILD, fixture.profile).unwrap();
        admit_guest_compartment(&mut group, COMPARTMENT, "child", &artifact).unwrap();
        compile_count += 1;
    }
    publish(group, "pending", fixture.format, &[1]);
    json!({
        "compileCount": compile_count, "define": fuel_json(define), "setup": fuel_json(setup),
        "state": inspect(store, &["pending"]), "setupExhausted": setup_exhausted,
    })
}

fn exhaust(group: &mut impl StoreGroup, source: &str, budget: u64) -> Value {
    let progress = run_delivery(group, COMPARTMENT, source, budget).unwrap();
    let DeliveryProgress::FuelExhausted { fuel } = progress else {
        panic!("one-credit-short delivery did not exhaust fuel: {progress:?}");
    };
    fuel_json(fuel)
}

fn abort(store: &impl Store, fixture: &Fixture, budget: u64) -> Value {
    let mut group = store.begin(Some("pending")).unwrap();
    execute(&mut group, EARLIER);
    let fuel = exhaust(&mut group, fixture.settle, budget);
    group.discard().unwrap();
    json!({"exhausted": fuel, "state": inspect(store, &["pending"])})
}

fn resume(store: &impl Store, fixture: &Fixture, short_budget: Option<u64>) -> Value {
    settle(store, fixture, short_budget, false)
}

fn settle(
    store: &impl Store,
    fixture: &Fixture,
    short_budget: Option<u64>,
    expect_abort: bool,
) -> Value {
    let mut group = store.begin(Some("pending")).unwrap();
    let earlier = execute(&mut group, EARLIER);
    let exhausted = short_budget.map(|budget| exhaust(&mut group, fixture.settle, budget));
    let settle = match short_budget {
        None => execute_with_budget(&mut group, fixture.settle, fixture_budget(fixture)),
        Some(short) => {
            let exact = short.checked_add(1).expect("invalid short budget");
            let fuel = execute_with_budget(&mut group, fixture.settle, exact);
            assert_eq!(fuel.remaining, 0, "retry must consume exactly its budget");
            fuel
        }
    };
    if expect_abort {
        let result = publish_attempt(group, "settled", fixture.format, &[2]);
        assert!(matches!(result, Publication::Failed(_)), "{result:?}");
        return json!({"aborted": fuel_json(settle), "state": inspect(store, &["pending"])});
    }
    publish(group, "settled", fixture.format, &[2]);
    json!({
        "compileCount": 0, "earlier": fuel_json(earlier), "settle": fuel_json(settle),
        "exhausted": exhausted, "state": inspect(store, &["pending", "settled"]),
    })
}

fn verify(store: &impl Store, fixture: &Fixture) -> Value {
    let mut group = store.begin(Some("settled")).unwrap();
    let fuel = execute_with_budget(&mut group, fixture.verify, fixture_budget(fixture));
    publish(group, "verified", fixture.format, &[3]);
    json!({
        "compileCount": 0, "verify": fuel_json(fuel),
        "state": inspect(store, &["pending", "settled", "verified"]),
    })
}

const CONSUMER_LINEAGE: Lineage = Lineage::new([0x35; 32]);
const CONSUMER_ORIGIN: Origin = Origin::new(CONSUMER_LINEAGE, COMPARTMENT);
#[cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]
const CONSUMER_LINEAGE_HEX: &str =
    "3535353535353535353535353535353535353535353535353535353535353535";
const CONSUMER_SETUP: &str = "
    var reply;
    {
        const pending = new Promise(function (resolve) { reply = resolve; });
        (async function () { emit(new Uint8Array([await pending])); })();
    }
";
const CONSUMER_BITWISE_SETUP: &str = "
    var reply;
    {
        const pending = new Promise(function (resolve) { reply = resolve; });
        (async function () { emit(new Uint8Array([(await pending) ^ 15])); })();
    }
";
const CONSUMER_BOXED_SCALARS_SETUP: &str = "
    var reply;
    {
        const pending = new Promise(function (resolve) { reply = resolve; });
        const box = new Number(1);
        (async function () {
            emit(new Uint8Array([box.valueOf() + await pending]));
        })();
    }
";
const CONSUMER_DURABLE_SET_SETUP: &str = "
    var reply;
    {
        const pending = new Promise(resolve => { reply = resolve; });
        const set = new Set([0]);
        const iterator = set.entries();
        iterator.next();
        (async function () {
            const value = await pending;
            set.clear();
            set.add(value);
            const pair = iterator.next().value;
            emit(new Uint8Array([set.has(value) && pair[0] === pair[1] ? value + 2 : 0]));
        })();
    }
";
const CONSUMER_SET_COMPOSITION_SETUP: &str = "
    var reply;
    {
        const pending = new Promise(resolve => { reply = resolve; });
        const member = {};
        const result = new Set([member, 2]).symmetricDifference(new Set([2, 1]));
        const cursor = result.values();
        const first = cursor.next();
        (async function () {
            const value = await pending;
            emit(new Uint8Array([first.value === member && cursor.next().value === 1
                && cursor.next().done && result.has(member) && !result.has(2) ? value + 3 : 0]));
        })();
    }
";
const CONSUMER_AGGREGATE_SETUP: &str = "
    var reply;
    {
        const pending = new Promise(resolve => { reply = resolve; });
        const member = {};
        const error = AggregateError([member, member], '', {cause: member});
        member.error = error;
        (async function () {
            const value = await pending;
            emit(new Uint8Array([error.errors[0] === member && error.errors[1] === member
                && error.cause.error === error ? value + 5 : 0]));
        })();
    }
";

const CONSUMER_GENERATOR_SETUP: &str = "
    var reply;
    {
        const pending = new Promise(resolve => { reply = resolve; });
        const key = {};
        function* inner() { try { yield 0; } finally { yield key; } }
        function* outer() { return yield* inner(); }
        const g = outer(), alias = g;
        g.next();
        const closing = g.return(key);
        (async function () {
            const value = await pending;
            const end = alias.next();
            emit(new Uint8Array([!closing.done && closing.value === key && end.done
                && end.value === key && g.next().done ? value + 6 : 0]));
        })();
    }
";

const CONSUMER_NATIVE_ERRORS_SETUP: &str = r#"
    var reply;
    {
        const pending = new Promise(resolve => { reply = resolve; });
        const cause = {};
        const error = Object.setPrototypeOf(Error('\ud800', { cause }), RangeError.prototype);
        cause.back = error;
        const rejected = pending.then(value => { cause.value = value; throw error; });
        (async function () {
            try { await rejected; }
            catch (reason) {
                emit(new Uint8Array([reason === error && reason.cause.back === reason &&
                    Object.prototype.toString.call(reason) === '[object Error]' &&
                    Object.getPrototypeOf(reason) === RangeError.prototype &&
                    reason.message === '\ud800' ? reason.cause.value + 4 : 0]));
            }
        })();
    }
"#;
const CONSUMER_ASYNC_GENERATORS_SETUP: &str = "
    var reply;
    {
        const gate = new Promise(resolve => { reply = resolve; });
        async function* run() {
            yield await gate;
            return 43;
        }
        const iterator = run();
        let yielded;
        iterator.next().then(result => {
            yielded = !result.done && result.value === 42;
        });
        iterator.next().then(result => {
            emit(new Uint8Array([yielded && result.done && result.value === 43 ? 91 : 99]));
        });
    }
";

const CONSUMER_ASSIGNMENT_PATTERNS_SETUP: &str = "
    var reply;
    let target;
    {
        const gate = new Promise(resolve => { reply = resolve; });
        const source = { value: undefined };
        async function* run() {
            const result = ({ value: target = await gate } = source);
            yield target === 42 && result === source ? 95 : 99;
        }
        run().next().then(result => {
            emit(new Uint8Array([!result.done ? result.value : 99]));
        });
    }
";

const CONSUMER_ASYNC_ITERATION_SETUP: &str = "
    var reply;
    {
        const gate = new Promise(resolve => { reply = resolve; });
        async function run() {
            for await (const value of [gate]) { emit(new Uint8Array([value === 42 ? 87 : 99])); }
        }
        run();
    }
";

const CONSUMER_OPTIONAL_CHAINS_AND_LOGICAL_ASSIGNMENT_SETUP: &str = "
    var reply;
    {
        const gate = new Promise(resolve => { reply = resolve; });
        class Pending {
            #n = null;
            async run() { this.#n ??= await gate; emit(new Uint8Array([this.#n === 42 ? 83 : 99])); }
        }
        new Pending().run();
    }
";

const CONSUMER_PRIVATE_CLASS_ELEMENTS_SETUP: &str = "
    var reply;
    {
        class Pending {
            #expected = 42;
            get #value() { return this.#expected; }
            matches(v) { return this.#value === v; }
        }
        const gate = new Promise(resolve => { reply = resolve; });
        const saved = new Pending();
        gate.then(v => emit(new Uint8Array([saved.matches(v) ? 79 : 99])));
    }
";

const CONSUMER_PUBLIC_CLASS_ELEMENTS_SETUP: &str = "
    var reply;
    {
        class Pending { static key = 'expected'; ['expected'] = 42; }
        const gate = new Promise(resolve => { reply = resolve; });
        const snapshot = new Pending();
        gate.then(v => emit(new Uint8Array([v === snapshot.expected ? 75 : 99])));
    }
";
const CONSUMER_ARGUMENTS_OBJECT_SETUP: &str = "
    var reply;
    {
        const gate = new Promise(resolve => { reply = resolve; });
        async function useArguments(expected) {
            const saved = arguments;
            const read = () => arguments;
            const delivery = await gate;
            let poisoned = false;
            try { saved.callee; } catch (e) { poisoned = e instanceof TypeError; }
            emit(new Uint8Array([delivery === expected && read() === saved && poisoned
                && Object.prototype.toString.call(saved) === '[object Arguments]' ? 71 : 99]));
        }
        useArguments(42);
    }
";
const CONSUMER_REFLECT_CALL_SETUP: &str = "
    var reply;
    {
        const gate = new Promise(resolve => { reply = resolve; });
        const apply = Reflect.apply.bind(null);
        const receiver = {};
        async function consume(expected) {
            const value = await gate;
            emit(new Uint8Array([this === receiver && value === expected ? 67 : 99]));
        }
        apply(consume, receiver, {0: 42, length: 1});
    }
";
const CONSUMER_DERIVED_CLASSES_SETUP: &str = "
    var reply;
    {
        const gate = new Promise(resolve => { reply = resolve; });
        class Base { constructor(value) { this.value = value; } }
        (async function () {
            class Child extends (await gate, Base) {}
            const instance = new Child(41);
            emit(new Uint8Array([instance.value === 41 && instance instanceof Child ? 63 : 99]));
        })();
    }
";
const CONSUMER_NEW_TARGET_SETUP: &str = "
    var reply;
    {
        const gate = new Promise(resolve => { reply = resolve; });
        function Wrapper() {
            return async () => {
                const value = await gate;
                emit(new Uint8Array([value === 42 && new.target === Wrapper ? 59 : 99]));
            };
        }
        const accept = new Wrapper(); accept();
    }
";
const CONSUMER_BASE_CLASSES_SETUP: &str = "
    var reply;
    {
        const gate = new Promise(resolve => { reply = resolve; });
        let name;
        (async function () {
            class Retained {
                [(name = () => Retained, 'first')]() { return this; }
                [await gate]() { return this.first(); }
            }
            const value = new Retained();
            emit(new Uint8Array([name() === Retained && value[42]() === value ? 55 : 99]));
        })();
    }
";
const CONSUMER_UINT8_ITERATION_SETUP: &str = "
    var reply;
    {
        const gate = new Promise(resolve => { reply = resolve; });
        const buf = new ArrayBuffer(4097), alias = new Uint8Array(buf);
        const view = new Uint8Array(buf, 4095, 2), it = view[Symbol.iterator]();
        alias[4095] = 6;
        const before = it.next();
        gate.then(value => {
            alias[4096] = value;
            const after = it.next();
            emit(new Uint8Array([!before.done && before.value === 6 && !after.done
                && after.value === 42 && it.next().done ? 51 : 99]));
        });
    }
";
const CONSUMER_TEMPLATE_SETUP: &str = r#"
    var reply;
    {
        const gate = new Promise(resolve => { reply = resolve; });
        const tag = (site, value) => ({site, value});
        async function capture(value) { return tag`fixed${await value}end`; }
        let cooked, raw;
        capture(0).then(row => { cooked = row.site; raw = row.site.raw; });
        capture(gate).then(row => {
            emit(new Uint8Array([row.value === 42 && row.site === cooked
                && row.site.raw === raw && Object.isFrozen(cooked) ? 50 : 99]));
        });
    }
"#;
const CONSUMER_COMBINATORS_SETUP: &str = "
    var reply;
    {
        const gate = new Promise(resolve => { reply = resolve; });
        const reason = {};
        const failure = Promise.reject(reason);
        const first = Promise.any([failure, gate]);
        Promise.allSettled([failure, first]).then(rows => {
            emit(new Uint8Array([rows[0].reason === reason && rows[1].value === 42
                && rows[0].status === 'rejected' && rows[1].status === 'fulfilled' ? 49 : 99]));
        });
    }
";
const CONSUMER_CLEAR: &str = "reply = undefined;";

const CONSUMER_NAMED_ASYNC_FUNCTIONS_SETUP: &str = "
    var reply;
    const gate = new Promise(resolve => { reply = resolve; });
    let run = async function recurse(depth, value) {
        if (depth === 2) value = await gate;
        if (depth > 0) return recurse(depth - 1, value);
        return value === 42 ? recurse : undefined;
    };
    const saved = run;
    run(2).then(result => emit(new Uint8Array([result === saved ? 101 : 99])));
    run = undefined;
";

const CONSUMER_PROXY_SETUP: &str = r"
    var reply;
    const gate = new Promise(resolve => { reply = resolve; });
    const pair = (() => {
        const target = value => value + 1;
        let calls = 0;
        const handler = {
            apply(fn, receiver, args) {
                calls++;
                if (this !== handler || fn !== target || receiver !== handler) return 0;
                return Reflect.apply(fn, receiver, args) + 1;
            },
        };
        const pair = Proxy.revocable(target, handler);
        gate.then(value => {
            const live = proxy === pair.proxy && revoke === pair.revoke
                && typeof proxy === 'function'
                && Reflect.apply(proxy, handler, [value]) === 44;
            emit(new Uint8Array([live ? 42 : 99]));
            const cleared = revoke() === undefined && revoke() === undefined;
            let revoked = false;
            try { Reflect.apply(proxy, handler, [value]); }
            catch (error) { revoked = error instanceof TypeError; }
            emit(new Uint8Array([cleared && revoked && calls === 1 && typeof proxy === 'function' ? 43 : 99]));
        });
        return pair;
    })();
    const proxy = pair.proxy;
    const revoke = pair.revoke;
";

fn consumer_seed(store: &impl Store, profile: ScriptProfile) {
    let (source, format, create): (_, _, fn(&mut _, _, &[_]) -> _) = match profile {
        ScriptProfile::StringFromCodePoint55 => (
            string_from_code_point::CONSUMER_SETUP,
            STRING_FROM_CODE_POINT_CONSUMER_MESSAGE_DELIVERY_FORMAT,
            create_string_from_code_point_compartment,
        ),
        ScriptProfile::ArrayPrototypeToString56 => (
            array_string::CONSUMER_SETUP,
            ARRAY_PROTOTYPE_TO_STRING_CONSUMER_MESSAGE_DELIVERY_FORMAT,
            create_array_prototype_to_string_compartment,
        ),
        ScriptProfile::Proxy62 => (
            CONSUMER_PROXY_SETUP,
            PROXY_CONSUMER_MESSAGE_DELIVERY_FORMAT,
            create_proxy_compartment,
        ),
        ScriptProfile::Json61 => (
            json_guest::CONSUMER_SETUP,
            JSON_CONSUMER_MESSAGE_DELIVERY_FORMAT,
            create_json_compartment,
        ),
        ScriptProfile::ObjectDescriptors60 => (
            object_descriptors::CONSUMER_SETUP,
            OBJECT_DESCRIPTORS_CONSUMER_MESSAGE_DELIVERY_FORMAT,
            create_object_descriptors_compartment,
        ),
        ScriptProfile::BigIntOperators59 => (
            bigint_operators::CONSUMER_SETUP,
            BIGINT_OPERATORS_CONSUMER_MESSAGE_DELIVERY_FORMAT,
            create_bigint_operators_compartment,
        ),
        ScriptProfile::BigIntComparisons58 => (
            bigint_comparisons::CONSUMER_SETUP,
            BIGINT_COMPARISONS_CONSUMER_MESSAGE_DELIVERY_FORMAT,
            create_bigint_comparisons_compartment,
        ),
        ScriptProfile::BigIntObjects57 => (
            bigint_objects::CONSUMER_SETUP,
            BIGINT_OBJECTS_CONSUMER_MESSAGE_DELIVERY_FORMAT,
            create_bigint_objects_compartment,
        ),
        ScriptProfile::RegExpProperties54 => (
            regexp_properties::CONSUMER_SETUP,
            REGEXP_PROPERTIES_CONSUMER_MESSAGE_DELIVERY_FORMAT,
            create_regexp_properties_compartment,
        ),
        ScriptProfile::ArrayReduction53 => (
            array_reduction::CONSUMER_SETUP,
            ARRAY_REDUCTION_CONSUMER_MESSAGE_DELIVERY_FORMAT,
            create_array_reduction_compartment,
        ),
        ScriptProfile::NamedAsyncFunctions52 => (
            CONSUMER_NAMED_ASYNC_FUNCTIONS_SETUP,
            NAMED_ASYNC_FUNCTIONS_CONSUMER_MESSAGE_DELIVERY_FORMAT,
            create_named_async_functions_compartment,
        ),
        ScriptProfile::LargeByteViews50 => (
            large_byte_views::CONSUMER_SETUP,
            LARGE_BYTE_VIEWS_CONSUMER_MESSAGE_DELIVERY_FORMAT,
            create_large_byte_views_compartment,
        ),
        ScriptProfile::RegExp43 => (
            regexp_consumer::SETUP,
            REGEXP_CONSUMER_MESSAGE_DELIVERY_FORMAT,
            create_regexp_compartment,
        ),
        ScriptProfile::SetComposition => (
            CONSUMER_SET_COMPOSITION_SETUP,
            SET_COMPOSITION_CONSUMER_MESSAGE_DELIVERY_FORMAT,
            create_set_composition_compartment,
        ),
        ScriptProfile::AggregateError => (
            CONSUMER_AGGREGATE_SETUP,
            AGGREGATE_ERROR_CONSUMER_MESSAGE_DELIVERY_FORMAT,
            create_aggregate_error_compartment,
        ),
        ScriptProfile::TemplateLiterals => (
            CONSUMER_TEMPLATE_SETUP,
            TEMPLATE_LITERALS_CONSUMER_MESSAGE_DELIVERY_FORMAT,
            create_template_literals_compartment,
        ),
        ScriptProfile::ReflectCall => (
            CONSUMER_REFLECT_CALL_SETUP,
            REFLECT_CALL_CONSUMER_MESSAGE_DELIVERY_FORMAT,
            create_reflect_call_compartment,
        ),
        ScriptProfile::ArgumentsObject => (
            CONSUMER_ARGUMENTS_OBJECT_SETUP,
            ARGUMENTS_OBJECT_CONSUMER_MESSAGE_DELIVERY_FORMAT,
            create_arguments_object_compartment,
        ),
        ScriptProfile::PublicClassElements => (
            CONSUMER_PUBLIC_CLASS_ELEMENTS_SETUP,
            PUBLIC_CLASS_ELEMENTS_CONSUMER_MESSAGE_DELIVERY_FORMAT,
            create_public_class_elements_compartment,
        ),
        ScriptProfile::PrivateClassElements => (
            CONSUMER_PRIVATE_CLASS_ELEMENTS_SETUP,
            PRIVATE_CLASS_ELEMENTS_CONSUMER_MESSAGE_DELIVERY_FORMAT,
            create_private_class_elements_compartment,
        ),
        ScriptProfile::OptionalChainsAndLogicalAssignment => (
            CONSUMER_OPTIONAL_CHAINS_AND_LOGICAL_ASSIGNMENT_SETUP,
            OPTIONAL_CHAINS_AND_LOGICAL_ASSIGNMENT_CONSUMER_MESSAGE_DELIVERY_FORMAT,
            create_optional_chains_and_logical_assignment_compartment,
        ),
        ScriptProfile::AsyncIteration => (
            CONSUMER_ASYNC_ITERATION_SETUP,
            ASYNC_ITERATION_CONSUMER_MESSAGE_DELIVERY_FORMAT,
            create_async_iteration_compartment,
        ),
        ScriptProfile::AssignmentPatterns => (
            CONSUMER_ASSIGNMENT_PATTERNS_SETUP,
            ASSIGNMENT_PATTERNS_CONSUMER_MESSAGE_DELIVERY_FORMAT,
            create_assignment_patterns_compartment,
        ),
        ScriptProfile::AsyncGenerators => (
            CONSUMER_ASYNC_GENERATORS_SETUP,
            ASYNC_GENERATORS_CONSUMER_MESSAGE_DELIVERY_FORMAT,
            create_async_generators_compartment,
        ),
        ScriptProfile::DerivedClasses => (
            CONSUMER_DERIVED_CLASSES_SETUP,
            DERIVED_CLASSES_CONSUMER_MESSAGE_DELIVERY_FORMAT,
            create_derived_classes_compartment,
        ),
        ScriptProfile::NewTarget => (
            CONSUMER_NEW_TARGET_SETUP,
            NEW_TARGET_CONSUMER_MESSAGE_DELIVERY_FORMAT,
            create_new_target_compartment,
        ),
        ScriptProfile::BaseClasses => (
            CONSUMER_BASE_CLASSES_SETUP,
            BASE_CLASSES_CONSUMER_MESSAGE_DELIVERY_FORMAT,
            create_base_classes_compartment,
        ),
        ScriptProfile::Uint8ArrayIteration => (
            CONSUMER_UINT8_ITERATION_SETUP,
            UINT8ARRAY_ITERATION_CONSUMER_MESSAGE_DELIVERY_FORMAT,
            create_uint8array_iteration_compartment,
        ),
        ScriptProfile::PromiseCombinators => (
            CONSUMER_COMBINATORS_SETUP,
            PROMISE_COMBINATORS_CONSUMER_MESSAGE_DELIVERY_FORMAT,
            create_promise_combinators_compartment,
        ),
        ScriptProfile::Generators => (
            CONSUMER_GENERATOR_SETUP,
            GENERATORS_CONSUMER_MESSAGE_DELIVERY_FORMAT,
            create_generators_compartment,
        ),
        ScriptProfile::NativeErrors => (
            CONSUMER_NATIVE_ERRORS_SETUP,
            NATIVE_ERRORS_CONSUMER_MESSAGE_DELIVERY_FORMAT,
            create_native_errors_compartment,
        ),
        ScriptProfile::DurableSet => (
            CONSUMER_DURABLE_SET_SETUP,
            DURABLE_SET_CONSUMER_MESSAGE_DELIVERY_FORMAT,
            create_durable_set_compartment,
        ),
        ScriptProfile::BoxedScalars => (
            CONSUMER_BOXED_SCALARS_SETUP,
            BOXED_SCALARS_CONSUMER_MESSAGE_DELIVERY_FORMAT,
            create_boxed_scalars_compartment,
        ),
        ScriptProfile::Bitwise => (
            CONSUMER_BITWISE_SETUP,
            BITWISE_CONSUMER_MESSAGE_DELIVERY_FORMAT,
            create_bitwise_compartment,
        ),
        ScriptProfile::Exponentiation => (
            CONSUMER_SETUP,
            CONSUMER_MESSAGE_DELIVERY_FORMAT,
            create_exponentiation_compartment,
        ),
        _ => unreachable!("unsupported consumer fixture profile"),
    };
    let mut group = store.begin(None).unwrap();
    initialize_consumer_for_profile(&mut group, CONSUMER_LINEAGE, profile).unwrap();
    let endowment = if profile == ScriptProfile::RegExp43 {
        "out"
    } else {
        "emit"
    };
    create(
        &mut group,
        COMPARTMENT,
        &[Endowment {
            name: endowment.into(),
            tag: 35,
        }],
    )
    .unwrap();
    for source in [source, CONSUMER_CLEAR] {
        let artifact = compile_artifact_for_profile(source, profile).unwrap();
        install_for_profile(&mut group, COMPARTMENT, &artifact, profile).unwrap();
    }
    let setup_budget = if profile == ScriptProfile::LargeByteViews50 {
        large_byte_views::SETUP_BUDGET
    } else {
        BUDGET
    };
    execute_with_budget(&mut group, source, setup_budget);
    let receipt = retain_resolver(
        &mut group,
        CONSUMER_ORIGIN,
        &"reply".encode_utf16().collect::<Vec<_>>(),
        PinEntropy::new([0x7b; 16]),
        "pending",
    )
    .unwrap()
    .unwrap();
    execute(&mut group, CONSUMER_CLEAR);
    publish(
        group,
        "pending",
        format,
        &receipt.serial().get().to_be_bytes(),
    );
}

fn consumer_reply(store: &impl Store) -> Value {
    consumer_reply_with_budget(store, BUDGET)
}

fn consumer_reply_with_budget(store: &impl Store, budget: u64) -> Value {
    deliver_consumer_reply(store, budget, false)
}

fn deliver_consumer_reply(store: &impl Store, budget: u64, expect_abort: bool) -> Value {
    let head = store.snapshot().unwrap().unwrap();
    let serial = std::num::NonZeroU128::new(u128::from_be_bytes(
        head.consumer.as_slice().try_into().unwrap(),
    ))
    .unwrap();
    let Some(token) = recover_resolver(store, &head, CONSUMER_ORIGIN, serial).unwrap() else {
        return json!({"retired": true});
    };
    let mut group = open_consumer(store, &head, CONSUMER_LINEAGE).unwrap();
    let progress = run_resolver_delivery(
        &mut group,
        CONSUMER_ORIGIN,
        &token,
        Scalar::NumberBits(42.0f64.to_bits()),
        budget,
    )
    .unwrap();
    let fuel = match progress {
        DeliveryProgress::Quiescent { fuel } => fuel,
        DeliveryProgress::FuelExhausted { fuel } if budget != BUDGET => {
            group.discard().unwrap();
            return json!({"exhausted": fuel_json(fuel), "state": inspect(store, &[])});
        }
        _ => panic!("consumer reply did not quiesce"),
    };
    assert!(release_resolver(&mut group, CONSUMER_ORIGIN, &token).unwrap());
    if expect_abort {
        let result = publish_attempt(group, "retired", &head.format_version, &head.consumer);
        assert!(matches!(result, Publication::Failed(_)), "{result:?}");
        return json!({"aborted": fuel_json(fuel), "state": inspect(store, &[])});
    }
    publish(group, "retired", &head.format_version, &head.consumer);
    json!({"fuel": fuel_json(fuel), "state": inspect(store, &["retired"])})
}

#[cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]
fn consumer_sqlite_export(command: &Value, profile: ScriptProfile) -> Value {
    use pigiron::sqlite::SqliteStore;
    use std::path::Path;

    let path = Path::new(command["database"].as_str().unwrap());
    consumer_seed(&SqliteStore::open(path).unwrap(), profile);
    let transfer = SqliteStore::open(path)
        .unwrap()
        .export_transfer(CONSUMER_LINEAGE_HEX)
        .unwrap()
        .to_json();

    // Keep the transfer source frozen. The control has simulated dispatch.
    let control = path.with_file_name("control.db");
    consumer_seed(&SqliteStore::open(&control).unwrap(), profile);
    let reply = consumer_reply(&SqliteStore::open(&control).unwrap());
    let mut export = json!({ "backend": "sqlite", "transfer": transfer, "reply": reply });
    if matches!(
        profile,
        ScriptProfile::RegExpProperties54
            | ScriptProfile::StringFromCodePoint55
            | ScriptProfile::ArrayPrototypeToString56
            | ScriptProfile::BigIntObjects57
            | ScriptProfile::BigIntComparisons58
            | ScriptProfile::BigIntOperators59
            | ScriptProfile::ObjectDescriptors60
            | ScriptProfile::Json61
            | ScriptProfile::Proxy62
    ) {
        let retry = path.with_file_name("retry.db");
        consumer_seed(&SqliteStore::open(&retry).unwrap(), profile);
        let exact = export["reply"]["fuel"]["consumed"].as_u64().unwrap();
        let before = SqliteStore::open(&retry)
            .unwrap()
            .export_transfer(CONSUMER_LINEAGE_HEX)
            .unwrap()
            .to_json();
        let exhausted = consumer_reply_with_budget(&SqliteStore::open(&retry).unwrap(), exact - 1);
        let after = SqliteStore::open(&retry)
            .unwrap()
            .export_transfer(CONSUMER_LINEAGE_HEX)
            .unwrap()
            .to_json();
        assert_eq!(before, after, "consumer exhaustion changed the checkpoint");
        assert_eq!(exhausted["exhausted"]["remaining"], 0);
        let exact = consumer_reply_with_budget(&SqliteStore::open(&retry).unwrap(), exact);
        assert_eq!(exact["fuel"]["remaining"], 0);
        export["retry"] = json!({"exhausted": exhausted, "exact": exact});
    }
    export
}

#[cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]
fn consumer_sqlite_import(command: &Value) -> Value {
    use pigiron::sqlite::SqliteStore;

    let path = command["database"].as_str().unwrap();
    let result = LogicalCheckpoint::from_json(&command["transfer"], CONSUMER_LINEAGE_HEX)
        .and_then(|image| SqliteStore::open(path)?.import_transfer(&image, CONSUMER_LINEAGE_HEX));
    match result {
        Ok(()) => {
            let reply = consumer_reply(&SqliteStore::open(path).unwrap());
            json!({"backend": "sqlite", "reply": reply})
        }
        Err(error) => json!({"error": error.to_string()}),
    }
}

#[cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]
fn script_sqlite(command: &Value, fixture: &Fixture) -> Value {
    use pigiron::sqlite::SqliteStore;

    let path = command["database"].as_str().unwrap();
    let open = || SqliteStore::open(path).unwrap();
    let short_budget = command["shortBudget"].as_u64();
    let setup_budget = command["shortSetupBudget"].as_u64();
    if fixture.profile == ScriptProfile::LargeByteViews50
        && short_budget.is_none()
        && setup_budget.is_none()
    {
        let store = open();
        let observation = seed(&store, fixture, None);
        let resumed = resume(&store, fixture, None);
        let verified = verify(&store, fixture);
        return json!({"backend": "sqlite", "seed": observation, "resume": resumed, "verify": verified});
    }
    let observation = seed(&open(), fixture, setup_budget);
    if let Some(budget) = short_budget {
        assert_eq!(
            abort(&open(), fixture, budget)["state"],
            observation["state"]
        );
        assert_eq!(inspect(&open(), &["pending"]), observation["state"]);
    }
    let resume = resume(&open(), fixture, short_budget);
    let verify = verify(&open(), fixture);
    json!({"backend": "sqlite", "seed": observation, "resume": resume, "verify": verify})
}

fn main() {
    let command = read_frame().unwrap();
    let short_budget = command["shortBudget"].as_u64();
    let short_setup_budget = command["shortSetupBudget"].as_u64();
    let operation = command["command"].as_str();
    let profile = command["profile"].as_str();
    let fixture = match profile {
        Some("protected") => &PROTECTED,
        Some("bindings") => &BINDINGS,
        Some("iterators") => &ITERATORS,
        Some("binary") => &BINARY,
        Some("map") => &INDEXED_MAP,
        Some("patterns") => &PATTERNS,
        Some("string-iterators") => &STRING_ITERATORS,
        Some("promise-methods") => &PROMISE_METHODS,
        Some("for-in") => &FOR_IN,
        Some("bound-functions") => &BOUND_FUNCTIONS,
        Some("spread") => &SPREAD,
        Some("object-rest-spread") => &OBJECT_REST_SPREAD,
        Some("object-methods") => &OBJECT_METHODS,
        Some("exact-math") => &EXACT_MATH,
        Some("array-methods") => &ARRAY_METHODS,
        Some("guest-symbols") => &GUEST_SYMBOLS,
        Some("coalescing") => &COALESCING,
        Some("exponentiation") => &EXPONENTIATION,
        Some("bitwise") => &BITWISE,
        Some("boxed-scalars") => &BOXED_SCALARS,
        Some("durable-set") => &DURABLE_SET,
        Some("set-composition") => &SET_COMPOSITION,
        Some("native-errors") => &NATIVE_ERRORS,
        Some("aggregate-error") => &AGGREGATE_ERROR,
        Some("generators") => &GENERATORS,
        Some("template-literals") => &TEMPLATE_LITERALS,
        Some("uint8array-iteration") => &UINT8ARRAY_ITERATION,
        Some("base-classes") => &BASE_CLASSES,
        Some("reflect-call") => &REFLECT_CALL,
        Some("arguments-object") => &ARGUMENTS_OBJECT,
        Some("public-class-elements") => &PUBLIC_CLASS_ELEMENTS,
        Some("private-class-elements") => &PRIVATE_CLASS_ELEMENTS,
        Some("optional-chains-and-logical-assignment") => &OPTIONAL_CHAINS_AND_LOGICAL_ASSIGNMENT,
        Some("async-iteration") => &ASYNC_ITERATION,
        Some("assignment-patterns") => &ASSIGNMENT_PATTERNS,
        Some("large-byte-views") => &LARGE_BYTE_VIEWS,
        Some("named-async-functions") => &NAMED_ASYNC_FUNCTIONS,
        Some("array-reduction") => &ARRAY_REDUCTION,
        Some("regexp-properties") => &REGEXP_PROPERTIES,
        Some("string-from-code-point") => &STRING_FROM_CODE_POINT,
        Some("array-string") => &ARRAY_PROTOTYPE_TO_STRING,
        Some("bigint-objects") => &BIGINT_OBJECTS,
        Some("bigint-operators") => &BIGINT_OPERATORS,
        Some("object-descriptors") => &OBJECT_DESCRIPTORS,
        Some("json") => &JSON_GUEST,
        Some("bigint-comparisons") => &BIGINT_COMPARISONS,
        Some("async-generators") => &ASYNC_GENERATORS,
        Some("derived-classes") => &DERIVED_CLASSES,
        Some("new-target") => &NEW_TARGET,
        Some("promise-combinators") => &PROMISE_COMBINATORS,
        Some("proxy62") => &PROXY,
        Some("regexp43")
            if matches!(
                operation,
                Some("consumerSeed" | "consumerNativeExport" | "consumerNativeImport")
            ) =>
        {
            &ASYNC
        }
        Some("async") | None => &ASYNC,
        _ => panic!("unrecognized fixture profile"),
    };
    let consumer_profile = match (profile, fixture.profile) {
        (Some("regexp43"), _) => ScriptProfile::RegExp43,
        (Some("proxy62"), _) => ScriptProfile::Proxy62,
        (
            _,
            profile @ (ScriptProfile::Json61
            | ScriptProfile::ObjectDescriptors60
            | ScriptProfile::BigIntOperators59
            | ScriptProfile::BigIntComparisons58
            | ScriptProfile::BigIntObjects57
            | ScriptProfile::ArrayPrototypeToString56
            | ScriptProfile::StringFromCodePoint55
            | ScriptProfile::RegExpProperties54
            | ScriptProfile::ArrayReduction53
            | ScriptProfile::NamedAsyncFunctions52
            | ScriptProfile::LargeByteViews50
            | ScriptProfile::Bitwise
            | ScriptProfile::BoxedScalars
            | ScriptProfile::DurableSet
            | ScriptProfile::SetComposition
            | ScriptProfile::NativeErrors
            | ScriptProfile::AggregateError
            | ScriptProfile::Generators
            | ScriptProfile::PromiseCombinators
            | ScriptProfile::TemplateLiterals
            | ScriptProfile::Uint8ArrayIteration
            | ScriptProfile::BaseClasses
            | ScriptProfile::NewTarget
            | ScriptProfile::ReflectCall
            | ScriptProfile::ArgumentsObject
            | ScriptProfile::PublicClassElements
            | ScriptProfile::PrivateClassElements
            | ScriptProfile::OptionalChainsAndLogicalAssignment
            | ScriptProfile::AsyncIteration
            | ScriptProfile::AsyncGenerators
            | ScriptProfile::AssignmentPatterns
            | ScriptProfile::DerivedClasses),
        ) => profile,
        _ => ScriptProfile::Exponentiation,
    };
    let result = match operation {
        Some("validateConsumerTransfer") => {
            let enrollment = command["enrollment"].as_str().unwrap_or("");
            let validation = LogicalCheckpoint::from_json(&command["transfer"], enrollment);
            json!({"valid": validation.is_ok(), "error": validation.err().map(|error| error.to_string())})
        }
        Some("consumerSeed") => {
            let store = BrowserStore::default();
            consumer_seed(&store, consumer_profile);
            inspect(&store, &[])
        }
        Some("consumerReplyAbort") => {
            deliver_consumer_reply(&BrowserStore::default(), BUDGET, true)
        }
        Some("consumerReply") => match short_budget {
            Some(budget) => consumer_reply_with_budget(&BrowserStore::default(), budget),
            None => consumer_reply(&BrowserStore::default()),
        },
        #[cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]
        Some("consumerNativeExport") => consumer_sqlite_export(&command, consumer_profile),
        #[cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]
        Some("consumerNativeImport") => consumer_sqlite_import(&command),
        #[cfg(not(all(feature = "native-sqlite", not(target_arch = "wasm32"))))]
        Some("consumerNativeExport" | "consumerNativeImport") => {
            panic!("consumer transfer parity requires a native build with native-sqlite")
        }
        #[cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]
        Some("scriptSqlite") => script_sqlite(&command, fixture),
        #[cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]
        Some("scriptSqliteExport") => {
            let store =
                pigiron::sqlite::SqliteStore::open(command["database"].as_str().unwrap()).unwrap();
            let observation = seed(&store, fixture, None);
            let image = store.export_transfer("native-to-browser").unwrap();
            json!({"backend": "sqlite", "seed": observation, "transfer": image.to_json()})
        }
        #[cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]
        Some(operation @ ("scriptSqliteImport" | "proxySqliteImportRevoked")) => {
            use pigiron::sqlite::SqliteStore;
            let path = std::path::Path::new(command["database"].as_str().unwrap());
            let verify_revoked = operation == "proxySqliteImportRevoked";
            let enrolled = if verify_revoked {
                assert_eq!(fixture.profile, ScriptProfile::Proxy62);
                "native-to-browser"
            } else {
                "browser-to-native"
            };
            let store = SqliteStore::open(path).unwrap();
            let result = LogicalCheckpoint::from_json(&command["transfer"], enrolled)
                .and_then(|image| store.import_transfer(&image, enrolled));
            if let Err(error) = result {
                json!({"backend": "sqlite", "error": error.to_string()})
            } else {
                drop(store);
                let open = || SqliteStore::open(path).unwrap();
                if verify_revoked {
                    json!({"backend": "sqlite", "verify": verify(&open(), fixture)})
                } else {
                    if let Some(budget) = short_budget {
                        let before = open().export_transfer(enrolled).unwrap();
                        abort(&open(), fixture, budget);
                        assert_eq!(
                            before.to_json(),
                            open().export_transfer(enrolled).unwrap().to_json()
                        );
                    }
                    let resumed = resume(&open(), fixture, short_budget);
                    let verified = verify(&open(), fixture);
                    json!({"backend": "sqlite", "resume": resumed, "verify": verified})
                }
            }
        }
        Some("native") => {
            let store = MemoryStore::new();
            let seed = seed(&store, fixture, short_setup_budget);
            let resume = resume(&store, fixture, short_budget);
            let verify = verify(&store, fixture);
            json!({"seed": seed, "resume": resume, "verify": verify})
        }
        Some("nativeExport") => {
            let store = MemoryStore::new();
            let observation = seed(&store, fixture, None);
            let image = store.export_checkpoint("native-to-browser").unwrap();
            json!({"seed": observation, "transfer": image.to_json()})
        }
        Some("nativeImport") => {
            match LogicalCheckpoint::from_json(&command["transfer"], "browser-to-native") {
                Ok(image) => {
                    let store = MemoryStore::from_checkpoint(image);
                    if matches!(
                        fixture.profile,
                        ScriptProfile::ForIn
                            | ScriptProfile::IterableSpread
                            | ScriptProfile::ObjectRestSpread
                            | ScriptProfile::ObjectMethods
                            | ScriptProfile::ExactMath
                            | ScriptProfile::ArrayMethods
                            | ScriptProfile::GuestSymbols
                            | ScriptProfile::Coalescing
                            | ScriptProfile::Exponentiation
                            | ScriptProfile::Bitwise
                            | ScriptProfile::BoxedScalars
                            | ScriptProfile::DurableSet
                            | ScriptProfile::SetComposition
                            | ScriptProfile::NativeErrors
                            | ScriptProfile::AggregateError
                            | ScriptProfile::Generators
                            | ScriptProfile::PromiseCombinators
                            | ScriptProfile::TemplateLiterals
                            | ScriptProfile::Uint8ArrayIteration
                            | ScriptProfile::BaseClasses
                            | ScriptProfile::NewTarget
                            | ScriptProfile::ReflectCall
                            | ScriptProfile::ArgumentsObject
                            | ScriptProfile::PublicClassElements
                            | ScriptProfile::PrivateClassElements
                            | ScriptProfile::OptionalChainsAndLogicalAssignment
                            | ScriptProfile::AsyncIteration
                            | ScriptProfile::AsyncGenerators
                            | ScriptProfile::AssignmentPatterns
                            | ScriptProfile::DerivedClasses
                    ) {
                        if let Some(budget) = short_budget {
                            let before = store.export_checkpoint("rollback").unwrap().to_json();
                            let abandoned = abort(&store, fixture, budget);
                            assert_eq!(abandoned["state"], inspect(&store, &["pending"]));
                            assert_eq!(
                                before,
                                store.export_checkpoint("rollback").unwrap().to_json(),
                                "abandoned native retry changed the imported checkpoint"
                            );
                        }
                    }
                    let resume = resume(&store, fixture, short_budget);
                    let verify = verify(&store, fixture);
                    json!({"resume": resume, "verify": verify})
                }
                Err(error) => json!({"error": format!("{error}")}),
            }
        }
        Some("validateTransfer") => {
            let validation =
                LogicalCheckpoint::from_json(&command["transfer"], "native-to-browser");
            json!({"valid": validation.is_ok(), "error": validation.err().map(|error| error.to_string())})
        }
        Some("damageFixturePoint") => {
            assert!(matches!(
                fixture.profile,
                ScriptProfile::StringIterators
                    | ScriptProfile::PromiseMethods
                    | ScriptProfile::ForIn
                    | ScriptProfile::ObjectRestSpread
            ));
            let key = PointKey {
                space: match command["space"].as_u64() {
                    Some(1) => Space::Heap,
                    Some(3) => Space::Execution,
                    _ => panic!("unrecognized damage point namespace"),
                },
                key: serde_json::from_value(command["key"].clone()).unwrap(),
            };
            let change = if command["record"].is_null() {
                Change::Delete(key)
            } else {
                Change::Put(
                    key,
                    serde_json::from_value(command["record"].clone()).unwrap(),
                )
            };
            let store = BrowserStore::default();
            let mut group = store.begin(Some("pending")).unwrap();
            group.stage_group(&[change]).unwrap();
            publish(group, "damaged", fixture.format, &[4]);
            inspect(&store, &["pending"])
        }
        Some("probeCorrupt") => {
            let store = BrowserStore::default();
            let revision = command["revision"].as_str().unwrap_or("pending");
            let mut group = store.begin(Some(revision)).unwrap();
            let error = run_delivery(&mut group, COMPARTMENT, fixture.settle, BUDGET).unwrap_err();
            assert_eq!(error.kind, StoreErrorKind::Corrupt);
            // A failed bounded read can already have invalidated this group.
            drop(group);
            json!({"error": error.diagnostic, "state": inspect(&store, &["pending"])})
        }
        Some("proxyPublicationAbort") => {
            assert_eq!(fixture.profile, ScriptProfile::Proxy62);
            settle(&BrowserStore::default(), fixture, None, true)
        }
        Some("abort") => abort(&BrowserStore::default(), fixture, short_budget.unwrap()),
        Some(command @ ("denseByteSeed" | "denseByteHarden" | "denseByteVerify")) => {
            dense_byte_hardening::run(command)
        }
        Some("seed") => seed(&BrowserStore::default(), fixture, short_setup_budget),
        Some("resume") => resume(&BrowserStore::default(), fixture, short_budget),
        Some("verify") => verify(&BrowserStore::default(), fixture),
        Some("inspect") => {
            let store = BrowserStore::default();
            let revisions: Vec<_> = command["revisions"]
                .as_array()
                .unwrap()
                .iter()
                .map(|revision| revision.as_str().unwrap())
                .collect();
            inspect(&store, &revisions)
        }
        _ => panic!("unrecognized trusted browser fixture command"),
    };
    write_frame(&json!({"result": result})).unwrap();
}

#[cfg(all(test, feature = "native-sqlite", not(target_arch = "wasm32")))]
mod native_checkpoint_tests {
    use std::{fs, path::PathBuf};

    use pigiron::sqlite::SqliteStore;

    use super::*;

    #[test]
    fn proxy62_reopens_live_and_revoked_checkpoints() {
        check_restart(&PROXY, "proxy62", &[&[&[41]], &[&[8], &[42]], &[&[43]]]);
    }

    #[test]
    fn exponentiation_reopens_pending_memory_and_sqlite_checkpoints() {
        check_restart(
            &EXPONENTIATION,
            "exponentiation",
            &[
                &[&[230]],
                &[&[8], &[231], &[232], &[233], &[234]],
                &[&[235], &[236]],
            ],
        );
    }

    #[test]
    fn aggregate_error_reopens_pending_memory_and_sqlite_checkpoints() {
        check_restart(
            &AGGREGATE_ERROR,
            "aggregate-error",
            &[&[&[36]], &[&[8], &[37]], &[&[38]]],
        );
    }

    #[test]
    fn public_class_elements_reopen_pending_memory_and_sqlite_checkpoints() {
        check_restart(
            &PUBLIC_CLASS_ELEMENTS,
            "public-class-elements",
            &[&[&[72]], &[&[8], &[73]], &[&[74]]],
        );
    }

    #[test]
    fn private_class_elements_reopen_pending_memory_and_sqlite_checkpoints() {
        check_restart(
            &PRIVATE_CLASS_ELEMENTS,
            "private-class-elements",
            &[&[&[76]], &[&[8], &[77]], &[&[78]]],
        );
    }

    #[test]
    fn optional_chains_and_logical_assignment_reopen_pending_memory_and_sqlite_checkpoints() {
        check_restart(
            &OPTIONAL_CHAINS_AND_LOGICAL_ASSIGNMENT,
            "optional-chains-and-logical-assignment",
            &[&[&[80]], &[&[8], &[81]], &[&[82]]],
        );
    }

    #[test]
    fn async_iteration_reopen_pending_memory_and_sqlite_checkpoints() {
        check_restart(
            &ASYNC_ITERATION,
            "async-iteration",
            &[&[&[84]], &[&[8], &[85]], &[&[86]]],
        );
    }

    #[test]
    fn assignment_patterns_reopen_pending_memory_and_sqlite_checkpoints() {
        check_restart(
            &ASSIGNMENT_PATTERNS,
            "assignment-patterns",
            &[&[&[92]], &[&[8], &[93]], &[&[94]]],
        );
    }

    #[test]
    fn async_generators_reopen_pending_memory_and_sqlite_checkpoints() {
        check_restart(
            &ASYNC_GENERATORS,
            "async-generators",
            &[&[&[88]], &[&[8], &[89]], &[&[90]]],
        );
    }

    #[test]
    fn async_generators_reopen_parked_class_and_expression_builders() {
        let fixture = Fixture {
            profile: ScriptProfile::AsyncGenerators,
            format: ASYNC_GENERATORS_FORMAT,
            setup: "
                let finish, classResult, expressionResult, ordinaryResult;
                const gate = new Promise(resolve => { finish = resolve; });
                async function ordinary() { ordinaryResult = await gate; }
                ordinary();
                async function* buildClass() {
                    class Checked {
                        first() { return 2; }
                        [await gate]() { return 40; }
                    }
                    const instance = new Checked();
                    return instance.first() + instance.ready();
                }
                async function* buildExpression() {
                    const add = (a, b) => a + b;
                    return add(...[2], {...{first: 40}, [await gate]: 0}.first);
                }
                buildClass().next().then(result => {
                    classResult = result.done && result.value === 42;
                    out(classResult ? 95 : 99);
                });
                buildExpression().next().then(result => {
                    expressionResult = result.done && result.value === 42;
                    out(expressionResult ? 96 : 99);
                });
                out(classResult === undefined && expressionResult === undefined ? 94 : 99);
            ",
            settle: "finish('ready');",
            verify: "out(classResult && expressionResult && ordinaryResult === 'ready' ? 97 : 99);",
        };
        let image = check_restart(
            &fixture,
            "async-generator-parked-builders",
            &[&[&[94]], &[&[8], &[95], &[96]], &[&[97]]],
        );
        assert_checkpoint_point(&image, b"script-async-frame/", |_| true);
        assert_checkpoint_point(&image, b"script-class-builder/\x02", |_| true);
        assert_checkpoint_point(&image, b"script-async-generator-object-literal/", |_| true);
        assert_checkpoint_point(&image, b"script-async-generator-spread/", |_| true);
        assert_checkpoint_point(&image, b"script-spread-builder/", |data| {
            data.get(5) == Some(&3)
        });
    }

    #[test]
    fn async_generators_reopen_parked_for_in_during_async_close() {
        let fixture = Fixture {
            profile: ScriptProfile::AsyncGenerators,
            format: ASYNC_GENERATORS_FORMAT,
            setup: "
                let finish, result, closeCount = 0;
                const gate = new Promise(resolve => { finish = resolve; });
                const iterable = {
                    [Symbol.asyncIterator]() { return this; },
                    next() { return {done: false, value: 1}; },
                    return() { closeCount++; return gate; }
                };
                async function* run() {
                    for (const key in {ready: 1}) {
                        for await (const value of iterable) { break; }
                        return key;
                    }
                }
                run().next().then(value => {
                    result = value.done && value.value === 'ready' && closeCount === 1;
                    out(result ? 96 : 99);
                });
                out(result === undefined ? 95 : 99);
            ",
            settle: "finish({done: true});",
            verify: "out(result ? 97 : 99);",
        };
        let image = check_restart(
            &fixture,
            "async-generator-parked-for-in",
            &[&[&[95]], &[&[8], &[96]], &[&[97]]],
        );
        assert_checkpoint_point(&image, b"script-async-generator-close/", |_| true);
        assert_checkpoint_point(&image, b"script-async-generator-frame/", |data| {
            data.get(16) == Some(&(pigiron::compiler::AsyncGeneratorMode::LoopClose as u8))
        });
        assert_checkpoint_point(&image, b"script-for-in-cursor/", |data| {
            data.get(4) == Some(&3)
        });
    }

    #[test]
    fn async_generators_reopen_draining_queue_and_reject_invalid_callbacks() {
        let fixture = Fixture {
            profile: ScriptProfile::AsyncGenerators,
            format: ASYNC_GENERATORS_FORMAT,
            setup: "
                let finish, returned, completed;
                const gate = new Promise(resolve => { finish = resolve; });
                async function* run() { out(99); }
                const iterator = run();
                iterator.return(gate).then(result => {
                    returned = result.done && result.value === 42;
                });
                iterator.next().then(result => {
                    completed = result.done && result.value === undefined;
                    out(returned && completed ? 93 : 99);
                });
                out(returned === undefined && completed === undefined ? 92 : 99);
            ",
            settle: "finish(42);",
            verify: "out(returned && completed ? 94 : 99);",
        };
        let lineage = "async-generator-drain";
        check_restart(&fixture, lineage, &[&[&[92]], &[&[8], &[93]], &[&[94]]]);

        let store = MemoryStore::new();
        seed(&store, &fixture, None);
        let image = store.export_checkpoint(lineage).unwrap().to_json();
        let handler_prefix = b"script-async-generator-handler/";
        let handler_index = image["points"]
            .as_array()
            .unwrap()
            .iter()
            .position(|point| {
                point[0][0] == 3
                    && serde_json::from_value::<Vec<u8>>(point[0][1].clone())
                        .unwrap()
                        .starts_with(handler_prefix)
            })
            .expect("draining Return has a pending handler");
        let mut mismatched = image.clone();
        let role = &mut mismatched["points"][handler_index][1][0];
        *role = json!(1 - role.as_u64().unwrap());
        let err = LogicalCheckpoint::from_json(&mismatched, lineage)
            .err()
            .expect("mismatched callback must fail transfer");
        assert_eq!(err.kind, StoreErrorKind::Corrupt);
        assert!(err.diagnostic.contains("callback backlink"), "{err:?}");

        let mut aliased = image;
        let point = &aliased["points"][handler_index];
        let key = serde_json::from_value::<Vec<u8>>(point[0][1].clone()).unwrap();
        let object = key.strip_prefix(handler_prefix).unwrap();
        let mut value = vec![6];
        value.extend_from_slice(object);
        aliased["points"]
            .as_array_mut()
            .unwrap()
            .push(json!([[0, b"heap:private-handler-alias"], value]));
        let err = LogicalCheckpoint::from_json(&aliased, lineage)
            .err()
            .expect("private guest alias must fail transfer");
        assert_eq!(err.kind, StoreErrorKind::Corrupt);
        assert!(err.diagnostic.contains("aliased"), "{err:?}");
    }

    #[test]
    fn async_generators_reopen_retained_consumer_checkpoint() {
        let store = MemoryStore::new();
        consumer_seed(&store, ScriptProfile::AsyncGenerators);
        let image = store
            .export_checkpoint(CONSUMER_LINEAGE_HEX)
            .unwrap()
            .to_json();
        let expected = consumer_reply(&store);
        assert_eq!(
            expected["state"]["formatVersion"],
            ASYNC_GENERATORS_CONSUMER_MESSAGE_DELIVERY_FORMAT
        );
        assert_eq!(expected["state"]["batches"][0][0]["payload"], json!([91]));

        let image = LogicalCheckpoint::from_json(&image, CONSUMER_LINEAGE_HEX).unwrap();
        let restored = MemoryStore::from_checkpoint(image);
        assert_eq!(consumer_reply(&restored), expected);
        assert_eq!(consumer_reply(&restored), json!({ "retired": true }));
    }

    #[test]
    fn assignment_patterns_reopen_retained_consumer_checkpoint() {
        let store = MemoryStore::new();
        consumer_seed(&store, ScriptProfile::AssignmentPatterns);
        let image = store
            .export_checkpoint(CONSUMER_LINEAGE_HEX)
            .unwrap()
            .to_json();
        let expected = consumer_reply(&store);
        assert_eq!(
            expected["state"]["formatVersion"],
            ASSIGNMENT_PATTERNS_CONSUMER_MESSAGE_DELIVERY_FORMAT
        );
        assert_eq!(expected["state"]["batches"][0][0]["payload"], json!([95]));
        assert_eq!(
            expected["fuel"]["schedule"],
            "pigiron-script-work-42+consumer-invoke-1"
        );

        let image = LogicalCheckpoint::from_json(&image, CONSUMER_LINEAGE_HEX).unwrap();
        let restored = MemoryStore::from_checkpoint(image);
        assert_eq!(consumer_reply(&restored), expected);
        assert_eq!(consumer_reply(&restored), json!({ "retired": true }));

        let directory = database_directory("assignment-patterns-consumer");
        let path = directory.0.join("checkpoint.sqlite");
        consumer_seed(
            &SqliteStore::open(&path).unwrap(),
            ScriptProfile::AssignmentPatterns,
        );
        assert_eq!(consumer_reply(&SqliteStore::open(&path).unwrap()), expected);
        assert_eq!(
            consumer_reply(&SqliteStore::open(&path).unwrap()),
            json!({ "retired": true })
        );
    }

    #[test]
    fn strict_arguments_reopen_pending_memory_and_sqlite_checkpoints() {
        check_restart(
            &ARGUMENTS_OBJECT,
            "arguments-object",
            &[&[&[68]], &[&[8], &[69]], &[&[70]]],
        );
    }

    #[test]
    fn reflective_calls_reopen_pending_memory_and_sqlite_checkpoints() {
        check_restart(
            &REFLECT_CALL,
            "reflect-call",
            &[&[&[64]], &[&[8], &[65]], &[&[66]]],
        );
    }

    #[test]
    fn derived_classes_reopen_shared_receiver_and_superclass_snapshot() {
        check_restart(
            &DERIVED_CLASSES,
            "derived-classes",
            &[&[&[60]], &[&[8], &[61]], &[&[62]]],
        );
    }

    #[test]
    fn new_target_reopens_captured_constructor_on_memory_and_sqlite() {
        check_restart(
            &NEW_TARGET,
            "new-target",
            &[&[&[56]], &[&[8], &[57]], &[&[58]]],
        );
    }

    #[test]
    fn base_classes_reopen_pending_memory_and_sqlite_checkpoints() {
        check_restart(
            &BASE_CLASSES,
            "base-classes",
            &[&[&[52]], &[&[8], &[53]], &[&[54]]],
        );
    }

    #[test]
    fn uint8array_iterators_reopen_pending_memory_and_sqlite_checkpoints() {
        check_restart(
            &UINT8ARRAY_ITERATION,
            "uint8array-iteration",
            &[&[&[48]], &[&[8], &[49]], &[&[50]]],
        );
    }

    #[test]
    fn templates_reopen_pending_memory_and_sqlite_checkpoints() {
        check_restart(
            &TEMPLATE_LITERALS,
            "template-literals",
            &[&[&[45]], &[&[8], &[46]], &[&[47]]],
        );
    }

    #[test]
    fn promise_combinators_reopen_pending_memory_and_sqlite_checkpoints() {
        check_restart(
            &PROMISE_COMBINATORS,
            "promise-combinators",
            &[&[&[42]], &[&[8], &[43]], &[&[44]]],
        );
    }

    #[test]
    fn generator_reopens_pending_memory_and_sqlite_checkpoints() {
        check_restart(
            &GENERATORS,
            "generators",
            &[&[&[39]], &[&[8], &[40]], &[&[41]]],
        );
    }

    #[test]
    fn bitwise_reopens_pending_memory_and_sqlite_checkpoints() {
        check_restart(
            &BITWISE,
            "bitwise",
            &[
                &[&[240]],
                &[
                    &[8],
                    &[127, 255, 255, 255],
                    &[192, 0, 0, 0],
                    &[241],
                    &[128, 0, 0, 0],
                    &[242],
                ],
                &[
                    &[243],
                    &[255, 255, 255, 255],
                    &[128, 0, 0, 0],
                    &[192, 0, 0, 0],
                    &[255, 255, 255, 255],
                    &[0, 0, 0, 0],
                    &[128, 0, 0, 0],
                    &[244],
                ],
            ],
        );
    }

    fn assert_checkpoint_point(image: &Value, prefix: &[u8], check: impl Fn(&[u8]) -> bool) {
        assert!(
            image["points"].as_array().unwrap().iter().any(|point| {
                let key = serde_json::from_value::<Vec<u8>>(point[0][1].clone()).unwrap();
                if point[0][0] != 3 || !key.starts_with(prefix) {
                    return false;
                }
                let data = serde_json::from_value::<Vec<u8>>(point[1].clone()).unwrap();
                check(&data)
            }),
            "missing checkpoint point {}",
            String::from_utf8_lossy(prefix)
        );
    }

    struct DatabaseDirectory(PathBuf);
    impl Drop for DatabaseDirectory {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn database_directory(lineage: &str) -> DatabaseDirectory {
        let directory =
            std::env::temp_dir().join(format!("pigiron-{lineage}-restart-{}", std::process::id()));
        fs::create_dir(&directory).unwrap();
        DatabaseDirectory(directory)
    }

    fn check_restart(fixture: &Fixture, lineage: &str, expected_batches: &[&[&[u8]]]) -> Value {
        let control = MemoryStore::new();
        let pending = seed(&control, fixture, None);
        let image = control.export_checkpoint(lineage).unwrap().to_json();
        let resumed = resume(&control, fixture, None);
        let verified = verify(&control, fixture);
        for (observation, expected) in [&pending, &resumed, &verified]
            .into_iter()
            .zip(expected_batches)
        {
            let batch = observation["state"]["batches"]
                .as_array()
                .unwrap()
                .last()
                .unwrap()
                .as_array()
                .unwrap();
            let payloads: Vec<_> = batch.iter().map(|row| &row["payload"]).collect();
            assert_eq!(json!(payloads), json!(expected));
        }
        drop(control);

        let restored = LogicalCheckpoint::from_json(&image, lineage).unwrap();
        let memory = MemoryStore::from_checkpoint(restored);
        let budget = resumed["settle"]["consumed"].as_u64().unwrap();
        assert_eq!(
            abort(&memory, fixture, budget - 1)["state"],
            pending["state"]
        );
        assert_eq!(memory.export_checkpoint(lineage).unwrap().to_json(), image);
        check_cold(fixture, &memory, &resumed, &verified);

        let directory = database_directory(lineage);
        let path = directory.0.join("checkpoint.sqlite");
        assert_eq!(
            seed(&SqliteStore::open(&path).unwrap(), fixture, None),
            pending
        );
        let sqlite = SqliteStore::open(&path).unwrap();
        assert_eq!(
            abort(&sqlite, fixture, budget - 1)["state"],
            pending["state"]
        );
        drop(sqlite);
        check_cold(
            fixture,
            &SqliteStore::open(&path).unwrap(),
            &resumed,
            &verified,
        );
        image
    }

    fn check_cold(fixture: &Fixture, store: &impl Store, resumed: &Value, verified: &Value) {
        let budget = resumed["settle"]["consumed"].as_u64().unwrap();
        let retried = resume(store, fixture, Some(budget - 1));
        assert_eq!(retried["earlier"], resumed["earlier"]);
        assert_eq!(retried["exhausted"]["consumed"], budget - 1);
        assert_eq!(retried["settle"]["consumed"], budget);
        assert_eq!(retried["settle"]["remaining"], 0);
        assert_eq!(retried["state"], resumed["state"]);
        assert_eq!(&verify(store, fixture), verified);
    }
}
