//! Guest observations for the bulk Object descriptor family.
#![forbid(unsafe_code)]
#![cfg(feature = "conformance-cli")]

use pigiron::{
    heap::Value,
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    store::{MemoryStore, Store},
    vm::{create_object_descriptors_compartment, evaluate, DeliveryProgress, Evaluation},
};

const PROFILE: ScriptProfile = ScriptProfile::ObjectDescriptors60;

fn run(source: &str, fuel: u64) -> (DeliveryProgress, Option<Evaluation>) {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_object_descriptors_compartment(&mut group, 1, &[]).unwrap();
    let artifact = compile_artifact_for_profile(source, PROFILE).unwrap();
    install_for_profile(&mut group, 1, &artifact, PROFILE).unwrap();
    evaluate(&mut group, 1, source, fuel).unwrap()
}

fn succeeds(source: &str) -> u64 {
    let outcome = run(source, 4_000_000);
    match outcome {
        (DeliveryProgress::Quiescent { fuel }, Some(Evaluation::Completed(Value::Bool(true)))) => {
            fuel.consumed
        }
        other => panic!("descriptor guest failed: {other:?}"),
    }
}

#[test]
fn descriptor_clone_preserves_flags_identity_order_and_prototype() {
    let source = r#"
        let calls = 0;
        function read() { calls++; return 8; }
        const sym = Symbol('x'), other = Symbol('x');
        const data = Object.create(null);
        Object.defineProperty(data, '10', { value: 9, enumerable: true });
        Object.defineProperty(data, '__proto__', { get: read, configurable: true });
        Object.defineProperty(data, '2', { value: 7 });
        data[sym] = 3; data[other] = 4;
        const results = Object.getOwnPropertyDescriptors(data);
        const copy = Object.create(null, results);
        const names = Reflect.ownKeys(results);
        const d = Object.getOwnPropertyDescriptor(copy, '__proto__');
        const v = Object.getOwnPropertyDescriptor(copy, '10');
        names[0] === '2' && names[1] === '10' && names[2] === '__proto__' &&
        names[3] === sym && names[4] === other && names.length === 5 &&
        Reflect.ownKeys(d).join(',') === 'get,set,enumerable,configurable' &&
        Reflect.ownKeys(v).join(',') === 'value,writable,enumerable,configurable' &&
        d.get === read && d.set === undefined && !d.enumerable && d.configurable &&
        v.value === 9 && v.enumerable && !v.writable && !v.configurable &&
        Object.getPrototypeOf(results) === Object.prototype &&
        Object.getPrototypeOf(copy) === null && copy[sym] === 3 && copy[other] === 4 &&
        calls === 0;
    "#;
    let exact = succeeds(source);
    assert!(
        matches!(run(source,exact), (DeliveryProgress::Quiescent { fuel }, _) if fuel.remaining == 0)
    );
    assert!(matches!(
        run(source, exact - 1),
        (DeliveryProgress::FuelExhausted { .. }, None)
    ));
}

#[test]
fn snapshots_keys_then_captures_all_patches_before_any_definition() {
    succeeds(
        r#"
        const target = {};
        const symbol = Symbol('later');
        const map = {};
        let trace = '';
        const inherited = { get enumerable() {trace += 'e'; return 1;},
            get value() { trace += 'v'; return 18; } };
        Object.defineProperty(map, 'first', {enumerable:true, get() {
            trace += 'f'; delete map.later; delete map[symbol];
            map.later = Object.create(inherited); map[symbol] = {value: 4}; map.absent = 91;
            if (Object.prototype.hasOwnProperty.call(target,'first')) throw 1;
            return {value: 1};
        }});
        map.later = {}; map[symbol] = {};
        const done = Object.defineProperties(target,map);
        done === target && trace === 'fev' && target.later === 18 && target[symbol] === 4 &&
        !Object.prototype.hasOwnProperty.call(target,'absent') && Reflect.ownKeys(target)[0] === 'first';
    "#,
    );
}

#[test]
fn caught_conversion_and_definition_errors_have_distinct_effects() {
    succeeds(
        r#"
        let target = {}, marker = {}, failures = 0;
        const source = { first: {value:10}, get second() { target.effect = 1; throw marker; } };
        try { Object.defineProperties(target,source); } catch (e) { if(e === marker) failures++; }
        if (Object.prototype.hasOwnProperty.call(target,'first') || target.effect !== 1) throw 2;
        Object.defineProperty(target,'locked',{value: 5});
        try { Object.defineProperties(target,{first:{value:8},locked:{value:6},last:{value:2}}); }
        catch (e) { if(e instanceof TypeError) failures++; }
        failures === 2 && target.first === 8 && target.locked === 5 && !Object.prototype.hasOwnProperty.call(target,'last');
    "#,
    );
}

#[test]
fn exotic_values_and_full_view_count_fence() {
    succeeds(
        r#"
        const view = new Uint8Array([42, 255]); harden(view);
        const bytes = Object.getOwnPropertyDescriptors(view);
        const string = Object.getOwnPropertyDescriptors('\ud800x');
        const array = Object.getOwnPropertyDescriptors([, 7]);
        const args = (function(a) {return Object.getOwnPropertyDescriptors(arguments);})(41);
        bytes[0].value === 42 && bytes[1].value === 255 && bytes[0].writable &&
        bytes[0].enumerable && bytes[0].configurable && !Object.prototype.hasOwnProperty.call(bytes,'length') &&
        string[0].value === '\ud800' && string.length.value === 2 && !string[0].writable &&
        !Object.prototype.hasOwnProperty.call(array,'0') && array.length.value === 2 && array[1].value === 7 &&
        args[0].value === 41 && !args.length.enumerable;
    "#,
    );
    let result = run(
        "Object.getOwnPropertyDescriptors(new Uint8Array(104857600));",
        4_000_000,
    );
    assert!(
        matches!(
            result,
            (
                DeliveryProgress::ResourceExhausted {
                    resource: "own-key-result-count",
                    ..
                },
                None
            )
        ),
        "{result:?}"
    );
}
