//! Native SQLite Set locality vectors (SET-INDEX-1, SET-ITERATION-1).
//! The engine trace measures point work; support/sqlite-page-probe.py also
//! instruments the pinned SQLite pager, B-tree and VFS in the cold child.

#![forbid(unsafe_code)]
#![cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]

use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

use pigiron::heap::{encode_value, Heap, ObjectId, ObjectKind, Value};
use pigiron::program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile};
use pigiron::sqlite::{Change, NextHead, Output, PointKey, Publication, Space, SqliteStore};
use pigiron::store::{StoreError, StoreGroup, DURABLE_SET_FORMAT, SET_COMPOSITION_FORMAT};
use pigiron::vm::{
    compartment_global, create_durable_set_compartment, create_set_composition_compartment,
    run_delivery, DeliveryProgress, Endowment, FuelAccounting,
};

const COMPARTMENT: u64 = 1;
const TAG: u32 = 37;
const SMALL: u64 = 1_024;
const LARGE: u64 = 1_000_000;
const GAP: u64 = 1_000_000;
const PAGE_BYTES: u64 = 4096;
const PREPARE: &str = "globalThis.step = globalThis.items.values();";
const CLEAR: &str = "globalThis.items.clear();";
const HIT: &str = "emitMarker(new Uint8Array([globalThis.items.has(globalThis.hitArg) ? 1 : 0]));";
const MISS: &str = "emitMarker(new Uint8Array([globalThis.items.has(globalThis.badArg) ? 1 : 0]));";
const SIZE: &str = "{ const n = globalThis.items.size;
    emitMarker(new Uint8Array([n, n / 256, n / 65536, n / 16777216])); }";
const STEP: &str = "{ const r = globalThis.step.next();
    emitMarker(new Uint8Array([r.done ? 0 : r.value === globalThis.selected ? 1 : 2])); }";

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        static SERIAL: AtomicUsize = AtomicUsize::new(0);
        loop {
            let path = env::temp_dir().join(format!(
                "pigiron-set-wake-{}-{}",
                std::process::id(),
                SERIAL.fetch_add(1, Ordering::Relaxed)
            ));
            match fs::create_dir(&path) {
                Ok(()) => return Self(path),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => panic!("create fixture: {error}"),
            }
        }
    }

    fn collection_pages(db: &rusqlite::Connection) -> impl Iterator<Item = usize> + '_ {
        let mut statement = db
            .prepare(
                "SELECT pageno FROM dbstat WHERE schema='main'
                AND name IN ('pigiron_collection', 'pigiron_set_mask_pack')",
            )
            .unwrap();
        statement
            .query_map([], |row| row.get::<_, usize>(0))
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap()
            .into_iter()
    }

    fn preflight(&self) {
        if env::var_os("PIGIRON_SET_NATIVE_PAGE_PROBE").is_none() {
            return;
        }
        let db = rusqlite::Connection::open(self.0.join("vat.sqlite")).unwrap();
        let roots: String = db
            .query_row(
                "SELECT (SELECT rootpage FROM sqlite_schema WHERE name = 'pigiron_record')
                     || ':' || (SELECT rootpage FROM sqlite_schema WHERE name = 'pigiron_collection')
                     || ':' || COALESCE((SELECT rootpage FROM sqlite_schema
                        WHERE name = 'pigiron_set_mask_pack'), 0)",
                [],
                |row| row.get(0),
            )
            .unwrap();
        fs::write(self.0.join("roots"), roots).unwrap();
        let page_size: u64 = db
            .pragma_query_value(None, "page_size", |row| row.get(0))
            .unwrap();
        assert_eq!(page_size, PAGE_BYTES);
        // This diagnostic census occurs outside any measured process.
        let mut owners = Vec::new();
        for page in Self::collection_pages(&db) {
            if page >= owners.len() {
                owners.resize(page + 1, 0);
            }
            owners[page] = 1;
        }
        let mut statement = db
            .prepare(
                "SELECT pageno FROM dbstat WHERE schema='main' AND name='pigiron_set_mask_pack'",
            )
            .unwrap();
        for page in statement
            .query_map([], |row| row.get::<_, usize>(0))
            .unwrap()
        {
            owners[page.unwrap()] = 2;
        }
        fs::write(self.0.join("owners"), owners).unwrap();
    }

    fn fork(&self) -> Self {
        assert!(!self.0.join("vat.sqlite-wal").exists());
        assert!(!self.0.join("vat.sqlite-shm").exists());
        let copy = Self::new();
        for name in ["vat.sqlite", "fixture", "roots", "owners"] {
            let source = self.0.join(name);
            if source.exists() {
                fs::copy(source, copy.0.join(name)).unwrap();
            }
        }
        copy
    }

    fn child(&self, label: &str, operation: &str, warm: bool, expected: &[u8]) -> u64 {
        let fixture = FixtureState::read(&self.0);
        let mut command = Command::new(env::current_exe().unwrap());
        let probe = !warm && env::var_os("PIGIRON_SET_NATIVE_PAGE_PROBE").is_some();
        let composition = COMPOSITION_TRACES
            .iter()
            .find(|trace| trace.name == operation);
        if probe && composition.is_some_and(|trace| trace.result) {
            command.env("PIGIRON_SQLITE_PROBE_DYNAMIC_OWNER", "1");
        }
        if probe {
            command
                .env("PIGIRON_SQLITE_PAGE_PROBE", "1")
                .env("PIGIRON_SQLITE_PROBE_MAP", hex(&fixture.set.to_bytes()))
                .env(
                    "PIGIRON_SQLITE_PROBE_ROOTS",
                    fs::read_to_string(self.0.join("roots")).unwrap(),
                )
                .env("PIGIRON_SQLITE_PROBE_OWNER", self.0.join("owners"))
                .env(
                    "PIGIRON_SQLITE_PROBE_DB",
                    fs::canonicalize(self.0.join("vat.sqlite")).unwrap(),
                );
        } else {
            command.env_remove("PIGIRON_SQLITE_PAGE_PROBE");
        }
        let output = command
            .args(["--exact", "set_wake_child", "--ignored", "--nocapture"])
            .env("PIGIRON_SET_DIR", &self.0)
            .env("PIGIRON_SET_WARM", if warm { "1" } else { "0" })
            .env("PIGIRON_VAT_MODE", operation)
            .env("PIGIRON_VAT_COUNT", fixture.size.to_string())
            .env("PIGIRON_VAT_REVISION", operation)
            .output()
            .unwrap();
        let report = String::from_utf8(output.stdout).unwrap();
        assert!(
            output.status.success(),
            "{label} {operation} warm={warm}:\n{report}\n{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let measured = report
            .lines()
            .find_map(|line| line.strip_prefix("set-wake "))
            .unwrap();
        let (payload, fuel) = measured.split_once(' ').unwrap();
        assert_eq!(payload, hex(expected));
        println!("set-wake {label} {operation} warm={warm} {measured}");
        for line in report.lines().filter(|line| line.starts_with("set-work ")) {
            println!("{label} {operation} warm={warm} {line}");
        }
        if probe {
            if let Some(vector) = composition {
                let mut added = AddedCollectionWork::default();
                if vector.result {
                    let db = rusqlite::Connection::open(self.0.join("vat.sqlite")).unwrap();
                    let seed_owners = fs::read(self.0.join("owners")).unwrap();
                    added = AddedCollectionWork::from_report(
                        &report,
                        &seed_owners,
                        Self::collection_pages(&db),
                    );
                    println!("{label} {operation} added collection work {added:?}");
                }
                check_composition_pages(&report, label, vector, fixture.size, added);
            } else {
                check_pages(&report, label, operation, fixture.size);
            }
            if env::var_os("PIGIRON_SQLITE_PAGE_EVENTS").is_some() {
                for line in report.lines().filter(|line| line.starts_with("sqlite-")) {
                    println!("{label} {operation} {line}");
                }
            }
        }
        fuel.parse().unwrap()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[derive(Debug)]
struct FixtureState {
    set: ObjectId,
    iterator: ObjectId,
    first_object: u64,
    last_object: u64,
    first_ordinal: u64,
    size: u64,
}

impl FixtureState {
    fn save(&self, path: &Path) {
        let fields = [
            numeric_id(self.set),
            numeric_id(self.iterator),
            self.first_object,
            self.last_object,
            self.first_ordinal,
            self.size,
        ];
        fs::write(
            path.join("fixture"),
            fields
                .into_iter()
                .flat_map(u64::to_be_bytes)
                .collect::<Vec<_>>(),
        )
        .unwrap();
    }

    fn read(path: &Path) -> Self {
        let raw = fs::read(path.join("fixture")).unwrap();
        let fields = raw
            .chunks_exact(8)
            .map(|bytes| u64::from_be_bytes(bytes.try_into().unwrap()))
            .collect::<Vec<_>>();
        let [set, iterator, first_object, last_object, first_ordinal, size] = fields[..] else {
            panic!("invalid fixture: {fields:?}")
        };
        Self {
            set: ObjectId::from_bytes(set.to_be_bytes()),
            iterator: ObjectId::from_bytes(iterator.to_be_bytes()),
            first_object,
            last_object,
            first_ordinal,
            size,
        }
    }
}

fn numeric_id(id: ObjectId) -> u64 {
    u64::from_be_bytes(id.to_bytes())
}

fn object(value: Value) -> ObjectId {
    match value {
        Value::Object(id) => id,
        other => panic!("expected object: {other:?}"),
    }
}

fn units(name: &str) -> Vec<u16> {
    name.encode_utf16().collect()
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn commit(group: impl StoreGroup, revision: &str) {
    let format_version = group.checkpoint_format().into();
    assert!(matches!(
        group.commit(
            NextHead {
                revision: revision.into(),
                format_version,
                consumer: vec![],
            },
            &[],
        ),
        Publication::Committed(_)
    ));
}

fn run(group: &mut impl StoreGroup, source: &str) -> FuelAccounting {
    run_with_budget(group, source, 30_000)
}

fn run_with_budget(group: &mut impl StoreGroup, source: &str, budget: u64) -> FuelAccounting {
    match run_delivery(group, COMPARTMENT, source, budget).unwrap() {
        DeliveryProgress::Quiescent { fuel } => fuel,
        other => panic!("delivery did not quiesce: {other:?}"),
    }
}

fn initialize(path: &Path) {
    initialize_profile(path, ScriptProfile::DurableSet);
}

fn initialize_profile(path: &Path, profile: ScriptProfile) {
    let store = SqliteStore::open(path.join("vat.sqlite")).unwrap();
    let mut group = store.begin(None).unwrap();
    let create = if profile == ScriptProfile::SetComposition {
        create_set_composition_compartment
    } else {
        create_durable_set_compartment
    };
    create(
        &mut group,
        COMPARTMENT,
        &[Endowment {
            name: "emitMarker".into(),
            tag: TAG,
        }],
    )
    .unwrap();
    let scripts: Vec<&str> = if profile == ScriptProfile::SetComposition {
        [PREPARE, CLEAR]
            .into_iter()
            .chain(COMPOSITION_TRACES.iter().map(|trace| trace.script))
            .collect()
    } else {
        vec![PREPARE, CLEAR, HIT, MISS, SIZE, STEP]
    };
    for script in scripts {
        let artifact = compile_artifact_for_profile(script, profile).unwrap();
        install_for_profile(&mut group, COMPARTMENT, &artifact, profile).unwrap();
    }
    let global = compartment_global(&mut group, COMPARTMENT)
        .unwrap()
        .unwrap();
    let mut heap = Heap::for_initialization(&mut group);
    let set = heap.allocate(ObjectKind::Set).unwrap();
    heap.set_property(global, &units("items"), &Value::Object(set))
        .unwrap();
    run(&mut group, PREPARE);
    commit(group, "initialize");
}

fn record(prefix: u8, owner: ObjectId, suffix: impl IntoIterator<Item = u8>) -> PointKey {
    let mut key = vec![prefix];
    key.extend(owner.to_bytes());
    key.extend(suffix);
    PointKey {
        space: Space::Heap,
        key,
    }
}

fn generation(prefix: u8, set: ObjectId, first: u64, suffix: &[u8]) -> PointKey {
    record(
        prefix,
        set,
        first
            .to_be_bytes()
            .into_iter()
            .chain(suffix.iter().copied()),
    )
}

#[derive(Clone, Copy)]
struct View {
    size: u64,
    first: u64,
    selected: u64,
    frontier: u64,
    cursor: u64,
}

fn dense(size: u64) -> View {
    View {
        size,
        first: 0,
        selected: size - 1,
        frontier: size,
        cursor: size - 1,
    }
}

// Encode the dense/sparse radix masks independently of the production updater.
// Actual object bodies and the persisted iterator identity use normal Heap/VM
// allocation. Bulk encoding avoids millions of ancestor-mask rewrites during
// setup and lets the fixture represent deleted ordinals with no residue.
fn populate(path: &Path, view: View, revision: &str) {
    let store = SqliteStore::open(path.join("vat.sqlite")).unwrap();
    let head = store.snapshot().unwrap().unwrap();
    let mut group = store.begin(Some(&head.revision)).unwrap();
    let global = compartment_global(&mut group, COMPARTMENT)
        .unwrap()
        .unwrap();
    let mut heap = Heap::for_initialization(&mut group);
    let set = object(heap.get_property(global, &units("items")).unwrap());
    let iterator = object(heap.get_property(global, &units("step")).unwrap());
    let miss = heap.allocate(ObjectKind::Ordinary).unwrap();
    let previous = path
        .join("fixture")
        .exists()
        .then(|| FixtureState::read(path));
    let first_object = previous
        .as_ref()
        .map_or(numeric_id(miss), |state| state.first_object);
    let mut changes = Vec::with_capacity(8192);
    let mut last_object = numeric_id(miss);
    let expected_ordinal = if view.cursor < view.first {
        view.first
    } else {
        view.selected
    };
    let mut masks = BTreeMap::<(u8, u64), u16>::new();
    for index in 0..view.size {
        let id = heap.allocate(ObjectKind::Ordinary).unwrap();
        last_object = numeric_id(id);
        let value = Value::Object(id);
        let canonical = encode_value(&value);
        assert_eq!(canonical.len(), 9);
        let ordinal = if index + 1 == view.size {
            view.selected
        } else {
            view.first + index
        };
        changes.push(Change::Put(
            generation(0x18, set, view.first, &canonical),
            ordinal.to_be_bytes().to_vec(),
        ));
        changes.push(Change::Put(
            generation(0x19, set, view.first, &ordinal.to_be_bytes()),
            canonical,
        ));
        for depth in 0u8..16 {
            let shift = 4 * (15 - depth);
            let prefix = if depth == 0 {
                0
            } else {
                ordinal >> (shift + 4)
            };
            *masks.entry((depth, prefix)).or_default() |= 1 << ((ordinal >> shift) & 15);
        }
        if index == view.size / 2 {
            heap.set_property(global, &units("hitArg"), &value).unwrap();
        }
        if ordinal == expected_ordinal {
            heap.set_property(global, &units("selected"), &value)
                .unwrap();
        }
        if changes.len() == changes.capacity() {
            heap.group().stage_group(&changes).unwrap();
            changes.clear();
        }
    }
    heap.set_property(global, &units("badArg"), &Value::Object(miss))
        .unwrap();
    for ((depth, prefix), mask) in masks {
        let mut suffix = vec![depth];
        suffix.extend(prefix.to_be_bytes());
        changes.push(Change::Put(
            generation(0x1a, set, view.first, &suffix),
            mask.to_be_bytes().to_vec(),
        ));
    }
    let mut metadata = vec![0x14];
    for field in [view.size, view.frontier, view.first] {
        metadata.extend(field.to_be_bytes());
    }
    changes.push(Change::Put(record(1, set, []), metadata));
    let mut cursor = vec![1];
    cursor.extend(view.cursor.to_be_bytes());
    cursor.extend(set.to_bytes());
    let cursor_key = record(0x1b, iterator, []);
    if previous.is_some() {
        // The iterator survived the real guest clear without moving.
        assert_eq!(
            heap.group().read(&[cursor_key]).unwrap(),
            vec![Some(cursor)]
        );
    } else {
        changes.push(Change::Put(cursor_key, cursor));
    }
    heap.group().stage_group(&changes).unwrap();
    commit(group, revision);
    FixtureState {
        set,
        iterator,
        first_object,
        last_object,
        first_ordinal: view.first,
        size: view.size,
    }
    .save(path);
}

fn clear(path: &Path) {
    let store = SqliteStore::open(path.join("vat.sqlite")).unwrap();
    let head = store.snapshot().unwrap().unwrap();
    let mut group = store.begin(Some(&head.revision)).unwrap();
    let fuel = run_with_budget(&mut group, CLEAR, LARGE + 30_000);
    let fixture = FixtureState::read(path);
    assert!(fuel.consumed >= fixture.size);
    commit(group, &format!("cleared-{}", fixture.first_ordinal));
    let snapshot = store.snapshot().unwrap().unwrap();
    let mut empty = vec![0x14];
    let frontier = fixture.first_ordinal + fixture.size;
    for field in [0, frontier, frontier] {
        empty.extend(field.to_be_bytes());
    }
    assert_eq!(
        store
            .read(&snapshot, &[record(1, fixture.set, [])])
            .unwrap(),
        vec![Some(empty)]
    );
}

fn check_retained_generation(path: &Path) {
    let fixture = FixtureState::read(path);
    let first_key = generation(0x19, fixture.set, 0, &0u64.to_be_bytes());
    let limit = generation(0x19, fixture.set, 1, &[]);
    let db = rusqlite::Connection::open(path.join("vat.sqlite")).unwrap();
    let retired: u64 = db
        .query_row(
            "SELECT count(*) FROM pigiron_collection WHERE space = ?1 AND key >= ?2 AND key < ?3",
            rusqlite::params![Space::Heap as u8, first_key.key, limit.key],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(retired, LARGE);
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
struct Counts {
    attempts: u64,
    records: u64,
    bytes: u64,
    writes: u64,
    write_bytes: u64,
}

#[derive(Default)]
struct Trace(BTreeMap<&'static str, Counts>);

impl Trace {
    fn count(&self, name: &str) -> Counts {
        self.0.get(name).copied().unwrap_or_default()
    }
}

struct Observed<'a, G> {
    group: G,
    fixture: &'a FixtureState,
    trace: &'a mut Trace,
    rollback_finish: bool,
}

impl<G> Observed<'_, G> {
    fn class(&self, key: &PointKey, value: Option<&[u8]>) -> &'static str {
        if key.space != Space::Heap || key.key.len() < 9 {
            return "other";
        }
        let id = u64::from_be_bytes(key.key[1..9].try_into().unwrap());
        let (class, key_bytes, value_bytes) = match key.key[0] {
            0x18 => ("member", 26, 8),
            0x19 => ("order", 25, 9),
            0x1a => ("mask", 26, 2),
            0x1b => {
                assert_eq!(id, numeric_id(self.fixture.iterator));
                assert_eq!(key.key.len(), 9);
                assert!(value.is_none_or(|value| matches!(value.len(), 1 | 17)));
                return "cursor";
            }
            1 if id == numeric_id(self.fixture.set) => {
                assert!(value.is_none_or(|value| value.len() == 25));
                return "wrapper";
            }
            1 | 2 | 7..=13
                if (self.fixture.first_object..=self.fixture.last_object).contains(&id) =>
            {
                return "element-body";
            }
            _ => return "other",
        };
        if id != numeric_id(self.fixture.set) {
            assert!(id > self.fixture.last_object);
            assert_eq!(u64::from_be_bytes(key.key[9..17].try_into().unwrap()), 0);
            return "result-points";
        }
        assert_eq!(key.key.len(), key_bytes);
        assert!(value.is_none_or(|value| value.len() == value_bytes));
        assert_eq!(
            u64::from_be_bytes(key.key[9..17].try_into().unwrap()),
            self.fixture.first_ordinal,
            "touched a retired Set generation"
        );
        class
    }

    fn read_point(&mut self, key: &PointKey, value: Option<&[u8]>) {
        let class = self.class(key, value);
        let count = self.trace.0.entry(class).or_default();
        count.attempts += 1;
        count.records += u64::from(value.is_some());
        count.bytes += (key.key.len() + value.map_or(0, <[u8]>::len)) as u64;
    }

    fn write_points(&mut self, changes: &[Change]) {
        for change in changes {
            let (key, value) = match change {
                Change::Put(key, value) => (key, Some(value.as_slice())),
                Change::Delete(key) => (key, None),
            };
            let class = self.class(key, value);
            let count = self.trace.0.entry(class).or_default();
            count.writes += 1;
            count.write_bytes += (key.key.len() + value.map_or(0, <[u8]>::len)) as u64;
        }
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
        self.write_points(changes);
        self.group.stage_group(changes)
    }

    fn begin_delivery(&mut self) -> Result<(), StoreError> {
        self.group.begin_delivery()
    }

    fn stage(&mut self, changes: &[Change], outputs: &[Output]) -> Result<(), StoreError> {
        self.write_points(changes);
        self.group.stage(changes, outputs)
    }

    fn read(&mut self, keys: &[PointKey]) -> Result<Vec<Option<Vec<u8>>>, StoreError> {
        let results = self.group.read(keys)?;
        for (key, value) in keys.iter().zip(&results) {
            self.read_point(key, value.as_deref());
        }
        Ok(results)
    }

    fn read_bounded(
        &mut self,
        key: &PointKey,
        max_bytes: usize,
    ) -> Result<Option<Vec<u8>>, StoreError> {
        let result = self.group.read_bounded(key, max_bytes)?;
        self.read_point(key, result.as_deref());
        Ok(result)
    }

    fn read_artifact_len(
        &mut self,
        key: &PointKey,
        max_bytes: usize,
    ) -> Result<Option<usize>, StoreError> {
        let result = self.group.read_artifact_len(key, max_bytes)?;
        let count = self.trace.0.entry("code-length").or_default();
        count.attempts += 1;
        count.records += u64::from(result.is_some());
        count.bytes += key.key.len() as u64;
        Ok(result)
    }

    fn finish_delivery(&mut self) -> Result<(), StoreError> {
        if self.rollback_finish {
            self.group.discard_delivery()
        } else {
            self.group.finish_delivery()
        }
    }

    fn discard_delivery(&mut self) -> Result<(), StoreError> {
        self.group.discard_delivery()
    }

    fn discard(self) -> Result<(), StoreError> {
        self.group.discard()
    }

    fn commit(self, next: NextHead, retire: &[String]) -> Publication {
        self.group.commit(next, retire)
    }
}

#[test]
#[ignore = "subprocess entry; use cold_guest_set_at_two_scales or cold_guest_set_skips_deleted_ordinals"]
fn set_wake_child() {
    let path = PathBuf::from(env::var_os("PIGIRON_SET_DIR").unwrap());
    let fixture = FixtureState::read(&path);
    let operation = env::var("PIGIRON_VAT_MODE").unwrap();
    if let Some(vector) = COMPOSITION_TRACES
        .iter()
        .find(|trace| trace.name == operation)
    {
        run_composition_child(&path, &fixture, vector);
        return;
    }
    let script = match operation.as_str() {
        "hit" => HIT,
        "miss" => MISS,
        "size" => SIZE,
        "next" | "done" => STEP,
        _ => panic!("unknown wake {operation}"),
    };

    let store = SqliteStore::open(path.join("vat.sqlite")).unwrap();
    let before = store.snapshot().unwrap().unwrap();
    assert_eq!(before.format_version, DURABLE_SET_FORMAT);
    let warm = env::var("PIGIRON_SET_WARM").unwrap() == "1";
    let mut trace = Trace::default();
    let mut group = Observed {
        group: store.begin(Some(&before.revision)).unwrap(),
        fixture: &fixture,
        trace: &mut trace,
        rollback_finish: warm,
    };
    let mut baseline = Default::default();
    if warm {
        // Execute on the same writer connection and roll back only its
        // delivery savepoint. This warms the writer's actual pager and
        // prepared statements while restoring the original cursor and effects.
        run(&mut group, script);
        group.rollback_finish = false;
        group.trace.0.clear();
        baseline = store.work();
    }
    let fuel = run(&mut group, script);
    commit(group, &operation);
    let after = store.snapshot().unwrap().unwrap();
    let mut outputs = store.batch(&after, &operation).unwrap().unwrap();
    assert_eq!(outputs.len(), 1);
    let output = outputs.pop().unwrap();
    assert_eq!(output.tag, TAG);

    let search = matches!(operation.as_str(), "hit" | "miss");
    let iterate = matches!(operation.as_str(), "next" | "done");
    assert_eq!(trace.count("member").attempts, u64::from(search));
    assert_eq!(trace.count("member").records, u64::from(operation == "hit"));
    assert_eq!(
        trace.count("order").attempts,
        u64::from(operation == "next")
    );
    assert_eq!(trace.count("order").records, u64::from(operation == "next"));
    assert_eq!(trace.count("element-body"), Counts::default());
    let masks = trace.count("mask").attempts;
    assert!(if iterate {
        (1..=31).contains(&masks)
    } else {
        masks == 0
    });
    let wrapper = trace.count("wrapper");
    assert!((1..=8).contains(&wrapper.attempts));
    assert_eq!(wrapper.records, wrapper.attempts);
    let cursor = trace.count("cursor");
    assert_eq!(cursor.attempts, u64::from(iterate));
    assert_eq!(cursor.writes, u64::from(iterate));
    for class in ["member", "order", "mask", "wrapper"] {
        assert_eq!(trace.count(class).writes, 0, "{class}");
    }

    let work = store.work();
    assert_eq!(work.fullscan_steps - baseline.fullscan_steps, 0);
    assert!(work.read_records - baseline.read_records <= 512, "{work:?}");
    assert!(work.read_bytes - baseline.read_bytes <= 262_144, "{work:?}");
    assert!(work.vm_steps - baseline.vm_steps <= 16_384, "{work:?}");
    println!(
        "set-work adapter records={} bytes={} writes={} write_bytes={} vm_steps={} fullscan_steps=0",
        work.read_records - baseline.read_records,
        work.read_bytes - baseline.read_bytes,
        work.written_records - baseline.written_records,
        work.written_bytes - baseline.written_bytes,
        work.vm_steps - baseline.vm_steps,
    );
    println!("set-work engine {:?}", trace.0);
    println!("set-wake {} {}", hex(&output.payload), fuel.consumed);
    drop(store);
}

fn probe_fields(report: &str, prefix: &str) -> Vec<u64> {
    report
        .lines()
        .find_map(|line| line.strip_prefix(prefix))
        .map(|line| {
            line.split_whitespace()
                .map(|field| field.parse().unwrap())
                .collect()
        })
        .unwrap_or_default()
}

fn check_pages(report: &str, label: &str, operation: &str, size: u64) {
    let buckets = [
        "map-point",
        "map-metadata",
        "other",
        "range",
        "record-other",
    ];
    let work = |bucket: &str, op: &str| {
        let counts = probe_fields(report, &format!("sqlite-work {bucket} {op} "));
        counts.first().map_or((0, 0), |calls| (*calls, counts[1]))
    };
    let page = |bucket: &str| {
        let counts = probe_fields(report, &format!("sqlite-pages {bucket} "));
        let [get, lookup, direct, bytes] = counts[..] else {
            panic!("missing pager bucket {bucket}: {report}");
        };
        let visits = get + lookup + direct;
        assert_eq!(bytes, visits * PAGE_BYTES);
        visits
    };
    let points = page("map-point");
    let metadata = page("map-metadata");
    assert!(metadata > 0 && page("other") > 0);
    assert_eq!(page("range"), 0);
    assert_eq!(work("map-point", "collection-page").0, points);
    assert_eq!(points > 0, operation != "size");
    let census = probe_fields(report, "sqlite-ownership ");
    let [census_bytes, lookups, wal_lookups, census_reads] = census[..] else {
        panic!("missing ownership census: {report}");
    };
    assert!(census_bytes > 0 && census_reads <= lookups + wal_lookups);
    let total_visits = buckets.iter().map(|bucket| page(bucket)).sum::<u64>();
    assert!(lookups <= total_visits);

    let mixed = work("record-other", "mixed-acquisition").0;
    let owned_elsewhere = buckets[1..]
        .iter()
        .map(|bucket| work(bucket, "collection-page").0)
        .sum::<u64>();
    let visits = points + metadata + mixed + owned_elsewhere;
    let mut charged = visits * PAGE_BYTES + work("record-other", "map-candidate").1;
    for bucket in &buckets[..2] {
        for op in [
            "index-compare",
            "btree-payload",
            "vm-header",
            "vm-column",
            "wal-hash",
        ] {
            charged += work(bucket, op).1;
        }
    }

    // Lookups use the vat-wake index ceiling. Iteration can issue up to 31
    // additional mask reads, each with its own bounded B-tree search.
    let limit = if matches!(operation, "next" | "done") {
        384
    } else if size <= SMALL {
        48
    } else {
        84
    };
    assert!(visits <= limit && charged <= limit * PAGE_BYTES, "{report}");
    // The bounded SELECT can advance inside SQLite to verify the unique
    // result. Charge it and reject advances exceeding the point-search count.
    let max_advances = match operation {
        "hit" | "miss" => 1,
        "size" => 0,
        "next" => 32,
        "done" => 31,
        _ => unreachable!(),
    };
    assert!(
        work("map-point", "cursor-advance").0 <= max_advances,
        "{report}"
    );
    for bucket in buckets {
        assert_eq!(work(bucket, "wal-recover"), (0, 0), "{report}");
        assert_eq!(
            work(bucket, "wal-checkpoint-collection"),
            (0, 0),
            "{report}"
        );
    }
    let vfs_reads = buckets
        .iter()
        .map(|bucket| work(bucket, "vfs-read").1)
        .sum::<u64>();
    let vfs_writes = buckets
        .iter()
        .map(|bucket| work(bucket, "vfs-write").1)
        .sum::<u64>();
    println!("set-pager {label} {operation} visits={visits}/{limit} charged={charged} total_visits={total_visits} vfs_read_bytes={vfs_reads} vfs_write_bytes={vfs_writes}");
}

fn measure(fixture: &Fixture, view: View, label: &str, operations: &[(&str, &[u8])]) -> Vec<u64> {
    fixture.preflight();
    assert_eq!(FixtureState::read(&fixture.0).size, view.size);
    let warm_iterator = fixture.fork();
    operations
        .iter()
        .map(|(op, expected)| {
            let (cold_fuel, warm_fuel) = if matches!(*op, "next" | "done") {
                (
                    fixture.child(label, op, false, expected),
                    warm_iterator.child(label, op, true, expected),
                )
            } else {
                // Reopen from the same durable head. Prior wake publications
                // cannot change the B-tree pages seen by the next comparison.
                (
                    fixture.fork().child(label, op, false, expected),
                    fixture.fork().child(label, op, true, expected),
                )
            };
            assert_eq!(cold_fuel, warm_fuel, "warm fuel for {label} {op}");
            cold_fuel
        })
        .collect()
}

#[test]
fn cold_guest_set_at_two_scales() {
    assert_eq!(HIT.len(), MISS.len());
    let mut control = None;
    for size in [SMALL, LARGE] {
        let fixture = Fixture::new();
        let view = dense(size);
        initialize(&fixture.0);
        populate(&fixture.0, view, "seed");
        let retired = (size == LARGE).then(|| fixture.fork());
        let size_payload = (size as u32).to_le_bytes();
        let fuel = measure(
            &fixture,
            view,
            &size.to_string(),
            &[
                ("hit", &[1]),
                ("miss", &[0]),
                ("size", &size_payload),
                ("next", &[1]),
                ("done", &[0]),
            ],
        );
        if let Some(control) = &control {
            assert_eq!(control, &fuel);
        } else {
            control = Some(fuel);
        }

        if let Some(retired) = retired {
            drop(fixture);
            let view = View {
                size: SMALL,
                first: LARGE,
                selected: LARGE + SMALL - 1,
                frontier: LARGE + SMALL,
                cursor: LARGE - 1,
            };
            clear(&retired.0);
            populate(&retired.0, view, "seed-live");
            check_retained_generation(&retired.0);
            let matched = Fixture::new();
            initialize(&matched.0);
            populate(&matched.0, view, "seed-live");
            let size_payload = (SMALL as u32).to_le_bytes();
            let operations: &[(&str, &[u8])] = &[
                ("hit", &[1]),
                ("miss", &[0]),
                ("size", &size_payload),
                ("next", &[1]),
            ];
            assert_eq!(
                measure(&matched, view, "no-retired", operations),
                measure(&retired, view, "retired-million", operations)
            );
        }
    }
}

#[test]
fn cold_guest_set_skips_deleted_ordinals() {
    let mut control = None;
    for gap in [0, GAP] {
        let fixture = Fixture::new();
        let view = View {
            size: 2,
            first: 0,
            selected: 1 + gap,
            frontier: 2 + 2 * gap,
            cursor: 1,
        };
        initialize(&fixture.0);
        populate(&fixture.0, view, "seed-gaps");
        let fuel = measure(
            &fixture,
            view,
            &format!("gap-{gap}"),
            &[("next", &[1]), ("done", &[0])],
        );
        if let Some(control) = &control {
            assert_eq!(control, &fuel);
        } else {
            control = Some(fuel);
        }
    }
}

struct CompositionTrace {
    name: &'static str,
    script: &'static str,
    members: u64,
    found: u64,
    selected: bool,
    result: bool,
    full_copy: bool,
}

const COMPOSITION_TRACES: &[CompositionTrace] = &[
    CompositionTrace {
        name: "subset-shortcut",
        script: "{ const answer = items.isSubsetOf({size: 0, has() { throw 1; }, keys() { throw 2; }});
            emitMarker(new Uint8Array([answer ? 0 : 1])); }",
        members: 0, found: 0, selected: false, result: false, full_copy: false,
    },
    CompositionTrace {
        name: "superset-shortcut",
        script: "{ const answer = items.isSupersetOf({size: 1/0, has() { throw 1; }, keys() { throw 2; }});
            emitMarker(new Uint8Array([answer ? 0 : 1])); }",
        members: 0, found: 0, selected: false, result: false, full_copy: false,
    },
    CompositionTrace {
        name: "has-first-hit",
        script: "{ let tried = 0; const answer = items.isDisjointFrom({size: 1/0,
            has(v) { tried += 1; return true; }, keys() { throw 1; }});
            emitMarker(new Uint8Array([!answer && tried === 1 ? 1 : 0])); }",
        members: 0, found: 0, selected: true, result: false, full_copy: false,
    },
    CompositionTrace {
        name: "has-first-miss",
        script: "{ let tried = 0; const answer = items.isSubsetOf({size: 1/0,
            has(v) { tried += 1; return false; }, keys() { throw 1; }});
            emitMarker(new Uint8Array([!answer && tried === 1 ? 1 : 0])); }",
        members: 0, found: 0, selected: true, result: false, full_copy: false,
    },
    CompositionTrace {
        name: "keys-first-hit",
        script: "{ let steps = 0; let closed = 0; const answer = items.isDisjointFrom({
            size: 0, has() { throw 1; }, keys() {
            return { next() { steps += 1; return {done: false, value: hitArg}; },
            return() { closed += 1; return {}; } }; }});
            emitMarker(new Uint8Array([!answer && steps === 1 && closed === 1 ? 1 : 0])); }",
        members: 1, found: 1, selected: false, result: false, full_copy: false,
    },
    CompositionTrace {
        name: "keys-first-miss",
        script: "{ let steps = 0; let closed = 0; const answer = items.isSupersetOf({
            size: 0, has() { throw 1; }, keys() {
            return { next() { steps += 1; return {done: false, value: badArg}; },
            return() { closed += 1; return {}; } }; }});
            emitMarker(new Uint8Array([!answer && steps === 1 && closed === 1 ? 1 : 0])); }",
        members: 1, found: 0, selected: false, result: false, full_copy: false,
    },
    CompositionTrace {
        name: "snapshot-difference-throw",
        script: "{ let caught = 0; try { items.difference({size: 0, has() { throw 2; },
            keys() { return {next() { throw 7; }, return() { throw 3; }}; }}); }
            catch (e) { caught = e; } emitMarker(new Uint8Array([caught === 7 ? 1 : 0])); }",
        members: 0, found: 0, selected: false, result: false, full_copy: false,
    },
    CompositionTrace {
        name: "snapshot-union-throw",
        script: "{ let caught = 0; try { items.union({size: 0, has() { throw 2; },
            keys() { return {next() { throw 7; }, return() { throw 3; }}; }}); }
            catch (e) { caught = e; } emitMarker(new Uint8Array([caught === 7 ? 1 : 0])); }",
        members: 0, found: 0, selected: false, result: false, full_copy: false,
    },
    CompositionTrace {
        name: "intersection-one",
        script: "{ let first = true; const result = items.intersection({size: 0, has() { throw 1; },
            keys() {return {next() { if (!first) return {done: true}; first = false;
            return {done: false, value: hitArg}; }}; }});
            emitMarker(new Uint8Array([result.size === 1 && result.has(hitArg) ? 1 : 0])); }",
        members: 1, found: 1, selected: false, result: true, full_copy: false,
    },
    CompositionTrace {
        name: "union-copy-control",
        script: "{ const result = items.union({size: 0, has() { throw 1; },
            keys() { return {next() { return {done: true}; }}; }});
            emitMarker(new Uint8Array([result.size === 1024 && result.has(hitArg) ? 1 : 0])); }",
        members: 0, found: 0, selected: false, result: true, full_copy: true,
    },
];

fn run_composition_child(path: &Path, fixture: &FixtureState, vector: &CompositionTrace) {
    let store = SqliteStore::open(path.join("vat.sqlite")).unwrap();
    let before = store.snapshot().unwrap().unwrap();
    assert_eq!(before.format_version, SET_COMPOSITION_FORMAT);
    let mut trace = Trace::default();
    let mut group = Observed {
        group: store.begin(Some(&before.revision)).unwrap(),
        fixture,
        trace: &mut trace,
        rollback_finish: false,
    };
    let fuel = run_with_budget(&mut group, vector.script, 100_000);
    commit(group, vector.name);
    let after = store.snapshot().unwrap().unwrap();
    let batch = store.batch(&after, vector.name).unwrap().unwrap();
    assert_eq!(batch.len(), 1);
    assert_eq!(batch[0].tag, TAG);
    assert_eq!(batch[0].payload, [1]);
    let work = store.work();
    let orders = if vector.full_copy {
        fixture.size
    } else {
        u64::from(vector.selected)
    };
    assert_eq!(trace.count("member").attempts, vector.members);
    assert_eq!(trace.count("member").records, vector.found);
    assert_eq!(trace.count("order").attempts, orders);
    assert_eq!(trace.count("order").records, orders);
    assert_eq!(trace.count("element-body"), Counts::default());
    assert_eq!(trace.count("cursor"), Counts::default());
    let masks = trace.count("mask").attempts;
    assert!(if vector.full_copy {
        (orders..=(orders + 1) * 31).contains(&masks)
    } else if vector.selected {
        (1..=31).contains(&masks)
    } else {
        masks == 0
    });
    assert!((1..=8).contains(&trace.count("wrapper").attempts));
    for class in ["member", "order", "mask", "wrapper"] {
        assert_eq!(trace.count(class).writes, 0, "{class}");
    }
    let result = trace.count("result-points");
    assert_eq!(result.attempts, u64::from(vector.result));
    assert_eq!(result.records, result.attempts);
    if vector.full_copy {
        assert!((orders * 2..=orders * 3).contains(&result.writes));
    } else {
        assert_eq!(result.writes, if vector.result { 18 } else { 0 });
    }
    let bound = if vector.full_copy { orders + 1 } else { 1 };
    assert_eq!(work.fullscan_steps, 0);
    assert!(work.read_records <= 256 * bound, "{work:?}");
    assert!(work.read_bytes <= 16_384 * bound, "{work:?}");
    assert!(work.written_records <= 192 * bound, "{work:?}");
    assert!(work.written_bytes <= 12_288 * bound, "{work:?}");
    assert!(work.vm_steps <= 16_384 * bound, "{work:?}");
    println!("set-work adapter {work:?}");
    println!("set-work engine {:?}", trace.0);
    println!("set-wake {} {}", hex(&batch[0].payload), fuel.consumed);
    drop(store);
}

#[derive(Debug, Default)]
struct AddedCollectionWork {
    visits: u64,
    checkpoint_pages: u64,
    checkpoint_bytes: u64,
}

impl AddedCollectionWork {
    fn from_report(
        report: &str,
        seed_owners: &[u8],
        final_pages: impl Iterator<Item = usize>,
    ) -> Self {
        // Union the seed and final B-trees with pages allocated by collection
        // statements. The last set includes transient allocations and can
        // conservatively include unrelated use of a reused page number.
        let final_pages: BTreeSet<_> = final_pages.collect();
        let allocated: BTreeSet<usize> = report
            .lines()
            .filter_map(|line| line.strip_prefix("sqlite-owner-allocation "))
            .map(|page| page.parse().unwrap())
            .collect();
        let mut additional = Self::default();
        for event in report
            .lines()
            .filter_map(|line| line.strip_prefix("sqlite-owner-event "))
        {
            let fields: Vec<_> = event.split_whitespace().collect();
            let [operation, bucket, page, bytes] = fields[..] else {
                panic!("malformed ownership event: {event}");
            };
            let page: usize = page.parse().unwrap();
            let bytes: u64 = bytes.parse().unwrap();
            assert_eq!(seed_owners.get(page).copied().unwrap_or(0), 0, "{event}");
            if !final_pages.contains(&page) && !allocated.contains(&page) {
                continue;
            }
            match operation {
                "acquire" => {
                    assert_eq!(bytes, PAGE_BYTES);
                    if !matches!(bucket, "map-point" | "map-metadata") {
                        additional.visits += 1;
                    }
                }
                "checkpoint" => {
                    additional.checkpoint_pages += 1;
                    additional.checkpoint_bytes += bytes;
                }
                "recovery" => panic!("recovery must be absent: {event}"),
                _ => panic!("unknown ownership event: {event}"),
            }
        }
        additional
    }
}

fn check_composition_pages(
    report: &str,
    label: &str,
    vector: &CompositionTrace,
    size: u64,
    added: AddedCollectionWork,
) {
    let buckets = [
        "map-point",
        "map-metadata",
        "other",
        "range",
        "record-other",
    ];
    let work = |bucket: &str, op: &str| {
        let fields = probe_fields(report, &format!("sqlite-work {bucket} {op} "));
        (
            fields.first().copied().unwrap_or(0),
            fields.get(1).copied().unwrap_or(0),
        )
    };
    let page = |bucket: &str| {
        let counts = probe_fields(report, &format!("sqlite-pages {bucket} "));
        let [get, lookup, direct, bytes] = counts[..] else {
            panic!("missing pager bucket {bucket}: {report}");
        };
        let visits = get + lookup + direct;
        assert_eq!(bytes, visits * PAGE_BYTES);
        visits
    };
    assert_eq!(page("range"), 0, "{report}");
    assert_eq!(
        page("map-point") > 0,
        vector.members != 0 || vector.selected || vector.full_copy,
        "{report}"
    );
    let mixed = work("record-other", "mixed-acquisition").0;
    let collection_visits = page("map-point")
        + page("map-metadata")
        + mixed
        + added.visits
        + buckets[1..]
            .iter()
            .map(|bucket| work(bucket, "collection-page").0)
            .sum::<u64>();
    let mut charged = collection_visits * PAGE_BYTES + work("record-other", "map-candidate").1;
    for bucket in &buckets[..2] {
        for operation in [
            "index-compare",
            "btree-payload",
            "vm-header",
            "vm-column",
            "wal-hash",
        ] {
            charged += work(bucket, operation).1;
        }
    }
    let collection_limit = if vector.full_copy {
        96 * (size + 1)
    } else if size <= SMALL {
        48
    } else {
        84
    };
    let checkpoint_pages = buckets
        .iter()
        .map(|bucket| work(bucket, "wal-checkpoint-collection").0)
        .sum::<u64>()
        + added.checkpoint_pages;
    let checkpoint_bytes = buckets
        .iter()
        .map(|bucket| work(bucket, "wal-checkpoint-collection").1)
        .sum::<u64>()
        + added.checkpoint_bytes;
    let checkpoint_limit = if vector.full_copy {
        size
    } else if vector.result {
        32
    } else {
        0
    };
    assert!(checkpoint_pages <= checkpoint_limit, "{report}");
    assert!(
        checkpoint_bytes <= checkpoint_pages * 2 * PAGE_BYTES,
        "{report}"
    );
    charged += checkpoint_bytes;
    assert!(charged <= collection_limit * PAGE_BYTES, "{report}");
    for bucket in buckets {
        assert_eq!(work(bucket, "wal-recover"), (0, 0), "{report}");
    }
    let total_visits = buckets.iter().map(|bucket| page(bucket)).sum::<u64>();
    let vfs_read_bytes = buckets
        .iter()
        .map(|bucket| work(bucket, "vfs-read").1)
        .sum::<u64>();
    let vfs_write_bytes = buckets
        .iter()
        .map(|bucket| work(bucket, "vfs-write").1)
        .sum::<u64>();
    let end_to_end_limit = if vector.full_copy {
        128 * (size + 1)
    } else {
        2048
    };
    assert!(total_visits <= end_to_end_limit, "{report}");
    let vfs_limit = if vector.full_copy {
        end_to_end_limit * PAGE_BYTES
    } else {
        512 * 1024
    };
    assert!(vfs_read_bytes <= vfs_limit, "{report}");
    assert!(vfs_write_bytes <= vfs_limit, "{report}");
    println!(
        "set-pager {label} {} visits={collection_visits}/{collection_limit} charged={charged} total_visits={total_visits} checkpoint_pages={checkpoint_pages} vfs_read_bytes={vfs_read_bytes} vfs_write_bytes={vfs_write_bytes}",
        vector.name,
    );
}

fn move_first_radix_branch(fixture: &Fixture) {
    const REORDER: &str = "
        {
            const size = items.size;
            const cursor = items.values();
            const moved = [];
            for (let i = 0; i < 16; i += 1) {
                const key = cursor.next().value;
                moved.push(key);
                items.delete(key);
            }
            const firstRemaining = cursor.next().value;
            for (let i = 15; i >= 0; i -= 1) items.add(moved[i]);
            const previouslyPresent = hitArg;
            items.delete(previouslyPresent);
            items.add(badArg);
            globalThis.hitArg = moved[2];
            globalThis.badArg = previouslyPresent;
            const ok = items.size === size && items.values().next().value === firstRemaining
                && items.has(hitArg) && !items.has(badArg);
            emitMarker(new Uint8Array([ok ? 1 : 0]));
        }
    ";
    let store = SqliteStore::open(fixture.0.join("vat.sqlite")).unwrap();
    let head = store.snapshot().unwrap().unwrap();
    let mut group = store.begin(Some(&head.revision)).unwrap();
    let artifact = compile_artifact_for_profile(REORDER, ScriptProfile::SetComposition).unwrap();
    install_for_profile(
        &mut group,
        COMPARTMENT,
        &artifact,
        ScriptProfile::SetComposition,
    )
    .unwrap();
    run(&mut group, REORDER);
    commit(group, "moved-first-branch");
    let head = store.snapshot().unwrap().unwrap();
    let batch = store.batch(&head, "moved-first-branch").unwrap().unwrap();
    assert_eq!(batch.len(), 1);
    assert_eq!(batch[0].payload, [1]);
}

#[test]
fn cold_guest_set_composition_at_two_scales() {
    let mut control = Vec::new();
    for size in [SMALL, LARGE] {
        let fixture = Fixture::new();
        initialize_profile(&fixture.0, ScriptProfile::SetComposition);
        // Both fixtures retain four on-disk generations across actual guest
        // clear calls and begin their live generation at the same ordinal.
        const RETIRED_GENERATIONS: u64 = 4;
        for generation in 0..=RETIRED_GENERATIONS {
            let first = generation * SMALL;
            let live = generation == RETIRED_GENERATIONS;
            let count = if live { size } else { SMALL };
            populate(
                &fixture.0,
                View {
                    size: count,
                    first,
                    selected: first + count - 1,
                    frontier: first + count,
                    cursor: SMALL - 1,
                },
                &format!("seed-composition-{generation}"),
            );
            if !live {
                clear(&fixture.0);
            }
        }
        fixture.preflight();
        let mut fuel = Vec::new();
        for vector in COMPOSITION_TRACES {
            if vector.full_copy && size != SMALL {
                continue;
            }
            let measured = fixture
                .fork()
                .child(&size.to_string(), vector.name, false, &[1]);
            if !vector.full_copy {
                fuel.push(measured);
            }
        }
        // Keep the same cardinality and object bodies, remove a whole radix
        // branch and reverse its insertion order. Hit and miss now use
        // independently selected identities with different storage histories.
        move_first_radix_branch(&fixture);
        fixture.preflight();
        for (vector, expected_fuel) in COMPOSITION_TRACES
            .iter()
            .filter(|v| !v.full_copy)
            .zip(&fuel)
        {
            let measured =
                fixture
                    .fork()
                    .child(&format!("{size}-reordered"), vector.name, false, &[1]);
            assert_eq!(measured, *expected_fuel);
        }
        if size == SMALL {
            control = fuel;
        } else {
            assert_eq!(control, fuel);
        }
    }
}
