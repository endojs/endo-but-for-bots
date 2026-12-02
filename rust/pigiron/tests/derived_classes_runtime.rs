//! Native runtime control cases for public derived construction.

#![cfg(feature = "conformance-cli")]

use pigiron::{
    heap::Value,
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    store::{MemoryStore, Store},
    vm::{create_derived_classes_compartment, evaluate, DeliveryProgress, Evaluation},
};

const BUDGET: u64 = 1_000_000;

fn run(source: &str) {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_derived_classes_compartment(&mut group, 1, &[]).unwrap();
    let profile = ScriptProfile::DerivedClasses;
    let artifact = compile_artifact_for_profile(source, profile)
        .unwrap_or_else(|error| panic!("{error:?}: {source}"));
    install_for_profile(&mut group, 1, &artifact, profile).unwrap();
    let (progress, result) = evaluate(&mut group, 1, source, BUDGET).unwrap();
    assert!(
        matches!(progress, DeliveryProgress::Quiescent { .. }),
        "{progress:?}"
    );
    assert!(
        matches!(result, Some(Evaluation::Completed(Value::Bool(true)))),
        "{result:?}: {source}"
    );
}

#[test]
fn heritage_precedes_keys_and_uses_its_named_scope() {
    run("let log = '';
        let escaped;
        function Base(v) { this.v = v; }
        const Bound = Base.bind(null, 3);
        Object.defineProperty(Bound, 'prototype', {
            get() { log += 'p'; return Base.prototype; }
        });
        try {
            class Inner extends (escaped = () => Inner, Inner) {
                [(log += 'bad')]() {}
            }
        } catch (e) { if (e instanceof ReferenceError) log += 'r'; }
        try { escaped(); } catch (e) { if (e instanceof ReferenceError) log += 't'; }
        const C = class extends (log += 'h', Bound) {
            [(log += 'k', 'method')]() { return this.v; }
        };
        const x = new C;
        let failures = 0;
        try { class Bad extends (() => {}) { [(log += 'bad')]() {} } }
        catch (e) { if (e instanceof TypeError) failures++; }
        try { class Missing extends Base.bind(null) {} }
        catch (e) { if (e instanceof TypeError) failures++; }
        log === 'rthpk' && failures === 2 && x.method() === 3
            && Object.getPrototypeOf(C) === Bound
            && Object.getPrototypeOf(C.prototype) === Base.prototype;");
}

#[test]
fn default_forwards_actuals_and_reads_live_constructor_parent() {
    run(
        "class Base { constructor(...values) { this.result = values.join(','); } }
        class Other { constructor(a, b) { this.result = b - a; } }
        class D extends Base {}
        const first = new D(1, 2, 3);
        Object.setPrototypeOf(D, Other);
        const second = new D(2, 7);
        class WithoutParent extends null {}
        let rejected = false;
        try { new WithoutParent; } catch (e) { rejected = e instanceof TypeError; }
        Object.setPrototypeOf(WithoutParent, Other);
        const third = new WithoutParent(2, 9);
        first.result === '1,2,3' && second.result === 5 && third.result === 7
            && D.length === 0 && rejected && second instanceof D && !(second instanceof Other)
            && Object.getPrototypeOf(WithoutParent.prototype) === null;",
    );
}

#[test]
fn snapshot_and_duplicate_bind_preserve_argument_and_parent_effects() {
    run("let log = '';
        class First { constructor(x) { log += 'f'; this.x = x; } }
        class Second {
            constructor(x) { log += 's'; if (x === 9) throw 9; this.x = x; }
        }
        class D extends First {
            constructor() {
                const a = super((Object.setPrototypeOf(D, Second), log += 'a', 7));
                try { super(...[8]); }
                catch (e) { if (e instanceof ReferenceError) log += 'd'; }
                try { super(9); }
                catch (e) { if (e === 9) log += 'e'; }
                this.same = this === a;
            }
        }
        const a = new D;
        log === 'afsdse' && a.same && a.x === 7;");
}

#[test]
fn arrows_share_live_binding_and_keep_it_after_a_replacement() {
    run("let get;
        let bind;
        let next;
        class Base { constructor(value) { this.value = value; this.target = new.target; } }
        class D extends Base {
            constructor(make = () => () => this) {
                get = make();
                bind = () => super(4);
                next = () => new.target;
                return { replacement: true };
            }
        }
        const a = new D;
        const savedGet = get, savedBind = bind;
        const b = new D;
        let failures = 0;
        try { savedGet(); } catch (e) { if (e instanceof ReferenceError) failures++; }
        const x = savedBind();
        try { get(); } catch (e) { if (e instanceof ReferenceError) failures++; }
        const y = bind();
        try { savedBind(); } catch (e) { if (e instanceof ReferenceError) failures++; }
        a.replacement && b.replacement && x !== y
            && savedGet() === x && get() === y && failures === 3 && next() === D
            && x.value === 4 && y.target === D;");
}

#[test]
fn receiver_tdz_precedes_super_key_and_finally_selects_return() {
    run("let calls = 0;
        function key() { calls++; return 'value'; }
        function Base() {}
        Base.prototype.value = 3;
        class D extends Base {
            constructor() {
                try { super[key()]; }
                catch (e) { if (!(e instanceof ReferenceError)) throw e; }
                try { return 4; }
                finally {
                    super();
                    super[key()] += 2;
                    return this;
                }
            }
        }
        class Replacement extends null { constructor() { return {result: 8}; } }
        class Missing extends null { constructor() { return undefined; } }
        class Primitive extends null { constructor() { return null; } }
        let failures = 0;
        try { new Missing; } catch (e) { if (e instanceof ReferenceError) failures++; }
        try { new Primitive; } catch (e) { if (e instanceof TypeError) failures++; }
        const x = new D;
        x.value === 5 && calls === 1 && failures === 2 && new Replacement().result === 8;");
}

#[test]
fn reentrant_super_in_arguments_initializes_the_outer_binding_first() {
    run("let log = '';
        class Base { constructor(x) { log += x; this.x = x; } }
        class D extends Base {
            constructor() {
                const nested = () => super('i');
                try { super((nested(), 'o')); }
                catch (e) { if (e instanceof ReferenceError) log += 'r'; }
            }
        }
        const x = new D;
        x.x === 'i' && log === 'ior';");
}

#[test]
fn resumes_heritage_and_formed_keys_at_their_original_stages() {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_derived_classes_compartment(&mut group, 1, &[]).unwrap();
    let profile = ScriptProfile::DerivedClasses;
    let scripts = [
        "var resolveHeritage, resolveKey, peek, result, trace = '';
        function Base() {}
        const Bound = Base.bind(null);
        Object.defineProperty(Bound, 'prototype', {
            get() { trace += 'p'; return Base.prototype; }
        });
        const h = new Promise(resolve => { resolveHeritage = resolve; });
        const k = new Promise(resolve => { resolveKey = resolve; });
        (async () => {
            class D extends (peek = () => D, trace += 'h', await h) {
                [(trace += 'k', await k)]() { return 9; }
            }
            trace += 'z';
            result = new D;
        })();
        trace === 'h';",
        "let rejected = false;
        try { peek(); } catch (e) { rejected = e instanceof ReferenceError; }
        resolveHeritage(Bound);
        rejected && result === undefined;",
        "let stillTdz = false;
        try { peek(); } catch (e) { stillTdz = e instanceof ReferenceError; }
        resolveKey('method');
        stillTdz && trace === 'hpk' && result === undefined;",
        "trace === 'hpkz' && result.method() === 9 && result instanceof peek();",
    ];
    for source in scripts {
        let artifact = compile_artifact_for_profile(source, profile)
            .unwrap_or_else(|error| panic!("{error:?}: {source}"));
        install_for_profile(&mut group, 1, &artifact, profile).unwrap();
        let (progress, result) = evaluate(&mut group, 1, source, BUDGET).unwrap();
        assert!(
            matches!(progress, DeliveryProgress::Quiescent { .. }),
            "{progress:?}"
        );
        assert!(
            matches!(result, Some(Evaluation::Completed(Value::Bool(true)))),
            "{result:?}: {source}"
        );
    }
}

#[test]
fn resumes_super_spread_snapshot_and_protected_receiver() {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_derived_classes_compartment(&mut group, 1, &[]).unwrap();
    let profile = ScriptProfile::DerivedClasses;
    let scripts = [
        "var resolveArgs, resolveKey, result, log = '';
        function A(x) { log += 'a'; this.x = x; }
        A.prototype.y = 8;
        function B(x) { log += 'b'; this.x = x; }
        const args = new Promise(resolve => { resolveArgs = resolve; });
        const key = new Promise(resolve => { resolveKey = resolve; });
        class D extends A {
            constructor() {
                (async () => {
                    const value = super(...await args);
                    super[await key] += 2;
                    result = [value, this, new.target];
                })();
                return {};
            }
        }
        new D;
        log === '';",
        "Object.setPrototypeOf(D, B);
        resolveArgs([3]);
        log === '';",
        "resolveKey('y');
        log === 'a' && result === undefined;",
        "log === 'a' && result[0] === result[1] && result[2] === D
            && result[0].x === 3 && result[0].y === 10;",
    ];
    for source in scripts {
        let artifact = compile_artifact_for_profile(source, profile)
            .unwrap_or_else(|error| panic!("{error:?}: {source}"));
        install_for_profile(&mut group, 1, &artifact, profile).unwrap();
        let (progress, result) = evaluate(&mut group, 1, source, BUDGET).unwrap();
        assert!(
            matches!(progress, DeliveryProgress::Quiescent { .. }),
            "{progress:?}"
        );
        assert!(
            matches!(result, Some(Evaluation::Completed(Value::Bool(true)))),
            "{result:?}: {source}"
        );
    }
}

#[test]
fn exact_fuel_keeps_reentrant_effects_and_one_short_rolls_them_back() {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_derived_classes_compartment(&mut group, 1, &[]).unwrap();
    let profile = ScriptProfile::DerivedClasses;
    let setup = "var count = 0, bind, read;
        class Base { constructor() { this.count = ++count; } }
        class D extends Base {
            constructor() {
                bind = () => super();
                read = () => this;
                return {};
            }
        }
        new D;";
    let invocation = "(() => {
        new D;
        let rejected = false;
        const first = bind();
        try { bind(); } catch (e) { rejected = e instanceof ReferenceError; }
        return rejected && read() === first && first.count === count - 1;
    })();";
    let audit = "count === 4 && read().count === 3;";
    for source in [setup, invocation, audit] {
        let artifact = compile_artifact_for_profile(source, profile).unwrap();
        install_for_profile(&mut group, 1, &artifact, profile).unwrap();
    }
    evaluate(&mut group, 1, setup, BUDGET).unwrap();
    let (full, result) = evaluate(&mut group, 1, invocation, BUDGET).unwrap();
    let DeliveryProgress::Quiescent { fuel } = full else {
        panic!("{full:?}");
    };
    assert!(matches!(
        result,
        Some(Evaluation::Completed(Value::Bool(true)))
    ));
    let (short, result) = evaluate(&mut group, 1, invocation, fuel.consumed - 1).unwrap();
    assert!(matches!(short, DeliveryProgress::FuelExhausted { .. }));
    assert!(result.is_none());
    let (exact, result) = evaluate(&mut group, 1, invocation, fuel.consumed).unwrap();
    assert!(matches!(exact, DeliveryProgress::Quiescent { fuel } if fuel.remaining == 0));
    assert!(matches!(
        result,
        Some(Evaluation::Completed(Value::Bool(true)))
    ));
    let (_, result) = evaluate(&mut group, 1, audit, BUDGET).unwrap();
    assert!(matches!(
        result,
        Some(Evaluation::Completed(Value::Bool(true)))
    ));
}

#[test]
fn selected_derived_construction_rejects_arrow_companions() {
    use pigiron::{
        heap::{encode_value, Heap},
        store::{Change, NextHead, PointKey, Publication, Space, StoreErrorKind, StoreGroup},
    };

    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_derived_classes_compartment(&mut group, 1, &[]).unwrap();
    let profile = ScriptProfile::DerivedClasses;
    let setup = "class A extends Object { constructor() { super(); } }
        class B extends Object {}
        [A, B];";
    let scripts = [setup, "new A instanceof A;", "new B instanceof B;"];
    for source in scripts {
        let artifact = compile_artifact_for_profile(source, profile).unwrap();
        install_for_profile(&mut group, 1, &artifact, profile).unwrap();
    }
    let (_, Some(Evaluation::Completed(Value::Object(classes)))) =
        evaluate(&mut group, 1, setup, BUDGET).unwrap()
    else {
        panic!("missing class fixture");
    };
    let constructors = [0, 1].map(|index| {
        let Value::Object(constructor) = Heap::new(&mut group)
            .get_property(
                classes,
                &index.to_string().encode_utf16().collect::<Vec<_>>(),
            )
            .unwrap()
        else {
            panic!("missing constructor fixture");
        };
        constructor
    });
    assert!(matches!(
        group.commit(
            NextHead {
                revision: "classes-ready".into(),
                format_version: "34".into(),
                consumer: vec![],
            },
            &[]
        ),
        Publication::Committed(_)
    ));
    for (constructor, source) in constructors.into_iter().zip(scripts.iter().skip(1)) {
        let mut clean = store.begin(Some("classes-ready")).unwrap();
        assert!(matches!(
            evaluate(&mut clean, 1, source, BUDGET).unwrap().1,
            Some(Evaluation::Completed(Value::Bool(true)))
        ));
        clean.discard().unwrap();
        let constructor_value = Value::Object(constructor);
        for (prefix, bytes) in [
            (
                b"script-arrow-new-target/".as_slice(),
                encode_value(&constructor_value),
            ),
            (
                b"script-derived-arrow/".as_slice(),
                constructor.to_bytes().to_vec(),
            ),
        ] {
            let key = PointKey {
                space: Space::Execution,
                key: [prefix, &constructor.to_bytes()].concat(),
            };
            let mut corrupted = store.begin(Some("classes-ready")).unwrap();
            corrupted.stage_group(&[Change::Put(key, bytes)]).unwrap();
            assert_eq!(
                evaluate(&mut corrupted, 1, source, BUDGET)
                    .unwrap_err()
                    .kind,
                StoreErrorKind::Corrupt,
            );
            corrupted.discard().unwrap();
        }
    }
}

#[test]
fn abandoning_a_generator_heritage_preserves_only_prior_effects() {
    run("let peek, trace = '';
        function Base() {}
        function* make() {
            try {
                class Pending extends (trace += 'h', peek = () => Pending, yield 3) {
                    [(trace += 'k', 'method')]() { return 4; }
                }
                return Pending;
            } finally { trace += 'f'; }
        }
        const first = make();
        const firstPause = first.next();
        const closed = first.return(11);
        const oldPeek = peek;
        let uninitialized = false;
        try { oldPeek(); } catch (e) { uninitialized = e instanceof ReferenceError; }
        const second = make();
        const secondPause = second.next();
        const completed = second.next(Base);
        const C = completed.value;
        !firstPause.done && firstPause.value === 3 && closed.done && closed.value === 11
            && uninitialized && !secondPause.done && secondPause.value === 3
            && completed.done && C === peek() && new C().method() === 4
            && trace === 'hfhkf';");
}
