#![cfg(feature = "conformance-cli")]

use pigiron::{
    heap::{Heap, ObjectId, Value},
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    store::{MemoryStore, PointKey, Space, Store, StoreGroup},
    vm::{
        create_native_errors_compartment, create_set_composition_compartment, evaluate,
        thrown_native_error_type, DeliveryProgress, Evaluation, GuestError,
    },
};

const PROFILE: ScriptProfile = ScriptProfile::NativeErrors;

fn run(group: &mut impl StoreGroup, profile: ScriptProfile, source: &str) -> Evaluation {
    let artifact = compile_artifact_for_profile(source, profile)
        .unwrap_or_else(|error| panic!("compile {source}: {error:?}"));
    install_for_profile(group, 1, &artifact, profile).unwrap();
    let (progress, result) = evaluate(group, 1, source, 100_000).unwrap();
    assert!(
        matches!(progress, DeliveryProgress::Quiescent { .. }),
        "{progress:?}"
    );
    result.unwrap()
}

fn test_script(source: &str) {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_native_errors_compartment(&mut group, 1, &[]).unwrap();
    assert!(matches!(
        run(&mut group, PROFILE, source),
        Evaluation::Completed(Value::Bool(true))
    ));
}

fn header(group: &mut impl StoreGroup, id: ObjectId) -> Vec<u8> {
    let key = PointKey {
        space: Space::Heap,
        key: [&[1][..], &id.to_bytes()].concat(),
    };
    group.read_bounded(&key, 25).unwrap().unwrap()
}

#[test]
fn canonical_calls_construction_brands_and_headers() {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_native_errors_compartment(&mut group, 1, &[]).unwrap();
    let source = r#"
        const kinds = [Error, EvalError, URIError, TypeError, ReferenceError, RangeError, SyntaxError];
        const tag = Object.prototype.toString;
        const made = [];
        const keys = new Map();
        for (const C of kinds) {
            const a = C(), b = new C(), Bound = C.bind({ arbitrary: true });
            Object.defineProperty(Bound, 'prototype', { value: {} });
            const c = new (Bound.bind(null))('bound');
            const d = Bound('call');
            if (a === b || a === c || c === d || a.constructor !== C || c.constructor !== C
                || d.constructor !== C || Object.getPrototypeOf(a) !== C.prototype
                || Object.getPrototypeOf(b) !== C.prototype || Object.getPrototypeOf(c) !== C.prototype
                || a.name !== C.name || a.message !== '' || c.message !== 'bound' || d.message !== 'call'
                || Object.getPrototypeOf(C.prototype) !== (C === Error ? Object.prototype : Error.prototype)
                || (C !== Error && Object.getPrototypeOf(C) !== Error)
                || tag.call(a) !== '[object Error]' || tag.call(C.prototype) !== '[object Object]'
                || tag.call(Object.create(C.prototype)) !== '[object Object]'
                || Object.getOwnPropertyNames(a).length !== 0) throw 'wrong Error';
            keys.set(a, C);
            if (keys.get(a) !== C || keys.has(b)) throw 'wrong identity';
            made.push(a);
        }
        made;
    "#;
    let Evaluation::Completed(Value::Object(array)) = run(&mut group, PROFILE, source) else {
        panic!("expected all seven Error objects");
    };
    let expected: &[&[u8]] = &[
        &[0x16],
        &[0x17],
        &[0x18],
        &[8, 1],
        &[8, 2],
        &[8, 3],
        &[8, 4],
    ];
    for (index, expected_header) in expected.iter().enumerate() {
        let key = index.to_string().encode_utf16().collect::<Vec<_>>();
        let Value::Object(id) = Heap::new(&mut group).get_property(array, &key).unwrap() else {
            panic!("missing Error at {index}");
        };
        assert_eq!(header(&mut group, id), *expected_header);
    }
}

#[test]
fn descriptors_coercion_cause_and_engine_catch() {
    test_script(
        r#"
        let trace = '';
        const options = {};
        const parent = {
            get cause() {
                if (this !== options) throw 'receiver';
                trace += 'c';
                return undefined;
            }
        };
        const abrupt = {};
        const message = { [Symbol.toPrimitive](hint) {
            trace += hint;
            Object.setPrototypeOf(options, parent);
            return '\ud800';
        } };
        const err = Error(message, options, trace += 'a');
        const md = Object.getOwnPropertyDescriptor(err, 'message');
        const cd = Object.getOwnPropertyDescriptor(err, 'cause');
        let count = 0;
        try { Error({ toString() { throw abrupt; } }, { get cause() { throw 'bad'; } }); }
        catch (caught) { if (caught === abrupt) count++; }
        try { Error(Symbol(), { get cause() { throw 'bad'; } }); }
        catch (caught) {
            if (caught instanceof TypeError && Object.getPrototypeOf(caught) === TypeError.prototype
                && Object.getOwnPropertyNames(caught).length === 0) count++;
        }
        try { Error().message = 'blocked'; } catch (caught) { if (caught instanceof TypeError) count++; }
        err.message = 'updated';
        err.cause = err;
        const written = err.message === 'updated' && err.cause === err;
        delete err.message;
        const exposed = err.message === '';
        Object.defineProperty(err, 'message', { value: 'shadow' });
        const shadowed = err.message === 'shadow';
        Object.setPrototypeOf(err, null);
        const before = Object.prototype.toString.call(err) === '[object Error]';
        err[Symbol.toStringTag] = 'other';
        const after = Object.prototype.toString.call(err) === '[object other]';
        trace === 'astringc' && count === 3 && md.value === '\ud800' && md.writable
            && !md.enumerable && md.configurable && cd.value === undefined && cd.writable
            && !cd.enumerable && cd.configurable && written && exposed && shadowed && before && after
            && Error('', {cause: null}).message === '' && Error(null).message === 'null'
            && Error(23, 'cause').message === '23' && Object.getOwnPropertyDescriptor(Error(1, 'cause'), 'cause') === undefined
            && Object.getOwnPropertyNames(Error('', {cause: null})).join(',') === 'message,cause';
    "#,
    );
}

#[test]
fn generic_error_to_string_preserves_order_and_throws() {
    test_script(
        r#"
        const show = Error.prototype.toString;
        let trace = '';
        const abrupt = {};
        const obj = {
            get name() { trace += 'n'; return { toString() { trace += 'N'; return 'x'; } }; },
            get message() { trace += 'm'; return { toString() { trace += 'M'; return 'y'; } }; }
        };
        const both = show.call(obj) === 'x: y' && trace === 'nNmM';
        let caught = 0;
        try { show.call({ name: { toString() { throw abrupt; } }, get message() { trace += '!'; } }); }
        catch (e) { if (e === abrupt) caught++; }
        try { show.call({ name: Symbol(), get message() { trace += '!'; } }); }
        catch (e) { if (e instanceof TypeError) caught++; }
        try { show.call({ message: Symbol() }); }
        catch (e) { if (e instanceof TypeError) caught++; }
        try { show.call(1); }
        catch (e) { if (e instanceof TypeError) caught++; }
        both && trace === 'nNmM' && caught === 4 && show.call({}) === 'Error'
            && show.call({name: '', message: 'y'}) === 'y'
            && show.call({name: 'x', message: ''}) === 'x'
            && show.call({name: '', message: ''}) === '';
    "#,
    );
}

#[test]
fn adapter_observes_brand_and_visible_constructor_data() {
    for (source, expected) in [
        ("throw Error();", Some("Error")),
        ("throw new EvalError();", Some("EvalError")),
        ("throw URIError();", Some("URIError")),
        ("throw Object.setPrototypeOf(TypeError(), null);", None),
        ("throw Object.setPrototypeOf(TypeError(), RangeError.prototype);", Some("RangeError")),
        ("const e = TypeError(); Object.defineProperty(e, 'constructor', {value: TypeError}); throw e;", Some("TypeError")),
        ("const e = TypeError(); Object.defineProperty(e, 'constructor', {get() { throw 'invoked'; }}); throw e;", None),
        ("throw Object.create(TypeError.prototype);", None),
        ("throw TypeError.prototype;", None),
        ("throw 0;", None),
    ] {
        let store = MemoryStore::new();
        let mut group = store.begin(None).unwrap();
        create_native_errors_compartment(&mut group, 1, &[]).unwrap();
        let Evaluation::Thrown(value) = run(&mut group, PROFILE, source) else {
            panic!("expected guest throw: {source}");
        };
        assert_eq!(thrown_native_error_type(&mut group, 1, &value).unwrap(), expected, "{source}");
    }
}

#[test]
fn set_composition_predecessor_keeps_error_behavior() {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_set_composition_compartment(&mut group, 1, &[]).unwrap();
    let old = ScriptProfile::SetComposition;
    assert!(matches!(
        run(&mut group, old, "const e = TypeError('old', {cause: 1}); Object.keys(e)[0] === 'message' && Object.getOwnPropertyDescriptor(e, 'cause') === undefined;"),
        Evaluation::Completed(Value::Bool(true))
    ));
    let source = "Error();";
    let artifact = compile_artifact_for_profile(source, old).unwrap();
    install_for_profile(&mut group, 1, &artifact, old).unwrap();
    assert!(matches!(
        evaluate(&mut group, 1, source, 100_000).unwrap().1,
        Some(Evaluation::Abrupt(GuestError::Unsupported))
    ));
}

#[cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]
#[allow(dead_code)]
#[path = "support/cold.rs"]
mod cold;

#[cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]
#[test]
fn error_graph_and_async_rejection_survive_sqlite_reopen_at_exact_fuel() {
    use pigiron::{
        sqlite::SqliteStore,
        store::{NextHead, Publication, NATIVE_ERRORS_FORMAT},
    };

    const SETUP: &str = r#"
        globalThis.child = new Compartment();
        globalThis.cause = { marker: 42 };
        globalThis.error = URIError('cold', { cause });
        cause.back = error;
        globalThis.altered = Object.setPrototypeOf(Error('\ud800', { cause }), RangeError.prototype);
        harden(error);
        globalThis.gate = new Promise((_, reject) => { globalThis.reject = reject; });
        globalThis.caught = null;
        globalThis.effects = 0;
        (async function() {
            try { await gate; }
            catch (reason) { caught = reason; effects += 1; }
        })();
        child.globalThis.Error === Error && child.globalThis.URIError.prototype === URIError.prototype;
    "#;
    const SETTLE: &str = "effects += 2; reject(error); effects += 4;";
    const UNSETTLED: &str = "effects === 0 && caught === null;";
    const VERIFY: &str = r#"
        const causeDesc = Object.getOwnPropertyDescriptor(error, 'cause');
        const errTag = Object.prototype.toString.call(error);
        const alteredTag = Object.prototype.toString.call(altered);
        const related = child.globalThis.RangeError.prototype;
        let wasTypeError = false;
        try { error.message = 'frozen'; }
        catch (ex) { wasTypeError = Object.getPrototypeOf(ex) === child.globalThis.TypeError.prototype; }
        effects === 7 && caught === error && cause.back === error && error.message === 'cold'
            && error.name === 'URIError' && Object.getPrototypeOf(error) === child.globalThis.URIError.prototype
            && error.constructor === URIError && !causeDesc.enumerable && !causeDesc.writable
            && !causeDesc.configurable && causeDesc.value === cause && Object.isFrozen(cause)
            && errTag === '[object Error]' && alteredTag === '[object Error]'
            && Object.getPrototypeOf(altered) === related && altered.message === '\ud800'
            && altered.cause === cause && wasTypeError;
    "#;

    fn install(group: &mut impl StoreGroup) {
        for source in [SETUP, SETTLE, VERIFY, UNSETTLED] {
            let artifact = compile_artifact_for_profile(source, PROFILE).unwrap();
            install_for_profile(group, 1, &artifact, PROFILE).unwrap();
        }
    }

    fn check_at(group: &mut impl StoreGroup, source: &str, budget: u64) -> (u64, Value) {
        let (progress, evaluation) = evaluate(group, 1, source, budget).unwrap();
        let DeliveryProgress::Quiescent { fuel } = progress else {
            panic!("{progress:?}");
        };
        let Some(Evaluation::Completed(value)) = evaluation else {
            panic!("{evaluation:?}");
        };
        assert_eq!(fuel.schedule, PROFILE.schedule());
        (fuel.consumed, value)
    }

    fn publish(group: impl StoreGroup, revision: &str) {
        assert!(matches!(
            group.commit(
                NextHead {
                    revision: revision.into(),
                    format_version: NATIVE_ERRORS_FORMAT.into(),
                    consumer: Vec::new(),
                },
                &[],
            ),
            Publication::Committed(_)
        ));
    }

    let memory = MemoryStore::new();
    let mut group = memory.begin(None).unwrap();
    create_native_errors_compartment(&mut group, 1, &[]).unwrap();
    install(&mut group);
    let (setup_fuel, result) = check_at(&mut group, SETUP, 100_000);
    assert_eq!(result, Value::Bool(true));
    let (settle_fuel, _) = check_at(&mut group, SETTLE, 100_000);
    let (verify_fuel, result) = check_at(&mut group, VERIFY, 100_000);
    assert_eq!(result, Value::Bool(true));

    let fixture = cold::Fixture::new();
    {
        let store = SqliteStore::open(fixture.path()).unwrap();
        let mut group = store.begin(None).unwrap();
        create_native_errors_compartment(&mut group, 1, &[]).unwrap();
        install(&mut group);
        assert_eq!(
            check_at(&mut group, SETUP, setup_fuel),
            (setup_fuel, Value::Bool(true))
        );
        publish(group, "pending");
    }
    {
        let store = SqliteStore::open(fixture.path()).unwrap();
        let pending = store.snapshot().unwrap().unwrap();
        let mut group = store.begin(Some("pending")).unwrap();
        let (outcome, completion) = evaluate(&mut group, 1, SETTLE, settle_fuel - 1).unwrap();
        assert!(
            matches!(outcome, DeliveryProgress::FuelExhausted { .. }),
            "{outcome:?}"
        );
        assert!(completion.is_none());
        assert_eq!(store.snapshot().unwrap(), Some(pending));
        assert_eq!(
            check_at(&mut group, UNSETTLED, 100_000).1,
            Value::Bool(true)
        );
        assert_eq!(check_at(&mut group, SETTLE, settle_fuel).0, settle_fuel);
        publish(group, "settled");
    }
    let store = SqliteStore::open(fixture.path()).unwrap();
    let mut group = store.begin(Some("settled")).unwrap();
    assert_eq!(
        check_at(&mut group, VERIFY, verify_fuel),
        (verify_fuel, Value::Bool(true))
    );
}
