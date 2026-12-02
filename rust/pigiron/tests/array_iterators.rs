#![cfg(feature = "conformance-cli")]

use pigiron::{
    heap::{encode_value, Value},
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    store::{Change, MemoryStore, PointKey, Space, Store, StoreErrorKind, StoreGroup},
    vm::{create_iterator_compartment, evaluate, Evaluation},
};

const BUDGET: u64 = 40_000;

fn install(group: &mut impl StoreGroup, source: &str) {
    let profile = ScriptProfile::Iterators;
    let artifact = compile_artifact_for_profile(source, profile)
        .unwrap_or_else(|error| panic!("compile {source}: {error:?}"));
    install_for_profile(group, 1, &artifact, profile).unwrap();
}

fn run(group: &mut impl StoreGroup, source: &str) -> Value {
    match evaluate(group, 1, source, BUDGET).unwrap().1.unwrap() {
        Evaluation::Completed(value) => value,
        completion => panic!("unexpected guest completion: {completion:?}"),
    }
}

#[test]
fn native_identity_and_generic_live_iteration() {
    const SOURCE: &str = r#"
        let a = [1, , 3];
        let p = Object.create(Array.prototype);
        p[1] = 8;
        Object.setPrototypeOf(a, p);
        let i = a[Symbol.iterator]();
        let ap = Object.getPrototypeOf(i);
        let first = i.next();
        let second = i.next();
        let values = Array.prototype.values;
        let reads = 0;
        let arrayLike = {};
        Object.defineProperty(arrayLike, 'length', { get: function () { reads++; return 1.9; } });
        Object.defineProperty(arrayLike, '0', { get: function () { throw 'keys read an index'; } });
        let keys = Array.prototype.keys.call(arrayLike);
        let key = keys.next();
        let end = keys.next();
        let pair = Array.prototype.entries.call('ab').next().value;
        let view = new Uint8Array(2);
        view[0] = 7;
        Object.defineProperty(view, 'length', { get: function() { throw 'typed length'; } });
        let typed = values.call(view).next().value;
        let brand = false;
        try { i.next.call({}); } catch (e) { brand = e instanceof TypeError; }
        let cleared = 0;
        try { Iterator(); } catch (e) { if (e instanceof TypeError) cleared++; }
        try { new Iterator(); } catch (e) { if (e instanceof TypeError) cleared++; }
        let resultKeys = Reflect.ownKeys(first);
        let iteratorSymbol = Object.getOwnPropertyDescriptor(Array.prototype, Symbol.iterator);
        i.constructor = 17;
        let setTag = Object.getOwnPropertyDescriptor(Iterator.prototype, Symbol.toStringTag).set;
        setTag.call(i, 'custom');
        let third = i.next();
        let exhausted = i.next();
        a[3] = 13;
        let again = i.next();
        values === iteratorSymbol.value && !iteratorSymbol.writable && !iteratorSymbol.configurable
            && !iteratorSymbol.enumerable && Object.getPrototypeOf(ap) === Iterator.prototype
            && ap.constructor === Iterator && i[Symbol.iterator]() === i
            && ap[Symbol.toStringTag] === 'Array Iterator'
            && Iterator.prototype[Symbol.toStringTag] === 'Iterator'
            && i.constructor === 17 && i[Symbol.toStringTag] === 'custom'
            && i instanceof Iterator && brand && cleared === 2
            && first !== second && first.value === 1 && second.value === 8 && !second.done
            && third.value === 3 && exhausted.done && again.done && again !== exhausted
            && again.value === undefined && resultKeys[0] === 'value' && resultKeys[1] === 'done'
            && Object.getPrototypeOf(first) === Object.prototype
            && Object.getPrototypeOf(pair) === Array.prototype && pair[0] === 0 && pair[1] === 'a'
            && !key.done && key.value === 0 && end.done && reads === 2 && typed === 7;
    "#;
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_iterator_compartment(&mut group, 1, &[]).unwrap();
    install(&mut group, SOURCE);
    assert_eq!(run(&mut group, SOURCE), Value::Bool(true));
}

#[test]
fn reentry_and_uncaught_guest_errors_complete_only_the_outer_failed_iterator() {
    const SOURCE: &str = r#"
        let i;
        let caught = false;
        let count = 0;
        let source = { length: 2 };
        Object.defineProperty(source, '0', { get: function () {
            try { i.next(); } catch (e) { caught = e instanceof TypeError; }
            return 7;
        } });
        Object.defineProperty(source, '1', { configurable: true, get: function () {
            count++;
            i.next();
        } });
        i = Array.prototype.values.call(source);
        let first = i.next();
        let error = false;
        try { i.next(); } catch (e) { error = e instanceof TypeError; }
        Object.defineProperty(source, '1', { value: 4 });
        caught && first.value === 7 && error && count === 1 && i.next().done;
    "#;
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_iterator_compartment(&mut group, 1, &[]).unwrap();
    install(&mut group, SOURCE);
    assert_eq!(run(&mut group, SOURCE), Value::Bool(true));
}

#[test]
fn malformed_cursor_fails_before_receiver_getter() {
    const SETUP: &str = r#"
        var source = {};
        Object.defineProperty(source, 'length', { get: function () { throw 5; } });
        var i = Array.prototype.values.call(source);
        i;
    "#;
    const STEP: &str = "i.next();";
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_iterator_compartment(&mut group, 1, &[]).unwrap();
    install(&mut group, SETUP);
    install(&mut group, STEP);
    let Value::Object(id) = run(&mut group, SETUP) else {
        panic!("expected an Array Iterator object");
    };
    group
        .stage_group(&[Change::Put(
            PointKey {
                space: Space::Heap,
                key: [&[17][..], &id.to_bytes()].concat(),
            },
            [&[1][..], &u64::MAX.to_be_bytes(), &[0]].concat(),
        )])
        .unwrap();
    assert_eq!(
        evaluate(&mut group, 1, STEP, BUDGET).unwrap_err().kind,
        StoreErrorKind::Corrupt,
    );
}

#[test]
fn cursor_covers_the_full_length_of_array_like_domain() {
    const SETUP: &str = r#"
        var source = { length: Infinity, '9007199254740990': 123 };
        var iterator = Array.prototype.entries.call(source);
        [source, iterator];
    "#;
    const STEP: &str = r#"
        let last = iterator.next();
        !last.done && last.value[0] === 9007199254740990 && last.value[1] === 123
            && iterator.next().done;
    "#;
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_iterator_compartment(&mut group, 1, &[]).unwrap();
    install(&mut group, SETUP);
    install(&mut group, STEP);
    let Value::Object(pair) = run(&mut group, SETUP) else {
        panic!("expected setup array");
    };
    let mut heap = pigiron::heap::Heap::new(&mut group);
    let source = heap.get_property(pair, &[u16::from(b'0')]).unwrap();
    let Value::Object(iterator) = heap.get_property(pair, &[u16::from(b'1')]).unwrap() else {
        panic!("expected iterator");
    };
    let mut cursor = vec![1];
    cursor.extend(9_007_199_254_740_990_u64.to_be_bytes());
    cursor.extend(encode_value(&source));
    group
        .stage_group(&[Change::Put(
            PointKey {
                space: Space::Heap,
                key: [&[17][..], &iterator.to_bytes()].concat(),
            },
            cursor,
        )])
        .unwrap();
    assert_eq!(run(&mut group, STEP), Value::Bool(true));
}

#[cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]
#[test]
fn cold_retry_preserves_aliases_cursor_and_staged_getter_mutations() {
    use pigiron::{
        sqlite::SqliteStore,
        store::{NextHead, Publication, ITERATORS_FORMAT},
        vm::{DeliveryProgress, Endowment},
    };

    const SETUP: &str = r#"
        let source = { length: 2, '0': 10 };
        let reads = 0;
        let iterator = Array.prototype.values.call(source);
        let alias = iterator;
        iterator.first = iterator.next();
        Object.defineProperty(source, '1', { get: function () {
            reads++;
            out(new Uint8Array([reads]));
            return this.changed;
        } });
        void 0;
    "#;
    const STEP: &str = "source.changed = 20; alias.next().value;";
    const CHECK: &str = r#"
        iterator === alias && iterator.first.value === 10
            && iterator.constructor === Iterator && reads === 1 && iterator.next().done;
    "#;

    struct Fixture(std::path::PathBuf);
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    let fixture = Fixture(
        std::env::temp_dir().join(format!("pigiron-array-iterator-{}", std::process::id())),
    );
    std::fs::create_dir(&fixture.0).unwrap();
    let path = fixture.0.join("store.sqlite");

    let fuel = {
        let store = SqliteStore::open(&path).unwrap();
        let mut group = store.begin(None).unwrap();
        create_iterator_compartment(
            &mut group,
            1,
            &[Endowment {
                name: "out".to_string(),
                tag: 7,
            }],
        )
        .unwrap();
        for source in [SETUP, STEP, CHECK] {
            install(&mut group, source);
        }
        assert_eq!(run(&mut group, SETUP), Value::Undefined);
        assert!(matches!(
            group.commit(
                NextHead {
                    revision: "ready".to_string(),
                    format_version: ITERATORS_FORMAT.to_string(),
                    consumer: Vec::new(),
                },
                &[]
            ),
            Publication::Committed(_)
        ));
        let mut continuous = store.begin(Some("ready")).unwrap();
        let (DeliveryProgress::Quiescent { fuel }, Some(Evaluation::Completed(value))) =
            evaluate(&mut continuous, 1, STEP, BUDGET).unwrap()
        else {
            panic!("expected successful continuous control");
        };
        assert_eq!(value, Value::Number(20.0));
        assert_eq!(run(&mut continuous, CHECK), Value::Bool(true));
        fuel.consumed
    };

    let store = SqliteStore::open(&path).unwrap();
    let mut cold = store.begin(Some("ready")).unwrap();
    assert!(matches!(
        evaluate(&mut cold, 1, STEP, fuel - 1).unwrap(),
        (DeliveryProgress::FuelExhausted { .. }, None)
    ));
    assert!(matches!(
        evaluate(&mut cold, 1, STEP, fuel).unwrap(),
        (DeliveryProgress::Quiescent { fuel: retry }, Some(Evaluation::Completed(Value::Number(20.0))))
            if retry.consumed == fuel
    ));
    assert_eq!(run(&mut cold, CHECK), Value::Bool(true));
    let Publication::Committed(_) = cold.commit(
        NextHead {
            revision: "advanced".to_string(),
            format_version: ITERATORS_FORMAT.to_string(),
            consumer: Vec::new(),
        },
        &[],
    ) else {
        panic!("expected successful retry publication");
    };
    let head = store.snapshot().unwrap().unwrap();
    let outputs = store.batch(&head, "advanced").unwrap().unwrap();
    assert_eq!(outputs.len(), 1);
    assert_eq!(outputs[0].tag, 7);
    assert_eq!(outputs[0].payload, [1]);
}
