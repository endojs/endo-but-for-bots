//! Guest integration of native numeric globals and Number parser aliases.
#![forbid(unsafe_code)]
#![cfg(all(feature = "conformance-cli", not(target_arch = "wasm32")))]

use pigiron::{
    heap::Value,
    program_wire::{
        compile_artifact_for_profile, install_for_profile, resolve_for_profile, ScriptProfile,
    },
    store::{MemoryStore, NextHead, Publication, Store, StoreGroup},
    vm::{
        admit_guest_compartment, create_array_search_compartment,
        create_numeric_globals_compartment, evaluate, DeliveryProgress, Endowment, Evaluation,
    },
};

const PROFILE: ScriptProfile = ScriptProfile::NumericGlobals66;
const PRIOR: ScriptProfile = ScriptProfile::ArraySearch65;
const BUDGET: u64 = 100_000;
const SCHEDULE: &str = "pigiron-script-work-66";

fn install(group: &mut impl StoreGroup, source: &str) {
    let artifact = compile_artifact_for_profile(source, PROFILE)
        .unwrap_or_else(|error| panic!("compile {source}: {error:?}"));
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
    create_numeric_globals_compartment(&mut group, 1, &[]).unwrap();
    install(&mut group, source);
    complete(&mut group, source, BUDGET, Value::Bool(true));
}

fn publish(group: impl StoreGroup, revision: &str) {
    assert!(matches!(
        group.commit(
            NextHead {
                revision: revision.into(),
                format_version: "66".into(),
                consumer: vec![],
            },
            &[]
        ),
        Publication::Committed(_)
    ));
}

// check: NUMGLOBAL66-SHAPE-1
#[test]
fn canonical_frozen_shape_and_protection() {
    run(r#"
        'use strict';
        function typeError(action) {
            try { action(); } catch (error) { return error instanceof TypeError; }
            return false;
        }
        const names = ['isFinite', 'isNaN', 'parseFloat', 'parseInt'];
        const refs = [isFinite, isNaN, parseFloat, parseInt];
        const peer = new Compartment().globalThis;
        let touched = 0;
        const poison = { [Symbol.toPrimitive]() { touched++; throw 'poison'; } };
        const frozen = (d, value) => d.value === value && !d.writable
            && !d.enumerable && !d.configurable;
        for (let index = 0; index < names.length; index++) {
            const name = names[index];
            const ref = refs[index];
            if (globalThis[name] !== ref || peer[name] !== ref || peer === globalThis
                || !frozen(Object.getOwnPropertyDescriptor(globalThis, name), ref)
                || !frozen(Object.getOwnPropertyDescriptor(peer, name), ref)
                || !frozen(Object.getOwnPropertyDescriptor(ref, 'name'), name)
                || !frozen(Object.getOwnPropertyDescriptor(ref, 'length'), index === 3 ? 2 : 1)
                || !Object.isFrozen(ref)
                || Object.getPrototypeOf(ref) !== Object.getPrototypeOf(Object))
                throw name;
            if (!typeError(() => { new ref(poison); })
                || !typeError(() => { globalThis[name] = 0; })
                || !typeError(() => { delete globalThis[name]; })
                || !typeError(() => { Object.defineProperty(globalThis, name, { value: 0 }); })
                || !typeError(() => { new Compartment({ [name]: 0 }); }))
                throw 'protected';
        }
        const keys = Reflect.ownKeys(Number);
        const i = keys.indexOf('NEGATIVE_INFINITY');
        const local = function () { let parseInt = 7; return parseInt; };
        touched === 0 && local() === 7 && Number.isFinite !== isFinite && Number.isNaN !== isNaN
            && Number.parseFloat === parseFloat && Number.parseInt === parseInt
            && frozen(Object.getOwnPropertyDescriptor(Number, 'parseFloat'), parseFloat)
            && frozen(Object.getOwnPropertyDescriptor(Number, 'parseInt'), parseInt)
            && i >= 0 && keys[i + 1] === 'parseFloat'
            && keys[i + 2] === 'parseInt' && keys[i + 3] === 'POSITIVE_INFINITY';
    "#);
}

// check: NUMGLOBAL66-PREDICATE-1, NUMGLOBAL66-PARSE-1
#[test]
fn conversion_order_and_first_guest_completion() {
    run(r#"
        'use strict';
        function throws(action, accepts) {
            try { action(); } catch (error) { return accepts(error); }
            return false;
        }
        const isTypeError = error => error instanceof TypeError;
        const sentinel = {};
        const isSentinel = error => error === sentinel;
        let trace = '';
        const zero = { [Symbol.toPrimitive](hint) { trace += hint + ';'; return '0'; } };
        if (Number.isFinite(zero) || Number.isNaN(zero) || trace !== ''
            || !isFinite.call({}, zero, zero) || isNaN.call({}, zero, zero)
            || trace !== 'number;number;') throw 'predicate coercion';
        if (!(isNaN() && isNaN('0x') && !isNaN('0x10') && isFinite('0b10')
            && isFinite('0o10') && isFinite(null) && !isFinite('-Infinity')
            && isFinite('-0') && !isFinite('12x') && isFinite(' \t\n'))) throw 'whole number';
        for (const predicate of [isFinite, isNaN]) {
            if (!throws(() => predicate(Symbol()), isTypeError)
                || !throws(() => predicate(1n), isTypeError)) throw 'predicate type';
        }
        const input = { [Symbol.toPrimitive](hint) { trace += hint + ';'; return '\ufeff-0XfZ'; } };
        const radix = { [Symbol.toPrimitive](hint) { trace += hint + ';'; return 4294967312.75; } };
        trace = '';
        if (parseInt.call(zero, input, radix, zero) !== -15 || trace !== 'string;number;')
            throw 'exotic ordering';
        trace = '';
        if (!throws(() => parseInt({ toString() { throw sentinel; } }, radix), isSentinel)
            || trace !== '') throw 'first abrupt';
        if (!throws(() => parseInt('', { valueOf() { trace += 'radix;'; throw sentinel; } }), isSentinel)
            || trace !== 'radix;') throw 'empty still converts radix';
        trace = '';
        const stringHint = {
            toString: new Proxy(function () {}, { apply(target, receiver, args) {
                if (receiver !== stringHint || args.length !== 0) throw 'proxy receiver';
                trace += 'string;';
                return {};
            } }),
            valueOf() { trace += 'value;'; return '12x'; }
        };
        const numberHint = {
            valueOf() { trace += 'value;'; return {}; },
            toString() { trace += 'string;'; return '12'; }
        };
        if (parseFloat(stringHint, radix) !== 12 || !isFinite(numberHint)
            || trace !== 'string;value;value;string;') throw 'fallback ordering';
        const unusable = { valueOf() { return {}; }, toString() { return {}; } };
        if (!throws(() => parseFloat(unusable), isTypeError)
            || !throws(() => isFinite(unusable), isTypeError)
            || !throws(() => parseInt(Symbol()), isTypeError)
            || !throws(() => parseFloat(Symbol()), isTypeError)) throw 'conversion errors';
        const invalid = parseInt('2', 2);
        const omitted = parseFloat();
        invalid !== invalid && omitted !== omitted
            && parseInt(123n, 10) === 123 && parseInt('08', Infinity) === 8
            && parseInt('10', -4294967294) === 2 && parseFloat('1e+') === 1
            && 1 / parseFloat(-0) === Infinity && 1 / parseFloat('-0') === -Infinity
            && 1 / parseInt('-0') === -Infinity;
    "#);
}

// check: NUMGLOBAL66-TUPLE-1, NUMGLOBAL66-SHAPE-1
#[test]
fn grants_follow_profile_and_compartment() {
    const SIMPLE: &str = "'use strict'; 42;";
    const ABSENT: &str = "typeof isFinite === 'undefined' && typeof isNaN === 'undefined' && typeof parseFloat === 'undefined' && typeof parseInt === 'undefined' && Object.getOwnPropertyDescriptor(Number, 'parseInt') === undefined && Object.getOwnPropertyDescriptor(Number, 'parseFloat') === undefined;";
    const SETUP: &str = "var child = new Compartment({alias: parseInt}); var sibling = new Compartment({alias: parseInt}); true;";
    const BODY: &str = "alias === parseInt && alias === Number.parseInt && alias(\"10\", 8) === 8;";
    const INVOKE: &str = r#"
        let refused = false;
        try { sibling.evaluate('alias === parseInt && alias === Number.parseInt && alias("10", 8) === 8;'); }
        catch (error) { refused = error instanceof SyntaxError; }
        refused && child.evaluate('alias === parseInt && alias === Number.parseInt && alias("10", 8) === 8;');
    "#;
    let prior = compile_artifact_for_profile(SIMPLE, PRIOR).unwrap();
    let current = compile_artifact_for_profile(SIMPLE, PROFILE).unwrap();
    assert_eq!(
        &current.bytes()[..20],
        b"PIGIRON\0\x02\0\x42\0\x01\0\0\0\0\0\0\0"
    );
    // Independently calculated from the domain, profile, goal and UTF-16LE frame.
    for (artifact, expected) in [
        (
            &prior,
            "e728f597152111d52dfc653a0eb4ea503c49479d939d0d5719431f8d8300a466",
        ),
        (
            &current,
            "ce0cdcbc4d3f7c29dfe0f31344d8ef447d1d62a56358ac4892faf7af5959b6ba",
        ),
    ] {
        let actual: String = artifact.bytes()[24..56]
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        assert_eq!(actual, expected);
    }

    let old_store = MemoryStore::new();
    let mut old = old_store.begin(None).unwrap();
    create_array_search_compartment(&mut old, 1, &[]).unwrap();
    assert!(install_for_profile(&mut old, 1, &current, PRIOR).is_err());
    install_for_profile(&mut old, 1, &prior, PRIOR).unwrap();
    assert!(resolve_for_profile(&mut old, 1, SIMPLE, PROFILE).is_err());
    let absent = compile_artifact_for_profile(ABSENT, PRIOR).unwrap();
    install_for_profile(&mut old, 1, &absent, PRIOR).unwrap();
    let (_, absent_result) = evaluate(&mut old, 1, ABSENT, BUDGET).unwrap();
    assert!(
        matches!(
            absent_result,
            Some(Evaluation::Completed(Value::Bool(true)))
        ),
        "{absent_result:?}"
    );

    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_numeric_globals_compartment(&mut group, 1, &[]).unwrap();
    assert_eq!(group.checkpoint_format(), "66");
    assert!(install_for_profile(&mut group, 1, &prior, PROFILE).is_err());
    install_for_profile(&mut group, 1, &current, PROFILE).unwrap();
    assert!(resolve_for_profile(&mut group, 1, SIMPLE, PRIOR).is_err());
    complete(&mut group, SIMPLE, BUDGET, Value::Number(42.0));
    for source in [SETUP, INVOKE] {
        install(&mut group, source);
    }
    complete(&mut group, SETUP, BUDGET, Value::Bool(true));
    let foreign = compile_artifact_for_profile(BODY, PRIOR).unwrap();
    assert!(admit_guest_compartment(&mut group, 1, "child", &foreign).is_err());
    let exact = compile_artifact_for_profile(BODY, PROFILE).unwrap();
    admit_guest_compartment(&mut group, 1, "child", &exact).unwrap();
    complete(&mut group, INVOKE, BUDGET, Value::Bool(true));
}

const SAVE: &str = r#"
    const peer = new Compartment().globalThis;
    const saved = [peer.isFinite, peer.isNaN, peer.Number.parseFloat, peer.Number.parseInt];
    const captured = saved.map(ref => () => ref);
    const bound = [saved[0].bind(peer, '1'), saved[1].bind(peer, 'x'),
        saved[2].bind(peer, '-0'), saved[3].bind(peer, '0xff', 16)];
    true;
"#;
const CHECK_SAVED: &str = r#"
    const canonical = [isFinite, isNaN, parseFloat, parseInt];
    const names = ['isFinite', 'isNaN', 'parseFloat', 'parseInt'];
    for (let i = 0; i < canonical.length; i++) {
        if (saved[i] !== canonical[i] || captured[i]() !== canonical[i]
            || saved[i].name !== names[i] || peer[names[i]] !== canonical[i])
            throw names[i];
    }
    saved[2] === Number.parseFloat && saved[3] === Number.parseInt
        && bound[0]() && bound[1]() && 1 / bound[2]() === -Infinity && bound[3]() === 255;
"#;

fn save_aliases(store: &impl Store) {
    let mut group = store.begin(None).unwrap();
    create_numeric_globals_compartment(&mut group, 1, &[]).unwrap();
    for source in [SAVE, CHECK_SAVED] {
        install(&mut group, source);
    }
    complete(&mut group, SAVE, BUDGET, Value::Bool(true));
    publish(group, "saved");
}

// check: NUMGLOBAL66-STATE-1
#[test]
fn memory_reopen_preserves_all_aliases() {
    let store = MemoryStore::new();
    save_aliases(&store);
    let mut group = store.begin(Some("saved")).unwrap();
    complete(&mut group, CHECK_SAVED, BUDGET, Value::Bool(true));
}

#[cfg(feature = "native-sqlite")]
#[allow(dead_code)]
#[path = "support/cold.rs"]
mod cold;

#[cfg(feature = "native-sqlite")]
mod sqlite_aliases {
    use super::*;
    use pigiron::sqlite::SqliteStore;
    use std::process::Command;

    // check: NUMGLOBAL66-STATE-1
    #[test]
    fn fresh_process_reopens_all_aliases() {
        let fixture = cold::Fixture::new();
        let path = fixture.path();
        save_aliases(&SqliteStore::open(&path).unwrap());
        let result = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "sqlite_aliases::reopen_child", "--ignored"])
            .env("PIGIRON_NUMERIC_GLOBALS_DB", path)
            .output()
            .unwrap();
        let stdout = String::from_utf8_lossy(&result.stdout);
        assert!(
            result.status.success() && stdout.contains("1 passed"),
            "{stdout}\n{}",
            String::from_utf8_lossy(&result.stderr)
        );
    }

    // check: NUMGLOBAL66-STATE-1
    #[test]
    #[ignore = "subprocess entry for fresh_process_reopens_all_aliases"]
    fn reopen_child() {
        let path = std::env::var_os("PIGIRON_NUMERIC_GLOBALS_DB").unwrap();
        let store = SqliteStore::open(path).unwrap();
        let head = store.snapshot().unwrap().unwrap();
        assert_eq!(head.format_version, "66");
        assert_eq!(head.revision, "saved");
        let mut group = store.begin(Some("saved")).unwrap();
        complete(&mut group, CHECK_SAVED, BUDGET, Value::Bool(true));
    }
}

// check: NUMGLOBAL66-WORK-1
#[test]
fn borrowed_inputs_charge_scan_units_and_fixed_parser_work() {
    const SETUP: &str = "let input = ''; true;";
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_numeric_globals_compartment(&mut group, 1, &[]).unwrap();
    install(&mut group, SETUP);
    complete(&mut group, SETUP, BUDGET, Value::Bool(true));
    // Identifier lookup, Call and Script completion are held constant across input sizes.
    // Both results are finite once the input is nonempty.
    const INT: &str = "parseInt(input); 0;";
    const FLOAT: &str = "parseFloat(input); 0;";
    install(&mut group, INT);
    install(&mut group, FLOAT);
    let empty_int = complete(&mut group, INT, BUDGET, Value::Number(0.0));
    let empty_float = complete(&mut group, FLOAT, BUDGET, Value::Number(0.0));
    assert_eq!(empty_float - empty_int, 47);
    for (width, additional) in [(1, 1), (64, 1), (65, 2)] {
        let source = format!("input = '{}'; true;", "7".repeat(width));
        install(&mut group, &source);
        complete(&mut group, &source, BUDGET, Value::Bool(true));
        assert_eq!(
            complete(&mut group, INT, BUDGET, Value::Number(0.0)),
            empty_int + additional
        );
        assert_eq!(
            complete(&mut group, FLOAT, BUDGET, Value::Number(0.0)),
            empty_float + additional
        );
    }
}

// check: NUMGLOBAL66-WORK-1
#[test]
fn fuel_stop_discards_hooks_jobs_outputs_and_allows_exact_retry() {
    const SETUP: &str = "let effects = 0; let jobs = 0; const sentinel = {}; true;";
    const CAUGHT: &str = r#"
        let caught = false;
        try { parseInt({ toString() { effects++; throw sentinel; } }); }
        catch (error) { caught = error === sentinel; }
        caught && effects === 1;
    "#;
    const ACTION: &str = r#"
        let attempt = 0;
        try {
            attempt = parseInt({
                toString() {
                    effects++;
                    out(new Uint8Array([17]));
                    return '2f';
                }
            }, {
                valueOf() {
                    effects++;
                    out(new Uint8Array([23]));
                    Promise.resolve().then(() => { jobs++; out(new Uint8Array([29])); });
                    return 16;
                }
            });
        } catch (error) { throw 'native exhaustion reached guest catch'; }
        attempt === 47;
    "#;
    const RESET: &str = "effects === 0 && jobs === 0 && typeof attempt === 'undefined';";
    const SETTLED: &str = "effects === 2 && jobs === 1 && attempt === 47;";
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_numeric_globals_compartment(
        &mut group,
        1,
        &[Endowment {
            name: "out".into(),
            tag: 66,
        }],
    )
    .unwrap();
    for source in [SETUP, CAUGHT, ACTION, RESET, SETTLED] {
        install(&mut group, source);
    }
    complete(&mut group, SETUP, BUDGET, Value::Bool(true));
    publish(group, "initial");
    let mut probe = store.begin(Some("initial")).unwrap();
    complete(&mut probe, CAUGHT, BUDGET, Value::Bool(true));
    probe.discard().unwrap();
    let mut probe = store.begin(Some("initial")).unwrap();
    let exact = complete(&mut probe, ACTION, BUDGET, Value::Bool(true));
    complete(&mut probe, SETTLED, BUDGET, Value::Bool(true));
    probe.discard().unwrap();

    let mut group = store.begin(Some("initial")).unwrap();
    for grant in [exact / 2, exact - 1] {
        let (progress, result) = evaluate(&mut group, 1, ACTION, grant).unwrap();
        let DeliveryProgress::FuelExhausted { fuel } = progress else {
            panic!("grant {grant}: {progress:?}: {result:?}");
        };
        assert!(result.is_none());
        assert_eq!(fuel.schedule, SCHEDULE);
        complete(&mut group, RESET, BUDGET, Value::Bool(true));
    }
    assert_eq!(
        complete(&mut group, ACTION, exact, Value::Bool(true)),
        exact
    );
    complete(&mut group, SETTLED, BUDGET, Value::Bool(true));
    publish(group, "retried");
    let head = store.snapshot().unwrap().unwrap();
    let records = store.batch(&head, "retried").unwrap().unwrap();
    assert_eq!(records.len(), 3);
    for (record, expected) in records.iter().zip([17, 23, 29]) {
        assert_eq!(record.tag, 66);
        assert_eq!(record.payload, [expected]);
    }
}
