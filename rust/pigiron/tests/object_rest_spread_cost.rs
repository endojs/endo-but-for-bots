//! Native physical work and fuel checks for profile 15 copying.

use pigiron::{
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    store::{
        Change, MemoryStore, NextHead, Output, PointKey, Publication, Space, Store, StoreError,
        StoreGroup, OBJECT_REST_SPREAD_FORMAT,
    },
    vm::{
        create_object_rest_spread_compartment, run_delivery, DeliveryProgress, Endowment,
        FuelAccounting,
    },
};

const BUDGET: u64 = 3_000_000;
const PROFILE: ScriptProfile = ScriptProfile::ObjectRestSpread;
const SLOT: &[u8] = b"script-async-object-literal/";
const OWNER: &[u8] = b"script-object-literal-owner/";
const DESCRIPTOR: u8 = 2;
const ENUMERABLE: u8 = 22;

fn install(group: &mut impl StoreGroup, sources: &[&str]) {
    for source in sources {
        let artifact = compile_artifact_for_profile(source, PROFILE)
            .unwrap_or_else(|error| panic!("compile {:.100}: {error:?}", source));
        install_for_profile(group, 1, &artifact, PROFILE).unwrap();
    }
}

fn provision(group: &mut impl StoreGroup) {
    create_object_rest_spread_compartment(
        group,
        1,
        &[Endowment {
            name: "emit".into(),
            tag: 15,
        }],
    )
    .unwrap();
}

fn complete(progress: DeliveryProgress) -> FuelAccounting {
    let DeliveryProgress::Quiescent { fuel } = progress else {
        panic!("expected quiescence, got {progress:?}");
    };
    assert_eq!(fuel.schedule, "pigiron-script-work-15");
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
                format_version: OBJECT_REST_SPREAD_FORMAT.into(),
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
            assert_eq!(record.tag, 15);
            record.payload
        })
        .collect()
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
    delete_keys: Vec<PointKey>,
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
            match change {
                Change::Put(key, _) => self.trace.put_keys.push(key.clone()),
                Change::Delete(key) => self.trace.delete_keys.push(key.clone()),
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

impl Trace {
    fn counts(&self, prefix: &[u8]) -> [usize; 3] {
        let matches = |key: &PointKey| key.space == Space::Execution && key.key.starts_with(prefix);
        [
            self.reads.iter().filter(|read| matches(&read.key)).count(),
            self.put_keys.iter().filter(|key| matches(key)).count(),
            self.delete_keys.iter().filter(|key| matches(key)).count(),
        ]
    }

    fn traffic(&self) -> [usize; 4] {
        [
            self.reads.len(),
            self.put_keys.len(),
            self.delete_keys.len(),
            self.reads.iter().map(|read| read.bytes).sum(),
        ]
    }
}

fn name_suffix(name: &str) -> Vec<u8> {
    name.encode_utf16().flat_map(u16::to_be_bytes).collect()
}

fn property_key(tag: u8, object: &[u8], name: &str) -> PointKey {
    PointKey {
        space: Space::Heap,
        key: [&[tag], object, name_suffix(name).as_slice()].concat(),
    }
}

fn read_source_id<'a>(trace: &'a Trace, name: &str) -> &'a [u8] {
    let suffix = name_suffix(name);
    &trace
        .put_keys
        .iter()
        .find(|key| {
            key.space == Space::Heap
                && key.key.first() == Some(&DESCRIPTOR)
                && key.key.get(9..) == Some(&suffix)
        })
        .expect("source descriptor was physically installed")
        .key[1..9]
}

const ARRAY_SEED: &str = r#"
    let input = [];
    input.length = 4000000000;
    const prototype = Object.create(Array.prototype);
    prototype[1] = 61;
    Object.setPrototypeOf(input, prototype);
    Object.defineProperty(input, '5', { value: 5, enumerable: true });
    let result, rest, taken;
"#;
const COPY: &str = "result = {...input};";
const REST_BINDING: &str = "{ const {skip, ...value} = input; rest = value; taken = skip; }";
const CHECK_ARRAY: &str = r#"
    emit(new Uint8Array([
        Object.getOwnPropertyNames(result).join(',') === '5,skip',
        result[5] === 5 && result.skip === 3 && result[1] === undefined,
        Object.getOwnPropertyNames(rest).join(',') === '5' && taken === 3
    ]));
"#;

fn array_traffic<S: Store>(
    open: impl Fn() -> S,
    width: usize,
) -> (FuelAccounting, Trace, FuelAccounting, Trace) {
    let store = open();
    let mut group = store.begin(None).unwrap();
    provision(&mut group);
    let value = format!(
        "Object.defineProperty(input, 'hidden', {{ value: '{}' }}); input.skip = 3;",
        "z".repeat(width)
    );
    install(
        &mut group,
        &[ARRAY_SEED, &value, COPY, REST_BINDING, CHECK_ARRAY],
    );
    run(&mut group, ARRAY_SEED);
    let (progress, supplied) = measure(&mut group, &value, BUDGET);
    complete(progress.unwrap());
    let id = read_source_id(&supplied, "hidden").to_vec();
    publish(group, "seed");
    drop(store);

    let store = open();
    let head = store.snapshot().unwrap().unwrap();
    let hidden_key = property_key(DESCRIPTOR, &id, "hidden");
    let packed = store
        .read(&head, std::slice::from_ref(&hidden_key))
        .unwrap();
    let bytes = packed[0].as_ref().unwrap().len();
    assert!(bytes > 2 * width);
    let mut group = store.begin(Some("seed")).unwrap();
    let (progress, spread) = measure(&mut group, COPY, BUDGET);
    let spread_fuel = complete(progress.unwrap());
    let (progress, rest) = measure(&mut group, REST_BINDING, BUDGET);
    let rest_fuel = complete(progress.unwrap());
    for trace in [&spread, &rest] {
        assert!(trace.reads.iter().all(|read| read.key != hidden_key));
        let hidden_flag = property_key(ENUMERABLE, &id, "hidden");
        assert!(trace
            .reads
            .iter()
            .any(|read| read.key == hidden_flag && read.bound == Some(1) && read.bytes == 1));
        assert!(!trace
            .reads
            .iter()
            .any(|read| read.key == property_key(DESCRIPTOR, &id, "1")));
    }
    let skip_flag = property_key(ENUMERABLE, &id, "skip");
    assert_eq!(
        spread
            .reads
            .iter()
            .filter(|read| read.key == skip_flag)
            .count(),
        1
    );
    assert!(!rest.reads.iter().any(|read| read.key == skip_flag));
    assert_eq!(
        rest.reads
            .iter()
            .filter(|read| read.key == property_key(DESCRIPTOR, &id, "skip"))
            .count(),
        1
    );
    run(&mut group, CHECK_ARRAY);
    publish(group, "done");
    assert_eq!(outputs(&store, "done"), [vec![1; 3]]);
    println!(
        "hidden descriptor {bytes} bytes: spread {} fuel {:?}, rest {} fuel {:?}",
        spread_fuel.consumed,
        spread.traffic(),
        rest_fuel.consumed,
        rest.traffic()
    );
    (spread_fuel, spread, rest_fuel, rest)
}

#[test]
fn inherited_sparse_array_and_non_enumerable_payload_width_do_not_change_copy_traffic() {
    let small = MemoryStore::new();
    let large = MemoryStore::new();
    assert_eq!(
        array_traffic(|| small.clone(), 1),
        array_traffic(|| large.clone(), 32_768)
    );
}

#[test]
fn copied_string_and_ordinary_field_pay_the_same_per_value_width_debit() {
    const SETUP: &str = "let input, value, result;";
    const FIELD: &str = "result = {...null, field: value};";
    let mut observations = Vec::new();
    for width in [0, 64, 65] {
        let store = MemoryStore::new();
        let mut group = store.begin(None).unwrap();
        provision(&mut group);
        let value = format!(
            "value = '{}'; input = {{ field: value }};",
            "x".repeat(width)
        );
        install(&mut group, &[SETUP, &value, COPY, FIELD]);
        run(&mut group, SETUP);
        run(&mut group, &value);
        let copied = run(&mut group, COPY).consumed;
        let defined = run(&mut group, FIELD).consumed;
        observations.push((copied, defined));
    }
    assert_eq!(observations[1].0 - observations[0].0, 1);
    assert_eq!(observations[2].0 - observations[1].0, 1);
    assert_eq!(observations[1].1 - observations[0].1, 1);
    assert_eq!(observations[2].1 - observations[1].1, 1);
    println!("String copy/definition charges by width: {observations:?}");
}

#[test]
fn typed_array_copy_fetches_backing_values_only_for_one_get_per_index() {
    const SETUP: &str = r#"
        let input = new Uint8Array(3), result, rest;
        input[1] = 82;
        const p = Object.create(Object.getPrototypeOf(input));
        p[9] = 61;
        Object.setPrototypeOf(input, p);
        input.named = 77;
    "#;
    const EXCLUDE: &str =
        "{ const {'0': zero, '1': one, '2': two, ...remaining} = input; rest = remaining; }";
    const VERIFY: &str = r#"
        emit(new Uint8Array([
            Object.getOwnPropertyNames(result).join(',') === '0,1,2,named',
            result[0] === 0 && result[1] === 82 && result[2] === 0,
            Object.getOwnPropertyNames(rest).join(',') === 'named'
        ]));
    "#;
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    provision(&mut group);
    install(&mut group, &[SETUP, COPY, EXCLUDE, VERIFY]);
    run(&mut group, SETUP);
    publish(group, "seed");

    let mut group = store.begin(Some("seed")).unwrap();
    for source in [COPY, EXCLUDE] {
        let (progress, trace) = measure(&mut group, source, BUDGET);
        complete(progress.unwrap());
        let page_reads: Vec<_> = trace
            .reads
            .iter()
            .filter(|read| read.key.space == Space::Heap && read.key.key.first() == Some(&5))
            .collect();
        // Copy uses one normal Get per live index. Rest uses only its explicit
        // GetV calls for those same three indices, never reads their payload twice.
        assert_eq!(page_reads.len(), 3);
        assert!(page_reads.iter().all(|read| read.key == page_reads[0].key));
    }
    run(&mut group, VERIFY);
    publish(group, "done");
    assert_eq!(outputs(&store, "done"), [vec![1; 3]]);
}

#[test]
fn profile14_keeps_its_rest_charges_and_does_not_admit_object_spread() {
    use pigiron::vm::create_spread_compartment;
    assert!(compile_artifact_for_profile(COPY, ScriptProfile::IterableSpread).is_err());
    let mut costs = Vec::new();
    for profile in [ScriptProfile::IterableSpread, PROFILE] {
        let mut measured = Vec::new();
        for width in [0, 65] {
            let store = MemoryStore::new();
            let mut group = store.begin(None).unwrap();
            let endowment = [Endowment {
                name: "emit".into(),
                tag: 15,
            }];
            if profile == PROFILE {
                create_object_rest_spread_compartment(&mut group, 1, &endowment).unwrap();
            } else {
                create_spread_compartment(&mut group, 1, &endowment).unwrap();
            }
            let setup = format!("let input = {{ field: '{}' }}, result;", "x".repeat(width));
            const REST: &str = "{ const {...value} = input; result = value; }";
            for source in [&setup, REST] {
                let artifact = compile_artifact_for_profile(source, profile).unwrap();
                install_for_profile(&mut group, 1, &artifact, profile).unwrap();
            }
            assert!(matches!(
                run_delivery(&mut group, 1, &setup, BUDGET).unwrap(),
                DeliveryProgress::Quiescent { .. }
            ));
            let DeliveryProgress::Quiescent { fuel } =
                run_delivery(&mut group, 1, REST, BUDGET).unwrap()
            else {
                panic!("rest should complete under its owning profile");
            };
            assert_eq!(
                fuel.schedule,
                if profile == PROFILE {
                    "pigiron-script-work-15"
                } else {
                    "pigiron-script-work-14"
                }
            );
            measured.push(fuel.consumed);
        }
        costs.push(measured);
    }
    assert_eq!(costs[0][0], costs[0][1]);
    assert_eq!(costs[1][1] - costs[1][0], 2);
    println!("rest charges profile 14/15 for widths 0/65: {costs:?}");
}

fn first_interrupted(
    group: &mut impl StoreGroup,
    source: &str,
    exact: u64,
    predicate: impl Fn(&Trace) -> bool,
) -> (u64, Trace) {
    let mut start = 1;
    let mut end = exact - 1;
    while start < end {
        let fuel = start + (end - start) / 2;
        let (progress, trace) = measure(group, source, fuel);
        assert!(matches!(
            progress.unwrap(),
            DeliveryProgress::FuelExhausted { .. }
        ));
        assert!(trace.discarded);
        if predicate(&trace) {
            end = fuel;
        } else {
            start = fuel + 1;
        }
    }
    let (progress, trace) = measure(group, source, start);
    assert!(matches!(
        progress.unwrap(),
        DeliveryProgress::FuelExhausted { .. }
    ));
    assert!(trace.discarded && predicate(&trace));
    (start, trace)
}

#[test]
fn a_staged_getter_effect_rolls_back_before_own_definition() {
    const SETUP: &str = r#"
        let input = {}, result;
        let reached = 0;
        Object.defineProperty(input, 'payload', {
            get: function () { reached++; emit(new Uint8Array([41])); return 7; },
            enumerable: true
        });
    "#;
    const VERIFY: &str = "emit(new Uint8Array([result.payload === 7, reached === 1]));";
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    provision(&mut group);
    install(&mut group, &[SETUP, COPY, VERIFY]);
    let (progress, seed) = measure(&mut group, SETUP, BUDGET);
    complete(progress.unwrap());
    let flag = property_key(ENUMERABLE, read_source_id(&seed, "payload"), "payload");
    publish(group, "seed");
    let mut group = store.begin(Some("seed")).unwrap();
    let (progress, control) = measure(&mut group, COPY, BUDGET);
    let exact = complete(progress.unwrap()).consumed;
    let target = control
        .put_keys
        .iter()
        .find(|key| {
            key.space == Space::Heap
                && key.key.first() == Some(&DESCRIPTOR)
                && key.key.get(9..) == Some(name_suffix("payload").as_slice())
        })
        .unwrap()
        .clone();
    group.discard().unwrap();

    let mut group = store.begin(Some("seed")).unwrap();
    let (first_probe, probed) = first_interrupted(&mut group, COPY, exact, |trace| {
        trace.reads.iter().any(|read| read.key == flag)
    });
    assert_eq!(probed.output_count, 0);
    let (progress, before_probe) = measure(&mut group, COPY, first_probe - 1);
    assert!(matches!(
        progress.unwrap(),
        DeliveryProgress::FuelExhausted { .. }
    ));
    assert!(before_probe.discarded && before_probe.reads.iter().all(|read| read.key != flag));
    let (first_definition, _) = first_interrupted(&mut group, COPY, exact, |trace| {
        trace.put_keys.contains(&target)
    });
    let (progress, before_definition) = measure(&mut group, COPY, first_definition - 1);
    assert!(matches!(
        progress.unwrap(),
        DeliveryProgress::FuelExhausted { .. }
    ));
    assert!(before_definition.discarded);
    assert_eq!(before_definition.output_count, 1);
    assert!(!before_definition.put_keys.contains(&target));
    let (progress, retried) = measure(&mut group, COPY, exact);
    assert_eq!(complete(progress.unwrap()).remaining, 0);
    assert_eq!(retried, control);
    run(&mut group, VERIFY);
    publish(group, "done");
    assert_eq!(outputs(&store, "done"), [vec![41], vec![1, 1]]);
    println!("first candidate probe at {first_probe}, first definition at {first_definition}, exact delivery {exact}");
}

const PENDING: &str = r#"
    'use strict';
    let first, second;
    let p1 = new Promise(resolve => { first = resolve; });
    let p2 = new Promise(resolve => { second = resolve; });
    let result;
    async function task() {
        result = {...input, middle: await p1, last: await p2};
    }
    task();
    void 0;
"#;
const FIRST: &str = "first(7);";
const SECOND: &str = "second(8);";
const VERIFY_PENDING: &str = r#"
    emit(new Uint8Array([
        result[0] === 0 && result[1] === 1 && result.middle === 7 && result.last === 8,
        result.tag === 41
    ]));
"#;

fn ownership_cycle<S: Store>(open: impl Fn() -> S, n: usize) -> [(u64, [usize; 4]); 2] {
    let store = open();
    let mut group = store.begin(None).unwrap();
    provision(&mut group);
    let seed = format!(
        r#"
        const input = {{}};
        for (let i = 0; i < {n}; i++) input[i] = i;
        Object.defineProperty(input, 'tag', {{
            enumerable: true, get: function () {{
                emit(new Uint8Array([61]));
                return 41;
            }}
        }});
    "#
    );
    install(&mut group, &[&seed, PENDING, FIRST, SECOND, VERIFY_PENDING]);
    run(&mut group, &seed);
    publish(group, "initialized");
    let mut control = store.begin(Some("initialized")).unwrap();
    let (progress, capture) = measure(&mut control, PENDING, BUDGET);
    let exact = complete(progress.unwrap()).consumed;
    control.discard().unwrap();
    let mut group = store.begin(Some("initialized")).unwrap();
    let (backlink_probe, _) = first_interrupted(&mut group, PENDING, exact, |trace| {
        trace.counts(OWNER)[0] == 1
    });
    let (progress, before_probe) = measure(&mut group, PENDING, backlink_probe - 1);
    assert!(matches!(
        progress.unwrap(),
        DeliveryProgress::FuelExhausted { .. }
    ));
    assert_eq!(before_probe.counts(OWNER), [0, 0, 0]);
    assert!(before_probe.discarded);
    assert_eq!(before_probe.output_count, 1);
    let (stage, staged) = first_interrupted(&mut group, PENDING, exact, |trace| {
        trace.counts(SLOT)[1] == 1
    });
    assert_eq!(staged.counts(OWNER), [1, 1, 0]);
    let (progress, before_stage) = measure(&mut group, PENDING, stage - 1);
    assert!(matches!(
        progress.unwrap(),
        DeliveryProgress::FuelExhausted { .. }
    ));
    assert!(before_stage.discarded);
    assert_eq!(before_stage.counts(SLOT), [0, 0, 0]);
    assert_eq!(before_stage.counts(OWNER), [1, 0, 0]);
    let (progress, retried) = measure(&mut group, PENDING, exact);
    assert_eq!(complete(progress.unwrap()).remaining, 0);
    assert_eq!(retried, capture);
    println!("literal capture {n} keys: backlink probe {backlink_probe}, paired stage {stage}, complete {exact}");
    assert_eq!(capture.counts(SLOT), [0, 1, 0]);
    assert_eq!(capture.counts(OWNER), [1, 1, 0]);
    let owner = capture
        .put_keys
        .iter()
        .find(|key| key.space == Space::Execution && key.key.starts_with(OWNER))
        .unwrap()
        .clone();
    let slot = capture
        .put_keys
        .iter()
        .find(|key| key.space == Space::Execution && key.key.starts_with(SLOT))
        .unwrap()
        .clone();
    publish(group, "sleep");
    assert_eq!(outputs(&store, "sleep"), [vec![61]]);
    drop(store);

    let mut observations = Vec::new();
    for (source, before, after, wakes_again) in [
        (FIRST, "sleep", "resuspended", true),
        (SECOND, "resuspended", "done", false),
    ] {
        let store = open();
        let head = store.snapshot().unwrap().unwrap();
        let records = store.read(&head, &[slot.clone(), owner.clone()]).unwrap();
        if wakes_again {
            assert_eq!(records[0].as_ref().unwrap().len(), 16);
        } else {
            assert!(records[0].is_none());
        }
        assert_eq!(records[1].as_ref().unwrap().len(), 12);
        let mut control = store.begin(Some(before)).unwrap();
        let (progress, traced) = measure(&mut control, source, BUDGET);
        let exact = complete(progress.unwrap()).consumed;
        control.discard().unwrap();
        assert_eq!(traced.counts(SLOT), [1, usize::from(wakes_again), 1]);
        assert_eq!(
            traced.counts(OWNER),
            [1 + usize::from(wakes_again), usize::from(wakes_again), 1]
        );
        assert!(!traced.reads.iter().any(|read| {
            read.key == property_key(DESCRIPTOR, &owner.key[OWNER.len()..], "tag")
        }));
        let mut group = store.begin(Some(before)).unwrap();
        for prefix in [SLOT, OWNER] {
            let (first_validate, _) = first_interrupted(&mut group, source, exact, |trace| {
                trace.counts(prefix)[0] > 0
            });
            let (progress, failed) = measure(&mut group, source, first_validate - 1);
            assert!(matches!(
                progress.unwrap(),
                DeliveryProgress::FuelExhausted { .. }
            ));
            assert_eq!(failed.counts(prefix)[0], 0);
            assert!(failed.discarded);
        }
        let (first_delete, deleting) = first_interrupted(&mut group, source, exact, |trace| {
            trace.counts(SLOT)[2] == 1
        });
        assert_eq!(deleting.counts(OWNER)[2], 1);
        let (progress, failed) = measure(&mut group, source, first_delete - 1);
        assert!(matches!(
            progress.unwrap(),
            DeliveryProgress::FuelExhausted { .. }
        ));
        assert!(failed.discarded);
        for prefix in [SLOT, OWNER] {
            assert_eq!(failed.counts(prefix)[2], 0);
        }
        let (progress, retry) = measure(&mut group, source, exact);
        assert_eq!(complete(progress.unwrap()).remaining, 0);
        assert_eq!(retry, traced);
        publish(group, after);
        assert!(outputs(&store, after).is_empty());
        println!(
            "completed literal {n} keys, {after}: {exact} fuel {:?}",
            traced.traffic()
        );
        observations.push((exact, traced.traffic()));
    }
    let store = open();
    let final_head = store.snapshot().unwrap().unwrap();
    assert_eq!(store.read(&final_head, &[owner]).unwrap(), [None]);
    let mut group = store.begin(Some("done")).unwrap();
    run(&mut group, VERIFY_PENDING);
    publish(group, "checked");
    assert_eq!(outputs(&store, "checked"), [vec![1, 1]]);
    observations.try_into().unwrap()
}

#[test]
fn literal_ownership_has_constant_work_after_small_and_large_copies() {
    let small = MemoryStore::new();
    let large = MemoryStore::new();
    assert_eq!(
        ownership_cycle(|| small.clone(), 16),
        ownership_cycle(|| large.clone(), 32)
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
            std::env::temp_dir().join(format!("pigiron-object-rest-spread-{}", std::process::id()));
        fs::create_dir(&path).unwrap();
        let directory = Directory(path);
        assert_eq!(
            ownership_cycle(
                || SqliteStore::open(directory.0.join("small.sqlite")).unwrap(),
                16
            ),
            ownership_cycle(
                || SqliteStore::open(directory.0.join("large.sqlite")).unwrap(),
                32
            ),
        );
    }
}

#[test]
fn combined_snapshot_allows_maximum_string_and_stops_before_virtual_key_work_on_max_plus_one() {
    let half = "x".repeat(32_768);
    let seed = format!(
        r#"
        const half = '{half}';
        const input = half + half;
        const over = new String(input);
        Object.defineProperty(over, 'extra', {{ get: function () {{ emit(new Uint8Array([98])); }} }});
        let result;
    "#
    );
    const TOO_MANY: &str = "emit(new Uint8Array([99])); result = {...over};";
    const VERIFY: &str = "emit(new Uint8Array([result[0] === 'x' && result[65535] === 'x' && !(65536 in result) && !('length' in result)]));";
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    provision(&mut group);
    install(&mut group, &[&seed, COPY, TOO_MANY, VERIFY]);
    run(&mut group, &seed);
    let exact = run(&mut group, COPY);
    let (progress, trace) = measure(&mut group, TOO_MANY, BUDGET);
    let progress = progress.unwrap();
    assert!(
        matches!(
            progress,
            DeliveryProgress::ResourceExhausted {
                resource: "own-key-result-count",
                ..
            }
        ),
        "{progress:?}"
    );
    assert!(trace.discarded);
    assert_eq!(trace.output_count, 1);
    assert_eq!(
        trace
            .reads
            .iter()
            .filter(|read| read.key.space == Space::Heap && read.key.key.first() == Some(&0x0b))
            .count(),
        1
    );
    assert!(!trace
        .reads
        .iter()
        .any(|read| read.key.space == Space::Heap && read.key.key.first() == Some(&16)));
    run(&mut group, VERIFY);
    publish(group, "done");
    assert_eq!(outputs(&store, "done"), [vec![1]]);
    println!(
        "65,537 snapshot candidates took {} fuel; max plus one {progress:?}",
        exact.consumed
    );
}

#[test]
fn snapshot_code_unit_cap_applies_before_any_copied_get() {
    let half = "k".repeat(32_767);
    let seed = format!(
        r#"
        const half = '{half}';
        let input = Object.create(null), result;
        for (let i = 10; i < 26; i++) input['' + i + half + half] = i;
    "#
    );
    const EXTRA: &str = "Object.defineProperty(input, 'x', {value: 9});";
    const VERIFY: &str =
        "emit(new Uint8Array([Object.getOwnPropertyNames(result).length === 16]));";
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    provision(&mut group);
    install(&mut group, &[&seed, COPY, EXTRA, VERIFY]);
    run(&mut group, &seed);
    let exact = run(&mut group, COPY);
    run(&mut group, EXTRA);
    let (progress, trace) = measure(&mut group, COPY, BUDGET);
    let progress = progress.unwrap();
    assert!(
        matches!(
            progress,
            DeliveryProgress::ResourceExhausted {
                resource: "own-key-result-code-units",
                ..
            }
        ),
        "{progress:?}"
    );
    assert!(trace.discarded);
    assert!(!trace.reads.iter().any(|read| {
        read.key.space == Space::Heap
            && matches!(read.key.key.first(), Some(&DESCRIPTOR | &ENUMERABLE))
    }));
    run(&mut group, VERIFY);
    publish(group, "done");
    assert_eq!(outputs(&store, "done"), [vec![1]]);
    println!(
        "1,048,576 snapshot name units took {} fuel; max plus one {progress:?}",
        exact.consumed
    );
}

#[test]
fn rest_exclusion_reuses_the_explicit_get_of_a_large_value() {
    let value = "w".repeat(32_768);
    let seed = format!("let input = {{ skip: '{value}', keep: 11 }}, taken, rest;");
    const VERIFY: &str =
        "emit(new Uint8Array([taken.length === 32768, rest.keep === 11, !('skip' in rest)]));";
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    provision(&mut group);
    install(&mut group, &[&seed, REST_BINDING, VERIFY]);
    let (progress, supplied) = measure(&mut group, &seed, BUDGET);
    complete(progress.unwrap());
    let source = read_source_id(&supplied, "skip");
    let (progress, trace) = measure(&mut group, REST_BINDING, BUDGET);
    complete(progress.unwrap());
    let read = property_key(DESCRIPTOR, source, "skip");
    let gets: Vec<_> = trace.reads.iter().filter(|item| item.key == read).collect();
    assert_eq!(gets.len(), 1);
    assert!(gets[0].bytes > 65_536);
    assert!(!trace
        .reads
        .iter()
        .any(|item| item.key == property_key(ENUMERABLE, source, "skip")));
    run(&mut group, VERIFY);
    publish(group, "done");
    assert_eq!(outputs(&store, "done"), [vec![1; 3]]);
}

#[test]
fn rest_charges_candidate_width_only_for_string_pair_comparisons() {
    const PLAIN: &str = "excluded = 'missing';";
    const SYMBOL: &str = "excluded = Symbol.iterator;";
    const REST: &str = "{ const {[excluded]: direct, ...remaining} = input; result = remaining; }";
    let mut costs = Vec::new();
    for width in [64, 65] {
        let seed = format!(
            "let input = Object.create(null), excluded, result; input['{}'] = 11;",
            "x".repeat(width)
        );
        let store = MemoryStore::new();
        let mut group = store.begin(None).unwrap();
        provision(&mut group);
        install(&mut group, &[&seed, PLAIN, SYMBOL, COPY, REST]);
        run(&mut group, &seed);
        let copy = run(&mut group, COPY).consumed;
        run(&mut group, PLAIN);
        let string = run(&mut group, REST).consumed;
        run(&mut group, SYMBOL);
        let mixed = run(&mut group, REST).consumed;
        costs.push([copy, string, mixed]);
    }
    assert_eq!(
        [0, 1, 2].map(|index| costs[1][index] - costs[0][index]),
        [1, 2, 1]
    );
    println!("spread/String-pair/Symbol-pair charges by name width: {costs:?}");
}
