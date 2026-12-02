#![cfg(feature = "conformance-cli")]

use pigiron::{
    heap::Value,
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    store::{MemoryStore, Store},
    vm::{
        create_aggregate_error_compartment, create_native_errors_compartment, evaluate,
        thrown_native_error_type, DeliveryProgress, Evaluation,
    },
};

fn check_guest(source: &str, profile: ScriptProfile, thrown: Option<Option<&str>>) {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    match profile {
        ScriptProfile::AggregateError => create_aggregate_error_compartment(&mut group, 1, &[]),
        ScriptProfile::NativeErrors => create_native_errors_compartment(&mut group, 1, &[]),
        _ => unreachable!(),
    }
    .unwrap();
    let artifact = compile_artifact_for_profile(source, profile).unwrap();
    install_for_profile(&mut group, 1, &artifact, profile).unwrap();
    let (state, result) = evaluate(&mut group, 1, source, 1_000_000).unwrap();
    assert!(
        matches!(state, DeliveryProgress::Quiescent { .. }),
        "{state:?}"
    );
    match (result, thrown) {
        (Some(Evaluation::Completed(Value::Bool(true))), None) => {}
        (Some(Evaluation::Thrown(reason)), Some(expected)) => assert_eq!(
            thrown_native_error_type(&mut group, 1, &reason).unwrap(),
            expected
        ),
        (actual, _) => panic!("unexpected guest completion: {actual:?}"),
    }
}

#[test]
fn ordinary_properties_and_all_admitted_iterators() {
    check_guest(
        r#"
        const key = {}, from = [, undefined, key, key];
        const parent = Object.create(Array.prototype);
        parent[0] = 17;
        Object.setPrototypeOf(from, parent);
        const error = new AggregateError(from, null, {cause: undefined});
        const a = error.errors, desc = Object.getOwnPropertyDescriptor(error, 'errors');
        const names = Object.getOwnPropertyNames(error);
        const wrapped = AggregateError.bind(null);
        const view = new Uint8Array([4, 5]);
        Object.defineProperty(view, Symbol.iterator, {value: Array.prototype.values});
        const bytes = new wrapped(view).errors;
        const map = new Map([[key, 8]]);
        const pair = AggregateError(map).errors[0];
        const seen = AggregateError(new Set([key, 3])).errors;
        const text = AggregateError('x\ud83d\udca1y').errors;
        from[2] = 14;
        const copy = AggregateError(a).errors;
        Object.defineProperty(from, Symbol.iterator, {value: function () {
            return new Set([7]).values();
        }});
        a !== from && copy !== a && Object.getPrototypeOf(a) === Array.prototype
          && names.length === 3 && names[0] === 'message' && names[1] === 'cause' && names[2] === 'errors'
          && error.message === 'null' && desc.value === a && desc.writable && !desc.enumerable && desc.configurable
          && Object.prototype.hasOwnProperty.call(error, 'cause')
          && a.length === 4 && a[0] === 17 && a[1] === undefined
          && Object.prototype.hasOwnProperty.call(a, '1') && a[2] === key && a[3] === key
          && pair[0] === key && pair[1] === 8 && seen[0] === key && seen[1] === 3
          && bytes.length === 2 && bytes[0] === 4 && bytes[1] === 5
          && text.length === 3 && text[1] === '\ud83d\udca1' && AggregateError(from).errors[0] === 7;
        "#,
        ScriptProfile::AggregateError,
        None,
    );
}

#[test]
fn thrown_iterator_values_are_preserved_and_return_is_never_read() {
    check_guest(
        r#"
        const sentinel = {};
        let mode = 0, close = 0, seen = 0;
        const iterable = {get [Symbol.iterator]() {
            if (mode === 0) throw sentinel;
            return function () {
                if (mode === 1) throw sentinel;
                return { get next() {
                    if (mode === 2) throw sentinel;
                    return function () {
                        if (mode === 3) throw sentinel;
                        return { get done() { if (mode === 4) throw sentinel; return false; },
                            get value() { throw sentinel; } };
                    };
                }, get return() { close++; throw 'unexpected close'; } };
            };
        }};
        for (mode = 0; mode < 6; mode++) {
            try { AggregateError(iterable); }
            catch (e) { if (e === sentinel) seen++; }
        }
        seen === 6 && close === 0;
        "#,
        ScriptProfile::AggregateError,
        None,
    );
}

#[test]
fn classifier_follows_visible_constructor_only_on_branded_objects() {
    for (source, expected) in [
        ("throw AggregateError([]);", Some("AggregateError")),
        ("const e = AggregateError([]); Object.defineProperty(e, 'constructor', {value: RangeError}); throw e;", Some("RangeError")),
        ("const e = TypeError(); Object.defineProperty(e, 'constructor', {value: AggregateError}); throw e;", Some("AggregateError")),
        ("throw Object.create(AggregateError.prototype);", None),
        ("const e = AggregateError([]); Object.defineProperty(e, 'constructor', {get() { throw 'unexpected'; }}); throw e;", None),
    ] {
        check_guest(source, ScriptProfile::AggregateError, Some(expected));
    }
    check_guest(
        "const e = TypeError(); Object.defineProperty(e, 'constructor', {value: AggregateError}); throw e;",
        ScriptProfile::NativeErrors, Some(None),
    );
}
