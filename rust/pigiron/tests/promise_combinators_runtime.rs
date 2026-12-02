#![forbid(unsafe_code)]

use pigiron::{
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    store::{MemoryStore, NextHead, Publication, Store, StoreGroup},
    vm::{create_promise_combinators_compartment, run_delivery, DeliveryProgress, Endowment},
};

const PROFILE: ScriptProfile = ScriptProfile::PromiseCombinators;
const BUDGET: u64 = 500_000;

fn install(group: &mut impl StoreGroup, source: &str) {
    let artifact = compile_artifact_for_profile(source, PROFILE).unwrap();
    install_for_profile(group, 1, &artifact, PROFILE).unwrap();
}

fn run(group: &mut impl StoreGroup, source: &str, budget: u64) -> DeliveryProgress {
    run_delivery(group, 1, source, budget).unwrap()
}

fn publish(group: impl StoreGroup, revision: &str) {
    assert!(matches!(
        group.commit(
            NextHead {
                revision: revision.into(),
                format_version: "29".into(),
                consumer: vec![],
            },
            &[],
        ),
        Publication::Committed(_)
    ));
}

fn outputs(store: &MemoryStore, revision: &str) -> Vec<u8> {
    let head = store.snapshot().unwrap().unwrap();
    let output = store.batch(&head, revision).unwrap().unwrap();
    output
        .into_iter()
        .map(|entry| {
            assert_eq!(entry.tag, 7);
            assert_eq!(entry.payload.len(), 1);
            entry.payload[0]
        })
        .collect()
}

fn initialize(group: &mut impl StoreGroup) {
    create_promise_combinators_compartment(
        group,
        1,
        &[Endowment {
            name: "emit".into(),
            tag: 7,
        }],
    )
    .unwrap();
    let source = "function out(v) { emit(new Uint8Array([v])); }";
    install(group, source);
    assert!(matches!(
        run(group, source, BUDGET),
        DeliveryProgress::Quiescent { .. }
    ));
}

fn check(source: &str, expected: &[u8]) {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    initialize(&mut group);
    install(&mut group, source);
    let progress = run(&mut group, source, BUDGET);
    assert!(
        matches!(progress, DeliveryProgress::Quiescent { .. }),
        "{progress:?}"
    );
    publish(group, "done");
    assert_eq!(outputs(&store, "done"), expected);
}

#[test]
fn all_settled_preserves_protocol_order_and_the_shared_element_gate() {
    check(
        r#"
        var result = {}, first = {};
        var slots = [], list, yielded = 0;
        var input = {};
        function C(executor) {
            out(arguments.length === 1 && executor.length === 2 ? 1 : 99);
            executor(function (value) {
                out(this === undefined && arguments.length === 1 ? 13 : 99);
                list = value;
            }, function () { out(99); });
            return result;
        }
        Object.defineProperty(C, Symbol.species, { get: function () { out(99); } });
        Object.defineProperty(C, 'resolve', { configurable: true, get: function () {
            out(this === C ? 2 : 99);
            input[Symbol.iterator] = function () {
                out(this === input && arguments.length === 0 ? 3 : 99);
                return { next: function () {
                    var i = yielded;
                    yielded += 1;
                    out(4 + 4 * i);
                    return i < 2 ? { value: i } : {
                        done: true, get value() { out(99); }
                    };
                }};
            };
            return function (i) {
                out(this === C && arguments.length === 1 ? 5 + 4 * i : 99);
                Object.defineProperty(C, 'resolve', { value: 42, configurable: true });
                var thenable = { get then() {
                    out(this === thenable ? 6 + 4 * i : 99);
                    return function (fulfill, reject) {
                        out(this === thenable && arguments.length === 2 ? 7 + 4 * i : 99);
                        slots[i] = [fulfill, reject];
                        if (i === 0) {
                            fulfill(first);
                            if (reject({}) !== undefined || fulfill({}) !== undefined) out(99);
                        } else {
                            reject();
                        }
                    };
                }};
                return thenable;
            };
        } });
        var actual = Promise.allSettled.call(C, input, 42);
        out(actual === result ? 14 : 99);
        var a = slots[0][0], b = slots[0][1];
        var keys = Reflect.ownKeys(a);
        var length = Object.getOwnPropertyDescriptor(a, 'length');
        var name = Object.getOwnPropertyDescriptor(a, 'name');
        out(a !== b && Object.getPrototypeOf(a) === Object.getPrototypeOf(C)
            && Object.isExtensible(a) && keys.length === 2 && keys[0] === 'length'
            && keys[1] === 'name' && length.value === 1 && !length.writable
            && !length.enumerable && length.configurable && name.value === ''
            && !name.writable && !name.enumerable && name.configurable ? 15 : 99);
        try { new a(); out(99); } catch (e) { out(e instanceof TypeError ? 16 : 99); }
        var fulfilled = list[0], rejected = list[1];
        var descriptor = Object.getOwnPropertyDescriptor(rejected, 'reason');
        var properties = Reflect.ownKeys(rejected);
        out(Object.getPrototypeOf(list) === Array.prototype && list.length === 2
            && Object.getPrototypeOf(fulfilled) === Object.prototype
            && fulfilled.status === 'fulfilled' && fulfilled.value === first
            && rejected.status === 'rejected' && descriptor.value === undefined
            && descriptor.writable && descriptor.enumerable && descriptor.configurable
            && properties.length === 2 && properties[0] === 'status'
            && properties[1] === 'reason' ? 17 : 99);
        rejected.reason = rejected;
        out(slots[1][0].bind({}, first)() === undefined && rejected.reason === rejected ? 18 : 99);
        "#,
        &[
            1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18,
        ],
    );
}

#[test]
fn any_passes_the_actual_resolver_and_collects_reasons_in_iterator_order() {
    check(
        r#"
        var result = {}, second = {}, previous;
        var index = 0, received, rejectCalls = 0;
        function fulfill(value) { out(this === undefined && arguments.length === 1 ? value : 99); }
        function reject(value) { rejectCalls += 1; received = value; out(5); return 42; }
        function C(executor) { executor(fulfill, reject); return result; }
        C.resolve = function (input) {
            var i = index;
            index += 1;
            return { then: function (resolve, reject) {
                out(resolve === fulfill ? 1 + i * 2 : 99);
                resolve(2 + i * 2);
                if (i === 0) previous = reject;
                else {
                    reject(second);
                    if (previous() !== undefined || reject(42) !== undefined) out(99);
                }
            }};
        };
        out(Promise.any.call(C, [1, 2]) === result && rejectCalls === 1 ? 6 : 99);
        var keys = Reflect.ownKeys(received);
        var descriptor = Object.getOwnPropertyDescriptor(received, 'errors');
        out(received instanceof AggregateError && keys.length === 1 && keys[0] === 'errors'
            && descriptor.writable && !descriptor.enumerable && descriptor.configurable
            && received.errors.length === 2 && received.errors[0] === undefined
            && received.errors[1] === second ? 7 : 99);
        Promise.any([Promise.resolve(8), Promise.reject('ignored')]).then(out);
        "#,
        &[1, 2, 3, 4, 5, 6, 7, 8],
    );
}

#[test]
fn abrupt_paths_preserve_guest_reason_and_abandon_before_iterator_close() {
    check(
        r#"
        var original = {}, closeError = {}, rejectError = {}, saved;
        function F(executor) { out(1); throw original; }
        Object.defineProperty(F, 'resolve', { get: function () { out(99); } });
        var input = { [Symbol.iterator]: function () { out(99); } };
        try { Promise.any.call(F, input); }
        catch (e) { out(e === original ? 2 : 99); }
        function C(executor) {
            executor(function () { out(99); }, function (reason) {
                out(reason === original ? 8 : 99);
                if (saved) {
                    out(saved(42) === undefined ? 9 : 99);
                    saved = undefined;
                }
                throw rejectError;
            });
        }
        C.resolve = function () {
            out(4);
            return { then: function (fulfill, reject) {
                saved = reject;
                out(5);
                throw original;
            }};
        };
        var iterator = {
            next: function () { out(3); return { value: 1 }; },
            get return() {
                out(6);
                return function () {
                    out(this === iterator && arguments.length === 0 ? 7 : 99);
                    saved(9);
                    throw closeError;
                };
            }
        };
        input[Symbol.iterator] = function () { return iterator; };
        try { Promise.allSettled.call(C, input); }
        catch (e) { out(e === rejectError ? 10 : 99); }
        iterator.next = function () { throw original; };
        try { Promise.any.call(C, input); }
        catch (e) { out(e === rejectError ? 11 : 99); }
        Object.defineProperty(C, 'resolve', { get: function () { throw original; } });
        input[Symbol.iterator] = function () { out(99); };
        try { Promise.any.call(C, input); }
        catch (e) { out(e === rejectError ? 12 : 99); }
        "#,
        &[1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 8, 11, 8, 12],
    );
}

#[test]
fn settlement_returns_or_throws_exactly_once_in_its_own_path() {
    check(
        r#"
        var marker = {}, thrown = {}, caught = {}, saved;
        var mode = 0, rejects = 0;
        function C(executor) {
            executor(function () {
                if (mode === 0 || mode === 1) throw thrown;
                return marker;
            }, function (reason) {
                rejects += 1;
                if (mode === 0) {
                    out(reason === thrown ? 1 : 99);
                    throw caught;
                }
                out(reason instanceof AggregateError ? (mode === 3 ? 6 : 8) : 99);
                throw thrown;
            });
        }
        C.resolve = function () {
            return { then: function (yes, no) { saved = mode < 3 ? yes : no; }};
        };
        try { Promise.allSettled.call(C, []); }
        catch (e) { out(e === caught ? 2 : 99); }
        mode = 1;
        Promise.allSettled.call(C, [1]);
        try { saved(); } catch (e) { out(e === thrown && rejects === 1 ? 3 : 99); }
        out(saved() === undefined ? 4 : 99);
        mode = 2;
        Promise.allSettled.call(C, [1]);
        out(saved() === marker && rejects === 1 ? 5 : 99);
        mode = 3;
        try { Promise.any.call(C, []); }
        catch (e) { out(e === thrown && rejects === 2 ? 7 : 99); }
        mode = 4;
        Promise.any.call(C, [1]);
        try { saved(7); } catch (e) { out(e === thrown && rejects === 3 ? 9 : 99); }
        out(saved() === undefined ? 10 : 99);
        "#,
        &[1, 2, 3, 4, 5, 6, 7, 8, 9, 10],
    );
}

#[test]
fn native_reactions_settle_in_later_deliveries_and_fuel_failure_rolls_back() {
    let seed = r#"
        var resolveFirst, rejectSecond;
        var first = new Promise(function (resolve) { resolveFirst = resolve; });
        var second = new Promise(function (resolve, reject) { rejectSecond = reject; });
        var marker = {};
        Promise.allSettled([first, second]).then(function (results) {
            out(results[0].value === marker && results[1].reason === second ? 2 : 99);
        });
        Promise.any([first, second]).then(function (value) { out(value === marker ? 3 : 99); });
    "#;
    let reject = "rejectSecond(second); out(1);";
    let resolve = "resolveFirst(marker);";
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    initialize(&mut group);
    for source in [seed, reject, resolve] {
        install(&mut group, source);
    }
    assert!(matches!(
        run(&mut group, seed, BUDGET),
        DeliveryProgress::Quiescent { .. }
    ));
    publish(group, "seed");
    let mut group = store.begin(Some("seed")).unwrap();
    assert!(matches!(
        run(&mut group, reject, BUDGET),
        DeliveryProgress::Quiescent { .. }
    ));
    publish(group, "rejected");
    assert_eq!(outputs(&store, "rejected"), [1]);
    let mut group = store.begin(Some("rejected")).unwrap();
    let DeliveryProgress::Quiescent { fuel } = run(&mut group, resolve, BUDGET) else {
        panic!("settlement failed");
    };
    group.discard().unwrap();
    let mut group = store.begin(Some("rejected")).unwrap();
    let progress = run(&mut group, resolve, fuel.consumed - 1);
    assert!(
        matches!(progress, DeliveryProgress::FuelExhausted { .. }),
        "{progress:?}"
    );
    group.discard().unwrap();
    let mut group = store.begin(Some("rejected")).unwrap();
    assert!(matches!(
        run(&mut group, resolve, fuel.consumed),
        DeliveryProgress::Quiescent { fuel: exact } if exact.remaining == 0
    ));
    publish(group, "resolved");
    assert_eq!(outputs(&store, "resolved"), [2, 3]);
}

#[test]
fn nested_combinators_and_callbacks_from_resolve_keep_independent_counts() {
    check(
        r#"
        var result, saved, original = {};
        function C(executor) {
            executor(function (results) { result = results; }, function () { out(99); });
        }
        C.resolve = function (i) {
            if (i === 1) {
                saved(original);
                Promise.allSettled([]).then(function (results) { out(results.length === 0 ? 2 : 99); });
            }
            return { then: function (yes, no) {
                if (i === 0) saved = yes;
                else {
                    no(i);
                    if (saved('duplicate') !== undefined) out(99);
                }
            }};
        };
        Promise.allSettled.call(C, [0, 1]);
        out(result.length === 2 && result[0].value === original
            && result[1].reason === 1 ? 1 : 99);
        "#,
        &[1, 2],
    );
}

#[test]
#[ignore = "exercises ten full 65,536-element deliveries"]
fn exact_element_limit_distinguishes_done_step_throw_and_append_attempt() {
    let seed = r#"
        var mode = 0, count = 0;
        var marker = {};
        function C(executor) {
            executor(function (results) {
                out(mode === 0 && results.length === 65536 ? 1 : 99);
            }, function (reason) {
                if (mode === 0) {
                    out(reason instanceof AggregateError && reason.errors.length === 65536 ? 2 : 99);
                } else {
                    out(reason === marker && count === 65536 ? 3 : 99);
                }
            });
        }
        var thenable = { then: function (yes, no) { no(undefined); }};
        C.resolve = function () { count += 1; return thenable; };
        var value = { value: 0 }, done = { done: true };
        var iterator = {
            next: function () {
                if (count < 65536 || mode === 2) return value;
                if (mode === 1) throw marker;
                return done;
            },
            return: function () { out(99); }
        };
        var iterable = { [Symbol.iterator]: function () { return iterator; } };
    "#;
    let fixture = |source: &str| {
        let store = MemoryStore::new();
        let mut group = store.begin(None).unwrap();
        initialize(&mut group);
        for source in [seed, source] {
            install(&mut group, source);
        }
        assert!(matches!(
            run(&mut group, seed, BUDGET),
            DeliveryProgress::Quiescent { .. }
        ));
        publish(group, "seed");
        store
    };

    let big_budget = 50_000_000;
    for (method, done) in [("allSettled", 1), ("any", 2)] {
        let call = format!("Promise.{method}.call(C, iterable);");
        let throw = format!("mode = 1; {call}");
        let further = format!("mode = 2; {call}");
        for (source, expected) in [(&call, done), (&throw, 3)] {
            let store = fixture(source);
            let mut group = store.begin(Some("seed")).unwrap();
            let progress = run(&mut group, source, big_budget);
            assert!(
                matches!(progress, DeliveryProgress::Quiescent { .. }),
                "{method}: {progress:?}"
            );
            publish(group, "at-limit");
            assert_eq!(outputs(&store, "at-limit"), [expected]);
        }

        let store = fixture(&further);
        let mut group = store.begin(Some("seed")).unwrap();
        let first = run(&mut group, &further, big_budget);
        let DeliveryProgress::ResourceExhausted {
            resource: "promise-combinator-elements",
            fuel,
        } = first
        else {
            panic!("{method}: {first:?}");
        };
        group.discard().unwrap();
        let mut group = store.begin(Some("seed")).unwrap();
        let short = run(&mut group, &further, fuel.consumed - 1);
        assert!(
            matches!(short, DeliveryProgress::FuelExhausted { .. }),
            "{method}: {short:?}"
        );
        group.discard().unwrap();
        let mut group = store.begin(Some("seed")).unwrap();
        let exact = run(&mut group, &further, fuel.consumed);
        assert!(
            matches!(
                exact,
                DeliveryProgress::ResourceExhausted {
                    resource: "promise-combinator-elements",
                    fuel: exact,
                } if exact.remaining == 0
            ),
            "{method}: {exact:?}"
        );
        group.discard().unwrap();
        assert_eq!(store.snapshot().unwrap().unwrap().revision, "seed");
    }
}

#[test]
fn bound_constructor_capture_and_primitive_invoke_follow_ordinary_calls() {
    check(
        r#"
        var marker = {};
        function C(prefix, executor) {
            out(prefix === 41 && arguments.length === 2 ? 1 : 99);
            executor(function () { out(99); }, function (value) {
                out(this === undefined && value instanceof TypeError ? 5 : 99);
            });
            return marker;
        }
        var bound = C.bind({}, 41);
        bound.resolve = function (value) {
            out(this === bound && value === 6 ? 3 : 99);
            return 'no then method';
        };
        var iterator = {
            next: function () { out(2); return { value: 6 }; },
            return: function () { out(4); return {}; }
        };
        var input = { [Symbol.iterator]: function () { return iterator; }};
        out(Promise.allSettled.bind(bound)(input, 88) === marker ? 6 : 99);
        var a = Promise.allSettled, b = Promise.any;
        out(a.length === 1 && b.length === 1 && a.name === 'allSettled'
            && b.name === 'any' && Object.getPrototypeOf(a) === Object.getPrototypeOf(b) ? 7 : 99);
        try { new a(); } catch (e) { out(e instanceof TypeError ? 8 : 99); }
        try { new b(); } catch (e) { out(e instanceof TypeError ? 9 : 99); }
        Promise.allSettled('ab').then(function (xs) {
            out(xs.length === 2 && xs[0].value === 'a' && xs[1].value === 'b' ? 11 : 99);
        });
        function* makeInputs() { yield 1; yield 2; }
        var settled = Promise.allSettled(makeInputs());
        settled.then(function (xs) { out(xs[0].value === 1 && xs[1].value === 2 ? 12 : 99); });
        var map = new Map([[1, 2]]);
        Promise.allSettled(map).then(function (xs) {
            out(xs[0].value[0] === 1 && xs[0].value[1] === 2 ? 13 : 99);
        });
        out(10);
        "#,
        &[1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13],
    );
}

#[test]
fn every_precompletion_fuel_cutoff_leaves_enumeration_retryable() {
    let setup = r#"
        var marker = {};
        var abort = false;
        function C(executor) {
            executor(function (list) {
                out(list[0].value.length === 65 ? 5 : 99);
            }, function (reason) {
                out(reason === marker ? 5 : reason.errors[0].length === 65 ? 6 : 99);
            });
        }
        var value = 'aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa';
        var thenable = { then: function (yes, no) {
            out(3);
            if (abort) throw marker;
            (method === 'allSettled' ? yes : no)(value);
        }};
        C.resolve = function () { out(2); return thenable; };
        var advanced = false;
        var iterator = {
            next: function () {
                if (advanced) { out(4); return { done: true }; }
                advanced = true;
                out(1);
                return { value: true };
            },
            return: function () { out(4); return {}; }
        };
        var input = { [Symbol.iterator]: function () { return iterator; }};
    "#;
    for (source, expected) in [
        (
            "var method = 'allSettled'; Promise[method].call(C, input);",
            [1, 2, 3, 4, 5],
        ),
        (
            "var method = 'any'; Promise[method].call(C, input);",
            [1, 2, 3, 4, 6],
        ),
        (
            "var method = 'allSettled'; abort = true; Promise[method].call(C, input);",
            [1, 2, 3, 4, 5],
        ),
    ] {
        let store = MemoryStore::new();
        let mut group = store.begin(None).unwrap();
        initialize(&mut group);
        for script in [setup, source] {
            install(&mut group, script);
        }
        assert!(matches!(
            run(&mut group, setup, BUDGET),
            DeliveryProgress::Quiescent { .. }
        ));
        publish(group, "seed");

        let mut group = store.begin(Some("seed")).unwrap();
        let DeliveryProgress::Quiescent { fuel } = run(&mut group, source, BUDGET) else {
            panic!("{source}");
        };
        group.discard().unwrap();
        for cutoff in 0..fuel.consumed {
            let mut group = store.begin(Some("seed")).unwrap();
            assert!(
                matches!(
                    run(&mut group, source, cutoff),
                    DeliveryProgress::FuelExhausted { .. }
                ),
                "{source} with {cutoff} credits"
            );
            group.discard().unwrap();
        }

        let mut group = store.begin(Some("seed")).unwrap();
        assert!(matches!(
            run(&mut group, source, fuel.consumed),
            DeliveryProgress::Quiescent { fuel: exact } if exact.remaining == 0
        ));
        publish(group, "complete");
        assert_eq!(outputs(&store, "complete"), expected, "{source}");
    }
}
