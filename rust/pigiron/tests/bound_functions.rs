//! Native profile 13 acceptance at the Script and storage boundaries.

use pigiron::{
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    store::{
        Change, MemoryStore, NextHead, Output, PointKey, Publication, Space, Store, StoreError,
        StoreErrorKind, StoreGroup, BOUND_FUNCTIONS_FORMAT,
    },
    vm::{
        create_bound_functions_compartment, run_delivery, DeliveryProgress, Endowment,
        FuelAccounting,
    },
};

const BUDGET: u64 = 3_000_000;
const PROFILE: ScriptProfile = ScriptProfile::BoundFunctions;
const CAPTURE: &[u8] = b"script-bound-function/";

fn install(group: &mut impl StoreGroup, sources: &[&str]) {
    for source in sources {
        let artifact = compile_artifact_for_profile(source, PROFILE)
            .unwrap_or_else(|error| panic!("compile {:.100}: {error:?}", source));
        install_for_profile(group, 1, &artifact, PROFILE).unwrap();
    }
}

fn provision(group: &mut impl StoreGroup) {
    create_bound_functions_compartment(
        group,
        1,
        &[Endowment {
            name: "emit".into(),
            tag: 13,
        }],
    )
    .unwrap();
}

fn complete(progress: DeliveryProgress) -> FuelAccounting {
    let DeliveryProgress::Quiescent { fuel } = progress else {
        panic!("expected quiescence, got {progress:?}");
    };
    assert_eq!(fuel.schedule, "pigiron-script-work-13");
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
                format_version: BOUND_FUNCTIONS_FORMAT.into(),
                consumer: Vec::new(),
            },
            &[],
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
            assert_eq!(record.tag, 13);
            record.payload
        })
        .collect()
}

fn check_script(script: &str, expected: Vec<Vec<u8>>) {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    provision(&mut group);
    install(&mut group, &[script]);
    run(&mut group, script);
    publish(group, "tested");
    assert_eq!(outputs(&store, "tested"), expected);
}

#[test]
fn strict_receivers_nested_arguments_and_callback_brands() {
    check_script(
        r#"
        'use strict';
        function receiver() { return this; }
        function capture(a, b, c) { return [this, a, b, c]; }
        const object = { marker: 17 };
        const f = capture.bind(object, 1).bind(null, 2);
        const a = f.call(undefined, 3), b = f.apply(7, [3]);
        const lexical = function () { return () => this; }.call(object);
        const fp = Object.getPrototypeOf(receiver);
        const has = fp.call.bind(Object.prototype.hasOwnProperty);
        const viewProto = Object.getPrototypeOf(Uint8Array.prototype);
        const byteLength = Object.getOwnPropertyDescriptor(viewProto, 'byteLength').get;
        const bytes = fp.call.bind(byteLength);
        let threw = false;
        try { fp.bind.call({}); } catch (e) { threw = e instanceof TypeError; }
        emit(new Uint8Array([
            receiver.bind()() === undefined, receiver.bind(null)() === null,
            receiver.bind(7)() === 7, receiver.bind('x')() === 'x',
            receiver.bind(object)() === object,
            a[0] === object && a[1] === 1 && a[2] === 2 && a[3] === 3,
            b[0] === object && b[1] === 1 && b[2] === 2 && b[3] === 3,
            lexical.bind(null)() === object, threw,
            has(object, 'marker') && !has(object, 'absent'), bytes(new Uint8Array(5)) === 5,
            typeof f === 'function' && fp.toString.call(f) === 'function () { [native code] }',
            function (x, s) { return 1/x === -1/0 && s === '\uD800'; }.bind(null, -0, '\uD800')()
        ]));
        async function later(captured, value) { return this.marker + captured + value; }
        Promise.resolve(3).then(later.bind(object, 2)).then(function (result) {
            emit(new Uint8Array([result]));
        });
    "#,
        vec![vec![1; 13], vec![22]],
    );
}

#[test]
fn constructor_and_instanceof_use_internal_target_not_wrapper_prototype() {
    check_script(
        r#"
        'use strict';
        function C(a, b) { this.sum = a + b; }
        function Alternate(a) { return { stored: a }; }
        const original = C.prototype, savedProto = Object.getPrototypeOf(C);
        const wrapper = C.bind({ sum: 99 }, 5);
        const twice = wrapper.bind(undefined, 6);
        Object.defineProperty(wrapper, 'prototype', { get: function () { throw 91; } });
        C.prototype = { marker: 7 };
        const instance = new twice();
        const array = new (Array.bind(null, 'a'))('b');
        let stops = 0;
        try { new ((() => 1).bind(null))(); } catch (e) { if (e instanceof TypeError) stops++; }
        try { new (Object.getOwnPropertyNames.bind(null))(); } catch (e) { if (e instanceof TypeError) stops++; }
        let targetCalled = 0, overrideCalled = 0;
        Object.defineProperty(C, Symbol.hasInstance, { value: function (value) {
            if (this === C) targetCalled++;
            return value === 17;
        } });
        const delegated = 17 instanceof twice;
        Object.defineProperty(twice, Symbol.hasInstance, { value: function (value) {
            if (this === twice) overrideCalled++;
            return value === 18;
        } });
        Object.setPrototypeOf(wrapper, null);
        emit(new Uint8Array([
            instance.sum === 11 && Object.getPrototypeOf(instance) === C.prototype
                && Object.getPrototypeOf(instance) !== original,
            Object.getPrototypeOf(twice) === savedProto,
            new (Alternate.bind(null, 9))().stored === 9,
            array.length === 2 && array[0] === 'a' && array[1] === 'b',
            delegated && targetCalled === 1 && 18 instanceof twice && overrideCalled === 1,
            stops === 2, typeof wrapper === 'function' && new wrapper(2).sum === 7
        ]));
    "#,
        vec![vec![1; 7]],
    );
}

#[test]
fn metadata_getters_width_and_private_harden_behavior() {
    check_script(
        r#"
        'use strict';
        const object = { leaf: {} };
        function f(a, b, c) { return this; }
        const inherited = Object.getPrototypeOf(f);
        let stages = 0, throws = 0;
        Object.defineProperty(f, 'length', { configurable: true, get: function () {
            if (this === f && stages === 0) stages = 1;
            return 18014398509481984;
        } });
        Object.defineProperty(f, 'name', { configurable: true, get: function () {
            if (this === f && stages === 1) stages = 2;
            return '\uD800';
        } });
        const bound = f.bind(object, 1, 2, 3);
        const length = Object.getOwnPropertyDescriptor(bound, 'length');
        const name = Object.getOwnPropertyDescriptor(bound, 'name');
        const keys = Object.getOwnPropertyNames(bound);
        Object.defineProperty(f, 'length', { configurable: true, get: function () { stages = 3; throw 17; } });
        try { f.bind(null); } catch (e) { if (e === 17 && stages === 3) throws++; }
        function metadata(value, one) {
            function target() {}
            Object.defineProperty(target, 'length', { value });
            return (one ? target.bind(null, 1) : target.bind(null)).length;
        }
        function inheritedTarget() {}
        delete inheritedTarget.length;
        delete inheritedTarget.name;
        const alternate = Object.create(inherited);
        Object.defineProperty(alternate, 'length', { get: function () { throw 93; } });
        Object.defineProperty(alternate, 'name', { get: function () {
            return this === inheritedTarget ? 'ok' : 'bad';
        } });
        Object.setPrototypeOf(inheritedTarget, alternate);
        const nameOnly = inheritedTarget.bind(null);
        function noName() {}
        Object.defineProperty(noName, 'name', { value: 91 });
        const prefix = noName.bind(null);
        const wasExtensible = Object.isExtensible(bound);
        const protoChanged = Object.create(inherited);
        Object.setPrototypeOf(f, protoChanged);
        harden(bound);
        emit(new Uint8Array([
            stages === 3 && throws === 1,
            length.value === 18014398509481980 && !length.writable && !length.enumerable && length.configurable,
            name.value === 'bound \uD800' && !name.writable && !name.enumerable && name.configurable,
            keys.join(',') === 'length,name' && Object.getPrototypeOf(bound) === inherited && wasExtensible,
            metadata(3.9, 1) === 2 && metadata('8') === 0 && metadata(0/0) === 0,
            metadata(1/0, 1) === 1/0 && 1 / metadata(-1/0) === 1/0 && 1 / metadata(-0) === 1/0,
            nameOnly.length === 0 && nameOnly.name === 'bound ok' && prefix.name === 'bound ',
            Object.isFrozen(bound) && bound() === object && !Object.isFrozen(object.leaf)
        ]));
    "#,
        vec![vec![1; 8]],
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

fn capture_kind(key: &PointKey) -> Option<u8> {
    if key.space == Space::Execution && key.key.starts_with(CAPTURE) {
        Some(key.key[CAPTURE.len() + 8])
    } else {
        None
    }
}

fn capture_reads(trace: &Trace, kind: u8) -> Vec<&Read> {
    trace
        .reads
        .iter()
        .filter(|read| capture_kind(&read.key) == Some(kind))
        .collect()
}

fn capture_counts(trace: &Trace) -> [usize; 4] {
    [0, 1, 2, 3].map(|kind| capture_reads(trace, kind).len())
}

const ZERO_SEED: &str = r#"
    'use strict';
    let call, ctor, result;
    const bytes = new Uint8Array([17]);
    const wrapped = emit.bind(undefined);
    const wrappedCtor = Array.bind(undefined);
"#;
const PICK_DIRECT: &str = "call = emit; ctor = Array;";
const PICK_BOUND: &str = "call = wrapped; ctor = wrappedCtor;";
const CALL: &str = "call(bytes);";
const CONSTRUCT: &str = "result = new ctor(7);";
const CHECK: &str = "emit(new Uint8Array([result.length === 7 && !(0 in result)]));";

#[test]
fn zero_capture_dispatch_has_exact_native_debits() {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    provision(&mut group);
    install(
        &mut group,
        &[ZERO_SEED, PICK_DIRECT, PICK_BOUND, CALL, CONSTRUCT, CHECK],
    );
    run(&mut group, ZERO_SEED);
    publish(group, "seed");

    let mut group = store.begin(Some("seed")).unwrap();
    run(&mut group, PICK_DIRECT);
    let (direct_call, direct_call_trace) = measure(&mut group, CALL, BUDGET);
    let (direct_ctor, direct_ctor_trace) = measure(&mut group, CONSTRUCT, BUDGET);
    assert_eq!(capture_counts(&direct_call_trace), [0; 4]);
    assert_eq!(capture_counts(&direct_ctor_trace), [0; 4]);
    let direct_call = complete(direct_call.unwrap()).consumed;
    let direct_ctor = complete(direct_ctor.unwrap()).consumed;
    group.discard().unwrap();

    let mut group = store.begin(Some("seed")).unwrap();
    run(&mut group, PICK_BOUND);
    let (progress, failed_call) = measure(&mut group, CALL, direct_call + 2);
    assert!(matches!(
        progress.unwrap(),
        DeliveryProgress::FuelExhausted { .. }
    ));
    assert!(failed_call.discarded);
    let (progress, retried_call) = measure(&mut group, CALL, direct_call + 3);
    let call = complete(progress.unwrap());
    assert_eq!(call.remaining, 0);
    assert_eq!(capture_counts(&retried_call), [1, 1, 1, 0]);
    assert_eq!(capture_reads(&retried_call, 0)[0].bytes, 8);

    let (progress, failed_ctor) = measure(&mut group, CONSTRUCT, direct_ctor + 1);
    assert!(matches!(
        progress.unwrap(),
        DeliveryProgress::FuelExhausted { .. }
    ));
    assert!(failed_ctor.discarded);
    let (progress, retried_ctor) = measure(&mut group, CONSTRUCT, direct_ctor + 2);
    let ctor = complete(progress.unwrap());
    assert_eq!(ctor.remaining, 0);
    assert_eq!(capture_counts(&retried_ctor), [1, 1, 0, 0]);
    run(&mut group, CHECK);
    publish(group, "done");
    assert_eq!(outputs(&store, "done"), [vec![17], vec![1]]);
    println!(
        "zero captures native Call {direct_call} -> {}, Construct {direct_ctor} -> {}",
        call.consumed, ctor.consumed
    );
}

const RESTART_SEED: &str = r#"
    'use strict';
    const target = { hits: 0 };
    function F(a, b, c) { this.hits += 1; return a + b + c; }
    function C(a, b) { this.result = a + b; }
    const f = F.bind(target, 1).bind({ hits: 100 }, 2);
    const c = C.bind(null, 4).bind(undefined, 5);
    const effect = emit.bind(null, new Uint8Array([47]));
    const root = { f, c, effect, target };
    let release;
    const gate = new Promise(function (resolve) { release = resolve; });
    async function resume() {
        const saved = root.f;
        await gate;
        emit(new Uint8Array([saved === root.f, saved(3), root.target.hits, new root.c().result]));
        root.effect();
    }
    resume();
    void 0;
"#;
const SETTLE: &str = "release();";
const VERIFY: &str = r#"
    emit(new Uint8Array([
        root.f.name === 'bound bound F',
        root.c.name === 'bound bound C',
        root.target.hits === 1,
        Object.getOwnPropertyNames(root.f).join(',') === 'length,name',
        (new root.c()) instanceof root.c
    ]));
"#;

fn seed_restart(store: &impl Store) {
    let mut group = store.begin(None).unwrap();
    provision(&mut group);
    install(&mut group, &[RESTART_SEED, SETTLE, VERIFY]);
    run(&mut group, RESTART_SEED);
    publish(group, "seed");
    assert!(outputs(store, "seed").is_empty());
}

fn settle_restart(store: &impl Store) -> (u64, Trace) {
    let mut control = store.begin(Some("seed")).unwrap();
    let (progress, control_trace) = measure(&mut control, SETTLE, BUDGET);
    let exact = complete(progress.unwrap()).consumed;
    control.discard().unwrap();
    let mut group = store.begin(Some("seed")).unwrap();
    let (progress, failed) = measure(&mut group, SETTLE, exact - 1);
    assert!(matches!(
        progress.unwrap(),
        DeliveryProgress::FuelExhausted { .. }
    ));
    assert!(failed.discarded);
    assert!(failed.output_count > 0, "interrupt after staging an effect");
    let (progress, trace) = measure(&mut group, SETTLE, exact);
    assert_eq!(complete(progress.unwrap()).remaining, 0);
    assert_eq!(trace, control_trace);
    assert_eq!(capture_counts(&trace), [5, 5, 2, 5]);
    for read in capture_reads(&trace, 3) {
        assert!(read.bound.is_some_and(|bound| bound <= 131_073));
    }
    publish(group, "settled");
    assert_eq!(outputs(store, "settled"), [vec![1, 6, 1, 9], vec![47]]);
    (exact, trace)
}

fn verify_restart(store: &impl Store) {
    let mut group = store.begin(Some("settled")).unwrap();
    let (progress, trace) = measure(&mut group, VERIFY, BUDGET);
    complete(progress.unwrap());
    // Two constructor layers and two instanceof layers. Ordinary reflection
    // leaves the private header, arguments and receivers untouched.
    assert_eq!(capture_counts(&trace), [2, 4, 0, 2]);
    publish(group, "verified");
    assert_eq!(outputs(store, "verified"), [vec![1; 5]]);
}

#[test]
fn restart_replays_saved_wrappers_and_bound_native_effects() {
    let memory = MemoryStore::new();
    seed_restart(&memory);
    let (fuel, trace) = settle_restart(&memory.clone());
    verify_restart(&memory.clone());
    println!(
        "Memory restart {fuel} fuel, {} reads, {} puts",
        trace.reads.len(),
        trace.put_keys.len()
    );

    #[cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]
    {
        use pigiron::sqlite::SqliteStore;
        use std::{fs, path::PathBuf};
        struct Directory(PathBuf);
        impl Drop for Directory {
            fn drop(&mut self) {
                let _ = fs::remove_dir_all(&self.0);
            }
        }
        let path =
            std::env::temp_dir().join(format!("pigiron-bound-functions-{}", std::process::id()));
        fs::create_dir(&path).unwrap();
        let dir = Directory(path);
        let path = dir.0.join("bound.sqlite");
        seed_restart(&SqliteStore::open(&path).unwrap());
        let sqlite = settle_restart(&SqliteStore::open(&path).unwrap());
        verify_restart(&SqliteStore::open(&path).unwrap());
        assert_eq!((fuel, trace), sqlite);
    }
}

#[test]
fn capture_corruption_is_lazy_and_intermediate_receiver_is_ignored() {
    const SEED: &str = r#"
        'use strict';
        function target(a, b) { return a + b; }
        let inner = target.bind(null, 5), outer = inner.bind(undefined, 7);
    "#;
    const PROBE: &str = "emit(new Uint8Array([outer()]));";
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    provision(&mut group);
    install(&mut group, &[SEED, PROBE]);
    let (progress, trace) = measure(&mut group, SEED, BUDGET);
    complete(progress.unwrap());
    let records = |kind| {
        trace
            .put_keys
            .iter()
            .filter(|key| capture_kind(key) == Some(kind))
            .cloned()
            .collect::<Vec<_>>()
    };
    let headers = records(0);
    let receivers = records(2);
    let args = records(3);
    assert_eq!(headers.len(), 2);
    assert_eq!(receivers.len(), 2);
    assert_eq!(args.len(), 2);
    publish(group, "seed");

    let mut group = store.begin(Some("seed")).unwrap();
    group
        .stage_group(&[Change::Delete(receivers[1].clone())])
        .unwrap();
    let (progress, trace) = measure(&mut group, PROBE, BUDGET);
    complete(progress.unwrap());
    assert_eq!(capture_counts(&trace), [2, 2, 1, 2]);
    assert_eq!(capture_reads(&trace, 2)[0].key, receivers[0]);
    group.discard().unwrap();

    for (key, invalid, check_args) in [
        (
            headers[1].clone(),
            [65_537_u32.to_be_bytes(), 65_537_u32.to_be_bytes()].concat(),
            true,
        ),
        (
            headers[1].clone(),
            [1_u32.to_be_bytes(), 8_388_609_u32.to_be_bytes()].concat(),
            true,
        ),
        (args[1].clone(), vec![0; 131_074], false),
    ] {
        let mut group = store.begin(Some("seed")).unwrap();
        group.stage_group(&[Change::Put(key, invalid)]).unwrap();
        let (progress, trace) = measure(&mut group, PROBE, BUDGET);
        assert_eq!(progress.unwrap_err().kind, StoreErrorKind::Corrupt);
        assert_eq!(trace.output_count, 0);
        if check_args {
            assert!(capture_reads(&trace, 3).is_empty());
        }
    }
}

#[test]
fn bound_depth_exhaustion_is_a_rollback_boundary() {
    const SEED: &str = r#"
        'use strict';
        let inner = emit.bind(null), outer = inner;
        for (let i = 0; i < 75; i++) outer = outer.bind(null);
        const payload = new Uint8Array([19]);
    "#;
    const STOP: &str = "emit(new Uint8Array([77])); outer(payload);";
    const CHECK: &str = "inner(payload);";
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    provision(&mut group);
    install(&mut group, &[SEED, STOP, CHECK]);
    run(&mut group, SEED);
    publish(group, "seed");
    let mut group = store.begin(Some("seed")).unwrap();
    let (progress, trace) = measure(&mut group, STOP, BUDGET);
    let progress = progress.unwrap();
    assert!(
        matches!(progress, DeliveryProgress::ResourceExhausted { .. }),
        "{progress:?}"
    );
    assert!(trace.discarded);
    assert_eq!(trace.output_count, 1);
    let [headers, targets, receivers, args] = capture_counts(&trace);
    assert_eq!(headers, targets);
    assert!((60..=64).contains(&headers));
    assert_eq!((receivers, args), (0, 0));
    run(&mut group, CHECK);
    publish(group, "done");
    assert_eq!(outputs(&store, "done"), [vec![19]]);
    println!("stopped at {headers} bound headers: {progress:?}");
}

#[test]
fn creation_byte_quota_checks_before_metadata_and_allocation() {
    let prefix = "x".repeat(32_736);
    let suffix = "x".repeat(32);
    let seed = format!(
        r#"
        'use strict';
        const prefix = '{prefix}', suffix = '{suffix}';
        const part = prefix + suffix;
        const wide = part + part;
        const exact = part + prefix;
        const args = [];
        args[0] = undefined;
        for (let i = 1; i < 64; i++) args[i] = wide;
        args[64] = exact;
        let result;
        function target() {{ return this; }}
        const nativeBind = target.bind;
        Object.defineProperty(target, 'length', {{get: function () {{
            emit(new Uint8Array([41]));
            return 0;
        }}}});
    "#
    );
    const CREATE: &str = "result = nativeBind.apply(target, args);";
    const EXTRA: &str = "args[65] = undefined;";
    const CHECK: &str =
        "emit(new Uint8Array([typeof result === 'function', result() === undefined]));";
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    provision(&mut group);
    install(&mut group, &[&seed, CREATE, EXTRA, CHECK]);
    run(&mut group, &seed);
    publish(group, "quota-seed");
    let mut group = store.begin(Some("quota-seed")).unwrap();
    let (progress, control) = measure(&mut group, CREATE, BUDGET);
    let fuel = complete(progress.unwrap());
    group.discard().unwrap();

    let mut group = store.begin(Some("quota-seed")).unwrap();
    let (progress, failed) = measure(&mut group, CREATE, fuel.consumed - 1);
    assert!(matches!(
        progress.unwrap(),
        DeliveryProgress::FuelExhausted { .. }
    ));
    assert!(failed.discarded);
    assert_eq!(failed.output_count, 1);
    assert!(failed
        .put_keys
        .iter()
        .any(|key| capture_kind(key) == Some(3)));
    let (progress, created) = measure(&mut group, CREATE, fuel.consumed);
    assert_eq!(complete(progress.unwrap()).remaining, 0);
    assert_eq!(created, control);
    let header = created
        .put_keys
        .iter()
        .find(|key| capture_kind(key) == Some(0))
        .unwrap();
    assert_eq!(
        group.read(std::slice::from_ref(header)).unwrap(),
        [Some(
            [64_u32.to_be_bytes(), 8_388_608_u32.to_be_bytes()].concat()
        )]
    );
    assert_eq!(
        created
            .put_keys
            .iter()
            .filter(|key| capture_kind(key) == Some(3))
            .count(),
        64
    );
    assert_eq!(created.output_count, 1);
    run(&mut group, EXTRA);
    let (progress, rejected) = measure(&mut group, CREATE, BUDGET);
    let progress = progress.unwrap();
    assert!(
        matches!(progress, DeliveryProgress::ResourceExhausted { .. }),
        "{progress:?}"
    );
    assert!(rejected.discarded);
    assert_eq!(rejected.output_count, 0);
    assert!(rejected
        .put_keys
        .iter()
        .all(|key| capture_kind(key).is_none() && key.space != Space::Allocation));
    run(&mut group, CHECK);
    publish(group, "done");
    assert_eq!(outputs(&store, "done"), [vec![41], vec![1, 1]]);
    println!(
        "exact 8 MiB creation {} fuel, over-cap {progress:?}",
        fuel.consumed
    );
}

#[test]
fn wrapper_depth_reservations_survive_guest_native_and_has_instance_reentry() {
    const SEED: &str = r#"
        'use strict';
        function target(reenter) { return reenter ? ordinary(false) : 17; }
        function instanceTarget() {}
        let ordinary = target, instance = instanceTarget;
        Object.defineProperty(instanceTarget, Symbol.hasInstance, { value: function (x) {
            if (x === 1) {
                emit(new Uint8Array([4]));
                return 2 instanceof instance;
            }
            return true;
        } });
        for (let i = 0; i < 40; i++) {
            ordinary = ordinary.bind(null);
            if (i < 20) instance = instance.bind(null);
        }
        const nativeCall = Object.getPrototypeOf(target).call;
        let native = nativeCall.bind(ordinary);
        for (let i = 0; i < 39; i++) native = native.bind(null);
    "#;
    const ORDINARY: &str = "emit(new Uint8Array([1])); ordinary(true);";
    const NATIVE: &str = "emit(new Uint8Array([2])); native(null, false);";
    const INSTANCE: &str = "emit(new Uint8Array([3])); 1 instanceof instance;";
    const CHECK: &str = "emit(new Uint8Array([ordinary(false), 2 instanceof instance]));";
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    provision(&mut group);
    install(&mut group, &[SEED, ORDINARY, NATIVE, INSTANCE, CHECK]);
    run(&mut group, SEED);
    publish(group, "seed");
    let mut group = store.begin(Some("seed")).unwrap();
    for source in [ORDINARY, NATIVE, INSTANCE] {
        let (progress, trace) = measure(&mut group, source, BUDGET);
        let progress = progress.unwrap();
        assert!(
            matches!(
                progress,
                DeliveryProgress::ResourceExhausted {
                    resource: "call-depth",
                    ..
                }
            ),
            "{source}: {progress:?}"
        );
        assert!(trace.discarded);
        let targets = capture_reads(&trace, 1).len();
        if source == INSTANCE {
            assert_eq!(trace.output_count, 2, "reached the reentrant callback");
            // Each layer also calls the inherited native hasInstance method.
            assert!(
                (30..=32).contains(&targets),
                "{source}: {targets} target reads"
            );
        } else {
            assert_eq!(trace.output_count, 1);
            assert!(
                (60..=64).contains(&targets),
                "{source}: {targets} target reads"
            );
        }
        println!("reentry {source} stopped after {targets} target reads");
    }
    run(&mut group, CHECK);
    publish(group, "done");
    assert_eq!(outputs(&store, "done"), [vec![17, 1]]);
}

#[cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]
#[test]
fn sqlite_checkpoint_reopens_in_distinct_native_processes() {
    use std::{fs, path::PathBuf, process::Command};

    struct Directory(PathBuf);
    impl Drop for Directory {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    let path = std::env::temp_dir().join(format!("pigiron-bound-processes-{}", std::process::id()));
    fs::create_dir(&path).unwrap();
    let directory = Directory(path);
    for phase in ["seed", "settle", "verify"] {
        let child = Command::new(std::env::current_exe().unwrap())
            .args([
                "--ignored",
                "--exact",
                "bound_checkpoint_child",
                "--nocapture",
            ])
            .env("PIGIRON_BOUND_RESTART_PHASE", phase)
            .env("PIGIRON_BOUND_RESTART_DB", directory.0.join("bound.sqlite"))
            .output()
            .unwrap();
        let stdout = String::from_utf8_lossy(&child.stdout);
        let stderr = String::from_utf8_lossy(&child.stderr);
        assert!(child.status.success(), "{phase}: {stdout}\n{stderr}");
        assert!(stdout.contains(&format!("{phase} completed")));
        print!("{stdout}");
    }
}

#[cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]
#[test]
#[ignore = "invoked by sqlite_checkpoint_reopens_in_distinct_native_processes"]
fn bound_checkpoint_child() {
    use pigiron::sqlite::SqliteStore;

    let Ok(phase) = std::env::var("PIGIRON_BOUND_RESTART_PHASE") else {
        return;
    };
    let store = SqliteStore::open(std::env::var_os("PIGIRON_BOUND_RESTART_DB").unwrap()).unwrap();
    match phase.as_str() {
        "seed" => seed_restart(&store),
        "settle" => {
            let (fuel, trace) = settle_restart(&store);
            println!(
                "SQLite process restart {fuel} fuel, {} reads, {} puts",
                trace.reads.len(),
                trace.put_keys.len()
            );
        }
        "verify" => verify_restart(&store),
        _ => panic!("unexpected phase {phase}"),
    }
    drop(store);
    println!("{phase} completed in process {}", std::process::id());
}

#[test]
fn dependent_byteout_captures_validate_the_enrollment() {
    use pigiron::{
        heap::{Heap, Native, Value},
        vm::compartment_global,
    };

    const SEED: &str = r#"
        'use strict';
        function callback(x) { marker(new Uint8Array([7])); }
        const target = emit.bind(null, new Uint8Array([5]));
        const receiver = callback.bind(emit);
        const argument = callback.bind(null, emit);
        const skipped = callback.bind(null).bind(emit);
    "#;
    const TARGET: &str = "target();";
    const RECEIVER: &str = "receiver();";
    const ARGUMENT: &str = "argument();";
    const SKIPPED: &str = "skipped();";

    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_bound_functions_compartment(
        &mut group,
        1,
        &[
            Endowment {
                name: "emit".into(),
                tag: 13,
            },
            Endowment {
                name: "marker".into(),
                tag: 13,
            },
        ],
    )
    .unwrap();
    install(&mut group, &[SEED, TARGET, RECEIVER, ARGUMENT, SKIPPED]);
    run(&mut group, SEED);
    let global = compartment_global(&mut group, 1).unwrap().unwrap();
    let Value::Native(Native::ByteOut { identity, tag }) = Heap::new(&mut group)
        .get_property(global, &"emit".encode_utf16().collect::<Vec<_>>())
        .unwrap()
    else {
        panic!("expected the enrolled ByteOut target");
    };
    let authority = PointKey {
        space: Space::Execution,
        key: [
            b"script-endowment-home/".as_slice(),
            &identity.to_bytes(),
            &tag.to_be_bytes(),
        ]
        .concat(),
    };
    publish(group, "seed");
    assert!(store
        .read(
            &store.snapshot().unwrap().unwrap(),
            std::slice::from_ref(&authority)
        )
        .unwrap()[0]
        .is_some());

    for source in [TARGET, RECEIVER, ARGUMENT] {
        let mut control = store.begin(Some("seed")).unwrap();
        let (progress, trace) = measure(&mut control, source, BUDGET);
        complete(progress.unwrap());
        assert_eq!(trace.output_count, 1);
        control.discard().unwrap();
        let mut group = store.begin(Some("seed")).unwrap();
        group
            .stage_group(&[Change::Delete(authority.clone())])
            .unwrap();
        let (progress, trace) = measure(&mut group, source, BUDGET);
        assert_eq!(
            progress.unwrap_err().kind,
            StoreErrorKind::Corrupt,
            "{source}"
        );
        assert_eq!(trace.output_count, 0, "{source}");
    }

    let mut group = store.begin(Some("seed")).unwrap();
    group.stage_group(&[Change::Delete(authority)]).unwrap();
    let (progress, trace) = measure(&mut group, SKIPPED, BUDGET);
    complete(progress.unwrap());
    assert_eq!(capture_counts(&trace), [2, 2, 1, 0]);
    assert_eq!(trace.output_count, 1);
    group.discard().unwrap();
}

#[test]
fn a_bound_guest_keeps_its_home_and_uses_the_captured_endowment() {
    use pigiron::vm::admit_guest_compartment;

    const SEED: &str = "
        'use strict';
        var child = new Compartment({ send: emit });
        let guest, evaluateBound, siblingBound;
        let sibling = new Compartment();
        const receiver = { n: 3 };
    ";
    const NESTED: &str = "let inside = 11; (function (x) { send(new Uint8Array([inside, this.n, x])); return globalThis; });";
    const BIND: &str = "
        evaluateBound = Compartment.prototype.evaluate.bind(child);
        siblingBound = Compartment.prototype.evaluate.bind(sibling);
        guest = evaluateBound('let inside = 11; (function (x) { send(new Uint8Array([inside, this.n, x])); return globalThis; });').bind(receiver, 5);
    ";
    const CHECK: &str = "
        let denied = false;
        try { siblingBound('let inside = 11; (function (x) { send(new Uint8Array([inside, this.n, x])); return globalThis; });'); }
        catch (e) { denied = e instanceof SyntaxError; }
        emit(new Uint8Array([guest() === child.globalThis, denied]));
    ";
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    provision(&mut group);
    install(&mut group, &[SEED, BIND, CHECK]);
    run(&mut group, SEED);
    let artifact = compile_artifact_for_profile(NESTED, PROFILE).unwrap();
    admit_guest_compartment(&mut group, 1, "child", &artifact).unwrap();
    run(&mut group, BIND);
    publish(group, "bound");

    let reopened = store.clone();
    let mut group = reopened.begin(Some("bound")).unwrap();
    run(&mut group, CHECK);
    publish(group, "done");
    assert_eq!(outputs(&reopened, "done"), [vec![11, 3, 5], vec![1, 1]]);
}

#[test]
fn guest_wrappers_forward_exactly_65536_arguments_and_reject_one_more() {
    const SEED: &str = r#"
        'use strict';
        function terminal() {
            emit(new Uint8Array([
                arguments.length === 65536,
                arguments[0] === 7, arguments[65534] === 8, arguments[65535] === 89
            ]));
        }
        const args = [];
        args.length = 65536;
        args[1] = 7;
        args[65535] = 8;
        const inner = terminal.bind.apply(terminal, args);
        const outer = inner.bind(null, 89);
    "#;
    const OVER: &str = "emit(new Uint8Array([41])); outer(90);";
    const OVER_WRAPPERS: &str = "emit(new Uint8Array([42])); outer.bind(null, 90)();";
    const EXACT: &str = "outer();";
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    provision(&mut group);
    install(&mut group, &[SEED, OVER, OVER_WRAPPERS, EXACT]);
    let (progress, created) = measure(&mut group, SEED, BUDGET);
    complete(progress.unwrap());
    assert_eq!(
        created
            .put_keys
            .iter()
            .filter(|key| capture_kind(key) == Some(3))
            .count(),
        65_536
    );
    publish(group, "seed");

    let mut group = store.begin(Some("seed")).unwrap();
    for (source, expected) in [(OVER, [2, 2, 0, 1]), (OVER_WRAPPERS, [3, 3, 0, 2])] {
        let (progress, rejected) = measure(&mut group, source, BUDGET);
        let over = progress.unwrap();
        assert!(
            matches!(
                over,
                DeliveryProgress::ResourceExhausted {
                    resource: "bound-arguments",
                    ..
                }
            ),
            "{over:?}"
        );
        assert!(rejected.discarded);
        assert_eq!(rejected.output_count, 1);
        assert_eq!(capture_counts(&rejected), expected);
        println!("65537 assembled: {source} stopped at {over:?}");
    }

    let (progress, trace) = measure(&mut group, EXACT, BUDGET);
    let fuel = complete(progress.unwrap());
    assert_eq!(capture_counts(&trace), [2, 2, 1, 65_536]);
    publish(group, "done");
    assert_eq!(outputs(&store, "done"), [vec![1; 4]]);
    println!("65536 forwarded arguments used {} fuel", fuel.consumed);
}

#[cfg(feature = "browser-cli")]
#[test]
fn transfer_preserves_bound_finally_callback_species_and_generic_resolvers() {
    use pigiron::store::transfer::LogicalCheckpoint;
    use serde_json::{json, Value as Json};

    let setup = r#"
        var release;
        var pending = new Promise(function (resolve) { release = resolve; });
        function Species(prefix, executor) {
            return new Promise(function (resolve, reject) {
                executor(resolve.bind(undefined), reject.bind(undefined));
            });
        }
        var options = {};
        options[Symbol.species] = Species.bind(null, 0);
        Object.defineProperty(pending, 'constructor', { value: options });
        var result = pending.finally((value => emit(new Uint8Array([value]))).bind(null, 4));
        result.then(function (value) { emit(new Uint8Array([value])); });
    "#;
    let settle = "release(8);";
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    provision(&mut group);
    install(&mut group, &[setup, settle]);
    run(&mut group, setup);
    publish(group, "pending");
    let image = store.export_checkpoint("bound-finally").unwrap().to_json();
    let imported = LogicalCheckpoint::from_json(&image, "bound-finally").unwrap();
    let reopened = MemoryStore::from_checkpoint(imported);
    let mut group = reopened.begin(Some("pending")).unwrap();
    run(&mut group, settle);
    publish(group, "settled");
    assert_eq!(outputs(&reopened, "settled"), [vec![4], vec![8]]);

    let key_bytes = |entry: &Json| serde_json::from_value::<Vec<u8>>(entry[0][1].clone()).unwrap();
    let value_bytes = |entry: &Json| serde_json::from_value::<Vec<u8>>(entry[1].clone()).unwrap();
    let reject_image = |image: &Json, diagnostic| {
        let error = LogicalCheckpoint::from_json(image, "bound-finally")
            .err()
            .expect("malformed image was accepted");
        assert_eq!(error.kind, StoreErrorKind::Corrupt);
        assert_eq!(error.diagnostic, diagnostic);
    };
    let points = image["points"].as_array().unwrap();
    let wrapper = points
        .iter()
        .find(|entry| entry[0][0] == 1 && value_bytes(entry) == [15, 1] && key_bytes(entry)[0] == 1)
        .expect("bound species is the only constructible wrapper");
    let wrapper_key = key_bytes(wrapper);
    let mut bad_species = image.clone();
    let entry = bad_species["points"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|entry| entry[0] == wrapper[0])
        .unwrap();
    entry[1] = json!([15, 0]);
    reject_image(
        &bad_species,
        "invalid Promise finally wrapper captures in transfer",
    );

    let generic_capability = points
        .iter()
        .find(|entry| {
            key_bytes(entry).starts_with(b"script-promise-capability/")
                && value_bytes(entry).len() == 25
        })
        .expect("saved generic capability");
    let capability = value_bytes(generic_capability);
    let mut resolver_key = b"script-promise-value/".to_vec();
    resolver_key.extend_from_slice(&capability[9..17]);
    let mut bad_resolver = image.clone();
    let entry = bad_resolver["points"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|entry| entry[0][0] == 3 && key_bytes(entry) == resolver_key)
        .expect("saved bound resolve Value");
    assert_eq!(value_bytes(entry)[0], 6);
    entry[1] = json!([0]);
    reject_image(
        &bad_resolver,
        "invalid generic Promise capability values in transfer",
    );

    let mut target_key = CAPTURE.to_vec();
    target_key.extend_from_slice(&wrapper_key[1..]);
    target_key.push(1);
    let target = points
        .iter()
        .find(|entry| entry[0][0] == 3 && key_bytes(entry) == target_key)
        .expect("saved species target");
    let target = value_bytes(target);
    assert_eq!(target[0], 6);
    let mut marker_key = vec![15];
    marker_key.extend_from_slice(&target[1..]);
    let mut bad_marker = image;
    bad_marker["points"]
        .as_array_mut()
        .unwrap()
        .push(json!([[1, marker_key], [2]]));
    reject_image(&bad_marker, "invalid compartment constructor marker");
}
