//! Native Script witnesses for Array and Uint8Array string methods.
#![cfg(feature = "conformance-cli")]

use pigiron::{
    heap::Value,
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    store::{MemoryStore, NextHead, Publication, Store, StoreGroup},
    vm::{
        create_array_prototype_to_string_compartment, evaluate, DeliveryProgress, Endowment,
        Evaluation,
    },
};

const PROFILE: ScriptProfile = ScriptProfile::ArrayPrototypeToString56;
const GRANT: u64 = 200_000_000;

#[cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]
#[allow(dead_code)]
#[path = "support/cold.rs"]
mod cold;

fn install(group: &mut impl StoreGroup, sources: &[&str]) {
    for source in sources {
        let artifact = compile_artifact_for_profile(source, PROFILE)
            .unwrap_or_else(|error| panic!("{error:?}: {source}"));
        install_for_profile(group, 1, &artifact, PROFILE).unwrap();
    }
}

fn completed(group: &mut impl StoreGroup, source: &str, fuel: u64) -> (u64, Value) {
    match evaluate(group, 1, source, fuel).unwrap() {
        (DeliveryProgress::Quiescent { fuel }, Some(Evaluation::Completed(value))) => {
            assert_eq!(fuel.schedule, PROFILE.schedule());
            (fuel.consumed, value)
        }
        result => panic!("{result:?} at {fuel}: {source}"),
    }
}

fn check(source: &str) {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_array_prototype_to_string_compartment(&mut group, 1, &[]).unwrap();
    install(&mut group, &[source]);
    assert_eq!(completed(&mut group, source, GRANT).1, Value::Bool(true));
}

// req: ARRSTR-ARRAY-1, ARRSTR-TURN-1
#[test]
fn array_string_method_calls_one_join_with_the_original_receiver() {
    check(
        r#"
        'use strict';
        const method = Array.prototype.toString;
        const fallback = Object.prototype.toString;
        const marker = {};
        const getFailure = {}, callFailure = {}, tagFailure = {};
        let trace = '';
        const proto = {
            get join() {
                if (this !== object) throw 1;
                trace += 'G';
                return function () {
                    if (this !== object || arguments.length !== 0) throw 2;
                    trace += 'C';
                    return marker;
                };
            },
        };
        const object = Object.create(proto);
        Object.defineProperty(object, 'length', {get() { throw 3; }});
        Object.defineProperty(object, Symbol.toStringTag, {get() { throw 4; }});
        if (method.call(object, (trace += 'E', null)) !== marker || trace !== 'EGC') throw 5;

        function throws(fn, expected) {
            try { fn(); } catch (error) {
                return error === expected || (typeof expected === 'function' && error instanceof expected);
            }
            return false;
        }
        const brokenGetter = {
            get join() { throw getFailure; },
            get [Symbol.toStringTag]() { throw 6; }
        };
        const brokenCall = {
            join() { throw callFailure; },
            get [Symbol.toStringTag]() { throw 7; }
        };
        const override = {
            join: 1n,
            toString() { throw 8; },
            get [Symbol.toStringTag]() { trace += 'T'; return 'Custom'; },
        };
        if (!throws(() => method.call(brokenGetter), getFailure) ||
            !throws(() => method.call(brokenCall), callFailure) ||
            !throws(() => method.call({get [Symbol.toStringTag]() { throw tagFailure; }}), tagFailure) ||
            !throws(() => method.call(null), TypeError) ||
            !throws(() => method.call(undefined), TypeError)) throw 9;
        if (method.call(override) !== '[object Custom]' || trace !== 'EGCT') throw 10;

        method.call({join() { return 73; }}) === 73 &&
            method.call(Object.create(null)) === '[object Object]' &&
            method.call(function () {}) === '[object Function]' &&
            method.call(true) === '[object Boolean]' &&
            method.call(2) === '[object Number]' &&
            method.call('abc') === '[object String]' &&
            method.call(Symbol()) === '[object Symbol]' &&
            method.call([]) === '' &&
            method.call([1, , null, undefined, [2, 3]]) === '1,,,,2,3' &&
            fallback.call([1, 2]) === '[object Array]' &&
            fallback === Object.prototype.toString;
        "#,
    );
}

// req: ARRSTR-ALIAS-1, ARRSTR-TYPED-JOIN-1
#[test]
fn typed_alias_is_generic_and_join_uses_live_bytes_after_separator_conversion() {
    check(
        r#"
        'use strict';
        const typed = Object.getPrototypeOf(Uint8Array.prototype);
        const alias = typed.toString, join = typed.join;
        const make = (name, width, method) => method.name === name && method.length === width &&
            Object.getPrototypeOf(method) === Object.getPrototypeOf(Object) &&
            Reflect.ownKeys(method).join(',') === 'length,name' &&
            !Object.isExtensible(method);
        if (alias !== Array.prototype.toString || alias !== Uint8Array.prototype.toString ||
            Object.getOwnPropertyDescriptor(Uint8Array.prototype, 'toString') !== undefined ||
            Object.getOwnPropertyDescriptor(Uint8Array.prototype, 'join') !== undefined ||
            !make('toString', 0, alias) || !make('join', 1, join)) throw 1;
        if (alias.call({ join() { return 42; } }) !== 42) throw 2;
        const descriptor = Object.getOwnPropertyDescriptor(typed, 'join');
        if (descriptor.value !== join || descriptor.writable ||
            descriptor.configurable || descriptor.enumerable) throw 3;
        try { new join(); throw 4; } catch (error) {
            if (!(error instanceof TypeError)) throw error;
        }

        const base = new Uint8Array(4098);
        base[4095] = 12;
        base[4096] = 34;
        base[4097] = 56;
        const view = new Uint8Array(base.buffer, 4095, 3);
        Object.defineProperty(view, 'length', {get() {throw 5;}});
        Object.defineProperty(view, 'buffer', {get() {throw 6;}});
        Object.defineProperty(view, 'constructor', {get() {throw 7;}});
        let calls = 0;
        const separator = {
            [Symbol.toPrimitive](hint) {
                if (hint !== 'string' || this !== separator) throw 8;
                calls++;
                base[4096] = 201;
                return '\ud800|';
            },
        };
        for (const fake of [Object.create(Uint8Array.prototype), [], 1, null]) {
            try { join.call(fake, separator); throw 9; } catch (error) {
                if (!(error instanceof TypeError) || calls !== 0) throw error;
            }
        }
        if (join.call(new Uint8Array(), separator) !== '' || calls !== 1) throw 10;
        base[4096] = 34;
        if (join.call(view, separator) !== '12\ud800|201\ud800|56' || calls !== 2) throw 11;
        if (view.toString() !== '12,201,56' || join.call(view, undefined) !== '12,201,56' ||
            join.call(view, null) !== '12null201null56') throw 12;
        const marker = {};
        Object.defineProperty(view, 'join', {value() { return marker; }});
        if (view.toString() !== marker) throw 13;

        const throwing = {toString() { throw marker; }};
        try { join.call(view, throwing); throw 14; } catch (error) {
            if (error !== marker) throw error;
        }
        try { join.call(new Uint8Array(), Symbol()); throw 15; } catch (error) {
            if (!(error instanceof TypeError)) throw error;
        }
        true;
        "#,
    );
}

// req: ARRSTR-WORK-1, ARRSTR-TURN-1
#[test]
fn typed_join_enforces_exact_output_and_fuel_with_turn_rollback() {
    const SETUP: &str = r#"
        var trace = 0;
        var edge = new Uint8Array(32768);
        edge[0] = 10;
        var huge = new Uint8Array(104857600);
        huge[104857599] = 99;
        var small = new Uint8Array([1, 2, 255]);
        var marker = {};
        var separator = {toString() { trace += 1; return '|'; }};
    "#;
    const EXACT: &str = "edge.join().length === 65536;";
    const OVERFLOW: &str = r#"
        edge.join({toString() {
            trace++;
            edge[1] = 20;
            Promise.resolve().then(() => { trace += 100; });
            out(new Uint8Array([23]));
            return ',';
        }});
    "#;
    const HUGE: &str = "huge.join({toString() { trace++; return ''; }});";
    const HUGE_THROW: &str = "
        try { huge.join({toString() { throw marker; }}); }
        catch (error) { if (error !== marker) throw error; }
        true;
    ";
    const SMALL: &str = "small.join(separator);";
    const CLEAN: &str = "trace === 0 && edge[1] === 0 && huge[104857599] === 99;";
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_array_prototype_to_string_compartment(
        &mut group,
        1,
        &[Endowment {
            name: "out".into(),
            tag: 56,
        }],
    )
    .unwrap();
    install(
        &mut group,
        &[
            SETUP, EXACT, OVERFLOW, HUGE, HUGE_THROW, SMALL, CLEAN, "trace;",
        ],
    );
    completed(&mut group, SETUP, GRANT);
    assert_eq!(completed(&mut group, EXACT, GRANT).1, Value::Bool(true));
    for source in [OVERFLOW, HUGE] {
        let (DeliveryProgress::ResourceExhausted { resource, .. }, None) =
            evaluate(&mut group, 1, source, GRANT).unwrap()
        else {
            panic!("expected a bounded string resource stop: {source}");
        };
        assert_eq!(resource, "string-code-units");
        assert_eq!(completed(&mut group, CLEAN, GRANT).1, Value::Bool(true));
    }
    assert_eq!(
        completed(&mut group, HUGE_THROW, GRANT).1,
        Value::Bool(true)
    );
    let exact = completed(&mut group, SMALL, GRANT);
    assert_eq!(exact.1, Value::from("1|2|255"));
    assert_eq!(completed(&mut group, SMALL, exact.0), exact);

    let short = exact.0 - 1;
    let (DeliveryProgress::FuelExhausted { fuel }, None) =
        evaluate(&mut group, 1, SMALL, short).unwrap()
    else {
        panic!("expected fuel exhaustion");
    };
    assert_eq!((fuel.consumed, fuel.remaining), (short, 0));
    assert_eq!(completed(&mut group, "trace;", GRANT).1, Value::Number(2.0));
    let next = NextHead {
        revision: "joined".into(),
        format_version: group.checkpoint_format().to_owned(),
        consumer: Vec::new(),
    };
    assert!(matches!(group.commit(next, &[]), Publication::Committed(_)));
    let head = store.snapshot().unwrap().unwrap();
    assert!(store.batch(&head, &head.revision).unwrap().is_none());
}

// req: ARRSTR-WORK-1
#[cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]
#[test]
fn typed_join_admits_each_page_only_after_the_first_byte_debit() {
    use pigiron::store::Space;

    const SETUP: &str = r#"
        var huge = new Uint8Array(104857600);
        huge[0] = 1;
        huge[4095] = 7;
        huge[4096] = 8;
        huge[4097] = 9;
        huge[104857599] = 99;
        var view = new Uint8Array(huge.buffer, 4095, 3);
    "#;
    const JOIN: &str = "view.join('');";
    const OVER: &str = "huge.join('');";
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_array_prototype_to_string_compartment(&mut group, 1, &[]).unwrap();
    let mut group = cold::Observed::new(group);
    install(&mut group, &[SETUP, JOIN, OVER]);
    completed(&mut group, SETUP, GRANT);
    let pages = |trace: &cold::Trace| -> Vec<u32> {
        trace
            .reads
            .iter()
            .filter(|(key, _)| key.space == Space::Heap && key.key.len() == 13 && key.key[0] == 5)
            .map(|(key, len)| {
                assert_eq!(*len, Some(4096));
                u32::from_be_bytes(key.key[9..].try_into().unwrap())
            })
            .collect()
    };

    group.trace.reads.clear();
    let (fuel, value) = completed(&mut group, JOIN, GRANT);
    assert_eq!(value, Value::from("789"));
    assert_eq!(pages(&group.trace), [0, 1]);
    let mut first_page = None;
    let mut second_page = None;
    for grant in 0..fuel {
        group.trace.reads.clear();
        assert!(matches!(
            evaluate(&mut group, 1, JOIN, grant).unwrap(),
            (DeliveryProgress::FuelExhausted { .. }, None)
        ));
        match pages(&group.trace).as_slice() {
            [] => (),
            [0] => {
                first_page.get_or_insert(grant);
            }
            [0, 1] => {
                second_page.get_or_insert(grant);
            }
            reads => panic!("unexpected backing-page probes at {grant} credits: {reads:?}"),
        }
    }
    // One credit appends the first digit and one admits the first byte of page two.
    assert_eq!(second_page.unwrap(), first_page.unwrap() + 2);

    group.trace.reads.clear();
    assert!(matches!(
        evaluate(&mut group, 1, OVER, GRANT).unwrap(),
        (
            DeliveryProgress::ResourceExhausted {
                resource: "string-code-units",
                ..
            },
            None
        )
    ));
    assert!(pages(&group.trace).is_empty());
}
