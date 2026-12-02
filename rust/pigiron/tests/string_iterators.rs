#![cfg(feature = "conformance-cli")]

use pigiron::{
    heap::Value,
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    store::{MemoryStore, NextHead, Publication, Store, StoreGroup, STRING_ITERATORS_FORMAT},
    vm::{create_string_iterator_compartment, evaluate, DeliveryProgress, Evaluation},
};

const PROFILE: ScriptProfile = ScriptProfile::StringIterators;
const BUDGET: u64 = 100_000;

fn install(group: &mut impl StoreGroup, source: &str) {
    let artifact = compile_artifact_for_profile(source, PROFILE)
        .unwrap_or_else(|error| panic!("compile {source}: {error:?}"));
    install_for_profile(group, 1, &artifact, PROFILE).unwrap();
}

fn run(group: &mut impl StoreGroup, source: &str) -> Value {
    match evaluate(group, 1, source, BUDGET).unwrap().1 {
        Some(Evaluation::Completed(value)) => value,
        other => panic!("{source}: {other:?}"),
    }
}

fn run_guest(source: &str) -> Value {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_string_iterator_compartment(&mut group, 1, &[]).unwrap();
    install(&mut group, source);
    run(&mut group, source)
}

#[test]
fn locked_reflection_brand_and_result_shape() {
    assert_eq!(
        run_guest(
            r#"
            const source = '\u0000\uD83D\uDE00\uD800x\uDC00\u0301\u200D';
            const factory = String.prototype[Symbol.iterator];
            const iterator = source[Symbol.iterator]();
            const proto = Object.getPrototypeOf(iterator);
            const next = proto.next;
            const names = Reflect.ownKeys(proto);
            const stringNames = Reflect.ownKeys(String.prototype);
            const factoryNames = Reflect.ownKeys(factory);
            const factoryDesc = Object.getOwnPropertyDescriptor(String.prototype, Symbol.iterator);
            const nextDesc = Object.getOwnPropertyDescriptor(proto, 'next');
            const tag = Object.getOwnPropertyDescriptor(proto, Symbol.toStringTag);
            function isLocked(d) {
                return !d.writable && !d.enumerable && !d.configurable;
            }
            function fails(fn) {
                try { fn(); } catch (e) { return e instanceof TypeError; }
                return false;
            }
            const array = [0][Symbol.iterator]();
            const map = new Map().entries();
            const brand = fails(function () { next.call('abc'); })
                && fails(function () { next.call(proto); })
                && fails(function () { next.call(Object.create(proto)); })
                && fails(function () { next.call(array); })
                && fails(function () { next.call(map); })
                && fails(function () { array.next.call(iterator); })
                && fails(function () { map.next.call(iterator); })
                && fails(function () { new factory(); })
                && fails(function () { new next(); });
            const empty = factory.call('');
            const first = iterator.next();
            const keys = Reflect.ownKeys(first);
            const value = Object.getOwnPropertyDescriptor(first, 'value');
            const done = Object.getOwnPropertyDescriptor(first, 'done');
            const initiallyExtensible = Object.isExtensible(iterator);
            const inherited = iterator[Symbol.iterator] === Iterator.prototype[Symbol.iterator]
                && iterator[Symbol.iterator]() === iterator
                && Object.getPrototypeOf(proto) === Iterator.prototype
                && Object.prototype.toString.call(iterator) === '[object String Iterator]'
                && iterator.return === undefined && iterator.throw === undefined;
            Object.setPrototypeOf(iterator, null);
            harden(iterator);
            const pair = next.call(iterator);
            const leading = next.call(iterator);
            const bmp = next.call(iterator);
            const trailing = next.call(iterator);
            const combining = next.call(iterator);
            const joiner = next.call(iterator);
            const end = next.call(iterator);
            const again = next.call(iterator);
            brand && inherited && initiallyExtensible && Object.isFrozen(iterator)
                && names.length === 2 && names[0] === 'next' && names[1] === Symbol.toStringTag
                && stringNames.length === 5 && stringNames[4] === Symbol.iterator
                && factoryNames.length === 2 && factoryNames[0] === 'length' && factoryNames[1] === 'name'
                && factoryDesc.value === factory && isLocked(factoryDesc) && isLocked(nextDesc)
                && isLocked(tag) && tag.value === 'String Iterator'
                && factory.name === '[Symbol.iterator]' && factory.length === 0
                && next.name === 'next' && next.length === 0 && empty.next().done
                && Object.getPrototypeOf(first) === Object.prototype
                && keys.length === 2 && keys[0] === 'value' && keys[1] === 'done'
                && value.writable && value.enumerable && value.configurable
                && done.writable && done.enumerable && done.configurable
                && first.value === '\u0000' && pair.value === '\uD83D\uDE00'
                && leading.value === '\uD800' && bmp.value === 'x' && trailing.value === '\uDC00'
                && combining.value === '\u0301' && joiner.value === '\u200D'
                && !first.done && !joiner.done && first !== pair
                && end.done && again.done && end !== again && again.value === undefined;
        "#
        ),
        Value::Bool(true)
    );
}

#[test]
fn factory_observes_string_hint_and_captures_once() {
    assert_eq!(
        run_guest(
            r#"
            const factory = String.prototype[Symbol.iterator];
            const sentinel = {};
            let seen = '';
            const proto = {};
            let source = Object.create(proto);
            Object.defineProperty(proto, Symbol.toPrimitive, {
                get: function () {
                    seen += this === source ? 'G' : '?';
                    return function (hint) {
                        seen += this === source && hint === 'string' ? 'C' : '?';
                        return this.text;
                    };
                }
            });
            source.text = '\uD83D\uDE00';
            const captured = factory.call(source);
            source.text = 'changed';
            const ordinary = {};
            Object.defineProperty(ordinary, Symbol.toPrimitive, {
                get: function () { seen += 'N'; return null; }
            });
            Object.defineProperty(ordinary, 'toString', {
                get: function () {
                    seen += 'S';
                    return function () { seen += this === ordinary ? 's' : '?'; return {}; };
                }
            });
            Object.defineProperty(ordinary, 'valueOf', {
                get: function () {
                    seen += 'V';
                    return function () { seen += this === ordinary ? 'v' : '?'; return 'a'; };
                }
            });
            const fallback = factory.call(ordinary);
            const skipped = factory.call({toString: 0, valueOf: function () { return true; }});
            function failure(receiver, type) {
                try { factory.call(receiver); }
                catch (e) { return type ? e instanceof TypeError : e === sentinel; }
                return false;
            }
            const badMethod = {};
            badMethod[Symbol.toPrimitive] = 1;
            const badResult = {};
            badResult[Symbol.toPrimitive] = function () { return {}; };
            const symbolResult = {};
            symbolResult[Symbol.toPrimitive] = function () { return Symbol.iterator; };
            const identity = {};
            Object.defineProperty(identity, Symbol.toPrimitive, {
                get: function () { throw sentinel; }
            });
            const boxed = new String('b');
            const custom = Object.create(String.prototype);
            Object.setPrototypeOf(boxed, custom);
            const plainBox = boxed[Symbol.iterator]();
            Object.defineProperty(custom, 'toString', {
                value: function () { return String.prototype.valueOf.call(this) + 'c'; }
            });
            const modifiedBox = boxed[Symbol.iterator]();
            seen === 'GCNSsVv' && captured.next().value === '\uD83D\uDE00'
                && captured.next().done && fallback.next().value === 'a' && skipped.next().value === 't'
                && failure(null, true) && failure(undefined, true) && failure(Symbol.iterator, true)
                && failure(symbolResult, true) && failure(badMethod, true) && failure(badResult, true)
                && failure({toString: 1, valueOf: function () { return {}; }}, true)
                && failure({toString: function () { throw sentinel; }}, false)
                && failure(identity, false) && factory.call(42).next().value === '4'
                && plainBox.next().value === 'b' && plainBox.next().done
                && modifiedBox.next().value === 'b' && modifiedBox.next().value === 'c'
                && Object.getPrototypeOf(modifiedBox) === Object.getPrototypeOf(''[Symbol.iterator]());
        "#
        ),
        Value::Bool(true)
    );
}

#[test]
fn string_consumers_use_the_iterator_protocol() {
    const CHECK: &str = r#"
        var observed = '';
        var source = '\uD83D\uDE00x\uDC00';
        const [pair, , ...rest] = source;
        const {'0': first} = source;
        let count = 0;
        for (const c of source) {
            observed += c;
            count++;
        }
        const native = source[Symbol.iterator]();
        let closed = 0;
        native.return = function () { closed++; return {}; };
        const wrapper = {};
        wrapper[Symbol.iterator] = function () { return native; };
        const [short] = wrapper;
        let invalid = false;
        const bad = {};
        bad[Symbol.iterator] = function () {
            return {next: function () { return 'not an object'; }};
        };
        try { const [x] = bad; } catch (e) { invalid = e instanceof TypeError; }
        const badFactory = {};
        badFactory[Symbol.iterator] = function () { return 'abc'; };
        let invalidFactory = false;
        try { const [first] = badFactory; } catch (e) { invalidFactory = e instanceof TypeError; }
        var rejectedFactory = false;
        Promise.all(badFactory).then(undefined, function (e) { rejectedFactory = e instanceof TypeError; });
        var allGood = false;
        Promise.all(source).then(function (xs) {
            allGood = xs.length === 3 && xs[0] === pair && xs[1] === 'x' && xs[2] === rest[0];
        });
        var syncGood = pair === '\uD83D\uDE00' && rest.length === 1 && rest[0] === '\uDC00'
            && first === '\uD83D' && count === 3 && observed === source && short === pair
            && closed === 1 && invalid && invalidFactory;
    "#;
    const RESULT: &str = "syncGood && allGood && rejectedFactory;";
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_string_iterator_compartment(&mut group, 1, &[]).unwrap();
    for source in [CHECK, RESULT] {
        install(&mut group, source);
    }
    run(&mut group, CHECK);
    assert_eq!(run(&mut group, RESULT), Value::Bool(true));
}

#[test]
fn persisted_cross_chunk_progress_retries_at_exact_fuel() {
    let store = MemoryStore::new();
    check_persisted_progress(|| store.clone());
}

#[test]
fn next_adds_four_credits_to_native_entry() {
    const CALL: &str = "step.call(receiver);";
    const SELECT: &str = "step = receiver.next;";
    let setup = format!(
        "var receiver = ('{}\\uD83D\\uDE00')[Symbol.iterator](); \
         for (let n = 0; n < 254; n++) receiver.next(); \
         var step = lockdown;",
        "a".repeat(255)
    );
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_string_iterator_compartment(&mut group, 1, &[]).unwrap();
    for source in [setup.as_str(), CALL, SELECT] {
        install(&mut group, source);
    }
    run(&mut group, &setup);
    let DeliveryProgress::Quiescent { fuel: baseline } =
        evaluate(&mut group, 1, CALL, BUDGET).unwrap().0
    else {
        panic!("expected a successful no-op native call");
    };
    run(&mut group, SELECT);
    // Same call site and prototype lookup as the no-op native control.
    // The results are a BMP unit, a cross-chunk pair and two completed results.
    for _ in 0..4 {
        let (DeliveryProgress::Quiescent { fuel }, Some(Evaluation::Completed(Value::Object(_)))) =
            evaluate(&mut group, 1, CALL, BUDGET).unwrap()
        else {
            panic!("expected a successful next call");
        };
        assert_eq!(fuel.consumed, baseline.consumed + 4);
    }
}

#[cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]
#[test]
fn sqlite_cold_reopen_preserves_cross_chunk_progress() {
    use pigiron::sqlite::SqliteStore;
    use std::{fs, path::PathBuf};

    struct Fixture(PathBuf);
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    let fixture = Fixture(
        std::env::temp_dir().join(format!("pigiron-string-iterator-{}", std::process::id())),
    );
    fs::create_dir(&fixture.0).unwrap();
    let path = fixture.0.join("store.sqlite");
    check_persisted_progress(|| SqliteStore::open(&path).unwrap());
}

fn check_persisted_progress<S: Store>(open: impl Fn() -> S) {
    const STEP: &str = "next.call(alias).value;";
    const CHECK: &str = r#"
        iterator === alias && iterator.next().value === '\uD800'
            && iterator.next().done && alias.next().done;
    "#;
    const EXHAUSTED: &str = "iterator === alias && alias.next().done;";
    let setup = format!(
        "var iterator = ('{}\\uD83D\\uDE00\\uD800')[Symbol.iterator](); \
         var alias = iterator; var next = iterator.next; \
         for (let n = 0; n < 255; n++) iterator.next();",
        "a".repeat(255)
    );
    let store = open();
    let mut group = store.begin(None).unwrap();
    create_string_iterator_compartment(&mut group, 1, &[]).unwrap();
    for source in [setup.as_str(), STEP, CHECK, EXHAUSTED] {
        install(&mut group, source);
    }
    run(&mut group, &setup);
    assert!(matches!(
        group.commit(
            NextHead {
                revision: "ready".into(),
                format_version: STRING_ITERATORS_FORMAT.into(),
                consumer: vec![],
            },
            &[],
        ),
        Publication::Committed(_)
    ));
    let (consumed, expected) = {
        let mut control = store.begin(Some("ready")).unwrap();
        let (DeliveryProgress::Quiescent { fuel }, Some(Evaluation::Completed(expected))) =
            evaluate(&mut control, 1, STEP, BUDGET).unwrap()
        else {
            panic!("expected the first step to succeed");
        };
        assert_eq!(expected, Value::String(vec![0xd83d, 0xde00]));
        assert_eq!(run(&mut control, CHECK), Value::Bool(true));
        (fuel.consumed, expected)
    };
    drop(store);
    let store = open();
    let mut reopened = store.begin(Some("ready")).unwrap();
    assert!(matches!(
        evaluate(&mut reopened, 1, STEP, consumed - 1).unwrap(),
        (DeliveryProgress::FuelExhausted { .. }, None)
    ));
    let (DeliveryProgress::Quiescent { fuel }, Some(Evaluation::Completed(actual))) =
        evaluate(&mut reopened, 1, STEP, consumed).unwrap()
    else {
        panic!("expected exact-budget retry to succeed");
    };
    assert_eq!(fuel.consumed, consumed);
    assert_eq!(actual, expected);
    assert_eq!(run(&mut reopened, CHECK), Value::Bool(true));
    assert!(matches!(
        reopened.commit(
            NextHead {
                revision: "exhausted".into(),
                format_version: STRING_ITERATORS_FORMAT.into(),
                consumer: vec![],
            },
            &[],
        ),
        Publication::Committed(_)
    ));
    drop(store);
    let store = open();
    let mut reopened = store.begin(Some("exhausted")).unwrap();
    assert_eq!(run(&mut reopened, EXHAUSTED), Value::Bool(true));
}
