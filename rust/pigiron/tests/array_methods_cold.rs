//! Cold checkpoint work and recovery for profile 18 Array operations.
#![forbid(unsafe_code)]
#![cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]

use std::{
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicUsize, Ordering},
};

use pigiron::{
    heap::{encode_value, Heap, ObjectId, ObjectKind, Value},
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    sqlite::SqliteStore,
    store::{
        Change, MemoryStore, NextHead, Output, PointKey, Publication, Space, Store, StoreError,
        StoreErrorKind, StoreGroup, ARRAY_METHODS_FORMAT,
    },
    vm::{
        compartment_global, create_array_methods_compartment, run_delivery, DeliveryProgress,
        Endowment, FuelAccounting,
    },
};
use rusqlite::{params, Connection};

const BUDGET: u64 = 100_000;
const TAG: u32 = 18;
const INDEX: u64 = 64;
const GRAPH_START: u64 = 10_000;
const GRAPH_MAX: u32 = 1_000_000;
const ALIASES: &str = "
    const isArray = Array.isArray;
    const push = Array.prototype.push;
    const pop = Array.prototype.pop;
";
const BRAND: &str = "emit(new Uint8Array([isArray(selected)]));";
const PUSH: &str = "emit(new Uint8Array([push.call(selected, 77) === 65]));";
const POP: &str = "emit(new Uint8Array([pop.call(selected) === 77]));";
const GRAPH_ENDPOINTS: &str = "
    const first = unrelated[0];
    const last = unrelated[unrelated.length - 1];
    emit(new Uint8Array([typeof first === 'object' && typeof last === 'object' && first !== null && last !== null]));
";

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        static SERIAL: AtomicUsize = AtomicUsize::new(0);
        loop {
            let path = std::env::temp_dir().join(format!(
                "pigiron-array-cold-{}-{}",
                std::process::id(),
                SERIAL.fetch_add(1, Ordering::Relaxed)
            ));
            match fs::create_dir(&path) {
                Ok(()) => return Self(path),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(error) => panic!("create fixture: {error}"),
            }
        }
    }

    fn path(&self) -> PathBuf {
        self.0.join("array.sqlite")
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

fn next(revision: &str) -> NextHead {
    NextHead {
        revision: revision.into(),
        format_version: ARRAY_METHODS_FORMAT.into(),
        consumer: vec![],
    }
}

fn publish(group: impl StoreGroup, revision: &str) {
    assert!(matches!(
        group.commit(next(revision), &[]),
        Publication::Committed(_)
    ));
}

fn init(group: &mut impl StoreGroup, sources: &[&str]) {
    create_array_methods_compartment(
        group,
        1,
        &[Endowment {
            name: "emit".into(),
            tag: TAG,
        }],
    )
    .unwrap();
    for source in sources {
        let artifact = compile_artifact_for_profile(source, ScriptProfile::ArrayMethods)
            .unwrap_or_else(|error| panic!("{source}: {error:?}"));
        install_for_profile(group, 1, &artifact, ScriptProfile::ArrayMethods).unwrap();
    }
}

fn deliver(group: &mut impl StoreGroup, source: &str, budget: u64) -> FuelAccounting {
    let result = run_delivery(group, 1, source, budget).unwrap();
    let DeliveryProgress::Quiescent { fuel } = result else {
        panic!("{result:?}: {source}")
    };
    assert_eq!(fuel.schedule, "pigiron-script-work-18");
    fuel
}

fn output_bytes(store: &impl Store, revision: &str) -> Vec<u8> {
    let head = store.snapshot().unwrap().unwrap();
    store
        .batch(&head, revision)
        .unwrap()
        .unwrap_or_default()
        .iter()
        .map(|output| {
            assert_eq!(output.tag, TAG);
            let [byte] = output.payload.as_slice() else {
                panic!("unexpected payload")
            };
            *byte
        })
        .collect()
}

fn units(name: &str) -> Vec<u16> {
    name.encode_utf16().collect()
}

fn heap_key(tag: u8, id: ObjectId, suffix: &[u8]) -> Vec<u8> {
    [&[tag][..], &id.to_bytes(), suffix].concat()
}

fn index_name(index: u64) -> Vec<u8> {
    index
        .to_string()
        .encode_utf16()
        .flat_map(u16::to_be_bytes)
        .collect()
}

/// Create valid ordinary empty objects and a dense references array. The outer
/// transaction owns only prepared statements and one record's temporary buffers.
fn populate_graph(path: &Path, graph: ObjectId, count: u32) {
    let mut connection = Connection::open(path).unwrap();
    let tx = connection.transaction().unwrap();
    {
        let mut insert = tx
            .prepare("INSERT INTO pigiron_record VALUES (1,?1,?2)")
            .unwrap();
        if count != 0 {
            let count_bytes = u64::from(count).to_be_bytes();
            insert
                .execute(params![
                    heap_key(10, graph, &[]),
                    [count_bytes, count_bytes].concat()
                ])
                .unwrap();
        }
        for position in 0..u64::from(count) {
            let identity = ObjectId::from_bytes((GRAPH_START + position).to_be_bytes());
            insert
                .execute(params![heap_key(1, identity, &[]), [1u8]])
                .unwrap();
            let name = index_name(position);
            let suffix = [&[2u8][..], &name].concat();
            let ordinal = position.to_be_bytes();
            insert
                .execute(params![
                    heap_key(2, graph, &name),
                    encode_value(&Value::Object(identity))
                ])
                .unwrap();
            insert
                .execute(params![heap_key(22, graph, &name), [1u8]])
                .unwrap();
            insert
                .execute(params![
                    heap_key(11, graph, &ordinal),
                    [&ordinal[..], &suffix].concat()
                ])
                .unwrap();
            insert
                .execute(params![heap_key(12, graph, &suffix), ordinal])
                .unwrap();
        }
    }
    tx.commit().unwrap();
}

fn seed_graph(path: &Path, count: u32) -> (ObjectId, ObjectId) {
    let (selected, graph) = {
        let store = SqliteStore::open(path).unwrap();
        let mut group = store.begin(None).unwrap();
        init(&mut group, &[ALIASES, BRAND, PUSH, POP, GRAPH_ENDPOINTS]);
        deliver(&mut group, ALIASES, BUDGET);
        let global = compartment_global(&mut group, 1).unwrap().unwrap();
        let mut heap = Heap::for_initialization(&mut group);
        let selected = heap.allocate_array(INDEX as u32).unwrap();
        for position in 0..INDEX {
            heap.set_property(
                selected,
                &units(&position.to_string()),
                &Value::Number(position as f64),
            )
            .unwrap();
        }
        let graph = heap.allocate_array(count).unwrap();
        heap.set_property(global, &units("selected"), &Value::Object(selected))
            .unwrap();
        heap.set_property(global, &units("unrelated"), &Value::Object(graph))
            .unwrap();
        let reserved = (GRAPH_START + u64::from(GRAPH_MAX) - 1).to_be_bytes();
        group
            .stage_group(&[Change::Put(
                PointKey {
                    space: Space::Allocation,
                    key: b"object".to_vec(),
                },
                reserved.to_vec(),
            )])
            .unwrap();
        publish(group, "prepared");
        (selected, graph)
    };
    populate_graph(path, graph, count);
    (selected, graph)
}

#[derive(Debug, Default, PartialEq, Eq)]
struct Trace {
    reads: Vec<(PointKey, Option<usize>)>,
    writes: Vec<(PointKey, Option<usize>)>,
    outputs: Vec<u8>,
}
struct Observed<G> {
    inner: G,
    trace: Trace,
}
impl<G> Observed<G> {
    fn new(inner: G) -> Self {
        Self {
            inner,
            trace: Trace::default(),
        }
    }
}
impl<G: StoreGroup> StoreGroup for Observed<G> {
    fn checkpoint_format(&self) -> &str {
        self.inner.checkpoint_format()
    }
    fn stage_group(&mut self, changes: &[Change]) -> Result<(), StoreError> {
        self.inner.stage_group(changes)
    }
    fn begin_delivery(&mut self) -> Result<(), StoreError> {
        self.inner.begin_delivery()
    }
    fn stage(&mut self, changes: &[Change], outputs: &[Output]) -> Result<(), StoreError> {
        self.inner.stage(changes, outputs)?;
        self.trace
            .writes
            .extend(changes.iter().map(|change| match change {
                Change::Put(key, bytes) => (key.clone(), Some(bytes.len())),
                Change::Delete(key) => (key.clone(), None),
            }));
        self.trace.outputs.extend(
            outputs
                .iter()
                .flat_map(|output| output.payload.iter().copied()),
        );
        Ok(())
    }
    fn read(&mut self, keys: &[PointKey]) -> Result<Vec<Option<Vec<u8>>>, StoreError> {
        let values = self.inner.read(keys)?;
        self.trace.reads.extend(
            keys.iter()
                .cloned()
                .zip(values.iter().map(|value| value.as_ref().map(Vec::len))),
        );
        Ok(values)
    }
    fn read_bounded(
        &mut self,
        key: &PointKey,
        width: usize,
    ) -> Result<Option<Vec<u8>>, StoreError> {
        let value = self.inner.read_bounded(key, width)?;
        self.trace
            .reads
            .push((key.clone(), value.as_ref().map(Vec::len)));
        Ok(value)
    }
    fn finish_delivery(&mut self) -> Result<(), StoreError> {
        self.inner.finish_delivery()
    }
    fn discard_delivery(&mut self) -> Result<(), StoreError> {
        self.inner.discard_delivery()
    }
    fn discard(self) -> Result<(), StoreError> {
        self.inner.discard()
    }
    fn commit(self, revision: NextHead, retire: &[String]) -> Publication {
        self.inner.commit(revision, retire)
    }
}

fn selected_point(key: &PointKey, selected: ObjectId) -> bool {
    key.space == Space::Heap && key.key.get(1..9) == Some(&selected.to_bytes())
}

#[test]
#[ignore = "streams a million-object native SQLite checkpoint"]
fn cold_array_points_and_credits_are_constant_with_a_million_reachable_objects() {
    let mut controls = Vec::new();
    for count in [1, GRAPH_MAX] {
        let fixture = Fixture::new();
        let path = fixture.path();
        let (selected, graph) = seed_graph(&path, count);
        for (position, (source, before, after)) in [
            (BRAND, "prepared", "brand"),
            (PUSH, "brand", "pushed"),
            (POP, "pushed", "popped"),
        ]
        .into_iter()
        .enumerate()
        {
            let cold = SqliteStore::open(&path).unwrap();
            let mut group = Observed::new(cold.begin(Some(before)).unwrap());
            let fuel = deliver(&mut group, source, BUDGET);
            assert_eq!(group.trace.outputs, [1]);
            let work = cold.work();
            assert_eq!(work.fullscan_steps, 0);
            for (key, _) in group.trace.reads.iter().chain(&group.trace.writes) {
                if key.space == Space::Heap {
                    assert!(!selected_point(key, graph));
                    let identity = u64::from_be_bytes(key.key[1..9].try_into().unwrap());
                    assert!(!(GRAPH_START..GRAPH_START + u64::from(GRAPH_MAX)).contains(&identity));
                }
                if selected_point(key, selected) {
                    if source == BRAND {
                        assert_eq!(key.key, heap_key(1, selected, &[]));
                    } else if key.key[0] == 11 {
                        assert_eq!(key.key, heap_key(11, selected, &INDEX.to_be_bytes()));
                    } else if matches!(key.key[0], 2 | 22) {
                        assert!(
                            key.key[9..] == index_name(INDEX)
                                || key.key[9..]
                                    == [0, b'l', 0, b'e', 0, b'n', 0, b'g', 0, b't', 0, b'h']
                        );
                    }
                }
            }
            let trace = std::mem::take(&mut group.trace);
            let totals = (
                work.read_records,
                work.read_bytes,
                work.written_records,
                work.written_bytes,
                fuel.consumed,
            );
            if count == 1 {
                controls.push((trace, totals));
            } else {
                assert_eq!((trace, totals), controls[position]);
            }
            publish(group, after);
            assert_eq!(output_bytes(&cold, after), [1]);
            println!("array wake {count} {after}: {totals:?}");
        }
        let cold = SqliteStore::open(&path).unwrap();
        let mut group = cold.begin(Some("popped")).unwrap();
        deliver(&mut group, GRAPH_ENDPOINTS, BUDGET);
        publish(group, "graph-endpoints");
        assert_eq!(output_bytes(&cold, "graph-endpoints"), [1]);
    }
}

const HOLES: &str = "
    Array.prototype.forEach.call(sparse, function () { emit(new Uint8Array([99])); });
    emit(new Uint8Array([1]));
";
const SPARSE_SETUP: &str = "Object.setPrototypeOf(sparse, null);";

fn seed_sparse(store: &impl Store, count: u32) -> ObjectId {
    let mut group = store.begin(None).unwrap();
    init(&mut group, &[SPARSE_SETUP, HOLES]);
    let global = compartment_global(&mut group, 1).unwrap().unwrap();
    let mut heap = Heap::for_initialization(&mut group);
    let sparse = heap.allocate(ObjectKind::Ordinary).unwrap();
    heap.set_property(global, &units("sparse"), &Value::Object(sparse))
        .unwrap();
    heap.set_property(sparse, &units("length"), &Value::Number(f64::from(count)))
        .unwrap();
    deliver(&mut group, SPARSE_SETUP, BUDGET);
    publish(group, "prepared");
    sparse
}

#[test]
fn sparse_for_each_charges_for_every_hole_and_reads_no_hole_value() {
    let mut credits = vec![];
    for count in [0, 1, 257] {
        let fixture = Fixture::new();
        let path = fixture.path();
        let warm = MemoryStore::new();
        seed_sparse(&warm, count);
        let mut warm_group = warm.begin(Some("prepared")).unwrap();
        let expected_fuel = deliver(&mut warm_group, HOLES, BUDGET);
        publish(warm_group, "checked");
        assert_eq!(output_bytes(&warm, "checked"), [1]);
        let sparse = seed_sparse(&SqliteStore::open(&path).unwrap(), count);
        let cold = SqliteStore::open(&path).unwrap();
        let mut group = Observed::new(cold.begin(Some("prepared")).unwrap());
        let actual_fuel = deliver(&mut group, HOLES, BUDGET);
        assert_eq!(actual_fuel, expected_fuel);
        credits.push(actual_fuel.consumed);
        assert_eq!(group.trace.outputs, [1]);
        let own_reads: Vec<_> = group
            .trace
            .reads
            .iter()
            .filter(|(key, _)| selected_point(key, sparse))
            .collect();
        let length: Vec<_> = "length".encode_utf16().flat_map(u16::to_be_bytes).collect();
        let descriptors: Vec<_> = own_reads
            .iter()
            .filter(|(key, _)| key.key[0] == 2)
            .collect();
        assert_eq!(descriptors.len(), 1);
        assert_eq!(descriptors[0].0.key, heap_key(2, sparse, &length));
        let probes: Vec<_> = own_reads
            .into_iter()
            .filter(|(key, _)| key.key[0] == 22)
            .collect();
        assert_eq!(probes.len(), count as usize);
        for (index, (key, bytes)) in (0..).zip(probes) {
            assert_eq!(key.key, heap_key(22, sparse, &index_name(index)));
            assert_eq!(*bytes, None);
        }
        assert_eq!(cold.work().fullscan_steps, 0);
        publish(group, "checked");
    }
    assert_eq!(credits[1] - credits[0], 2); // Candidate probe and its prototype lookup.
    assert_eq!(credits[2] - credits[0], 2 * 257);
}

const LIVE_SETUP: &str = "
    let lengthReads = 0;
    const proto = {};
    Object.defineProperty(proto, '1', {value: undefined});
    const live = {'0': 1, '2': 3};
    Object.setPrototypeOf(live, proto);
    Object.defineProperty(live, 'length', {configurable:true, get() {lengthReads++; return 5;}});
    const receiver = {};
";
const LIVE_EACH: &str = "
    const each = Array.prototype.forEach;
    each.call(live, function (value, index, object) {
        if (this !== receiver || object !== live) { emit(new Uint8Array([98])); }
        if (index === 0) {
            delete live[2];
            live[4] = 5;
            live[5] = 6;
            Object.defineProperty(live, 'length', {value: 0});
        }
        if (index === 1 && value !== undefined) emit(new Uint8Array([99]));
        emit(new Uint8Array([index]));
    }, receiver);
    emit(new Uint8Array([lengthReads]));
";

#[test]
fn cold_for_each_uses_live_properties_and_the_original_length() {
    let seed = |store: &SqliteStore| {
        let mut group = store.begin(None).unwrap();
        init(&mut group, &[LIVE_SETUP, LIVE_EACH]);
        deliver(&mut group, LIVE_SETUP, BUDGET);
        publish(group, "prepared");
    };
    let fixture = Fixture::new();
    let path = fixture.path();
    seed(&SqliteStore::open(&path).unwrap());
    let cold = SqliteStore::open(&path).unwrap();
    let mut group = cold.begin(Some("prepared")).unwrap();
    deliver(&mut group, LIVE_EACH, BUDGET);
    publish(group, "done");
    assert_eq!(output_bytes(&cold, "done"), [0, 1, 4, 1]);
}

const RECOVERY_SETUP: &str = "
    let journal = 0;
    const partial = {'0': 9};
    Object.defineProperty(partial, 'length', {value: 1});
    let caught = false;
    try { Array.prototype.pop.call(partial); } catch (e) { caught = e instanceof TypeError; }
    const setter = {set '0'(value) { journal++; emit(new Uint8Array([20])); }};
    const generic = {length: 0};
    Object.setPrototypeOf(generic, setter);
";
const EARLIER: &str = "
    if (caught && partial.length === 1 && !(0 in partial)) {
        journal = 1;
        emit(new Uint8Array([10]));
    }
";
const LATER: &str = "
    Array.prototype.push.call(generic, 7, 8);
    selected.push(77);
    if (journal === 2 && generic.length === 2 && selected.length === 2) {
        emit(new Uint8Array([selected[1]]));
    }
";

fn seed_recovery(store: &impl Store) -> ObjectId {
    let mut group = store.begin(None).unwrap();
    init(&mut group, &[RECOVERY_SETUP, EARLIER, LATER]);
    let global = compartment_global(&mut group, 1).unwrap().unwrap();
    let mut heap = Heap::for_initialization(&mut group);
    let selected = heap.allocate_array(1).unwrap();
    heap.set_property(selected, &units("0"), &Value::Number(33.0))
        .unwrap();
    heap.set_property(global, &units("selected"), &Value::Object(selected))
        .unwrap();
    deliver(&mut group, RECOVERY_SETUP, BUDGET);
    publish(group, "prepared");
    selected
}

#[test]
fn fuel_rolls_back_only_the_active_input_and_storage_failure_reopens_from_committed_head() {
    let warm = MemoryStore::new();
    seed_recovery(&warm);
    let mut group = warm.begin(Some("prepared")).unwrap();
    deliver(&mut group, EARLIER, BUDGET);
    let exact = deliver(&mut group, LATER, BUDGET).consumed;
    publish(group, "done");
    assert_eq!(output_bytes(&warm, "done"), [10, 20, 77]);

    let fixture = Fixture::new();
    let path = fixture.path();
    seed_recovery(&SqliteStore::open(&path).unwrap());
    let cold = SqliteStore::open(&path).unwrap();
    let prepared = cold.snapshot().unwrap().unwrap();
    let mut group = Observed::new(cold.begin(Some("prepared")).unwrap());
    deliver(&mut group, EARLIER, BUDGET);
    assert!(matches!(
        run_delivery(&mut group, 1, LATER, exact - 1).unwrap(),
        DeliveryProgress::FuelExhausted { fuel } if fuel.remaining == 0
    ));
    assert_eq!(group.trace.outputs, [10, 20, 77]);
    assert_eq!(cold.snapshot().unwrap().unwrap(), prepared);
    assert!(cold.batch(&prepared, "done").unwrap().is_none());
    assert_eq!(deliver(&mut group, LATER, exact).remaining, 0);
    publish(group, "done");
    assert_eq!(output_bytes(&cold, "done"), [10, 20, 77]);

    let fixture = Fixture::new();
    let path = fixture.path();
    let selected = seed_recovery(&SqliteStore::open(&path).unwrap());
    let key: String = heap_key(2, selected, &index_name(1))
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    {
        let sql = Connection::open(&path).unwrap();
        sql.execute_batch(&format!(
            "CREATE TRIGGER fail_selected_push BEFORE INSERT ON pigiron_record
             WHEN NEW.space=1 AND NEW.key=X'{key}'
             BEGIN SELECT RAISE(ABORT,'injected Array write failure'); END;"
        ))
        .unwrap();
    }
    {
        let cold = SqliteStore::open(&path).unwrap();
        let prepared = cold.snapshot().unwrap().unwrap();
        let mut group = Observed::new(cold.begin(Some("prepared")).unwrap());
        deliver(&mut group, EARLIER, BUDGET);
        let error = run_delivery(&mut group, 1, LATER, exact).unwrap_err();
        assert_eq!(error.kind, StoreErrorKind::Storage);
        assert!(error.diagnostic.contains("injected Array write failure"));
        assert_eq!(group.trace.outputs, [10, 20]);
        drop(group); // The failed store operation closed the whole private writer.
        assert_eq!(cold.snapshot().unwrap().unwrap(), prepared);
        assert!(cold.batch(&prepared, "done").unwrap().is_none());
    }
    Connection::open(&path)
        .unwrap()
        .execute_batch("DROP TRIGGER fail_selected_push;")
        .unwrap();
    let recovered = SqliteStore::open(&path).unwrap();
    let mut group = recovered.begin(Some("prepared")).unwrap();
    deliver(&mut group, EARLIER, BUDGET);
    assert_eq!(deliver(&mut group, LATER, exact).remaining, 0);
    publish(group, "done");
    assert_eq!(output_bytes(&recovered, "done"), [10, 20, 77]);
}
