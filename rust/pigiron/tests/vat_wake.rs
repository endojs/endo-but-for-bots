//! Cold Map wake integration vectors (WAKE-FIXTURE-1, WAKE-HIT-1, WAKE-MISS-1).
//! WAKE-ACCOUNTING-1 defines the complete wake budget.
//!
//! The StoreGroup wrapper observes engine-to-store point keys, transferred payloads,
//! fixed record classes and staged outputs. SqliteWork independently counts returned
//! records, payload bytes, and the SQLite VM/full-scan steps exposed by the adapter.
//! These counters do not expose cache-served page visits, intra-page key comparisons,
//! internal SQLite payload inspection or all open-time work. They cannot certify the
//! SQLite page-visit ceilings. The negative controls show why even zero SQLite
//! full-scan steps alone cannot certify a bounded wake. The optional
//! support/sqlite-page-probe.py run independently checks pager acquisitions and
//! samples work below the Rust adapter, including connection teardown.

#![forbid(unsafe_code)]
#![cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]

use std::collections::BTreeSet;
use std::env;
use std::fs::{self, File};
use std::io::{BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

use pigiron::heap::{decode_value, Heap, Native, ObjectId, ObjectKind, Value};
use pigiron::program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile};
use pigiron::sqlite::{Change, NextHead, Output, PointKey, Publication, Space, SqliteStore};
use pigiron::store::{
    Head, PrecopyRead, StoreError, StoreGroup, ARGUMENTS_OBJECT_FORMAT,
    ARRAY_PROTOTYPE_TO_STRING_FORMAT, ARRAY_SEARCH_FORMAT, ASSIGNMENT_PATTERNS_FORMAT,
    ASYNC_GENERATORS_FORMAT, ASYNC_ITERATION_FORMAT, BIGINT_ARITHMETIC_FORMAT,
    BIGINT_COMPARISONS_FORMAT, BIGINT_OBJECTS_FORMAT, BIGINT_OPERATORS_FORMAT,
    BOUND_FUNCTIONS_FORMAT, ITERATORS_FORMAT, JSON_FORMAT, MAP_ITERATION_FORMAT,
    NAMED_ASYNC_FUNCTIONS_FORMAT, NUMERIC_GLOBALS_FORMAT, OBJECT_DESCRIPTORS_FORMAT,
    OBJECT_ENUMERATION_FORMAT, OPTIONAL_CHAINS_AND_LOGICAL_ASSIGNMENT_FORMAT,
    PRIVATE_CLASS_ELEMENTS_FORMAT, PROXY_FORMAT, PUBLIC_CLASS_ELEMENTS_FORMAT, REFLECT_CALL_FORMAT,
    REGEXP_FORMAT, REGEXP_LOOKAHEAD_FORMAT, REGEXP_MODIFIERS_FORMAT, STRING_FROM_CODE_POINT_FORMAT,
    WEAK_COLLECTIONS_FORMAT,
};
use pigiron::vm::{
    compartment_global, create_arguments_object_compartment,
    create_array_prototype_to_string_compartment, create_array_search_compartment,
    create_assignment_patterns_compartment, create_async_generators_compartment,
    create_async_iteration_compartment, create_bigint_arithmetic_compartment,
    create_bigint_comparisons_compartment, create_bigint_objects_compartment,
    create_bigint_operators_compartment, create_bound_functions_compartment, create_compartment,
    create_iterator_compartment, create_json_compartment, create_map_iteration_compartment,
    create_named_async_functions_compartment, create_numeric_globals_compartment,
    create_object_descriptors_compartment, create_object_enumeration_compartment,
    create_optional_chains_and_logical_assignment_compartment,
    create_private_class_elements_compartment, create_proxy_compartment,
    create_public_class_elements_compartment, create_reflect_call_compartment,
    create_regexp_compartment, create_regexp_lookahead_compartment,
    create_regexp_modifiers_compartment, create_string_from_code_point_compartment, run_delivery,
    DeliveryProgress, Endowment,
};

const COMPARTMENT: u64 = 1;
const OUTPUT_TAG: u32 = 37;
const PAGE_BYTES: u64 = 4096;
const CHILD_TEST: &str = "cold_guest_child";
const PREPARE_KEYS: &str = "globalThis.step = globalThis.active.keys(); globalThis.step.next();";
const STEP_KEYS: &str = "{ const result = globalThis.step.next(); emitMarker(new Uint8Array([result.done ? 0 : result.value === globalThis.survivor ? 1 : 2])); }";
const SAVE_LOOKUP: &str = "globalThis.pick = Map.prototype.get.bind(globalThis.items);";
const BOUND_LOOKUP: &str = "{ const n = pick(globalThis.input).marker;
    emitMarker(new Uint8Array([n, n / 256, n / 65536, n / 16777216])); }";
const KEY_HISTORIES: [(&str, u64, bool); 4] = [
    ("dense", 1, true),
    ("sparse", 1_000_001, true),
    ("ordinary-end", 1, false),
    ("sparse-end", 1_000_001, false),
];

macro_rules! lookup {
    ($key:literal, $pin:literal) => {
        concat!(
            "{ const value = globalThis.items.get(",
            $key,
            ");",
            "if (value === undefined) emitMarker(new Uint8Array([0]));",
            "else { ",
            $pin,
            " const m = value.marker;",
            "emitMarker(new Uint8Array([m, m / 256, m / 65536, m / 16777216])); } }"
        )
    };
}

const UPDATE_ENTRY: &str = "{
    const items = globalThis.items;
    const key = globalThis.input;
    const replacement = globalThis.replacement;
    const result = items.set(key, replacement);
    const value = items.get(key);
    if (result === items && value === replacement) {
        const m = value.marker;
        emitMarker(new Uint8Array([m, m / 256, m / 65536, m / 16777216]));
    } else {
        emitMarker(new Uint8Array([0]));
    }
}";

const LOOKUP: &str = lookup!("globalThis.input", "");
const PIN: &str = lookup!("globalThis.input", "globalThis.pin = value;");
const FRESH_KEY: &str = lookup!("{same: 7}", "");
const FOLLOW_PIN: &str = "{ const m = globalThis.pin.marker;     emitMarker(new Uint8Array([m, m / 256, m / 65536, m / 16777216])); }";

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        static SERIAL: AtomicUsize = AtomicUsize::new(0);
        loop {
            let path = env::temp_dir().join(format!(
                "pigiron-vat-wake-{}-{}",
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

    fn child(&self, mode: &str, count: u32, input: u32, revision: &str) -> String {
        self.profile_child(mode, count, input, revision, "1")
    }

    fn profile_child(
        &self,
        mode: &str,
        count: u32,
        input: u32,
        revision: &str,
        format: &str,
    ) -> String {
        let mut command = Command::new(env::current_exe().unwrap());
        let probe = env::var_os("PIGIRON_SQLITE_PAGE_PROBE").is_some();
        let seed = matches!(
            mode,
            "seed" | "seed-objects" | "seed-update" | "leave-wal" | "leave-collection-wal"
        );
        let measured = !seed && mode != "update-warm" && !mode.starts_with("prepare-");
        if mode == "update-warm" {
            command.env_remove("PIGIRON_SQLITE_PAGE_PROBE");
        }
        if probe && measured {
            let filename = mode.strip_prefix("step-").map_or_else(
                || "probe-map-id".to_string(),
                |name| format!("probe-map-id-{name}"),
            );
            let map = fs::read_to_string(self.0.join(filename)).unwrap();
            command.env("PIGIRON_SQLITE_PROBE_MAP", map);
            // Read physical root identities out of band, before starting the cold child.
            // Leave WAL recovery untouched: discover roots before the leave-wal child.
            let roots = fs::read_to_string(self.0.join("probe-table-roots")).unwrap();
            command.env("PIGIRON_SQLITE_PROBE_ROOTS", roots);
            command.env(
                "PIGIRON_SQLITE_PROBE_DB",
                fs::canonicalize(self.0.join("vat.sqlite")).unwrap(),
            );
            command.env("PIGIRON_SQLITE_PROBE_OWNER", self.0.join("probe-owners"));
        }
        if seed || matches!(mode, "indexed-range" | "repeated-points" | "retained-row") {
            // Per-page events are intended for bounded wakes only.
            command.env_remove("PIGIRON_SQLITE_PAGE_EVENTS");
        }
        let output = command
            .args(["--exact", CHILD_TEST, "--ignored", "--nocapture"])
            .env("PIGIRON_VAT_DIR", &self.0)
            .env("PIGIRON_VAT_MODE", mode)
            .env("PIGIRON_VAT_COUNT", count.to_string())
            .env("PIGIRON_VAT_FORMAT", format)
            .env("PIGIRON_VAT_INPUT", input.to_string())
            .env("PIGIRON_VAT_REVISION", revision)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{mode} at {count}:\n{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        let report = String::from_utf8(output.stdout).unwrap();
        if probe && measured {
            check_page_probe(&report, mode, count);
        }
        report
    }

    fn expected(&self, ordinal: u32) -> (ObjectId, u32) {
        expected_at(&self.0, ordinal)
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn expected_at(path: &Path, ordinal: u32) -> (ObjectId, u32) {
    let mut records = File::open(path.join("expected")).unwrap();
    records
        .seek(SeekFrom::Start(u64::from(ordinal) * 12))
        .unwrap();
    let mut identity = [0; 8];
    let mut marker = [0; 4];
    records.read_exact(&mut identity).unwrap();
    records.read_exact(&mut marker).unwrap();
    (ObjectId::from_bytes(identity), u32::from_le_bytes(marker))
}

fn next(revision: &str, format: &str) -> NextHead {
    NextHead {
        revision: revision.into(),
        format_version: format.into(),
        consumer: vec![1],
    }
}

fn units(name: &str) -> Vec<u16> {
    name.encode_utf16().collect()
}

fn object(value: Value) -> ObjectId {
    match value {
        Value::Object(id) => id,
        other => panic!("expected object, got {other:?}"),
    }
}

fn seed(path: &Path, count: u32, object_keys: bool, format: &str, update: bool) {
    if env::var_os("PIGIRON_SQLITE_HISTORICAL_LAYOUT").is_some() {
        let connection = rusqlite::Connection::open(path.join("vat.sqlite")).unwrap();
        connection
            .execute_batch(include_str!("support/sqlite-shared.sql"))
            .unwrap();
    }
    let store = if format == WEAK_COLLECTIONS_FORMAT {
        SqliteStore::open_weak_collections(path.join("vat.sqlite")).unwrap()
    } else {
        SqliteStore::open(path.join("vat.sqlite")).unwrap()
    };
    let mut group = store.begin(None).unwrap();
    let endowments = [Endowment {
        name: "emitMarker".into(),
        tag: OUTPUT_TAG,
    }];
    let profile = match format {
        "1" => {
            create_compartment(&mut group, COMPARTMENT, &endowments).unwrap();
            ScriptProfile::Core
        }
        ITERATORS_FORMAT => {
            create_iterator_compartment(&mut group, COMPARTMENT, &endowments).unwrap();
            ScriptProfile::Iterators
        }
        MAP_ITERATION_FORMAT => {
            create_map_iteration_compartment(&mut group, COMPARTMENT, &endowments).unwrap();
            ScriptProfile::MapIteration
        }
        BOUND_FUNCTIONS_FORMAT => {
            create_bound_functions_compartment(&mut group, COMPARTMENT, &endowments).unwrap();
            ScriptProfile::BoundFunctions
        }
        REFLECT_CALL_FORMAT => {
            create_reflect_call_compartment(&mut group, COMPARTMENT, &endowments).unwrap();
            ScriptProfile::ReflectCall
        }
        ARGUMENTS_OBJECT_FORMAT => {
            create_arguments_object_compartment(&mut group, COMPARTMENT, &endowments).unwrap();
            ScriptProfile::ArgumentsObject
        }
        PUBLIC_CLASS_ELEMENTS_FORMAT => {
            create_public_class_elements_compartment(&mut group, COMPARTMENT, &endowments).unwrap();
            ScriptProfile::PublicClassElements
        }
        PRIVATE_CLASS_ELEMENTS_FORMAT => {
            create_private_class_elements_compartment(&mut group, COMPARTMENT, &endowments)
                .unwrap();
            ScriptProfile::PrivateClassElements
        }
        OPTIONAL_CHAINS_AND_LOGICAL_ASSIGNMENT_FORMAT => {
            create_optional_chains_and_logical_assignment_compartment(
                &mut group,
                COMPARTMENT,
                &endowments,
            )
            .unwrap();
            ScriptProfile::OptionalChainsAndLogicalAssignment
        }
        ASYNC_ITERATION_FORMAT => {
            create_async_iteration_compartment(&mut group, COMPARTMENT, &endowments).unwrap();
            ScriptProfile::AsyncIteration
        }
        ASYNC_GENERATORS_FORMAT => {
            create_async_generators_compartment(&mut group, COMPARTMENT, &endowments).unwrap();
            ScriptProfile::AsyncGenerators
        }
        ASSIGNMENT_PATTERNS_FORMAT => {
            create_assignment_patterns_compartment(&mut group, COMPARTMENT, &endowments).unwrap();
            ScriptProfile::AssignmentPatterns
        }
        REGEXP_FORMAT => {
            create_regexp_compartment(&mut group, COMPARTMENT, &endowments).unwrap();
            ScriptProfile::RegExp43
        }
        REGEXP_LOOKAHEAD_FORMAT => {
            create_regexp_lookahead_compartment(&mut group, COMPARTMENT, &endowments).unwrap();
            ScriptProfile::RegExpLookahead44
        }
        BIGINT_ARITHMETIC_FORMAT => {
            create_bigint_arithmetic_compartment(&mut group, COMPARTMENT, &endowments).unwrap();
            ScriptProfile::BigIntArithmetic47
        }
        NAMED_ASYNC_FUNCTIONS_FORMAT => {
            create_named_async_functions_compartment(&mut group, COMPARTMENT, &endowments).unwrap();
            ScriptProfile::NamedAsyncFunctions52
        }
        STRING_FROM_CODE_POINT_FORMAT => {
            create_string_from_code_point_compartment(&mut group, COMPARTMENT, &endowments)
                .unwrap();
            ScriptProfile::StringFromCodePoint55
        }
        ARRAY_PROTOTYPE_TO_STRING_FORMAT => {
            create_array_prototype_to_string_compartment(&mut group, COMPARTMENT, &endowments)
                .unwrap();
            ScriptProfile::ArrayPrototypeToString56
        }
        BIGINT_OBJECTS_FORMAT => {
            create_bigint_objects_compartment(&mut group, COMPARTMENT, &endowments).unwrap();
            ScriptProfile::BigIntObjects57
        }
        BIGINT_COMPARISONS_FORMAT => {
            create_bigint_comparisons_compartment(&mut group, COMPARTMENT, &endowments).unwrap();
            ScriptProfile::BigIntComparisons58
        }
        BIGINT_OPERATORS_FORMAT => {
            create_bigint_operators_compartment(&mut group, COMPARTMENT, &endowments).unwrap();
            ScriptProfile::BigIntOperators59
        }
        OBJECT_DESCRIPTORS_FORMAT => {
            create_object_descriptors_compartment(&mut group, COMPARTMENT, &endowments).unwrap();
            ScriptProfile::ObjectDescriptors60
        }
        OBJECT_ENUMERATION_FORMAT => {
            create_object_enumeration_compartment(&mut group, COMPARTMENT, &endowments).unwrap();
            ScriptProfile::ObjectEnumeration63
        }
        REGEXP_MODIFIERS_FORMAT => {
            create_regexp_modifiers_compartment(&mut group, COMPARTMENT, &endowments).unwrap();
            ScriptProfile::RegExpModifiers64
        }
        WEAK_COLLECTIONS_FORMAT => {
            pigiron::vm::create_weak_collections_compartment(&mut group, COMPARTMENT, &endowments)
                .unwrap();
            ScriptProfile::WeakCollections67
        }
        NUMERIC_GLOBALS_FORMAT => {
            create_numeric_globals_compartment(&mut group, COMPARTMENT, &endowments).unwrap();
            ScriptProfile::NumericGlobals66
        }
        ARRAY_SEARCH_FORMAT => {
            create_array_search_compartment(&mut group, COMPARTMENT, &endowments).unwrap();
            ScriptProfile::ArraySearch65
        }
        PROXY_FORMAT => {
            create_proxy_compartment(&mut group, COMPARTMENT, &endowments).unwrap();
            ScriptProfile::Proxy62
        }
        JSON_FORMAT => {
            create_json_compartment(&mut group, COMPARTMENT, &endowments).unwrap();
            ScriptProfile::Json61
        }
        _ => panic!("unrecognized fixture format {format}"),
    };
    for source in [LOOKUP, PIN, FRESH_KEY, FOLLOW_PIN].into_iter().chain(
        (format == MAP_ITERATION_FORMAT)
            .then_some([PREPARE_KEYS, STEP_KEYS])
            .into_iter()
            .flatten(),
    ) {
        let artifact = compile_artifact_for_profile(source, profile).unwrap();
        install_for_profile(&mut group, COMPARTMENT, &artifact, profile).unwrap();
    }
    if update {
        let artifact = compile_artifact_for_profile(UPDATE_ENTRY, profile).unwrap();
        install_for_profile(&mut group, COMPARTMENT, &artifact, profile).unwrap();
    }
    if matches!(
        format,
        BOUND_FUNCTIONS_FORMAT
            | REFLECT_CALL_FORMAT
            | ARGUMENTS_OBJECT_FORMAT
            | PUBLIC_CLASS_ELEMENTS_FORMAT
            | PRIVATE_CLASS_ELEMENTS_FORMAT
            | OPTIONAL_CHAINS_AND_LOGICAL_ASSIGNMENT_FORMAT
            | ASYNC_ITERATION_FORMAT
            | ASYNC_GENERATORS_FORMAT
            | ASSIGNMENT_PATTERNS_FORMAT
            | REGEXP_FORMAT
            | REGEXP_LOOKAHEAD_FORMAT
            | BIGINT_ARITHMETIC_FORMAT
            | NAMED_ASYNC_FUNCTIONS_FORMAT
            | STRING_FROM_CODE_POINT_FORMAT
            | ARRAY_PROTOTYPE_TO_STRING_FORMAT
            | BIGINT_OBJECTS_FORMAT
            | BIGINT_COMPARISONS_FORMAT
            | BIGINT_OPERATORS_FORMAT
            | OBJECT_DESCRIPTORS_FORMAT
            | JSON_FORMAT
            | PROXY_FORMAT
            | OBJECT_ENUMERATION_FORMAT
            | REGEXP_MODIFIERS_FORMAT
            | ARRAY_SEARCH_FORMAT
            | NUMERIC_GLOBALS_FORMAT
            | WEAK_COLLECTIONS_FORMAT
    ) {
        for source in [SAVE_LOOKUP, BOUND_LOOKUP] {
            let artifact = compile_artifact_for_profile(source, profile).unwrap();
            install_for_profile(&mut group, COMPARTMENT, &artifact, profile).unwrap();
        }
    }
    let global = compartment_global(&mut group, COMPARTMENT)
        .unwrap()
        .unwrap();
    let mut heap = Heap::for_initialization(&mut group);
    let map = heap.allocate(ObjectKind::Map).unwrap();
    if env::var_os("PIGIRON_SQLITE_PAGE_PROBE").is_some() {
        // Only the C diagnostic uses this identity to label its counters.
        fs::write(path.join("probe-map-id"), hex(&map.to_bytes())).unwrap();
    }
    heap.set_property(global, &units("items"), &Value::Object(map))
        .unwrap();
    if update {
        heap.set_property(global, &units("input"), &Value::Number(f64::from(count)))
            .unwrap();
    }
    let mut records = BufWriter::new(File::create(path.join("expected")).unwrap());
    let marker_key = units("marker");
    let same_key = units("same");
    // Fixed independent PRNG stream. Only the harness can read the expected records.
    let mut random = 0x5743_b2d1_u32;
    for index in 0..count {
        random ^= random << 13;
        random ^= random >> 17;
        random ^= random << 5;
        let id = heap.allocate(ObjectKind::Ordinary).unwrap();
        heap.set_property(id, &marker_key, &Value::Number(f64::from(random)))
            .unwrap();
        let key = if object_keys {
            let key_id = heap.allocate(ObjectKind::Ordinary).unwrap();
            heap.set_property(key_id, &same_key, &Value::Number(7.0))
                .unwrap();
            if index == count / 2 {
                heap.set_property(global, &units("input"), &Value::Object(key_id))
                    .unwrap();
            }
            Value::Object(key_id)
        } else {
            Value::Number(f64::from(index * 2))
        };
        heap.map_set(map, &key, &Value::Object(id)).unwrap();
        if update && index == count / 2 + 1 {
            heap.set_property(global, &units("replacement"), &Value::Object(id))
                .unwrap();
        }
        records.write_all(&id.to_bytes()).unwrap();
        records.write_all(&random.to_le_bytes()).unwrap();
    }
    records.flush().unwrap();
    if format == MAP_ITERATION_FORMAT {
        seed_key_histories(&mut heap, global, path);
    }
    if matches!(
        format,
        BOUND_FUNCTIONS_FORMAT
            | REFLECT_CALL_FORMAT
            | ARGUMENTS_OBJECT_FORMAT
            | PUBLIC_CLASS_ELEMENTS_FORMAT
            | PRIVATE_CLASS_ELEMENTS_FORMAT
            | OPTIONAL_CHAINS_AND_LOGICAL_ASSIGNMENT_FORMAT
            | ASYNC_ITERATION_FORMAT
            | ASYNC_GENERATORS_FORMAT
            | ASSIGNMENT_PATTERNS_FORMAT
            | REGEXP_FORMAT
            | REGEXP_LOOKAHEAD_FORMAT
            | BIGINT_ARITHMETIC_FORMAT
            | NAMED_ASYNC_FUNCTIONS_FORMAT
            | STRING_FROM_CODE_POINT_FORMAT
            | ARRAY_PROTOTYPE_TO_STRING_FORMAT
            | BIGINT_OBJECTS_FORMAT
            | BIGINT_COMPARISONS_FORMAT
            | BIGINT_OPERATORS_FORMAT
            | OBJECT_DESCRIPTORS_FORMAT
            | JSON_FORMAT
            | PROXY_FORMAT
            | OBJECT_ENUMERATION_FORMAT
            | REGEXP_MODIFIERS_FORMAT
            | ARRAY_SEARCH_FORMAT
            | NUMERIC_GLOBALS_FORMAT
            | WEAK_COLLECTIONS_FORMAT
    ) {
        if !object_keys {
            heap.set_property(global, &units("input"), &Value::Number(f64::from(count)))
                .unwrap();
        }
        assert!(matches!(
            run_delivery(&mut group, COMPARTMENT, SAVE_LOOKUP, 20_000).unwrap(),
            DeliveryProgress::Quiescent { .. }
        ));
    }
    assert!(matches!(
        group.commit(next("seed", format), &[]),
        Publication::Committed(_)
    ));
    if env::var_os("PIGIRON_SQLITE_PAGE_PROBE").is_some() {
        let connection = rusqlite::Connection::open(path.join("vat.sqlite")).unwrap();
        let roots: String = connection
            .query_row(
                "SELECT (SELECT rootpage FROM sqlite_schema WHERE name = 'pigiron_record')
                || ':' || coalesce((SELECT rootpage FROM sqlite_schema
                                    WHERE name = 'pigiron_collection'), 0)",
                [],
                |row| row.get(0),
            )
            .unwrap();
        fs::write(path.join("probe-table-roots"), roots).unwrap();
        // Take a diagnostic-only ownership census from the seed. Measurements
        // launch in separate processes and never walk dbstat. None of the
        // ordinary wakes modifies the dedicated collection B-tree.
        let mut pages = Vec::new();
        let mut statement = connection
            .prepare(
                "SELECT pageno FROM dbstat WHERE schema = 'main' AND name = 'pigiron_collection'",
            )
            .unwrap();
        for page in statement
            .query_map([], |row| row.get::<_, usize>(0))
            .unwrap()
        {
            let page = page.unwrap();
            if page >= pages.len() {
                pages.resize(page + 1, 0);
            }
            pages[page] = 1;
        }
        fs::write(path.join("probe-owners"), pages).unwrap();
    }
}

fn seed_key_histories(heap: &mut Heap<'_, impl StoreGroup>, global: ObjectId, path: &Path) {
    let survivor = Value::Object(heap.allocate(ObjectKind::Ordinary).unwrap());
    let first = Value::Object(heap.allocate(ObjectKind::Ordinary).unwrap());
    heap.set_property(global, &units("survivor"), &survivor)
        .unwrap();
    for (name, next, has_successor) in KEY_HISTORIES {
        let map = heap.allocate(ObjectKind::Map).unwrap();
        if env::var_os("PIGIRON_SQLITE_PAGE_PROBE").is_some() {
            fs::write(
                path.join(format!("probe-map-id-{name}")),
                hex(&map.to_bytes()),
            )
            .unwrap();
        }
        heap.map_set(map, &first, &Value::Null).unwrap();
        if next > 1 {
            // A deleted interval has no entries, order points, or set mask bits.
            // Advance the allocation frontier to construct that view independently of deletion.
            let mut key = vec![1];
            key.extend(map.to_bytes());
            let mut wrapper = vec![2];
            wrapper.extend(1u64.to_be_bytes());
            wrapper.extend(next.to_be_bytes());
            wrapper.extend(0u64.to_be_bytes());
            heap.group()
                .stage_group(&[Change::Put(
                    PointKey {
                        space: Space::Heap,
                        key,
                    },
                    wrapper,
                )])
                .unwrap();
        }
        if has_successor {
            heap.map_set(map, &survivor, &Value::Null).unwrap();
        }
        heap.set_property(global, &units(name), &Value::Object(map))
            .unwrap();
    }
}

fn property_key(id: ObjectId, name: &str) -> PointKey {
    let mut key = vec![2];
    key.extend(id.to_bytes());
    key.extend(name.encode_utf16().flat_map(u16::to_be_bytes));
    PointKey {
        space: Space::Heap,
        key,
    }
}

fn payload(child: &str) -> &str {
    child
        .lines()
        .find_map(|line| line.strip_prefix("payload "))
        .unwrap()
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

// Each bucket reports successful pager gets, successful cache-only lookups,
// direct overflow reads, and full-page bytes, including cache-served repeats.
fn page_bucket(child: &str, bucket: &str) -> (u64, u64) {
    let prefix = format!("sqlite-pages {bucket} ");
    let mut lines = child.lines().filter_map(|line| line.strip_prefix(&prefix));
    let counters: Vec<u64> = lines
        .next()
        .unwrap_or_else(|| panic!("missing SQLite probe bucket {bucket}: {child}"))
        .split_whitespace()
        .map(|field| field.parse().unwrap())
        .collect();
    assert!(lines.next().is_none(), "{bucket}: {child}");
    let [get, lookup, direct, bytes] = counters[..] else {
        panic!("invalid SQLite probe bucket {bucket}: {counters:?}");
    };
    (get + lookup + direct, bytes)
}

fn work_bucket(child: &str, bucket: &str, operation: &str) -> (u64, u64) {
    let prefix = format!("sqlite-work {bucket} {operation} ");
    let Some(fields) = child.lines().find_map(|line| line.strip_prefix(&prefix)) else {
        return (0, 0);
    };
    let (calls, bytes) = fields.split_once(' ').unwrap();
    (calls.parse().unwrap(), bytes.parse().unwrap())
}

fn check_page_probe(child: &str, mode: &str, size: u32) {
    let (points, point_bytes) = page_bucket(child, "map-point");
    let (metadata, metadata_bytes) = page_bucket(child, "map-metadata");
    let (range, range_bytes) = page_bucket(child, "range");
    let (other, _) = page_bucket(child, "other");
    assert!(other > 0, "probe missed open and metadata work: {child}");
    assert_eq!(point_bytes, points * PAGE_BYTES);
    assert_eq!(metadata_bytes, metadata * PAGE_BYTES);
    assert_eq!(range_bytes, range * PAGE_BYTES);
    let limit = if size == 1024 { 48 } else { 84 };
    let split = env::var_os("PIGIRON_SQLITE_HISTORICAL_LAYOUT").is_none();
    if split {
        let census: Vec<u64> = child
            .lines()
            .find_map(|line| line.strip_prefix("sqlite-ownership "))
            .unwrap()
            .split_whitespace()
            .map(|value| value.parse().unwrap())
            .collect();
        let (record, _) = page_bucket(child, "record-other");
        let [file_bytes, page_lookups, wal_lookups, bytes_read] = census.as_slice() else {
            panic!("malformed ownership report: {child}");
        };
        assert!(
            *file_bytes > 0 && *bytes_read <= page_lookups + wal_lookups,
            "{child}"
        );
        assert!(
            *page_lookups <= points + metadata + range + other + record,
            "{child}"
        );
    }
    let (owned_points, _) = work_bucket(child, "map-point", "collection-page");
    let (owned_range, _) = work_bucket(child, "range", "collection-page");
    let owned_outside_points = ["other", "map-metadata", "range", "record-other"]
        .iter()
        .map(|bucket| work_bucket(child, bucket, "collection-page").0)
        .sum::<u64>();

    if split && matches!(mode, "hit" | "miss") {
        let work = |operation| {
            [
                "other",
                "map-point",
                "map-metadata",
                "range",
                "record-other",
            ]
            .iter()
            .map(|bucket| work_bucket(child, bucket, operation))
            .fold((0, 0), |(calls, bytes), (n, b)| (calls + n, bytes + b))
        };
        assert_eq!(work("wal-recover"), (0, 0), "{child}");
        let checkpoint = work("wal-checkpoint");
        assert!(checkpoint.0 > 0, "{child}");
        assert_eq!(work("wal-checkpoint-collection"), (0, 0), "{child}");
        assert_eq!(work("wal-checkpoint-outside"), checkpoint, "{child}");
    }

    match mode {
        "repeated-points" => {
            if split {
                assert_eq!(owned_points, points, "{child}");
            }
            assert!(points >= u64::from(size), "{child}");
            assert!(point_bytes > limit * PAGE_BYTES, "{child}");
            assert!(work_bucket(child, "map-point", "index-compare").0 >= u64::from(size));
        }
        "indexed-range" => {
            if split {
                let header_pages = work_bucket(child, "range", "database-header").0;
                assert_eq!(owned_range + header_pages, range, "{child}");
                assert!(owned_range > 0, "{child}");
            }
            assert!(range > 0, "{child}");
            assert!(work_bucket(child, "range", "cursor-advance").0 >= u64::from(size));
        }
        "retained-row" => {
            let (record, _) = page_bucket(child, "record-other");
            let visits = other + points + metadata + range + record;
            let (functions, bytes) = work_bucket(child, "other", "vm-hex");
            assert!(
                visits < limit && functions == 4096 && bytes > limit * PAGE_BYTES,
                "{child}"
            );
        }
        "recover-wal" => {
            for operation in ["wal-recover", "wal-checkpoint"] {
                let (_, bytes) = work_bucket(child, "other", operation);
                assert!(bytes > limit * PAGE_BYTES, "{child}");
            }
            if env::var_os("PIGIRON_SQLITE_PAGE_EVENTS").is_some() {
                let (open, after_open) = child.split_once("adapter open SqliteWork").unwrap();
                let (_, close) = after_open.split_once("adapter deferred start").unwrap();
                let (deferred, _) = close.split_once("adapter deferred complete").unwrap();
                assert!(
                    open.contains("sqlite-inspect other wal-recover "),
                    "{child}"
                );
                assert!(
                    deferred.contains("sqlite-inspect other wal-checkpoint "),
                    "{child}"
                );
            }
        }
        "update" => check_update_pages(child, size, split),
        "giant-record" | "publish-traversal" | "size" => {}
        _ if mode.starts_with("step-") => {
            assert!(points > 0 && metadata > 0, "{child}");
            assert_eq!(range, 0, "{child}");
            if split {
                assert_eq!(owned_points, points, "{child}");
            }
        }
        _ => {
            assert_eq!(points > 0, mode != "follow-pin", "{child}");
            assert_eq!(range, 0, "{child}");
            assert_eq!(metadata > 0, mode != "follow-pin", "{child}");
            assert!(points + metadata <= limit, "{child}");
            let mut charged = point_bytes + metadata_bytes;
            for bucket in ["map-point", "map-metadata"] {
                // Sum these charges even when the bytes fit on an already
                // charged page. This only bounds the operations with hooks.
                for operation in [
                    "index-compare",
                    "btree-payload",
                    "vm-header",
                    "vm-column",
                    "wal-hash",
                ] {
                    charged += work_bucket(child, bucket, operation).1;
                }
            }
            charged += work_bucket(child, "record-other", "map-candidate").1;
            assert!(charged <= limit * PAGE_BYTES, "{child}");
            let (mixed, mixed_bytes) = work_bucket(child, "record-other", "mixed-acquisition");
            assert_eq!(mixed_bytes, mixed * PAGE_BYTES);
            let visits = points + metadata + mixed + owned_outside_points;
            let all_charged = charged + mixed_bytes + owned_outside_points * PAGE_BYTES;
            if split {
                assert_eq!(owned_points, points, "{child}");
                assert!(
                    visits <= limit && all_charged <= limit * PAGE_BYTES,
                    "{child}"
                );
            }
            println!(
                "sqlite-observed-collection {mode} {size} {visits}/{limit} acquisitions (including {mixed} mixed, {owned_outside_points} independently attributed); scoped byte charge {all_charged}"
            );
        }
    }
}

fn check_update_pages(report: &str, size: u32, split: bool) {
    let buckets = [
        "map-point",
        "map-metadata",
        "other",
        "range",
        "record-other",
    ];
    let work = |operation| {
        buckets
            .iter()
            .map(|bucket| work_bucket(report, bucket, operation))
            .fold((0, 0), |(calls, bytes), (n, b)| (calls + n, bytes + b))
    };
    let visits: u64 = buckets
        .iter()
        .map(|bucket| page_bucket(report, bucket).0)
        .sum();
    let candidates = work("map-candidate");
    let comparisons = work("index-compare");
    let advances = work("cursor-advance");
    let collection_pages = work("collection-page");
    let mixed = work_bucket(report, "record-other", "mixed-acquisition");
    let (points, _) = page_bucket(report, "map-point");
    let (metadata, _) = page_bucket(report, "map-metadata");
    let vfs_read = work("vfs-read");
    let vfs_write = work("vfs-write");
    let checkpoint = work("wal-checkpoint");
    let collection_checkpoint = work("wal-checkpoint-collection");
    // Statement counters alone miss repeated seeks on cache-resident pages and
    // indexed range traversal. Bound both those paths across all buckets.
    assert_eq!(page_bucket(report, "range"), (0, 0), "{report}");
    assert!(points > 0 && metadata > 0, "{report}");
    assert!(visits <= 1024, "{report}");
    // Shared-layout metadata searches also compare against Map entry keys.
    let candidate_limit = if split { 256 } else { 512 };
    assert!(
        candidates.0 > 0 && candidates.0 <= candidate_limit,
        "{report}"
    );
    assert!(
        comparisons.0 <= 4096 && comparisons.1 <= 262_144,
        "{report}"
    );
    assert!(advances.0 <= 128, "{report}");
    assert!(vfs_read.1 > 0 && vfs_read.1 <= 3 * 1024 * 1024, "{report}");
    assert!(vfs_write.1 > 0 && vfs_write.1 <= 512 * 1024, "{report}");
    assert_eq!(work("wal-recover"), (0, 0), "{report}");
    assert!(checkpoint.0 > 0 && checkpoint.0 <= 64, "{report}");
    assert_eq!(checkpoint.1, 2 * checkpoint.0 * PAGE_BYTES, "{report}");
    assert!(work("wal-iterate").0 <= 128, "{report}");
    assert!(work("wal-sort").0 <= 512, "{report}");
    let mut acquired = points + metadata + mixed.0;
    let mut charged =
        acquired * PAGE_BYTES + work_bucket(report, "record-other", "map-candidate").1;
    if split {
        assert_eq!(
            work_bucket(report, "map-point", "collection-page").0,
            points
        );
        let owned_outside_points = collection_pages.0 - points;
        acquired += owned_outside_points;
        charged += owned_outside_points * PAGE_BYTES;
        assert!(
            collection_checkpoint.0 > 0 && collection_checkpoint.0 <= 3,
            "{report}"
        );
        assert_eq!(
            collection_checkpoint.1,
            2 * collection_checkpoint.0 * PAGE_BYTES
        );
        let outside = work("wal-checkpoint-outside");
        assert_eq!(
            checkpoint,
            (
                collection_checkpoint.0 + outside.0,
                collection_checkpoint.1 + outside.1
            )
        );
    }
    for bucket in ["map-point", "map-metadata"] {
        for operation in [
            "index-compare",
            "btree-payload",
            "vm-header",
            "vm-column",
            "wal-hash",
        ] {
            charged += work_bucket(report, bucket, operation).1;
        }
    }
    if split {
        let limit = if size == 1024 { 48 } else { 84 };
        assert!(
            acquired <= limit && charged <= limit * PAGE_BYTES,
            "{report}"
        );
    }
    if env::var_os("PIGIRON_SQLITE_PAGE_EVENTS").is_some() {
        let (open, rest) = report.split_once("adapter open SqliteWork").unwrap();
        let (_, execute) = rest.split_once("adapter execute start").unwrap();
        let (execute, publish) = execute
            .split_once("adapter publish before release")
            .unwrap();
        let (publish, close) = publish
            .split_once("adapter publish released syscall")
            .unwrap();
        let (_, close) = close.split_once("adapter deferred start").unwrap();
        let (deferred, _) = close.split_once("adapter deferred complete").unwrap();
        assert!(open.contains("sqlite-unix db read "), "{report}");
        assert!(execute.contains("sqlite-unix db read "), "{report}");
        assert!(publish.contains("sqlite-unix wal sync "), "{report}");
        assert!(deferred.contains("sqlite-unix wal read "), "{report}");
        assert!(deferred.contains("sqlite-unix db write "), "{report}");
        assert!(deferred.contains("sqlite-unix db sync "), "{report}");
        if split {
            assert!(
                deferred.contains("sqlite-inspect other wal-checkpoint-collection "),
                "{report}"
            );
        }
    }
    println!(
        "sqlite-update {size} pages={visits} collection_scope={acquired} scoped_bytes={charged} candidates={candidates:?} comparisons={comparisons:?} advances={} vfs_read={vfs_read:?} vfs_write={vfs_write:?} checkpoint={checkpoint:?} collection_checkpoint={collection_checkpoint:?}",
        advances.0,
    );
}

fn check_output(child: &str, expected: &[u8]) {
    assert_eq!(payload(child), hex(expected), "{child}");
    println!("{child}");
}

#[test]
fn cold_guest_map_at_two_scales() {
    for size in [1024, 1_000_000] {
        let fixture = Fixture::new();
        fixture.child("seed", size, 0, "seed");
        fixture.child("size", size, 0, "size");
        for (run, index) in [0, size / 2, size - 1, size * 7 / 13]
            .into_iter()
            .enumerate()
        {
            let (_, marker) = fixture.expected(index);
            let result = fixture.child("hit", size, index * 2, &format!("hit{run}"));
            check_output(&result, &marker.to_le_bytes());
        }
        for (run, key) in [size - 1, size * 2].into_iter().enumerate() {
            check_output(
                &fixture.child("miss", size, key, &format!("miss{run}")),
                &[0],
            );
        }
        let ordinal = size / 3;
        let (identity, marker) = fixture.expected(ordinal);
        check_output(
            &fixture.child("pin", size, ordinal * 2, "pin"),
            &marker.to_le_bytes(),
        );
        let result = fixture.child("follow-pin", size, 0, "follow");
        assert!(result
            .lines()
            .any(|line| line == format!("pin {}", hex(&identity.to_bytes()))));
        check_output(&result, &marker.to_le_bytes());
        for mode in [
            "giant-record",
            "indexed-range",
            "repeated-points",
            "publish-traversal",
        ] {
            println!("{}", fixture.child(mode, size, 0, "control"));
        }
        if env::var_os("PIGIRON_SQLITE_PAGE_PROBE").is_some() {
            println!("{}", fixture.child("retained-row", size, 0, "control"));
            fixture.child("leave-wal", size, 0, "control");
            fs::remove_file(fixture.0.join("vat.sqlite-shm")).unwrap();
            let (.., marker) = fixture.expected(0);
            check_output(
                &fixture.child("recover-wal", size, 0, "recovered"),
                &marker.to_le_bytes(),
            );
        }
    }
}

#[test]
fn cold_guest_map_update_at_two_scales() {
    let mut previous = None;
    for size in [1_024, 1_000_000] {
        let seed = Fixture::new();
        seed.child("seed-update", size, 0, "seed");
        let (replacement, marker) = seed.expected(size / 2 + 1);
        let cold = Fixture::new();
        for name in [
            "vat.sqlite",
            "expected",
            "probe-map-id",
            "probe-table-roots",
            "probe-owners",
        ] {
            if seed.0.join(name).exists() {
                fs::copy(seed.0.join(name), cold.0.join(name)).unwrap();
            }
        }
        assert!(!seed.0.join("vat.sqlite-wal").exists());
        assert!(!seed.0.join("vat.sqlite-shm").exists());
        for (fixture, mode) in [(cold, "update"), (seed, "update-warm")] {
            let report = fixture.child(mode, size, 0, "updated");
            check_output(&report, &marker.to_le_bytes());
            let logical = report
                .lines()
                .find_map(|line| line.strip_prefix("map update logical "))
                .unwrap();
            if let Some(first) = &previous {
                assert_eq!(logical, first, "logical work and fuel for {mode} at {size}");
            } else {
                previous = Some(logical.to_string());
            }
            // Independently reopen the published checkpoint after last-close
            // work has been measured in the child.
            let store = SqliteStore::open(fixture.0.join("vat.sqlite")).unwrap();
            let head = store.snapshot().unwrap().unwrap();
            assert_eq!(head.revision, "updated");
            let outputs = store.batch(&head, "updated").unwrap().unwrap();
            assert_eq!(outputs.len(), 1);
            assert_eq!(outputs[0].payload, marker.to_le_bytes());
            let mut group = store.begin(Some(&head.revision)).unwrap();
            let global = compartment_global(&mut group, COMPARTMENT)
                .unwrap()
                .unwrap();
            let mut heap = Heap::for_initialization(&mut group);
            let map = object(heap.get_property(global, &units("items")).unwrap());
            assert_eq!(heap.map_size(map).unwrap(), u64::from(size));
            assert_eq!(
                object(heap.map_get(map, &Value::Number(f64::from(size))).unwrap()),
                replacement
            );
            let (neighbor, _) = fixture.expected(size / 2 - 1);
            assert_eq!(
                object(
                    heap.map_get(map, &Value::Number(f64::from(size - 2)))
                        .unwrap()
                ),
                neighbor
            );
            group.discard().unwrap();
        }
    }
}

#[test]
#[ignore = "focused native I/O trace; run sqlite-page-probe.py --include-ignored cold_guest_map_io"]
fn cold_guest_map_io() {
    assert!(env::var_os("PIGIRON_SQLITE_PAGE_PROBE").is_some());
    assert!(env::var_os("PIGIRON_SQLITE_PAGE_EVENTS").is_some());
    assert!(env::var_os("PIGIRON_SQLITE_HISTORICAL_LAYOUT").is_none());
    for size in [1024, 1_000_000] {
        let seed = Fixture::new();
        seed.child("seed", size, 0, "seed");
        let copy_checkpoint = || {
            let fixture = Fixture::new();
            for name in [
                "vat.sqlite",
                "probe-map-id",
                "probe-table-roots",
                "probe-owners",
            ] {
                fs::copy(seed.0.join(name), fixture.0.join(name)).unwrap();
            }
            assert!(!seed.0.join("vat.sqlite-wal").exists());
            assert!(!seed.0.join("vat.sqlite-shm").exists());
            fixture
        };
        let ordinal = size / 2;
        let (_, marker) = seed.expected(ordinal);
        for (mode, key, expected) in [
            ("hit", ordinal * 2, marker.to_le_bytes().to_vec()),
            ("miss", ordinal * 2 + 1, vec![0]),
        ] {
            let fixture = copy_checkpoint();
            let report = fixture.child(mode, size, key, mode);
            let (open, after_open) = report.split_once("adapter open SqliteWork").unwrap();
            let (_, after_execute) = after_open.split_once("adapter execute start").unwrap();
            let (execute, after_commit) = after_execute
                .split_once("adapter publish before release")
                .unwrap();
            let (publish, after_release) = after_commit
                .split_once("adapter publish released syscall")
                .unwrap();
            let (_, close) = after_release.split_once("adapter deferred start").unwrap();
            let (deferred, _) = close.split_once("adapter deferred complete").unwrap();
            assert!(open.contains("sqlite-unix db read "), "{report}");
            assert!(execute.contains("sqlite-unix db read "), "{report}");
            assert!(publish.contains("sqlite-unix wal sync "), "{report}");
            assert!(deferred.contains("sqlite-unix wal read "), "{report}");
            assert!(deferred.contains("sqlite-unix db write "), "{report}");
            assert!(deferred.contains("sqlite-unix db sync "), "{report}");
            check_output(&report, &expected);
        }
        if size == 1024 {
            // Exercise the attribution path with a logged collection page and
            // force the reader to reconstruct the shared-memory WAL index.
            let fixture = copy_checkpoint();
            fixture.child("leave-collection-wal", size, 0, "control");
            fs::remove_file(fixture.0.join("vat.sqlite-shm")).unwrap();
            let report = fixture.child("recover-wal", size, 0, "recovered");
            let (_, marker) = seed.expected(0);
            for kind in ["wal-recover-collection", "wal-checkpoint-collection"] {
                let (frames, bytes) = work_bucket(&report, "other", kind);
                assert!(frames > 0 && bytes >= frames * PAGE_BYTES, "{report}");
            }
            check_output(&report, &marker.to_le_bytes());
        }
    }
}

#[test]
fn cold_guest_map_object_identity_at_large_scale() {
    let size = 1_000_000;
    let fixture = Fixture::new();
    fixture.child("seed-objects", size, 0, "seed");
    fixture.child("size", size, 0, "size");
    let (_, marker) = fixture.expected(size / 2);
    check_output(
        &fixture.child("object-hit", size, 0, "same"),
        &marker.to_le_bytes(),
    );
    check_output(
        &fixture.child("fresh-object-miss", size, 0, "different"),
        &[0],
    );
}

#[test]
fn cold_bound_map_lookup_reads_the_same_records_at_both_scales() {
    let mut previous = None;
    for size in [1_024, 1_000_000] {
        let fixture = Fixture::new();
        fixture.profile_child("seed", size, 0, "seed", BOUND_FUNCTIONS_FORMAT);
        let (_, marker) = fixture.expected(size / 2);
        let result = fixture.profile_child("bound-hit", size, 0, "found", BOUND_FUNCTIONS_FORMAT);
        check_output(&result, &marker.to_le_bytes());
        let counts = result
            .lines()
            .find_map(|line| line.strip_prefix("bound wake "))
            .unwrap();
        if let Some(small) = previous {
            assert_eq!(counts, small, "returned records, bytes and guest fuel");
        }
        previous = Some(counts.to_owned());
        println!("bound Map.get at {size}: {counts}");
    }
}

#[test]
fn cold_bound_object_map_profile44_at_two_scales() {
    cold_bound_object_map_at_two_scales(
        REGEXP_LOOKAHEAD_FORMAT,
        Some("reads=134 bytes=7143 fuel=68 sqlite_records=117 sqlite_bytes=7371"),
    );
}

#[test]
fn cold_bound_object_map_current_profile_at_two_scales() {
    cold_bound_object_map_at_two_scales(ARRAY_PROTOTYPE_TO_STRING_FORMAT, None);
}

#[test]
fn cold_bound_object_map_profile57_at_two_scales() {
    cold_bound_object_map_at_two_scales(BIGINT_OBJECTS_FORMAT, None);
}

#[test]
fn cold_bound_object_map_profile58_at_two_scales() {
    cold_bound_object_map_at_two_scales(
        BIGINT_COMPARISONS_FORMAT,
        Some("reads=134 bytes=7143 fuel=68 sqlite_records=117 sqlite_bytes=7371"),
    );
}
#[test]
fn cold_bound_object_map_profile59_at_two_scales() {
    cold_bound_object_map_at_two_scales(
        BIGINT_OPERATORS_FORMAT,
        Some("reads=134 bytes=7143 fuel=68 sqlite_records=117 sqlite_bytes=7371"),
    );
}
#[test]
fn cold_bound_object_map_profile60_at_two_scales() {
    cold_bound_object_map_at_two_scales(
        OBJECT_DESCRIPTORS_FORMAT,
        Some("reads=134 bytes=7143 fuel=68 sqlite_records=117 sqlite_bytes=7371"),
    );
}

#[test]
fn cold_bound_object_map_profile61_at_two_scales() {
    cold_bound_object_map_at_two_scales(
        JSON_FORMAT,
        Some("reads=134 bytes=7143 fuel=68 sqlite_records=117 sqlite_bytes=7371"),
    );
}

#[test]
fn cold_bound_object_map_profile62_at_two_scales() {
    // The 1,024-entry control includes the successor's bounded dispatch probes.
    cold_bound_object_map_at_two_scales(
        PROXY_FORMAT,
        Some("reads=155 bytes=7352 fuel=68 sqlite_records=138 sqlite_bytes=7543"),
    );
}

#[test]
fn cold_bound_object_map_profile63_at_two_scales() {
    cold_bound_object_map_at_two_scales(
        OBJECT_ENUMERATION_FORMAT,
        Some("reads=155 bytes=7352 fuel=68 sqlite_records=138 sqlite_bytes=7543"),
    );
}
#[test]
fn cold_bound_object_map_profile64_at_two_scales() {
    cold_bound_object_map_at_two_scales(
        REGEXP_MODIFIERS_FORMAT,
        Some("reads=155 bytes=7352 fuel=68 sqlite_records=138 sqlite_bytes=7543"),
    );
}
#[test]
fn cold_bound_object_map_profile65_at_two_scales() {
    cold_bound_object_map_at_two_scales(
        ARRAY_SEARCH_FORMAT,
        Some("reads=155 bytes=7352 fuel=68 sqlite_records=138 sqlite_bytes=7543"),
    );
}

#[test]
fn cold_bound_object_map_profile66_at_two_scales() {
    cold_bound_object_map_at_two_scales(
        NUMERIC_GLOBALS_FORMAT,
        Some("reads=155 bytes=7352 fuel=68 sqlite_records=138 sqlite_bytes=7543"),
    );
}

#[test]
fn cold_bound_object_map_profile67_at_two_scales() {
    cold_bound_object_map_at_two_scales(
        WEAK_COLLECTIONS_FORMAT,
        Some("reads=155 bytes=7352 fuel=68 sqlite_records=138 sqlite_bytes=7543"),
    );
}

#[test]
fn cold_bound_object_map_profile55_at_two_scales() {
    cold_bound_object_map_at_two_scales(STRING_FROM_CODE_POINT_FORMAT, None);
}

#[test]
#[ignore = "historical profile 47 pager reproduction"]
fn cold_bound_object_map_profile47_at_two_scales() {
    cold_bound_object_map_at_two_scales(
        BIGINT_ARITHMETIC_FORMAT,
        Some("reads=134 bytes=7143 fuel=68 sqlite_records=117 sqlite_bytes=7371"),
    );
}

#[test]
fn cold_bound_object_map_profile52_at_two_scales() {
    cold_bound_object_map_at_two_scales(
        NAMED_ASYNC_FUNCTIONS_FORMAT,
        Some("reads=134 bytes=7143 fuel=68 sqlite_records=117 sqlite_bytes=7371"),
    );
}

fn verify_committed_marker(
    path: &Path,
    value: ObjectId,
    marker: u32,
) -> (
    pigiron::sqlite::InventoryWork,
    pigiron::sqlite::InventoryWork,
) {
    use pigiron::{
        heap::projection::{
            targets::{ProjectionObligation, ProjectionObligationRole, ProjectionObligationStatus},
            ProjectionEdge,
        },
        sqlite::{
            projection::{verify_point, ProjectionCoverageGap, ProjectionVerificationProgress},
            InventoryBudget, InventoryPointProgress,
        },
    };
    let store = SqliteStore::open(path).unwrap();
    let head = store.snapshot().unwrap().unwrap();
    let key = PointKey {
        space: Space::Heap,
        key: [
            &[2][..],
            &value.to_bytes(),
            &units("marker")
                .into_iter()
                .flat_map(u16::to_be_bytes)
                .collect::<Vec<_>>(),
        ]
        .concat(),
    };
    let budget = InventoryBudget {
        record_operations: 64,
        logical_bytes: 128 * 1024,
    };
    let point = store.read_committed_point(&head, &key, budget);
    let InventoryPointProgress::Point(bytes) = point.progress.unwrap() else {
        panic!("selected marker missing")
    };
    assert_eq!(
        decode_value(&bytes).unwrap(),
        Value::Number(f64::from(marker))
    );
    let step = verify_point(&store, &head, &key, budget);
    let ProjectionVerificationProgress::Point {
        outcomes,
        coverage_gaps,
        ..
    } = step.progress.unwrap()
    else {
        panic!("selected marker verification deferred")
    };
    assert_eq!(
        outcomes,
        vec![(
            ProjectionObligation {
                role: ProjectionObligationRole::DescriptorOwner,
                target: ProjectionEdge::Object(value)
            },
            ProjectionObligationStatus::HeaderPresent
        )]
    );
    assert_eq!(coverage_gaps, vec![ProjectionCoverageGap::OwnKeyIndex]);
    for work in [point.work, step.work] {
        assert_eq!(work.fullscan_steps, 0);
        assert_eq!(work.sorts, 0);
        assert_eq!(work.autoindex_rows, 0);
    }
    (point.work, step.work)
}

fn cold_bound_object_map_at_two_scales(format: &str, expected_counts: Option<&str>) {
    let mut marker_baseline = None;
    let mut schema_baseline = None;
    let mut counts_baseline = expected_counts.map(str::to_owned);
    for size in [1_024, 1_000_000] {
        let fixture = Fixture::new();
        fixture.profile_child("seed-objects", size, 0, "seed", format);
        let checkpoint_bytes = fs::metadata(fixture.0.join("vat.sqlite")).unwrap().len();
        let (value, marker) = fixture.expected(size / 2);
        let result = fixture.profile_child("bound-object-hit", size, 0, "found", format);
        check_output(&result, &marker.to_le_bytes());
        if matches!(
            format,
            STRING_FROM_CODE_POINT_FORMAT | ARRAY_PROTOTYPE_TO_STRING_FORMAT
        ) {
            let (point, verification) =
                verify_committed_marker(&fixture.0.join("vat.sqlite"), value, marker);
            println!("profile {format} offline marker point entries={size} {point:?}");
            println!(
                "profile {format} offline marker verification entries={size} {verification:?}"
            );
            if let Some(previous) = marker_baseline {
                assert_eq!(
                    (point, verification),
                    previous,
                    "selected marker checks at {size}"
                );
            }
            marker_baseline = Some((point, verification));
        }
        assert_eq!(
            result
                .lines()
                .find_map(|line| line.strip_prefix("identity ")),
            Some(hex(&value.to_bytes()).as_str()),
        );
        let counts = result
            .lines()
            .find_map(|line| line.strip_prefix("bound object wake "))
            .unwrap();
        if let Some(previous) = &counts_baseline {
            assert_eq!(
                counts, previous,
                "bounded logical and SQLite wake work at {size}"
            );
        }
        counts_baseline = Some(counts.to_owned());
        let schema = result
            .lines()
            .find_map(|line| line.strip_prefix("adapter publish RegExp schema "))
            .unwrap();
        if let Some(previous) = &schema_baseline {
            assert_eq!(schema, previous, "fixed schema-catalog work at {size}");
        }
        schema_baseline = Some(schema.to_owned());
        println!(
            "profile {format} bound Map.get at {size}: {counts}; checkpoint_bytes={checkpoint_bytes}; {schema}"
        );
        if matches!(
            format,
            BIGINT_OBJECTS_FORMAT
                | BIGINT_COMPARISONS_FORMAT
                | BIGINT_OPERATORS_FORMAT
                | OBJECT_DESCRIPTORS_FORMAT
                | JSON_FORMAT
                | PROXY_FORMAT
                | OBJECT_ENUMERATION_FORMAT
                | REGEXP_MODIFIERS_FORMAT
                | ARRAY_SEARCH_FORMAT
                | NUMERIC_GLOBALS_FORMAT
                | WEAK_COLLECTIONS_FORMAT
        ) {
            let adapter = result
                .lines()
                .find_map(|line| line.strip_prefix("adapter publish released syscall "))
                .unwrap();
            println!("profile {format} bound Map.get SQLite work entries={size} {adapter}");
        }
    }
}

#[test]
fn cold_guest_map_profile6_object_identity_at_large_scale() {
    cold_profile_object_identity(ITERATORS_FORMAT, 1_000_000);
}

#[test]
fn cold_guest_map_profile7_object_identity_at_large_scale() {
    let size = 1_000_000;
    let fixture = cold_profile_object_identity(MAP_ITERATION_FORMAT, size);
    let mut measurements = Vec::new();
    for (name, _, has_successor) in KEY_HISTORIES {
        fixture.profile_child(
            &format!("prepare-{name}"),
            size,
            0,
            &format!("prepared-{name}"),
            MAP_ITERATION_FORMAT,
        );
        let result = fixture.profile_child(
            &format!("step-{name}"),
            size,
            0,
            &format!("stepped-{name}"),
            MAP_ITERATION_FORMAT,
        );
        check_output(&result, &[u8::from(has_successor)]);
        let fuel = result
            .lines()
            .find_map(|line| line.strip_prefix("fuel "))
            .unwrap()
            .parse::<u64>()
            .unwrap();
        measurements.push(fuel);
    }
    assert_eq!(
        measurements[0], measurements[1],
        "dense versus sparse successor"
    );
    assert_eq!(
        measurements[2], measurements[3],
        "ordinary versus sparse exhaustion"
    );
}

fn cold_profile_object_identity(format: &str, size: u32) -> Fixture {
    let fixture = Fixture::new();
    fixture.profile_child("seed-objects", size, 0, "seed", format);
    fixture.profile_child("size", size, 0, "size", format);
    let (_, marker) = fixture.expected(size / 2);
    check_output(
        &fixture.profile_child("object-hit", size, 0, "same", format),
        &marker.to_le_bytes(),
    );
    check_output(
        &fixture.profile_child("fresh-object-miss", size, 0, "different", format),
        &[0],
    );
    fixture
}

fn key_history_child(store: &SqliteStore, before: Head, mode: &str, revision: &str) {
    let mut group = store.begin(Some(&before.revision)).unwrap();
    let global = compartment_global(&mut group, COMPARTMENT)
        .unwrap()
        .unwrap();
    if let Some(name) = mode.strip_prefix("prepare-") {
        let mut heap = Heap::for_initialization(&mut group);
        let map = heap.get_property(global, &units(name)).unwrap();
        heap.set_property(global, &units("active"), &map).unwrap();
        assert!(matches!(
            run_delivery(&mut group, COMPARTMENT, PREPARE_KEYS, 20_000).unwrap(),
            DeliveryProgress::Quiescent { .. }
        ));
        assert!(matches!(
            group.commit(next(revision, MAP_ITERATION_FORMAT), &[]),
            Publication::Committed(_)
        ));
        return;
    }

    let name = mode.strip_prefix("step-").unwrap();
    let expected = KEY_HISTORIES
        .iter()
        .find(|(label, _, _)| *label == name)
        .unwrap()
        .2;
    let mut heap = Heap::for_initialization(&mut group);
    let map = object(heap.get_property(global, &units("active")).unwrap());
    let iterator = object(heap.get_property(global, &units("step")).unwrap());
    let mut trace = Trace {
        phase: "keys-step",
        format: MAP_ITERATION_FORMAT,
        map: Some(map),
        global: Some(global),
        iterator: Some(iterator),
        ..Trace::default()
    };
    let mut group = Observed {
        group,
        trace: &mut trace,
    };
    let DeliveryProgress::Quiescent { fuel } =
        run_delivery(&mut group, COMPARTMENT, STEP_KEYS, 20_000).unwrap()
    else {
        panic!("keys step did not finish");
    };
    assert_eq!(fuel.schedule, "pigiron-script-work-7");
    assert!(matches!(
        group.commit(next(revision, MAP_ITERATION_FORMAT), &[]),
        Publication::Committed(_)
    ));
    let after = store.snapshot().unwrap().unwrap();
    assert_eq!(
        after.frontier.parse::<u64>().unwrap(),
        before.frontier.parse::<u64>().unwrap() + 1
    );
    let batch = store.batch(&after, revision).unwrap().unwrap();
    assert_eq!(batch.len(), 1);
    assert_eq!(batch[0].tag, OUTPUT_TAG);
    assert_eq!(batch[0].payload, [u8::from(expected)]);
    assert!(
        (1..=31).contains(&trace.count("mask").attempts),
        "{:?}",
        trace.classes
    );
    assert_eq!(trace.count("order").attempts, u64::from(expected));
    assert_eq!(trace.count("entry").attempts, 0);
    assert_eq!(trace.count("retained").attempts, 0, "{:?}", trace.events);
    assert_eq!(trace.count("map").attempts, 1);
    for (class, count) in &trace.classes {
        assert!(
            !matches!(*class, "map" | "order" | "entry" | "mask") || count.writes == 0,
            "{class}: {count:?}"
        );
    }
    let work = store.work();
    assert_eq!(work.fullscan_steps, 0, "{work:?}");
    println!(
        "keys {name}, engine classes {:?}; adapter counters {work:?}",
        trace.classes
    );
    println!("fuel {}", fuel.consumed);
    println!("payload {}", hex(&batch[0].payload));
}

#[derive(Clone, Copy, Debug, Default)]
struct Counts {
    attempts: u64,
    found: u64,
    bytes: u64,
    writes: u64,
    write_bytes: u64,
}

impl Counts {
    fn read(&mut self, key: &PointKey, result: Option<&[u8]>) {
        self.attempts += 1;
        self.found += u64::from(result.is_some());
        self.bytes += (key.key.len() + result.map_or(0, <[u8]>::len)) as u64;
    }

    fn write(&mut self, key: &PointKey, bytes: usize) {
        self.writes += 1;
        self.write_bytes += (key.key.len() + bytes) as u64;
    }
}

#[derive(Default)]
struct Trace {
    phase: &'static str,
    format: &'static str,
    map: Option<ObjectId>,
    global: Option<ObjectId>,
    iterator: Option<ObjectId>,
    endowment: Option<ObjectId>,
    bound: Option<ObjectId>,
    lookup_key: Option<ObjectId>,
    objects: std::collections::BTreeSet<ObjectId>,
    classes: std::collections::BTreeMap<&'static str, Counts>,
    events: Vec<String>,
    selected: Option<ObjectId>,
    update: Option<UpdateTrace>,
    rollback_finish: bool,
    unrelated_body_reads: u64,
    marker_reads: u64,
}

impl Trace {
    fn class(&self, key: &PointKey) -> &'static str {
        match (key.space, key.key.first()) {
            (Space::Root, _) if key.key == b"heap:serialized-map-control" => "giant-record",
            (Space::Root, _) => "root",
            (Space::Code, _) => "code",
            (Space::Execution, _) => "execution",
            (Space::Allocation, _) => "allocation",
            (Space::Heap, Some(3)) => "entry",
            (Space::Heap, Some(4)) => "order",
            (Space::Heap, Some(5)) => "output-page",
            (Space::Heap, Some(0x12)) => "mask",
            (Space::Heap, Some(0x13)) => "cursor",
            (Space::Heap, Some(1 | 2 | 7..=13 | 22)) => {
                let id = identity_in(key);
                if Some(id) == self.global {
                    "global"
                } else if Some(id) == self.map {
                    "map"
                } else if Some(id) == self.iterator {
                    "iterator"
                } else if Some(id) == self.endowment {
                    "endowment"
                } else if Some(id) == self.bound {
                    "bound"
                } else if Some(id) == self.lookup_key {
                    "lookup-key"
                } else if self.objects.contains(&id) {
                    "created"
                } else {
                    "retained"
                }
            }
            (Space::Heap, _) => panic!("unexpected heap record {key:?}"),
        }
    }

    fn add_event(&mut self, operation: &str, class: &str, key: &PointKey, bytes: usize) {
        if self.events.len() < 256 {
            self.events.push(format!(
                "engine {} {operation} {class} {:?}:{} {bytes}",
                self.phase,
                key.space,
                hex(&key.key)
            ));
        }
    }

    fn record_header_probe(&mut self, key: &PointKey, body: &[u8]) {
        // Successor dispatch examines the kind of a known identity before deciding
        // which internal method to enter. Charge even a refused header copy.
        if self.class(key) == "retained" && self.selected != Some(identity_in(key)) {
            self.unrelated_body_reads += 1;
        }
        self.classes
            .entry("header-probe")
            .or_default()
            .read(key, Some(body));
        self.add_event("probe", "header-probe", key, body.len());
    }

    fn record_read(&mut self, key: &PointKey, result: Option<&[u8]>) {
        if matches!(
            self.format,
            REFLECT_CALL_FORMAT
                | ARGUMENTS_OBJECT_FORMAT
                | PUBLIC_CLASS_ELEMENTS_FORMAT
                | PRIVATE_CLASS_ELEMENTS_FORMAT
                | OPTIONAL_CHAINS_AND_LOGICAL_ASSIGNMENT_FORMAT
                | ASYNC_ITERATION_FORMAT
                | ASYNC_GENERATORS_FORMAT
                | ASSIGNMENT_PATTERNS_FORMAT
                | REGEXP_FORMAT
                | REGEXP_LOOKAHEAD_FORMAT
                | BIGINT_ARITHMETIC_FORMAT
                | NAMED_ASYNC_FUNCTIONS_FORMAT
                | STRING_FROM_CODE_POINT_FORMAT
                | ARRAY_PROTOTYPE_TO_STRING_FORMAT
                | BIGINT_OBJECTS_FORMAT
                | BIGINT_COMPARISONS_FORMAT
                | BIGINT_OPERATORS_FORMAT
                | OBJECT_DESCRIPTORS_FORMAT
                | JSON_FORMAT
                | PROXY_FORMAT
                | OBJECT_ENUMERATION_FORMAT
                | REGEXP_MODIFIERS_FORMAT
                | ARRAY_SEARCH_FORMAT
                | NUMERIC_GLOBALS_FORMAT
                | WEAK_COLLECTIONS_FORMAT
        ) && key.space == Space::Root
            && key.key.starts_with(b"script-global/")
        {
            if let Some(record) = result {
                self.global = Some(ObjectId::from_bytes(record.try_into().unwrap()));
            }
        }
        let class = self.class(key);
        if class == "global"
            && key.key[0] == 2
            && key.key[9..]
                .iter()
                .copied()
                .eq("emitMarker".encode_utf16().flat_map(u16::to_be_bytes))
        {
            if let Some(Value::Native(Native::ByteOut {
                identity,
                tag: OUTPUT_TAG,
            })) = result.map(|record| decode_value(record).unwrap())
            {
                self.endowment = Some(identity);
            }
        }
        if class == "entry" && self.phase != "control" {
            assert_eq!(Some(identity_in(key)), self.map);
            let prefix_bytes = if matches!(
                self.format,
                MAP_ITERATION_FORMAT
                    | REFLECT_CALL_FORMAT
                    | ARGUMENTS_OBJECT_FORMAT
                    | PUBLIC_CLASS_ELEMENTS_FORMAT
                    | PRIVATE_CLASS_ELEMENTS_FORMAT
                    | OPTIONAL_CHAINS_AND_LOGICAL_ASSIGNMENT_FORMAT
                    | ASYNC_ITERATION_FORMAT
                    | ASYNC_GENERATORS_FORMAT
                    | ASSIGNMENT_PATTERNS_FORMAT
                    | REGEXP_FORMAT
                    | REGEXP_LOOKAHEAD_FORMAT
                    | BIGINT_ARITHMETIC_FORMAT
                    | NAMED_ASYNC_FUNCTIONS_FORMAT
                    | STRING_FROM_CODE_POINT_FORMAT
                    | ARRAY_PROTOTYPE_TO_STRING_FORMAT
                    | BIGINT_OBJECTS_FORMAT
                    | BIGINT_COMPARISONS_FORMAT
                    | BIGINT_OPERATORS_FORMAT
                    | OBJECT_DESCRIPTORS_FORMAT
                    | JSON_FORMAT
                    | PROXY_FORMAT
                    | OBJECT_ENUMERATION_FORMAT
                    | REGEXP_MODIFIERS_FORMAT
                    | ARRAY_SEARCH_FORMAT
                    | NUMERIC_GLOBALS_FORMAT
                    | WEAK_COLLECTIONS_FORMAT
            ) {
                17
            } else {
                9
            };
            assert_eq!(
                key.key.len(),
                prefix_bytes + 9,
                "map prefix, identity, optional generation, and fixed key"
            );
            if let Some(id) = self.lookup_key {
                assert_eq!(key.key.last_chunk::<8>(), Some(&id.to_bytes()));
            }
            if let Some(entry) = result {
                assert_eq!(entry.len(), 17, "ordinal and object reference");
                self.selected = Some(object(decode_value(&entry[8..]).unwrap()));
                if let Some(update) = &mut self.update {
                    assert!(
                        update.entry_reads.len() < 2,
                        "extra Map entry read: {key:?}"
                    );
                    update.entry_reads.push((key.clone(), entry.to_vec()));
                }
            }
        }
        if class == "retained" {
            let id = identity_in(key);
            let allowed = self.update.as_ref().map(|update| update.replacement);
            if Some(id) != allowed.or(self.selected) {
                self.unrelated_body_reads += 1;
            } else if key.key[0] == 2 {
                assert_eq!(*key, property_key(id, "marker"));
                assert_eq!(result.unwrap().len(), 9, "Number field record");
                self.marker_reads += 1;
            } else {
                assert_eq!(result, Some([1].as_slice()), "ordinary body kind");
            }
        }
        self.classes.entry(class).or_default().read(key, result);
        self.add_event("read", class, key, result.map_or(0, <[u8]>::len));
    }

    fn count(&self, class: &str) -> Counts {
        self.classes.get(class).copied().unwrap_or_default()
    }
}

struct UpdateTrace {
    replacement: ObjectId,
    entry_reads: Vec<(PointKey, Vec<u8>)>,
    entry_writes: Vec<Change>,
    dirty: BTreeSet<PointKey>,
}

fn identity_in(key: &PointKey) -> ObjectId {
    ObjectId::from_bytes(key.key[1..9].try_into().unwrap())
}

struct Observed<'a, G> {
    group: G,
    trace: &'a mut Trace,
}

impl<G: StoreGroup> Observed<'_, G> {
    fn changes(&mut self, changes: &[Change]) {
        for change in changes {
            let (key, bytes) = match change {
                Change::Put(key, value) => {
                    if key.space == Space::Allocation && key.key == b"object" {
                        self.trace
                            .objects
                            .insert(ObjectId::from_bytes(value.as_slice().try_into().unwrap()));
                    }
                    (key, value.len())
                }
                Change::Delete(key) => (key, 0),
            };
            let class = self.trace.class(key);
            if let Some(update) = &mut self.trace.update {
                update.dirty.insert(key.clone());
                if class == "entry" {
                    assert!(
                        update.entry_writes.is_empty(),
                        "extra Map entry write: {key:?}"
                    );
                    update.entry_writes.push(change.clone());
                }
            }
            assert!(
                class != "retained",
                "modified an existing value body: {key:?}"
            );
            self.trace
                .classes
                .entry(class)
                .or_default()
                .write(key, bytes);
            self.trace.add_event("write", class, key, bytes);
        }
    }
}

impl<G: StoreGroup> StoreGroup for Observed<'_, G> {
    fn stage_group(&mut self, changes: &[Change]) -> Result<(), StoreError> {
        self.changes(changes);
        self.group.stage_group(changes)
    }

    fn checkpoint_format(&self) -> &str {
        self.group.checkpoint_format()
    }

    fn fail_group(&mut self) {
        self.group.fail_group();
    }

    fn begin_delivery(&mut self) -> Result<(), StoreError> {
        self.group.begin_delivery()
    }

    fn stage(&mut self, changes: &[Change], outputs: &[Output]) -> Result<(), StoreError> {
        self.changes(changes);
        for output in outputs {
            self.trace.events.push(format!(
                "engine {} stage output tag={} bytes={}",
                self.trace.phase,
                output.tag,
                output.payload.len(),
            ));
        }
        self.group.stage(changes, outputs)
    }

    fn read(&mut self, keys: &[PointKey]) -> Result<Vec<Option<Vec<u8>>>, StoreError> {
        let results = self.group.read(keys)?;
        for (key, result) in keys.iter().zip(&results) {
            self.trace.record_read(key, result.as_deref());
        }
        Ok(results)
    }

    fn read_bounded(
        &mut self,
        key: &PointKey,
        max_bytes: usize,
    ) -> Result<Option<Vec<u8>>, StoreError> {
        let result = self.group.read_bounded(key, max_bytes)?;
        self.trace.record_read(key, result.as_deref());
        Ok(result)
    }

    fn read_bounded_with(
        &mut self,
        key: &PointKey,
        max_bytes: usize,
        approve: &mut dyn FnMut(&[u8]) -> bool,
    ) -> Result<PrecopyRead, StoreError> {
        // Charge the borrowed bytes even if the VM refuses the copy.
        let result = self.group.read_bounded_with(key, max_bytes, &mut |body| {
            let approved = approve(body);
            if !approved
                && matches!(
                    self.trace.format,
                    PROXY_FORMAT
                        | OBJECT_ENUMERATION_FORMAT
                        | REGEXP_MODIFIERS_FORMAT
                        | ARRAY_SEARCH_FORMAT
                        | NUMERIC_GLOBALS_FORMAT
                        | WEAK_COLLECTIONS_FORMAT
                )
                && key.space == Space::Heap
                && key.key.first() == Some(&1)
            {
                self.trace.record_header_probe(key, body);
            } else {
                self.trace.record_read(key, Some(body));
            }
            approved
        })?;
        if matches!(result, PrecopyRead::Missing) {
            self.trace.record_read(key, None);
        }
        Ok(result)
    }

    fn finish_delivery(&mut self) -> Result<(), StoreError> {
        if self.trace.rollback_finish {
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

fn collection_within_budget(trace: &Trace, size: u32, searches: u64) -> bool {
    let entry = trace.count("entry");
    let map = trace.count("map");
    let collection_limit = (if size == 1024 { 48 } else { 84 }) * PAGE_BYTES;
    entry.attempts == searches
        && entry.writes == 0
        && trace.count("order").attempts == 0
        && trace.count("order").writes == 0
        && trace.count("mask").attempts == 0
        && trace.count("mask").writes == 0
        && map.writes == 0
        && map.attempts <= if trace.format == "1" { 4 } else { 8 }
        && entry.bytes + map.bytes + trace.count("giant-record").bytes <= collection_limit
        && trace.unrelated_body_reads == 0
}

fn check_accounting(trace: &Trace, size: u32, search: bool, hit: bool) {
    assert!(
        collection_within_budget(trace, size, u64::from(search)),
        "{:?}, {:?}",
        trace.classes,
        trace.events
    );
    let entry = trace.count("entry");
    assert_eq!(entry.found, u64::from(search && hit));
    assert_eq!(trace.unrelated_body_reads, 0, "{:?}", trace.events);
    let retained = trace.count("retained");
    assert_eq!(retained.writes, 0);
    if hit {
        // The kind record and marker property belong to one identity. Charge
        // repeated checks and reads of that field separately.
        assert!(retained.found >= 1 && retained.found <= 4);
        assert!((1..=2).contains(&trace.marker_reads));
    } else {
        assert_eq!(retained.attempts, 0);
    }
    // Fixed slice limits, independent of the size of the collection.
    for (class, reads, bytes, writes, write_bytes) in [
        ("root", 8, 4096, 0, 0),
        ("code", 2, 16_384, 0, 0),
        ("execution", 32, 4096, 8, 4096),
        ("allocation", 12, 4096, 12, 4096),
        ("global", 40, 4096, 2, 1024),
        ("endowment", 4, 256, 0, 0),
        ("retained", 4, 256, 0, 0),
        // Measured separately on the 1,024-entry control so the retained-body limit stays fixed.
        ("header-probe", 25, 283, 0, 0),
        (
            "created",
            if trace.format == "1" { 48 } else { 64 },
            8192,
            24,
            4096,
        ),
        ("output-page", 24, 98_688, 12, 49_344),
    ] {
        let count = trace.count(class);
        assert!(
            count.attempts <= reads
                && count.bytes <= bytes
                && count.writes <= writes
                && count.write_bytes <= write_bytes,
            "{class}: {count:?}"
        );
    }
    for event in &trace.events {
        println!("{event}");
    }
    println!("engine classes {:?}", trace.classes);
}

fn update_child(
    store: &SqliteStore,
    before: Head,
    path: &Path,
    size: u32,
    revision: &str,
    warm: bool,
) {
    let (original, _) = expected_at(path, size / 2);
    let (replacement, marker) = expected_at(path, size / 2 + 1);
    let mut raw = store.begin(Some(&before.revision)).unwrap();
    let global = compartment_global(&mut raw, COMPARTMENT).unwrap().unwrap();
    let map = object(
        Heap::for_initialization(&mut raw)
            .get_property(global, &units("items"))
            .unwrap(),
    );
    let new_trace = || Trace {
        phase: "execute",
        format: "1",
        global: Some(global),
        map: Some(map),
        update: Some(UpdateTrace {
            replacement,
            entry_reads: Vec::new(),
            entry_writes: Vec::new(),
            dirty: BTreeSet::new(),
        }),
        ..Trace::default()
    };
    let mut trace = new_trace();
    let mut group = Observed {
        group: raw,
        trace: &mut trace,
    };
    let mut baseline = Default::default();
    let mut warm_fuel = None;
    if warm {
        // Roll back the first successful delivery on the same connection so
        // the writer pager is warm and the measured update starts from the
        // same durable input. The rolled-back output must not be published.
        group.trace.rollback_finish = true;
        let DeliveryProgress::Quiescent { fuel } =
            run_delivery(&mut group, COMPARTMENT, UPDATE_ENTRY, 20_000).unwrap()
        else {
            panic!("warmup did not quiesce");
        };
        warm_fuel = Some(fuel.consumed);
        assert_eq!(group.trace.count("entry").writes, 1);
        let mut heap = Heap::for_initialization(&mut group.group);
        assert_eq!(
            object(heap.map_get(map, &Value::Number(f64::from(size))).unwrap()),
            original
        );
        *group.trace = new_trace();
        baseline = store.work();
    }

    println!("adapter execute start");
    let DeliveryProgress::Quiescent { fuel } =
        run_delivery(&mut group, COMPARTMENT, UPDATE_ENTRY, 20_000).unwrap()
    else {
        panic!("Map.set did not quiesce");
    };
    if let Some(warm_fuel) = warm_fuel {
        assert_eq!(fuel.consumed, warm_fuel);
    }
    println!("adapter execute {:?}", store.work());

    // The public revision, entry and outputs remain unchanged before release.
    println!("adapter publish before release");
    let update = group.trace.update.as_ref().unwrap();
    let [(key, old), (lookup, new)] = update.entry_reads.as_slice() else {
        panic!("expected existing entry read and confirming lookup");
    };
    assert_eq!(key, lookup);
    assert_eq!(object(decode_value(&old[8..]).unwrap()), original);
    assert_eq!(object(decode_value(&new[8..]).unwrap()), replacement);
    assert_eq!(
        old[..8],
        new[..8],
        "existing ordinal must survive replacement"
    );
    assert_eq!(update.entry_writes, [Change::Put(key.clone(), new.clone())]);
    assert_eq!(
        store.read(&before, std::slice::from_ref(key)).unwrap(),
        [Some(old.clone())]
    );
    assert_eq!(store.snapshot().unwrap().unwrap(), before);
    assert!(store.batch(&before, revision).unwrap().is_none());

    group.trace.phase = "publish";
    assert!(matches!(
        group.commit(next(revision, "1"), &[]),
        Publication::Committed(_)
    ));
    let after = store.snapshot().unwrap().unwrap();
    assert_eq!(after.revision, revision);
    assert_eq!(
        after.frontier.parse::<u64>().unwrap(),
        before.frontier.parse::<u64>().unwrap() + 1
    );
    let batch = store.batch(&after, revision).unwrap().unwrap();
    assert_eq!(batch.len(), 1);
    assert_eq!(batch[0].tag, OUTPUT_TAG);
    assert_eq!(batch[0].ordinal, 0);
    assert_eq!(batch[0].revision, revision);
    assert_eq!(batch[0].payload, marker.to_le_bytes());
    let work = store.work();
    println!("adapter publish released syscall {work:?}");

    let update = trace.update.as_ref().unwrap();
    let entry = trace.count("entry");
    assert_eq!((entry.attempts, entry.found, entry.writes), (2, 2, 1));
    for class in ["order", "mask", "giant-record"] {
        let count = trace.count(class);
        assert_eq!((count.attempts, count.writes), (0, 0), "{class}");
    }
    for class in ["map", "global", "retained", "root", "code"] {
        assert_eq!(trace.count(class).writes, 0, "{class}");
    }
    assert_eq!(trace.unrelated_body_reads, 0, "{:?}", trace.events);
    assert!((1..=2).contains(&trace.marker_reads));
    assert!(trace.count("retained").attempts <= 4);
    assert!(trace.count("map").attempts <= 8);
    assert!(update.dirty.len() <= 32, "{:?}", update.dirty);
    // Charge across classes so disguising a packed Map as an unrelated
    // bookkeeping value would still exhaust the fixed transfer budget.
    let logical_read_bytes: u64 = trace.classes.values().map(|count| count.bytes).sum();
    assert!(logical_read_bytes <= 10 * 1024, "{:?}", trace.classes);
    assert_eq!(work.fullscan_steps - baseline.fullscan_steps, 0, "{work:?}");
    assert!(work.vm_steps - baseline.vm_steps <= 16_384, "{work:?}");
    assert!(work.read_records - baseline.read_records <= 512, "{work:?}");
    assert!(work.read_bytes - baseline.read_bytes <= 262_144, "{work:?}");
    assert!(
        work.written_records - baseline.written_records <= 256,
        "{work:?}"
    );
    assert!(
        work.written_bytes - baseline.written_bytes <= 131_072,
        "{work:?}"
    );
    println!(
        "map update logical fuel={} dirty={} classes={:?}",
        fuel.consumed,
        update.dirty.len(),
        trace.classes,
    );
    for event in &trace.events {
        println!("{event}");
    }
    println!("payload {}", hex(&batch[0].payload));
}

fn bound_object_child(store: &SqliteStore, before: Head, size: u32, revision: &str) {
    let (format, profile) = match before.format_version.as_str() {
        REFLECT_CALL_FORMAT => (REFLECT_CALL_FORMAT, ScriptProfile::ReflectCall),
        ARGUMENTS_OBJECT_FORMAT => (ARGUMENTS_OBJECT_FORMAT, ScriptProfile::ArgumentsObject),
        PUBLIC_CLASS_ELEMENTS_FORMAT => (
            PUBLIC_CLASS_ELEMENTS_FORMAT,
            ScriptProfile::PublicClassElements,
        ),
        PRIVATE_CLASS_ELEMENTS_FORMAT => (
            PRIVATE_CLASS_ELEMENTS_FORMAT,
            ScriptProfile::PrivateClassElements,
        ),
        OPTIONAL_CHAINS_AND_LOGICAL_ASSIGNMENT_FORMAT => (
            OPTIONAL_CHAINS_AND_LOGICAL_ASSIGNMENT_FORMAT,
            ScriptProfile::OptionalChainsAndLogicalAssignment,
        ),
        ASYNC_ITERATION_FORMAT => (ASYNC_ITERATION_FORMAT, ScriptProfile::AsyncIteration),
        ASYNC_GENERATORS_FORMAT => (ASYNC_GENERATORS_FORMAT, ScriptProfile::AsyncGenerators),
        ASSIGNMENT_PATTERNS_FORMAT => (
            ASSIGNMENT_PATTERNS_FORMAT,
            ScriptProfile::AssignmentPatterns,
        ),
        REGEXP_FORMAT => (REGEXP_FORMAT, ScriptProfile::RegExp43),
        REGEXP_LOOKAHEAD_FORMAT => (REGEXP_LOOKAHEAD_FORMAT, ScriptProfile::RegExpLookahead44),
        BIGINT_ARITHMETIC_FORMAT => (BIGINT_ARITHMETIC_FORMAT, ScriptProfile::BigIntArithmetic47),
        NAMED_ASYNC_FUNCTIONS_FORMAT => (
            NAMED_ASYNC_FUNCTIONS_FORMAT,
            ScriptProfile::NamedAsyncFunctions52,
        ),
        STRING_FROM_CODE_POINT_FORMAT => (
            STRING_FROM_CODE_POINT_FORMAT,
            ScriptProfile::StringFromCodePoint55,
        ),
        ARRAY_PROTOTYPE_TO_STRING_FORMAT => (
            ARRAY_PROTOTYPE_TO_STRING_FORMAT,
            ScriptProfile::ArrayPrototypeToString56,
        ),
        BIGINT_OBJECTS_FORMAT => (BIGINT_OBJECTS_FORMAT, ScriptProfile::BigIntObjects57),
        BIGINT_COMPARISONS_FORMAT => (
            BIGINT_COMPARISONS_FORMAT,
            ScriptProfile::BigIntComparisons58,
        ),
        BIGINT_OPERATORS_FORMAT => (BIGINT_OPERATORS_FORMAT, ScriptProfile::BigIntOperators59),
        OBJECT_DESCRIPTORS_FORMAT => (
            OBJECT_DESCRIPTORS_FORMAT,
            ScriptProfile::ObjectDescriptors60,
        ),
        JSON_FORMAT => (JSON_FORMAT, ScriptProfile::Json61),
        PROXY_FORMAT => (PROXY_FORMAT, ScriptProfile::Proxy62),
        OBJECT_ENUMERATION_FORMAT => (
            OBJECT_ENUMERATION_FORMAT,
            ScriptProfile::ObjectEnumeration63,
        ),
        REGEXP_MODIFIERS_FORMAT => (REGEXP_MODIFIERS_FORMAT, ScriptProfile::RegExpModifiers64),
        ARRAY_SEARCH_FORMAT => (ARRAY_SEARCH_FORMAT, ScriptProfile::ArraySearch65),
        NUMERIC_GLOBALS_FORMAT => (NUMERIC_GLOBALS_FORMAT, ScriptProfile::NumericGlobals66),
        WEAK_COLLECTIONS_FORMAT => (WEAK_COLLECTIONS_FORMAT, ScriptProfile::WeakCollections67),
        format => panic!("unrecognized bound object fixture format {format}"),
    };
    let mut trace = Trace {
        phase: "discover",
        format,
        ..Trace::default()
    };
    let mut group = Observed {
        group: store.begin(Some(&before.revision)).unwrap(),
        trace: &mut trace,
    };
    let global = compartment_global(&mut group, COMPARTMENT)
        .unwrap()
        .unwrap();
    group.trace.global = Some(global);
    let mut heap = Heap::for_initialization(&mut group);
    let map = object(heap.get_property(global, &units("items")).unwrap());
    let bound = object(heap.get_property(global, &units("pick")).unwrap());
    let key = object(heap.get_property(global, &units("input")).unwrap());
    group.trace.map = Some(map);
    group.trace.bound = Some(bound);
    group.trace.lookup_key = Some(key);
    group.trace.phase = "execute";

    let DeliveryProgress::Quiescent { fuel } =
        run_delivery(&mut group, COMPARTMENT, BOUND_LOOKUP, 20_000).unwrap()
    else {
        panic!("saved Map.get did not quiesce")
    };
    assert_eq!(fuel.schedule, profile.schedule());
    assert!(store.batch(&before, revision).unwrap().is_none());
    group.trace.phase = "publish";
    assert!(matches!(
        group.commit(next(revision, format), &[]),
        Publication::Committed(_)
    ));
    let head = store.snapshot().unwrap().unwrap();
    assert_eq!(head.revision, revision);
    assert_eq!(head.format_version, format);
    assert_eq!(
        head.frontier.parse::<u64>().unwrap(),
        before.frontier.parse::<u64>().unwrap() + 1
    );
    let batch = store.batch(&head, revision).unwrap().unwrap();
    assert_eq!(batch.len(), 1);
    assert_eq!(batch[0].tag, OUTPUT_TAG);
    assert_eq!(batch[0].ordinal, 0);
    assert_eq!(batch[0].revision, revision);
    check_accounting(&trace, size, true, true);
    assert!(trace.count("cursor").attempts == 0 && trace.count("cursor").writes == 0);
    for (class, limit) in [("bound", 8), ("lookup-key", 4)] {
        let count = trace.count(class);
        assert!(
            count.attempts <= limit && count.bytes <= 256 && count.writes == 0,
            "{class}: {count:?}"
        );
    }
    let adapter = store.work();
    assert_eq!(adapter.fullscan_steps, 0, "{adapter:?}");
    assert!(adapter.vm_steps <= 16_384, "{adapter:?}");
    assert!(adapter.read_records <= 512 && adapter.read_bytes <= 262_144);
    let logical_reads: u64 = trace.classes.values().map(|count| count.attempts).sum();
    let logical_bytes: u64 = trace.classes.values().map(|count| count.bytes).sum();
    println!(
        "bound object wake reads={logical_reads} bytes={logical_bytes} fuel={} sqlite_records={} sqlite_bytes={}",
        fuel.consumed, adapter.read_records, adapter.read_bytes
    );
    println!("adapter publish released syscall {adapter:?}");
    if matches!(
        format,
        REGEXP_FORMAT
            | REGEXP_LOOKAHEAD_FORMAT
            | BIGINT_ARITHMETIC_FORMAT
            | NAMED_ASYNC_FUNCTIONS_FORMAT
            | STRING_FROM_CODE_POINT_FORMAT
            | ARRAY_PROTOTYPE_TO_STRING_FORMAT
            | BIGINT_OBJECTS_FORMAT
            | BIGINT_COMPARISONS_FORMAT
            | BIGINT_OPERATORS_FORMAT
            | OBJECT_DESCRIPTORS_FORMAT
            | JSON_FORMAT
            | PROXY_FORMAT
            | OBJECT_ENUMERATION_FORMAT
            | REGEXP_MODIFIERS_FORMAT
            | ARRAY_SEARCH_FORMAT
            | NUMERIC_GLOBALS_FORMAT
            | WEAK_COLLECTIONS_FORMAT
    ) {
        println!(
            "adapter publish RegExp schema {:?}",
            store.regexp_schema_work()
        );
    }
    println!("identity {}", hex(&trace.selected.unwrap().to_bytes()));
    println!("payload {}", hex(&batch[0].payload));
}

#[test]
#[ignore = "subprocess entry; run cold_guest_map_at_two_scales or cold_guest_map_object_identity_at_large_scale"]
fn cold_guest_child() {
    let path = PathBuf::from(env::var_os("PIGIRON_VAT_DIR").unwrap());
    let mode = env::var("PIGIRON_VAT_MODE").unwrap();
    let size = env::var("PIGIRON_VAT_COUNT")
        .unwrap()
        .parse::<u32>()
        .unwrap();
    let input = env::var("PIGIRON_VAT_INPUT")
        .unwrap()
        .parse::<u32>()
        .unwrap();
    let revision = env::var("PIGIRON_VAT_REVISION").unwrap();
    let format = env::var("PIGIRON_VAT_FORMAT").unwrap();
    if matches!(mode.as_str(), "seed" | "seed-objects" | "seed-update") {
        seed(
            &path,
            size,
            mode == "seed-objects",
            &format,
            mode == "seed-update",
        );
        return;
    }
    if matches!(mode.as_str(), "leave-wal" | "leave-collection-wal") {
        let connection = rusqlite::Connection::open(path.join("vat.sqlite")).unwrap();
        connection
            .execute_batch(
                "PRAGMA wal_autocheckpoint=0;
             WITH RECURSIVE n(i) AS (VALUES(1) UNION ALL SELECT i + 1 FROM n WHERE i < 128)
             INSERT INTO pigiron_record(space, key, value)
             SELECT 0, CAST('wal-control:' || i AS BLOB), zeroblob(4096) FROM n;",
            )
            .unwrap();
        if mode == "leave-collection-wal" {
            let (space, key, value): (i64, Vec<u8>, Vec<u8>) = connection
                .query_row(
                    "SELECT space, key, value FROM pigiron_collection LIMIT 1",
                    [],
                    |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
                )
                .unwrap();
            let mut changed = value.clone();
            changed[0] ^= 1;
            connection.execute_batch("BEGIN IMMEDIATE").unwrap();
            for body in [&changed, &value] {
                assert_eq!(
                    connection
                        .execute(
                            "UPDATE pigiron_collection SET value=?3 WHERE space=?1 AND key=?2",
                            rusqlite::params![space, key, body],
                        )
                        .unwrap(),
                    1
                );
            }
            connection.execute_batch("COMMIT").unwrap();
        }
        // The committed frames are recovery input. Abrupt exit skips last-close checkpoint.
        std::process::exit(0);
    }
    if mode == "retained-row" {
        let connection = rusqlite::Connection::open(path.join("vat.sqlite")).unwrap();
        let bytes: u64 = connection
            .query_row(
                "WITH RECURSIVE n(i) AS (VALUES(1) UNION ALL SELECT i + 1 FROM n WHERE i < 4096),
             retained(v) AS MATERIALIZED (SELECT zeroblob(128))
             SELECT sum(length(hex(v))) FROM n CROSS JOIN retained",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(bytes, 4096 * 256);
        return;
    }
    let start = std::time::Instant::now();
    println!("adapter open start");
    let store = SqliteStore::open(path.join("vat.sqlite")).unwrap();
    let before = store.snapshot().unwrap().unwrap();
    assert_eq!(before.format_version, format);
    println!("adapter open {:?}", store.work());
    if matches!(
        format.as_str(),
        REGEXP_FORMAT
            | REGEXP_LOOKAHEAD_FORMAT
            | BIGINT_ARITHMETIC_FORMAT
            | NAMED_ASYNC_FUNCTIONS_FORMAT
            | STRING_FROM_CODE_POINT_FORMAT
            | ARRAY_PROTOTYPE_TO_STRING_FORMAT
            | BIGINT_OBJECTS_FORMAT
            | BIGINT_COMPARISONS_FORMAT
            | BIGINT_OPERATORS_FORMAT
            | OBJECT_DESCRIPTORS_FORMAT
            | JSON_FORMAT
            | PROXY_FORMAT
            | OBJECT_ENUMERATION_FORMAT
            | REGEXP_MODIFIERS_FORMAT
            | ARRAY_SEARCH_FORMAT
            | NUMERIC_GLOBALS_FORMAT
            | WEAK_COLLECTIONS_FORMAT
    ) && mode == "bound-object-hit"
    {
        println!(
            "adapter open RegExp schema {:?}",
            store.regexp_schema_work()
        );
    }
    if matches!(mode.as_str(), "update" | "update-warm") {
        update_child(
            &store,
            before,
            &path,
            size,
            &revision,
            mode == "update-warm",
        );
        println!("adapter deferred start");
        drop(store);
        println!("adapter deferred complete");
        return;
    }
    if mode == "bound-hit" {
        let mut group = store.begin(Some(&before.revision)).unwrap();
        let DeliveryProgress::Quiescent { fuel } =
            run_delivery(&mut group, COMPARTMENT, BOUND_LOOKUP, 20_000).unwrap()
        else {
            panic!("saved Map.get did not quiesce")
        };
        assert!(matches!(
            group.commit(next(&revision, &format), &[]),
            Publication::Committed(_)
        ));
        let head = store.snapshot().unwrap().unwrap();
        let batch = store.batch(&head, &revision).unwrap().unwrap();
        assert_eq!(batch.len(), 1);
        assert_eq!(batch[0].tag, OUTPUT_TAG);
        let work = store.work();
        // The same adapter-wide ceilings guard the ordinary guest point lookup below.
        assert_eq!(work.fullscan_steps, 0);
        assert!(
            work.read_records <= 512 && work.read_bytes <= 262_144,
            "{work:?}"
        );
        assert!(work.vm_steps <= 16_384, "{work:?}");
        println!(
            "bound wake {} {} {}",
            work.read_records, work.read_bytes, fuel.consumed
        );
        println!("payload {}", hex(&batch[0].payload));
        return;
    }
    if mode == "bound-object-hit" {
        bound_object_child(&store, before, size, &revision);
        println!("adapter deferred start");
        drop(store);
        println!("adapter deferred complete");
        return;
    }
    if mode.starts_with("prepare-") || mode.starts_with("step-") {
        key_history_child(&store, before, &mode, &revision);
        return;
    }
    let mut trace = Trace {
        phase: "discover",
        format: match format.as_str() {
            "1" => "1",
            ITERATORS_FORMAT => ITERATORS_FORMAT,
            MAP_ITERATION_FORMAT => MAP_ITERATION_FORMAT,
            _ => unreachable!(),
        },
        ..Trace::default()
    };
    let mut group = Observed {
        group: store.begin(Some(&before.revision)).unwrap(),
        trace: &mut trace,
    };
    let global = compartment_global(&mut group, COMPARTMENT)
        .unwrap()
        .unwrap();
    group.trace.global = Some(global);
    let mut heap = Heap::for_initialization(&mut group);
    // Authorize only the durable compartment global before any guest work.
    let map = object(heap.get_property(global, &units("items")).unwrap());
    group.trace.map = Some(map);
    if mode == "size" {
        assert_eq!(
            Heap::for_initialization(&mut group).map_size(map).unwrap(),
            u64::from(size)
        );
        group.discard().unwrap();
        return;
    }
    if mode == "indexed-range" {
        // SQLite's index avoids a full-table scan here, but returning every
        // ordered entry to construct an in-memory table still fails.
        group.discard().unwrap();
        let connection = rusqlite::Connection::open_with_flags(
            path.join("vat.sqlite"),
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
        )
        .unwrap();
        assert_eq!(
            connection
                .pragma_query_value(None, "page_size", |row| row.get::<_, u64>(0))
                .unwrap(),
            PAGE_BYTES
        );
        let mut start = vec![3];
        start.extend(map.to_bytes());
        let mut end = start.clone();
        end.push(255);
        let layout: i64 = connection
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .unwrap();
        let table = match layout {
            0 => "pigiron_record",
            1..=3 => "pigiron_collection",
            _ => unreachable!(),
        };
        let sql =
            format!("SELECT key, value FROM {table} WHERE space = ?1 AND key >= ?2 AND key < ?3");
        let mut statement = connection.prepare(&sql).unwrap();
        let indexed = statement
            .query_map(rusqlite::params![Space::Heap as u8, start, end], |row| {
                Ok((row.get::<_, Vec<u8>>(0)?, row.get::<_, Vec<u8>>(1)?))
            })
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap();
        assert_eq!(indexed.len() as u32, size);
        let entry = trace.classes.entry("entry").or_default();
        entry.attempts = indexed.len() as u64;
        entry.found = entry.attempts;
        entry.bytes = indexed
            .iter()
            .map(|(key, value)| (key.len() + value.len()) as u64)
            .sum();
        assert!(!collection_within_budget(&trace, size, 1));
        println!(
            "rejected indexed range traversal: {} rows, {} bytes, {} VM steps, {} full-scan steps",
            indexed.len(),
            trace.count("entry").bytes,
            statement.get_status(rusqlite::StatementStatus::VmStep),
            statement.get_status(rusqlite::StatementStatus::FullscanStep)
        );
        return;
    }
    if mode == "giant-record" {
        // Alternate serialized representation: one SQLite record with all ordered keys and
        // value payloads. One successful record read is still linear work.
        let expected = fs::read(path.join("expected")).unwrap();
        let mut packed = Vec::with_capacity(size as usize * 12);
        for (index, record) in expected.chunks_exact(12).enumerate() {
            packed.extend((index as u64 * 2).to_be_bytes());
            packed.extend(&record[8..]);
        }
        let key = PointKey {
            space: Space::Root,
            key: b"heap:serialized-map-control".to_vec(),
        };
        group
            .group
            .stage_group(&[Change::Put(key.clone(), packed)])
            .unwrap();
        group.trace.phase = "control";
        let stored = group.read(&[key]).unwrap().pop().unwrap().unwrap();
        // Decode every payload to form the control's alternative in-memory table.
        let mut decoded = Vec::new();
        for record in stored.chunks_exact(12) {
            decoded.push((
                u64::from_be_bytes(record[..8].try_into().unwrap()),
                u32::from_le_bytes(record[8..].try_into().unwrap()),
            ));
        }
        assert_eq!(decoded.len() as u32, size);
        group.trace.unrelated_body_reads += u64::from(size - 1);
        assert_eq!(group.trace.count("giant-record").attempts, 1);
        assert!(!collection_within_budget(group.trace, size, 0));
        group.discard().unwrap();
        println!(
            "rejected giant record: {} decoded payloads; {} returned bytes",
            decoded.len(),
            stored.len()
        );
        return;
    }
    if mode == "repeated-points" {
        group.trace.phase = "control";
        let mut heap = Heap::for_initialization(&mut group);
        for index in 0..size {
            object(
                heap.map_get(map, &Value::Number(f64::from(index * 2)))
                    .unwrap(),
            );
        }
        let count = group.trace.count("entry");
        assert_eq!(count.attempts, u64::from(size));
        assert!(!collection_within_budget(group.trace, size, 1));
        group.discard().unwrap();
        println!(
            "rejected repeated-point traversal: {count:?}; adapter {:?}",
            store.work()
        );
        return;
    }
    let (source, search, hit) = match mode.as_str() {
        "hit" | "object-hit" | "publish-traversal" | "recover-wal" => (LOOKUP, true, true),
        "miss" => (LOOKUP, true, false),
        "pin" => (PIN, true, true),
        "follow-pin" => (FOLLOW_PIN, false, true),
        "fresh-object-miss" => (FRESH_KEY, true, false),
        _ => panic!("unknown mode {mode}"),
    };
    if matches!(
        mode.as_str(),
        "hit" | "miss" | "pin" | "publish-traversal" | "recover-wal"
    ) {
        group.trace.phase = "input";
        Heap::for_initialization(&mut group)
            .set_property(global, &units("input"), &Value::Number(f64::from(input)))
            .unwrap();
    }
    if mode == "follow-pin" {
        let pin = object(
            Heap::for_initialization(&mut group)
                .get_property(global, &units("pin"))
                .unwrap(),
        );
        group.trace.selected = Some(pin);
        println!("pin {}", hex(&pin.to_bytes()));
    }
    group.trace.phase = "execute";
    println!("adapter execute start");
    assert!(matches!(
        run_delivery(&mut group, COMPARTMENT, source, 20_000).unwrap(),
        DeliveryProgress::Quiescent { .. }
    ));
    if mode == "publish-traversal" {
        // Inject the first unrelated body probe of a reachability walk at the
        // checkpoint boundary. Reject immediately even with exactly one Map search.
        group.trace.phase = "publish";
        assert!(collection_within_budget(group.trace, size, 1));
        let (unrelated, _) = expected_at(&path, 1);
        Heap::for_initialization(&mut group)
            .get_property(unrelated, &units("marker"))
            .unwrap();
        assert_eq!(group.trace.count("entry").attempts, 1);
        assert!(group.trace.unrelated_body_reads > 0);
        assert!(!collection_within_budget(group.trace, size, 1));
        let unrelated = group.trace.unrelated_body_reads;
        group.discard().unwrap();
        println!("rejected publication traversal after {unrelated} unrelated body point reads");
        return;
    }
    println!("adapter execute {:?}", store.work());
    println!("adapter publish before release");
    let pin_key = property_key(global, "pin");
    if mode == "pin" {
        assert_eq!(
            store.read(&before, std::slice::from_ref(&pin_key)).unwrap(),
            [None]
        );
    }
    assert_eq!(store.snapshot().unwrap().unwrap(), before);
    assert!(store.batch(&before, &revision).unwrap().is_none());
    group.trace.phase = "publish";
    assert!(matches!(
        group.commit(next(&revision, &format), &[]),
        Publication::Committed(_)
    ));
    let after = store.snapshot().unwrap().unwrap();
    assert_eq!(after.revision, revision);
    assert_eq!(
        after.frontier.parse::<u64>().unwrap(),
        before.frontier.parse::<u64>().unwrap() + 1
    );
    if mode == "pin" {
        let stored = store
            .read(&after, &[pin_key])
            .unwrap()
            .pop()
            .unwrap()
            .unwrap();
        assert_eq!(Some(object(decode_value(&stored).unwrap())), trace.selected);
    }
    let batch = store.batch(&after, &revision).unwrap().unwrap();
    assert_eq!(batch.len(), 1);
    assert_eq!(batch[0].tag, OUTPUT_TAG);
    assert_eq!(batch[0].ordinal, 0);
    assert_eq!(batch[0].revision, revision);
    assert_eq!(batch[0].payload.len(), if hit { 4 } else { 1 });
    println!("adapter publish released syscall {:?}", store.work());
    let work = store.work();
    println!("adapter deferred start");
    drop(store);
    println!("adapter deferred complete");
    check_accounting(&trace, size, search, hit);
    assert_eq!(work.fullscan_steps, 0, "{work:?}");
    assert!(work.vm_steps <= 16_384, "{work:?}");
    assert!(
        work.read_records <= 512 && work.read_bytes <= 262_144,
        "{work:?}"
    );
    assert!(
        work.written_records <= 256 && work.written_bytes <= 131_072,
        "{work:?}"
    );
    println!("adapter counters {work:?}; elapsed {:?}", start.elapsed());
    println!("payload {}", hex(&batch[0].payload));
}
