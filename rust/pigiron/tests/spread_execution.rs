use pigiron::{
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    store::{MemoryStore, NextHead, Publication, Store, StoreGroup, SPREAD_FORMAT},
    vm::{create_spread_compartment, run_delivery, DeliveryProgress, Endowment},
};

const BUDGET: u64 = 10_000_000;

fn check(script: &str, expected: &[u8]) {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_spread_compartment(
        &mut group,
        1,
        &[Endowment {
            name: "emit".into(),
            tag: 14,
        }],
    )
    .unwrap();
    let profile = ScriptProfile::IterableSpread;
    let artifact = compile_artifact_for_profile(script, profile).unwrap();
    install_for_profile(&mut group, 1, &artifact, profile).unwrap();
    let progress = run_delivery(&mut group, 1, script, BUDGET).unwrap();
    let DeliveryProgress::Quiescent { fuel } = progress else {
        panic!("expected quiescence, got {progress:?}");
    };
    assert_eq!(fuel.schedule, "pigiron-script-work-14");
    assert!(matches!(
        group.commit(
            NextHead {
                revision: "checked".into(),
                format_version: SPREAD_FORMAT.into(),
                consumer: Vec::new()
            },
            &[]
        ),
        Publication::Committed(_)
    ));
    let head = store.snapshot().unwrap().unwrap();
    let output = store.batch(&head, "checked").unwrap().unwrap_or_default();
    assert_eq!(output.len(), 1);
    assert_eq!(output[0].tag, 14);
    assert_eq!(output[0].payload, expected);
}

#[test]
fn evaluation_captures_method_reference_before_spread_and_checks_callability_late() {
    check(
        r#"
        'use strict';
        let trace = '', receiver = {};
        const original = receiver;
        function terminal(a, b, c) {
            trace += this === original ? 'm' : '?';
            return a * 100 + b * 10 + c;
        }
        const key = { toString: function () { trace += 'k'; return 'method'; } };
        Object.defineProperty(receiver, 'method', { get: function () {
            trace += 'g'; return terminal;
        }, configurable: true });
        function plain() { trace += 'p'; return 1; }
        const spread = {};
        spread[Symbol.iterator] = function () {
            trace += 'i';
            Object.defineProperty(original, 'method', { value: 99 });
            receiver = {};
            let done = false;
            const iterator = {};
            Object.defineProperty(iterator, 'next', { configurable: true, get: function () {
                trace += 'n';
                return function () {
                    trace += this === iterator ? 's' : '?';
                    Object.defineProperty(iterator, 'next', { value: 99 });
                    const result = {};
                    Object.defineProperty(result, 'done', { get: function () {
                        trace += 'd'; return done;
                    } });
                    Object.defineProperty(result, 'value', { get: function () {
                        trace += 'v';
                        if (done) throw 98;
                        done = true; return 2;
                    } });
                    return result;
                };
            } });
            Object.defineProperty(iterator, 'return', { get: function () { throw 97; } });
            return iterator;
        };
        function tail() { trace += 't'; return 3; }
        const value = (receiver[key])(plain(), ...spread, tail(),);
        const first = trace === 'kgpinsdvsdtm' && value === 123;
        const bad = 1, arrow = () => 2;
        trace = '';
        let failedCall = false, failedConstruct = false;
        try { bad(...spread, tail()); } catch (e) { failedCall = e instanceof TypeError; }
        const second = trace === 'insdvsdt' && failedCall;
        trace = '';
        try { new arrow(...spread, tail()); } catch (e) { failedConstruct = e instanceof TypeError; }
        const third = trace === 'insdvsdt' && failedConstruct;
        const intrinsic = new Array(...[3, 4]);
        function C(x, y) { this.sum = x + y; }
        const Bound = C.bind(null, 10);
        emit(new Uint8Array([first, second, third, intrinsic.length === 2 && intrinsic[0] === 3,
            new Bound(...[5]).sum === 15]));
    "#,
        &[1; 5],
    );
}

#[test]
fn abrupt_protocol_edges_never_lookup_return_but_enclosing_for_of_closes() {
    check(
        r#"
        'use strict';
        let returns = 0, tails = 0, calls = 0, wins = 0;
        function tail() { tails++; throw 91; }
        function target() { calls++; }
        function input(mode) {
            const iterable = {}, iterator = {};
            Object.defineProperty(iterator, 'return', { get: function () {
                returns++; throw 92;
            } });
            Object.defineProperty(iterable, Symbol.iterator, { get: function () {
                if (mode === 0) throw 7;
                if (mode === 1) return 1;
                return function () {
                    if (mode === 2) throw 7;
                    if (mode === 3) return 1;
                    return iterator;
                };
            } });
            Object.defineProperty(iterator, 'next', { get: function () {
                if (mode === 4) throw 7;
                if (mode === 5) return 1;
                return function () {
                    if (mode === 6) throw 7;
                    if (mode === 7) return 1;
                    const result = {};
                    Object.defineProperty(result, 'done', { get: function () {
                        if (mode === 8) throw 7;
                        return mode >= 10;
                    } });
                    Object.defineProperty(result, 'value', { get: function () {
                        if (mode === 9) throw 7;
                        throw 93;
                    } });
                    return result;
                };
            } });
            return iterable;
        }
        for (let i = 0; i < 11; i++) {
            const expected = i % 2 === 1 && i < 8;
            for (let form = 0; form < 3; form++) {
                try {
                    if (form === 0) target(...input(i), tail());
                    if (form === 1) new target(...input(i), tail());
                    if (form === 2) [...input(i), tail()];
                } catch (e) {
                    if (expected ? e instanceof TypeError : e === (i === 10 ? 91 : 7)) wins++;
                }
            }
        }
        let precedence = 0;
        const invalid = 1, nonconstructor = () => 0;
        try { invalid(...input(9), tail()); } catch (e) { if (e === 7) precedence++; }
        try { new nonconstructor(...input(9), tail()); } catch (e) { if (e === 7) precedence++; }
        const outer = {};
        let close = 0;
        outer[Symbol.iterator] = function () {
            return {
                next: function () { return { done: false, value: 0 }; },
                return: function () { close++; return {}; }
            };
        };
        let preserved = false;
        try { for (const x of outer) { [...input(9)]; } }
        catch (e) { preserved = e === 7; }
        let skipped = 0;
        const o = {};
        Object.defineProperty(o, 'bad', { get: function () { throw 6; } });
        try { o.bad(...(skipped++, input(0))); } catch (e) { if (e === 6) wins++; }
        emit(new Uint8Array([wins === 34, returns === 0, tails === 3, calls === 0,
            preserved && close === 1, skipped === 0 && precedence === 2]));
    "#,
        &[1; 6],
    );
}

#[test]
fn spread_distinguishes_elisions_input_holes_inherited_indices_and_unicode() {
    check(
        r#"
        'use strict';
        const array = [, ...[, undefined],,], trailing = [...[9],];
        const input = [, 2];
        const prototype = Object.create(Array.prototype);
        let hits = 0;
        Object.defineProperty(prototype, '0', { get: function () {
            if (this === input) hits++;
            return 7;
        }, set: function () { throw 91; } });
        Object.setPrototypeOf(input, prototype);
        const inherited = [...input];
        const unicode = [...'\uD83D\uDE00\uD800'];
        const entry = Object.getOwnPropertyDescriptor(array, '1');
        const empty = Object.getOwnPropertyDescriptor(array, '0');
        emit(new Uint8Array([
            array.length === 4 && Object.getOwnPropertyNames(array).join(',') === '1,2,length',
            empty === undefined && !(3 in array) && (1 in array) && (2 in array),
            entry.value === undefined && entry.writable && entry.enumerable && entry.configurable,
            trailing.length === 1 && trailing[0] === 9,
            hits === 1 && inherited.length === 2 && inherited[0] === 7 && inherited[1] === 2
                && Object.getPrototypeOf(inherited) === Array.prototype,
            unicode.length === 2 && unicode[0] === '\uD83D\uDE00' && unicode[1] === '\uD800'
        ]));
    "#,
        &[1; 6],
    );
}

fn bracket_resource(seed: &str, exact: &str, over: &str, check: &str, resource: &str) {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_spread_compartment(
        &mut group,
        1,
        &[Endowment {
            name: "emit".into(),
            tag: 14,
        }],
    )
    .unwrap();
    let profile = ScriptProfile::IterableSpread;
    for script in [seed, exact, over, check] {
        let artifact = compile_artifact_for_profile(script, profile).unwrap();
        install_for_profile(&mut group, 1, &artifact, profile).unwrap();
    }
    for script in [seed, exact] {
        assert!(matches!(
            run_delivery(&mut group, 1, script, BUDGET).unwrap(),
            DeliveryProgress::Quiescent { .. }
        ));
    }
    let stopped = run_delivery(&mut group, 1, over, BUDGET).unwrap();
    assert!(
        matches!(stopped, DeliveryProgress::ResourceExhausted { resource: name, .. } if name == resource),
        "{stopped:?}"
    );
    println!("resource bracket stopped at {stopped:?}");
    assert!(matches!(
        run_delivery(&mut group, 1, check, BUDGET).unwrap(),
        DeliveryProgress::Quiescent { .. }
    ));
    assert!(matches!(
        group.commit(
            NextHead {
                revision: "quota".into(),
                format_version: SPREAD_FORMAT.into(),
                consumer: Vec::new()
            },
            &[]
        ),
        Publication::Committed(_)
    ));
    let head = store.snapshot().unwrap().unwrap();
    let output = store.batch(&head, "quota").unwrap().unwrap_or_default();
    assert_eq!(output.len(), 1);
    assert_eq!(output[0].payload, [1]);
}

#[test]
fn exact_dense_entry_limit_and_first_extra_value_stop() {
    bracket_resource(
        "let source = []; source.length = 65536; source[65535] = 9; let result;",
        "result = [...source];",
        "emit(new Uint8Array([99])); result = [...source, undefined];",
        "emit(new Uint8Array([result.length === 65536 && (0 in result) && result[65535] === 9]));",
        "spread-entries",
    );
}

fn wide_source() -> String {
    let prefix = "x".repeat(32_736);
    let suffix = "x".repeat(32);
    format!(
        r#"
        const prefix = '{prefix}';
        const part = prefix + '{suffix}';
        const wide = part + part;
        const last = part + prefix;
        const source = [];
        for (let i = 0; i < 63; i++) source[i] = wide;
        source[63] = last;
        let result;
    "#
    )
}

#[test]
fn exact_array_builder_byte_limit_and_first_extra_value_stop() {
    let setup = wide_source();
    bracket_resource(
        &setup,
        "result = [...source];",
        "emit(new Uint8Array([99])); result = [...source, undefined];",
        "emit(new Uint8Array([result.length === 64 && result[0].length === 65536 && result[63].length === 65504]));",
        "spread-bytes",
    );
}

const SUSPEND_NESTED_FULL: &str = "
    let resolve, reject;
    const gate = new Promise(function (yes, no) { resolve = yes; reject = no; });
    async function task() {
        try { return [...source, [...source, [...[], ...await gate]]]; }
        catch (e) { emit(new Uint8Array([e === 23])); }
    }
    task();
";
const EXCEED_NESTED_LIMIT: &str = "emit(new Uint8Array([99])); resolve([undefined]);";
const REJECT_NESTED: &str = "reject(23);";

#[test]
fn nested_builders_reach_the_activation_byte_cap_before_rejection_cleanup() {
    bracket_resource(
        &wide_source(),
        SUSPEND_NESTED_FULL,
        EXCEED_NESTED_LIMIT,
        REJECT_NESTED,
        "spread-activation-bytes",
    );
}

#[test]
fn nested_builders_reach_the_activation_entry_cap_before_rejection_cleanup() {
    bracket_resource(
        "const source = []; source.length = 65536;",
        SUSPEND_NESTED_FULL,
        EXCEED_NESTED_LIMIT,
        REJECT_NESTED,
        "spread-activation-entries",
    );
}
