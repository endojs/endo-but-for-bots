//! Delivery-boundary observations. These count engine/store traffic, including
//! discarded overlays, independently of the engine's fuel accounting.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;

use pigiron::{
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    store::{
        Change, MemoryStore, NextHead, Output, PointKey, Publication, Space, Store, StoreError,
        StoreGroup, FOR_IN_FORMAT,
    },
    vm::{create_for_in_compartment, run_delivery, DeliveryProgress, Endowment},
};

const BUDGET: u64 = 1_000_000;
const START: &str = "run(true); void 0;";
const CONTROL: &str = "run(false); void 0;";
const WAKE: &str = "release(0);";
const SLOT: &[u8] = b"script-async-for-in/";
const CURSOR: &[u8] = b"script-for-in-cursor/";
const SNAPSHOT: &[u8] = b"script-for-in-snapshot/";
const SEEN: &[u8] = b"script-for-in-seen/";
const VISIT: &[u8] = b"script-for-in-visit/";
const STRING_DESCRIPTOR: u8 = 2;
const ENUMERABLE_FLAG: u8 = 22;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Operation {
    Read(Option<usize>),
    Put,
    Delete,
}

#[derive(Debug, PartialEq, Eq)]
struct Point {
    operation: Operation,
    key: PointKey,
    bytes: usize,
}

#[derive(Debug, Default, PartialEq, Eq)]
struct Trace {
    read_requests: usize,
    stage_requests: usize,
    points: Vec<Point>,
    outputs: Vec<Output>,
    discards: usize,
    fuel: u64,
}

impl Trace {
    fn add(&mut self, operation: Operation, key: &PointKey, bytes: usize) {
        self.points.push(Point {
            operation,
            key: key.clone(),
            bytes,
        });
    }

    fn changes(&mut self, changes: &[Change]) {
        self.stage_requests += 1;
        for change in changes {
            match change {
                Change::Put(key, value) => self.add(Operation::Put, key, value.len()),
                Change::Delete(key) => self.add(Operation::Delete, key, 0),
            }
        }
    }

    fn records<'a>(&'a self, prefix: &'a [u8]) -> impl Iterator<Item = &'a Point> {
        self.points.iter().filter(move |point| {
            point.key.space == Space::Execution && point.key.key.starts_with(prefix)
        })
    }

    fn counts(&self, prefix: &[u8]) -> [usize; 3] {
        let mut counts = [0; 3];
        for point in self.records(prefix) {
            counts[match point.operation {
                Operation::Read(_) => 0,
                Operation::Put => 1,
                Operation::Delete => 2,
            }] += 1;
        }
        counts
    }

    // Include key bytes even for misses and deletes.
    fn traffic(&self) -> [usize; 6] {
        let mut result = [0; 6];
        for point in &self.points {
            let index = match point.operation {
                Operation::Read(_) => 0,
                Operation::Put => 1,
                Operation::Delete => 2,
            };
            result[index] += 1;
            result[index + 3] += point.key.key.len() + point.bytes;
        }
        result
    }
}

struct Observed<'a, G> {
    group: &'a mut G,
    trace: &'a mut Trace,
}

impl<G: StoreGroup> StoreGroup for Observed<'_, G> {
    fn checkpoint_format(&self) -> &str {
        self.group.checkpoint_format()
    }

    fn fail_group(&mut self) {
        self.group.fail_group();
    }

    fn stage_group(&mut self, changes: &[Change]) -> Result<(), StoreError> {
        self.trace.changes(changes);
        self.group.stage_group(changes)
    }

    fn begin_delivery(&mut self) -> Result<(), StoreError> {
        self.group.begin_delivery()
    }

    fn stage(&mut self, changes: &[Change], outputs: &[Output]) -> Result<(), StoreError> {
        self.trace.changes(changes);
        self.trace.outputs.extend_from_slice(outputs);
        self.group.stage(changes, outputs)
    }

    fn read(&mut self, keys: &[PointKey]) -> Result<Vec<Option<Vec<u8>>>, StoreError> {
        self.trace.read_requests += 1;
        let values = self.group.read(keys)?;
        for (key, value) in keys.iter().zip(&values) {
            self.trace.add(
                Operation::Read(None),
                key,
                value.as_ref().map_or(0, Vec::len),
            );
        }
        Ok(values)
    }

    fn read_bounded(
        &mut self,
        key: &PointKey,
        max_bytes: usize,
    ) -> Result<Option<Vec<u8>>, StoreError> {
        self.trace.read_requests += 1;
        let value = self.group.read_bounded(key, max_bytes)?;
        self.trace.add(
            Operation::Read(Some(max_bytes)),
            key,
            value.as_ref().map_or(0, Vec::len),
        );
        Ok(value)
    }

    fn finish_delivery(&mut self) -> Result<(), StoreError> {
        self.group.finish_delivery()
    }

    fn discard_delivery(&mut self) -> Result<(), StoreError> {
        self.trace.discards += 1;
        self.group.discard_delivery()
    }

    fn discard(self) -> Result<(), StoreError> {
        unreachable!("the test manages publication outside the observation boundary")
    }

    fn commit(self, _next: NextHead, _retire: &[String]) -> Publication {
        unreachable!("the test manages publication outside the observation boundary")
    }
}

fn deliver(group: &mut impl StoreGroup, source: &str, budget: u64, failed: bool) -> Trace {
    let mut trace = Trace::default();
    let progress = run_delivery(
        &mut Observed {
            group,
            trace: &mut trace,
        },
        1,
        source,
        budget,
    )
    .unwrap();
    let fuel = match (failed, progress) {
        (false, DeliveryProgress::Quiescent { fuel })
        | (true, DeliveryProgress::FuelExhausted { fuel }) => fuel,
        _ => panic!("unexpected delivery outcome: {progress:?}"),
    };
    assert_eq!(fuel.schedule, "pigiron-script-work-11");
    assert_eq!(fuel.initial, fuel.consumed + fuel.remaining);
    assert_eq!(trace.discards, usize::from(failed));
    trace.fuel = fuel.consumed;
    trace
}

fn publish(group: impl StoreGroup, revision: &str) {
    assert!(matches!(
        group.commit(
            NextHead {
                revision: revision.into(),
                format_version: FOR_IN_FORMAT.into(),
                consumer: Vec::new(),
            },
            &[],
        ),
        Publication::Committed(_)
    ));
}

fn output(store: &impl Store, revision: &str) -> Vec<Vec<u8>> {
    let head = store.snapshot().unwrap().unwrap();
    store
        .batch(&head, revision)
        .unwrap()
        .unwrap_or_default()
        .into_iter()
        .map(|record| {
            assert_eq!(record.tag, 7);
            record.payload
        })
        .collect()
}

fn install(group: &mut impl StoreGroup, sources: &[&str]) {
    create_for_in_compartment(
        group,
        1,
        &[Endowment {
            name: "emit".into(),
            tag: 7,
        }],
    )
    .unwrap();
    let profile = ScriptProfile::ForIn;
    for source in sources {
        let artifact = compile_artifact_for_profile(source, profile).unwrap();
        install_for_profile(group, 1, &artifact, profile).unwrap();
    }
}

fn seed(store: &impl Store, n: usize) -> Vec<Vec<u8>> {
    seed_with_inline_value(store, n, None)
}

fn seed_with_inline_value(
    store: &impl Store,
    n: usize,
    inline_value: Option<&str>,
) -> Vec<Vec<u8>> {
    let mut setup = String::from("let source = Object.create(null);");
    let keys: Vec<_> = (0..n)
        .map(|index| {
            let key = format!("k{index:03}");
            match (index, inline_value) {
                (1, Some(value)) => write!(setup, "source.{key} = '{value}';").unwrap(),
                _ => write!(setup, "source.{key} = 0;").unwrap(),
            }
            key.into_bytes()
        })
        .collect();
    let define = r#"
        let release;
        async function run(suspend) {
            for (const key in source) {
                emit(new Uint8Array([
                    107, 48 + (key[1] - 0), 48 + (key[2] - 0), 48 + (key[3] - 0)
                ]));
                if (suspend) {
                    await new Promise(function (resolve) { release = resolve; });
                }
            }
            emit(new Uint8Array([255]));
        }
        void 0;
    "#;
    let mut group = store.begin(None).unwrap();
    install(&mut group, &[&setup, define, START, CONTROL, WAKE]);
    let setup_trace = deliver(&mut group, &setup, BUDGET, false);
    if let Some(value) = inline_value {
        let descriptor = setup_trace
            .points
            .iter()
            .find(|point| {
                point.operation == Operation::Put
                    && point.key.space == Space::Heap
                    && point.key.key.first() == Some(&STRING_DESCRIPTOR)
                    && point.key.key.get(9..) == Some(&[0, b'k', 0, b'0', 0, b'0', 0, b'1'])
            })
            .expect("the k001 descriptor stages its value inline");
        let units = value.encode_utf16().count();
        assert!(descriptor.bytes > 2 * units);
        println!(
            "inline value {units} code units, packed descriptor {} payload bytes",
            descriptor.bytes
        );
    }
    deliver(&mut group, define, BUDGET, false);
    publish(group, "seed");
    assert!(output(store, "seed").is_empty());
    keys
}

fn report(phase: &str, n: usize, trace: &Trace) {
    println!(
        "{phase} {n}: fuel {}, read/stage requests {}/{}, point counts and key+payload bytes {:?}",
        trace.fuel,
        trace.read_requests,
        trace.stage_requests,
        trace.traffic()
    );
}

fn check_lifetime(traces: &[Trace], n: usize, suspended: bool) {
    let mut writes = BTreeMap::new();
    let mut deleted = BTreeSet::new();
    for trace in traces {
        for (prefix, payload_len, limit) in
            [(SNAPSHOT, 9, 131_073), (SEEN, 4, 4), (VISIT, 9, 131_073)]
        {
            for point in trace.records(prefix) {
                match point.operation {
                    Operation::Read(Some(bound)) => assert!(bound <= limit),
                    Operation::Read(None) => panic!("unbounded name record read: {point:?}"),
                    Operation::Put => {
                        assert_eq!(point.bytes, payload_len);
                        assert!(writes.insert(&point.key, prefix).is_none(), "{point:?}");
                    }
                    Operation::Delete => {
                        assert!(writes.contains_key(&point.key), "{point:?}");
                        assert!(deleted.insert(&point.key), "{point:?}");
                    }
                }
            }
        }
    }
    assert_eq!(writes.len(), 3 * n);
    assert_eq!(deleted.len(), writes.len());

    // Heap layout tags come from the heap point record contract.
    let first = &traces[0];
    let source_id = &first
        .points
        .iter()
        .find(|point| {
            point.key.space == Space::Heap
                && matches!(
                    point.key.key.first(),
                    Some(&STRING_DESCRIPTOR | &ENUMERABLE_FLAG)
                )
                && point.key.key.get(9..) == Some(&[0, b'k', 0, b'0', 0, b'0', 0, b'0'])
        })
        .expect("a k000 property record")
        .key
        .key[1..9];
    for (index, trace) in traces.iter().enumerate() {
        let reads_for = |tag| {
            trace.points.iter().filter(move |point| {
                matches!(point.operation, Operation::Read(_))
                    && point.key.space == Space::Heap
                    && point.key.key.first() == Some(&tag)
                    && point.key.key.get(1..9) == Some(source_id)
            })
        };
        assert_eq!(reads_for(0x0b).count(), if index == 0 { n } else { 0 });
        assert_eq!(reads_for(STRING_DESCRIPTOR).count(), 0);
        let mut projected_names = Vec::new();
        for flag in reads_for(ENUMERABLE_FLAG) {
            assert_eq!(flag.operation, Operation::Read(Some(1)));
            assert_eq!(flag.bytes, 1);
            projected_names.push(&flag.key.key[9..]);
        }
        let expected_indices = if !suspended {
            0..n
        } else if index < n {
            index..index + 1
        } else {
            n..n
        };
        let expected_names: Vec<Vec<u8>> = expected_indices
            .map(|index| {
                format!("k{index:03}")
                    .encode_utf16()
                    .flat_map(u16::to_be_bytes)
                    .collect()
            })
            .collect();
        assert_eq!(projected_names, expected_names);
        assert_eq!(
            reads_for(0x07).count(),
            usize::from(index == traces.len() - 1)
        );
    }
    if suspended {
        assert_eq!(first.counts(SNAPSHOT), [1, n, 0]);
        assert_eq!(first.counts(SEEN), [1, 1, 0]);
        assert_eq!(first.counts(VISIT), [0, 1, 0]);
        assert_eq!(first.counts(SLOT), [0, 1, 0]);
        let terminal = &traces[n];
        assert_eq!(terminal.counts(SNAPSHOT), [0, 0, n]);
        assert_eq!(terminal.counts(SEEN), [n, 0, n]);
        assert_eq!(terminal.counts(VISIT), [n, 0, n]);
        assert_eq!(terminal.counts(SLOT), [1, 0, 1]);
        for trace in &traces[1..n] {
            assert_eq!(trace.counts(SNAPSHOT), [1, 0, 0]);
            assert_eq!(trace.counts(SEEN), [1, 1, 0]);
            assert_eq!(trace.counts(VISIT), [0, 1, 0]);
            assert_eq!(trace.counts(SLOT), [1, 1, 1]);
            assert_eq!(trace.counts(CURSOR)[0], 1);
        }
    } else {
        assert_eq!(first.counts(SNAPSHOT), [n, n, n]);
        assert_eq!(first.counts(SEEN), [2 * n, n, n]);
        assert_eq!(first.counts(VISIT), [n, n, n]);
        assert_eq!(first.counts(SLOT), [0, 0, 0]);
    }
}

fn suspended_run<S: Store>(
    open: impl Fn() -> S,
    n: usize,
    retry_fuel: Option<(u64, u64)>,
) -> Vec<Trace> {
    let traces = suspended_run_with_inline_value(open, n, retry_fuel, None);
    check_lifetime(&traces, n, true);
    traces
}

fn suspended_run_with_inline_value<S: Store>(
    open: impl Fn() -> S,
    n: usize,
    retry_fuel: Option<(u64, u64)>,
    inline_value: Option<&str>,
) -> Vec<Trace> {
    let store = open();
    let mut expected = seed_with_inline_value(&store, n, inline_value);
    drop(store);
    expected.push(vec![255]);
    let mut previous = "seed".to_owned();
    let mut traces = Vec::new();
    for (index, expected) in expected.into_iter().enumerate() {
        let store = open();
        let mut group = store.begin(Some(&previous)).unwrap();
        if let Some((middle, terminal)) = retry_fuel {
            if index == n / 2 || index == n {
                let exact = if index == n { terminal } else { middle };
                if index == n {
                    let cleanup = deliver(&mut group, WAKE, exact - n as u64 - 24, true);
                    let [reads, puts, deletes] = cleanup.counts(VISIT);
                    assert!(deletes > 0 && deletes < n, "{reads}/{puts}/{deletes}");
                    report("rollback during retirement", n, &cleanup);
                }
                let failure = deliver(&mut group, WAKE, exact - 1, true);
                report(
                    if index == n {
                        "rollback retirement"
                    } else {
                        "rollback interior"
                    },
                    n,
                    &failure,
                );
                assert_eq!(store.snapshot().unwrap().unwrap().revision, previous);
            }
        }
        let source = if index == 0 { START } else { WAKE };
        let trace = deliver(&mut group, source, BUDGET, false);
        let revision = format!("yield-{index}");
        publish(group, &revision);
        assert_eq!(output(&store, &revision), [expected]);
        traces.push(trace);
        previous = revision;
    }
    traces
}

fn assert_fixed_wake_traffic(actual: &Trace, reference: &Trace) {
    let actual = actual.traffic();
    let reference = reference.traffic();
    assert_eq!(actual[..3], reference[..3], "point counts");
    for (actual, reference) in actual[3..].iter().zip(&reference[3..]) {
        // Scalar encodings can differ between iterations (e.g. zero vs a digit).
        assert!(actual.abs_diff(*reference) <= 32, "{actual} vs {reference}");
    }
}

#[test]
fn repeated_wakes_touch_one_candidate_and_retire_once() {
    let n = 16;
    let mut all = Vec::new();
    for size in [n, 2 * n] {
        let store = MemoryStore::new();
        let traces = suspended_run(|| store.clone(), size, None);
        let middle = &traces[size / 2];
        report("initial capture", size, &traces[0]);
        report("interior wake", size, middle);
        report("terminal wake", size, &traces[size]);
        for trace in &traces[1..size] {
            assert_eq!(trace.fuel, middle.fuel);
            assert_fixed_wake_traffic(trace, middle);
            assert_eq!(trace.read_requests, middle.read_requests);
            assert_eq!(trace.stage_requests, middle.stage_requests);
        }
        assert_eq!(
            traces,
            {
                let retry = MemoryStore::new();
                suspended_run(
                    || retry.clone(),
                    size,
                    Some((middle.fuel, traces[size].fuel)),
                )
            },
            "successful retries must reproduce the same reads, changes and outputs",
        );

        let store = MemoryStore::new();
        let mut expected = seed(&store, size);
        expected.push(vec![255]);
        let mut group = store.begin(Some("seed")).unwrap();
        let control = deliver(&mut group, CONTROL, BUDGET, false);
        publish(group, "control");
        assert_eq!(output(&store, "control"), expected);
        report("uninterrupted control", size, &control);
        check_lifetime(std::slice::from_ref(&control), size, false);
        all.push((traces, control));
    }
    let (small, small_control) = &all[0];
    let (large, large_control) = &all[1];
    assert_fixed_wake_traffic(&small[1], &large[1]);
    assert_eq!(small[1].fuel, large[1].fuel);
    assert_eq!(small[1].read_requests, large[1].read_requests);
    assert_eq!(small[1].stage_requests, large[1].stage_requests);

    let totals = |traces: &[Trace]| {
        let mut total = [0; 9];
        for trace in traces {
            for (sum, value) in total.iter_mut().zip(trace.traffic().into_iter().chain([
                trace.read_requests,
                trace.stage_requests,
                usize::try_from(trace.fuel).unwrap(),
            ])) {
                *sum += value;
            }
        }
        total
    };
    println!(
        "total suspended points/bytes/requests/fuel: {:?} -> {:?}",
        totals(small),
        totals(large)
    );
    for (small, large) in [
        (totals(small), totals(large)),
        (
            totals(std::slice::from_ref(small_control)),
            totals(std::slice::from_ref(large_control)),
        ),
    ] {
        for (small, large) in small.into_iter().zip(large) {
            assert!(small < large && large <= 2 * small, "{small} -> {large}");
        }
    }
}

#[test]
fn resumed_projection_does_not_transfer_inline_property_values() {
    let run = |value| {
        let store = MemoryStore::new();
        let traces = suspended_run_with_inline_value(|| store.clone(), 3, None, Some(value));
        report("inline property wake", value.len(), &traces[1]);
        traces
    };
    let small = run("x");
    let large = run(&"x".repeat(32_768));
    for traces in [&small, &large] {
        check_lifetime(traces, 3, true);
    }
    assert_eq!(small, large);
}

#[test]
fn early_break_ignores_a_million_accessible_indexed_values() {
    const PROBE: &str = r#"
        for (const key in source) {
            emit(new Uint8Array([key === 'first' ? 1 : 0]));
            break;
        }
    "#;
    let mut traces = Vec::new();
    for width in [1, 1000] {
        let store = MemoryStore::new();
        // Keep the same number of objects but vary their widths, since a
        // single view cannot hold one million elements under the profile.
        let last = width - 1;
        let setup = format!(
            "let source = Object.create(null);
             source.first = [];
             for (let i = 0; i < 1000; i++) {{
                 source.first[i] = new Uint8Array({width});
                 source.first[i][{last}] = 91;
             }}
             source.second = 0;"
        );
        let access = format!(
            "emit(new Uint8Array([source.first.length === 1000 &&
             source.first[999].length === {width} ? source.first[999][{last}] : 0]));"
        );
        let mut group = store.begin(None).unwrap();
        install(&mut group, &[&setup, &access, PROBE]);
        deliver(&mut group, &setup, BUDGET, false);
        deliver(&mut group, &access, BUDGET, false);
        publish(group, "seed");
        assert_eq!(output(&store, "seed"), [vec![91]]);

        let mut group = store.begin(Some("seed")).unwrap();
        let trace = deliver(&mut group, PROBE, BUDGET, false);
        publish(group, "done");
        assert_eq!(output(&store, "done"), [vec![1]]);
        assert_eq!(trace.counts(SNAPSHOT), [1, 2, 2]);
        assert_eq!(trace.counts(SEEN), [2, 1, 1]);
        assert_eq!(trace.counts(VISIT), [1, 1, 1]);
        report("early break", 1000 * width, &trace);
        traces.push(trace);
    }
    assert_eq!(
        traces[0], traces[1],
        "unrelated values changed delivery work"
    );
}

#[cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]
#[test]
fn repeated_wakes_reopen_sqlite_at_each_fulfillment() {
    use pigiron::sqlite::SqliteStore;
    use std::{fs, path::PathBuf};

    struct Directory(PathBuf);
    impl Drop for Directory {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    let path = std::env::temp_dir().join(format!("pigiron-for-in-cost-{}", std::process::id()));
    fs::create_dir(&path).unwrap();
    let directory = Directory(path);

    for n in [16, 32] {
        let store = MemoryStore::new();
        let memory = suspended_run(|| store.clone(), n, None);
        let path = directory.0.join(format!("{n}.sqlite"));
        let sqlite = suspended_run(
            || SqliteStore::open(&path).unwrap(),
            n,
            Some((memory[n / 2].fuel, memory[n].fuel)),
        );
        assert_eq!(memory, sqlite);
    }
}
