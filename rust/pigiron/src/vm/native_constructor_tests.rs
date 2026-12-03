use pigiron_promise_jobs::{Completion, PromiseId, PromiseState};

use super::*;
use crate::{
    compiler::ScriptProfile,
    heap::Heap,
    program_wire::{compile_artifact_for_profile, install_for_profile},
    store::{MemoryStore, NextHead, Publication, Store},
    vm::{
        compartment_global, evaluate_delivery, promises::ActiveScript, provision_compartment,
        Frame, FuelAccounting,
    },
};

const PROFILE: ScriptProfile = ScriptProfile::DerivedClasses;
const BUDGET: u64 = 1_000_000;

fn fuel(amount: u64) -> FuelAccounting {
    FuelAccounting {
        schedule: PROFILE.schedule(),
        initial: amount,
        consumed: 0,
        remaining: amount,
    }
}

#[test]
fn profile_50_uint8_initializer_retention_and_conversion_order() {
    use crate::vm::DeliveryProgress;

    let profile = ScriptProfile::LargeByteViews50;
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    provision_compartment(&mut group, 1, &[], profile).unwrap();
    let cases = [
        r#"
            const source = [];
            source.length = 1048577;
            Object.defineProperty(source, Symbol.iterator, { get() { throw 1; } });
            Object.defineProperty(source, "0", { get() { throw 2; } });
            new Uint8Array(source);
        "#,
        r#"
            let trace = "";
            const source = [99];
            Object.defineProperty(source, Symbol.iterator, { value: function () {
                trace += "i";
                let n = 0;
                return { next() {
                    trace += "n";
                    const index = ++n;
                    if (index === 3) return { done: true };
                    return { done: false, value: { valueOf() {
                        trace += "v";
                        return 256 + index;
                    } } };
                }, return() { throw 3; } };
            } });
            function Target() {}
            Target.prototype = Uint8Array.prototype;
            const bytes = Reflect.construct(Uint8Array, [source], Target);
            const direct = new Uint8Array(source);
            trace === "innnvv" && bytes.length === 2 &&
                bytes[0] === 1 && bytes[1] === 2 && direct.length === 1 && direct[0] === 99;
        "#,
        r#"
            let order = "";
            const indexed = [];
            Object.defineProperty(indexed, Symbol.iterator, { value: null });
            indexed.length = 4097;
            Object.defineProperty(indexed, "4095", { get() {
                order += "g";
                return { valueOf() { order += "c"; indexed[4096] = 42; return 41; } };
            } });
            function Alternate() {}
            Alternate.prototype = Uint8Array.prototype;
            const paged = Reflect.construct(Uint8Array, [indexed], Alternate);
            order === "gc" && paged.length === 4097 && paged[0] === 0 &&
                paged[4095] === 41 && paged[4096] === 42;
        "#,
    ];
    for (index, source) in cases.into_iter().enumerate() {
        let artifact = compile_artifact_for_profile(source, profile).unwrap();
        install_for_profile(&mut group, 1, &artifact, profile).unwrap();
        let (progress, result) = evaluate_delivery(&mut group, 1, source, BUDGET).unwrap();
        match (index, progress, result) {
            (
                0,
                DeliveryProgress::ResourceExhausted {
                    resource: "initializer-values",
                    fuel,
                },
                None,
            ) => {
                assert!(fuel.consumed < 20_000);
                println!(
                    "indexed initializer retention preflight: {} credits",
                    fuel.consumed
                );
            }
            (1 | 2, DeliveryProgress::Quiescent { fuel }, Some(Ok(Value::Bool(true)))) => {
                println!("initializer case {index}: {} credits", fuel.consumed);
            }
            (_, progress, _) => {
                panic!("unexpected initializer case {index} progress: {progress:?}")
            }
        }
    }
}

const SETUP: &str = r#"
    var trace = '';
    var selected = null;
    var target = (function () {}).bind(null);
    Object.defineProperty(target, 'prototype', { get() {
        trace += 'p';
        return selected;
    } });
    var object = {};
    var bag = { sample: 41 };
    var compartmentProto = Object.create(Compartment.prototype);
    var resolve;
    var executor = function (r) { trace += 'e'; resolve = r; };
    var number = { valueOf() { trace += 'n'; return 2; } };
    var message = { toString() { trace += 'm'; return 'message'; } };
    var proto = Object.create(Map.prototype);
    Object.defineProperty(proto, 'set', { get() {
        trace += 's';
        return function (key, value) {
            trace += 'a';
            if (Object.getPrototypeOf(this) !== proto) throw 'prototype';
            Map.prototype.set.call(this, key, value);
        };
    } });
    var failingIterable = { [Symbol.iterator]() {
        trace += 'i';
        return {
            next() { trace += 'n'; return { done: false, value: 3 }; },
            return() { trace += 'c'; throw 'close'; }
        };
    } };
    var iterable = { [Symbol.iterator]() {
        trace += 'i';
        var done = false;
        return { next() {
            if (done) return { done: true };
            done = true;
            return { done: false, value: [3, 4] };
        } };
    } };
    var iterated = [99];
    Object.defineProperty(iterated, Symbol.iterator, { get() {
        trace += 'i';
        return function () {
            trace += 'c';
            if (this !== iterated) throw 'receiver';
            var n = 0;
            return { next() {
                trace += 'n';
                return ++n === 3 ? { done: true } : { done: false, value: {
                    valueOf() { trace += 'v'; return n + 6; }
                } };
            } };
        };
    } });
    var throwing = [];
    Object.defineProperty(throwing, Symbol.iterator, { get() {
        trace += 't';
        throw 73;
    } });
    var arrayLike = [0, 0];
    Object.defineProperty(arrayLike, Symbol.iterator, { value: null });
    Object.defineProperty(arrayLike, '0', { get() {
        trace += 'a';
        return { valueOf() {
            trace += 'x';
            arrayLike.length = 1;
            return 3;
        } };
    } });
    Object.defineProperty(arrayLike, '1', { get() {
        trace += 'b';
        return 5;
    } });
    void 0;
"#;

fn qualification(store: &impl Store) {
    let mut group = store.begin(None).unwrap();
    provision_compartment(&mut group, 1, &[], PROFILE).unwrap();
    let artifact = compile_artifact_for_profile(SETUP, PROFILE).unwrap();
    install_for_profile(&mut group, 1, &artifact, PROFILE).unwrap();
    assert!(matches!(
        evaluate_delivery(&mut group, 1, SETUP, BUDGET).unwrap().1,
        Some(Ok(_))
    ));
    let global = compartment_global(&mut group, 1).unwrap().unwrap();
    group.begin_delivery().unwrap();
    let mut vm = Vm {
        heap: Heap::new(&mut group),
        frame: Frame::new(1, global, Value::Undefined, None, Vec::new()),
        call_depth: 0,
        private_live_owners: Default::default(),
        active_array_iterators: Vec::new(),
        executing_generators: Vec::new(),
        aggregate_error_list: Default::default(),
        reflect_list: Default::default(),
        descriptor_keys: Default::default(),
        json_usage: Default::default(),
        code_cache: Default::default(),
        meter_artifact_loads: false,
        fuel: fuel(BUDGET),
        profile: PROFILE,
        script_association: ActiveScript::Bound(None),
        output_records: 0,
        output_bytes: 0,
    };
    let [target, input, executor, number, message, prototype, iterable] = [
        "target", "object", "executor", "number", "message", "proto", "iterable",
    ]
    .map(|name| {
        vm.get_property(&Value::Object(global), &key_units(name))
            .unwrap()
    });
    let compartment = vm
        .get_property(&Value::Object(global), &key_units("Compartment"))
        .unwrap();

    for (name, fallback, kind, args, trace) in [
        (
            "Object",
            "Object.prototype",
            ObjectKind::Ordinary,
            vec![input.clone()],
            "p",
        ),
        (
            "Array",
            "Array.prototype",
            ObjectKind::Array,
            vec![Value::Number(2.0)],
            "p",
        ),
        (
            "Boolean",
            "Boolean.prototype",
            ObjectKind::BooleanWrapper,
            vec![],
            "p",
        ),
        (
            "Number",
            "Number.prototype",
            ObjectKind::NumberWrapper,
            vec![number.clone()],
            "np",
        ),
        (
            "String",
            "String.prototype",
            ObjectKind::String,
            vec![message.clone()],
            "mp",
        ),
        ("Map", "Map.prototype", ObjectKind::Map, vec![], "p"),
        ("Set", "Set.prototype", ObjectKind::Set, vec![], "p"),
        (
            "Promise",
            "Promise.prototype",
            ObjectKind::Promise,
            vec![executor.clone()],
            "pe",
        ),
        (
            "ArrayBuffer",
            "ArrayBuffer.prototype",
            ObjectKind::ArrayBuffer,
            vec![number.clone()],
            "np",
        ),
        (
            "Uint8Array",
            "Uint8Array.prototype",
            ObjectKind::Uint8Array,
            vec![Value::Number(2.0)],
            "p",
        ),
        (
            "Iterator",
            "Iterator.prototype",
            ObjectKind::Ordinary,
            vec![],
            "p",
        ),
        (
            "Compartment",
            "Object.prototype",
            ObjectKind::Ordinary,
            vec![],
            "p",
        ),
        (
            "AggregateError",
            "AggregateError.prototype",
            ObjectKind::Error(ErrorKind::AggregateError),
            vec![iterable.clone(), message.clone()],
            "pmi",
        ),
        (
            "Error",
            "Error.prototype",
            ObjectKind::Error(ErrorKind::Error),
            vec![message.clone()],
            "pm",
        ),
        (
            "EvalError",
            "EvalError.prototype",
            ObjectKind::Error(ErrorKind::EvalError),
            vec![message.clone()],
            "pm",
        ),
        (
            "RangeError",
            "RangeError.prototype",
            ObjectKind::Error(ErrorKind::RangeError),
            vec![message.clone()],
            "pm",
        ),
        (
            "ReferenceError",
            "ReferenceError.prototype",
            ObjectKind::Error(ErrorKind::ReferenceError),
            vec![message.clone()],
            "pm",
        ),
        (
            "SyntaxError",
            "SyntaxError.prototype",
            ObjectKind::Error(ErrorKind::SyntaxError),
            vec![message.clone()],
            "pm",
        ),
        (
            "TypeError",
            "TypeError.prototype",
            ObjectKind::Error(ErrorKind::TypeError),
            vec![message.clone()],
            "pm",
        ),
        (
            "URIError",
            "URIError.prototype",
            ObjectKind::Error(ErrorKind::URIError),
            vec![message.clone()],
            "pm",
        ),
    ] {
        let callee = if name == "Compartment" {
            compartment.clone()
        } else {
            vm.realm_intrinsic(name)
        };
        assert!(vm.is_constructor(&callee).unwrap(), "{name}");
        vm.heap
            .set_property(global, &key_units("trace"), &Value::from(""))
            .unwrap();
        let result = vm
            .construct_with_new_target(&callee, &target, &args)
            .unwrap();
        assert_ne!(result, input, "{name}");
        assert_eq!(
            vm.binding_prototype(&result).unwrap(),
            vm.realm_intrinsic(fallback),
            "{name}"
        );
        let Value::Object(id) = result else {
            panic!("{name}: {result:?}")
        };
        assert_eq!(vm.heap.kind(id).unwrap(), kind, "{name}");
        assert_eq!(
            vm.heap.get_property(global, &key_units("trace")).unwrap(),
            Value::from(trace),
            "{name}"
        );
    }

    for name in [
        "Symbol",
        "TypedArray",
        "InertFunction",
        "InertAsyncFunction",
        "InertGeneratorFunction",
    ] {
        let callee = vm.realm_intrinsic(name);
        assert!(vm.is_constructor(&callee).unwrap(), "{name}");
        vm.heap
            .set_property(global, &key_units("trace"), &Value::from(""))
            .unwrap();
        assert!(
            matches!(
                vm.construct_with_new_target(&callee, &target, &[]),
                Err(Stop::Abrupt(GuestError::TypeError))
            ),
            "{name}"
        );
        assert_eq!(
            vm.heap.get_property(global, &key_units("trace")).unwrap(),
            Value::from(""),
            "{name}"
        );
    }

    vm.heap
        .set_property(global, &key_units("selected"), &prototype)
        .unwrap();
    let alias = Value::Native(Native::Intrinsic(
        pigiron_intrinsic_manifest::v2::intrinsic("Map").unwrap(),
    ));
    let map = vm
        .construct_with_new_target(&alias, &target, &[iterable])
        .unwrap();
    assert_eq!(vm.binding_prototype(&map).unwrap(), prototype);
    let Value::Object(id) = map else {
        panic!("expected Map")
    };
    assert_eq!(
        vm.heap.map_get(id, &Value::Number(3.0)).unwrap(),
        Value::Number(4.0)
    );
    assert_eq!(
        vm.heap.get_property(global, &key_units("trace")).unwrap(),
        Value::from("psia")
    );
    vm.heap
        .set_property(global, &key_units("trace"), &Value::from(""))
        .unwrap();
    let failing = vm
        .get_property(&Value::Object(global), &key_units("failingIterable"))
        .unwrap();
    let map = vm.realm_intrinsic("Map");
    assert!(matches!(
        vm.construct_with_new_target(&map, &target, &[failing]),
        Err(Stop::Abrupt(GuestError::TypeError))
    ));
    assert_eq!(
        vm.heap.get_property(global, &key_units("trace")).unwrap(),
        Value::from("psinc")
    );

    for (name, argument, error, trace) in [
        ("Array", Value::Number(-1.0), GuestError::RangeError, "p"),
        (
            "ArrayBuffer",
            Value::Number(-1.0),
            GuestError::RangeError,
            "",
        ),
        (
            "Uint8Array",
            Value::Number(-1.0),
            GuestError::RangeError,
            "",
        ),
        ("Promise", Value::Null, GuestError::TypeError, ""),
        ("Compartment", Value::Null, GuestError::TypeError, "p"),
    ] {
        let callee = if name == "Compartment" {
            compartment.clone()
        } else {
            vm.realm_intrinsic(name)
        };
        vm.heap
            .set_property(global, &key_units("trace"), &Value::from(""))
            .unwrap();
        assert!(matches!(
            vm.construct_with_new_target(&callee, &target, &[argument]),
            Err(Stop::Abrupt(found)) if found == error
        ));
        assert_eq!(
            vm.heap.get_property(global, &key_units("trace")).unwrap(),
            Value::from(trace),
            "{name}"
        );
    }

    let [compartment_prototype, bag] = ["compartmentProto", "bag"].map(|name| {
        vm.get_property(&Value::Object(global), &key_units(name))
            .unwrap()
    });
    vm.heap
        .set_property(global, &key_units("selected"), &compartment_prototype)
        .unwrap();
    let child = vm
        .construct_with_new_target(&compartment, &target, &[bag])
        .unwrap();
    assert_eq!(vm.binding_prototype(&child).unwrap(), compartment_prototype);
    let isolated_global = vm.get_property(&child, &key_units("globalThis")).unwrap();
    assert_eq!(
        vm.get_property(&isolated_global, &key_units("sample"))
            .unwrap(),
        Value::Number(41.0)
    );
    assert_eq!(
        vm.get_property(&Value::Object(global), &key_units("sample"))
            .unwrap(),
        Value::Undefined
    );
    let ordinary = vm.construct(&compartment, &[]).unwrap();
    assert_eq!(
        vm.binding_prototype(&ordinary).unwrap(),
        vm.realm_intrinsic("Compartment.prototype")
    );

    let promise_constructor = vm.realm_intrinsic("Promise");
    let promise = vm
        .construct_with_new_target(&promise_constructor, &target, &[executor])
        .unwrap();
    assert_eq!(
        vm.binding_prototype(&promise).unwrap(),
        compartment_prototype
    );
    let resolver = vm
        .get_property(&Value::Object(global), &key_units("resolve"))
        .unwrap();
    vm.call(&Value::Undefined, &resolver, &[Value::Number(7.0)])
        .unwrap();
    let Value::Object(promise_id) = promise else {
        panic!("expected a Promise")
    };

    let backing_constructor = vm.realm_intrinsic("ArrayBuffer");
    let view_constructor = vm.realm_intrinsic("Uint8Array");
    let buffer = vm
        .construct(&backing_constructor, &[Value::Number(4.0)])
        .unwrap();
    let view = vm
        .construct_with_new_target(
            &view_constructor,
            &target,
            &[buffer.clone(), Value::Number(1.0), Value::Number(2.0)],
        )
        .unwrap();
    let Value::Object(view_id) = view else {
        panic!("expected a view")
    };
    let info = vm.heap.uint8_view(view_id).unwrap();
    assert_eq!(buffer, Value::Object(info.buffer));
    assert_eq!((info.offset, info.length), (1, 2));
    assert_eq!(vm.binding_prototype(&view).unwrap(), compartment_prototype);

    let [iterated, throwing, array_like] = ["iterated", "throwing", "arrayLike"].map(|name| {
        vm.get_property(&Value::Object(global), &key_units(name))
            .unwrap()
    });
    let trace_key = key_units("trace");
    vm.heap
        .set_property(global, &trace_key, &Value::from(""))
        .unwrap();
    vm.fuel = fuel(BUDGET);
    let initialized = vm
        .construct_with_new_target(&view_constructor, &target, std::slice::from_ref(&iterated))
        .unwrap();
    let iterable_cost = vm.fuel.consumed;
    let Value::Object(initialized_id) = initialized else {
        panic!("expected Uint8Array from iterable");
    };
    assert_eq!(vm.heap.uint8_bytes(initialized_id).unwrap(), [9, 9]);
    assert_eq!(
        vm.heap.get_property(global, &trace_key).unwrap(),
        Value::from("picnnnvv")
    );
    assert_eq!(
        vm.binding_prototype(&initialized).unwrap(),
        compartment_prototype
    );

    vm.heap
        .set_property(global, &trace_key, &Value::from(""))
        .unwrap();
    assert!(matches!(
        vm.construct_with_new_target(&view_constructor, &target, &[throwing]),
        Err(Stop::Throw(Value::Number(73.0)))
    ));
    assert_eq!(
        vm.heap.get_property(global, &trace_key).unwrap(),
        Value::from("pt")
    );

    vm.heap
        .set_property(global, &trace_key, &Value::from(""))
        .unwrap();
    let array_like_view = vm
        .construct_with_new_target(&view_constructor, &target, &[array_like])
        .unwrap();
    let Value::Object(array_like_id) = array_like_view else {
        panic!("expected Uint8Array from array-like");
    };
    assert_eq!(vm.heap.uint8_bytes(array_like_id).unwrap(), [3, 0]);
    assert_eq!(
        vm.heap.get_property(global, &trace_key).unwrap(),
        Value::from("pax")
    );

    vm.heap
        .set_property(global, &trace_key, &Value::from(""))
        .unwrap();
    let direct = vm
        .construct(&view_constructor, std::slice::from_ref(&iterated))
        .unwrap();
    let Value::Object(direct_id) = direct else {
        panic!("expected direct Uint8Array")
    };
    assert_eq!(vm.heap.uint8_bytes(direct_id).unwrap(), [99]);
    assert_eq!(
        vm.heap.get_property(global, &trace_key).unwrap(),
        Value::from("")
    );

    let object = vm.realm_intrinsic("Object");
    vm.fuel = fuel(BUDGET);
    let exact = vm.construct_with_new_target(&object, &target, &[]).unwrap();
    let exact_cost = vm.fuel.consumed;
    assert_eq!(vm.binding_prototype(&exact).unwrap(), compartment_prototype);
    vm.heap
        .set_property(global, &trace_key, &Value::from(""))
        .unwrap();
    vm.fuel = fuel(exact_cost);
    assert!(vm.construct_with_new_target(&object, &target, &[]).is_ok());
    assert_eq!(vm.fuel.consumed, exact_cost);

    vm.heap
        .set_property(global, &trace_key, &Value::from(""))
        .unwrap();
    vm.heap.group().finish_delivery().unwrap();
    vm.heap.group().begin_delivery().unwrap();
    let trace_before = vm.heap.get_property(global, &trace_key).unwrap();
    vm.fuel = fuel(exact_cost - 1);
    assert!(matches!(
        vm.construct_with_new_target(&object, &target, &[]),
        Err(Stop::Fuel)
    ));
    vm.heap.group().discard_delivery().unwrap();
    assert_eq!(
        vm.heap.get_property(global, &trace_key).unwrap(),
        trace_before
    );

    vm.heap.group().begin_delivery().unwrap();
    vm.fuel = fuel(iterable_cost - 1);
    assert!(matches!(
        vm.construct_with_new_target(&view_constructor, &target, std::slice::from_ref(&iterated)),
        Err(Stop::Fuel)
    ));
    vm.heap.group().discard_delivery().unwrap();
    assert_eq!(
        vm.heap.get_property(global, &trace_key).unwrap(),
        trace_before
    );
    vm.heap.group().begin_delivery().unwrap();
    vm.fuel = fuel(iterable_cost);
    assert!(vm
        .construct_with_new_target(&view_constructor, &target, &[iterated])
        .is_ok());
    assert_eq!(vm.fuel.consumed, iterable_cost);
    vm.heap.group().finish_delivery().unwrap();

    let format_version = group.checkpoint_format().to_owned();
    let publication = group.commit(
        NextHead {
            revision: "native-constructors".into(),
            format_version,
            consumer: vec![],
        },
        &[],
    );
    assert!(
        matches!(publication, Publication::Committed(_)),
        "{publication:?}"
    );
    let mut reopened = store.begin(Some("native-constructors")).unwrap();
    let mut heap = Heap::new(&mut reopened);
    assert_eq!(heap.uint8_bytes(initialized_id).unwrap(), [9, 9]);
    assert_eq!(heap.uint8_bytes(array_like_id).unwrap(), [3, 0]);
    assert_eq!(heap.uint8_bytes(direct_id).unwrap(), [99]);
    let info_after_reopen = heap.uint8_view(view_id).unwrap();
    assert_eq!(info, info_after_reopen);
    assert_eq!(
        heap.prototype_override(view_id).unwrap(),
        Some(compartment_prototype)
    );
    assert_eq!(
        heap.compartment_receiver(match child {
            Value::Object(id) => id,
            _ => panic!("expected a child Compartment"),
        })
        .unwrap()
        .unwrap()
        .global,
        match isolated_global {
            Value::Object(id) => id,
            _ => panic!("expected child global"),
        }
    );
    assert_eq!(heap.kind(promise_id).unwrap(), ObjectKind::Promise);
    let PromiseState::Settled(Completion::Fulfill(value)) = heap
        .promise_state(PromiseId(u64::from_be_bytes(promise_id.to_bytes())))
        .unwrap()
    else {
        panic!("expected a fulfilled Promise after reopen");
    };
    assert_eq!(heap.promise_value(value).unwrap(), Value::Number(7.0));
}

#[test]
fn manifest_v15_constructor_inventory() {
    use pigiron_intrinsic_manifest_v15::{object, objects, Dispatch};

    let constructor_names = |dispatch| {
        objects()
            .iter()
            .copied()
            .filter(|id| object(*id).construct == dispatch)
            .map(|id| id.name())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        constructor_names(Dispatch::Native),
        [
            "AggregateError",
            "Array",
            "ArrayBuffer",
            "Boolean",
            "Error",
            "EvalError",
            "Iterator",
            "Map",
            "Number",
            "Object",
            "Promise",
            "RangeError",
            "ReferenceError",
            "Set",
            "String",
            "SyntaxError",
            "TypeError",
            "URIError",
            "Uint8Array",
        ]
    );
    assert_eq!(
        constructor_names(Dispatch::ThrowTypeError),
        [
            "InertAsyncFunction",
            "InertFunction",
            "InertGeneratorFunction",
            "Symbol",
            "TypedArray",
        ]
    );
}

#[test]
fn distinct_native_constructors_memory() {
    qualification(&MemoryStore::new());
}

#[cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]
#[test]
fn distinct_native_constructors_sqlite() {
    struct Fixture(std::path::PathBuf);
    impl Drop for Fixture {
        fn drop(&mut self) {
            std::fs::remove_dir_all(&self.0).unwrap();
        }
    }
    let path = std::env::temp_dir().join(format!(
        "pigiron-native-constructors-{}",
        std::process::id()
    ));
    std::fs::create_dir(&path).unwrap();
    let fixture = Fixture(path);
    qualification(&crate::sqlite::SqliteStore::open(fixture.0.join("fixture.sqlite")).unwrap());
}
