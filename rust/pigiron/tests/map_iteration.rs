#![cfg(feature = "conformance-cli")]

use pigiron::{
    heap::Value,
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    store::{
        Change, MemoryStore, NextHead, PointKey, Publication, Space, Store, StoreErrorKind,
        StoreGroup, MAP_ITERATION_FORMAT,
    },
    vm::{create_map_iteration_compartment, evaluate, DeliveryProgress, Endowment, Evaluation},
};

const PROFILE: ScriptProfile = ScriptProfile::MapIteration;
const BUDGET: u64 = 50_000;

fn install(group: &mut impl StoreGroup, source: &str) {
    let artifact = compile_artifact_for_profile(source, PROFILE)
        .unwrap_or_else(|error| panic!("compile {source}: {error:?}"));
    install_for_profile(group, 1, &artifact, PROFILE).unwrap();
}

fn run(group: &mut impl StoreGroup, source: &str) -> Value {
    match evaluate(group, 1, source, BUDGET).unwrap().1 {
        Some(Evaluation::Completed(value)) => value,
        result => panic!("unexpected completion: {result:?}"),
    }
}

#[test]
fn iterators_follow_live_order_and_have_distinct_brands() {
    const SOURCE: &str = r#"
        let map = new Map();
        let empty = map.keys();
        map.clear();
        let done = map.keys();
        let end = done.next();
        map.set(-0, undefined);
        let zero = empty.next();
        let entries = map.entries();
        let first = entries.next();
        let proto = Object.getPrototypeOf(entries);
        let next = proto.next;
        let invalid = 0;
        try { next.call([1].values()); } catch (e) { if (e instanceof TypeError) invalid++; }
        try { next.call(Object.create(proto)); } catch (e) { if (e instanceof TypeError) invalid++; }
        try { Map.prototype.keys.call({}); } catch (e) { if (e instanceof TypeError) invalid++; }
        try { new Map().forEach(0); } catch (e) { if (e instanceof TypeError) invalid++; }
        map.set('discard', 1);
        map.set('kept', 2);
        map.delete('discard');
        map.set('kept', 3);
        let second = entries.next();
        map.clear();
        map.set(undefined, map);
        let third = entries.next();
        let last = entries.next();
        map.set('later', 4);
        let resultKeys = Reflect.ownKeys(third);
        let values = map.values();
        let value = values.next();
        let fresh = map.keys();
        let freshIsDistinct = fresh !== map.keys();
        let iterated = 0;
        for (const pair of map) {
            if (pair[1] === map) iterated++;
        }
        Object.setPrototypeOf(map, null);
        Map.prototype.entries === Map.prototype[Symbol.iterator]
            && Object.getPrototypeOf(proto) === Iterator.prototype
            && entries[Symbol.iterator]() === entries
            && Object.prototype.toString.call(entries) === '[object Map Iterator]'
            && next.length === 0 && Map.prototype.clear.length === 0
            && Map.prototype.forEach.length === 1
            && invalid === 4 && !zero.done && 1 / zero.value === Infinity
            && done.next().done && end.value === undefined
            && first.value[1] === undefined && !first.done
            && second.value[0] === 'kept' && second.value[1] === 3
            && !third.done && third.value[0] === undefined && third.value[1] === map
            && first !== second && first.value !== second.value
            && last.done && entries.next().done && value.value === map
            && resultKeys[0] === 'value' && resultKeys[1] === 'done'
            && freshIsDistinct && iterated === 1
            && !Map.prototype.keys.call(map).next().done;
    "#;
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_map_iteration_compartment(&mut group, 1, &[]).unwrap();
    install(&mut group, SOURCE);
    assert_eq!(run(&mut group, SOURCE), Value::Bool(true));
}

#[test]
fn for_each_reselects_after_callbacks_and_propagates_guest_throws() {
    const SOURCE: &str = r#"
        let map = new Map();
        map.set('a', 1);
        map.set('old', 2);
        function wrong() { throw 'guest replacement used'; }
        Object.defineProperty(map, 'get', { value: wrong });
        Object.defineProperty(map, Symbol.iterator, { value: wrong });
        let receiver = {};
        let visited = '';
        let nested = '';
        let result = map.forEach(function(value, key, owner) {
            if (this !== receiver || owner !== map) throw 'wrong receiver or owner';
            visited += key + value;
            if (value === 1) {
                map.clear();
                map.set('a', 3);
                map.set('b', 4);
                map.forEach(function(v, k) { nested += k + v; });
            }
            return 11;
        }, receiver);
        let count = 0;
        let sentinel = {};
        let same = false;
        try {
            map.forEach(function() {
                if (this !== undefined) throw 'wrong receiver';
                count++;
                throw sentinel;
            });
        } catch (e) {
            same = e === sentinel;
        }
        result === undefined && visited === 'a1a3b4' && nested === 'a3b4'
            && count === 1 && same && map.size === 2;
    "#;
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_map_iteration_compartment(&mut group, 1, &[]).unwrap();
    install(&mut group, SOURCE);
    assert_eq!(run(&mut group, SOURCE), Value::Bool(true));
}

#[test]
fn cursor_cannot_name_an_ordinal_beyond_its_maps_allocation_frontier() {
    const SETUP: &str = "var map = new Map(); var iterator = map.keys(); [map, iterator];";
    const NEXT: &str = "iterator.next();";
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_map_iteration_compartment(&mut group, 1, &[]).unwrap();
    install(&mut group, SETUP);
    install(&mut group, NEXT);
    let Value::Object(pair) = run(&mut group, SETUP) else {
        panic!("expected setup array");
    };
    let mut heap = pigiron::heap::Heap::new(&mut group);
    let Value::Object(map) = heap.get_property(pair, &[u16::from(b'0')]).unwrap() else {
        panic!("expected Map");
    };
    let Value::Object(iterator) = heap.get_property(pair, &[u16::from(b'1')]).unwrap() else {
        panic!("expected Map Iterator");
    };
    group
        .stage_group(&[Change::Put(
            PointKey {
                space: Space::Heap,
                key: [[0x13].as_slice(), &iterator.to_bytes()].concat(),
            },
            [[1].as_slice(), &1_u64.to_be_bytes(), &map.to_bytes()].concat(),
        )])
        .unwrap();
    assert_eq!(
        evaluate(&mut group, 1, NEXT, BUDGET).unwrap_err().kind,
        StoreErrorKind::Corrupt,
    );
}

#[test]
fn selected_strings_pairs_and_live_clear_size_have_exact_work_costs() {
    fn consumed(source: &str, setup: &str) -> u64 {
        let store = MemoryStore::new();
        let mut group = store.begin(None).unwrap();
        create_map_iteration_compartment(&mut group, 1, &[]).unwrap();
        for text in [setup, source] {
            install(&mut group, text);
        }
        assert_eq!(run(&mut group, setup), Value::Undefined);
        let (DeliveryProgress::Quiescent { fuel }, Some(Evaluation::Completed(_))) =
            evaluate(&mut group, 1, source, BUDGET).unwrap()
        else {
            panic!("expected successful metered call");
        };
        fuel.consumed
    }

    const NEXT: &str = "iterator.next();";
    let fixed = |kind: &str, set: &str| {
        consumed(
            NEXT,
            &format!("var map = new Map(); {set} var iterator = map.{kind}(); void 0;"),
        )
    };
    let no_items = fixed("keys", "");
    let keys = fixed("keys", "map.set(1, 2);");
    let values = fixed("values", "map.set(1, 2);");
    let entries = fixed("entries", "map.set(1, 2);");
    assert_eq!(keys, no_items + 1);
    assert_eq!(values, keys);
    assert_eq!(entries, keys + 3);

    let long_fields = format!("map.set('{}', '{}');", "k".repeat(65), "v".repeat(129));
    assert_eq!(fixed("keys", &long_fields), keys + 2);
    assert_eq!(fixed("values", &long_fields), values + 5);
    assert_eq!(fixed("entries", &long_fields), entries + 5);

    const CLEAR: &str = "map.clear();";
    let empty = consumed(CLEAR, "var map = new Map(); void 0;");
    let populated = consumed(
        CLEAR,
        "var map = new Map(); map.set(1, 0); map.set(2, 0); map.set(3, 0); map.delete(2); void 0;",
    );
    assert_eq!(populated, empty + 2);
}

#[test]
fn retry_restores_cursor_clear_and_callback_effects_to_the_group_savepoint() {
    const SETUP: &str = r#"
        var map = new Map();
        var active = map.entries();
        var alias = active;
        var done = map.keys();
        done.next();
        map.set('before', 1);
        active.first = active.next();
        void 0;
    "#;
    const EARLIER: &str = "map.set('earlier', 2); void 0;";
    const STEP: &str = r#"
        let first = alias.next().value;
        map.clear();
        map.set('new', map);
        map.forEach(function(value, key, owner) {
            out(new Uint8Array([value === owner && key === 'new' ? 7 : 0]));
        });
        first[1] === 2 && alias.next().value[1] === map;
    "#;
    const CHECK: &str = r#"
        active === alias && active.first.value[0] === 'before' && active.next().done
            && done.next().done && map.size === 1 && map.get('new') === map;
    "#;

    let store = MemoryStore::new();
    let mut setup = store.begin(None).unwrap();
    create_map_iteration_compartment(
        &mut setup,
        1,
        &[Endowment {
            name: "out".into(),
            tag: 9,
        }],
    )
    .unwrap();
    for source in [SETUP, EARLIER, STEP, CHECK] {
        install(&mut setup, source);
    }
    assert_eq!(run(&mut setup, SETUP), Value::Undefined);
    assert!(matches!(
        setup.commit(
            NextHead {
                revision: "ready".into(),
                format_version: "7".into(),
                consumer: Vec::new(),
            },
            &[],
        ),
        Publication::Committed(_)
    ));

    let consumed = {
        let mut control = store.begin(Some("ready")).unwrap();
        assert_eq!(run(&mut control, EARLIER), Value::Undefined);
        let (DeliveryProgress::Quiescent { fuel }, Some(Evaluation::Completed(Value::Bool(true)))) =
            evaluate(&mut control, 1, STEP, BUDGET).unwrap()
        else {
            panic!("expected successful control");
        };
        fuel.consumed
    };

    let mut retry = store.begin(Some("ready")).unwrap();
    assert_eq!(run(&mut retry, EARLIER), Value::Undefined);
    assert!(matches!(
        evaluate(&mut retry, 1, STEP, consumed - 1).unwrap(),
        (DeliveryProgress::FuelExhausted { .. }, None)
    ));
    assert!(matches!(
        evaluate(&mut retry, 1, STEP, consumed).unwrap(),
        (DeliveryProgress::Quiescent { fuel }, Some(Evaluation::Completed(Value::Bool(true))))
            if fuel.consumed == consumed
    ));
    assert_eq!(run(&mut retry, CHECK), Value::Bool(true));
    let Publication::Committed(_) = retry.commit(
        NextHead {
            revision: "advanced".into(),
            format_version: "7".into(),
            consumer: Vec::new(),
        },
        &[],
    ) else {
        panic!("expected retry publication");
    };
    let head = store.snapshot().unwrap().unwrap();
    let outputs = store.batch(&head, "advanced").unwrap().unwrap();
    assert_eq!(outputs.len(), 1);
    assert_eq!(outputs[0].tag, 9);
    assert_eq!(outputs[0].payload, [7]);
}

#[test]
fn promise_all_resumes_a_suspended_map_loop_after_checkpoint() {
    const SETUP: &str = r#"
        let resolveInput;
        let input = new Promise(function (resolve) { resolveInput = resolve; });
        let map = new Map([['first', 4], ['second', 5]]);
        let observed = 0;
        let finished = false;
        async function collect() {
            for (const entry of map) {
                let values = await Promise.all([input, entry[1]]);
                observed = observed * 100 + values[0] * 10 + values[1];
            }
            finished = true;
        }
        collect();
        observed === 0 && !finished;
    "#;
    const RESOLVE: &str = "resolveInput(3);";
    const CHECK: &str = "finished && observed === 3435;";

    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_map_iteration_compartment(&mut group, 1, &[]).unwrap();
    for source in [SETUP, RESOLVE, CHECK] {
        install(&mut group, source);
    }
    assert_eq!(run(&mut group, SETUP), Value::Bool(true));
    assert!(matches!(
        group.commit(
            NextHead {
                revision: "pending".into(),
                format_version: MAP_ITERATION_FORMAT.into(),
                consumer: Vec::new(),
            },
            &[],
        ),
        Publication::Committed(_)
    ));
    let mut reopened = store.begin(Some("pending")).unwrap();
    assert_eq!(run(&mut reopened, RESOLVE), Value::Undefined);
    assert_eq!(run(&mut reopened, CHECK), Value::Bool(true));
}

#[test]
fn intrinsic_references_keep_guest_identity_after_restart() {
    use pigiron::vm::{create_bindings_compartment, create_iterator_compartment};

    const SETUP: &str = r#"
        var map = new Map();
        map.set(Map, Map);
        var holder = { alias: Map };
        Object.defineProperty(holder, 'peek', { get: Map });
        var child = Object.create(Map);
        function captureReceiver() { return () => this; }
        var read = captureReceiver.call(Map);
        [map, holder, child, read];
    "#;
    const CHECK: &str = r#"
        holder.alias === globalThis.Map && read() === Map
            && Object.getOwnPropertyDescriptor(holder, 'peek').get === Map
            && Object.getPrototypeOf(child) === Map
            && map.get(Map) === Map && map.get(holder.alias) === Map
            && map.set(holder.alias, Map) === map && map.size === 1;
    "#;
    const VISIT: &str = r#"
        let visitGood = false;
        map.forEach(function(value, key, owner) {
            visitGood = value === Map && key === Map && owner === map;
        });
        visitGood && map.values().next().value === Map
            && map.keys().next().value === Map;
    "#;
    const ITERATOR_SETUP: &str = r#"
        var iteratorKeys = new Map();
        iteratorKeys.set(Iterator, Iterator.prototype);
        void 0;
    "#;
    const ITERATOR_KEY: &str = r#"
        iteratorKeys.get(Iterator) === Iterator.prototype
            && !iteratorKeys.has(Map) && iteratorKeys.size === 1;
    "#;
    const ITERATOR_TRAVERSAL: &str = r#"
        let key = iteratorKeys.keys().next().value;
        key === Iterator && iteratorKeys.get(key) === Iterator.prototype;
    "#;
    const NAMED_MAP: &[u8] = b"\x07\x11Map";

    for (profile, format) in [
        (ScriptProfile::Bindings, "5"),
        (ScriptProfile::Iterators, "6"),
        (ScriptProfile::MapIteration, "7"),
    ] {
        let store = MemoryStore::new();
        let mut group = store.begin(None).unwrap();
        match profile {
            ScriptProfile::Bindings => create_bindings_compartment(&mut group, 1, &[]),
            ScriptProfile::Iterators => create_iterator_compartment(&mut group, 1, &[]),
            ScriptProfile::MapIteration => create_map_iteration_compartment(&mut group, 1, &[]),
            _ => unreachable!(),
        }
        .unwrap();
        let mut sources = vec![SETUP, CHECK];
        if profile.has_iterators() {
            sources.extend([ITERATOR_SETUP, ITERATOR_KEY]);
        }
        if profile == PROFILE {
            sources.extend([VISIT, ITERATOR_TRAVERSAL]);
        }
        for source in sources {
            let artifact = compile_artifact_for_profile(source, profile).unwrap();
            install_for_profile(&mut group, 1, &artifact, profile).unwrap();
        }

        let Value::Object(pair) = run(&mut group, SETUP) else {
            panic!("expected setup array");
        };
        if profile.has_iterators() {
            assert_eq!(run(&mut group, ITERATOR_SETUP), Value::Undefined);
        }
        let mut heap = pigiron::heap::Heap::new(&mut group);
        let [map, holder, child, read] = [b'0', b'1', b'2', b'3'].map(|index| {
            let Value::Object(id) = heap.get_property(pair, &[u16::from(index)]).unwrap() else {
                panic!("expected setup object");
            };
            id
        });
        let heap_point = |prefix, id: pigiron::heap::ObjectId, suffix: &[u8]| PointKey {
            space: Space::Heap,
            key: [[prefix].as_slice(), &id.to_bytes(), suffix].concat(),
        };
        assert_eq!(
            group.read(&[heap_point(7, child, &[])]).unwrap(),
            [Some(NAMED_MAP.to_vec())],
        );
        let entry_suffix = if profile == PROFILE {
            [0_u64.to_be_bytes().as_slice(), &[7, 1]].concat()
        } else {
            vec![7, 1]
        };
        group
            .stage_group(&[
                Change::Put(
                    heap_point(3, map, &entry_suffix),
                    [0_u64.to_be_bytes().as_slice(), NAMED_MAP].concat(),
                ),
                Change::Put(
                    heap_point(2, holder, b"\0a\0l\0i\0a\0s"),
                    NAMED_MAP.to_vec(),
                ),
                Change::Put(
                    heap_point(2, holder, b"\0p\0e\0e\0k"),
                    [[8, 0, NAMED_MAP.len() as u8].as_slice(), NAMED_MAP].concat(),
                ),
                Change::Put(
                    PointKey {
                        space: Space::Execution,
                        key: [b"script-arrow-this/".as_slice(), &read.to_bytes()].concat(),
                    },
                    NAMED_MAP.to_vec(),
                ),
            ])
            .unwrap();
        assert!(matches!(
            group.commit(
                NextHead {
                    revision: "intrinsics".into(),
                    format_version: format.into(),
                    consumer: vec![],
                },
                &[],
            ),
            Publication::Committed(_)
        ));

        let mut reopened = store.begin(Some("intrinsics")).unwrap();
        if profile == PROFILE {
            assert_eq!(run(&mut reopened, VISIT), Value::Bool(true));
            assert_eq!(run(&mut reopened, ITERATOR_TRAVERSAL), Value::Bool(true));
        }
        if profile.has_iterators() {
            assert_eq!(run(&mut reopened, ITERATOR_KEY), Value::Bool(true));
        }
        assert_eq!(run(&mut reopened, CHECK), Value::Bool(true));
    }
}
