//! Native guest qualification for durable WeakMap and WeakSet.
#![forbid(unsafe_code)]
#![cfg(all(feature = "conformance-cli", not(target_arch = "wasm32")))]

use pigiron::{
    heap::Value,
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    store::{MemoryStore, Store, StoreGroup},
    vm::{create_weak_collections_compartment, evaluate, DeliveryProgress, Evaluation},
};

const PROFILE: ScriptProfile = ScriptProfile::WeakCollections67;
const BUDGET: u64 = 100_000;
const SCHEDULE: &str = "pigiron-script-work-67";

fn install(group: &mut impl StoreGroup, source: &str) {
    let artifact = compile_artifact_for_profile(source, PROFILE)
        .unwrap_or_else(|error| panic!("compile {source}: {error:?}"));
    install_for_profile(group, 1, &artifact, PROFILE).unwrap();
}

fn complete(group: &mut impl StoreGroup, source: &str, budget: u64) -> u64 {
    let (progress, result) = evaluate(group, 1, source, budget).unwrap();
    let DeliveryProgress::Quiescent { fuel } = progress else {
        panic!("{progress:?}: {result:?}\n{source}");
    };
    assert!(
        matches!(result, Some(Evaluation::Completed(Value::Bool(true)))),
        "{result:?}\n{source}"
    );
    assert_eq!(fuel.schedule, SCHEDULE);
    assert_eq!(fuel.initial, budget);
    assert_eq!(fuel.consumed + fuel.remaining, budget);
    fuel.consumed
}

fn run(source: &str) {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_weak_collections_compartment(&mut group, 1, &[]).unwrap();
    install(&mut group, source);
    complete(&mut group, source, BUDGET);
}

// check: WEAK-SURFACE-1, WEAK67-REALM-1
#[test]
fn locked_shape_and_required_new_target() {
    run(r#"
        'use strict';
        function typeError(action) {
            try { action(); } catch (error) { return error instanceof TypeError; }
            return false;
        }
        const peer = new Compartment().globalThis;
        let touches = 0;
        const poison = { get [Symbol.iterator]() { touches++; throw 'iterator'; } };
        for (const name of ['WeakMap', 'WeakSet']) {
            const C = globalThis[name];
            const p = C.prototype;
            const d = Object.getOwnPropertyDescriptor(C, 'prototype');
            const g = Object.getOwnPropertyDescriptor(globalThis, name);
            if (C !== peer[name] || C.name !== name || C.length !== 0
                || Object.getPrototypeOf(C) !== Object.getPrototypeOf(Object)
                || Object.getPrototypeOf(p) !== Object.prototype
                || !Object.isFrozen(C) || !Object.isFrozen(p)
                || d.value !== p || d.writable || d.enumerable || d.configurable
                || g.value !== C || g.writable || g.enumerable || g.configurable
                || p.constructor !== C || p[Symbol.toStringTag] !== name
                || Object.getPrototypeOf(new C(null)) !== p
                || Object.getPrototypeOf(new C(undefined)) !== p
                || !typeError(() => C(poison)) || !typeError(() => p.has({}))
                || 'size' in p || 'clear' in p || 'keys' in p || 'values' in p
                || 'entries' in p || 'forEach' in p || Symbol.iterator in p
                || Symbol.species in C || 'getOrInsert' in p || 'getOrInsertComputed' in p)
                throw name;
            const names = name === 'WeakMap' ? ['delete', 'get', 'has', 'set']
                : ['add', 'delete', 'has'];
            for (const method of names) {
                const f = p[method];
                if (f.name !== method || f.length !== (method === 'set' ? 2 : 1)
                    || !typeError(() => new f({}))) throw method;
            }
        }
        touches === 0 && !('WeakRef' in globalThis)
            && !('FinalizationRegistry' in globalThis);
    "#);
}

// check: WEAK-CONSTRUCT-1, WEAK67-FUEL-1
#[test]
fn constructors_order_entry_access_and_preserve_original_throw_on_close() {
    run(r#"
        let log = '';
        const original = {};
        const closeFailure = {};
        let instance;
        function Target() {}
        Target.prototype = {
            get set() {
                log += 'adder ';
                return function (key, value) {
                    if (key !== original || value !== 17) throw 'entry arguments';
                    instance = this;
                    log += 'call ';
                    throw original;
                };
            }
        };
        const newTarget = new Proxy(Target, {
            get(target, name) {
                if (name !== 'prototype') throw name;
                log += 'prototype ';
                return Target.prototype;
            }
        });
        const input = {
            [Symbol.iterator]() {
                log += 'iterator ';
                return {
                    next() {
                        log += 'next ';
                        return { value: {
                            get 0() { log += '0 '; return original; },
                            get 1() { log += '1 '; return 17; }
                        }};
                    },
                    get return() { log += 'return '; throw closeFailure; }
                };
            }
        };
        try { Reflect.construct(WeakMap, [input], newTarget); throw 'expected throw'; }
        catch (e) { if (e !== original) throw e; }
        if (log !== 'prototype adder iterator next 0 1 call return '
            || Object.getPrototypeOf(instance) !== Target.prototype
            || WeakMap.prototype.has.call(instance, original)) throw log;

        const stop = { [Symbol.iterator]() { throw 'unexpected iterator'; } };
        function BadAdder() {}
        BadAdder.prototype = { get set() { log += 'bad '; return 5; } };
        try { Reflect.construct(WeakMap, [stop], BadAdder); throw 'expected TypeError'; }
        catch (e) { if (!(e instanceof TypeError)) throw e; }
        Reflect.construct(WeakMap, [null], BadAdder);
        if (log !== 'prototype adder iterator next 0 1 call return bad ') throw log;

        let closes = 0;
        function iterable(next) {
            return { [Symbol.iterator]() {
                return { next, return() { closes++; return {}; } };
            }};
        }
        for (const next of [
            () => { throw original; },
            () => ({ get done() { throw original; } }),
            () => ({ get value() { throw original; } })
        ]) {
            try { new WeakMap(iterable(next)); throw 'expected step throw'; }
            catch (e) { if (e !== original || closes !== 0) throw e; }
        }
        try { new WeakMap(iterable(() => ({value: 1}))); throw 'expected entry TypeError'; }
        catch (e) { if (!(e instanceof TypeError) || closes !== 1) throw e; }
        try {
            new WeakMap(iterable(() => ({value: {get 0() { throw original; }}})));
            throw 'expected entry throw';
        } catch (e) { if (e !== original || closes !== 2) throw e; }

        function SetTarget() {}
        SetTarget.prototype = { add(value) {
            if (value !== 9) throw 'unexpected value';
            throw original;
        }};
        try {
            Reflect.construct(WeakSet, [iterable(() => ({value: 9}))], SetTarget);
            throw 'expected adder throw';
        } catch (e) { if (e !== original || closes !== 3) throw e; }
        const key = {};
        let lookups = 0;
        let calls = 0;
        function Captured() {}
        Captured.prototype = {
            get set() {
                lookups++;
                return function (key, value) {
                    if (calls === 0) {
                        Object.defineProperty(this, 'set', {value: () => { throw 'second adder'; }});
                    }
                    WeakMap.prototype.set.call(this, key, value);
                    calls++;
                    return 99;
                };
            }
        };
        const built = Reflect.construct(WeakMap, [[[key, 1], [key, 2]]], Captured);
        function Fallback() {}
        Fallback.prototype = 3;
        const fallback = Reflect.construct(WeakSet, [[key, key]], Fallback);
        lookups === 1 && calls === 2 && WeakMap.prototype.get.call(built, key) === 2
            && Object.getPrototypeOf(fallback) === WeakSet.prototype && fallback.has(key);
    "#);
}

// check: WEAK-KEY-1, WEAK-POINT-1, WEAK67-KEY-1
#[test]
fn weak_keys_use_opaque_identity_and_ignore_wrapper_integrity() {
    run(r#"
        const m = new WeakMap();
        const s = new WeakSet();
        const first = Symbol();
        const second = Symbol('same');
        const third = Symbol('same');
        const registered = Symbol.for('same');
        const key = {};
        const boxed = Object(registered);
        function callable() {}
        let traps = 0;
        const handler = { get() { traps++; throw 'trap'; },
            getPrototypeOf() { traps++; throw 'prototype trap'; } };
        const pair = Proxy.revocable(key, handler);
        const wrapped = pair.proxy;
        pair.revoke();
        const live = new Proxy(key, handler);
        const keys = [first, second, third, Symbol.iterator, key, wrapped, live,
            boxed, callable, callable.bind(null), Map, Object.keys,
            Uint8Array, Promise, TypeError, TypeError.prototype];
        const peer = new Compartment().globalThis;
        for (let i = 0; i < keys.length; i++) {
            if (m.set(keys[i], i) !== m || s.add(keys[i]) !== s) throw 'mutator receiver';
        }
        for (let i = 0; i < keys.length; i++) {
            if (!m.has(keys[i]) || m.get(keys[i]) !== i || !s.has(keys[i])) throw i;
        }
        if (m.get(peer.Map) !== m.get(Map) || !s.has(peer.TypeError.prototype)
            || m.get(peer.Object.keys) !== m.get(Object.keys)
            || m.get(peer.Uint8Array) !== m.get(Uint8Array)
            || m.get(peer.Promise) !== m.get(Promise)) throw 'intrinsic aliases';
        function typeError(action) {
            try { action(); } catch (e) { return e instanceof TypeError; }
            return false;
        }
        for (const bad of [registered, undefined, null, 1, 1n, true, 'same']) {
            if (m.get(bad) !== undefined || m.has(bad) || m.delete(bad)
                || s.has(bad) || s.delete(bad)
                || !typeError(() => m.set(bad, 99)) || !typeError(() => s.add(bad)))
                throw 'weak key rejection';
        }
        if (!typeError(() => WeakMap.prototype.get.call(new Proxy(m, handler), key))
            || !typeError(() => WeakSet.prototype.has.call(new Proxy(s, handler), key))
            || !typeError(() => WeakMap.prototype.has.call(s, registered))
            || !typeError(() => WeakSet.prototype.has.call(m, registered))
            || !typeError(() => WeakMap.prototype.has.call(Object.create(WeakMap.prototype), key)))
            throw 'receiver brand';
        const value = {};
        const untouched = {};
        m.set(untouched, value);
        const offPrototype = new WeakMap();
        Reflect.setPrototypeOf(offPrototype, null);
        WeakMap.prototype.set.call(offPrototype, key, 19);
        harden(m);
        harden(s);
        const another = {};
        m.set(another);
        s.add(another);
        s.add(another);
        Object.isFrozen(m) && Object.isFrozen(s) && !Object.isFrozen(value)
            && !Object.isFrozen(untouched) && m.get(untouched) === value
            && WeakMap.prototype.get.call(offPrototype, key) === 19
            && m.get(another) === undefined && m.has(another) && s.has(another)
            && m.delete(another) && !m.delete(another) && s.delete(another)
            && !s.delete(another) && traps === 0;
    "#);
}

// check: WEAK-METER-1, WEAK67-FUEL-1
#[test]
fn undefined_map_hit_pays_for_framing_and_payload() {
    const SETUP: &str = "const map = new WeakMap(); const key = {}; true;";
    const GET: &str = "map.get(key) === undefined;";
    const SET: &str = "map.set(key) === map;";
    const HAS: &str = "map.has(key); true;";
    const REGISTERED: &str = "let input = Symbol.for('ineligible'); true;";
    const OBJECT: &str = "input = key; true;";
    const HAS_INPUT: &str = "map.has(input); true;";
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_weak_collections_compartment(&mut group, 1, &[]).unwrap();
    for source in [SETUP, GET, SET, HAS, REGISTERED, OBJECT, HAS_INPUT] {
        install(&mut group, source);
    }
    complete(&mut group, SETUP, BUDGET);
    let miss = complete(&mut group, GET, BUDGET);
    let has_miss = complete(&mut group, HAS, BUDGET);
    complete(&mut group, SET, BUDGET);
    assert_eq!(complete(&mut group, HAS, BUDGET), has_miss);
    let hit = complete(&mut group, GET, BUDGET);
    assert_eq!(hit, miss + 2);
    assert_eq!(complete(&mut group, GET, hit), hit);

    complete(&mut group, REGISTERED, BUDGET);
    let registered = complete(&mut group, HAS_INPUT, BUDGET);
    complete(&mut group, OBJECT, BUDGET);
    let object = complete(&mut group, HAS_INPUT, BUDGET);
    assert_eq!(object, registered + 1);
}

#[cfg(feature = "native-sqlite")]
#[allow(dead_code)]
#[path = "support/cold.rs"]
mod cold;

#[cfg(feature = "native-sqlite")]
mod sqlite_replay {
    use super::*;
    use pigiron::{
        sqlite::SqliteStore,
        store::{NextHead, Publication},
        vm::Endowment,
    };
    use std::{path::Path, process::Command};

    const TAG: u32 = 67;
    const SAVE: &str = r#"
        const m = new WeakMap();
        const s = new WeakSet();
        const k = {};
        const fresh = Symbol('fresh');
        const get = WeakMap.prototype.get.bind(m);
        const has = WeakSet.prototype.has.bind(s);
        const set = WeakMap.prototype.set.bind(m);
        const add = WeakSet.prototype.add.bind(s);
        const del = WeakSet.prototype.delete.bind(s);
        const sentinel = {};
        const registered = Symbol.for('saved');
        let effects = 0;
        set(k, { value: 17 });
        set(fresh, registered);
        set(Map, -0);
        set(Object.keys, NaN);
        set(TypeError.prototype, '\ud800');
        set(out, 123456789123456789n);
        add(Symbol.iterator);
        harden(m);
        harden(s);
        get(k).value === 17 && has(Symbol.iterator);
    "#;
    const SEAL: &str = r#"
        set(k, {value: 31});
        add(fresh);
        out(new Uint8Array([31]));
        get(k).value === 31;
    "#;
    const ORIGINAL: &str = r#"
        get(k).value === 17 && !has(fresh) && effects === 0;
    "#;
    const SEALED: &str = r#"
        get(k).value === 31 && has(fresh) && effects === 0;
    "#;
    const ACTION: &str = r#"
        (() => {
            try {
                effects++;
                out(new Uint8Array([41]));
                const replacement = {value: 43, back: k, owner: m};
                set(k, replacement);
                if (get(k) !== replacement || !del(fresh) || has(fresh)) throw 'stage';
                let abandonedKey = {};
                set(abandonedKey, { back: abandonedKey, owner: m });
                set(sentinel, replacement);
                out(new Uint8Array([43]));
                return true;
            } catch (error) { throw error; }
        })();
    "#;
    const FINAL: &str = r#"
        (() => {
            const peer = new Compartment().globalThis;
            const value = get(k);
            return effects === 1 && value.value === 43 && value.back === k && value.owner === m
                && get(sentinel) === value && !has(fresh) && has(Symbol.iterator)
                && get(fresh) === registered
                && 1 / get(peer.Map) === -Infinity && Number.isNaN(get(peer.Object.keys))
                && get(peer.TypeError.prototype) === '\ud800'
                && get(out) === 123456789123456789n;
        })();
    "#;

    fn publish(group: impl StoreGroup, revision: &str) {
        let publication = group.commit(
            NextHead {
                revision: revision.into(),
                format_version: "67".into(),
                consumer: vec![],
            },
            &[],
        );
        assert!(matches!(publication, Publication::Committed(_)));
    }

    fn stopped(group: &mut impl StoreGroup, budget: u64) {
        match evaluate(group, 1, ACTION, budget).unwrap() {
            (DeliveryProgress::FuelExhausted { fuel }, None) => {
                assert_eq!(fuel.schedule, SCHEDULE);
                assert_eq!(fuel.initial, budget);
                assert_eq!(fuel.consumed + fuel.remaining, budget);
            }
            other => panic!("unexpected result at budget {budget}: {other:?}"),
        }
    }

    fn child(path: &Path, phase: &str, exact: u64) -> String {
        let result = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "sqlite_replay::reopen_child",
                "--ignored",
                "--nocapture",
            ])
            .env("PIGIRON_WEAK67_DB", path)
            .env("PIGIRON_WEAK67_PHASE", phase)
            .env("PIGIRON_WEAK67_EXACT", exact.to_string())
            .output()
            .unwrap();
        let stdout = String::from_utf8(result.stdout).unwrap();
        assert!(
            result.status.success() && stdout.contains("1 passed"),
            "{phase}\n{stdout}\n{}",
            String::from_utf8_lossy(&result.stderr)
        );
        stdout
    }

    // check: WEAK67-DURABLE-1, WEAK-STATE-1
    #[test]
    fn reopened_weak_values_resume_captured_async_state_with_identical_fuel() {
        const SETUP: &str = r#"
            const weak = new WeakMap();
            const promiseKey = {}, resumeKey = {}, closureKey = {};
            let seen = 0;
            (function () {
                const captured = { base: 17 };
                weak.set(closureKey, function (n) { return captured.base + n; });
                const pending = new Promise(resolve => weak.set(resumeKey, resolve));
                async function observe() {
                    const n = await pending;
                    seen = weak.get(closureKey)(n);
                    return seen;
                }
                weak.set(promiseKey, observe());
            })();
            seen === 0;
        "#;
        const RESUME: &str = r#"
            const saved = weak.get(promiseKey);
            saved.then(n => { if (n === seen) seen++; });
            weak.get(resumeKey)(24);
            saved === weak.get(promiseKey);
        "#;
        const OBSERVE: &str = "seen === 42 && weak.get(closureKey)(1) === 18;";
        compare_reopened_deliveries([SETUP, RESUME, OBSERVE]);
    }

    // check: WEAK67-DURABLE-1, WEAK-STATE-1
    #[test]
    fn reopened_weak_generator_resumes_delegation_and_finally_with_identical_fuel() {
        let setup = r#"
            const weak = new WeakMap(), key = {};
            let finalizations = 0;
            function* inner() { yield 19; return 23; }
            function* outer() {
                try { return yield* inner(); }
                finally { finalizations++; }
            }
            (() => {
                const generator = outer();
                weak.set(key, generator);
                const first = generator.next();
                return !first.done && first.value === 19 && finalizations === 0;
            })();
        "#;
        let resume = r#"
            const last = weak.get(key).next();
            last.done === true && last.value === 23 && finalizations === 1;
        "#;
        let observe = "weak.get(key).next().done === true && finalizations === 1;";
        compare_reopened_deliveries([setup, resume, observe]);
    }

    // check: WEAK67-DURABLE-1
    #[test]
    fn broken_weak_generator_frames_leave_the_prior_checkpoint_intact() {
        use pigiron::store::{Change, PointKey, Space, StoreErrorKind};

        fn exercise(store: &impl Store) {
            let source = r#"
                const key = {}, weak = new WeakMap();
                function* iter() { yield* [1, 2]; }
                (() => {
                    const value = iter();
                    weak.set(key, value);
                    value.next();
                    return value;
                })();
            "#;
            let mut setup = store.begin(None).unwrap();
            create_weak_collections_compartment(&mut setup, 1, &[]).unwrap();
            install(&mut setup, source);
            publish(setup, "base");
            for fault in [
                "missing frame",
                "wrong callee",
                "wrong code",
                "missing scope",
                "missing delegate",
            ] {
                let mut group = store.begin(Some("base")).unwrap();
                let (_, result) = evaluate(&mut group, 1, source, BUDGET).unwrap();
                let Some(Evaluation::Completed(Value::Object(generator))) = result else {
                    panic!("failed to create generator: {result:?}");
                };
                let point = |table: &[u8], slot: Option<u32>| {
                    let mut key = [b"script-generator-", table, &generator.to_bytes()].concat();
                    if let Some(slot) = slot {
                        key.extend(slot.to_be_bytes());
                    }
                    PointKey {
                        space: Space::Execution,
                        key,
                    }
                };
                let frame = point(b"frame/", None);
                let change = match fault {
                    "missing frame" => Change::Delete(frame),
                    "wrong callee" | "wrong code" => {
                        let mut record = group.read_bounded(&frame, 104).unwrap().unwrap();
                        if fault == "wrong callee" {
                            record[40..48].copy_from_slice(&generator.to_bytes());
                        } else {
                            record[..32].fill(0);
                        }
                        Change::Put(frame, record)
                    }
                    "missing scope" => Change::Delete(point(b"scope/", Some(0))),
                    "missing delegate" => Change::Delete(point(b"delegate/", None)),
                    _ => unreachable!(),
                };
                group.begin_delivery().unwrap();
                group.stage(&[change], &[]).unwrap();
                group.finish_delivery().unwrap();
                let result = group.commit(
                    NextHead {
                        revision: "bad".into(),
                        format_version: "67".into(),
                        consumer: Vec::new(),
                    },
                    &[],
                );
                assert!(
                    matches!(&result, Publication::Failed(error) if error.kind == StoreErrorKind::Corrupt),
                    "{fault}: {result:?}"
                );
                assert_eq!(store.snapshot().unwrap().unwrap().revision, "base");
            }
        }
        exercise(&MemoryStore::new());
        let fixture = cold::Fixture::new();
        exercise(&SqliteStore::open_weak_collections(fixture.path()).unwrap());
    }

    // check: WEAK67-DURABLE-1, WEAK-STATE-1
    #[test]
    fn reopened_class_retains_its_enclosing_derived_constructor_scope() {
        let setup = r#"
            const weak = new WeakMap(), key = {};
            class Base {}
            class Factory extends Base {
                constructor() {
                    super();
                    const captured = this;
                    captured.marker = 42;
                    class Nested { read() { return captured.marker; } }
                    weak.set(key, Nested);
                }
            }
            new Factory();
            new (weak.get(key))().read() === 42;
        "#;
        let resume =
            "const Nested = weak.get(key); const value = new Nested(); value.read() === 42;";
        let observe = "value instanceof weak.get(key) && value.read() === 42;";
        compare_reopened_deliveries([setup, resume, observe]);
    }

    // check: WEAK67-DURABLE-1, WEAK-STATE-1
    #[test]
    fn reopened_weak_async_generator_resumes_its_fifo_and_saved_resolver() {
        let setup = r#"
            const weak = new WeakMap(), iterKey = {}, resolveKey = {};
            let observed = '';
            const wait = new Promise(resolve => weak.set(resolveKey, resolve));
            async function* sequence() { yield await wait; return 2; }
            (() => {
                const iter = sequence();
                weak.set(iterKey, iter);
                iter.next().then(step => { observed += step.value; });
                iter.next().then(step => { if (step.done) observed += step.value; });
            })();
            observed === '';
        "#;
        let resume = "weak.get(resolveKey)(1); observed === '';";
        let observe = "observed === '12' && weak.get(iterKey) !== undefined;";
        compare_reopened_deliveries([setup, resume, observe]);
    }

    fn compare_reopened_deliveries(scripts: [&str; 3]) {
        let setup = |store: &SqliteStore| {
            let mut group = store.begin(None).unwrap();
            create_weak_collections_compartment(&mut group, 1, &[]).unwrap();
            for source in scripts {
                install(&mut group, source);
            }
            complete(&mut group, scripts[0], BUDGET);
            publish(group, "pending");
        };
        let continuous = cold::Fixture::new();
        let store = SqliteStore::open_weak_collections(continuous.path()).unwrap();
        setup(&store);
        let [resume_cost, observe_cost] = resume_suspension(&store, scripts[1], scripts[2]);

        let restarted = cold::Fixture::new();
        let path = restarted.path();
        setup(&SqliteStore::open_weak_collections(&path).unwrap());
        let result = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "sqlite_replay::resume_suspension_child",
                "--ignored",
                "--nocapture",
            ])
            .env("PIGIRON_WEAK67_DB", path)
            .env("PIGIRON_RESUME_SCRIPT", scripts[1])
            .env("PIGIRON_OBSERVE_SCRIPT", scripts[2])
            .env("PIGIRON_RESUME_COST", resume_cost.to_string())
            .env("PIGIRON_OBSERVE_COST", observe_cost.to_string())
            .output()
            .unwrap();
        assert!(
            result.status.success() && String::from_utf8_lossy(&result.stdout).contains("1 passed"),
            "{}\n{}",
            String::from_utf8_lossy(&result.stdout),
            String::from_utf8_lossy(&result.stderr)
        );
    }

    fn resume_suspension(store: &SqliteStore, resume: &str, observe: &str) -> [u64; 2] {
        let mut group = store.begin(Some("pending")).unwrap();
        let costs = [
            complete(&mut group, resume, BUDGET),
            complete(&mut group, observe, BUDGET),
        ];
        publish(group, "settled");
        costs
    }

    #[test]
    #[ignore = "fresh-process entry for persisted suspensions"]
    fn resume_suspension_child() {
        let store = SqliteStore::open(std::env::var_os("PIGIRON_WEAK67_DB").unwrap()).unwrap();
        let costs = resume_suspension(
            &store,
            &std::env::var("PIGIRON_RESUME_SCRIPT").unwrap(),
            &std::env::var("PIGIRON_OBSERVE_SCRIPT").unwrap(),
        );
        assert_eq!(
            costs,
            [
                std::env::var("PIGIRON_RESUME_COST")
                    .unwrap()
                    .parse::<u64>()
                    .unwrap(),
                std::env::var("PIGIRON_OBSERVE_COST")
                    .unwrap()
                    .parse::<u64>()
                    .unwrap(),
            ]
        );
    }

    // check: WEAK-STATE-1, WEAK67-DURABLE-1
    #[test]
    fn fresh_process_rollback_and_exact_replay_keep_value_identity_and_output_order() {
        let fixture = cold::Fixture::new();
        let path = fixture.path();
        let stdout = child(&path, "provision", 0);
        let exact = stdout
            .lines()
            .find_map(|line| line.strip_prefix("weak replay fuel: "))
            .unwrap()
            .parse()
            .unwrap();
        child(&path, "rollback", exact);
        child(&path, "replay", exact);
        child(&path, "settled", exact);
    }

    #[test]
    #[ignore = "subprocess entry for fresh_process_rollback_and_exact_replay_keep_value_identity_and_output_order"]
    fn reopen_child() {
        let path = std::env::var_os("PIGIRON_WEAK67_DB").unwrap();
        let phase = std::env::var("PIGIRON_WEAK67_PHASE").unwrap();
        let exact = std::env::var("PIGIRON_WEAK67_EXACT")
            .unwrap()
            .parse()
            .unwrap();
        if phase == "provision" {
            let store = SqliteStore::open_weak_collections(path).unwrap();
            let mut group = store.begin(None).unwrap();
            create_weak_collections_compartment(
                &mut group,
                1,
                &[Endowment {
                    name: "out".into(),
                    tag: TAG,
                }],
            )
            .unwrap();
            for source in [SAVE, SEAL, ORIGINAL, SEALED, ACTION, FINAL] {
                install(&mut group, source);
            }
            complete(&mut group, SAVE, BUDGET);
            publish(group, "initial");
            let mut warm = store.begin(Some("initial")).unwrap();
            complete(&mut warm, SEAL, BUDGET);
            let needed = complete(&mut warm, ACTION, BUDGET);
            complete(&mut warm, FINAL, BUDGET);
            warm.discard().unwrap();
            println!("weak replay fuel: {needed}");
            return;
        }

        let store = SqliteStore::open(path).unwrap();
        let head = store.snapshot().unwrap().unwrap();
        assert_eq!(head.format_version, "67");
        match phase.as_str() {
            "rollback" => {
                assert_eq!(head.revision, "initial");
                let mut group = store.begin(Some("initial")).unwrap();
                complete(&mut group, ORIGINAL, BUDGET);
                complete(&mut group, SEAL, BUDGET);
                for budget in [exact / 2, exact - 1] {
                    stopped(&mut group, budget);
                    complete(&mut group, SEALED, BUDGET);
                }
                publish(group, "sealed");
            }
            "replay" => {
                assert_eq!(head.revision, "sealed");
                let records = store.batch(&head, "sealed").unwrap().unwrap();
                assert_eq!(records.len(), 1);
                assert_eq!(records[0].revision, "sealed");
                assert_eq!(records[0].ordinal, 0);
                assert_eq!(records[0].tag, TAG);
                assert_eq!(records[0].payload, [31]);
                let mut group = store.begin(Some("sealed")).unwrap();
                complete(&mut group, SEALED, BUDGET);
                assert_eq!(complete(&mut group, ACTION, exact), exact);
                publish(group, "replayed");
            }
            "settled" => {
                assert_eq!(head.revision, "replayed");
                let records = store.batch(&head, "replayed").unwrap().unwrap();
                assert_eq!(records.len(), 2);
                for (ordinal, (record, byte)) in records.iter().zip([41, 43]).enumerate() {
                    assert_eq!(record.revision, "replayed");
                    assert_eq!(record.ordinal, ordinal as u64);
                    assert_eq!(record.tag, TAG);
                    assert_eq!(record.payload, [byte]);
                }
                complete(&mut store.begin(Some("replayed")).unwrap(), FINAL, BUDGET);
            }
            _ => panic!("unexpected phase {phase}"),
        }
    }
}
