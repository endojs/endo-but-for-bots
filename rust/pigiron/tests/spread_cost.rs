//! Physical point traffic and fuel across native spread deliveries.

use pigiron::{
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    store::{
        Change, MemoryStore, NextHead, Output, PointKey, Publication, Space, Store, StoreError,
        StoreGroup, SPREAD_FORMAT,
    },
    vm::{create_spread_compartment, run_delivery, DeliveryProgress, Endowment, FuelAccounting},
};

const BUDGET: u64 = 3_000_000;
const PROFILE: ScriptProfile = ScriptProfile::IterableSpread;
const ENTRY: &[u8] = b"script-spread-entry/";
const HEADER: &[u8] = b"script-spread-builder/";
const SLOT: &[u8] = b"script-async-spread/";
const CALLEE: &[u8] = b"script-spread-callee/";
const RECEIVER: &[u8] = b"script-spread-receiver/";

fn install(group: &mut impl StoreGroup, sources: &[&str]) {
    for source in sources {
        let artifact = compile_artifact_for_profile(source, PROFILE)
            .unwrap_or_else(|error| panic!("compile {:.100}: {error:?}", source));
        install_for_profile(group, 1, &artifact, PROFILE).unwrap();
    }
}

fn provision(group: &mut impl StoreGroup) {
    create_spread_compartment(
        group,
        1,
        &[Endowment {
            name: "emit".into(),
            tag: 14,
        }],
    )
    .unwrap();
}

fn complete(progress: DeliveryProgress) -> FuelAccounting {
    let DeliveryProgress::Quiescent { fuel } = progress else {
        panic!("expected quiescence, got {progress:?}");
    };
    assert_eq!(fuel.schedule, "pigiron-script-work-14");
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
                format_version: SPREAD_FORMAT.into(),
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
            assert_eq!(record.tag, 14);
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
    fn reads_matching<'a>(&'a self, prefix: &'a [u8]) -> impl Iterator<Item = &'a Read> {
        self.reads
            .iter()
            .filter(move |read| matching(&read.key, prefix))
    }

    fn counts(&self, prefix: &[u8]) -> [usize; 3] {
        [
            self.reads_matching(prefix).count(),
            self.put_keys
                .iter()
                .filter(|key| matching(key, prefix))
                .count(),
            self.delete_keys
                .iter()
                .filter(|key| matching(key, prefix))
                .count(),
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

    fn report(&self, label: &str, fuel: u64) {
        println!("{label}: fuel {fuel}, reads/puts/deletes {}/{}/{}, returned bytes {}, entry traffic {:?}",
            self.reads.len(), self.put_keys.len(), self.delete_keys.len(),
            self.reads.iter().map(|read| read.bytes).sum::<usize>(), self.counts(ENTRY));
    }
}

fn matching(key: &PointKey, prefix: &[u8]) -> bool {
    key.space == Space::Execution && key.key.starts_with(prefix)
}

const SETUP: &str = r#"
    'use strict';
    let first, second, third, reject;
    const p1 = new Promise(function (yes) { first = yes; });
    const p2 = new Promise(function (yes) { second = yes; });
    const p3 = new Promise(function (yes, no) { third = yes; reject = no; });
    let owner = { marker: 42 }, original = owner;
    owner.method = function (firstArg) {
        emit(new Uint8Array([
            this === original, this.marker, firstArg, arguments.length,
            arguments[arguments.length - 3], arguments[arguments.length - 2],
            arguments[arguments.length - 1]
        ]));
    };
    const last = {};
    last[Symbol.iterator] = function () {
        let more = true;
        return { next: function () {
            if (!more) return {done: true};
            more = false;
            emit(new Uint8Array([31]));
            return {value: 9, done: false};
        } };
    };
    async function task() {
        try { owner.method(...input, await p1, await p2, ...await p3); }
        catch (error) { emit(new Uint8Array([error])); }
    }
"#;
const START: &str = "task(); void 0;";
const FIRST: &str = "
    owner.method = function () { emit(new Uint8Array([99])); };
    owner = {};
    first(7);
";
const SECOND: &str = "second(8);";
const FINAL: &str = "third(last);";
const REJECT: &str = "reject(23);";

fn seed(store: &impl Store, n: usize) -> (u64, Trace) {
    let data = format!("const input = [6]; input.length = {n};");
    let mut group = store.begin(None).unwrap();
    provision(&mut group);
    install(
        &mut group,
        &[&data, SETUP, START, FIRST, SECOND, FINAL, REJECT],
    );
    run(&mut group, &data);
    run(&mut group, SETUP);
    let (progress, trace) = measure(&mut group, START, BUDGET);
    let fuel = complete(progress.unwrap()).consumed;
    assert_eq!(trace.counts(ENTRY), [0, n, 0]);
    assert_eq!(trace.counts(SLOT), [0, 1, 0]);
    for prefix in [CALLEE, RECEIVER] {
        assert_eq!(trace.counts(prefix), [0, 1, 0]);
    }
    publish(group, "first");
    assert!(outputs(store, "first").is_empty());
    (fuel, trace)
}

fn wake(store: &impl Store, old: &str, new: &str, source: &str) -> (u64, Trace) {
    let mut group = store.begin(Some(old)).unwrap();
    let (progress, trace) = measure(&mut group, source, BUDGET);
    let fuel = complete(progress.unwrap()).consumed;
    assert_eq!(trace.counts(ENTRY), [0, 1, 0]);
    assert_eq!(trace.counts(SLOT), [1, 1, 1]);
    assert!(trace.counts(HEADER)[0] < 5);
    for prefix in [CALLEE, RECEIVER] {
        assert_eq!(trace.counts(prefix), [0; 3]);
    }
    publish(group, new);
    assert!(outputs(store, new).is_empty());
    (fuel, trace)
}

fn first_stop_with(
    group: &mut impl StoreGroup,
    source: &str,
    exact: u64,
    predicate: impl Fn(&Trace) -> bool,
) -> (u64, Trace) {
    let mut low = 1;
    let mut high = exact - 1;
    while low < high {
        let mid = low + (high - low) / 2;
        let (progress, trace) = measure(group, source, mid);
        assert!(matches!(
            progress.unwrap(),
            DeliveryProgress::FuelExhausted { .. }
        ));
        assert!(trace.discarded);
        if predicate(&trace) {
            high = mid;
        } else {
            low = mid + 1;
        }
    }
    let (progress, trace) = measure(group, source, low);
    let DeliveryProgress::FuelExhausted { fuel } = progress.unwrap() else {
        panic!("expected an interrupted delivery");
    };
    assert!(trace.discarded && predicate(&trace));
    trace.report("partial rollback", fuel.consumed);
    (low, trace)
}

fn finish(store: &impl Store, n: usize, reject: bool, retry: bool) -> (u64, Trace) {
    let source = if reject { REJECT } else { FINAL };
    let mut group = store.begin(Some("third")).unwrap();
    let (progress, control) = measure(&mut group, source, BUDGET);
    let exact = complete(progress.unwrap()).consumed;
    if retry {
        group.discard().unwrap();
        group = store.begin(Some("third")).unwrap();
        if !reject && n == 32 {
            let (_, callback) =
                first_stop_with(&mut group, source, exact, |trace| trace.output_count == 1);
            assert_eq!(callback.counts(ENTRY), [0, 0, 0]);
            let (_, assembly) = first_stop_with(&mut group, source, exact, |trace| {
                trace.counts(ENTRY)[0] > 0
            });
            assert_eq!(assembly.counts(ENTRY), [1, 1, 0]);
            let (first_delete, retirement) = first_stop_with(&mut group, source, exact, |trace| {
                trace.counts(ENTRY)[2] > 0
            });
            assert_eq!(retirement.counts(ENTRY), [n + 3, 1, n + 3]);
            let (progress, retirement_stop) = measure(&mut group, source, first_delete - 1);
            let DeliveryProgress::FuelExhausted { fuel } = progress.unwrap() else {
                panic!("expected retirement debit to fail");
            };
            assert!(retirement_stop.discarded);
            assert_eq!(retirement_stop.counts(ENTRY), [n + 3, 1, 0]);
            retirement_stop.report("unpaid retirement debit", fuel.consumed);
        }
        let (progress, failed) = measure(&mut group, source, exact - 1);
        assert!(matches!(
            progress.unwrap(),
            DeliveryProgress::FuelExhausted { .. }
        ));
        assert!(failed.discarded);
        assert_eq!(store.snapshot().unwrap().unwrap().revision, "third");
        let (progress, replay) = measure(&mut group, source, exact);
        assert_eq!(complete(progress.unwrap()).remaining, 0);
        assert_eq!(replay, control);
    }
    let count = n + 3;
    if reject {
        assert_eq!(control.counts(ENTRY), [0, 0, n + 2]);
    } else {
        assert_eq!(control.counts(ENTRY), [count, 1, count]);
        for (index, read) in control.reads_matching(ENTRY).enumerate() {
            assert!(read.bound.is_some_and(|bound| bound <= 131_077));
            assert_eq!(
                &read.key.key[ENTRY.len() + 8..],
                &(index as u32).to_be_bytes()
            );
        }
    }
    assert_eq!(control.counts(SLOT), [1, 0, 1]);
    for prefix in [CALLEE, RECEIVER] {
        assert_eq!(control.counts(prefix), [usize::from(!reject), 0, 1]);
    }
    if !reject {
        let mut assembly = control.reads.iter().filter(|read| {
            [CALLEE, RECEIVER, ENTRY]
                .iter()
                .any(|prefix| matching(&read.key, prefix))
        });
        for prefix in [CALLEE, RECEIVER] {
            let read = assembly.next().unwrap();
            assert!(matching(&read.key, prefix));
            assert!(read.bound.is_some_and(|bound| bound <= 131_073));
        }
        assert!(assembly.all(|read| matching(&read.key, ENTRY)));
    }
    publish(group, "done");
    if reject {
        assert_eq!(outputs(store, "done"), [vec![23]]);
    } else {
        assert_eq!(
            outputs(store, "done"),
            [vec![31], vec![1, 42, 6, count as u8, 7, 8, 9]]
        );
    }
    (exact, control)
}

#[test]
fn spread_wakes_use_fixed_metadata_and_terminal_assembly_is_linear() {
    let mut all = Vec::new();
    for n in [16, 32] {
        let store = MemoryStore::new();
        let (fuel, start) = seed(&store, n);
        start.report("capture", fuel);
        let first = wake(&store.clone(), "first", "second", FIRST);
        first.1.report("first wake", first.0);
        let second = wake(&store.clone(), "second", "third", SECOND);
        second.1.report("second wake", second.0);
        let (fuel, terminal) = finish(&store.clone(), n, false, true);
        terminal.report("terminal assembly", fuel);
        all.push((first, second));
    }
    for index in [0, 1] {
        let pair = |n: usize| if index == 0 { &all[n].0 } else { &all[n].1 };
        assert_eq!(pair(0).0, pair(1).0);
        assert_eq!(pair(0).1.traffic(), pair(1).1.traffic());
        for prefix in [ENTRY, HEADER, SLOT] {
            assert_eq!(pair(0).1.counts(prefix), pair(1).1.counts(prefix));
        }
    }

    let store = MemoryStore::new();
    seed(&store, 32);
    wake(&store, "first", "second", FIRST);
    wake(&store, "second", "third", SECOND);
    let (fuel, rejected) = finish(&store, 32, true, true);
    rejected.report("rejection retirement", fuel);
}

#[cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]
#[test]
fn cold_sqlite_spread_restarts_in_three_processes() {
    use std::{fs, path::PathBuf, process::Command};
    struct Directory(PathBuf);
    impl Drop for Directory {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    let path = std::env::temp_dir().join(format!("pigiron-spread-cost-{}", std::process::id()));
    fs::create_dir(&path).unwrap();
    let directory = Directory(path);
    for phase in ["seed", "wake", "finish"] {
        let child = Command::new(std::env::current_exe().unwrap())
            .args([
                "--ignored",
                "--exact",
                "spread_cost_sqlite_child",
                "--nocapture",
            ])
            .env("PIGIRON_SPREAD_COST_PHASE", phase)
            .env("PIGIRON_SPREAD_COST_DB", directory.0.join("spread.sqlite"))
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
#[ignore = "invoked by cold_sqlite_spread_restarts_in_three_processes"]
fn spread_cost_sqlite_child() {
    use pigiron::sqlite::SqliteStore;
    let Ok(phase) = std::env::var("PIGIRON_SPREAD_COST_PHASE") else {
        return;
    };
    let path = std::env::var_os("PIGIRON_SPREAD_COST_DB").unwrap();
    let open = || SqliteStore::open(&path).unwrap();
    match phase.as_str() {
        "seed" => {
            seed(&open(), 32);
        }
        "wake" => {
            let (fuel, trace) = wake(&open(), "first", "second", FIRST);
            trace.report("cold first wake", fuel);
            let (fuel, trace) = wake(&open(), "second", "third", SECOND);
            trace.report("cold second wake", fuel);
        }
        "finish" => {
            let (fuel, trace) = finish(&open(), 32, false, true);
            trace.report("cold final wake", fuel);
            let reopened = open();
            let head = reopened.snapshot().unwrap().unwrap();
            let mut retired: Vec<_> = trace
                .delete_keys
                .into_iter()
                .filter(|key| {
                    [ENTRY, HEADER, SLOT]
                        .iter()
                        .any(|prefix| matching(key, prefix))
                })
                .collect();
            retired.sort();
            retired.dedup();
            assert!(reopened
                .read(&head, &retired)
                .unwrap()
                .iter()
                .all(Option::is_none));
        }
        _ => panic!("unknown spread subprocess phase {phase}"),
    }
    println!("{phase} completed in process {}", std::process::id());
}

#[test]
fn assembly_stops_at_the_first_value_exceeding_its_declared_bytes() {
    use pigiron::store::StoreErrorKind;
    let value = "z".repeat(512);
    let seed = format!(
        r#"
        'use strict';
        let allow;
        const gate = new Promise(function (resolve) {{ allow = resolve; }});
        const value = '{value}';
        async function task() {{
            const result = [...[value, value, value], ...await gate];
            emit(new Uint8Array([result.length]));
        }}
        task();
        void 0;
    "#
    );
    const WAKE: &str = "allow([]);";
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    provision(&mut group);
    install(&mut group, &[&seed, WAKE]);
    let (progress, trace) = measure(&mut group, &seed, BUDGET);
    complete(progress.unwrap());
    let header = trace
        .put_keys
        .iter()
        .find(|key| matching(key, HEADER))
        .unwrap()
        .clone();
    let entries: Vec<_> = trace
        .put_keys
        .iter()
        .filter(|key| matching(key, ENTRY))
        .cloned()
        .collect();
    assert_eq!(entries.len(), 3);
    publish(group, "sleep");

    let head = store.snapshot().unwrap().unwrap();
    let packed = store.read(&head, &entries).unwrap();
    assert!(packed
        .iter()
        .all(|record| record.as_ref().unwrap().len() == 4 + 1025));
    let mut record = store
        .read(&head, std::slice::from_ref(&header))
        .unwrap()
        .pop()
        .unwrap()
        .unwrap();
    assert_eq!(record.len(), 30);
    assert_eq!(&record[26..], &(3 * 1025_u32).to_be_bytes());
    record[26..].copy_from_slice(&(1025_u32 + 512).to_be_bytes());

    let mut group = store.begin(Some("sleep")).unwrap();
    group.stage_group(&[Change::Put(header, record)]).unwrap();
    let (progress, trace) = measure(&mut group, WAKE, BUDGET);
    assert_eq!(progress.unwrap_err().kind, StoreErrorKind::Corrupt);
    assert_eq!(trace.counts(ENTRY), [2, 0, 0]);
    assert_eq!(
        trace
            .reads_matching(ENTRY)
            .map(|read| &read.key)
            .collect::<Vec<_>>(),
        [&entries[0], &entries[1]]
    );
    assert_eq!(trace.output_count, 0);
}

#[test]
fn sparse_builder_length_reaches_uint32_limit_without_reading_holes() {
    const SEED: &str = r#"
        let allow;
        const gate = new Promise(resolve => { allow = resolve; });
        async function task() {
            const result = [...[], ...await gate];
            emit(new Uint8Array([result.length === 4294967295,
                !(0 in result), result[4294967294] === 9]));
        }
        task();
        void 0;
    "#;
    const OVER: &str = "emit(new Uint8Array([99])); allow([9, 10]);";
    const EXACT: &str = "allow([9]);";
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    provision(&mut group);
    install(&mut group, &[SEED, OVER, EXACT]);
    let (progress, trace) = measure(&mut group, SEED, BUDGET);
    complete(progress.unwrap());
    assert_eq!(trace.counts(ENTRY), [0, 0, 0]);
    let key = trace
        .put_keys
        .iter()
        .find(|key| matching(key, HEADER))
        .unwrap()
        .clone();
    publish(group, "sleep");

    let head = store.snapshot().unwrap().unwrap();
    let mut record = store
        .read(&head, std::slice::from_ref(&key))
        .unwrap()
        .pop()
        .unwrap()
        .unwrap();
    assert_eq!(record.len(), 30);
    assert_eq!(&record[18..], &[0; 12]);
    // The checkpoint's empty stored entry list represents a sparse Array.
    // Advance its logical index directly to isolate the u32 boundary.
    record[18..22].copy_from_slice(&(u32::MAX - 1).to_be_bytes());

    let mut group = store.begin(Some("sleep")).unwrap();
    group.stage_group(&[Change::Put(key, record)]).unwrap();
    let (progress, stopped) = measure(&mut group, OVER, BUDGET);
    assert!(matches!(
        progress.unwrap(),
        DeliveryProgress::ResourceExhausted {
            resource: "array-length",
            ..
        }
    ));
    assert!(stopped.discarded);
    assert_eq!(stopped.output_count, 1);
    assert_eq!(stopped.counts(ENTRY), [0, 1, 0]);
    let (progress, trace) = measure(&mut group, EXACT, BUDGET);
    complete(progress.unwrap());
    assert_eq!(trace.counts(ENTRY), [1, 1, 1]);
    publish(group, "done");
    assert_eq!(outputs(&store, "done"), [vec![1; 3]]);
}
