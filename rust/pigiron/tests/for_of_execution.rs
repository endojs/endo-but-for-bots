#![cfg(feature = "conformance-cli")]

use pigiron::{
    heap::Value,
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    store::{MemoryStore, Store},
    vm::{create_iterator_compartment, evaluate, Evaluation},
};

fn run(source: &str) -> Value {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_iterator_compartment(&mut group, 1, &[]).unwrap();
    let profile = ScriptProfile::Iterators;
    let artifact = compile_artifact_for_profile(source, profile)
        .unwrap_or_else(|error| panic!("compile {source}: {error:?}"));
    install_for_profile(&mut group, 1, &artifact, profile).unwrap();
    match evaluate(&mut group, 1, source, 100_000).unwrap().1 {
        Some(Evaluation::Completed(value)) => value,
        other => panic!("unexpected completion: {other:?}"),
    }
}

#[test]
fn lexical_heads_create_distinct_cells_and_rhs_has_its_own_uninitialized_cell() {
    assert_eq!(
        run(r#"
            let lets = []; let consts = []; let vars = []; let n = 0;
            for (let a of [2, 4]) {
                lets[n++] = function () { return ++a; };
            }
            n = 0;
            for (const b of [7, 9]) {
                consts[n++] = function () { return b; };
                try { b = 1; } catch (e) { if (!(e instanceof TypeError)) throw e; }
            }
            n = 0;
            for (var c of [11, 13]) vars[n++] = function () { return c; };
            for (var never of []) {}
            let captured; let x = [1]; let errors = 0;
            try { for (let x of (x)) {} }
            catch (e) { if (e instanceof ReferenceError) errors++; }
            for (const x of [function () { return x; }]) captured = x;
            try { captured(); }
            catch (e) { if (e instanceof ReferenceError) errors++; }
            lets[0]() === 3 && lets[1]() === 5 && lets[0]() === 4
                && consts[0]() === 7 && consts[1]() === 9
                && vars[0]() === 13 && vars[1]() === 13
                && Object.getOwnPropertyDescriptor(globalThis, 'never') !== undefined && never === undefined && errors === 2;
        "#),
        Value::Bool(true)
    );
}

#[test]
fn inherited_protocol_methods_and_member_target_preserve_receiver_and_order() {
    assert_eq!(
        run(r#"
            let log = '', received = 0, calls = 0;
            let iterator, iterable, target;
            let prototype = {};
            Object.defineProperty(prototype, 'next', {
                get: function () {
                    if (this !== iterator) throw 'next receiver';
                    log += 'n';
                    return function () {
                        if (this !== iterator) throw 'step receiver';
                        log += 's';
                        if (calls++ === 2) return { done: true };
                        let result = {};
                        Object.defineProperty(result, 'value', {
                            get: function () { log += 'v'; return calls; }
                        });
                        return result;
                    };
                },
                configurable: true
            });
            iterator = Object.create(prototype);
            let iterablePrototype = {};
            Object.defineProperty(iterablePrototype, Symbol.iterator, {
                get: function () {
                    log += 'i';
                    return function () {
                        if (this !== iterable) throw 'iterator receiver';
                        log += 'a';
                        return iterator;
                    };
                }
            });
            iterable = Object.create(iterablePrototype);
            target = {};
            Object.defineProperty(target, 'slot', {
                set: function (value) {
                    if (this !== target) throw 'setter receiver';
                    log += 'w';
                    received += value;
                }
            });
            function base() { log += 'b'; return target; }
            function key() { log += 'k'; return 'slot'; }
            for (base()[key()] of iterable) {
                Object.defineProperty(iterator, 'next', {
                    value: function () { throw 'replaced next'; }, configurable: true
                });
                log += 'x';
            }
            log === 'iansvbkwxsvbkwxs' && received === 3;
        "#),
        Value::Bool(true)
    );
}

#[test]
fn exits_walk_finally_and_loop_entries_in_lexical_order() {
    assert_eq!(
        run(r#"
            let log = '';
            function iterable(name, failClose) {
                let count = 0;
                let iterator = {
                    next: function () {
                        log += name;
                        return count++ < 2 ? { value: count } : { done: true };
                    }
                };
                Object.defineProperty(iterator, 'return', {
                    get: function () {
                        log += name + 'r';
                        if (failClose) throw 7;
                        return function () { return {}; };
                    }
                });
                iterator[Symbol.iterator] = function () { return this; };
                return iterator;
            }
            try {
                alpha: beta: for (const a of iterable('a', false)) {
                    for (const b of iterable('b', a === 2)) {
                        try { continue alpha; }
                        finally {
                            log += 'f';
                            if (a === 1 && b === 1) continue;
                        }
                    }
                }
            } catch (e) { if (e === 7) log += 'c'; }
            finally { log += 'z'; }
            log === 'abfbfbrabfbrarcz';
        "#),
        Value::Bool(true)
    );
}

#[test]
fn close_replaces_other_abrupt_completions_and_step_failures_do_not_close() {
    assert_eq!(
        run(r#"
            let closes = 0, observed = '';
            function iterable(next) {
                let iterator = { next: next, return: function () { closes++; throw 'x'; } };
                iterator[Symbol.iterator] = function () { return this; };
                return iterator;
            }
            function yielded() { return { value: 1 }; }
            function failingValue() {
                let result = {};
                Object.defineProperty(result, 'value', { get: function () { throw 'v'; } });
                return result;
            }
            function failingDone() {
                let result = {};
                Object.defineProperty(result, 'done', { get: function () { throw 'd'; } });
                return result;
            }
            function returning() {
                for (const x of iterable(yielded)) return x;
            }
            let headFailure = {};
            Object.defineProperty(headFailure, 'x', { set: function () { throw 's'; } });
            try { for (const x of iterable(yielded)) break; }
            catch (e) { observed += e; }
            try { returning(); }
            catch (e) { observed += e; }
            try { for (const x of iterable(yielded)) throw 't'; }
            catch (e) { observed += e; }
            try { for (headFailure.x of iterable(yielded)) {} }
            catch (e) { observed += e; }
            try { for (const x of iterable(failingValue)) {} }
            catch (e) { observed += e; }
            try { for (const x of iterable(function () { throw 'n'; })) {} }
            catch (e) { observed += e; }
            try { for (const x of iterable(function () { return 0; })) {} }
            catch (e) { if (e instanceof TypeError) observed += 'o'; }
            try { for (const x of iterable(failingDone)) {} }
            catch (e) { observed += e; }
            try { for (const x of iterable(0)) {} }
            catch (e) { if (e instanceof TypeError) observed += 'p'; }
            closes === 4 && observed === 'xxtsvnodp';
        "#),
        Value::Bool(true)
    );
}

#[test]
fn completion_survives_empty_continue_break_and_nested_label_transfer() {
    assert_eq!(run("for (const x of []) { 17; }"), Value::Undefined);
    assert_eq!(
        run("outer: for (let x of [1, 2]) { 7; continue outer; }"),
        Value::Number(7.0)
    );
    assert_eq!(
        run("outer: for (let x of [1]) { for (let y of [2]) { 8; break outer; } }"),
        Value::Number(8.0)
    );
}

#[test]
fn acquisitions_of_one_iterator_keep_separate_records_and_close_checks_only_objectness() {
    assert_eq!(
        run(r#"
            let steps = 0, closes = 0;
            let result = {};
            Object.defineProperty(result, 'done', { get: function () { throw 'close read done'; } });
            Object.defineProperty(result, 'value', { get: function () { throw 'close read value'; } });
            let iterator = {
                next: function () { return { value: ++steps }; },
                return: function () {
                    if (this !== iterator) throw 'close receiver';
                    closes++;
                    return result;
                }
            };
            iterator[Symbol.iterator] = function () { return this; };
            outer: for (const x of iterator) {
                for (const y of iterator) break outer;
            }
            steps === 2 && closes === 2;
        "#),
        Value::Bool(true)
    );
}

#[test]
fn fuel_failure_in_close_rolls_back_iterator_and_callback_writes() {
    use pigiron::{
        store::{NextHead, Publication, StoreGroup, ITERATORS_FORMAT},
        vm::{run_delivery, DeliveryProgress, Endowment},
    };

    const SETUP: &str = r#"
        let width = 0, steps = 0, closes = 0;
        let it = {
            next: function () { return { value: ++steps }; },
            return: function () {
                closes++;
                emit(new Uint8Array([steps, closes]));
                let i = 0;
                while (i < width) i++;
                return {};
            }
        };
        it[Symbol.iterator] = function () { return this; };
    "#;
    const SHORT: &str = "width = 0; for (const x of it) break;";
    const LONG: &str = "width = 200; for (const x of it) break;";
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_iterator_compartment(
        &mut group,
        1,
        &[Endowment {
            name: "emit".into(),
            tag: 7,
        }],
    )
    .unwrap();
    let profile = ScriptProfile::Iterators;
    for source in [SETUP, SHORT, LONG] {
        let artifact = compile_artifact_for_profile(source, profile).unwrap();
        install_for_profile(&mut group, 1, &artifact, profile).unwrap();
    }
    let execute = |group: &mut _, source, budget| run_delivery(group, 1, source, budget).unwrap();
    assert!(matches!(
        execute(&mut group, SETUP, 100_000),
        DeliveryProgress::Quiescent { .. }
    ));
    let publish = |group: _, revision: &str| {
        let result = StoreGroup::commit(
            group,
            NextHead {
                revision: revision.into(),
                format_version: ITERATORS_FORMAT.into(),
                consumer: Vec::new(),
            },
            &[],
        );
        assert!(matches!(result, Publication::Committed(_)), "{result:?}");
    };
    publish(group, "setup");

    // The control executes the entire prefix and close with an empty tail.
    // Fifty extra credits on the long path reach the loop in the close callback.
    let mut control = store.begin(Some("setup")).unwrap();
    let DeliveryProgress::Quiescent { fuel } = execute(&mut control, SHORT, 100_000) else {
        panic!("control did not complete");
    };
    drop(control);
    let budget = fuel.consumed + 50;
    let mut retry = store.begin(Some("setup")).unwrap();
    assert!(matches!(
        execute(&mut retry, LONG, budget),
        DeliveryProgress::FuelExhausted { .. }
    ));
    assert!(matches!(
        execute(&mut retry, LONG, 100_000),
        DeliveryProgress::Quiescent { .. }
    ));
    publish(retry, "retry");
    let head = store.snapshot().unwrap().unwrap();
    let batch = store.batch(&head, "retry").unwrap().unwrap();
    assert_eq!(batch.len(), 1);
    assert_eq!(batch[0].tag, 7);
    assert_eq!(batch[0].payload, [1, 1]);
}
