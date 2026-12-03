//! Guest-observable Array callback behavior and native restart qualification.
#![cfg(all(
    feature = "browser-cli",
    feature = "native-sqlite",
    not(target_arch = "wasm32")
))]

use std::{env, fs, path::Path, process::Command};

use pigiron::{
    heap::Value,
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    sqlite::SqliteStore,
    store::{transfer::LogicalCheckpoint, MemoryStore, NextHead, Publication, Store, StoreGroup},
    vm::{
        create_array_callback_methods_compartment, evaluate, initialize_consumer_for_profile,
        open_consumer, run_delivery, DeliveryProgress, Endowment, Evaluation, Lineage,
    },
};

#[allow(dead_code)]
#[path = "support/cold.rs"]
mod cold;

const PROFILE: ScriptProfile = ScriptProfile::ArrayCallbackMethods49;
const LINEAGE: Lineage = Lineage::new([49; 32]);
const LINEAGE_HEX: &str = "3131313131313131313131313131313131313131313131313131313131313131";
const LIMIT: u64 = 1_000_000;
const TAG: u32 = 49;

fn create(group: &mut impl StoreGroup) {
    create_array_callback_methods_compartment(
        group,
        1,
        &[Endowment {
            name: "out".into(),
            tag: TAG,
        }],
    )
    .unwrap();
}

fn install(group: &mut impl StoreGroup, source: &str) {
    let artifact = compile_artifact_for_profile(source, PROFILE).unwrap();
    install_for_profile(group, 1, &artifact, PROFILE).unwrap();
}

fn check(group: &mut impl StoreGroup, source: &str) -> u64 {
    let result = evaluate(group, 1, source, LIMIT).unwrap();
    let (DeliveryProgress::Quiescent { fuel }, Some(Evaluation::Completed(Value::Bool(true)))) =
        result
    else {
        panic!("{result:?}");
    };
    assert_eq!(fuel.schedule, PROFILE.schedule());
    fuel.consumed
}

#[test]
fn all_five_capture_length_and_visit_live_sparse_properties() {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create(&mut group);
    let source = r#"
        (function () {
            function require(ok, code) { if (!ok) throw code; }
            function typeError(f) {
                try { f(); } catch (e) { return e instanceof TypeError; }
                return false;
            }
            const p = Array.prototype;
            let number = 0;
            for (const method of [p.forEach, p.some, p.every, p.map, p.filter]) {
                const sentinel = {};
                const mode = number++;
                const parent = {};
                Object.defineProperty(parent, '2', { value: undefined });
                const replacement = { get '4'() { throw sentinel; } };
                Object.defineProperty(replacement, '3', { value: 33 });
                const receiver = Object.create(parent);
                let order = '', observed = '';
                const thisArg = {};
                Object.defineProperty(receiver, 'length', {
                    configurable: true,
                    get() {
                        require(this === receiver, 1);
                        order += 'L';
                        return { valueOf() {
                            order += 'N';
                            receiver[5] = 55;
                            return 5.9;
                        } };
                    },
                });
                Object.defineProperty(receiver, '0', { get() {
                    order += 'G';
                    receiver[1] = 11;
                    return 7;
                } });
                Object.defineProperty(receiver, 'constructor', { get() { throw 2; } });
                const callback = function (value, index, object) {
                    require(this === thisArg && object === receiver && arguments.length === 3, 3);
                    observed += index + ':' + value + ',';
                    if (index === 0) {
                        delete receiver[1];
                        Object.defineProperty(receiver, 'length', { value: 1, writable: true });
                        require(p.some.call(receiver, (v, i) => v === 7 && i === 0), 4);
                        delete receiver[1];
                    }
                    if (index === 2) {
                        Object.setPrototypeOf(receiver, replacement);
                        receiver.length = 100;
                    }
                    if (index === 3) Object.setPrototypeOf(receiver, null);
                    return mode === 1 ? false : mode === 3 ? index : true;
                };
                const args = [callback, thisArg, sentinel];
                const result = mode === 0 ? method.call(receiver, ...args) :
                    mode === 1 ? method.apply(receiver, args) :
                    mode === 2 ? method.bind(receiver, ...args)() :
                    Reflect.apply(method, receiver, args);
                require(order === 'LNGG' && observed === '0:7,2:undefined,3:33,', 5);
                if (mode === 0) require(result === undefined, 6);
                if (mode === 1) require(result === false, 7);
                if (mode === 2) require(result === true, 8);
                if (mode === 3) require(result.length === 5 && result[0] === 0 &&
                    !(1 in result) && result[2] === 2 && result[3] === 3 && !(4 in result), 9);
                if (mode === 4) require(result.length === 3 && result[0] === 7 &&
                    (1 in result) && result[1] === undefined && result[2] === 33, 10);
                require(typeError(() => method.call(null, callback)), 11);
                require(typeError(() => method.call({length: 0}, 123)), 12);
                let caught;
                try { method.call({ get length() { throw sentinel; } }, 123); }
                catch (e) { caught = e; }
                require(caught === sentinel, 13);
            }
            let boxed, parts = '';
            p.forEach.call('\uD800A\uDC00', function (value, index, object) {
                if (index === 0) boxed = object;
                require(this === undefined && typeof object === 'object' && object === boxed, 14);
                parts += value;
            });
            require(parts === '\uD800A\uDC00' && boxed.length === 3, 15);
            const typed = new Uint8Array([9]);
            Object.setPrototypeOf(typed, {'2': 42});
            const wrapper = Object.create(typed);
            Object.defineProperty(wrapper, 'length', { value: 3 });
            const copy = p.map.call(wrapper, Boolean);
            return copy.length === 3 && copy[0] === true && !(1 in copy) && !(2 in copy);
        })();
    "#;
    install(&mut group, source);
    check(&mut group, source);
}

#[test]
fn predicates_and_species_observe_only_the_required_hooks() {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create(&mut group);
    let source = r#"
        (function () {
            function require(ok, code) { if (!ok) throw code; }
            function throws(f, kind) {
                try { f(); } catch (e) { return e instanceof kind; }
                return false;
            }
            const sentinel = {};
            const input = {length: 9007199254740991, '0': 1,
                get '1'() { throw 1; }, get constructor() { throw 2; }};
            const object = { valueOf() { throw 3; }, [Symbol.toPrimitive]() { throw 4; } };
            require(Array.prototype.some.call(input, () => object), 5);
            require(Array.prototype.some.call(input, async () => 0), 6);
            require(!Array.prototype.every.call(input, () => -0), 7);
            let failure;
            try { Array.prototype.forEach.call(input, () => { throw sentinel; }); }
            catch (e) { failure = e; }
            require(failure === sentinel, 8);
            const falsy = [0, -0, 0 / 0, '', 0n, false, null, undefined];
            require(!falsy.some(v => v) && [1n, object].every(v => v), 9);
            require(new Array(2).every(() => { throw 10; }) &&
                !new Array(2).some(() => { throw 11; }), 12);

            const p = Array.prototype;
            require(throws(() => p.map.call(input, 3), TypeError), 13);
            require(throws(() => p.map.call(input, Boolean), RangeError), 14);
            let plan = '';
            const maker = () => {};
            const custom = {};
            function Species(n) {
                require(new.target === Species, 15);
                plan += ':' + n;
                return custom;
            }
            const bound = Species.bind(null);
            // The bound wrapper has its own species. The target's getter is never used.
            Object.defineProperty(Species, Symbol.species, { get() { throw 16; } });
            Object.defineProperty(bound, Symbol.species, { get() {
                require(this === bound, 17);
                plan += 'B';
                return bound;
            } });
            Object.defineProperty(maker, Symbol.species, { get() {
                require(this === maker, 18);
                plan += 'S';
                return Species;
            } });
            // Bound construction replaces newTarget with the target.
            const b = [];
            Object.defineProperty(b, 'constructor', { value: bound });
            require(b.filter(Boolean) === custom && plan === 'B:0', 19);
            plan = '';

            const huge = new Array(4294967295);
            huge[0] = 11;
            Object.defineProperty(huge, 'constructor', { get() {
                require(this === huge, 20);
                plan += 'C';
                return maker;
            } });
            failure = undefined;
            try { huge.map((v, i) => { require(v === 11 && i === 0, 21); throw sentinel; }); }
            catch (e) { failure = e; }
            require(failure === sentinel && plan === 'CS:4294967295', 22);
            const ordinary = [1];
            Object.defineProperty(ordinary, 'constructor', { writable: true });
            for (const value of [null, false, 7, 'x']) {
                ordinary.constructor = value;
                require(throws(() => ordinary.map(Boolean), TypeError), 23);
            }
            for (const value of [undefined, { [Symbol.species]: null }, {}]) {
                ordinary.constructor = value;
                require(ordinary.map(Boolean)[0] === true, 24);
            }
            ordinary.constructor = { [Symbol.species]: () => {} };
            require(throws(() => ordinary.map(Boolean), TypeError), 25);
            const getter = Object.getOwnPropertyDescriptor(Array, Symbol.species).get;
            return getter.call('x') === 'x' && getter.call(maker) === maker &&
                getter.call(undefined) === undefined && getter.call(2n) === 2n;
        })();
    "#;
    install(&mut group, source);
    check(&mut group, source);
}

const SAVED: &str = r#"
    var savedEach = Array.prototype.forEach;
    var savedSome = Array.prototype.some;
    var savedEvery = Array.prototype.every;
    var savedMap = Array.prototype.map;
    var savedFilter = Array.prototype.filter;
    var savedSpecies = Object.getOwnPropertyDescriptor(Array, Symbol.species).get;
    var backing = { get '0'() { throw 90; } };
    var result = Object.create(backing);
    var input = [5, 6];
    var trace = '';
    Object.defineProperty(result, '0', { configurable: true, get() { throw 91; } });
    Object.defineProperty(result, '1', { value: 70, writable: true });
    function Species(n) {
        trace += n;
        out(new Uint8Array([n]));
        return result;
    }
    Object.defineProperty(input, 'constructor', { value: { [Symbol.species]: Species } });
    var boundFilter = savedFilter.bind(input);
    var replay = ((map, each, filter) => () => {
        if (map !== savedMap || each !== savedEach || filter !== savedFilter) throw 92;
        let typeError = false;
        try {
            boundFilter((value, index) => {
                trace += value;
                if (index === 0) {
                    input[0] = 99;
                    Promise.resolve().then(() => out(new Uint8Array([44])));
                }
                out(new Uint8Array([value]));
                return true;
            });
        } catch (e) { typeError = e instanceof TypeError; }
        if (!typeError) throw 93;
    })(savedMap, savedEach, savedFilter);
"#;

const MARK: &str = "out(new Uint8Array([88]));";
const REPLAY: &str = "replay();";
const VERIFY: &str = r#"
    (function () {
        const p = Array.prototype, d = Object.getOwnPropertyDescriptor(result, '0');
        const getter = Object.getOwnPropertyDescriptor(Array, Symbol.species).get;
        return savedSome === p.some && savedEvery === p.every && savedFilter === p.filter &&
            savedEach === p.forEach && savedMap === p.map && savedSpecies === getter &&
            savedSome.call([1], Boolean) && savedEvery.call([1], Boolean) &&
            savedSpecies.call(result) === result && Reflect.ownKeys(result).join(',') === '0,1' &&
            Object.getPrototypeOf(result) === backing && d.value === 5 &&
            d.writable && d.enumerable && d.configurable && result[1] === 70 &&
            input[0] === 99 && input.length === 2 && trace === '056';
    })();
"#;

fn publish(group: impl StoreGroup, revision: &str) {
    let format_version = group.checkpoint_format().to_owned();
    let result = group.commit(
        NextHead {
            revision: revision.into(),
            format_version,
            consumer: vec![],
        },
        &[],
    );
    assert!(matches!(result, Publication::Committed(_)), "{result:?}");
}

fn deliver(group: &mut impl StoreGroup, source: &str, budget: u64) -> u64 {
    let progress = run_delivery(group, 1, source, budget).unwrap();
    let DeliveryProgress::Quiescent { fuel } = progress else {
        panic!("{progress:?}");
    };
    fuel.consumed
}

fn replay(group: &mut impl StoreGroup, expected: Option<u64>) -> u64 {
    deliver(group, MARK, LIMIT);
    if let Some(exact) = expected {
        let progress = run_delivery(group, 1, REPLAY, exact - 1).unwrap();
        assert!(
            matches!(progress, DeliveryProgress::FuelExhausted { .. }),
            "{progress:?}"
        );
    }
    let consumed = deliver(group, REPLAY, expected.unwrap_or(LIMIT));
    if let Some(exact) = expected {
        assert_eq!(consumed, exact);
    }
    check(group, VERIFY);
    consumed
}

fn seed(group: &mut impl StoreGroup, consumer: bool) {
    if consumer {
        initialize_consumer_for_profile(group, LINEAGE, PROFILE).unwrap();
    }
    create(group);
    for source in [SAVED, MARK, REPLAY, VERIFY] {
        install(group, source);
    }
    deliver(group, SAVED, LIMIT);
}

fn check_batch(store: &impl Store) {
    let head = store.snapshot().unwrap().unwrap();
    let batch = store.batch(&head, "reply").unwrap().unwrap();
    let payloads = [88, 0, 5, 6, 44];
    assert_eq!(batch.len(), payloads.len());
    for (ordinal, (record, payload)) in batch.iter().zip(payloads).enumerate() {
        assert_eq!(record.tag, TAG);
        assert_eq!(record.ordinal, ordinal as u64);
        assert_eq!(record.payload, [payload]);
    }
}

#[test]
#[ignore = "fresh subprocess entry for Array callback SQLite tests"]
fn array49_checkpoint_child() {
    let database = env::var_os("PIGIRON_ARRAY49_DATABASE").unwrap();
    let store = SqliteStore::open(database).unwrap();
    let file = env::var_os("PIGIRON_ARRAY49_TRANSFER").unwrap();
    let image = serde_json::from_slice(&fs::read(file).unwrap()).unwrap();
    if store.snapshot().unwrap().is_none() {
        let checkpoint = LogicalCheckpoint::from_json(&image, LINEAGE_HEX).unwrap();
        store.import_transfer(&checkpoint, LINEAGE_HEX).unwrap();
    }
    assert_eq!(store.export_transfer(LINEAGE_HEX).unwrap().to_json(), image);
    let head = store.snapshot().unwrap().unwrap();
    let budget = env::var("PIGIRON_ARRAY49_FUEL").unwrap().parse().unwrap();
    match head.format_version.as_str() {
        "49" => {
            let mut group = store.begin(Some(&head.revision)).unwrap();
            replay(&mut group, Some(budget));
            publish(group, "reply");
        }
        "49+consumer-invoke-1" => {
            let mut group = open_consumer(&store, &head, LINEAGE).unwrap();
            replay(&mut group, Some(budget));
            publish(group, "reply");
        }
        format => panic!("unexpected Array49 format {format}"),
    }
    check_batch(&store);
}

fn child(path: &Path, file: &Path, budget: u64) {
    let output = Command::new(env::current_exe().unwrap())
        .args(["--exact", "array49_checkpoint_child", "--ignored"])
        .env("PIGIRON_ARRAY49_DATABASE", path)
        .env("PIGIRON_ARRAY49_TRANSFER", file)
        .env("PIGIRON_ARRAY49_FUEL", budget.to_string())
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

fn retained_callables_replay_after_restart_and_transfer(consumer: bool) {
    let memory = MemoryStore::new();
    let mut group = memory.begin(None).unwrap();
    seed(&mut group, consumer);
    let exact = replay(&mut group, None);
    publish(group, "reply");
    check_batch(&memory);

    let fixture = cold::Fixture::new();
    let path = fixture.path();
    let store = SqliteStore::open(&path).unwrap();
    let mut group = store.begin(None).unwrap();
    seed(&mut group, consumer);
    publish(group, "saved");
    let format = if consumer {
        "49+consumer-invoke-1"
    } else {
        "49"
    };
    let image = store
        .export_transfer(LINEAGE_HEX)
        .unwrap_or_else(|error| panic!("export of {format} checkpoint: {error:?}"))
        .to_json();
    assert_eq!(image["head"]["formatVersion"], format);
    for name in [
        "Array.prototype.forEach",
        "Array.prototype.some",
        "Array.prototype.every",
        "Array.prototype.map",
        "Array.prototype.filter",
        "Array.get [@@species]",
    ] {
        let reference = [b"\x07\x11".as_slice(), name.as_bytes()].concat();
        assert!(
            image["points"].as_array().unwrap().iter().any(|point| {
                let value: Vec<u8> = serde_json::from_value(point[1].clone()).unwrap();
                value.ends_with(&reference)
            }),
            "{name}"
        );
    }
    let file = path.with_extension("json");
    fs::write(&file, serde_json::to_vec(&image).unwrap()).unwrap();
    drop(store);

    child(&path, &file, exact);
    let imported = cold::Fixture::new();
    child(&imported.path(), &file, exact);
    let original = SqliteStore::open(&path)
        .unwrap()
        .export_transfer(LINEAGE_HEX)
        .unwrap()
        .to_json();
    let restored = SqliteStore::open(imported.path())
        .unwrap()
        .export_transfer(LINEAGE_HEX)
        .unwrap()
        .to_json();
    for key in ["head", "lineage", "points", "batches"] {
        assert_eq!(original[key], restored[key], "{key}");
    }
    fs::remove_file(file).unwrap();
}

#[test]
fn base_checkpoint_replays_after_restart_and_transfer() {
    retained_callables_replay_after_restart_and_transfer(false);
}

#[test]
fn consumer_checkpoint_replays_after_restart_and_transfer() {
    retained_callables_replay_after_restart_and_transfer(true);
}

#[test]
fn exact_subcall_costs_match_the_frozen_null_prototype_witnesses() {
    // Identical outer bytecode for every probe. The empty forEach row
    // calibrates the overhead outside the native callback subcall.
    const CALL: &str = "method.call(input, Boolean);";
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create(&mut group);
    install(&mut group, CALL);
    let mut outer = None;
    for (setup, expected) in [
        ("length:0", [4, 4, 4, 6, 6]),
        ("length:1", [6, 6, 6, 8, 8]),
        ("length:1, '0':1", [8, 9, 9, 11, 12]),
        ("length:1, '0':0", [8, 9, 9, 11, 11]),
        ("length:2, '0':1", [10, 9, 11, 13, 14]),
        ("length:2, '0':0", [10, 11, 9, 13, 13]),
    ] {
        for (method, native) in ["forEach", "some", "every", "map", "filter"]
            .into_iter()
            .zip(expected)
        {
            let source = format!(
                "globalThis.method = Array.prototype.{method};\n\
                 globalThis.input = {{{setup}}};\n\
                 Object.setPrototypeOf(input, null);"
            );
            install(&mut group, &source);
            deliver(&mut group, &source, LIMIT);
            let consumed = deliver(&mut group, CALL, LIMIT);
            let overhead = *outer.get_or_insert_with(|| consumed - 4);
            let exact = overhead + native;
            assert_eq!(consumed, exact, "{method} on {{{setup}}}");
            let short = run_delivery(&mut group, 1, CALL, exact - 1).unwrap();
            assert!(
                matches!(short, DeliveryProgress::FuelExhausted { .. }),
                "{method} on {{{setup}}}: {short:?}"
            );
            assert_eq!(deliver(&mut group, CALL, exact), exact);
        }
    }
}

#[test]
fn defines_against_live_result_descriptors_and_integer_indexed_bounds() {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create(&mut group);
    let source = r#"
        (function () {
            function require(ok, code) { if (!ok) throw code; }
            function setResult(input, result) {
                function Species() { return result; }
                Object.defineProperty(input, 'constructor', { value: { [Symbol.species]: Species } });
            }
            function typeError(callback) {
                try { callback(); } catch (e) { return e instanceof TypeError; }
                return false;
            }
            const input = [8, 3];
            setResult(input, input);
            let observed;
            const aliased = input.map((value, index) => {
                if (index === 0) input[1] = 51;
                else observed = value;
                return value + 1;
            });
            require(aliased === input && observed === 51 && input[0] === 9 && input[1] === 52, 1);

            let setterCalls = 0;
            const prototype = { set '0'(v) { setterCalls++; throw 2; } };
            const ordinary = Object.create(prototype);
            const single = [7];
            setResult(single, ordinary);
            require(single.map(v => v + 1) === ordinary && ordinary[0] === 8 &&
                setterCalls === 0 && !('length' in ordinary), 3);

            const sealed = {};
            Object.defineProperty(sealed, '0', { configurable: true, value: 0 });
            Object.preventExtensions(sealed);
            const pair = [4, 5];
            setResult(pair, sealed);
            require(typeError(() => pair.map(v => v)) && sealed[0] === 4 && !('1' in sealed), 4);
            const descriptor = Object.getOwnPropertyDescriptor(sealed, '0');
            require(descriptor.enumerable && descriptor.configurable && descriptor.writable, 5);

            const blocked = [];
            Object.defineProperty(blocked, 'length', { writable: false });
            const blockedInput = [7];
            setResult(blockedInput, blocked);
            require(typeError(() => blockedInput.map(Boolean)) && blocked.length === 0, 6);
            const growing = [];
            const sparse = [,,5];
            setResult(sparse, growing);
            require(sparse.map(v => v) === growing && growing.length === 3 &&
                !(0 in growing) && !(1 in growing) && growing[2] === 5, 7);

            const typed = new Uint8Array(1);
            const typedInput = [1, 2];
            let conversions = '';
            setResult(typedInput, typed);
            require(typeError(() => typedInput.map(v => ({
                valueOf() { conversions += v; return 257; }
            }))) && conversions === '1' && typed[0] === 1 && !(1 in typed), 8);

            const immutable = [1];
            setResult(immutable, Array.prototype);
            return typeError(() => immutable.map(Boolean));
        })();
    "#;
    install(&mut group, source);
    check(&mut group, source);
}
