//! Guest qualification of Array reduction under the exact native profile.
#![cfg(all(
    feature = "conformance-cli",
    feature = "native-sqlite",
    not(target_arch = "wasm32")
))]

use std::{env, process::Command};

use pigiron::{
    heap::Value,
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    sqlite::SqliteStore,
    store::{MemoryStore, NextHead, Publication, Store, StoreGroup},
    vm::{create_array_reduction_compartment, evaluate, DeliveryProgress, Evaluation, GuestError},
};

#[allow(dead_code)]
#[path = "support/cold.rs"]
mod cold;

const PROFILE: ScriptProfile = ScriptProfile::ArrayReduction53;
const BUDGET: u64 = 100_000;

fn prepare(group: &mut impl StoreGroup, sources: &[&str]) {
    create_array_reduction_compartment(group, 1, &[]).unwrap();
    for source in sources {
        let artifact = compile_artifact_for_profile(source, PROFILE).unwrap();
        install_for_profile(group, 1, &artifact, PROFILE).unwrap();
    }
}

fn completed(group: &mut impl StoreGroup, source: &str, budget: u64) -> (Value, u64) {
    match evaluate(group, 1, source, budget).unwrap() {
        (DeliveryProgress::Quiescent { fuel }, Some(Evaluation::Completed(value))) => {
            assert_eq!(fuel.schedule, PROFILE.schedule());
            (value, fuel.consumed)
        }
        result => panic!("{result:?}"),
    }
}

fn guest_on_both_stores(source: &str) {
    fn run(store: &impl Store, source: &str) -> u64 {
        let mut group = store.begin(None).unwrap();
        prepare(&mut group, &[source]);
        let (value, fuel) = completed(&mut group, source, BUDGET);
        assert_eq!(value, Value::Bool(true));
        fuel
    }
    let fixture = cold::Fixture::new();
    let sqlite = SqliteStore::open(fixture.path()).unwrap();
    assert_eq!(run(&MemoryStore::new(), source), run(&sqlite, source));
}

// check: ARRRED-ENTRY-1, ARRRED-ACCUMULATE-1
#[test]
fn seed_presence_call_order_and_uncoerced_results() {
    guest_on_both_stores(
        r#"
        (function () {
            function check(ok, id) { if (!ok) throw id; }
            function typeError(f) {
                try { f(); } catch (e) { return e instanceof TypeError; }
                return false;
            }
            const p = Array.prototype;
            for (const method of [p.reduce, p.reduceRight]) {
                const sentinel = {};
                let order = '';
                const cb = () => { throw 1; };
                const input = { get length() { order += 'L'; throw sentinel; } };
                let caught;
                try { method.call(input, null); } catch (e) { caught = e; }
                check(caught === sentinel && order === 'L', 2);
                check(typeError(() => method.call(null, cb)), 3);
                check(typeError(() => method.call([], null, undefined)), 4);
                check(typeError(() => method.call([], cb)), 5);
                check(typeError(() => method.call(new Array(3), cb)), 6);
                check(method.call([], cb, undefined) === undefined, 7);
                check(1 / method.call([], cb, -0) === -Infinity, 8);
                const notANumber = method.call([], cb, NaN);
                check(notANumber !== notANumber && method.call([], cb, 256n) === 256n, 9);

                const parent = Object.create(null);
                const singleton = Object.create(parent);
                singleton.length = 3;
                singleton.constructor = { get [Symbol.species]() { throw 10; } };
                Object.defineProperty(parent, '1', { get() {
                    check(this === singleton, 11);
                    order += 'G';
                    return undefined;
                } });
                check(method.call(singleton, cb) === undefined && order === 'LG', 12);
                const accumulator = { valueOf() { throw 13; } };
                const args = [function (acc, value, index, object) {
                    check(this === undefined && arguments.length === 4, 14);
                    check(acc === undefined && value === undefined && index === 1, 15);
                    check(object === singleton, 16);
                    return accumulator;
                }, undefined, sentinel];
                check(Reflect.apply(method, singleton, args) === accumulator, 17);
                check(method.bind(singleton, ...args)() === accumulator, 18);
                check(order === 'LGGG', 19);
                check(typeError(() => Reflect.construct(method, [])), 20);
                check(method.length === 1 && Object.getOwnPropertyDescriptor(method, 'prototype') === undefined, 21);
                check(method.call([1, 2], async () => 0) instanceof Promise, 22);
                class ConstructorOnly {}
                check(method.call([], ConstructorOnly, sentinel) === sentinel, 26);
                check(typeError(() => method.call([1], ConstructorOnly, sentinel)), 27);

                let boxed;
                check(method.call('\uD800A\uDC00', function (acc, value, i, obj) {
                    check(typeof obj === 'object' && obj.length === 3, 23);
                    if (boxed === undefined) boxed = obj;
                    check(boxed === obj && this === undefined, 24);
                    return acc + value;
                }, '') === (method === p.reduce ? '\uD800A\uDC00' : '\uDC00A\uD800'), 25);
            }
            return p.reduce.name === 'reduce' && p.reduceRight.name === 'reduceRight' &&
                p.reduce !== p.reduceRight;
        })();
        "#,
    );
}

// check: ARRRED-VISIT-1, ARRRED-ACCUMULATE-1
#[test]
fn both_directions_observe_live_sparse_mutation_and_reentry() {
    guest_on_both_stores(
        r#"
        (function () {
            function check(ok, id) { if (!ok) throw id; }
            const p = Array.prototype;
            const sentinel = {};
            for (const method of [p.reduce, p.reduceRight]) {
                const left = method === p.reduce;
                const key = i => left ? i : 6 - i;
                const parent = Object.create(null);
                const replacement = Object.create(null);
                const receiver = Object.create(parent);
                let order = '';
                Object.defineProperty(receiver, 'length', {
                    configurable: true,
                    get() {
                        order += 'L';
                        return { valueOf() {
                            order += 'N';
                            receiver[7] = 700;
                            return 7.9;
                        } };
                    },
                });
                Object.defineProperty(parent, key(0), { get() {
                    check(this === receiver, 1);
                    order += 'S';
                    receiver[key(1)] = 11;
                    receiver[key(2)] = 22;
                    return receiver;
                } });
                Object.defineProperty(replacement, key(3), { value: 33 });
                Object.defineProperty(replacement, key(5), { get() {
                    check(this === receiver, 2);
                    order += 'T';
                    throw sentinel;
                } });
                Object.defineProperty(replacement, key(6), { get() { throw 3; } });
                let caught;
                try {
                    method.call(receiver, function (acc, value, index, object) {
                        check(acc === receiver && object === receiver, 4);
                        if (index === key(1)) {
                            check(value === 11, 5);
                            order += 'A';
                            delete receiver[key(2)];
                            Object.setPrototypeOf(receiver, replacement);
                            Object.defineProperty(receiver, 'length', {
                                value: 0, writable: true,
                            });
                            check(method.call(receiver, () => { throw 6; }, acc) === acc, 7);
                            receiver.length = 100;
                        } else {
                            check(index === key(3) && value === 33, 8);
                            order += 'B';
                        }
                        return acc;
                    });
                } catch (e) { caught = e; }
                check(caught === sentinel && order === 'LNSABT', 9);
            }
            const typed = new Uint8Array([9]);
            Object.setPrototypeOf(typed, { get '2'() { throw 10; } });
            const wrapper = Object.create(typed);
            Object.defineProperty(wrapper, 'length', { value: 3 });
            check(p.reduceRight.call(wrapper, (a, v, i) => a + i + ':' + v, '') === '0:9', 11);
            check([1, , 2, 3].reduce((a, b) => a - b) === -4, 12);
            check([1, , 2, 3].reduceRight((a, b) => a - b) === 0, 13);
            const huge = { length: 9007199254740991, '9007199254740990': 8 };
            let caught;
            try {
                p.reduceRight.call(huge, (_, v, i) => {
                    check(v === 8 && i === 9007199254740990, 14);
                    throw sentinel;
                }, 0);
            } catch (e) { caught = e; }
            return caught === sentinel;
        })();
        "#,
    );
}

// check: ARRRED-WORK-1, ARRRED-REPLAY-1
#[test]
fn exact_probe_cost_and_late_rollback() {
    fn run(store: &impl Store) -> u64 {
        const SETUP: &str = r#"
        var method = Array.prototype.reduce;
        var input = Object.create(null);
        input.length = 0;
        var seed = 1;
        var touched = 0;
        var callback = function (a, b) { ++touched; return a + b; };
    "#;
        const REDUCE: &str = "method.call(input, callback, seed);";
        const ONE_HOLE: &str = "input.length = 1;";
        const ONE_HIT: &str = "input[0] = 2;";
        const READ_TOUCHED: &str = "touched;";
        const RESET: &str = "touched = 0;";
        const RIGHT: &str = "method = Array.prototype.reduceRight;";
        let mut group = store.begin(None).unwrap();
        prepare(
            &mut group,
            &[SETUP, REDUCE, ONE_HOLE, ONE_HIT, READ_TOUCHED, RESET, RIGHT],
        );
        let mut group = cold::Observed::new(group);
        completed(&mut group, SETUP, BUDGET);
        let (empty, empty_cost) = completed(&mut group, REDUCE, BUDGET);
        assert_eq!(empty, Value::Number(1.0));
        completed(&mut group, ONE_HOLE, BUDGET);
        let (hole, hole_cost) = completed(&mut group, REDUCE, BUDGET);
        assert_eq!(hole, empty);
        assert_eq!(hole_cost, empty_cost + 2);
        completed(&mut group, ONE_HIT, BUDGET);
        let (value, hit_cost) = completed(&mut group, REDUCE, BUDGET);
        assert_eq!(value, Value::Number(3.0));
        assert!(hit_cost > hole_cost);
        completed(&mut group, RESET, BUDGET);
        for _ in 0..2 {
            group.trace = cold::Trace::default();
            let (progress, _) = evaluate(&mut group, 1, REDUCE, hit_cost - 1).unwrap();
            assert!(matches!(progress, DeliveryProgress::FuelExhausted { .. }));
            assert!(
                !group.trace.writes.is_empty(),
                "no guest writes before the fuel stop"
            );
            let (touched, _) = completed(&mut group, READ_TOUCHED, BUDGET);
            assert_eq!(touched, Value::Number(0.0));
            assert_eq!(
                completed(&mut group, REDUCE, hit_cost),
                (value.clone(), hit_cost)
            );
            let (touched, _) = completed(&mut group, READ_TOUCHED, BUDGET);
            assert_eq!(touched, Value::Number(1.0));
            completed(&mut group, RESET, BUDGET);
            completed(&mut group, RIGHT, BUDGET);
        }
        hit_cost
    }
    let fixture = cold::Fixture::new();
    let sqlite = SqliteStore::open(fixture.path()).unwrap();
    assert_eq!(run(&MemoryStore::new()), run(&sqlite));
}

// check: ARRRED-WORK-1
#[test]
fn supplied_seed_pays_inherited_retained_width_once() {
    const SETUP: &str = r#"
        var method = Array.prototype.forEach;
        var selected = "";
        var empty = Object.create(null);
        empty.length = 0;
    "#;
    const CALL: &str = "void method.call(empty, Boolean, selected);";
    const PICK_REDUCE: &str = "method = Array.prototype.reduce;";
    const PICK_RIGHT: &str = "method = Array.prototype.reduceRight;";
    const PICK_EACH: &str = "method = Array.prototype.forEach;";
    const SEEDS: [(&str, u64); 5] = [
        (r#"selected = "";"#, 0),
        (r#"selected = "a";"#, 1),
        (
            r#"selected = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";"#,
            1,
        ),
        (
            r#"selected = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";"#,
            2,
        ),
        // Three payload bytes plus one, once for the native seed copy and once
        // for the inherited Script Call result push before void discards it.
        ("selected = 256n;", 8),
    ];

    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    let mut sources = vec![SETUP, CALL, PICK_REDUCE, PICK_RIGHT, PICK_EACH];
    sources.extend(SEEDS.iter().map(|&(source, _)| source));
    prepare(&mut group, &sources);
    completed(&mut group, SETUP, BUDGET);
    for (select_seed, width) in SEEDS {
        completed(&mut group, select_seed, BUDGET);
        let (_, inherited) = completed(&mut group, CALL, BUDGET);
        for method in [PICK_REDUCE, PICK_RIGHT] {
            completed(&mut group, method, BUDGET);
            let (_, cost) = completed(&mut group, CALL, BUDGET);
            assert_eq!(cost, inherited + width, "{select_seed}, {method}");
        }
        completed(&mut group, PICK_EACH, BUDGET);
    }
}

const COLD_SETUP: &str = r#"
    var shared = { trace: "" };
    var input = [1, , 3];
    function collect(acc, element, index, receiver) {
        if (acc !== shared || receiver !== input || this !== undefined) throw 1;
        acc.trace += index + ":" + element + ",";
        return acc;
    }
    var saved = { left: Array.prototype.reduce, right: Array.prototype.reduceRight };
    var bound = saved.right.bind(input, collect, shared);
    var closure = (function (method) {
        return () => method.call(input, collect, shared);
    })(saved.left);
"#;
const COLD_REPLAY: &str = r#"
    saved.left === Array.prototype.reduce && saved.right === Array.prototype.reduceRight &&
        bound() === shared && closure() === shared &&
        shared.trace === "2:3,0:1,0:1,2:3,";
"#;
const COLD_VERIFY: &str = r#"shared.trace === "2:3,0:1,0:1,2:3,";"#;

fn publish(group: impl StoreGroup, revision: &str) {
    assert_eq!(group.checkpoint_format(), "53");
    let result = group.commit(
        NextHead {
            revision: revision.into(),
            format_version: "53".into(),
            consumer: vec![],
        },
        &[],
    );
    assert!(matches!(result, Publication::Committed(_)), "{result:?}");
}

// check: ARRRED-REPLAY-1
#[test]
fn cold_base_checkpoint_replays_saved_bound_and_closure_callables() {
    fn seed(store: &impl Store) {
        let mut group = store.begin(None).unwrap();
        prepare(&mut group, &[COLD_SETUP, COLD_REPLAY, COLD_VERIFY]);
        completed(&mut group, COLD_SETUP, BUDGET);
        publish(group, "seed");
    }

    let memory = MemoryStore::new();
    seed(&memory);
    let mut group = memory.begin(Some("seed")).unwrap();
    let (value, exact) = completed(&mut group, COLD_REPLAY, BUDGET);
    assert_eq!(value, Value::Bool(true));

    let fixture = cold::Fixture::new();
    let path = fixture.path();
    seed(&SqliteStore::open(&path).unwrap());
    let output = Command::new(env::current_exe().unwrap())
        .args(["--exact", "array_reduction53_checkpoint_child", "--ignored"])
        .env("PIGIRON_ARRAY53_DATABASE", &path)
        .env("PIGIRON_ARRAY53_FUEL", exact.to_string())
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}
{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );

    let sqlite = SqliteStore::open(path).unwrap();
    let head = sqlite.snapshot().unwrap().unwrap();
    assert_eq!(head.format_version, "53");
    assert_eq!(head.revision, "replayed");
    let mut group = sqlite.begin(Some(&head.revision)).unwrap();
    assert_eq!(
        completed(&mut group, COLD_VERIFY, BUDGET).0,
        Value::Bool(true)
    );
}

#[test]
#[ignore = "fresh subprocess entry for Array reduction SQLite replay"]
fn array_reduction53_checkpoint_child() {
    let database = env::var_os("PIGIRON_ARRAY53_DATABASE").unwrap();
    let exact = env::var("PIGIRON_ARRAY53_FUEL").unwrap().parse().unwrap();
    let store = SqliteStore::open(database).unwrap();
    let head = store.snapshot().unwrap().unwrap();
    assert_eq!(head.format_version, "53");
    let mut group = store.begin(Some(&head.revision)).unwrap();
    let (progress, _) = evaluate(&mut group, 1, COLD_REPLAY, exact - 1).unwrap();
    assert!(matches!(progress, DeliveryProgress::FuelExhausted { .. }));
    assert_eq!(
        completed(&mut group, COLD_REPLAY, exact),
        (Value::Bool(true), exact),
    );
    publish(group, "replayed");
}

// check: ARRRED-ENTRY-1
#[test]
fn scalar_bigint_receiver_keeps_the_inherited_boxing_boundary() {
    const SOURCES: [&str; 3] = [
        "Array.prototype.forEach.call(1n, Boolean);",
        "Array.prototype.reduce.call(1n, Boolean, 0);",
        "Array.prototype.reduceRight.call(1n, Boolean, 0);",
    ];
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    prepare(&mut group, &SOURCES);
    for source in SOURCES {
        let (_, result) = evaluate(&mut group, 1, source, BUDGET).unwrap();
        assert!(matches!(
            result,
            Some(Evaluation::Abrupt(GuestError::Unsupported))
        ));
    }
}
