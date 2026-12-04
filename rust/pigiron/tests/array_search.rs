//! Native Script witnesses for Array search on ordinary Call and base SQLite.
// check: ARRSEARCH65-CALL-1, ARRSEARCH65-WORK-1, ARRSEARCH65-STATE-1
#![forbid(unsafe_code)]
#![cfg(all(feature = "conformance-cli", not(target_arch = "wasm32")))]

use pigiron::{
    heap::Value,
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    store::{MemoryStore, Store, StoreGroup},
    vm::{create_array_search_compartment, evaluate, DeliveryProgress, Evaluation},
};

const PROFILE: ScriptProfile = ScriptProfile::ArraySearch65;
const BUDGET: u64 = 100_000;
const SCHEDULE: &str = "pigiron-script-work-65";

fn install(group: &mut impl StoreGroup, source: &str) {
    let artifact = compile_artifact_for_profile(source, PROFILE).unwrap();
    install_for_profile(group, 1, &artifact, PROFILE).unwrap();
}

fn complete(group: &mut impl StoreGroup, source: &str, grant: u64, expected: Value) -> u64 {
    let (progress, result) = evaluate(group, 1, source, grant).unwrap();
    let DeliveryProgress::Quiescent { fuel } = progress else {
        panic!("{progress:?}: {result:?}\n{source}");
    };
    assert!(
        matches!(result, Some(Evaluation::Completed(ref value)) if *value == expected),
        "expected {expected:?}, got {result:?}\n{source}"
    );
    assert_eq!(fuel.schedule, SCHEDULE);
    assert_eq!(fuel.initial, grant);
    assert_eq!(fuel.consumed + fuel.remaining, grant);
    fuel.consumed
}

fn run(source: &str) {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_array_search_compartment(&mut group, 1, &[]).unwrap();
    install(&mut group, source);
    complete(&mut group, source, BUDGET, Value::Bool(true));
}

#[test]
fn equality_holes_and_primitive_receivers() {
    run(r#"
        'use strict';
        const a = Array.prototype;
        const needle = {valueOf() { throw 'must not coerce'; }};
        const f = function () {};
        const symbol = Symbol('same');
        const all = [, undefined, NaN, -0, needle, {}, f, symbol, 2n, '\uD800'];
        if (all.indexOf(undefined) !== 1 || all.lastIndexOf(undefined) !== 1
            || !all.includes(undefined) || ![,].includes(undefined)
            || [,].indexOf(undefined) !== -1 || [,].lastIndexOf(undefined) !== -1
            || all.indexOf(NaN) !== -1 || all.lastIndexOf(NaN) !== -1
            || !all.includes(NaN) || !all.includes(0) || all.indexOf(+0) !== 3
            || all.lastIndexOf(+0) !== 3 || all.indexOf(needle) !== 4
            || all.includes({}) || !all.includes(needle) || all.indexOf(f) !== 6
            || all.lastIndexOf(symbol) !== 7 || all.includes(Symbol('same'))
            || all.indexOf(2n) !== 8 || all.lastIndexOf(2n) !== 8 || !all.includes(2n)
            || all.includes(2) || all.indexOf('\uD800') !== 9 || all.includes('\uDC00')) {
            throw 'equality or holes';
        }
        const proto = Object.create(null);
        Object.defineProperty(proto, '1', {value: undefined});
        const receiver = Object.create(proto);
        receiver.length = 3;
        receiver[2] = undefined;
        if (Reflect.apply(a.indexOf, receiver, []) !== 1
            || Reflect.apply(a.lastIndexOf, receiver, []) !== 2
            || !Reflect.apply(a.includes, receiver, [])) throw 'inheritance';
        const sentinel = {};
        Object.defineProperty(proto, '0', {get() {
            if (this !== receiver) throw 'wrong receiver';
            throw sentinel;
        }});
        for (const method of [a.includes, a.indexOf, a.lastIndexOf]) {
            let caught = false;
            try { Reflect.apply(method, receiver, [undefined, 0]); }
            catch (error) { caught = error === sentinel; }
            if (!caught) throw 'inherited getter failure';
        }
        Reflect.apply(a.indexOf, 'a\uD83D\uDE00', ['\uDE00']) === 2
            && Reflect.apply(a.lastIndexOf, 'a\uD83D\uDE00', ['\uD83D']) === 1
            && !Reflect.apply(a.includes, 42, [undefined])
            && Reflect.apply(a.indexOf, false, [false]) === -1
            && Reflect.apply(a.lastIndexOf, new String('ab'), ['b']) === 1
            && (function () { return Reflect.apply(a.indexOf, arguments, [7]); })(0, 7) === 1
            && Reflect.apply(a.indexOf, new Uint8Array([0, 7]), [7]) === 1;
    "#);
}

#[test]
fn captures_length_before_number_hint_and_applies_directional_starts() {
    run(r#"
        'use strict';
        const a = [7, 0, 7];
        if (a.lastIndexOf(7) !== 2 || a.lastIndexOf(7, undefined) !== 0)
            throw 'omission';
        const starts = [NaN, -0, Infinity, -Infinity, Number.MAX_VALUE,
            -Number.MAX_VALUE, -1.8, -0.8, 3, 2, -3, -4];
        const forward = [0, 0, -1, 0, -1, 0, 2, 0, -1, 2, 0, 0];
        const backward = [0, 0, 2, -1, 2, -1, 2, 0, 2, 2, 0, -1];
        for (let i = 0; i < starts.length; i++) {
            if (a.indexOf(7, starts[i]) !== forward[i]
                || a.lastIndexOf(7, starts[i]) !== backward[i]
                || a.includes(7, starts[i]) !== (forward[i] >= 0)) throw i;
        }
        const sentinel = {};
        let log = '';
        let length = '3.9';
        const receiver = {
            get length() {
                log += 'L';
                return { valueOf() { log += 'N'; return length; } };
            },
            get 0() { log += '0'; return 0; },
            get 1() { log += '1'; return 0; },
            get 2() { log += '2'; return 7; },
            get 3() { throw 'fractional length must truncate'; }
        };
        const start = {
            [Symbol.toPrimitive](hint) { log += hint; length = 0; return 1; }
        };
        const indexOf = Array.prototype.indexOf;
        const call = (object, args) => Reflect.apply(indexOf, object, args);
        const poison = {valueOf() { throw sentinel; }};
        if (call(receiver, [7, start, poison]) !== 2 || log !== 'LNnumber12')
            throw log;
        log = '';
        if (call(receiver, [7, poison]) !== -1 || log !== 'LN') throw log;
        for (const invalid of [Symbol(), 1n, {valueOf() { return 1n; }}]) {
            let caught = false;
            try { call({length: invalid, get 0() { throw sentinel; }}, [7, poison]); }
            catch (error) { caught = error instanceof TypeError; }
            if (!caught) throw 'bad length';
            caught = false;
            try { call({length: 1, get 0() { throw sentinel; }}, [7, invalid]); }
            catch (error) { caught = error instanceof TypeError; }
            if (!caught) throw 'bad start';
        }
        length = 3;
        log = '';
        let caught = false;
        try { call(receiver, [7, poison]); } catch (error) { caught = error === sentinel; }
        if (!caught || log !== 'LN') throw log;
        for (const object of [null, undefined]) {
            caught = false;
            try { call(object, []); } catch (error) { caught = error instanceof TypeError; }
            if (!caught) throw 'bad receiver';
        }
        call({length: -1}, [7, poison]) === -1
            && call({length: NaN}, [7, poison]) === -1
            && call({length: undefined}, [7, poison]) === -1;
    "#);
}

#[test]
fn live_proxy_visits_preserve_order_and_first_failure() {
    run(r#"
        'use strict';
        const a = Array.prototype;
        let log = '';
        const target = {length: 3, 0: 7, 1: 7, 2: 9};
        let receiver;
        const handler = {
            get(t, key, r) {
                if (r !== receiver) throw 'wrong receiver';
                log += 'g' + key + ';';
                return Reflect.get(t, key, r);
            },
            has(t, key) {
                log += 'h' + key + ';';
                if (key === '0') delete t[0];
                if (key === '1') return false;
                return true;
            }
        };
        const proxy = new Proxy(target, handler);
        receiver = proxy;
        const start = {valueOf() { log += 'n;'; return 0; }};
        if (Reflect.apply(a.indexOf, receiver, [9, start]) !== 2
            || log !== 'glength;n;h0;g0;h1;h2;g2;') throw log;
        log = '';
        receiver = Object.create(proxy);
        if (Reflect.apply(a.lastIndexOf, receiver, [undefined]) !== 0
            || log !== 'glength;h2;g2;h1;h0;g0;') throw log;
        log = '';
        if (!Reflect.apply(a.includes, receiver, [7])
            || log !== 'glength;g0;g1;') throw log;

        const sentinel = {};
        const fixed = Object.defineProperty({length: 2}, '0', {value: 7});
        const firstHasError = new Proxy(fixed, {
            has() { log += 'H'; throw sentinel; },
            get(t, key) { log += key; return t[key]; }
        });
        const firstGetError = new Proxy(fixed, {
            has() { log += 'H'; return true; },
            get(t, key) { log += key; if (key === '0') throw sentinel; return t[key]; }
        });
        const revoked = Proxy.revocable({length: 1, 0: 7}, {
            has() { log += 'R'; revoked.revoke(); return true; }
        });
        const hiddenFixed = new Proxy(fixed, {has() { log += 'F'; return false; }});
        const wrongFixed = new Proxy(fixed, {
            get(t, key) { log += key; return key === '0' ? 8 : t[key]; }
        });
        const probes = [
            [a.indexOf, firstHasError, 'lengthH', sentinel],
            [a.indexOf, firstGetError, 'lengthH0', sentinel],
            [a.indexOf, revoked.proxy, 'R', undefined],
            [a.indexOf, hiddenFixed, 'F', undefined],
            [a.includes, wrongFixed, 'length0', undefined]
        ];
        for (const probe of probes) {
            log = '';
            let caught = false;
            try { Reflect.apply(probe[0], probe[1], [7]); }
            catch (error) {
                caught = probe[3] === undefined ? error instanceof TypeError : error === probe[3];
            }
            if (!caught || log !== probe[2]) throw log;
        }
        true;
    "#);
}

#[test]
fn terminal_integer_indexed_misses_and_maximum_safe_length() {
    run(r#"
        'use strict';
        const a = Array.prototype;
        const higher = {1: 8};
        const bytes = new Uint8Array([7]);
        Object.setPrototypeOf(bytes, higher);
        const receiver = Object.create(bytes);
        receiver.length = 2;
        const forward = a.indexOf.bind(receiver);
        const backward = a.lastIndexOf.bind(receiver);
        const includes = a.includes.bind(receiver);
        if (forward(7, 0) !== 0 || forward(8, 1) !== -1
            || forward(undefined, 1) !== -1 || backward(8, 1) !== -1
            || backward(undefined, 1) !== -1 || !includes(undefined, 1)) throw 'typed miss';
        const high = 9007199254740990;
        const low = 4294967296;
        const target = Object.create(null);
        target.length = high + 1;
        target[low] = 'low';
        target[high] = 'high';
        const search = a.indexOf.bind(target);
        const last = a.lastIndexOf.bind(target);
        if (search('low', low) !== low || search('high', high) !== high
            || last('high') !== high || last('high', Infinity) !== high
            || last('high', -1) !== high) throw 'wide bounds';
        const inaccessible = new Proxy({length: high + 1}, {
            has() { throw 'no visited key'; }, get(t, k) {
                if (k !== 'length') throw 'no visited key';
                return t[k];
            }
        });
        if (Reflect.apply(a.indexOf, inaccessible, [7, high + 1]) !== -1
            || Reflect.apply(a.lastIndexOf, inaccessible, [7, -high - 2]) !== -1)
            throw 'empty range';
        target.length = Infinity;
        if (last('high') !== high) throw 'infinite length';
        target.length = 9007199254740994;
        last('high') === high;
    "#);
}

#[test]
fn canonical_shape_is_own_frozen_and_nonconstructible() {
    run(r#"
        'use strict';
        const a = Array.prototype;
        const names = ['includes', 'indexOf', 'lastIndexOf'];
        const ordered = Reflect.ownKeys(a);
        const expected = ['length', 'constructor', 'entries', 'every', 'filter', 'forEach',
            'includes', 'indexOf', 'join', 'keys', 'lastIndexOf', 'map', 'pop', 'push', 'reduce',
            'reduceRight', 'some', 'toString', 'values', Symbol.iterator];
        if (ordered.length !== expected.length) throw 'key count';
        for (let i = 0; i < ordered.length; i++) {
            if (ordered[i] !== expected[i]) throw i;
        }
        for (const name of names) {
            const d = Object.getOwnPropertyDescriptor(a, name);
            const method = a[name];
            if (d.value !== method || d.writable || d.enumerable || d.configurable
                || method.name !== name || method.length !== 1
                || Reflect.getPrototypeOf(method) !== Reflect.getPrototypeOf(function () {})
                || Object.getOwnPropertyDescriptor(Uint8Array.prototype, name)
                || Object.getOwnPropertyDescriptor(Reflect.getPrototypeOf(Uint8Array.prototype), name))
                throw name;
            let caught = false;
            try { new method(); } catch (error) { caught = error instanceof TypeError; }
            if (!caught) throw 'constructor';
        }
        const bound = a.indexOf.bind({length: 2, 0: 7, 1: 7}, 7);
        bound(1) === 1 && a.includes !== a.lastIndexOf;
    "#);
}

#[test]
fn profile_exact_artifact_admission_keeps_retained_regexp_work() {
    use pigiron::{
        program_wire::{ProgramError, WireError},
        vm::create_regexp_modifiers_compartment,
    };
    const PREVIOUS: ScriptProfile = ScriptProfile::RegExpModifiers64;
    const SOURCE: &str = "'use strict'; [7, 0, 7].map(x => x + 1)[2] === 8;";
    const REGEXP: &str = "/(?i:a)(?-i:b)/.test('Ab');";
    const ABSENT: &str = r#"
        const descriptors = Object.getOwnPropertyDescriptors(Array.prototype);
        descriptors.includes === undefined && descriptors.indexOf === undefined
            && descriptors.lastIndexOf === undefined;
    "#;

    let previous = compile_artifact_for_profile(SOURCE, PREVIOUS).unwrap();
    let current = compile_artifact_for_profile(SOURCE, PROFILE).unwrap();
    assert_eq!(
        &previous.bytes()[8..20],
        &[2, 0, 64, 0, 1, 0, 0, 0, 0, 0, 0, 0]
    );
    assert_eq!(
        &current.bytes()[8..20],
        &[2, 0, 65, 0, 1, 0, 0, 0, 0, 0, 0, 0]
    );
    // Hash the specified UTF-16LE source frame independently of the artifact compiler.
    let hash = |bytes: &[u8]| {
        bytes
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>()
    };
    assert_eq!(
        hash(&previous.bytes()[24..56]),
        "dcf8acb34dd337019b30c6557d13ba7b02e9a6632131b36741d49a0c95213860"
    );
    assert_eq!(
        hash(&current.bytes()[24..56]),
        "eb3e32998b1a1f051d0b16186ef0fbd9da7a99c57b5dce554280bf1d514ba4c8"
    );

    let mut work = Vec::new();
    for (profile, own, foreign, format, schedule) in [
        (
            PREVIOUS,
            &previous,
            &current,
            "64",
            "pigiron-script-work-64",
        ),
        (PROFILE, &current, &previous, "65", SCHEDULE),
    ] {
        let store = MemoryStore::new();
        let mut group = store.begin(None).unwrap();
        if profile == PREVIOUS {
            create_regexp_modifiers_compartment(&mut group, 1, &[]).unwrap();
        } else {
            create_array_search_compartment(&mut group, 1, &[]).unwrap();
        }
        assert_eq!(group.checkpoint_format(), format);
        assert!(matches!(
            install_for_profile(&mut group, 1, foreign, profile),
            Err(ProgramError::Wire(WireError::Incompatible))
        ));
        install_for_profile(&mut group, 1, own, profile).unwrap();
        for source in [SOURCE, REGEXP, ABSENT] {
            if source == ABSENT && profile == PROFILE {
                continue;
            }
            let artifact = compile_artifact_for_profile(source, profile).unwrap();
            install_for_profile(&mut group, 1, &artifact, profile).unwrap();
            let (progress, result) = evaluate(&mut group, 1, source, BUDGET).unwrap();
            let DeliveryProgress::Quiescent { fuel } = progress else {
                panic!("{progress:?}: {result:?}");
            };
            assert!(
                matches!(result, Some(Evaluation::Completed(Value::Bool(true)))),
                "{source}: {result:?}"
            );
            assert_eq!(fuel.schedule, schedule);
            if source == REGEXP {
                work.push(fuel.consumed);
            }
        }
    }
    assert_eq!(work[0], work[1]);
}

#[cfg(feature = "native-sqlite")]
#[allow(dead_code)]
#[path = "support/cold.rs"]
mod cold;

#[cfg(feature = "native-sqlite")]
mod sqlite_witnesses {
    use super::*;
    use pigiron::{
        heap::ObjectId,
        sqlite::SqliteStore,
        store::{NextHead, PointKey, Publication, Space},
        vm::Endowment,
    };
    use std::{path::Path, process::Command};

    const TAG: u32 = 65;
    const SAVE: &str = r#"
        const peer = new Compartment().globalThis;
        const a = peer.Array.prototype;
        let effects = 0;
        let jobs = 0;
        const sentinel = {};
        const target = {
            length: 3,
            0: 0,
            get 1() {
                effects++;
                out(new Uint8Array([17]));
                Promise.resolve().then(() => { jobs++; out(new Uint8Array([23])); });
                return 7;
            },
            get 2() { throw 'later getter'; }
        };
        const hidden = Object.defineProperty({}, 'methods', {
            value: [a.includes, a.indexOf, a.lastIndexOf]
        });
        globalThis.savedSearch = a.indexOf;
        const bound = a.lastIndexOf.bind(target, 7, 1);
        const captured = ((method) => () => method)(a.includes);
        const bomb = {length: 2, get 0() { effects++; throw sentinel; },
            get 1() { throw 'later getter'; }};
        true;
    "#;
    const REPLAY: &str = r#"
        'use strict';
        if (effects !== 0 || jobs !== 0) throw 'unsettled checkpoint';
        const fresh = Array.prototype;
        if (hidden.methods[0] !== fresh.includes || captured() !== fresh.includes
            || hidden.methods[1] !== fresh.indexOf || savedSearch !== fresh.indexOf
            || hidden.methods[2] !== fresh.lastIndexOf) throw 'canonical identity';
        let caught = false;
        try { Reflect.apply(savedSearch, bomb, [7]); } catch (error) { caught = error === sentinel; }
        if (!caught || effects !== 1) throw 'caught prefix';
        if (!captured().call(target, 7) || Reflect.apply(savedSearch, target, [7]) !== 1
            || bound() !== 1 || effects !== 4) throw 'saved methods';
        true;
    "#;
    const RESET: &str = "effects === 0 && jobs === 0;";
    const SETTLED: &str = "effects === 4 && jobs === 3;";

    fn stop(group: &mut impl StoreGroup, source: &str, grant: u64) {
        let (progress, result) = evaluate(group, 1, source, grant).unwrap();
        let DeliveryProgress::FuelExhausted { fuel } = progress else {
            panic!("grant {grant}: {progress:?}: {result:?}");
        };
        assert!(result.is_none());
        assert_eq!(fuel.schedule, SCHEDULE);
        assert_eq!(fuel.initial, grant);
        assert_eq!(fuel.consumed + fuel.remaining, grant);
    }

    fn publish(group: impl StoreGroup, revision: &str) {
        assert!(matches!(
            group.commit(
                NextHead {
                    revision: revision.into(),
                    format_version: "65".into(),
                    consumer: vec![],
                },
                &[]
            ),
            Publication::Committed(_)
        ));
    }

    fn child(path: &Path, phase: &str, expected: &str) -> String {
        let output = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "sqlite_witnesses::search_checkpoint_child",
                "--ignored",
                "--nocapture",
            ])
            .env("PIGIRON_SEARCH_DB", path)
            .env("PIGIRON_SEARCH_PHASE", phase)
            .env("PIGIRON_SEARCH_EXACT", expected)
            .output()
            .unwrap();
        let stdout = String::from_utf8(output.stdout).unwrap();
        assert!(
            output.status.success(),
            "{phase}:\n{stdout}\n{}",
            String::from_utf8_lossy(&output.stderr)
        );
        stdout
    }

    #[test]
    fn saved_search_aliases_and_failed_outputs_across_process_reopen() {
        let fixture = cold::Fixture::new();
        let path = fixture.path();
        let provisioned = child(&path, "provision", "");
        let exact = provisioned
            .lines()
            .find_map(|line| line.strip_prefix("search fuel: "))
            .unwrap();
        child(&path, "rollback", exact);
        child(&path, "retry", exact);
        child(&path, "settled", exact);
    }

    #[test]
    #[ignore = "subprocess entry for saved_search_aliases_and_failed_outputs_across_process_reopen"]
    fn search_checkpoint_child() {
        let path = std::env::var_os("PIGIRON_SEARCH_DB").unwrap();
        let phase = std::env::var("PIGIRON_SEARCH_PHASE").unwrap();
        let store = SqliteStore::open(Path::new(&path)).unwrap();
        if phase == "provision" {
            let mut group = store.begin(None).unwrap();
            create_array_search_compartment(
                &mut group,
                1,
                &[Endowment {
                    name: "out".into(),
                    tag: TAG,
                }],
            )
            .unwrap();
            for source in [SAVE, REPLAY, RESET, SETTLED] {
                install(&mut group, source);
            }
            complete(&mut group, SAVE, BUDGET, Value::Bool(true));
            publish(group, "saved");
            let mut probe = store.begin(Some("saved")).unwrap();
            let exact = complete(&mut probe, REPLAY, BUDGET, Value::Bool(true));
            complete(&mut probe, SETTLED, BUDGET, Value::Bool(true));
            probe.discard().unwrap();
            println!("search fuel: {exact}");
            return;
        }
        let exact = std::env::var("PIGIRON_SEARCH_EXACT")
            .unwrap()
            .parse::<u64>()
            .unwrap();
        let head = store.snapshot().unwrap().unwrap();
        assert_eq!(head.format_version, "65");
        let mut group = store.begin(Some(&head.revision)).unwrap();
        match phase.as_str() {
            "rollback" => {
                assert_eq!(head.revision, "saved");
                stop(&mut group, REPLAY, exact - 1);
                complete(&mut group, RESET, BUDGET, Value::Bool(true));
                publish(group, "rolled-back");
            }
            "retry" => {
                assert_eq!(head.revision, "rolled-back");
                assert!(store.batch(&head, "rolled-back").unwrap().is_none());
                assert_eq!(
                    complete(&mut group, REPLAY, exact, Value::Bool(true)),
                    exact
                );
                publish(group, "replayed");
            }
            "settled" => {
                assert_eq!(head.revision, "replayed");
                let output = store.batch(&head, "replayed").unwrap().unwrap();
                assert_eq!(output.len(), 6);
                for (ordinal, record) in output.iter().enumerate() {
                    assert_eq!(record.ordinal, ordinal as u64);
                    assert_eq!(record.tag, TAG);
                    assert_eq!(record.payload, [if ordinal < 3 { 17 } else { 23 }]);
                }
                complete(&mut group, SETTLED, BUDGET, Value::Bool(true));
            }
            _ => panic!("unexpected phase {phase}"),
        }
    }

    #[test]
    fn sparse_search_debits_each_live_index_and_reads_only_the_prefix() {
        const SAVE_SPARSE: &str = r#"
            let first = 9007199254740988;
            const subject = Object.create(null);
            subject.length = 9007199254740991;
            subject[9007199254740990] = 7;
            const method = Array.prototype.indexOf.bind(subject);
            subject;
        "#;
        const SEARCH: &str = "method(7, first);";
        const START_LAST: &str = "first = 9007199254740990;";
        const START_OUTSIDE: &str = "first = 9007199254740991;";
        let fixture = cold::Fixture::new();
        let store = SqliteStore::open(&fixture.path()).unwrap();
        let mut group = store.begin(None).unwrap();
        create_array_search_compartment(&mut group, 1, &[]).unwrap();
        for source in [SAVE_SPARSE, SEARCH, START_LAST, START_OUTSIDE] {
            install(&mut group, source);
        }
        let (_, Some(Evaluation::Completed(Value::Object(subject)))) =
            evaluate(&mut group, 1, SAVE_SPARSE, BUDGET).unwrap()
        else {
            panic!("sparse fixture did not return an object");
        };
        publish(group, "sparse");
        let hit = Value::Number(9007199254740990.0);
        let mut group = cold::Observed::new(store.begin(Some("sparse")).unwrap());
        let full = complete(&mut group, SEARCH, BUDGET, hit.clone());
        let reads = group.trace.reads.clone();
        group.discard().unwrap();

        // The inherited Script completion takes two credits after Call returns.
        // Walk the eight candidate boundaries from immediately before the first
        // key debit through immediately after the comparison debit.
        let before_first_key = full - 7 - 2;
        for (spent, expected_reads) in [0, 1, 1, 2, 2, 3, 4, 4].into_iter().enumerate() {
            let mut stopped = cold::Observed::new(store.begin(Some("sparse")).unwrap());
            stop(&mut stopped, SEARCH, before_first_key + spent as u64);
            let first_key = cold::index_name(9007199254740988);
            let last_key = cold::index_name(9007199254740990);
            let indexes = stopped.trace.reads.iter().filter(|(point, _)| {
                let key = point.key.as_slice();
                point.space == Space::Heap
                    && matches!(key.first(), Some(2 | 22))
                    && key.get(1..9) == Some(subject.to_bytes().as_slice())
                    && key[9..] >= first_key[..]
                    && key[9..] <= last_key[..]
            });
            assert_eq!(
                indexes.count(),
                expected_reads,
                "candidate credits spent: {spent}"
            );
            stopped.discard().unwrap();
        }
        let mut retry = store.begin(Some("sparse")).unwrap();
        stop(&mut retry, SEARCH, full - 1);
        assert_eq!(complete(&mut retry, SEARCH, full, hit.clone()), full);
        retry.discard().unwrap();

        let mut group = store.begin(Some("sparse")).unwrap();
        complete(&mut group, START_LAST, BUDGET, hit.clone());
        publish(group, "last");
        let mut group = cold::Observed::new(store.begin(Some("last")).unwrap());
        let direct = complete(&mut group, SEARCH, BUDGET, hit.clone());
        assert_eq!(full - direct, 2 * 2, "two absent index visits");
        group.discard().unwrap();

        let mut group = store.begin(Some("last")).unwrap();
        complete(
            &mut group,
            START_OUTSIDE,
            BUDGET,
            Value::Number(9007199254740991.0),
        );
        publish(group, "outside");
        let mut group = cold::Observed::new(store.begin(Some("outside")).unwrap());
        let outside = complete(&mut group, SEARCH, BUDGET, Value::Number(-1.0));
        assert_eq!(direct - outside, 3, "key, Get and compare for an own hit");
        let reads_outside = &group.trace.reads;
        let indexed_read = |tag, id: ObjectId, index: u64| PointKey {
            space: Space::Heap,
            key: cold::heap_key(tag, id, &cold::index_name(index)),
        };
        let presence = |index| indexed_read(22, subject, index);
        let value = |index| indexed_read(2, subject, index);
        let first = 9007199254740988;
        let last = 9007199254740990;
        let expected = [
            (presence(first), None),
            (presence(first + 1), None),
            (presence(last), Some(1)),
            (value(last), Some(9)),
        ];
        let keys: Vec<_> = (first..=last)
            .flat_map(|index| [presence(index), value(index)])
            .collect();
        let indexed = |(point, _): &&(PointKey, Option<usize>)| keys.contains(point);
        assert_eq!(
            reads.iter().filter(indexed).cloned().collect::<Vec<_>>(),
            expected
        );
        assert_eq!(reads_outside.iter().filter(indexed).count(), 0);
        group.discard().unwrap();
    }
}

#[test]
fn equality_width_costs_use_shorter_string_and_both_bigint_payloads() {
    const SEARCH: &str = "search(needle);";
    const EMPTY: &str = "target.length = 0;";
    let cost = |candidate: &str, needle: &str| {
        let store = MemoryStore::new();
        let mut group = store.begin(None).unwrap();
        create_array_search_compartment(&mut group, 1, &[]).unwrap();
        let setup = format!(
            "const target = {{__proto__: null, length: 1, 0: {candidate}}};\n\
             const search = Array.prototype.includes.bind(target);\n\
             const needle = {needle};\ntrue;"
        );
        for source in [&setup, SEARCH, EMPTY] {
            install(&mut group, source);
        }
        complete(&mut group, &setup, BUDGET, Value::Bool(true));
        let hit_cost = complete(&mut group, SEARCH, BUDGET, Value::Bool(false));
        complete(&mut group, EMPTY, BUDGET, Value::Number(0.0));
        let empty_cost = complete(&mut group, SEARCH, BUDGET, Value::Bool(false));
        hit_cost - empty_cost
    };
    // An empty-receiver control cancels retained argument ingress for each width.
    // The searched receiver holds a fixed value throughout each set.
    let candidate = format!("'{}'", "a".repeat(65));
    let baseline = cost(&candidate, "''");
    for (width, equality) in [(1, 1), (64, 1), (65, 2), (66, 2)] {
        let needle = format!("'{}'", "b".repeat(width));
        assert_eq!(cost(&candidate, &needle) - baseline, equality, "{width}");
    }
    let baseline = cost("0x100000000n", "1n");
    for (needle, extra_bytes) in [("0xffn", 0), ("0x100n", 1), ("0x10000n", 2)] {
        assert_eq!(
            cost("0x100000000n", needle) - baseline,
            extra_bytes,
            "{needle}"
        );
    }
}

#[test]
fn reentrant_getter_changes_the_live_graph_in_both_directions() {
    run(r#"
        'use strict';
        const a = Array.prototype;
        for (const direction of [1, -1]) {
            const start = direction === 1 ? 0 : 2;
            const end = direction === 1 ? 2 : 0;
            const proto = {};
            const replacement = {
                get 1() {
                    if (this !== receiver) throw 'replacement receiver';
                    log += 'm';
                    return 7;
                }
            };
            const receiver = Object.create(proto);
            receiver.length = 3;
            receiver[1] = 7;
            receiver[end] = 7;
            let log = '';
            Object.defineProperty(proto, start, {get() {
                if (this !== receiver) throw 'first receiver';
                log += 'a';
                receiver.length = 1;
                delete receiver[1];
                receiver[end] = 9;
                Object.setPrototypeOf(receiver, replacement);
                if (Reflect.apply(a.includes, receiver, [9]) !== (direction === -1))
                    throw 'nested length';
                receiver.length = 3;
                return 0;
            }});
            const method = direction === 1 ? a.indexOf : a.lastIndexOf;
            if (Reflect.apply(method, receiver, [7]) !== 1 || log !== 'am') throw log;
        }
        true;
    "#);
}
