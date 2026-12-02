#![cfg(feature = "conformance-cli")]

use pigiron::{
    heap::Value,
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    store::{MemoryStore, NextHead, Publication, Store, StoreGroup, DURABLE_SET_FORMAT},
    vm::{create_durable_set_compartment, evaluate, DeliveryProgress, Endowment, Evaluation},
};

const PROFILE: ScriptProfile = ScriptProfile::DurableSet;
const BUDGET: u64 = 100_000;

fn install(group: &mut impl StoreGroup, sources: &[&str]) {
    for source in sources {
        let artifact = compile_artifact_for_profile(source, PROFILE)
            .unwrap_or_else(|error| panic!("compile {source}: {error:?}"));
        install_for_profile(group, 1, &artifact, PROFILE).unwrap();
    }
}

fn run(group: &mut impl StoreGroup, source: &str) -> Value {
    completed(group, source, BUDGET).1
}

fn completed(group: &mut impl StoreGroup, source: &str, budget: u64) -> (u64, Value) {
    match evaluate(group, 1, source, budget).unwrap() {
        (DeliveryProgress::Quiescent { fuel }, Some(Evaluation::Completed(value))) => {
            (fuel.consumed, value)
        }
        result => panic!("unexpected completion: {result:?}"),
    }
}

fn check(source: &str) {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_durable_set_compartment(&mut group, 1, &[]).unwrap();
    install(&mut group, &[source]);
    assert_eq!(run(&mut group, source), Value::Bool(true));
}

#[test]
fn borrowed_methods_and_frozen_prototype_allow_live_set_data() {
    check(
        r#"
        const SetConstructor = Set;
        const Bound = SetConstructor.bind({}, [-0, NaN, NaN]);
        const set = new Bound();
        const p = SetConstructor.prototype;
        const size = Object.getOwnPropertyDescriptor(p, 'size').get;
        const species = Object.getOwnPropertyDescriptor(SetConstructor, Symbol.species).get;
        const symbol = Symbol('value');
        const member = {};
        const iterator = p.values.call(set);
        let invalid = 0;
        try { SetConstructor({ get length() { throw 'examined input'; } }); }
        catch (err) { if (err instanceof TypeError) invalid++; }
        try { p.add.call(Object.create(p), 0); }
        catch (err) { if (err instanceof TypeError) invalid++; }
        try { p.clear.call(new Map()); }
        catch (err) { if (err instanceof TypeError) invalid++; }
        try { size.call(p); }
        catch (err) { if (err instanceof TypeError) invalid++; }
        try { new Set().forEach(0); }
        catch (err) { if (err instanceof TypeError) invalid++; }
        try { set.add = () => {}; }
        catch (err) { if (err instanceof TypeError) invalid++; }

        Object.setPrototypeOf(set, null);
        Object.defineProperty(set, Symbol.toStringTag, { value: 'Custom', configurable: true });
        const tagged = Object.prototype.toString.call(set) === '[object Custom]';
        delete set[Symbol.toStringTag];
        harden(set);
        const first = iterator.next();
        const added = p.add.call(set, member) === set;
        p.add.call(set);
        p.add.call(set, symbol);
        p.add.call(set, symbol);
        p.add.call(set, -0);
        member.mutable = 1;
        const present = p.has.call(set, 0) && p.has.call(set, NaN) && p.has.call(set)
            && p.has.call(set, symbol) && p.has.call(set, member);
        p.delete.call(set, NaN)
            && !p.delete.call(set, NaN)
            && invalid === 6 && added && present && size.call(set) === 4 && member.mutable === 1
            && Object.isFrozen(set) && Object.isFrozen(p)
            && Set.name === 'Set' && Set.length === 0 && p.constructor === Set
            && Object.getOwnPropertyDescriptor(globalThis, 'Set').writable === false
            && Object.prototype.toString.call(new Set()) === '[object Set]'
            && Object.prototype.toString.call(set) === '[object Object]' && tagged
            && first.done === false && 1 / first.value === Infinity
            && p.values === p.keys && p.values === p[Symbol.iterator]
            && p.values.name === 'values' && p.entries !== p.values
            && species.call(member) === member && species.call(17) === 17
            && Set[Symbol.species] === Set;
        "#,
    );
}

#[test]
fn live_iterators_and_for_each_reselect_after_reentrant_clear() {
    check(
        r#"
        const set = new Set(['a', 'old', 'discard']);
        const entries = set.entries();
        const keys = set.keys();
        const completed = new Set().values();
        completed.next();
        const old = entries.next();
        const next = Object.getPrototypeOf(entries).next;
        let invalid = 0;
        try { next.call(new Map().values()); }
        catch (err) { if (err instanceof TypeError) invalid++; }
        try { next.call([].values()); }
        catch (err) { if (err instanceof TypeError) invalid++; }
        try { next.call(''[Symbol.iterator]()); }
        catch (err) { if (err instanceof TypeError) invalid++; }
        try { next.call(Object.create(Object.getPrototypeOf(entries))); }
        catch (err) { if (err instanceof TypeError) invalid++; }
        const distinct = keys !== set.keys();
        const compatible = entries[Symbol.iterator]() === entries
            && Object.getPrototypeOf(Object.getPrototypeOf(entries)) === Iterator.prototype
            && Object.prototype.toString.call(entries) === '[object Set Iterator]';

        const thisArg = {};
        let nested = '';
        let visited = '';
        let sentinel = {};
        let thrown = false;
        Object.defineProperty(set, Symbol.iterator, { value() { throw sentinel; } });
        Object.defineProperty(set, 'values', { get() { throw sentinel; } });
        const result = set.forEach(function(value, duplicate, owner) {
            if (this !== thisArg || value !== duplicate || owner !== set) throw 'bad arguments';
            visited += value;
            if (value === 'a') {
                set.clear();
                set.add('b');
                set.forEach(function(inner) {
                    if (this !== undefined) throw 'bad this';
                    nested += inner;
                    if (inner === 'b') {
                        set.clear();
                        set.add('c');
                    }
                });
            }
        }, thisArg);
        try { set.forEach(() => { throw sentinel; }); }
        catch (err) { thrown = err === sentinel; }
        const fresh = entries.next();
        set.clear();
        set.add();
        const yielded = entries.next();
        const done = entries.next();
        set.add('later');
        const fields = Reflect.ownKeys(yielded);
        invalid === 4 && distinct && compatible && thrown && result === undefined
            && visited === 'ac' && nested === 'bc'
            && old.value[0] === 'a' && old.value[1] === 'a'
            && fresh.value[0] === 'c' && fresh.value[1] === 'c'
            && fresh !== old && fresh.value !== old.value && fields.join(',') === 'value,done'
            && !yielded.done && yielded.value[0] === undefined && yielded.value[1] === undefined
            && done.done && done.value === undefined && entries.next().done && completed.next().done
            && keys.next().value === undefined && keys.next().value === 'later';
        "#,
    );
}

#[test]
fn construction_uses_generic_iteration_and_does_not_close_on_step_or_value_throw() {
    check(
        r#"
        let closed = 0;
        let acquired = 0;
        const sentinel = {};
        function iterable(step) {
            return { [Symbol.iterator]() {
                acquired++;
                return { next: step, return() { closed++; return {}; } };
            } };
        }
        let throws = 0;
        try { new Set(iterable(function() { throw sentinel; })); }
        catch (e) { if (e === sentinel) throws++; }
        try { new Set(iterable(function() {
            return { done: false, get value() { throw sentinel; } };
        })); }
        catch (e) { if (e === sentinel) throws++; }
        let steps = 0;
        const result = new Set(iterable(function() {
            steps++;
            return { done: steps > 2, value: 4 };
        }));
        let string = '';
        for (const value of new Set('abbc')) string += value;
        new Set(undefined).size === 0 && new Set(null).size === 0
            && closed === 0 && acquired === 3 && throws === 2 && steps === 3
            && result.size === 1 && result.has(4) && string === 'abc';
        "#,
    );
}

#[test]
fn locked_descriptors_expose_the_core_without_composition() {
    check(
        r#"
        const prototype = Set.prototype;
        const iteratorPrototype = Object.getPrototypeOf(prototype.values.call(new Set()));
        const constructorKeys = Reflect.ownKeys(Set);
        const keys = Reflect.ownKeys(prototype);
        const iteratorKeys = Reflect.ownKeys(iteratorPrototype);
        const data = Object.getOwnPropertyDescriptor(prototype, 'values');
        const size = Object.getOwnPropertyDescriptor(prototype, 'size');
        const species = Object.getOwnPropertyDescriptor(Set, Symbol.species);
        let absent = true;
        for (const name of ['difference', 'intersection', 'isDisjointFrom', 'isSubsetOf',
            'isSupersetOf', 'symmetricDifference', 'union']) {
            if (Object.getOwnPropertyDescriptor(prototype, name) !== undefined
                || name in prototype) absent = false;
        }
        const names = ['constructor', 'add', 'clear', 'delete', 'entries',
            'forEach', 'has', 'keys', 'size', 'values'];
        let ordered = true;
        for (let i = 0; i < names.length; i++) {
            if (keys[i] !== names[i]) ordered = false;
        }
        absent && ordered && constructorKeys.length === 4 && constructorKeys[0] === 'length'
            && constructorKeys[1] === 'name' && constructorKeys[2] === 'prototype'
            && constructorKeys[3] === Symbol.species
            && keys.length === 12
            && keys[10] === Symbol.iterator && keys[11] === Symbol.toStringTag
            && iteratorKeys.length === 2 && iteratorKeys[0] === 'next'
            && iteratorKeys[1] === Symbol.toStringTag
            && Object.isFrozen(Set) && Object.isFrozen(iteratorPrototype)
            && !data.writable && !data.enumerable && !data.configurable
            && !size.enumerable && !size.configurable && size.set === undefined
            && size.get.name === 'get size'
            && !species.enumerable && !species.configurable && species.set === undefined
            && species.get.name === 'get [Symbol.species]';
        "#,
    );
}

#[test]
fn for_each_ignores_async_callback_promises() {
    const SOURCE: &str = "
        var order = '';
        const set = new Set([1, 2]);
        const result = set.forEach(async function(value) {
            order += value;
            await Promise.resolve();
            order += value;
        });
        result === undefined && order === '12';
    ";
    const CHECK: &str = "order === '1212';";
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_durable_set_compartment(&mut group, 1, &[]).unwrap();
    install(&mut group, &[SOURCE, CHECK]);
    assert_eq!(run(&mut group, SOURCE), Value::Bool(true));
    assert_eq!(run(&mut group, CHECK), Value::Bool(true));
}

#[test]
fn exact_retry_restores_cursor_membership_callbacks_and_output() {
    const SETUP: &str = "
        var set = new Set([1]);
        var cursor = set.entries();
        var alias = cursor;
        void 0;
    ";
    const EARLIER: &str = "set.add(2); void 0;";
    const STEP: &str = "
        const fromIterable = new Set([1, 2]);
        const first = alias.next();
        set.clear();
        set.add(3);
        set.forEach(function(value, duplicate) {
            out(new Uint8Array([value, duplicate]));
        });
        fromIterable.has(2) && first.value[0] === 1 && first.value[1] === 1
            && cursor.next().value[0] === 3;
    ";
    const CHECK: &str = "cursor === alias && cursor.next().done && set.size === 1 && set.has(3);";
    let store = MemoryStore::new();
    let mut setup = store.begin(None).unwrap();
    create_durable_set_compartment(
        &mut setup,
        1,
        &[Endowment {
            name: "out".into(),
            tag: 9,
        }],
    )
    .unwrap();
    install(&mut setup, &[SETUP, EARLIER, STEP, CHECK]);
    run(&mut setup, SETUP);
    let head = |revision: &str| NextHead {
        revision: revision.into(),
        format_version: DURABLE_SET_FORMAT.into(),
        consumer: Vec::new(),
    };
    assert!(matches!(
        setup.commit(head("ready"), &[]),
        Publication::Committed(_)
    ));

    let consumed = {
        let mut control = store.begin(Some("ready")).unwrap();
        run(&mut control, EARLIER);
        let (work, value) = completed(&mut control, STEP, BUDGET);
        assert_eq!(value, Value::Bool(true));
        work
    };
    let mut retry = store.begin(Some("ready")).unwrap();
    run(&mut retry, EARLIER);
    // Exercise every debit in iterable construction, pair initialization, point reads,
    // clear and callback delivery. Each retry starts from the same sealed prefix.
    for budget in 0..consumed {
        assert!(
            matches!(
                evaluate(&mut retry, 1, STEP, budget).unwrap(),
                (DeliveryProgress::FuelExhausted { .. }, None)
            ),
            "budget {budget} of {consumed}"
        );
    }
    assert_eq!(
        completed(&mut retry, STEP, consumed),
        (consumed, Value::Bool(true))
    );
    assert_eq!(run(&mut retry, CHECK), Value::Bool(true));
    assert!(matches!(
        retry.commit(head("advanced"), &[]),
        Publication::Committed(_)
    ));

    let latest = store.snapshot().unwrap().unwrap();
    let outputs = store.batch(&latest, "advanced").unwrap().unwrap();
    assert_eq!(outputs.len(), 1);
    assert_eq!(outputs[0].tag, 9);
    assert_eq!(outputs[0].payload, [3, 3]);
}

#[test]
fn exact_work_for_point_encoding_clear_and_selected_values() {
    fn work(setup: &str, operation: &str) -> u64 {
        let store = MemoryStore::new();
        let mut group = store.begin(None).unwrap();
        create_durable_set_compartment(&mut group, 1, &[]).unwrap();
        install(&mut group, &[setup, operation]);
        run(&mut group, setup);
        let measured = completed(&mut group, operation, BUDGET).0;
        drop(group);

        let mut retry = store.begin(None).unwrap();
        create_durable_set_compartment(&mut retry, 1, &[]).unwrap();
        install(&mut retry, &[setup, operation]);
        run(&mut retry, setup);
        assert!(matches!(
            evaluate(&mut retry, 1, operation, measured - 1).unwrap(),
            (DeliveryProgress::FuelExhausted { .. }, None)
        ));
        assert_eq!(completed(&mut retry, operation, measured).0, measured);
        measured
    }

    let next = |kind: &str, input: &str| {
        work(
            &format!("var nextIt = new Set({input}).{kind}(); void 0;"),
            "nextIt.next();",
        )
    };
    let exhausted = next("values", "[]");
    let fixed = next("values", "[1]");
    assert_eq!(fixed, exhausted + 1);
    assert_eq!(next("entries", "[1]"), fixed + 3);
    assert_eq!(
        next("values", &format!("['{}']", "s".repeat(65))),
        fixed + 2
    );
    assert_eq!(next("values", "[Symbol()]"), fixed + 1);

    let for_each = |input: &str| {
        work(
            &format!("var set = new Set({input}); var callback = Object.getPrototypeOf(function() {{}});"),
            "set.forEach(callback);",
        )
    };
    let fixed_callback = for_each("[1]");
    assert_eq!(fixed_callback, for_each("[]") + 4);
    assert_eq!(
        for_each(&format!("['{}']", "s".repeat(65))),
        fixed_callback + 2
    );
    assert_eq!(for_each("[Symbol()]"), fixed_callback + 1);

    let clear = |input| work(&format!("var set = new Set({input});"), "set.clear();");
    assert_eq!(clear("[1, 2, 2]"), clear("[]") + 2);
    let point = |input: &str, operation: &str| {
        work(
            &format!("var set = new Set(); var element = {input};"),
            operation,
        )
    };
    for operation in [
        "set.add(element);",
        "set.has(element);",
        "set.delete(element);",
    ] {
        let fixed = point("1", operation);
        assert_eq!(
            point(&format!("'{}'", "s".repeat(17)), operation),
            fixed + 2
        );
        assert_eq!(point("Symbol()", operation), fixed + 1);
    }
}
