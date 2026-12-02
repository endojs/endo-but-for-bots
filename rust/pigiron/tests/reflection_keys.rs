//! Guest reflection behavior and independent storage-boundary accounting.

use pigiron::{
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    store::{
        Change, MemoryStore, NextHead, Output, PointKey, Publication, Space, Store, StoreError,
        StoreErrorKind, StoreGroup, REFLECTION_KEYS_FORMAT,
    },
    vm::{
        create_reflection_keys_compartment, run_delivery, DeliveryProgress, Endowment,
        FuelAccounting,
    },
};

const BUDGET: u64 = 2_000_000;
const TAG: u32 = 12;

fn install(group: &mut impl StoreGroup, sources: &[&str]) {
    let profile = ScriptProfile::ReflectionKeys;
    for source in sources {
        let artifact = compile_artifact_for_profile(source, profile)
            .unwrap_or_else(|error| panic!("compile {:.80}: {error:?}", source));
        install_for_profile(group, 1, &artifact, profile).unwrap();
    }
}

fn provision(group: &mut impl StoreGroup) {
    create_reflection_keys_compartment(
        group,
        1,
        &[Endowment {
            name: "emit".into(),
            tag: TAG,
        }],
    )
    .unwrap();
}

fn complete(progress: DeliveryProgress) -> FuelAccounting {
    let DeliveryProgress::Quiescent { fuel } = progress else {
        panic!("expected quiescence, got {progress:?}");
    };
    assert_eq!(fuel.schedule, "pigiron-script-work-12");
    assert_eq!(fuel.initial, fuel.consumed + fuel.remaining);
    fuel
}

fn run(group: &mut impl StoreGroup, source: &str) -> FuelAccounting {
    complete(run_delivery(group, 1, source, BUDGET).unwrap())
}

fn publish(group: impl StoreGroup, revision: &str) {
    assert!(matches!(
        group.commit(
            NextHead {
                revision: revision.into(),
                format_version: REFLECTION_KEYS_FORMAT.into(),
                consumer: Vec::new(),
            },
            &[]
        ),
        Publication::Committed(_)
    ));
}

fn outputs(store: &impl Store, revision: &str) -> Vec<Vec<u8>> {
    let head = store.snapshot().unwrap().unwrap();
    store
        .batch(&head, revision)
        .unwrap()
        .unwrap_or_default()
        .into_iter()
        .map(|record| {
            assert_eq!(record.tag, TAG);
            record.payload
        })
        .collect()
}

fn check_guest(source: &str, expected: Vec<Vec<u8>>) {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    provision(&mut group);
    install(&mut group, &[source]);
    run(&mut group, source);
    publish(group, "checked");
    assert_eq!(outputs(&store, "checked"), expected);
}

#[test]
fn receiver_and_primitive_coercion_use_utf16_and_fresh_arrays() {
    check_guest(
        r#"
        const names = Object.getOwnPropertyNames, symbols = Object.getOwnPropertySymbols;
        function typeError(f, x, omit) {
            try { if (omit) f(); else f(x); }
            catch (e) { return e instanceof TypeError; }
            return false;
        }
        let count = 0;
        const receiver = {};
        Object.defineProperty(receiver, 'constructor', { get: function () { count++; throw 92; } });
        const target = { own: 1 };
        let a = names.call(receiver, target, 'ignored');
        let b = names.call(null, target);
        const c = names('\uD800'), pair = names('\uD83D\uDE00');
        const resultDesc = Object.getOwnPropertyDescriptor(a, '0');
        let d = symbols.call(receiver, '\uD800');
        a[0] = 'changed';
        delete a[0];
        d[0] = Symbol.iterator;
        emit(new Uint8Array([
            typeError(names, null, false), typeError(names, undefined, false),
            typeError(symbols, null, false), typeError(symbols, undefined, true),
            names(5).length === 0 && names(false).length === 0
                && names(Symbol.iterator).length === 0 && symbols(5).length === 0,
            c.join(',') === '0,length' && pair.join(',') === '0,1,length'
                && names('').join(',') === 'length',
            a !== b && b.join(',') === 'own' && !(0 in a)
                && Object.getPrototypeOf(a) === Array.prototype
                && Object.getPrototypeOf(d) === Array.prototype,
            resultDesc.value === 'own' && resultDesc.writable && resultDesc.enumerable
                && resultDesc.configurable && d[0] === Symbol.iterator,
            count === 0
        ]));
    "#,
        vec![vec![1; 9]],
    );
}

#[test]
fn own_order_filters_both_key_types_and_does_not_call_guest_code() {
    check_guest(
        r#"
        const names = Object.getOwnPropertyNames, symbols = Object.getOwnPropertySymbols;
        let calls = 0;
        const parent = { inherited: true };
        Object.defineProperty(parent, '0', { set: function (value) { calls++; throw 90; } });
        const o = Object.create(parent);
        o.z = 1;
        o['4294967295'] = 2;
        o['-0'] = 3;
        o['01'] = 4;
        o['10'] = 5;
        o['2'] = 6;
        o['4294967294'] = 7;
        o['\uDFFF'] = 8;
        Object.defineProperty(o, 'hidden', { get: function () { calls++; throw 91; } });
        Object.defineProperty(o, '0', { value: 0, configurable: true });
        Object.defineProperty(o, 'constructor', { get: function () { calls++; throw 92; } });
        o[Symbol.iterator] = 10;
        Object.defineProperty(o, Symbol.species, { get: function () { calls++; throw 93; } });
        delete o.z;
        o.z = 11;
        o['-0'] = 12;
        delete o[Symbol.iterator];
        o[Symbol.iterator] = 13;

        const n = names(o), s = symbols(o), k = Object.keys(o), both = Reflect.ownKeys(o);
        const expected = '0|2|10|4294967294|4294967295|-0|01|\uDFFF|hidden|constructor|z';
        const expectedEnum = '2|10|4294967294|4294967295|-0|01|\uDFFF|z';
        let bothOrder = both.length === n.length + 2;
        for (let i = 0; i < n.length; i++) bothOrder = bothOrder && both[i] === n[i];
        emit(new Uint8Array([
            n.join('|') === expected, k.join('|') === expectedEnum,
            s.length === 2 && s[0] === Symbol.species && s[1] === Symbol.iterator,
            bothOrder && both[n.length] === s[0] && both[n.length + 1] === s[1],
            calls === 0
        ]));
    "#,
        vec![vec![1; 5]],
    );
}

#[test]
fn exotic_keys_and_canonical_descriptors_reflect_in_manifest_order() {
    check_guest(
        r#"
        const names = Object.getOwnPropertyNames, symbols = Object.getOwnPropertySymbols;
        const dense = [10, 20], sparse = [];
        sparse.length = 4000000000;
        sparse[8] = 8;
        sparse[2] = 2;
        Object.defineProperty(sparse, '1', { value: 1 });
        sparse.tail = 4;
        Object.defineProperty(sparse, Symbol.iterator, { value: 5 });
        const str = new String('\uD800\uDC00');
        str[8] = 8;
        str.note = 4;
        Object.defineProperty(str, Symbol.iterator, { value: 5 });
        const view = new Uint8Array(3);
        view[1] = 99;
        view.note = 4;
        Object.defineProperty(view, Symbol.iterator, { value: 5 });
        let methodsOK = true;
        const methods = ['getOwnPropertyNames', 'getOwnPropertySymbols'];
        for (const method of methods) {
            const f = Object[method];
            const len = Object.getOwnPropertyDescriptor(f, 'length');
            const ownName = Object.getOwnPropertyDescriptor(f, 'name');
            const onObject = Object.getOwnPropertyDescriptor(Object, method);
            methodsOK = methodsOK && names(f).join(',') === 'length,name'
                && symbols(f).length === 0
                && Object.getPrototypeOf(f) === Object.getPrototypeOf(Object)
                && !Object.isExtensible(f)
                && len.value === 1 && !len.writable && !len.enumerable && !len.configurable
                && ownName.value === method && !ownName.writable && !ownName.enumerable && !ownName.configurable
                && onObject.value === f && !onObject.writable
                && !onObject.enumerable && !onObject.configurable;
        }
        const expected = 'length,name,prototype,create,defineProperty,freeze,getOwnPropertyDescriptor,' +
            'getOwnPropertyNames,getOwnPropertySymbols,getPrototypeOf,isExtensible,isFrozen,keys,' +
            'preventExtensions,setPrototypeOf';
        let stopped = 0;
        try { new names({}); } catch (e) { if (e instanceof TypeError) stopped++; }
        try { new symbols({}); } catch (e) { if (e instanceof TypeError) stopped++; }
        emit(new Uint8Array([
            names(dense).join(',') === '0,1,length',
            names(sparse).join(',') === '1,2,8,length,tail'
                && symbols(sparse)[0] === Symbol.iterator && Object.keys(sparse).join(',') === '2,8,tail',
            names(str).join(',') === '0,1,8,length,note' && symbols(str)[0] === Symbol.iterator,
            names(view).join(',') === '0,1,2,note' && symbols(view)[0] === Symbol.iterator,
            names(Object).join(',') === expected && symbols(Object).length === 0,
            names !== symbols && methodsOK,
            stopped === 2
        ]));
    "#,
        vec![vec![1; 7]],
    );
}

#[test]
fn reflection_preserves_frozen_to_string_and_reports_mutable_descriptor_fields() {
    check_guest(
        r#"
        function Instance() {}
        function own() { return 'own'; }
        const original = Object.prototype.toString;
        const desc = Object.getOwnPropertyDescriptor(Object.prototype, 'toString');
        let inheritedFailure = false;
        try { Instance.prototype.toString = own; }
        catch (e) { inheritedFailure = e instanceof TypeError; }

        const instance = new Instance();
        Object.defineProperty(instance, 'toString', { value: own, writable: true, configurable: true });
        const fields = Object.getOwnPropertyNames(desc);
        const found = Object.getOwnPropertyNames(Object.prototype);
        let present = false;
        for (const key of found) if (key === 'toString') present = true;
        const frozen = desc.value === original && !desc.writable && !desc.enumerable && !desc.configurable;
        desc.value = own;
        const after = Object.getOwnPropertyDescriptor(Object.prototype, 'toString');
        emit(new Uint8Array([
            inheritedFailure && present && frozen,
            fields.length === 4 && fields[0] === Reflect.ownKeys(desc)[0]
                && fields[1] === Reflect.ownKeys(desc)[1] && fields[2] === Reflect.ownKeys(desc)[2]
                && fields[3] === Reflect.ownKeys(desc)[3]
                && Object.getOwnPropertySymbols(desc).length === 0,
            desc.value === own && after.value === original && !after.writable,
            instance.toString() === 'own' && ({}).toString === original
        ]));
    "#,
        vec![vec![1; 4]],
    );
}

#[derive(Debug, PartialEq, Eq)]
struct Read {
    key: PointKey,
    bound: Option<usize>,
    bytes: usize,
}

#[derive(Debug, Default, PartialEq, Eq)]
struct Trace {
    reads: Vec<Read>,
    put_keys: Vec<PointKey>,
    output_count: usize,
    discarded: bool,
}

struct Observed<'a, G> {
    group: &'a mut G,
    trace: Trace,
}

impl<G: StoreGroup> Observed<'_, G> {
    fn changes(&mut self, changes: &[Change]) {
        for change in changes {
            if let Change::Put(key, _) = change {
                self.trace.put_keys.push(key.clone());
            }
        }
    }

    fn reading(&mut self, key: &PointKey, bound: Option<usize>, value: Option<&Vec<u8>>) {
        self.trace.reads.push(Read {
            key: key.clone(),
            bound,
            bytes: value.map_or(0, Vec::len),
        });
    }
}

impl<G: StoreGroup> StoreGroup for Observed<'_, G> {
    fn checkpoint_format(&self) -> &str {
        self.group.checkpoint_format()
    }

    fn fail_group(&mut self) {
        self.group.fail_group();
    }

    fn stage_group(&mut self, changes: &[Change]) -> Result<(), StoreError> {
        self.changes(changes);
        self.group.stage_group(changes)
    }

    fn begin_delivery(&mut self) -> Result<(), StoreError> {
        self.group.begin_delivery()
    }

    fn stage(&mut self, changes: &[Change], outputs: &[Output]) -> Result<(), StoreError> {
        self.changes(changes);
        self.trace.output_count += outputs.len();
        self.group.stage(changes, outputs)
    }

    fn read(&mut self, keys: &[PointKey]) -> Result<Vec<Option<Vec<u8>>>, StoreError> {
        let values = self.group.read(keys)?;
        for (key, value) in keys.iter().zip(&values) {
            self.reading(key, None, value.as_ref());
        }
        Ok(values)
    }

    fn read_bounded(
        &mut self,
        key: &PointKey,
        max_bytes: usize,
    ) -> Result<Option<Vec<u8>>, StoreError> {
        let value = self
            .group
            .read_bounded(key, max_bytes)
            .inspect_err(|error| {
                eprintln!("bounded read {key:?} with limit {max_bytes} failed: {error:?}");
            })?;
        self.reading(key, Some(max_bytes), value.as_ref());
        Ok(value)
    }

    fn finish_delivery(&mut self) -> Result<(), StoreError> {
        self.group.finish_delivery()
    }

    fn discard_delivery(&mut self) -> Result<(), StoreError> {
        self.trace.discarded = true;
        self.group.discard_delivery()
    }

    fn discard(self) -> Result<(), StoreError> {
        unreachable!("the fixture owns the group")
    }

    fn commit(self, _next: NextHead, _retire: &[String]) -> Publication {
        unreachable!("the fixture owns the group")
    }
}

fn measure(
    group: &mut impl StoreGroup,
    source: &str,
    budget: u64,
) -> (Result<DeliveryProgress, StoreError>, Trace) {
    let mut observed = Observed {
        group,
        trace: Trace::default(),
    };
    let progress = run_delivery(&mut observed, 1, source, budget);
    (progress, observed.trace)
}

const APPLY: &str = "result = reflect(arg);";
const SETUP_METER: &str = r#"
    let result, arg, reflect;
    function identity(value) { return value; }
    let names = Object.getOwnPropertyNames, symbols = Object.getOwnPropertySymbols;
"#;

#[test]
fn supplemental_fuel_is_paid_for_selected_width_and_virtual_keys() {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    provision(&mut group);
    let long = "x".repeat(65);
    let selectors = [
        "arg = '\\uD83D\\uDE00'; reflect = names;".to_owned(),
        "reflect = symbols;".to_owned(),
        format!("arg = {{ '{long}': 1 }}; arg[Symbol.iterator] = 2; reflect = names;"),
        "reflect = symbols;".to_owned(),
        "arg = {}; reflect = names;".to_owned(),
        "arg = { '': 0 }; reflect = names;".to_owned(),
        format!("arg = {{ '{}': 0 }}; reflect = names;", "x".repeat(64)),
        format!("arg = {{ '{long}': 0 }}; reflect = names;"),
    ];
    let mut sources = vec![SETUP_METER, APPLY];
    sources.extend(selectors.iter().map(String::as_str));
    install(&mut group, &sources);
    run(&mut group, SETUP_METER);
    let consumed: Vec<_> = selectors
        .iter()
        .map(|select| {
            run(&mut group, select);
            run(&mut group, APPLY).consumed
        })
        .collect();
    println!("per-call fuel {consumed:?}");
    assert_eq!(consumed[0] - consumed[1], 9, "three virtual names");
    assert_eq!(
        consumed[2] - consumed[3],
        2,
        "65-unit string and one symbol"
    );
    assert_eq!(consumed[5] - consumed[4], 2, "scan and insert empty key");
    assert_eq!(consumed[6] - consumed[5], 1, "64-unit surcharge");
    assert_eq!(consumed[7] - consumed[6], 1, "65-unit surcharge");
}

#[test]
fn virtual_count_preflight_discards_and_exact_budget_retry_publishes_once() {
    let part = "x".repeat(32_768);
    let seed = format!(
        "let part = '{part}'; let arg = new String(part + part); arg.x = 1; let returned = 'old';"
    );
    const STOP: &str = "emit(new Uint8Array([91])); returned = Object.getOwnPropertyNames(arg);";
    const OUTPUT_ONLY: &str = "emit(new Uint8Array([91]));";
    const SMALL: &str = "delete arg.x; arg = new String('xy');";
    const FINISH: &str = "emit(new Uint8Array([17])); returned = Object.getOwnPropertyNames(arg);";
    const CHECK_OLD: &str = "emit(new Uint8Array([returned === 'old', arg.x === 1]));";
    const CHECK_DONE: &str = "emit(new Uint8Array([returned.join(',') === '0,1,length']));";

    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    provision(&mut group);
    install(
        &mut group,
        &[
            &seed,
            STOP,
            OUTPUT_ONLY,
            SMALL,
            FINISH,
            CHECK_OLD,
            CHECK_DONE,
        ],
    );
    run(&mut group, &seed);
    publish(group, "seed");

    let mut baseline = store.begin(Some("seed")).unwrap();
    let (progress, output_only) = measure(&mut baseline, OUTPUT_ONLY, BUDGET);
    complete(progress.unwrap());
    baseline.discard().unwrap();
    let mut group = store.begin(Some("seed")).unwrap();
    let (progress, failed) = measure(&mut group, STOP, BUDGET);
    let DeliveryProgress::ResourceExhausted { fuel, .. } = progress.as_ref().unwrap() else {
        panic!("expected virtual preflight quota: {progress:?}");
    };
    assert!(failed.discarded);
    assert_eq!(failed.output_count, 1);
    assert_eq!(
        failed
            .reads
            .iter()
            .filter(|read| read.key.space == Space::Heap && read.key.key.first() == Some(&0x0b))
            .count(),
        1
    );
    let allocation_count = failed
        .put_keys
        .iter()
        .filter(|key| key.space == Space::Allocation && key.key == b"object")
        .count();
    println!(
        "virtual count rejection fuel {}, staged allocations {}",
        fuel.consumed, allocation_count
    );
    // The attempted probe stages only allocations shared with emitting the marker.
    assert_eq!(
        allocation_count,
        output_only
            .put_keys
            .iter()
            .filter(|key| key.space == Space::Allocation && key.key == b"object")
            .count()
    );
    run(&mut group, CHECK_OLD);
    run(&mut group, SMALL);
    publish(group, "small");
    assert_eq!(outputs(&store, "small"), [vec![1, 1]]);

    let mut control = store.begin(Some("small")).unwrap();
    let exact = run(&mut control, FINISH).consumed;
    control.discard().unwrap();
    let mut group = store.begin(Some("small")).unwrap();
    let (progress, failed) = measure(&mut group, FINISH, exact - 1);
    assert!(matches!(
        progress.unwrap(),
        DeliveryProgress::FuelExhausted { .. }
    ));
    assert!(failed.discarded);
    assert_eq!(failed.output_count, 1);
    let fuel = complete(run_delivery(&mut group, 1, FINISH, exact).unwrap());
    assert_eq!(fuel.remaining, 0);
    run(&mut group, CHECK_DONE);
    publish(group, "retry");
    assert_eq!(outputs(&store, "retry"), [vec![17], vec![1]]);
    println!(
        "complete retry {exact} fuel; failed attempt staged {} puts",
        failed.put_keys.len()
    );
}

const COLD_SETUP: &str = r#"
    let result;
    let input = [];
    input.length = 4000000000;
    input[8] = 8;
    Object.defineProperty(input, '2', { value: 2 });
"#;
const REFLECT: &str = "result = Object.getOwnPropertyNames(input);";
const COLD_CHECK: &str = "emit(new Uint8Array([
    input.length === 4000000000 && !(3 in input),
    Object.getOwnPropertyNames(result).join(',') === '0,1,2,3,length',
    result.join(',') === '2,8,length,tail'
]));";

fn cold_payload_lengths<S: Store>(open: impl Fn() -> S, width: usize) -> (FuelAccounting, Trace) {
    let store = open();
    let mut group = store.begin(None).unwrap();
    provision(&mut group);
    let value = format!("input.tail = '{}';", "v".repeat(width));
    install(&mut group, &[COLD_SETUP, &value, REFLECT, COLD_CHECK]);
    run(&mut group, COLD_SETUP);
    run(&mut group, &value);
    publish(group, "seed");
    drop(store);

    let store = open();
    let head = store.snapshot().unwrap().unwrap();
    let mut group = store.begin(Some("seed")).unwrap();
    let (progress, trace) = measure(&mut group, REFLECT, BUDGET);
    let fuel = complete(progress.unwrap());
    let slots: Vec<_> = trace
        .reads
        .iter()
        .filter(|read| read.key.space == Space::Heap && read.key.key.first() == Some(&0x0b))
        .collect();
    assert_eq!(slots.len(), 3);
    let id = &slots[0].key.key[1..9];
    let input_reads: Vec<_> = trace
        .reads
        .iter()
        .filter(|read| read.key.space == Space::Heap && read.key.key.get(1..9) == Some(id))
        .collect();
    assert!(
        !input_reads
            .iter()
            .any(|read| matches!(read.key.key[0], 2 | 7 | 8 | 22)),
        "unexpected payload, prototype, or flag read: {input_reads:?}"
    );
    let reversals: Vec<_> = input_reads
        .iter()
        .filter(|read| read.key.key[0] == 0x0c)
        .collect();
    assert_eq!(reversals.len(), 3);
    assert!(slots
        .into_iter()
        .chain(reversals.into_iter().copied())
        .all(|read| read.bound.is_some()));
    let descriptor_key = PointKey {
        space: Space::Heap,
        key: [&[2], id, &[0, b't', 0, b'a', 0, b'i', 0, b'l']].concat(),
    };
    let packed = store.read(&head, &[descriptor_key]).unwrap();
    let bytes = packed[0].as_ref().unwrap().len();
    assert!(bytes > 2 * width);
    println!(
        "cold sparse array, {bytes} descriptor bytes, {} fuel, {} read points, {} payload bytes",
        fuel.consumed,
        trace.reads.len(),
        trace.reads.iter().map(|read| read.bytes).sum::<usize>()
    );
    publish(group, "reflected");
    drop(store);

    let store = open();
    let mut group = store.begin(Some("reflected")).unwrap();
    run(&mut group, COLD_CHECK);
    publish(group, "checked");
    assert_eq!(outputs(&store, "checked"), [vec![1, 1, 1]]);
    (fuel, trace)
}

#[test]
fn cold_sparse_input_cost_depends_on_key_count_and_result_is_indexed() {
    let small = MemoryStore::new();
    let large = MemoryStore::new();
    assert_eq!(
        cold_payload_lengths(|| small.clone(), 1),
        cold_payload_lengths(|| large.clone(), 32_768),
    );
}

#[cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]
#[test]
fn sparse_and_dense_arrays_survive_sqlite_reopen_with_equal_cost() {
    use pigiron::sqlite::SqliteStore;
    use std::{fs, path::PathBuf};

    struct Directory(PathBuf);
    impl Drop for Directory {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    let path = std::env::temp_dir().join(format!("pigiron-reflection-keys-{}", std::process::id()));
    fs::create_dir(&path).unwrap();
    let directory = Directory(path);
    let small = directory.0.join("small.sqlite");
    let large = directory.0.join("large.sqlite");
    assert_eq!(
        cold_payload_lengths(|| SqliteStore::open(&small).unwrap(), 1),
        cold_payload_lengths(|| SqliteStore::open(&large).unwrap(), 32_768),
    );
}

#[test]
fn typed_view_key_reads_do_not_touch_buffer_pages() {
    const SEED: &str =
        "let input = new Uint8Array(251); input[250] = 12; input.last = 99; let result;";
    const CHECK: &str = "emit(new Uint8Array([
        result.length === 252 && result[0] === '0' && result[250] === '250' && result[251] === 'last',
        input[250] === 12
    ]));";
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    provision(&mut group);
    install(&mut group, &[SEED, REFLECT, CHECK]);
    run(&mut group, SEED);
    publish(group, "seed");
    let mut group = store.begin(Some("seed")).unwrap();
    let (progress, trace) = measure(&mut group, REFLECT, BUDGET);
    complete(progress.unwrap());
    assert!(!trace
        .reads
        .iter()
        .any(|read| read.key.space == Space::Heap && read.key.key.first() == Some(&5)));
    run(&mut group, CHECK);
    publish(group, "checked");
    assert_eq!(outputs(&store, "checked"), [vec![1, 1]]);
}

#[test]
fn duplicate_ordinal_between_filtered_types_is_corrupt() {
    const SEED: &str = "let input = { x: 0 }; input[Symbol.iterator] = 2; let result;";
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    provision(&mut group);
    install(&mut group, &[SEED, REFLECT]);
    run(&mut group, SEED);
    let (progress, trace) = measure(&mut group, REFLECT, BUDGET);
    complete(progress.unwrap());
    let slots: Vec<_> = trace
        .reads
        .into_iter()
        .filter(|read| read.key.space == Space::Heap && read.key.key.first() == Some(&0x0b))
        .map(|read| read.key)
        .collect();
    assert_eq!(slots.len(), 2);
    publish(group, "seed");

    let head = store.snapshot().unwrap().unwrap();
    let records = store.read(&head, &slots).unwrap();
    let mut second = records[1].clone().unwrap();
    assert_ne!(records[0].as_ref().unwrap()[..8], second[..8]);
    second[..8].copy_from_slice(&records[0].as_ref().unwrap()[..8]);

    let mut group = store.begin(Some("seed")).unwrap();
    group
        .stage_group(&[Change::Put(slots[1].clone(), second)])
        .unwrap();
    let (progress, trace) = measure(&mut group, REFLECT, BUDGET);
    assert_eq!(progress.unwrap_err().kind, StoreErrorKind::Corrupt);
    assert!(!trace
        .put_keys
        .iter()
        .any(|key| key.space == Space::Allocation));
}

#[test]
fn maximal_string_results_can_be_re_reflected_up_to_independent_caps() {
    let part = "x".repeat(32_768);
    let seed = format!("let part = '{part}'; let result = ''; let next = ''; let empty = '';");
    const MAKE: &str = "result = Object.getOwnPropertyNames(part + part);";
    const SYMBOLS: &str = "empty = Object.getOwnPropertySymbols(result);";
    const NAMES: &str = "next = Object.getOwnPropertyNames(result);";
    const EXTRA: &str = "result.extra = 97;";
    const CHECK: &str = "emit(new Uint8Array([
        result.length === 65537,
        result[0] === '0' && result[65535] === '65535' && result[65536] === 'length',
        empty.length === 0 && next === ''
    ]));";
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    provision(&mut group);
    install(&mut group, &[&seed, MAKE, SYMBOLS, NAMES, CHECK, EXTRA]);
    run(&mut group, &seed);
    let make = run(&mut group, MAKE);
    publish(group, "max");

    let mut group = store.begin(Some("max")).unwrap();
    let symbols = run(&mut group, SYMBOLS);
    let overflow = run_delivery(&mut group, 1, NAMES, BUDGET).unwrap();
    assert!(
        matches!(overflow, DeliveryProgress::ResourceExhausted { .. }),
        "{overflow:?}"
    );
    run(&mut group, CHECK);
    publish(group, "checked");
    assert_eq!(outputs(&store, "checked"), [vec![1, 1, 1]]);
    println!(
        "maximum selected result fuel {}, unselected scan fuel {}, overflow {overflow:?}",
        make.consumed, symbols.consumed
    );

    let mut group = store.begin(Some("checked")).unwrap();
    run(&mut group, EXTRA);
    let (progress, trace) = measure(&mut group, SYMBOLS, BUDGET);
    assert!(matches!(
        progress.unwrap(),
        DeliveryProgress::ResourceExhausted { .. }
    ));
    assert!(trace.discarded);
    assert!(!trace
        .reads
        .iter()
        .any(|read| read.key.space == Space::Heap && read.key.key.first() == Some(&0x0b)));
    assert!(!trace
        .put_keys
        .iter()
        .any(|key| key.space == Space::Allocation));
}

#[test]
fn width_quota_counts_selected_names_only() {
    let part = "x".repeat(32_767);
    let seed = format!(
        "let part = '{part}'; let result; let input = Object.create(null);
         for (let i = 10; i < 26; i++) input['' + i + part + part] = i;
         input[Symbol.iterator] = 1;"
    );
    const EXTRA: &str = "input['26' + part + part] = 26;";
    const SYMBOLS: &str = "result = Object.getOwnPropertySymbols(input);";
    const CHECK_NAMES: &str = "emit(new Uint8Array([
        result.length === 16 && result[0].length === 65536 && result[15].length === 65536
    ]));";
    const CHECK_SYMBOLS: &str = "emit(new Uint8Array([
        result.length === 1 && result[0] === Symbol.iterator
    ]));";

    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    provision(&mut group);
    install(
        &mut group,
        &[&seed, REFLECT, EXTRA, SYMBOLS, CHECK_NAMES, CHECK_SYMBOLS],
    );
    run(&mut group, &seed);
    run(&mut group, REFLECT);
    run(&mut group, CHECK_NAMES);
    run(&mut group, EXTRA);
    let (progress, trace) = measure(&mut group, REFLECT, BUDGET);
    assert!(matches!(
        progress.unwrap(),
        DeliveryProgress::ResourceExhausted { .. }
    ));
    assert!(trace.discarded);
    assert!(!trace
        .put_keys
        .iter()
        .any(|key| key.space == Space::Allocation));
    run(&mut group, SYMBOLS);
    run(&mut group, CHECK_SYMBOLS);
    publish(group, "check");
    assert_eq!(outputs(&store, "check"), [vec![1], vec![1]]);
}

const VALIDATE_NAMES: &str = "Object.getOwnPropertyNames(subject);";
const VALIDATE_SYMBOLS: &str = "Object.getOwnPropertySymbols(subject);";

fn reflection_subject(seed: &str) -> (MemoryStore, pigiron::heap::Value) {
    use pigiron::heap::{Heap, ObjectId};

    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    provision(&mut group);
    install(&mut group, &[seed, VALIDATE_NAMES, VALIDATE_SYMBOLS]);
    run(&mut group, seed);
    let root = PointKey {
        space: Space::Root,
        key: [b"script-global/".as_slice(), &1_u64.to_be_bytes()].concat(),
    };
    let global = group.read(&[root]).unwrap().pop().unwrap().unwrap();
    let global = ObjectId::from_bytes(global.try_into().unwrap());
    let value = Heap::new(&mut group)
        .get_property(global, &"subject".encode_utf16().collect::<Vec<_>>())
        .unwrap();
    publish(group, "receiver");
    (store, value)
}

fn assert_malformed_reflection(store: &MemoryStore, changes: &[Change], diagnostic: &str) {
    for source in [VALIDATE_NAMES, VALIDATE_SYMBOLS] {
        let mut group = store.begin(Some("receiver")).unwrap();
        group.stage_group(changes).unwrap();
        let (progress, trace) = measure(&mut group, source, BUDGET);
        let error = progress.expect_err(source);
        assert_eq!(error.kind, StoreErrorKind::Corrupt);
        assert!(error.diagnostic.contains(diagnostic), "{error}");
        assert!(!trace
            .put_keys
            .iter()
            .any(|key| key.space == Space::Allocation));
    }
}

fn heap_point(kind: u8, id: pigiron::heap::ObjectId, suffix: &[u8]) -> PointKey {
    PointKey {
        space: Space::Heap,
        key: [&[kind], id.to_bytes().as_slice(), suffix].concat(),
    }
}

#[test]
fn reflection_validates_enrolled_endowments_without_reflecting_the_private_function() {
    use pigiron::heap::{Native, Value};

    check_guest(
        "const names = Object.getOwnPropertyNames(emit);
         const symbols = Object.getOwnPropertySymbols(emit);
         emit(new Uint8Array([names.length, symbols.length]));",
        vec![vec![0, 0]],
    );

    let (store, value) = reflection_subject("var subject = emit;");
    let Value::Native(Native::ByteOut { identity, tag }) = value else {
        panic!("expected the enrolled endowment");
    };
    let authority = PointKey {
        space: Space::Execution,
        key: [
            b"script-endowment-home/".as_slice(),
            identity.to_bytes().as_slice(),
            &tag.to_be_bytes(),
        ]
        .concat(),
    };
    assert_malformed_reflection(
        &store,
        &[Change::Delete(authority.clone())],
        "missing endowment authority",
    );
    assert_malformed_reflection(
        &store,
        &[Change::Put(authority, 2_u64.to_be_bytes().to_vec())],
        "missing Promise job compartment",
    );
    assert_malformed_reflection(
        &store,
        &[Change::Put(heap_point(1, identity, &[]), vec![1])],
        "endowment identity is not a function",
    );
}

#[test]
fn reflection_validates_backing_buffer_type_and_bounds() {
    use pigiron::heap::{Heap, Value};

    let (store, value) = reflection_subject("var subject = new Uint8Array(3);");
    let Value::Object(view) = value else {
        panic!("expected a byte view");
    };
    let mut group = store.begin(Some("receiver")).unwrap();
    let buffer = Heap::new(&mut group).uint8_view(view).unwrap().buffer;
    group.discard().unwrap();

    let point = heap_point(1, buffer, &[]);
    assert_malformed_reflection(
        &store,
        &[Change::Put(point.clone(), vec![1])],
        "invalid backing buffer reference",
    );
    assert_malformed_reflection(
        &store,
        &[Change::Put(
            point,
            [&[6], 2_u32.to_be_bytes().as_slice()].concat(),
        )],
        "byte view extends beyond its buffer",
    );
}

fn raw_string_slot(id: pigiron::heap::ObjectId, name: &str) -> [Change; 5] {
    let position = 0_u64.to_be_bytes();
    let units: Vec<_> = name.encode_utf16().flat_map(u16::to_be_bytes).collect();
    let suffix = [&[2], units.as_slice()].concat();
    [
        Change::Put(heap_point(2, id, &units), vec![0]),
        Change::Put(heap_point(22, id, &units), vec![1]),
        Change::Put(heap_point(10, id, &[]), 1_u64.to_be_bytes().repeat(2)),
        Change::Put(
            heap_point(11, id, &position),
            [&position, suffix.as_slice()].concat(),
        ),
        Change::Put(heap_point(12, id, &suffix), position.to_vec()),
    ]
}

#[test]
fn reflection_checks_virtual_key_collisions_even_for_unselected_strings() {
    use pigiron::heap::Value;

    for (seed, key) in [
        ("var subject = [];", "length"),
        ("var subject = new String('ab');", "length"),
        ("var subject = new String('ab');", "1"),
    ] {
        let (store, value) = reflection_subject(seed);
        let Value::Object(id) = value else {
            panic!("expected an exotic object");
        };
        assert_malformed_reflection(
            &store,
            &raw_string_slot(id, key),
            "stored own key collides with a virtual key",
        );
    }
}

#[test]
fn reflection_accepts_legacy_typed_array_shadow_slots() {
    use pigiron::heap::Value;

    let (store, value) = reflection_subject("var subject = new Uint8Array(3);");
    let Value::Object(id) = value else {
        panic!("expected a byte view");
    };
    let mut group = store.begin(Some("receiver")).unwrap();
    group.stage_group(&raw_string_slot(id, "1")).unwrap();
    const CHECK_SHADOW: &str = "emit(new Uint8Array([
        Object.getOwnPropertyNames(subject).join(',') === '0,1,2',
        Object.getOwnPropertySymbols(subject).length === 0
    ]));";
    install(&mut group, &[CHECK_SHADOW]);
    run(&mut group, CHECK_SHADOW);
    publish(group, "shadow");
    assert_eq!(outputs(&store, "shadow"), [vec![1, 1]]);
}

#[cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]
#[test]
fn native_reflection_survives_three_processes() {
    use std::{fs, path::PathBuf, process::Command};

    struct Directory(PathBuf);
    impl Drop for Directory {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    let directory = std::env::temp_dir().join(format!(
        "pigiron-reflection-processes-{}",
        std::process::id()
    ));
    fs::create_dir(&directory).unwrap();
    let directory = Directory(directory);
    for phase in ["seed", "settle", "verify"] {
        let child = Command::new(std::env::current_exe().unwrap())
            .args([
                "--ignored",
                "--exact",
                "native_reflection_checkpoint_child",
                "--nocapture",
            ])
            .env("PIGIRON_REFLECTION_PHASE", phase)
            .env(
                "PIGIRON_REFLECTION_DATABASE",
                directory.0.join("profile12.sqlite"),
            )
            .output()
            .unwrap();
        let stdout = String::from_utf8_lossy(&child.stdout);
        let stderr = String::from_utf8_lossy(&child.stderr);
        assert!(
            child.status.success(),
            "{phase} checkpoint process failed\n{stdout}\n{stderr}"
        );
        assert!(
            stdout.contains(&format!("completed {phase}")),
            "{stdout}\n{stderr}"
        );
        print!("{stdout}");
    }
}

#[cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]
#[test]
#[ignore = "invoked by native_reflection_survives_three_processes"]
fn native_reflection_checkpoint_child() {
    use pigiron::sqlite::SqliteStore;

    const SEED: &str = r#"
        'use strict';
        let input = [];
        input.length = 4000000000;
        input[8] = 8;
        Object.defineProperty(input, '2', { value: 2 });
        input.tail = 3;
        Object.defineProperty(input, Symbol.iterator, { value: 4 });
        let release, names, symbols;
        const gate = new Promise(function (resolve) { release = resolve; });
        const getNames = Object.getOwnPropertyNames;
        const getSymbols = Object.getOwnPropertySymbols;
        async function reflectAfterReopen() {
            const savedNames = getNames, savedSymbols = getSymbols;
            await gate;
            emit(new Uint8Array([17]));
            names = savedNames(input);
            symbols = savedSymbols(input);
            names[1] = 'edited';
            symbols[0] = Symbol.species;
        }
        reflectAfterReopen();
        void 0;
    "#;
    const SETTLE: &str = "'use strict'; release();";
    const VERIFY: &str = r#"
        'use strict';
        emit(new Uint8Array([
            input.length === 4000000000 && !(3 in input),
            getNames === Object.getOwnPropertyNames && getSymbols === Object.getOwnPropertySymbols,
            getNames(input).join(',') === '2,8,length,tail',
            getSymbols(input).length === 1 && getSymbols(input)[0] === Symbol.iterator,
            getNames(names).join(',') === '0,1,2,3,length' && names.join(',') === '2,edited,length,tail',
            getNames(symbols).join(',') === '0,length' && symbols[0] === Symbol.species
        ]));
    "#;

    let Ok(phase) = std::env::var("PIGIRON_REFLECTION_PHASE") else {
        return;
    };
    let path = std::env::var_os("PIGIRON_REFLECTION_DATABASE").unwrap();
    let store = SqliteStore::open(path).unwrap();
    match phase.as_str() {
        "seed" => {
            let mut group = store.begin(None).unwrap();
            provision(&mut group);
            install(&mut group, &[SEED, SETTLE, VERIFY]);
            run(&mut group, SEED);
            publish(group, "seed");
            assert!(outputs(&store, "seed").is_empty());
        }
        "settle" => {
            let mut control = store.begin(Some("seed")).unwrap();
            let (progress, control_trace) = measure(&mut control, SETTLE, BUDGET);
            let exact = complete(progress.unwrap()).consumed;
            control.discard().unwrap();

            let mut group = store.begin(Some("seed")).unwrap();
            let (progress, failed) = measure(&mut group, SETTLE, exact - 1);
            let DeliveryProgress::FuelExhausted { fuel } = progress.unwrap() else {
                panic!("expected the one-credit-short attempt to stop");
            };
            assert_eq!(fuel.initial, exact - 1);
            assert!(failed.discarded);
            assert_eq!(failed.output_count, 1);
            assert_eq!(store.snapshot().unwrap().unwrap().revision, "seed");
            let (progress, retry_trace) = measure(&mut group, SETTLE, exact);
            assert_eq!(complete(progress.unwrap()).remaining, 0);
            assert_eq!(retry_trace, control_trace);
            println!(
                "settlement fuel {exact}, stopped attempt fuel {}, {} reads, {} returned bytes, {} puts",
                fuel.consumed,
                retry_trace.reads.len(),
                retry_trace
                    .reads
                    .iter()
                    .map(|read| read.bytes)
                    .sum::<usize>(),
                retry_trace.put_keys.len()
            );
            publish(group, "settled");
            assert_eq!(outputs(&store, "settled"), [vec![17]]);
        }
        "verify" => {
            assert_eq!(outputs(&store, "settled"), [vec![17]]);
            let mut group = store.begin(Some("settled")).unwrap();
            run(&mut group, VERIFY);
            publish(group, "verified");
            assert_eq!(outputs(&store, "verified"), [vec![1; 6]]);
        }
        _ => panic!("unexpected checkpoint phase {phase}"),
    }
    drop(store);
    println!("completed {phase} in process {}", std::process::id());
}
