#![cfg(feature = "conformance-cli")]

use pigiron::{
    heap::Value,
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    store::{
        Change, MemoryStore, NextHead, PointKey, Publication, Space, Store, StoreErrorKind,
        StoreGroup, BINDINGS_FORMAT,
    },
    vm::{
        create_bindings_compartment, evaluate, run_delivery, DeliveryProgress, Evaluation,
        GuestError,
    },
};

const PROFILE: ScriptProfile = ScriptProfile::Bindings;
const BUDGET: u64 = 20_000;

fn provision(group: &mut impl StoreGroup, sources: &[&str]) {
    create_bindings_compartment(group, 1, &[]).unwrap();
    for source in sources {
        let artifact = compile_artifact_for_profile(source, PROFILE)
            .unwrap_or_else(|error| panic!("compile {source}: {error:?}"));
        install_for_profile(group, 1, &artifact, PROFILE).unwrap();
    }
}

fn result(group: &mut impl StoreGroup, source: &str) -> Evaluation {
    evaluate(group, 1, source, BUDGET).unwrap().1.unwrap()
}

fn check(group: &mut impl StoreGroup, source: &str, expected: Value) {
    match result(group, source) {
        Evaluation::Completed(value) => assert_eq!(value, expected, "{source}"),
        outcome => panic!("{source}: {outcome:?}"),
    }
}

fn publish(group: impl StoreGroup, revision: &str) {
    assert!(matches!(
        group.commit(
            NextHead {
                revision: revision.into(),
                format_version: BINDINGS_FORMAT.into(),
                consumer: Vec::new(),
            },
            &[],
        ),
        Publication::Committed(_)
    ));
}

#[test]
fn retained_arrows_capture_exact_this_and_share_the_enclosing_arguments_object() {
    const SETUP: &str = "
        let top = () => this;
        function make(x) {
            let saved = arguments;
            x = 9;
            return [() => this, () => () => this, () => arguments, () => saved, () => x];
        }
        let home = { make: make };
        let member = home.make(4);
        let bare = make(5);
        let primitive = make.call(-0, 6);
        let inherited = make.apply('receiver', [7]);
    ";
    const CHECK: &str = "
        let args = member[2]();
        let original = args === member[3]() && args.length === 1 && args[0] === 4
            && member[4]() === 9;
        args[0] = 8;
        original && member[2]()[0] === 8 && member[4]() === 9
            && top.call(null) === globalThis && member[0].call({}) === home
            && member[1].apply(null, []).call(1) === home
            && bare[0]() === undefined && 1 / primitive[0]() === -Infinity
            && inherited[0]() === 'receiver'
            && (() => function () { return arguments[0]; })()(11) === 11;
    ";
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    provision(&mut group, &[SETUP, CHECK]);
    check(&mut group, SETUP, Value::Undefined);
    publish(group, "created");

    let mut group = store.begin(Some("created")).unwrap();
    check(&mut group, CHECK, Value::Bool(true));
}

#[test]
fn arrow_metadata_and_constructibility_are_independent_of_guest_prototype_properties() {
    const SOURCE: &str = "
        let f = (x) => x;
        let g = async (x, y) => x;
        let named; named = (() => 1);
        let box = { method: () => 1 };
        let effects = 0;
        function effect() { return ++effects; }
        let fnProto = Object.getPrototypeOf(function () {});
        let asyncProto = Object.getPrototypeOf(async function () {});
        let metadata = Object.getOwnPropertyDescriptor(f, 'name');
        let arity = Object.getOwnPropertyDescriptor(g, 'length');
        let initial = f.name === 'f' && f.length === 1 && g.name === 'g' && g.length === 2
            && named.name === 'named' && box.method.name === 'method'
            && Object.getPrototypeOf(f) === fnProto && Object.getPrototypeOf(g) === asyncProto
            && !Object.getOwnPropertyDescriptor(f, 'prototype')
            && !Object.getOwnPropertyDescriptor(g, 'prototype')
            && !metadata.writable && !metadata.enumerable && metadata.configurable
            && !arity.writable && !arity.enumerable && arity.configurable;
        let badPrototype = false;
        try { ({} instanceof f); } catch (e) { badPrototype = e instanceof TypeError; }
        let primitive = !(1 instanceof f);
        let child = {};
        f.prototype = child;
        let reflects = Object.create(child) instanceof f;
        Object.defineProperty(f, 'prototype', { get: () => { effects += 10; } });
        Object.defineProperty(g, 'prototype', { get: () => { effects += 20; } });
        let rejected = 0;
        try { new f(effect()); } catch (e) { if (e instanceof TypeError) ++rejected; }
        try { new g(effect()); } catch (e) { if (e instanceof TypeError) ++rejected; }
        let factory = () => () => 1;
        initial && badPrototype && primitive && reflects && effects === 2 && rejected === 2
            && factory() !== factory() && factory().name === '';
    ";
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    provision(&mut group, &[SOURCE]);
    check(&mut group, SOURCE, Value::Bool(true));
}

#[test]
fn arrow_arguments_use_normal_lexical_lookup() {
    const TYPEOF: &str = "(() => typeof arguments)();";
    const LOOKUP: &str = "(() => arguments)();";
    const GLOBAL: &str = "globalThis.arguments = 7;";
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    provision(&mut group, &[TYPEOF, LOOKUP, GLOBAL]);
    check(&mut group, TYPEOF, Value::from("undefined"));
    assert!(matches!(
        result(&mut group, LOOKUP),
        Evaluation::Abrupt(GuestError::ReferenceError)
    ));
    check(&mut group, GLOBAL, Value::Number(7.0));
    check(&mut group, LOOKUP, Value::Number(7.0));
}

#[test]
fn async_arrows_restore_exact_receivers_and_outer_arguments_with_fuel_retry() {
    const SETUP: &str = "
        let resolve, reject;
        let gate = new Promise(function (ok, fail) { resolve = ok; reject = fail; });
        let found = [];
        async function make(x) {
            let saved = arguments;
            x = 9;
            let run = async (index) => {
                try { return 12; }
                finally {
                    try { await gate; }
                    finally {
                        found[index] = [() => this, () => arguments, saved, x];
                    }
                }
            };
            return run(saved[0]);
        }
        let home = { make: make };
        let string = 'abcdefghijklmnopqrstuvwxyzabcdefghijklmnopqrstuvwxyzabcdefghijklmnopqrstuvwxyz';
        let results = [home.make(0), make.call(string, 1), make.call(NaN, 2),
            make.call(-0, 3), make.call(Infinity, 4)];
        let outcomes = [];
        for (let i = 0; i < results.length; i++) {
            results[i].then(v => outcomes[i] = v, e => outcomes[i] = e);
        }
        void 0;
    ";
    const FULFILL: &str = "resolve(10);";
    const REJECT: &str = "reject(13);";
    const CHECK: &str = "
        let ok = found[0][0]() === home && found[1][0]() === string
            && found[2][0]() !== found[2][0]() && 1 / found[3][0]() === -Infinity
            && found[4][0]() === Infinity;
        for (let i = 0; i < results.length; i++) {
            let args = found[i][1]();
            ok = ok && args === found[i][2] && args[0] === i && found[i][3] === 9
                && outcomes[i] === outcomes[0];
        }
        ok ? outcomes[0] : 0;
    ";
    for (settle, expected) in [(FULFILL, 12.0), (REJECT, 13.0)] {
        let store = MemoryStore::new();
        let mut group = store.begin(None).unwrap();
        provision(&mut group, &[SETUP, settle, CHECK]);
        check(&mut group, SETUP, Value::Undefined);
        publish(group, "pending");

        let mut probe = store.begin(Some("pending")).unwrap();
        let DeliveryProgress::Quiescent { fuel } =
            run_delivery(&mut probe, 1, settle, BUDGET).unwrap()
        else {
            panic!("settlement did not quiesce");
        };
        check(&mut probe, CHECK, Value::Number(expected));
        drop(probe);

        let mut group = store.begin(Some("pending")).unwrap();
        assert!(matches!(
            run_delivery(&mut group, 1, settle, fuel.consumed - 1).unwrap(),
            DeliveryProgress::FuelExhausted { .. }
        ));
        assert!(matches!(
            run_delivery(&mut group, 1, settle, fuel.consumed).unwrap(),
            DeliveryProgress::Quiescent { fuel: retry } if retry.consumed == fuel.consumed
        ));
        check(&mut group, CHECK, Value::Number(expected));
    }
}

#[test]
fn a_call_rejects_missing_oversized_and_noncanonical_captured_receivers() {
    const SETUP: &str = "let f = function () { return () => this; }(); f;";
    const CALL: &str = "f();";
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    provision(&mut group, &[SETUP, CALL]);
    let Evaluation::Completed(Value::Object(arrow)) = result(&mut group, SETUP) else {
        panic!("expected a closure");
    };
    let key = PointKey {
        space: Space::Execution,
        key: [b"script-arrow-this/".as_slice(), &arrow.to_bytes()].concat(),
    };
    assert_eq!(group.read_bounded(&key, 1).unwrap(), Some(vec![0]));
    publish(group, "created");

    for change in [
        Change::Delete(key.clone()),
        Change::Put(key.clone(), vec![0; 131_074]),
        Change::Put(key.clone(), vec![4, 0x7f, 0xf0, 0, 0, 0, 0, 0, 1]),
        Change::Put(
            key.clone(),
            vec![6, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff],
        ),
    ] {
        let mut group = store.begin(Some("created")).unwrap();
        group.stage_group(&[change]).unwrap();
        let error = run_delivery(&mut group, 1, CALL, BUDGET).unwrap_err();
        assert_eq!(error.kind, StoreErrorKind::Corrupt);
    }
}

#[test]
fn resume_rejects_a_different_receiver_or_an_injected_arguments_binding() {
    const SETUP: &str = "
        let resume;
        let gate = new Promise(function (resolve) { resume = resolve; });
        let f = async () => { await gate; throw 99; };
        f();
    ";
    const SETTLE: &str = "resume();";
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    provision(&mut group, &[SETUP, SETTLE]);
    result(&mut group, SETUP);

    // Await is the last Promise identity allocation in this delivery.
    let frame_id = group
        .read_bounded(
            &PointKey {
                space: Space::Allocation,
                key: b"script-promise".to_vec(),
            },
            8,
        )
        .unwrap()
        .unwrap();
    let slot_key = |prefix: &[u8]| PointKey {
        space: Space::Execution,
        key: [prefix, &frame_id, &0_u32.to_be_bytes()].concat(),
    };
    let receiver = slot_key(b"script-async-value/");
    let parameters = group
        .read_bounded(&slot_key(b"script-async-scope/"), 9)
        .unwrap()
        .unwrap();
    let arguments = PointKey {
        space: Space::Execution,
        key: [b"script-scope/".as_slice(), &parameters[1..], b"arguments"].concat(),
    };
    publish(group, "pending");

    for change in [
        Change::Put(receiver, vec![0]),
        Change::Put(arguments, [&[3, 6], &parameters[1..]].concat()),
    ] {
        let mut group = store.begin(Some("pending")).unwrap();
        group.stage_group(&[change]).unwrap();
        let error = run_delivery(&mut group, 1, SETTLE, BUDGET).unwrap_err();
        assert_eq!(error.kind, StoreErrorKind::Corrupt);
    }

    let mut group = store.begin(Some("pending")).unwrap();
    check(&mut group, SETTLE, Value::Undefined);
}

#[test]
fn arrow_string_capture_and_cold_call_retry_at_the_exact_budget() {
    const PREP: &str = "
        let receiver = 'abcdefghijklmnopqrstuvwxyzabcdefghijklmnopqrstuvwxyzabcdefghijklmnopqrstuvwxyz';
        let saved;
        function factory() { return () => this; }
    ";
    const CAPTURE: &str = "saved = factory.call(receiver);";
    const CALL: &str = "saved() === receiver;";
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    provision(&mut group, &[PREP, CAPTURE, CALL]);
    result(&mut group, PREP);
    publish(group, "ready");

    for (prior, source, revision) in [("ready", CAPTURE, "captured"), ("captured", CALL, "called")]
    {
        let mut probe = store.begin(Some(prior)).unwrap();
        let DeliveryProgress::Quiescent { fuel } =
            run_delivery(&mut probe, 1, source, BUDGET).unwrap()
        else {
            panic!("delivery did not quiesce");
        };
        drop(probe);

        let mut group = store.begin(Some(prior)).unwrap();
        assert!(matches!(
            evaluate(&mut group, 1, source, fuel.consumed - 1).unwrap(),
            (DeliveryProgress::FuelExhausted { .. }, None)
        ));
        let (progress, completion) = evaluate(&mut group, 1, source, fuel.consumed).unwrap();
        assert!(matches!(
            progress,
            DeliveryProgress::Quiescent { fuel: retry } if retry.consumed == fuel.consumed
        ));
        if source == CAPTURE {
            assert!(matches!(
                completion,
                Some(Evaluation::Completed(Value::Object(_)))
            ));
        } else {
            assert!(matches!(
                completion,
                Some(Evaluation::Completed(Value::Bool(true)))
            ));
        }
        publish(group, revision);
    }
}
