#![cfg(feature = "conformance-cli")]

use pigiron::{
    heap::Value,
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    store::{MemoryStore, Store},
    vm::{create_for_in_compartment, evaluate, Evaluation},
};

fn completion(source: &str) -> Value {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_for_in_compartment(&mut group, 1, &[]).unwrap();
    let profile = ScriptProfile::ForIn;
    let code = compile_artifact_for_profile(source, profile).unwrap();
    install_for_profile(&mut group, 1, &code, profile).unwrap();
    match evaluate(&mut group, 1, source, 200_000).unwrap().1 {
        Some(Evaluation::Completed(value)) => value,
        outcome => panic!("unexpected completion: {outcome:?}"),
    }
}

#[test]
fn orders_keys_at_each_level_and_observes_late_descriptor_changes_without_get() {
    let source = r#"
        let proto = Object.create(null);
        proto.d = 1;
        proto.h = 1;
        let obj = Object.create(proto);
        obj.z = 0;
        obj[10] = 0;
        obj[2] = 0;
        obj.d = 0;
        obj[Symbol.iterator] = 0;
        Object.defineProperty(obj, 'h', {value: 1, enumerable: false});
        Object.defineProperty(obj, 'g', {get: function () { throw 0; }, enumerable: true});
        let log = '';
        for (const key in obj) {
            log += key + '/';
            if (key === '2') {
                delete obj.d;
                obj.late = 0;
                proto.p = 0;
            }
        }
        log;
    "#;
    assert_eq!(completion(source), Value::from("2/10/z/g/d/p/"));
}

#[test]
fn boxes_strings_and_typed_arrays_and_skips_nullish_targets() {
    let source = r#"
        let visits = 0, trace = '';
        function target() { visits++; return {}; }
        for (target().x in null) throw 1;
        for (target().x in undefined) throw 2;
        for (var k in 'ab') trace += k;
        for (let k in new Uint8Array(3)) trace += k;
        visits === 0 && trace === '01012';
    "#;
    assert_eq!(completion(source), Value::Bool(true));
}

#[test]
fn binds_fresh_per_iteration_and_honors_outer_abrupt_completions() {
    let source = r#"
        let keys = {a: 1, b: 2}, captures = [], n = 0, log = '';
        outer: for (const key in keys) {
            captures[n++] = function () { return key; };
            for (let x of [1, 2]) {
                try { continue outer; }
                finally { log += key + x; }
            }
        }
        let checked = false, y = keys;
        try { for (let y in (y)) {} }
        catch (e) { checked = e instanceof ReferenceError; }
        checked && captures[0]() === 'a' && captures[1]() === 'b' && log === 'a1b1';
    "#;
    assert_eq!(completion(source), Value::Bool(true));
}
