#![forbid(unsafe_code)]
#![cfg(all(
    feature = "native-sqlite",
    feature = "conformance-cli",
    not(target_arch = "wasm32")
))]

use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    time::{Duration, Instant},
};

use pigiron::{
    heap::Value,
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    sqlite::{SqliteGroup, SqliteStore, SqliteWork},
    store::{
        Change, NextHead, Output, PointKey, PrecopyRead, Publication, Space, StoreError, StoreGroup,
    },
    vm::{
        create_array_prototype_to_string_compartment, create_bigint_comparisons_compartment,
        create_bigint_objects_compartment, create_bigint_operators_compartment,
        create_json_compartment, create_large_byte_views_compartment,
        create_named_async_functions_compartment, create_object_descriptors_compartment,
        create_object_enumeration_compartment, create_proxy_compartment,
        create_regexp_properties_compartment, create_string_from_code_point_compartment,
        create_typed_array_set_compartment, evaluate, DeliveryProgress, Evaluation,
    },
};

const PROFILE_50: ScriptProfile = ScriptProfile::LargeByteViews50;
const PROFILE_51: ScriptProfile = ScriptProfile::TypedArraySet51;
const PROFILE_52: ScriptProfile = ScriptProfile::NamedAsyncFunctions52;
const PROFILE_54: ScriptProfile = ScriptProfile::RegExpProperties54;
const PROFILE_55: ScriptProfile = ScriptProfile::StringFromCodePoint55;
const PROFILE_56: ScriptProfile = ScriptProfile::ArrayPrototypeToString56;
const PROFILE_57: ScriptProfile = ScriptProfile::BigIntObjects57;
const PROFILE_58: ScriptProfile = ScriptProfile::BigIntComparisons58;
const PROFILE_59: ScriptProfile = ScriptProfile::BigIntOperators59;
const PROFILE_60: ScriptProfile = ScriptProfile::ObjectDescriptors60;
const PROFILE_61: ScriptProfile = ScriptProfile::Json61;
const PROFILE_62: ScriptProfile = ScriptProfile::Proxy62;
const PROFILE_63: ScriptProfile = ScriptProfile::ObjectEnumeration63;
const PROFILE_64: ScriptProfile = ScriptProfile::RegExpModifiers64;
const PROFILE_65: ScriptProfile = ScriptProfile::ArraySearch65;
const PROFILE_66: ScriptProfile = ScriptProfile::NumericGlobals66;
const PROFILE_67: ScriptProfile = ScriptProfile::WeakCollections67;
const PROFILE_68: ScriptProfile = ScriptProfile::FinalizationRegistry68;
const DESCRIBE_FULL: &str = "Object.getOwnPropertyDescriptors(view);";
const DESCRIBE_TINY: &str =
    "const d = Object.getOwnPropertyDescriptors(tiny); d[0].value === 23 && d[7].writable;";
const ONE_MIB: u32 = 1 << 20;
const LARGE_BYTES: u32 = 100 * ONE_MIB;
const PAGE_BYTES: u32 = 4096;
const SETUP_BUDGET: u64 = 5_000_000;
const HARDEN_BUDGET: u64 = 100;
const HARDEN: &str = "harden(view);";
const HARDEN_SMALL: &str = "harden(tiny);";
const VERIFY_ROLLBACK: &str = r#"
    let child = Object.getOwnPropertyDescriptor(view, "child");
    let nested = Object.getOwnPropertyDescriptor(view.child, "nested");
    let mark = Object.getOwnPropertyDescriptor(view.child.nested, "mark");
    view === original && view.length === 104857600 && Object.isExtensible(view)
        && Object.isExtensible(view.child) && Object.isExtensible(view.child.nested)
        && child.value === view.child && child.writable && child.configurable && child.enumerable
        && nested.value === view.child.nested && nested.writable && nested.configurable
        && nested.enumerable && mark.value === 7 && mark.writable && mark.configurable
        && mark.enumerable;
"#;
const VERIFY: &str = r#"
    let correct = view === original && !Object.isExtensible(view)
        && Object.isFrozen(view.child) && Object.isFrozen(view.child.nested);
    let descriptor = Object.getOwnPropertyDescriptor(view, "child");
    correct = correct && !descriptor.writable && !descriptor.configurable
        && descriptor.value === view.child;
    if (view.length === 0) {
        correct = correct && Object.isFrozen(view) && view[0] === undefined;
    } else {
        correct = correct && !Object.isFrozen(view) && view[0] === 23 && alias[0] === 23;
        view[0] = 77;
        correct = correct && alias[0] === 77;
        let threw = false;
        try { Object.freeze(view); } catch (error) { threw = error instanceof TypeError; }
        correct = correct && threw;
    }
    correct ? original : false;
"#;
const VERIFY_REVERSE: &str = r#"
    {
        let enumerable = Object.getOwnPropertyDescriptor(view, "child").enumerable;
        if (view.length !== 0) {
            alias[0] = 91;
            enumerable && view[0] === 91;
        } else {
            enumerable;
        }
    }
"#;
const VERIFY_LENGTH_AND_TAIL: &str = r#"
    {
        let length = view.length;
        let correct = view.byteLength === length;
        if (length !== 0) {
            let last = length - 1;
            let tailAlias = new Uint8Array(buffer, last, 1);
            view[last] = 123;
            correct = correct && tailAlias[0] === 123;
            tailAlias[0] = 201;
            correct = correct && view[last] === 201;
        }
        correct ? length : false;
    }
"#;

struct Scratch(PathBuf);

impl Scratch {
    fn new(profile: ScriptProfile, name: &str, cold: bool) -> Self {
        let path = std::env::temp_dir().join(format!(
            "pigiron-uint8-harden-{}-{name}-{cold}-{}",
            std::process::id(),
            profile.schedule()
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }

    fn db(&self) -> PathBuf {
        self.0.join("workload.sqlite")
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

#[derive(Debug, Default, PartialEq, Eq)]
struct Payload {
    reads: u64,
    read_bytes: u64,
    writes: u64,
    written_bytes: u64,
}

struct MeasuredGroup<'a> {
    group: SqliteGroup<'a>,
    store: &'a SqliteStore,
    started: Option<(Instant, SqliteWork)>,
    measured: Option<(Duration, SqliteWork, SqliteWork)>,
    payload: Payload,
}

impl<'a> MeasuredGroup<'a> {
    fn new(group: SqliteGroup<'a>, store: &'a SqliteStore) -> Self {
        Self {
            group,
            store,
            started: None,
            measured: None,
            payload: Payload::default(),
        }
    }

    fn is_payload(key: &PointKey) -> bool {
        // Frozen format: heap object tag 5, eight-byte object ID, four-byte page number.
        // The ArrayBuffer and Uint8Array object headers use heap tag 1.
        key.space == Space::Heap && key.key.len() == 13 && key.key[0] == 5
    }

    fn read_point(&mut self, key: &PointKey, payload_bytes: usize) {
        if self.started.is_some() && Self::is_payload(key) {
            self.payload.reads += 1;
            self.payload.read_bytes += payload_bytes as u64;
        }
    }

    fn write_points(&mut self, changes: &[Change]) {
        if self.started.is_some() {
            for change in changes {
                let (key, payload_bytes) = match change {
                    Change::Put(key, value) => (key, value.len()),
                    Change::Delete(key) => (key, 0),
                };
                if Self::is_payload(key) {
                    self.payload.writes += 1;
                    self.payload.written_bytes += payload_bytes as u64;
                }
            }
        }
    }
}

impl StoreGroup for MeasuredGroup<'_> {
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
        self.group.begin_delivery()?;
        self.started = Some((Instant::now(), self.store.work()));
        Ok(())
    }

    fn stage(&mut self, changes: &[Change], outputs: &[Output]) -> Result<(), StoreError> {
        self.write_points(changes);
        self.group.stage(changes, outputs)
    }

    fn read(&mut self, keys: &[PointKey]) -> Result<Vec<Option<Vec<u8>>>, StoreError> {
        let values = self.group.read(keys)?;
        for (key, value) in keys.iter().zip(&values) {
            self.read_point(key, value.as_ref().map_or(0, Vec::len));
        }
        Ok(values)
    }

    fn read_bounded(
        &mut self,
        key: &PointKey,
        max_bytes: usize,
    ) -> Result<Option<Vec<u8>>, StoreError> {
        let value = self.group.read_bounded(key, max_bytes)?;
        self.read_point(key, value.as_ref().map_or(0, Vec::len));
        Ok(value)
    }

    fn read_bounded_with(
        &mut self,
        key: &PointKey,
        max_bytes: usize,
        approve: &mut dyn FnMut(&[u8]) -> bool,
    ) -> Result<PrecopyRead, StoreError> {
        let mut inspected_bytes = 0;
        let value = self.group.read_bounded_with(key, max_bytes, &mut |bytes| {
            inspected_bytes = bytes.len();
            approve(bytes)
        })?;
        self.read_point(key, inspected_bytes);
        Ok(value)
    }

    fn read_artifact_len(
        &mut self,
        key: &PointKey,
        max_bytes: usize,
    ) -> Result<Option<usize>, StoreError> {
        self.read_point(key, 0);
        self.group.read_artifact_len(key, max_bytes)
    }

    fn finish_delivery(&mut self) -> Result<(), StoreError> {
        let (start, before) = self.started.take().unwrap();
        self.measured = Some((start.elapsed(), before, self.store.work()));
        self.group.finish_delivery()
    }

    fn discard_delivery(&mut self) -> Result<(), StoreError> {
        self.started = None;
        self.group.discard_delivery()
    }

    fn discard(self) -> Result<(), StoreError> {
        self.group.discard()
    }

    fn commit(self, next: NextHead, retire: &[String]) -> Publication {
        self.group.commit(next, retire)
    }
}

fn run(
    group: &mut impl StoreGroup,
    profile: ScriptProfile,
    source: &str,
    budget: u64,
) -> (u64, Value) {
    let observed = evaluate(group, 1, source, budget).unwrap();
    match observed {
        (DeliveryProgress::Quiescent { fuel }, Some(Evaluation::Completed(value))) => {
            assert_eq!(fuel.schedule, profile.schedule());
            assert_eq!(fuel.initial, budget);
            assert_eq!(budget.checked_sub(fuel.consumed), Some(fuel.remaining));
            (fuel.consumed, value)
        }
        other => panic!("expected a successful delivery, got {other:?}"),
    }
}

fn publish(group: impl StoreGroup, revision: &str, retire: &[String]) {
    let format_version = group.checkpoint_format().into();
    let outcome = group.commit(
        NextHead {
            revision: revision.into(),
            format_version,
            consumer: Vec::new(),
        },
        retire,
    );
    assert!(matches!(outcome, Publication::Committed(_)), "{outcome:?}");
}

struct Variant {
    name: &'static str,
    view: u32,
    backing: u32,
    more_descriptors: bool,
    sparse: bool,
}

fn seed(
    store: &SqliteStore,
    profile: ScriptProfile,
    variant: &Variant,
    extra_source: Option<&str>,
) {
    let &Variant {
        view,
        backing,
        more_descriptors,
        sparse,
        ..
    } = variant;
    let fill = if sparse {
        format!(
            "fill[0] = 23; fill[{}] = 23; fill[{}] = 23;",
            backing / 2,
            backing - 1
        )
    } else {
        format!("for (let i = 0; i < {backing}; i += {PAGE_BYTES}) {{ fill[i] = 23; }}")
    };
    let last_page = backing - PAGE_BYTES;
    let tail = if sparse { backing - 1 } else { last_page };
    let populated_pages = if sparse { 3 } else { backing / PAGE_BYTES };
    let setup = format!(
        r#"
        let buffer = new ArrayBuffer({backing});
        let fill = new Uint8Array(buffer);
        {fill}
        let view = new Uint8Array(buffer, 0, {view});
        let original = view;
        let alias = new Uint8Array(buffer, 0, 1);
        view.child = {{ nested: {{ mark: 7 }} }};
        let tiny = new Uint8Array(buffer, 0, 8);
        let originalTiny = tiny;
        tiny.child = view.child;
        {}
        view.length === {view} && buffer.byteLength === {backing}
            && alias[0] === 23 && fill[{tail}] === 23 && fill[1] === 0;
        "#,
        if more_descriptors {
            "view.a = 1; view.b = 2; view.c = 3;"
        } else {
            ""
        },
    );
    let mut group = store.begin(None).unwrap();
    match profile {
        PROFILE_50 => create_large_byte_views_compartment(&mut group, 1, &[]),
        PROFILE_51 => create_typed_array_set_compartment(&mut group, 1, &[]),
        PROFILE_52 => create_named_async_functions_compartment(&mut group, 1, &[]),
        PROFILE_54 => create_regexp_properties_compartment(&mut group, 1, &[]),
        PROFILE_55 => create_string_from_code_point_compartment(&mut group, 1, &[]),
        PROFILE_56 => create_array_prototype_to_string_compartment(&mut group, 1, &[]),
        PROFILE_57 => create_bigint_objects_compartment(&mut group, 1, &[]),
        PROFILE_58 => create_bigint_comparisons_compartment(&mut group, 1, &[]),
        PROFILE_59 => create_bigint_operators_compartment(&mut group, 1, &[]),
        PROFILE_60 => create_object_descriptors_compartment(&mut group, 1, &[]),
        PROFILE_61 => create_json_compartment(&mut group, 1, &[]),
        PROFILE_62 => create_proxy_compartment(&mut group, 1, &[]),
        PROFILE_63 => create_object_enumeration_compartment(&mut group, 1, &[]),
        PROFILE_64 => pigiron::vm::create_regexp_modifiers_compartment(&mut group, 1, &[]),
        PROFILE_65 => pigiron::vm::create_array_search_compartment(&mut group, 1, &[]),
        PROFILE_66 => pigiron::vm::create_numeric_globals_compartment(&mut group, 1, &[]),
        PROFILE_67 => pigiron::vm::create_weak_collections_compartment(&mut group, 1, &[]),
        PROFILE_68 => pigiron::vm::create_finalization_cells_compartment(&mut group, 1, &[]),
        _ => panic!("unexpected harden profile {profile:?}"),
    }
    .unwrap();
    let verify_small = small_verification(VERIFY);
    let verify_small_length_and_tail = small_verification(VERIFY_LENGTH_AND_TAIL);
    let verify_reverse_small = (matches!(
        profile,
        PROFILE_59
            | PROFILE_60
            | PROFILE_61
            | PROFILE_62
            | PROFILE_63
            | PROFILE_64
            | PROFILE_65
            | PROFILE_66
            | PROFILE_67
            | PROFILE_68
    ))
    .then(|| small_verification(VERIFY_REVERSE));
    for source in [
        setup.as_str(),
        HARDEN,
        VERIFY,
        HARDEN_SMALL,
        &verify_small,
        VERIFY_LENGTH_AND_TAIL,
        &verify_small_length_and_tail,
    ]
    .into_iter()
    .chain(extra_source)
    .chain(
        (profile.has_object_descriptors() && view == LARGE_BYTES)
            .then_some([DESCRIBE_FULL, DESCRIBE_TINY])
            .into_iter()
            .flatten(),
    )
    .chain(
        verify_reverse_small
            .as_deref()
            .into_iter()
            .flat_map(|source| [VERIFY_REVERSE, source]),
    ) {
        let artifact = compile_artifact_for_profile(source, profile).unwrap();
        install_for_profile(&mut group, 1, &artifact, profile).unwrap();
    }
    let mut group = MeasuredGroup::new(group, store);
    let (fuel, result) = run(&mut group, profile, &setup, SETUP_BUDGET);
    assert_eq!(result, Value::Bool(true));
    assert_eq!(group.payload.writes, u64::from(populated_pages));
    assert_eq!(
        group.payload.written_bytes,
        u64::from(populated_pages * PAGE_BYTES)
    );
    let (elapsed, _, _) = group.measured.unwrap();
    let payload = std::mem::take(&mut group.payload);
    let start = Instant::now();
    publish(group, "seed", &[]);
    println!(
        "SEED {} view={view} buffer={backing} populated_pages={populated_pages} \
         fuel={fuel} guest_elapsed_ns={} commit_elapsed_ns={} payload={payload:?}",
        variant.name,
        elapsed.as_nanos(),
        start.elapsed().as_nanos(),
    );
    if profile.has_object_descriptors() && view == LARGE_BYTES {
        let head = store.snapshot().unwrap();
        let mut probe = MeasuredGroup::new(store.begin(Some("seed")).unwrap(), store);
        let result = evaluate(&mut probe, 1, DESCRIBE_FULL, SETUP_BUDGET).unwrap();
        assert!(
            matches!(
                result,
                (
                    DeliveryProgress::ResourceExhausted {
                        resource: "own-key-result-count",
                        ..
                    },
                    None
                )
            ),
            "{result:?}"
        );
        assert_eq!(probe.payload, Payload::default());
        probe.discard().unwrap();
        assert_eq!(store.snapshot().unwrap(), head);
        let mut probe = MeasuredGroup::new(store.begin(Some("seed")).unwrap(), store);
        let (_, result) = run(&mut probe, profile, DESCRIBE_TINY, SETUP_BUDGET);
        assert_eq!(result, Value::Bool(true));
        assert_eq!(probe.payload.reads, 8);
        assert_eq!(probe.payload.writes, 0);
        probe.discard().unwrap();
    }
}

#[derive(Debug, PartialEq, Eq)]
struct Work {
    fuel: u64,
    read_records: u64,
    read_bytes: u64,
    written_records: u64,
    written_bytes: u64,
}

#[derive(Clone, Copy)]
enum Sample {
    Empty,
    Full,
    RetainFull,
    RetainSmall,
    Rollback,
}

fn small_verification(source: &str) -> String {
    source
        .replace("view", "tiny")
        .replace("original", "originalTiny")
}

fn measure(
    store: &SqliteStore,
    profile: ScriptProfile,
    sample: Sample,
    expected_length: u32,
) -> Work {
    let mut group = MeasuredGroup::new(store.begin(Some("seed")).unwrap(), store);
    let (harden, verify) = if matches!(sample, Sample::RetainSmall) {
        (HARDEN_SMALL, small_verification(VERIFY))
    } else {
        (HARDEN, VERIFY.to_owned())
    };
    // The delivery starts after artifact admission and ends before store finalization.
    let budget = if matches!(sample, Sample::Rollback) {
        BASELINE_WORK.fuel
    } else {
        HARDEN_BUDGET
    };
    let (fuel, hardened) = run(&mut group, profile, harden, budget);
    assert!(matches!(hardened, Value::Object(_)));
    let (elapsed, before, after) = group.measured.unwrap();
    assert_eq!(group.payload, Payload::default());
    let work = Work {
        fuel,
        read_records: after.read_records - before.read_records,
        read_bytes: after.read_bytes - before.read_bytes,
        written_records: after.written_records - before.written_records,
        written_bytes: after.written_bytes - before.written_bytes,
    };
    println!(
        "HARDEN fuel={} read_records={} read_bytes={} written_records={} written_bytes={} elapsed_ns={} payload={:?}",
        work.fuel,
        work.read_records,
        work.read_bytes,
        work.written_records,
        work.written_bytes,
        elapsed.as_nanos(),
        group.payload,
    );
    let mut group = if matches!(sample, Sample::Empty | Sample::Full | Sample::Rollback) {
        publish(group, "hardened", &["seed".into()]);
        MeasuredGroup::new(store.begin(Some("hardened")).unwrap(), store)
    } else {
        // Keep the original committed seed for a matched fresh-process replay.
        MeasuredGroup::new(group.group, store)
    };
    let (_, original) = run(&mut group, profile, &verify, SETUP_BUDGET);
    assert_eq!(hardened, original);
    if matches!(sample, Sample::Empty) {
        assert_eq!(group.payload, Payload::default());
    } else {
        // Positive control uses the same forwarding adapter and populated page.
        assert_eq!(
            group.payload,
            Payload {
                reads: 4,
                read_bytes: 4 * u64::from(PAGE_BYTES),
                writes: 1,
                written_bytes: u64::from(PAGE_BYTES),
            }
        );
    }
    println!("VERIFY payload={:?}", group.payload);
    if matches!(
        profile,
        PROFILE_59
            | PROFILE_60
            | PROFILE_61
            | PROFILE_62
            | PROFILE_63
            | PROFILE_64
            | PROFILE_65
            | PROFILE_66
            | PROFILE_67
            | PROFILE_68
    ) {
        let verify = if matches!(sample, Sample::RetainSmall) {
            small_verification(VERIFY_REVERSE)
        } else {
            VERIFY_REVERSE.to_owned()
        };
        group.payload = Payload::default();
        let (_, result) = run(&mut group, profile, &verify, SETUP_BUDGET);
        assert_eq!(result, Value::Bool(true));
        let expected = if matches!(sample, Sample::Empty) {
            Payload::default()
        } else {
            Payload {
                reads: 2,
                read_bytes: 2 * u64::from(PAGE_BYTES),
                writes: 1,
                written_bytes: u64::from(PAGE_BYTES),
            }
        };
        assert_eq!(group.payload, expected);
        println!("VERIFY_REVERSE payload={:?}", group.payload);
    }
    let verify = if matches!(sample, Sample::RetainSmall) {
        small_verification(VERIFY_LENGTH_AND_TAIL)
    } else {
        VERIFY_LENGTH_AND_TAIL.to_owned()
    };
    let (_, length) = run(&mut group, profile, &verify, SETUP_BUDGET);
    assert_eq!(length, Value::Number(f64::from(expected_length)));
    group.discard().unwrap();
    work
}

#[test]
#[ignore = "fresh native runtime process entry point"]
fn reopen_uint8_harden_child() {
    let path = std::env::var_os("PIGIRON_UINT8_HARDEN_DB").unwrap();
    let sample = match std::env::var("PIGIRON_UINT8_HARDEN_SAMPLE")
        .unwrap()
        .as_str()
    {
        "empty" => Sample::Empty,
        "full" => Sample::Full,
        "retain-small" => Sample::RetainSmall,
        "retain-full" => Sample::RetainFull,
        "rollback" => Sample::Rollback,
        other => panic!("unexpected sample {other:?}"),
    };
    let schedule = std::env::var("PIGIRON_UINT8_HARDEN_SCHEDULE").unwrap();
    let profile = [
        PROFILE_50, PROFILE_51, PROFILE_52, PROFILE_54, PROFILE_55, PROFILE_56, PROFILE_57,
        PROFILE_58, PROFILE_59, PROFILE_60, PROFILE_61, PROFILE_62, PROFILE_63, PROFILE_64,
        PROFILE_65, PROFILE_66, PROFILE_67, PROFILE_68,
    ]
    .into_iter()
    .find(|profile| profile.schedule() == schedule)
    .unwrap();
    let path = Path::new(&path);
    let expected_length = std::env::var("PIGIRON_UINT8_HARDEN_LENGTH")
        .unwrap()
        .parse()
        .unwrap();
    if matches!(sample, Sample::Rollback) {
        verify_failed_harden(path, profile);
    }
    measure(
        &open_fixture(path, profile),
        profile,
        sample,
        expected_length,
    );
}

fn cold_run(path: &Path, profile: ScriptProfile, sample: Sample, expected_length: u32) -> Work {
    let mut command = Command::new(std::env::current_exe().unwrap());
    command
        .args([
            "--ignored",
            "--exact",
            "reopen_uint8_harden_child",
            "--nocapture",
        ])
        .env("PIGIRON_UINT8_HARDEN_DB", path)
        .env("PIGIRON_UINT8_HARDEN_SCHEDULE", profile.schedule())
        .env("PIGIRON_UINT8_HARDEN_LENGTH", expected_length.to_string())
        .env(
            "PIGIRON_UINT8_HARDEN_SAMPLE",
            match sample {
                Sample::Empty => "empty",
                Sample::Full => "full",
                Sample::RetainSmall => "retain-small",
                Sample::Rollback => "rollback",
                Sample::RetainFull => "retain-full",
            },
        );
    let output = command.output().unwrap();
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert!(
        output.status.success(),
        "{stdout}\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    print!("{stdout}");
    let line = stdout
        .lines()
        .find_map(|line| line.strip_prefix("HARDEN "))
        .unwrap();
    let mut fields = line
        .split_whitespace()
        .map(|field| field.split_once('=').unwrap().1.parse::<u64>().unwrap());
    Work {
        fuel: fields.next().unwrap(),
        read_records: fields.next().unwrap(),
        read_bytes: fields.next().unwrap(),
        written_records: fields.next().unwrap(),
        written_bytes: fields.next().unwrap(),
    }
}

#[test]
fn native_uint8_harden_workload() {
    run_workload(PROFILE_50);
}

#[test]
fn native_uint8_harden_profile_51_workload() {
    run_workload(PROFILE_51);
}

#[test]
fn native_uint8_harden_profile_52_workload() {
    run_workload(PROFILE_52);
}

#[test]
fn native_uint8_harden_profile_54_workload() {
    run_workload(PROFILE_54);
}

#[test]
fn native_uint8_harden_profile_55_workload() {
    run_workload(PROFILE_55);
    run_rollback_workload(PROFILE_55);
}

#[test]
fn native_uint8_harden_profile_56_workload() {
    run_workload(PROFILE_56);
    run_rollback_workload(PROFILE_56);
}

#[test]
fn native_uint8_harden_profile_57_workload() {
    run_workload(PROFILE_57);
    run_rollback_workload(PROFILE_57);
}

#[test]
fn native_uint8_harden_profile_58_workload() {
    run_workload(PROFILE_58);
    run_rollback_workload(PROFILE_58);
}

#[test]
fn native_uint8_harden_profile_59_workload() {
    run_workload(PROFILE_59);
    run_rollback_workload(PROFILE_59);
}

#[test]
fn native_uint8_harden_profile_60_workload() {
    run_workload(PROFILE_60);
    run_rollback_workload(PROFILE_60);
}

#[test]
fn native_uint8_harden_profile_62_workload() {
    run_workload(PROFILE_62);
    run_rollback_workload(PROFILE_62);
}

#[test]
fn native_uint8_harden_profile_61_workload() {
    run_workload(PROFILE_61);
    run_rollback_workload(PROFILE_61);
}

const BASELINE_WORK: Work = Work {
    fuel: 22,
    read_records: 59,
    read_bytes: 1332,
    written_records: 9,
    written_bytes: 180,
};

fn baseline_work(profile: ScriptProfile) -> Work {
    // Measured on the eight-byte control with the same three ordinary objects.
    // The successor also checks object brands during dispatch and hardening.
    if matches!(
        profile,
        PROFILE_62 | PROFILE_63 | PROFILE_64 | PROFILE_65 | PROFILE_66 | PROFILE_67 | PROFILE_68
    ) {
        Work {
            read_records: 67,
            read_bytes: 1402,
            ..BASELINE_WORK
        }
    } else {
        BASELINE_WORK
    }
}

fn open_fixture(path: &Path, profile: ScriptProfile) -> SqliteStore {
    if profile == PROFILE_68 {
        SqliteStore::open_finalization_cells(path).unwrap()
    } else if profile == PROFILE_67 {
        SqliteStore::open_weak_collections(path).unwrap()
    } else {
        SqliteStore::open(path).unwrap()
    }
}

fn run_workload(profile: ScriptProfile) {
    let variants = [
        ("small", 8, 65_536, false, false),
        ("previous_limit", 65_536, 65_536, false, false),
        ("large_backing", 8, ONE_MIB, false, false),
        ("one_mib_dense", ONE_MIB, ONE_MIB, false, false),
        ("small_on_100_mib_sparse", 8, LARGE_BYTES, false, true),
        ("100_mib_sparse", LARGE_BYTES, LARGE_BYTES, false, true),
        ("more_descriptors", 8, 65_536, true, false),
        ("empty", 0, 65_536, false, false),
    ];
    let mut observations = Vec::new();
    for cold in [false, true] {
        let mut results = Vec::new();
        for (name, view, backing, more_descriptors, sparse) in variants {
            let variant = Variant {
                name,
                view,
                backing,
                more_descriptors,
                sparse,
            };
            let scratch = Scratch::new(profile, name, cold);
            let path = scratch.db();
            let store = open_fixture(&path, profile);
            seed(&store, profile, &variant, None);
            println!("CASE {name} cold={cold} schedule={}", profile.schedule());
            let sample = if view == 0 {
                Sample::Empty
            } else {
                Sample::Full
            };
            let work = if cold {
                drop(store);
                cold_run(&path, profile, sample, view)
            } else {
                measure(&store, profile, sample, view)
            };
            results.push(work);
        }
        assert_eq!(results[0], baseline_work(profile));
        for result in &results[1..6] {
            assert_eq!(&results[0], result);
        }
        assert_eq!(results[6].fuel, results[0].fuel + 3);
        observations.push(results);
    }
    assert_eq!(observations[0], observations[1]);
}

#[test]
#[ignore = "populates a 100 MiB native SQLite checkpoint"]
fn native_uint8_harden_100_mib_dense() {
    run_dense_workload(PROFILE_50);
}

#[test]
#[ignore = "populates a 100 MiB native SQLite checkpoint"]
fn native_uint8_harden_profile_51_100_mib_dense() {
    run_dense_workload(PROFILE_51);
}

#[test]
#[ignore = "populates a 100 MiB native SQLite checkpoint"]
fn native_uint8_harden_profile_52_100_mib_dense() {
    run_dense_workload(PROFILE_52);
}

#[test]
#[ignore = "populates a 100 MiB native SQLite checkpoint"]
fn native_uint8_harden_profile_54_100_mib_dense() {
    run_dense_workload(PROFILE_54);
}

#[test]
fn native_uint8_harden_profile_55_100_mib_dense() {
    run_dense_workload(PROFILE_55);
}

#[test]
fn native_uint8_harden_profile_56_100_mib_dense() {
    run_dense_workload(PROFILE_56);
}

#[test]
fn native_uint8_harden_profile_57_100_mib_dense() {
    run_dense_workload(PROFILE_57);
}

#[test]
fn native_uint8_harden_profile_58_100_mib_dense() {
    run_dense_workload(PROFILE_58);
}

#[test]
fn native_uint8_harden_profile_59_100_mib_dense() {
    run_dense_workload(PROFILE_59);
}

#[test]
fn native_uint8_harden_profile_60_100_mib_dense() {
    run_dense_workload(PROFILE_60);
}

#[test]
fn native_uint8_harden_profile_61_100_mib_dense() {
    run_dense_workload(PROFILE_61);
}

#[test]
fn native_uint8_harden_profile_62_100_mib_dense() {
    run_dense_workload(PROFILE_62);
}

#[test]
fn native_uint8_harden_profile_63_workload() {
    run_workload(PROFILE_63);
    run_rollback_workload(PROFILE_63);
    run_dense_workload(PROFILE_63);
}

#[test]
fn native_uint8_harden_profile_64_workload() {
    run_workload(PROFILE_64);
    run_rollback_workload(PROFILE_64);
    run_dense_workload(PROFILE_64);
}

#[test]
fn native_uint8_harden_profile_65_workload() {
    run_workload(PROFILE_65);
    run_rollback_workload(PROFILE_65);
    run_dense_workload(PROFILE_65);
}

#[test]
fn native_uint8_harden_profile_66_workload() {
    run_workload(PROFILE_66);
    run_rollback_workload(PROFILE_66);
    run_dense_workload(PROFILE_66);
}

#[test]
fn native_uint8_harden_profile_67_workload() {
    run_workload(PROFILE_67);
    run_rollback_workload(PROFILE_67);
    run_dense_workload(PROFILE_67);
}

// check: REALM-HARDEN-1, PERF-INPUT-1
#[test]
fn native_uint8_harden_profile_68_workload() {
    run_workload(PROFILE_68);
    run_rollback_workload(PROFILE_68);
    run_dense_workload(PROFILE_68);
}

fn run_dense_workload(profile: ScriptProfile) {
    let variant = Variant {
        name: "100_mib_dense",
        view: LARGE_BYTES,
        backing: LARGE_BYTES,
        more_descriptors: false,
        sparse: false,
    };
    println!("DENSE schedule={}", profile.schedule());
    let scratch = Scratch::new(profile, variant.name, false);
    let path = scratch.db();
    let store = open_fixture(&path, profile);
    let rollback = matches!(
        profile,
        PROFILE_58
            | PROFILE_59
            | PROFILE_60
            | PROFILE_61
            | PROFILE_62
            | PROFILE_63
            | PROFILE_64
            | PROFILE_65
            | PROFILE_66
            | PROFILE_67
            | PROFILE_68
    );
    seed(
        &store,
        profile,
        &variant,
        rollback.then_some(VERIFY_ROLLBACK),
    );
    for entry in fs::read_dir(&scratch.0).unwrap() {
        let entry = entry.unwrap();
        println!(
            "DENSE_SEED_FILE {:?} bytes={}",
            entry.file_name(),
            entry.metadata().unwrap().len()
        );
    }
    println!("CASE small_on_100_mib_dense cold=false");
    let small = measure(&store, profile, Sample::RetainSmall, 8);
    println!("CASE {} cold=false", variant.name);
    let warm = measure(&store, profile, Sample::RetainFull, variant.view);
    assert_eq!(small, baseline_work(profile));
    assert_eq!(small, warm);
    drop(store);
    println!("CASE small_on_100_mib_dense cold=true");
    assert_eq!(cold_run(&path, profile, Sample::RetainSmall, 8), small);
    println!("CASE {} cold=true", variant.name);
    if rollback {
        assert_eq!(
            cold_run(&path, profile, Sample::RetainFull, variant.view),
            warm
        );
        println!("CASE {} cold=true rollback=true", variant.name);
        assert_eq!(
            cold_run(&path, profile, Sample::Rollback, variant.view),
            warm
        );
    } else {
        assert_eq!(cold_run(&path, profile, Sample::Full, variant.view), warm);
    }
}

fn verify_failed_harden(path: &Path, profile: ScriptProfile) {
    let budget = BASELINE_WORK.fuel - 1;
    {
        let store = open_fixture(path, profile);
        let mut group = MeasuredGroup::new(store.begin(Some("seed")).unwrap(), &store);
        let result = evaluate(&mut group, 1, HARDEN, budget).unwrap();
        let (DeliveryProgress::FuelExhausted { fuel }, None) = result else {
            panic!("expected harden to exhaust {budget} fuel, got {result:?}");
        };
        assert_eq!(fuel.schedule, profile.schedule());
        assert_eq!(fuel.initial, budget);
        assert_eq!(fuel.consumed, budget);
        assert_eq!(fuel.remaining, 0);
        assert_eq!(group.payload, Payload::default());
        println!("ROLLBACK {fuel:?} payload={:?}", group.payload);
        verify_unhardened(&mut group, profile);
        group.discard().unwrap();
    }

    let store = open_fixture(path, profile);
    let mut group = MeasuredGroup::new(store.begin(Some("seed")).unwrap(), &store);
    verify_unhardened(&mut group, profile);
    group.discard().unwrap();
}

fn verify_unhardened(group: &mut MeasuredGroup<'_>, profile: ScriptProfile) {
    let (_, result) = run(group, profile, VERIFY_ROLLBACK, SETUP_BUDGET);
    assert_eq!(result, Value::Bool(true));
    assert_eq!(group.payload, Payload::default());
    println!("VERIFY_ROLLBACK payload={:?}", group.payload);
}

#[test]
fn native_uint8_harden_profile_52_100_mib_rollback() {
    run_rollback_workload(PROFILE_52);
}

fn run_rollback_workload(profile: ScriptProfile) {
    let variant = Variant {
        name: "100_mib_sparse_rollback",
        view: LARGE_BYTES,
        backing: LARGE_BYTES,
        more_descriptors: false,
        sparse: true,
    };
    let scratch = Scratch::new(profile, variant.name, true);
    let path = scratch.db();
    {
        let store = open_fixture(&path, profile);
        seed(&store, profile, &variant, Some(VERIFY_ROLLBACK));
    }
    println!(
        "CASE {} cold=true schedule={}",
        variant.name,
        profile.schedule()
    );
    assert_eq!(
        cold_run(&path, profile, Sample::Rollback, variant.view),
        baseline_work(profile)
    );
}

// check: PROXY-HARDEN-1, REALM-HARDEN-1, PERF-INPUT-1
#[test]
fn native_uint8_harden_profile_62_proxy_edges_on_100_mib_view() {
    const PROBE: &str = r#"
        (() => {
            const child = view.child;
            const previousPrototype = Reflect.getPrototypeOf(view);
            let observations = 0;
            const trap = () => { observations++; };
            const traps = { get: trap, getOwnPropertyDescriptor: trap, ownKeys: trap,
                getPrototypeOf: trap, preventExtensions: trap, apply: trap };
            const pair = Proxy.revocable(function callable() {}, traps);
            const p = pair.proxy;

            function rejects(root) {
                try { harden(root); }
                catch (err) { return err instanceof TypeError; }
                return false;
            }

            if (!rejects(p)) return false;
            view.extra = p;
            if (!rejects(view) || view.extra !== p || !delete view.extra) return false;
            Object.defineProperty(view, 'getter', {get: p, configurable: true});
            if (!rejects(view) || Object.getOwnPropertyDescriptor(view, 'getter').get !== p
                || !delete view.getter) return false;
            Object.defineProperty(view, 'setter', {set: p, configurable: true});
            if (!rejects(view) || Object.getOwnPropertyDescriptor(view, 'setter').set !== p
                || !delete view.setter) return false;
            if (!Reflect.setPrototypeOf(view, p) || !rejects(view)
                || Reflect.getPrototypeOf(view) !== p
                || !Reflect.setPrototypeOf(view, previousPrototype)) return false;

            harden(pair.revoke);
            pair.revoke();
            view.extra = p;
            if (!rejects(view) || !rejects(p) || !delete view.extra) return false;
            const descriptor = Object.getOwnPropertyDescriptor(view, 'child');
            return observations === 0 && Object.isExtensible(view)
                && Object.isExtensible(child) && Object.isExtensible(child.nested)
                && descriptor.enumerable && descriptor.writable && descriptor.configurable
                && descriptor.value === child && view === original
                && view.length === 104857600 && alias.buffer === view.buffer;
        })();
    "#;
    let fixture = Scratch::new(PROFILE_62, "proxy-edge", true);
    let variant = Variant {
        name: "proxy-edge",
        view: LARGE_BYTES,
        backing: LARGE_BYTES,
        more_descriptors: false,
        sparse: true,
    };
    {
        let store = SqliteStore::open(fixture.db()).unwrap();
        seed(&store, PROFILE_62, &variant, Some(PROBE));
    }
    let reopened = SqliteStore::open(fixture.db()).unwrap();
    let mut group = MeasuredGroup::new(reopened.begin(Some("seed")).unwrap(), &reopened);
    let (_, result) = run(&mut group, PROFILE_62, PROBE, SETUP_BUDGET);
    assert_eq!(result, Value::Bool(true));
    assert_eq!(group.payload, Payload::default());
    group.discard().unwrap();
}
