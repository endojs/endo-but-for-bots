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
    vm::{create_array_callback_methods_compartment, evaluate, DeliveryProgress, Evaluation},
};

const PROFILE: ScriptProfile = ScriptProfile::ArrayCallbackMethods49;
const PAGE_BYTES: u32 = 4096;
const SETUP_BUDGET: u64 = 100_000;
const HARDEN_BUDGET: u64 = 100;
const HARDEN: &str = "harden(view);";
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

struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str, cold: bool) -> Self {
        let path = std::env::temp_dir().join(format!(
            "pigiron-uint8-harden-{}-{name}-{cold}",
            std::process::id()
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

fn run(group: &mut impl StoreGroup, source: &str, budget: u64) -> (u64, Value) {
    let observed = evaluate(group, 1, source, budget).unwrap();
    match observed {
        (DeliveryProgress::Quiescent { fuel }, Some(Evaluation::Completed(value))) => {
            assert_eq!(fuel.schedule, PROFILE.schedule());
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

fn seed(store: &SqliteStore, view: u32, backing: u32, more_descriptors: bool) {
    let setup = format!(
        r#"
        let buffer = new ArrayBuffer({backing});
        let fill = new Uint8Array(buffer);
        for (let i = 0; i < {backing}; i += {PAGE_BYTES}) {{ fill[i] = 23; }}
        let view = new Uint8Array(buffer, 0, {view});
        let original = view;
        let alias = new Uint8Array(buffer, 0, 1);
        view.child = {{ nested: {{ mark: 7 }} }};
        {}
        view.length === {view} && buffer.byteLength === {backing} && alias[0] === 23;
        "#,
        if more_descriptors {
            "view.a = 1; view.b = 2; view.c = 3;"
        } else {
            ""
        },
    );
    let mut group = store.begin(None).unwrap();
    create_array_callback_methods_compartment(&mut group, 1, &[]).unwrap();
    for source in [&setup, HARDEN, VERIFY] {
        let artifact = compile_artifact_for_profile(source, PROFILE).unwrap();
        install_for_profile(&mut group, 1, &artifact, PROFILE).unwrap();
    }
    let mut group = MeasuredGroup::new(group, store);
    assert_eq!(run(&mut group, &setup, SETUP_BUDGET).1, Value::Bool(true));
    assert_eq!(
        group.payload.writes,
        u64::from(backing.div_ceil(PAGE_BYTES))
    );
    assert_eq!(group.payload.written_bytes, u64::from(backing));
    publish(group, "seed", &[]);
}

#[derive(Debug, PartialEq, Eq)]
struct Work {
    fuel: u64,
    read_records: u64,
    read_bytes: u64,
    written_records: u64,
    written_bytes: u64,
}

fn measure(store: &SqliteStore, empty: bool) -> Work {
    let mut group = MeasuredGroup::new(store.begin(Some("seed")).unwrap(), store);
    // The delivery starts after artifact admission and ends before store finalization.
    let (fuel, hardened) = run(&mut group, HARDEN, HARDEN_BUDGET);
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
        work.fuel, work.read_records, work.read_bytes, work.written_records, work.written_bytes,
        elapsed.as_nanos(), group.payload,
    );
    publish(group, "hardened", &["seed".into()]);

    let mut group = MeasuredGroup::new(store.begin(Some("hardened")).unwrap(), store);
    let (_, original) = run(&mut group, VERIFY, SETUP_BUDGET);
    assert_eq!(hardened, original);
    if empty {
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
    group.discard().unwrap();
    work
}

#[test]
#[ignore = "fresh native runtime process entry point"]
fn reopen_uint8_harden_child() {
    let path = std::env::var_os("PIGIRON_UINT8_HARDEN_DB").unwrap();
    let empty = std::env::var_os("PIGIRON_UINT8_HARDEN_EMPTY").is_some();
    measure(&SqliteStore::open(path).unwrap(), empty);
}

fn cold_run(path: &Path, empty: bool) -> Work {
    let mut command = Command::new(std::env::current_exe().unwrap());
    command
        .args([
            "--ignored",
            "--exact",
            "reopen_uint8_harden_child",
            "--nocapture",
        ])
        .env("PIGIRON_UINT8_HARDEN_DB", path)
        .env_remove("PIGIRON_UINT8_HARDEN_EMPTY");
    if empty {
        command.env("PIGIRON_UINT8_HARDEN_EMPTY", "1");
    }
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
    let variants = [
        ("small", 8, 32768, false),
        ("large_view", 32768, 32768, false),
        ("large_backing", 8, 65536, false),
        ("max_view", 65536, 65536, false),
        ("more_descriptors", 8, 32768, true),
        ("empty", 0, 32768, false),
    ];
    let mut observations = Vec::new();
    for cold in [false, true] {
        let mut results = Vec::new();
        for (name, view, backing, more_descriptors) in variants {
            let scratch = Scratch::new(name, cold);
            let path = scratch.db();
            let store = SqliteStore::open(&path).unwrap();
            seed(&store, view, backing, more_descriptors);
            println!(
                "CASE {name} cold={cold} view={view} buffer={backing} populated_pages={} extra_descriptors={}",
                backing / PAGE_BYTES,
                if more_descriptors { 3 } else { 0 },
            );
            let work = if cold {
                drop(store);
                cold_run(&path, view == 0)
            } else {
                measure(&store, view == 0)
            };
            results.push(work);
        }
        assert_eq!(results[0], results[1]);
        assert_eq!(results[0], results[2]);
        assert_eq!(results[0], results[3]);
        assert_eq!(results[4].fuel, results[0].fuel + 3);
        observations.push(results);
    }
    assert_eq!(observations[0], observations[1]);
}
