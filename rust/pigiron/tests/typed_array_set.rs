//! Guest-only qualification of the native profile 51 set method.
#![cfg(all(
    feature = "native-sqlite",
    feature = "checkpoint-transfer",
    not(target_arch = "wasm32")
))]

use pigiron::{
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    sqlite::SqliteStore,
    store::{MemoryStore, NextHead, Publication, Space, Store, StoreGroup},
    vm::{create_typed_array_set_compartment, run_delivery, DeliveryProgress, Endowment},
};

#[allow(dead_code)]
#[path = "support/cold.rs"]
mod cold;

const PROFILE: ScriptProfile = ScriptProfile::TypedArraySet51;
const BUDGET: u64 = 6_000_000;
const SET: &str = "target.set(source);";

fn create(group: &mut impl StoreGroup) {
    create_typed_array_set_compartment(
        group,
        1,
        &[Endowment {
            name: "out".into(),
            tag: 51,
        }],
    )
    .unwrap();
}

fn install(group: &mut impl StoreGroup, source: &str) {
    let artifact = compile_artifact_for_profile(source, PROFILE).unwrap();
    install_for_profile(group, 1, &artifact, PROFILE).unwrap();
}

fn run(group: &mut impl StoreGroup, source: &str) -> u64 {
    let progress = run_delivery(group, 1, source, BUDGET).unwrap();
    let DeliveryProgress::Quiescent { fuel } = progress else {
        panic!("guest did not finish: {progress:?}: {source}");
    };
    assert_eq!(fuel.schedule, PROFILE.schedule());
    fuel.consumed
}

fn publish(group: impl StoreGroup) {
    let next = NextHead {
        revision: "tested".into(),
        format_version: group.checkpoint_format().into(),
        consumer: vec![],
    };
    assert!(matches!(group.commit(next, &[]), Publication::Committed(_)));
}

fn assert_output(store: &impl Store, expected: &[u8]) {
    let head = store.snapshot().unwrap().unwrap();
    let batch = store.batch(&head, "tested").unwrap().unwrap();
    assert_eq!(batch.len(), 1);
    assert_eq!(batch[0].payload, expected);
}

fn guest(source: &str) {
    let memory = MemoryStore::new();
    let sqlite_fixture = cold::Fixture::new();
    let sqlite = SqliteStore::open(sqlite_fixture.path()).unwrap();

    fn qualify(store: &impl Store, source: &str) -> u64 {
        let mut group = store.begin(None).unwrap();
        create(&mut group);
        install(&mut group, source);
        let fuel = run(&mut group, source);
        publish(group);
        assert_output(store, &[51]);
        fuel
    }

    assert_eq!(qualify(&memory, source), qualify(&sqlite, source));
}

#[test]
fn shared_method_identity_keeps_guest_code_grants_compartment_local() {
    let fixture = cold::Fixture::new();
    let store = SqliteStore::open(fixture.path()).unwrap();
    let mut group = store.begin(None).unwrap();
    create(&mut group);
    let setup = r#"
        var bytes = new Uint8Array(1);
        var copy = Uint8Array.prototype.set;
        var child = new Compartment({bytes, copy});
        var sibling = new Compartment({bytes, copy});
    "#;
    let body = "copy.call(bytes, [73]); copy === Uint8Array.prototype.set;";
    let invoke = format!(
        "if (child.evaluate('{body}') !== true || bytes[0] !== 73) throw 1;
         try {{ sibling.evaluate('{body}'); throw 2; }}
         catch (error) {{ if (!(error instanceof SyntaxError)) throw error; }}
         out(new Uint8Array([bytes[0]]));"
    );
    install(&mut group, setup);
    install(&mut group, &invoke);
    run(&mut group, setup);
    let artifact = compile_artifact_for_profile(body, PROFILE).unwrap();
    pigiron::vm::admit_guest_compartment(&mut group, 1, "child", &artifact).unwrap();
    run(&mut group, &invoke);
    publish(group);
    assert_output(&store, &[73]);
}

#[test]
fn locked_callable_and_typed_aliases_use_internal_metadata() {
    guest(
        r#"
        const p = Object.getPrototypeOf(Uint8Array.prototype);
        const desc = Object.getOwnPropertyDescriptor(p, 'set');
        const set = desc.value;
        if (Object.getOwnPropertyDescriptor(Uint8Array.prototype, 'set') !== undefined ||
            Uint8Array.prototype.set !== set || desc.writable || desc.enumerable ||
            desc.configurable || set.name !== 'set' || set.length !== 1 ||
            Object.getPrototypeOf(set) !== Object.getPrototypeOf(Object.keys)) throw 1;
        try { new set(); throw 2; } catch (error) {
            if (!(error instanceof TypeError)) throw error;
        }
        try { Reflect.construct(set, []); throw 3; } catch (error) {
            if (!(error instanceof TypeError)) throw error;
        }

        let offsetCalls = 0;
        const touchedOffset = { valueOf() { offsetCalls++; return 1; } };
        const fake = Object.create(Uint8Array.prototype);
        try { set.call(fake, [], touchedOffset); throw 4; } catch (error) {
            if (!(error instanceof TypeError) || offsetCalls !== 0) throw error;
        }

        function poison(view) {
            for (const key of ['length', 'buffer', 'byteOffset', 'constructor',
                               Symbol.species, Symbol.iterator]) {
                Object.defineProperty(view, key, { get() { throw key; } });
            }
        }

        const right = new Uint8Array([1, 2, 3, 4, 5]);
        const low = new Uint8Array(right.buffer, 0, 4);
        poison(right);
        poison(low);
        const result = Reflect.apply(set, right, [low, { valueOf() {
            offsetCalls++;
            low[3] = 99;
            return 1.9;
        } }, touchedOffset]);
        if (result !== undefined || offsetCalls !== 1 || right[0] !== 1 ||
            right[1] !== 1 || right[2] !== 2 || right[3] !== 3 || right[4] !== 99)
            throw 5;

        const left = new Uint8Array([1, 2, 3, 4, 5]);
        const high = new Uint8Array(left.buffer, 1, 4);
        poison(left);
        poison(high);
        Object.setPrototypeOf(left, null);
        if (set.bind(left).apply(null, [high]) !== undefined || left[0] !== 2 ||
            left[1] !== 3 || left[2] !== 4 || left[3] !== 5 || left[4] !== 5)
            throw 6;

        const hardened = harden(new Uint8Array(2));
        set.call(hardened, [13, 17]);
        class Child extends Uint8Array {}
        const child = new Child(2);
        child.set(hardened);
        if (hardened[0] !== 13 || hardened[1] !== 17 ||
            child[0] !== 13 || child[1] !== 17) throw 7;
        out(new Uint8Array([51]));
    "#,
    );
}

#[test]
fn live_getters_see_the_written_prefix_and_keep_reentrant_page_writes() {
    guest(
        r#"
        const target = new Uint8Array(4);
        const alias = new Uint8Array(target.buffer, 1, 3);
        const sentinel = {};
        let log = '';
        const proto = Object.create(null);
        Object.defineProperty(proto, '0', { get() {
            if (this !== source) throw 1;
            log += '0';
            Object.defineProperty(source, 'length', { value: 0 });
            return { valueOf() { log += 'v'; return 257; } };
        } });
        const source = Object.create(proto);
        Object.defineProperty(source, "length", { configurable: true, get() {
                if (this !== source) throw 2;
                log += 'l';
                return { valueOf() { log += 'n'; return 3.9; } };
            } });
        Object.defineProperty(source, "1", { get() {
                if (this !== source || target[0] !== 1) throw 3;
                log += '1';
                alias.set([12, 9, 8]);
                return { valueOf() {
                    if (target[1] !== 12) throw 4;
                    log += 'w';
                    alias[2] = 6;
                    return 258;
                } };
            } });
        Object.defineProperty(source, "2", { get() {
                if (target[1] !== 2 || target[2] !== 9 || target[3] !== 6) throw 5;
                log += '2';
                throw sentinel;
            } });
        Object.defineProperty(source, Symbol.iterator, { get() { throw 6; } });
        try { target.set(source, { valueOf() { log += 'o'; return -0.9; } }); throw 7; }
        catch (error) { if (error !== sentinel) throw error; }
        if (log !== 'oln0v1w2' || target[0] !== 1 || target[1] !== 2 ||
            target[2] !== 9 || target[3] !== 6) throw 8;

        const live = { length: 4, get 0() { this[2] = 258.9; return -1; }, 3: Infinity };
        target.set(live);
        if (target[0] !== 255 || target[1] !== 0 || target[2] !== 2 || target[3] !== 0)
            throw 9;
        out(new Uint8Array([51]));
    "#,
    );
}

#[test]
fn boxing_and_range_checks_preserve_conversion_and_error_order() {
    guest(
        r#"
        const target = new Uint8Array(2);
        const sentinel = {};
        let lengths = 0;
        const source = {
            get length() { lengths++; throw sentinel; },
            get 0() { throw 1; }
        };
        function raises(expected, action) {
            try { action(); } catch (error) {
                if (error === expected || typeof expected === 'function' &&
                    error instanceof expected) return;
                throw error;
            }
            throw 2;
        }
        raises(TypeError, () => target.set());
        raises(TypeError, () => target.set(null, Infinity));
        raises(TypeError, () => target.set(source, 1n));
        raises(TypeError, () => target.set(source, Symbol()));
        raises(RangeError, () => target.set(source, -Infinity));
        raises(RangeError, () => target.set(source, -1));
        if (lengths !== 0) throw 3;
        raises(sentinel, () => target.set(source, Infinity));
        raises(sentinel, () => target.set(source, 1e40));
        if (lengths !== 2) throw 4;
        raises(RangeError, () => target.set({ length: 0 }, Infinity));
        raises(RangeError, () => target.set(new Uint8Array(0), Infinity));
        raises(RangeError, () => target.set({ length: 9007199254740991,
            get 0() { throw 5; } }));
        if (target.set({ length: 0 }, 2) !== undefined ||
            target.set(new Uint8Array(0), 2) !== undefined) throw 6;
        raises(RangeError, () => target.set({ length: 1, get 0() { throw 7; } }, 2));
        raises(RangeError, () => target.set(new Uint8Array(0), 3));
        raises(TypeError, () => target.set({ length: Symbol() }, Infinity));
        raises(TypeError, () => target.set({ length: 1n }, Infinity));

        if (target.set('92') !== undefined || target[0] !== 9 || target[1] !== 2) throw 8;
        target.set(1n);
        target.set(Symbol());
        raises(TypeError, () => target.set([1n]));
        raises(TypeError, () => target.set([Symbol()]));
        if (target[0] !== 9 || target[1] !== 2) throw 9;
        out(new Uint8Array([51]));
    "#,
    );
}

fn page_events(events: &[(pigiron::store::PointKey, Option<usize>)]) -> Vec<(u32, Option<usize>)> {
    events
        .iter()
        .filter(|(key, _)| key.space == Space::Heap && key.key.len() == 13 && key.key[0] == 5)
        .map(|(key, len)| (u32::from_be_bytes(key.key[9..].try_into().unwrap()), *len))
        .collect()
}

#[test]
fn partial_page_overlap_is_range_local_in_both_directions() {
    for (from, to) in [(4095, 4100), (4100, 4095), (4095, 4095), (4095, 16401)] {
        let mut traces = Vec::new();
        for (bytes, extra) in [(32_768, 0), (104_857_600, 128)] {
            let store = MemoryStore::new();
            let mut group = store.begin(None).unwrap();
            create(&mut group);
            let seed = format!(
                "const whole = new Uint8Array({bytes});
                 const unrelated = [];
                 for (let i = 0; i < {extra}; i++) unrelated[i] = {{ payload: i }};
                 const target = new Uint8Array(whole.buffer, {to}, 8194);
                 const source = new Uint8Array(whole.buffer, {from}, 8194);
                 whole[0] = 99; whole[{bytes} - 1] = 91;
                 whole[{to} - 1] = 88; whole[{to} + 8194] = 89;
                 source[0] = 43; source[1] = 51; source[4096] = 57; source[8193] = 61;
                 const beforeStart = whole[{to} - 1], beforeEnd = whole[{to} + 8194];
                 const expected = new Uint8Array(source);"
            );
            let verify = format!(
                "for (let i = 0; i < expected.length; i++) {{
                    if (expected[i] !== target[i]) throw i;
                 }}
                 if (whole[{to} - 1] !== beforeStart || whole[{to} + 8194] !== beforeEnd ||
                     whole[0] !== 99 || whole[{bytes} - 1] !== 91) throw -1;
                 out(new Uint8Array([51]));"
            );
            for script in [&seed, SET, &verify] {
                install(&mut group, script);
            }
            run(&mut group, &seed);
            let mut group = cold::Observed::new(group);
            let fuel = run(&mut group, SET);
            let reads = page_events(&group.trace.reads);
            let writes = page_events(&group.trace.writes);
            let source_pages = from / 4096..=(from + 8193) / 4096;
            let target_pages = to / 4096..=(to + 8193) / 4096;
            assert!(reads.len() <= 3 * target_pages.clone().count());
            assert!(reads.iter().all(|(page, size)| {
                (source_pages.contains(page) || target_pages.contains(page))
                    && (size.is_none() || *size == Some(4096))
            }));
            let mut staged = std::collections::BTreeSet::new();
            for (page, _) in &writes {
                assert!(target_pages.contains(page) && staged.insert(*page));
            }
            if from == to {
                assert!(writes.is_empty());
            } else {
                assert!(!writes.is_empty());
            }
            traces.push((fuel, reads, writes));
            run(&mut group, &verify);
            publish(group);
            assert_output(&store, &[51]);
        }
        assert_eq!(traces[0], traces[1], "{from} -> {to}");
    }
}

#[test]
fn bulk_tariff_is_atomic_at_one_short_and_independent_of_sparse_representation() {
    let mut baseline = None;
    for length in [0_u64, 1, 64, 65] {
        let mut bulk_stop = None;
        for shape in ["distinct sparse", "distinct dense", "identical"] {
            let store = MemoryStore::new();
            let mut group = store.begin(None).unwrap();
            create(&mut group);
            let (backing, value) = match shape {
                "distinct sparse" => ("new ArrayBuffer(8192)", 0),
                "distinct dense" => ("new ArrayBuffer(8192)", 21),
                "identical" => ("target.buffer", 7),
                _ => unreachable!(),
            };
            let seed = format!(
                "const target = new Uint8Array(8_192);
                 const source = new Uint8Array({backing}, 0, {length});
                 target[0] = 7;
                 if ({length} > 0 && {value} !== 0) source[0] = {value};
                 let prior = 0;"
            );
            let prior = "prior = 33;";
            let verify_prior = "prior = target[0] === 7 && prior === 33 ? 33 : 0;";
            let verify = format!(
                "if (target[0] === {} && prior === 33) out(new Uint8Array([51]));",
                if length == 0 { 7 } else { value }
            );
            for script in [&seed, prior, verify_prior, SET, &verify] {
                install(&mut group, script);
            }
            run(&mut group, &seed);
            run(&mut group, prior);
            let mut group = cold::Observed::new(group);
            let tariff = length.div_ceil(64);
            let base = match baseline {
                Some(base) => base,
                None => {
                    let cost = run(&mut group, SET);
                    baseline = Some(cost);
                    cost
                }
            };
            if tariff > 0 {
                // At most the trailing VM completion work separates the end of
                // the bulk debit from the end of the Script. Locate the failed
                // debit through its untouched remaining fuel.
                let mut stops_before_payload = |budget| {
                    group.trace = cold::Trace::default();
                    let DeliveryProgress::FuelExhausted { fuel } =
                        run_delivery(&mut group, 1, SET, budget).unwrap()
                    else {
                        panic!("unexpected success at budget {budget}");
                    };
                    fuel.remaining == tariff - 1
                        && page_events(&group.trace.reads).is_empty()
                        && page_events(&group.trace.writes).is_empty()
                };
                let budget = *bulk_stop.get_or_insert_with(|| {
                    (0..base + tariff)
                        .rev()
                        .find(|&budget| stops_before_payload(budget))
                        .expect("one-short bulk debit must fail without probing byte pages")
                });
                assert!(stops_before_payload(budget), "{shape}, {length}");
                run(&mut group, verify_prior);
                if shape != "identical" {
                    group.trace = cold::Trace::default();
                    run_delivery(&mut group, 1, SET, budget + 1).unwrap();
                    assert!(!page_events(&group.trace.reads).is_empty());
                }
            }
            assert_eq!(run(&mut group, SET), base + tariff, "{shape}, {length}");
            run(&mut group, &verify);
            publish(group);
            assert_output(&store, &[51]);
        }
    }
}

#[test]
fn sparse_source_deletes_an_entire_destination_page_only_when_it_becomes_zero() {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create(&mut group);
    let seed = "
        const target = new Uint8Array(104857600);
        target[4095] = 11; target[4096] = 12; target[5999] = 13; target[8192] = 14;
        const source = new Uint8Array(4096);
    ";
    let copy = "target.set(source, 4096);";
    let verify = "
        if (target[4095] === 11 && target[4096] === 0 &&
            target[5999] === 0 && target[8192] === 14) out(new Uint8Array([51]));
    ";
    for script in [seed, copy, verify] {
        install(&mut group, script);
    }
    run(&mut group, seed);
    let mut group = cold::Observed::new(group);
    run(&mut group, copy);
    assert_eq!(page_events(&group.trace.writes), [(1, None)]);
    run(&mut group, verify);
    publish(group);
    assert_output(&store, &[51]);
}

#[test]
fn array_like_length_above_initializer_limit_reaches_index_getters() {
    guest(
        r#"
        const target = new Uint8Array(1048577);
        const source = [8];
        source.length = 1048577;
        const sentinel = {};
        Object.defineProperty(source, '1', { get() {
            if (target[0] !== 8) throw 1;
            throw sentinel;
        } });
        try { target.set(source); throw 2; }
        catch (error) { if (error !== sentinel) throw error; }
        if (target[0] !== 8 || target[1048576] !== 0) throw 3;
        out(new Uint8Array([51]));
    "#,
    );
}

#[test]
#[ignore = "walks 1,048,577 array-like indices in the guest"]
fn full_array_like_copy_exceeds_initializer_limit_and_reaches_the_last_byte() {
    const SOURCE: &str = r#"
        const target = new Uint8Array(1048577);
        target[0] = 19;
        target[524288] = 20;
        target[1048576] = 21;
        const source = [8];
        source.length = 1048577;
        source[1048576] = 9;
        if (target.set(source) !== undefined || target[0] !== 8 ||
            target[524288] !== 0 || target[1048576] !== 9) throw 1;
        out(new Uint8Array([51]));
    "#;
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create(&mut group);
    install(&mut group, SOURCE);
    let start = std::time::Instant::now();
    let progress = run_delivery(&mut group, 1, SOURCE, 32_000_000).unwrap();
    let DeliveryProgress::Quiescent { fuel } = progress else {
        panic!("guest did not finish: {progress:?}");
    };
    assert_eq!(fuel.schedule, PROFILE.schedule());
    let duration = start.elapsed();
    publish(group);
    assert_output(&store, &[51]);
    println!(
        "1,048,577 array-like values: {} credits in {duration:?}",
        fuel.consumed
    );
}

#[test]
fn late_array_like_fuel_failure_rolls_back_prefix_reentry_and_guest_effects() {
    const SEED: &str = "
        const target = new Uint8Array([7, 8, 9]);
        const alias = new Uint8Array(target.buffer, 1, 2);
        const source = { length: 3, get 0() {
            alias.set([20, 21]);
            out(new Uint8Array([40]));
            Promise.resolve(41).then(value => out(new Uint8Array([value])));
            return 1;
        }, get 1() {
            if (target[0] !== 1 || alias[0] !== 20 || alias[1] !== 21) throw 1;
            return 2;
        }, 2: 3 };
    ";
    const PRIOR: &str = "target[2] = 13; out(new Uint8Array([39]));";
    const RETAINED: &str = "
        if (target[0] === 7 && alias[0] === 8 && alias[1] === 13)
            out(new Uint8Array([51]));
    ";
    const VERIFY: &str = "
        if (target[0] === 1 && alias[0] === 2 && alias[1] === 3)
            out(new Uint8Array([51]));
    ";

    fn setup(group: &mut impl StoreGroup) {
        create(group);
        for script in [SEED, PRIOR, SET, RETAINED, VERIFY] {
            install(group, script);
        }
        run(group, SEED);
        run(group, PRIOR);
    }

    let reference = MemoryStore::new();
    let mut group = reference.begin(None).unwrap();
    setup(&mut group);
    let full_cost = run(&mut group, SET);
    run(&mut group, VERIFY);
    publish(group);

    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    setup(&mut group);
    let mut group = cold::Observed::new(group);
    // Every smaller budget rolls the delivery back. Find a failed attempt
    // after the hook's immediate output reached the delivery overlay.
    let late_budget = (0..full_cost).rev().find(|budget| {
        group.trace = cold::Trace::default();
        let progress = run_delivery(&mut group, 1, SET, *budget).unwrap();
        assert!(matches!(progress, DeliveryProgress::FuelExhausted { .. }));
        group.trace.outputs.contains(&40)
    });
    assert!(
        late_budget.is_some(),
        "no fuel stop after the getter staged output"
    );

    run(&mut group, RETAINED);
    assert_eq!(run(&mut group, SET), full_cost);
    run(&mut group, VERIFY);
    publish(group);

    let published_payloads = |store: &MemoryStore| {
        let head = store.snapshot().unwrap().unwrap();
        store
            .batch(&head, "tested")
            .unwrap()
            .unwrap()
            .into_iter()
            .flat_map(|record| record.payload)
            .collect::<Vec<_>>()
    };
    assert_eq!(published_payloads(&reference), [39, 40, 41, 51]);
    assert_eq!(published_payloads(&store), [39, 51, 40, 41, 51]);
}

fn full_span_copy(dense: bool) {
    const SPAN: u32 = 100 * 1024 * 1024;
    const PAGES: u32 = SPAN / 4096;
    const PREPARE: &str = "source = fullSource;";
    const VERIFY: &str = "
        if (target[0] !== 17 || target[28673] !== 0 ||
            target[104857599] !== 23 || guard[0] !== 31 || guard[8191] !== 37 ||
            source[0] !== 17 || source[104857599] !== 23) throw 1;
        if (dense) {
            for (let page = 1; page < 25600; page++) {
                if (target[page * 4096] !== page % 251 + 1) throw 2;
            }
        } else if (target[28672] !== 0 || target[104857596] !== 0) throw 3;
        out(new Uint8Array([51]));
    ";

    let fixture = cold::Fixture::new();
    let store = SqliteStore::open(fixture.path()).unwrap();
    let mut group = store.begin(None).unwrap();
    create(&mut group);
    let seed = format!(
        "const dense = {dense};
         const fullSource = new Uint8Array({SPAN});
         const target = new Uint8Array({SPAN});
         let source = new Uint8Array(0);
         const guard = new Uint8Array(8192);
         guard[0] = 31; guard[8191] = 37;
         if (dense) {{
             for (let page = 1; page < {PAGES}; page++) {{
                 fullSource[page * 4096] = page % 251 + 1;
             }}
         }}
         fullSource[0] = 17;
         fullSource[{SPAN} - 1] = 23;
         target[28673] = 29;
         globalThis.copyTargetBuffer = target.buffer;
         globalThis.copySourceBuffer = fullSource.buffer;"
    );
    for script in [&seed, SET, PREPARE, VERIFY] {
        install(&mut group, script);
    }
    run(&mut group, &seed);
    let format_version = group.checkpoint_format().into();
    assert!(matches!(
        group.commit(
            NextHead {
                revision: "seed".into(),
                format_version,
                consumer: vec![],
            },
            &[],
        ),
        Publication::Committed(_)
    ));

    let mut group = store.begin(Some("seed")).unwrap();
    let global = pigiron::vm::compartment_global(&mut group, 1)
        .unwrap()
        .unwrap();
    let [target_buffer, source_buffer] = ["copyTargetBuffer", "copySourceBuffer"].map(|name| {
        let name = name.encode_utf16().collect::<Vec<_>>();
        let pigiron::heap::Value::Object(id) = pigiron::heap::Heap::new(&mut group)
            .get_property(global, &name)
            .unwrap()
        else {
            panic!("missing backing identity");
        };
        id.to_bytes()
    });
    let base = run(&mut group, SET);
    run(&mut group, PREPARE);

    let mut group = cold::Observed::new(group);
    let started = std::time::Instant::now();
    let cost = run(&mut group, SET);
    let elapsed = started.elapsed();
    assert_eq!(cost, base + u64::from(SPAN / 64));
    let reads = page_events(&group.trace.reads);
    let writes = page_events(&group.trace.writes);
    assert!(reads.len() <= 3 * PAGES as usize);
    assert!(reads
        .iter()
        .all(|(page, size)| { *page < PAGES && (size.is_none() || *size == Some(4096)) }));
    let is_page = |key: &pigiron::store::PointKey| {
        key.space == Space::Heap && key.key.len() == 13 && key.key[0] == 5
    };
    assert!(group.trace.reads.iter().all(|(key, _)| {
        !is_page(key) || key.key[1..9] == target_buffer || key.key[1..9] == source_buffer
    }));
    assert!(group
        .trace
        .writes
        .iter()
        .all(|(key, _)| { !is_page(key) || key.key[1..9] == target_buffer }));
    let unique = writes
        .iter()
        .copied()
        .collect::<std::collections::BTreeMap<_, _>>();
    assert_eq!(unique.len(), writes.len());
    if dense {
        assert_eq!(writes.len(), PAGES as usize);
        assert!(unique
            .iter()
            .all(|(&page, &size)| page < PAGES && size == Some(4096)));
    } else {
        let expected = [(0, Some(4096)), (7, None), (PAGES - 1, Some(4096))];
        assert_eq!(unique.into_iter().collect::<Vec<_>>(), expected);
    }
    println!(
        "100 MiB copy, dense={dense}: {cost} credits ({base} fixed), {} page probes, \
         {} page writes, {elapsed:?}",
        reads.len(),
        writes.len(),
    );
    run(&mut group, VERIFY);
    publish(group);
    assert_output(&store, &[51]);
}

#[test]
fn whole_100_mib_sparse_copy_charges_for_the_span_and_deletes_a_zeroed_page() {
    full_span_copy(false);
}

#[test]
#[ignore = "materializes and copies 100 MiB of SQLite backing pages"]
fn whole_100_mib_materialized_copy_stages_each_destination_page_once() {
    full_span_copy(true);
}
