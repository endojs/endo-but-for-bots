//! Native profile 32 execution of base class definitions and detached methods.

#![cfg(feature = "conformance-cli")]

use pigiron::{
    heap::Value,
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    store::{MemoryStore, Store, StoreGroup},
    vm::{create_base_classes_compartment, evaluate, DeliveryProgress, Evaluation},
};

fn evaluate_class_script(source: &str) {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_base_classes_compartment(&mut group, 1, &[]).unwrap();
    let profile = ScriptProfile::BaseClasses;
    let artifact = compile_artifact_for_profile(source, profile).unwrap();
    install_for_profile(&mut group, 1, &artifact, profile).unwrap();
    let (_, completion) = evaluate(&mut group, 1, source, 100_000).unwrap();
    match completion {
        Some(Evaluation::Completed(value)) => assert_eq!(value, Value::Bool(true)),
        other => panic!("unexpected guest result: {other:?}"),
    }
}

#[test]
fn constructor_call_rejects_before_defaults_and_construct_uses_effective_receiver() {
    evaluate_class_script(
        "
        let defaults = 0;
        class Example {
            constructor(value, extra = ++defaults) {
                this.value = value;
                this.extra = extra;
                if (value < 0) return { value: 100 };
                return 55;
            }
        }
        class Empty {}
        const Bound = Example.bind({ value: 1 }, 7);
        let rejected = 0;
        for (const fn of [Example, Empty, Bound]) {
            try { fn(); }
            catch (e) { if (e instanceof TypeError) rejected++; }
        }
        const before = defaults;
        const empty = new Empty();
        const bound = new Bound();
        const replacement = new Example(-1);
        const descriptor = Object.getOwnPropertyDescriptor(Example, 'prototype');
        const backlink = Object.getOwnPropertyDescriptor(Example.prototype, 'constructor');
        const inherited = Object.getPrototypeOf(Example) === Object.getPrototypeOf(function () {})
            && Object.getPrototypeOf(Example.prototype) === Object.prototype;
        rejected === 3 && before === 0 && defaults === 2 && bound.value === 7
            && bound.extra === 1 && replacement.value === 100
            && Object.getPrototypeOf(empty) === Empty.prototype
            && Object.getPrototypeOf(bound) === Example.prototype
            && Empty.length === 0 && Example.length === 1 && Example.name === 'Example'
            && inherited && descriptor.value === Example.prototype
            && !descriptor.writable && !descriptor.enumerable && !descriptor.configurable
            && backlink.value === Example && backlink.writable && !backlink.enumerable
            && backlink.configurable;
        ",
    );
}

#[test]
fn detached_members_use_live_exact_homes_and_named_cells() {
    evaluate_class_script(
        "
        const owner = this;
        class C {
            constructor(value = super.seed) { this.value = value; }
            get n() { return super.n + this.delta; }
            set n(value) { this.delta = value; }
            makeArrow() { return () => super.n + this.delta; }
            static method() { return super.n + this.delta; }
            static detachedArrow() { return () => super.n + this.delta; }
            static original() { return C; }
        }
        const saved = C;
        const instanceHome = saved.prototype;
        const accessor = Object.getOwnPropertyDescriptor(instanceHome, 'n');
        const receiver = { delta: 1 };
        Object.setPrototypeOf(instanceHome, { n: 20, seed: 44 });
        Object.setPrototypeOf(saved, { n: 10 });
        const detached = C.method;
        const arrow = instanceHome.makeArrow.call(receiver);
        const staticArrow = C.detachedArrow.call(receiver);
        delete saved.method;
        delete instanceHome.makeArrow;
        C = null;
        accessor.set.call(receiver, 3);
        const initial = detached.call(receiver) === 13 && accessor.get.call(receiver) === 23
            && arrow() === 23 && staticArrow() === 13 && saved.original() === saved
            && new saved().value === 44 && owner.C === undefined;
        Object.setPrototypeOf(instanceHome, { n: 70 });
        Object.setPrototypeOf(saved, { n: 90 });
        initial && arrow() === 73 && staticArrow() === 93
            && detached.call(receiver) === 93 && !accessor.enumerable && accessor.configurable;
        ",
    );
}

#[test]
fn computed_names_preserve_literal_identity_and_abrupt_builders_preserve_tdz() {
    evaluate_class_script(
        "
        const k = Symbol('key');
        const o = { [k]: class { [Symbol.iterator]() {} } };
        const protoSetter = { __proto__: class {} };
        const ownProto = { ['__proto__']: class {} };
        let assigned;
        assigned ||= (class {});
        const direct = class Explicit {};
        let escaped, trace = '', rejected = false;
        try {
            class Broken {
                [(trace += 'a')]() {}
                [((escaped = () => Broken), trace += 'b')]() {}
                static ['prototype']() {}
                [(trace += 'c')]() {}
            }
        } catch (e) { rejected = e instanceof TypeError; }
        let uninitialized = false;
        try { escaped(); }
        catch (e) { uninitialized = e instanceof ReferenceError; }
        o[k].name === '[key]' && o[k] === o[k] && typeof o[k].prototype[Symbol.iterator] === 'function'
            && Object.getPrototypeOf(protoSetter).name === ''
            && ownProto['__proto__'].name === '__proto__' && assigned.name === 'assigned'
            && direct.name === 'Explicit' && trace === 'ab' && rejected && uninitialized;
        ",
    );
}

#[test]
fn exact_fuel_reexecutes_class_evaluation_after_rollback() {
    const SOURCE: &str = "class C { constructor(n) { this.n = n; } static ['m']() { return 5; } }
         new C(C.m()).n === 5;";
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_base_classes_compartment(&mut group, 1, &[]).unwrap();
    let profile = ScriptProfile::BaseClasses;
    let artifact = compile_artifact_for_profile(SOURCE, profile).unwrap();
    install_for_profile(&mut group, 1, &artifact, profile).unwrap();
    assert!(matches!(
        group.commit(
            pigiron::store::NextHead {
                revision: "installed".into(),
                format_version: "32".into(),
                consumer: vec![],
            },
            &[],
        ),
        pigiron::store::Publication::Committed(_)
    ));
    let run = |budget| {
        let mut group = store.begin(Some("installed")).unwrap();
        evaluate(&mut group, 1, SOURCE, budget).unwrap()
    };
    let (DeliveryProgress::Quiescent { fuel }, Some(Evaluation::Completed(Value::Bool(true)))) =
        run(100_000)
    else {
        panic!("class evaluation did not complete");
    };
    assert!(matches!(
        run(fuel.consumed - 1),
        (DeliveryProgress::FuelExhausted { .. }, None)
    ));
    assert!(matches!(
        run(fuel.consumed),
        (
            DeliveryProgress::Quiescent { .. },
            Some(Evaluation::Completed(Value::Bool(true)))
        )
    ));
}

#[test]
fn selected_member_corruption_stops_call_and_retained_frames() {
    use pigiron::{
        heap::{Heap, ObjectId},
        store::{Change, NextHead, PointKey, Publication, Space, StoreErrorKind},
    };

    const SETUP: &str = "
        let release;
        let count = 0;
        const gate = new Promise(resolve => { release = resolve; });
        class Owner {
            ordinary() { return ++count; }
            async task() { await gate; return ++count; }
            *sequence() { yield 0; return ++count; }
        }
        const obj = new Owner();
        const retainedAsync = obj.task();
        const retainedGenerator = obj.sequence();
        retainedGenerator.next();
        const independent = function () { return ++count; };
        [Owner, obj.ordinary, obj.task, obj.sequence, independent];
    ";
    const CALL: &str = "obj.ordinary();";
    const RESOLVE: &str = "release();";
    const NEXT: &str = "retainedGenerator.next().value;";
    const ORDINARY: &str = "independent();";

    let store = MemoryStore::new();
    let profile = ScriptProfile::BaseClasses;
    let mut group = store.begin(None).unwrap();
    create_base_classes_compartment(&mut group, 1, &[]).unwrap();
    for source in [SETUP, CALL, RESOLVE, NEXT, ORDINARY] {
        let artifact = compile_artifact_for_profile(source, profile).unwrap();
        install_for_profile(&mut group, 1, &artifact, profile).unwrap();
    }
    let (_, Some(Evaluation::Completed(Value::Object(ids)))) =
        evaluate(&mut group, 1, SETUP, 100_000).unwrap()
    else {
        panic!("missing fixture identities");
    };
    let [constructor, ordinary, task, sequence, independent] = {
        let mut heap = Heap::new(&mut group);
        [b'0', b'1', b'2', b'3', b'4'].map(|index| {
            let Value::Object(id) = heap.get_property(ids, &[u16::from(index)]).unwrap() else {
                panic!("missing function identity");
            };
            id
        })
    };
    assert!(matches!(
        group.commit(
            NextHead {
                revision: "ready".into(),
                format_version: "32".into(),
                consumer: vec![]
            },
            &[],
        ),
        Publication::Committed(_)
    ));
    let point = |prefix: &[u8], id: ObjectId| PointKey {
        space: Space::Execution,
        key: [prefix, &id.to_bytes()].concat(),
    };
    for source in [CALL, RESOLVE, NEXT] {
        let mut group = store.begin(Some("ready")).unwrap();
        let (progress, result) = evaluate(&mut group, 1, source, 100_000).unwrap();
        assert!(matches!(progress, DeliveryProgress::Quiescent { .. }));
        if source != RESOLVE {
            assert!(matches!(
                result,
                Some(Evaluation::Completed(Value::Number(1.0)))
            ));
        }
    }
    for (member, source) in [(ordinary, CALL), (task, RESOLVE), (sequence, NEXT)] {
        let mut group = store.begin(Some("ready")).unwrap();
        group
            .stage_group(&[Change::Put(
                point(b"script-method-home/", member),
                constructor.to_bytes().to_vec(),
            )])
            .unwrap();
        assert_eq!(
            evaluate(&mut group, 1, source, 100_000).unwrap_err().kind,
            StoreErrorKind::Corrupt,
        );
        group.discard().unwrap();
    }
    let mut group = store.begin(Some("ready")).unwrap();
    group
        .stage_group(&[Change::Put(
            point(b"script-class-member/", independent),
            vec![0],
        )])
        .unwrap();
    assert!(matches!(
        evaluate(&mut group, 1, ORDINARY, 100_000).unwrap(),
        (
            DeliveryProgress::Quiescent { .. },
            Some(Evaluation::Completed(Value::Number(1.0)))
        )
    ));
}

#[test]
fn class_constructor_own_key_order_survives_static_members() {
    evaluate_class_script(
        "
        const symbol = Symbol();
        class C {
            static first() {}
            static [2]() {}
            static [symbol]() {}
            static get length() { return 10; }
            static ['name']() { return 'replaced'; }
            static [1]() {}
            static ['last']() {}
        }
        const keys = Reflect.ownKeys(C);
        keys.length === 8 && keys[0] === '1' && keys[1] === '2'
            && keys[2] === 'length' && keys[3] === 'name' && keys[4] === 'prototype'
            && keys[5] === 'first' && keys[6] === 'last' && keys[7] === symbol
            && C.length === 10 && C.name() === 'replaced';
        ",
    );
}

#[test]
fn class_assignment_names_distinguish_grouped_targets_from_grouped_values() {
    evaluate_class_script(
        "
        let a, b, c, d = true, e, f;
        (a) = class {};
        b = (class {});
        (c) ||= (class {});
        (d) &&= class {};
        (e) ??= class {};
        f ||= (class {});
        a.name === '' && b.name === 'b' && c.name === ''
            && d.name === '' && e.name === '' && f.name === 'f';
        ",
    );
}

#[test]
fn long_class_names_preserve_utf16_in_named_and_computed_formation() {
    let binding = "Example".repeat(450);
    let name = "🦉".repeat(1_050);
    let source = format!(
        "const key = '{name}';
         const explicit = class {binding} {{}};
         const inferred = {{ '{name}': class {{}} }};
         const computed = {{ [key]: class {{ static ['long']() {{}} }} }};
         const member = class {{ '{name}'() {{}} }};
         explicit.name === '{binding}' && inferred[key].name === key
             && computed[key].name === key && computed[key].long.name === 'long'
             && member.prototype[key].name === key;"
    );
    evaluate_class_script(&source);
}

#[test]
fn ordinary_callable_formation_keeps_profile_31_work() {
    use pigiron::vm::{create_uint8array_iteration_compartment, run_delivery};

    let name = "🦉".repeat(1050);
    let source = format!(
        "const key = '{name}';
         const target = {{ [key]: function () {{}}, get ['long']() {{ return () => 4; }} }};
         target[key].name === key && target.long() === 4;"
    );
    for profile in [
        ScriptProfile::Uint8ArrayIteration,
        ScriptProfile::BaseClasses,
    ] {
        let store = MemoryStore::new();
        let mut group = store.begin(None).unwrap();
        match profile {
            ScriptProfile::Uint8ArrayIteration => {
                create_uint8array_iteration_compartment(&mut group, 1, &[]).unwrap();
            }
            ScriptProfile::BaseClasses => {
                create_base_classes_compartment(&mut group, 1, &[]).unwrap();
            }
            _ => unreachable!("control profiles"),
        }
        let artifact = compile_artifact_for_profile(&source, profile).unwrap();
        install_for_profile(&mut group, 1, &artifact, profile).unwrap();
        let DeliveryProgress::Quiescent { fuel } =
            run_delivery(&mut group, 1, &source, 100_000).unwrap()
        else {
            panic!("ordinary callable control did not complete");
        };
        // The profile 31 reader before class support consumed exactly this amount.
        assert_eq!(fuel.consumed, 278, "{profile:?}");
    }
}

#[test]
fn class_begin_debits_every_utf16_name_unit() {
    use pigiron::vm::run_delivery;

    let run = |width| {
        let name = "A".repeat(width);
        let source = format!("const {name} = class {{}};");
        let store = MemoryStore::new();
        let mut group = store.begin(None).unwrap();
        create_base_classes_compartment(&mut group, 1, &[]).unwrap();
        let profile = ScriptProfile::BaseClasses;
        let artifact = compile_artifact_for_profile(&source, profile).unwrap();
        install_for_profile(&mut group, 1, &artifact, profile).unwrap();
        let DeliveryProgress::Quiescent { fuel } =
            run_delivery(&mut group, 1, &source, 100_000).unwrap()
        else {
            panic!("class name tariff control did not complete");
        };
        fuel.consumed
    };
    assert_eq!(run(3001) - run(1), 3000);
}
