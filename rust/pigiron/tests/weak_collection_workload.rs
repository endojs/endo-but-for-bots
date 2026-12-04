//! Foreground logical-work vectors at the two WEAK67-QUALIFY-1 sizes.
//!
//! WAL lengths measure frames retained by the measured connection. SQLite VM
//! steps and full-scan steps do not measure B-tree visits or pager cache traffic.

#![forbid(unsafe_code)]
#![cfg(all(
    feature = "conformance-cli",
    feature = "native-sqlite",
    not(target_arch = "wasm32")
))]

#[allow(dead_code)]
#[path = "support/cold.rs"]
mod cold;

#[path = "support/weak_pages.rs"]
mod weak_pages;

use std::{env, fs, path::Path, process::Command};

use cold::{heap_key, Fixture, Observed, Trace};
use pigiron::{
    heap::{Heap, ObjectId, Value},
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    sqlite::{PointKey, Space, SqliteStore},
    store::{Change, NextHead, Publication, StoreGroup, WEAK_COLLECTIONS_FORMAT},
    vm::{
        compartment_global, create_weak_collections_compartment, evaluate, DeliveryProgress,
        Evaluation,
    },
};
use rusqlite::{params, Connection, StatementStatus};

const PROFILE: ScriptProfile = ScriptProfile::WeakCollections67;
const FUEL: u64 = 100_000;
const TOP: u64 = 1_000_000;
const BULK_START: u64 = 10_000;
const STRING_UNITS: usize = 4096;
const PAYLOAD_BYTES: usize = 1 + 2 * STRING_UNITS;

struct Probe {
    name: &'static str,
    script: &'static str,
    membership: Option<usize>,
    companion: Option<usize>,
    symbol: bool,
    weak_writes: usize,
}

const PROBES: &[Probe] = &[
    Probe {
        name: "map-get",
        script: "globalThis.wm.get(globalThis.hitObject).length === 4096",
        membership: Some(4),
        companion: Some(PAYLOAD_BYTES),
        symbol: false,
        weak_writes: 0,
    },
    Probe {
        name: "map-miss",
        script: "globalThis.wm.get(globalThis.missSymbol) === undefined",
        membership: None,
        companion: None,
        symbol: true,
        weak_writes: 0,
    },
    Probe {
        name: "map-has",
        script: "globalThis.wm.has(globalThis.hitObject)",
        membership: Some(4),
        companion: None,
        symbol: false,
        weak_writes: 0,
    },
    Probe {
        name: "map-insert",
        script: "globalThis.wm.set(globalThis.missObject, undefined) === globalThis.wm",
        membership: None,
        companion: None,
        symbol: false,
        weak_writes: 2,
    },
    Probe {
        name: "map-replace",
        script: "globalThis.wm.set(globalThis.hitObject, undefined) === globalThis.wm",
        membership: Some(4),
        companion: None,
        symbol: false,
        weak_writes: 2,
    },
    Probe {
        name: "map-delete",
        script: "globalThis.wm.delete(globalThis.hitSymbol)",
        membership: Some(4),
        companion: None,
        symbol: true,
        weak_writes: 2,
    },
    Probe {
        name: "map-delete-miss",
        script: "!globalThis.wm.delete(globalThis.missSymbol)",
        membership: None,
        companion: None,
        symbol: true,
        weak_writes: 0,
    },
    Probe {
        name: "set-has",
        script: "globalThis.ws.has(globalThis.hitSymbol)",
        membership: Some(1),
        companion: None,
        symbol: true,
        weak_writes: 0,
    },
    Probe {
        name: "set-miss",
        script: "!globalThis.ws.has(globalThis.missObject)",
        membership: None,
        companion: None,
        symbol: false,
        weak_writes: 0,
    },
    Probe {
        name: "set-duplicate",
        script: "globalThis.ws.add(globalThis.hitObject) === globalThis.ws",
        membership: Some(1),
        companion: None,
        symbol: false,
        weak_writes: 0,
    },
    Probe {
        name: "set-add",
        script: "globalThis.ws.add(globalThis.missSymbol) === globalThis.ws",
        membership: None,
        companion: None,
        symbol: true,
        weak_writes: 1,
    },
    Probe {
        name: "set-delete",
        script: "globalThis.ws.delete(globalThis.hitObject)",
        membership: Some(1),
        companion: None,
        symbol: false,
        weak_writes: 1,
    },
    Probe {
        name: "set-delete-miss",
        script: "!globalThis.ws.delete(globalThis.missObject)",
        membership: None,
        companion: None,
        symbol: false,
        weak_writes: 0,
    },
];

fn run(group: &mut impl StoreGroup, script: &str) -> u64 {
    let (progress, result) = evaluate(group, 1, script, FUEL).unwrap();
    let DeliveryProgress::Quiescent { fuel } = progress else {
        panic!("unexpected result for {script}: {progress:?}");
    };
    assert!(
        matches!(result, Some(Evaluation::Completed(Value::Bool(true)))),
        "{script}: {result:?}"
    );
    assert_eq!(fuel.schedule, "pigiron-script-work-67");
    assert_eq!(fuel.consumed + fuel.remaining, FUEL);
    fuel.consumed
}

fn commit(group: impl StoreGroup, revision: &str) {
    let publication = group.commit(
        NextHead {
            revision: revision.into(),
            format_version: WEAK_COLLECTIONS_FORMAT.into(),
            consumer: vec![],
        },
        &[],
    );
    assert!(
        matches!(publication, Publication::Committed(_)),
        "{publication:?}"
    );
}

fn seed(path: &Path, size: u64) {
    let db = SqliteStore::open_weak_collections(path).unwrap();
    let mut group = db.begin(None).unwrap();
    create_weak_collections_compartment(&mut group, 1, &[]).unwrap();
    let seed_script = format!(
        "globalThis.wm = new WeakMap(); globalThis.ws = new WeakSet();
         globalThis.hitObject = {{}}; globalThis.missObject = {{}};
         globalThis.hitSymbol = Symbol(); globalThis.missSymbol = Symbol('');
         const body = '{}';
         globalThis.wm.set(globalThis.hitObject, body);
         globalThis.wm.set(globalThis.hitSymbol, body);
         globalThis.ws.add(globalThis.hitObject);
         globalThis.ws.add(globalThis.hitSymbol); true",
        "x".repeat(STRING_UNITS)
    );
    for script in PROBES
        .iter()
        .map(|probe| probe.script)
        .chain([seed_script.as_str()])
    {
        let artifact = compile_artifact_for_profile(script, PROFILE).unwrap();
        install_for_profile(&mut group, 1, &artifact, PROFILE).unwrap();
    }
    run(&mut group, &seed_script);
    let global = compartment_global(&mut group, 1).unwrap().unwrap();
    let mut heap = Heap::for_initialization(&mut group);
    let mut owner = |name: &str| {
        let Value::Object(id) = heap
            .get_property(global, &name.encode_utf16().collect::<Vec<_>>())
            .unwrap()
        else {
            panic!("missing {name}");
        };
        id
    };
    let map = owner("wm");
    let set = owner("ws");
    // Use the normal publication boundary for the common, fixed-width
    // allocation frontier before installing the background objects.
    group
        .stage_group(&[Change::Put(
            PointKey {
                space: Space::Allocation,
                key: b"object".to_vec(),
            },
            (BULK_START + TOP).to_be_bytes().to_vec(),
        )])
        .unwrap();
    commit(group, "seed");
    drop(db);

    // Trusted, out-of-band data generation. Each background endpoint is a real
    // empty object. Value framing and paired addresses follow WEAK67-POINT-1.
    let mut raw = Connection::open(path).unwrap();
    let tx = raw.transaction().unwrap();
    {
        let mut ordinary = tx
            .prepare("INSERT INTO pigiron_record VALUES (1, ?1, X'01')")
            .unwrap();
        let mut membership = tx
            .prepare("INSERT INTO pigiron_weak_membership VALUES (1, ?1, ?2)")
            .unwrap();
        let mut payload = tx
            .prepare("INSERT INTO pigiron_weak_value VALUES (1, ?1, X'00')")
            .unwrap();
        for number in BULK_START..BULK_START + size - 2 {
            let id = ObjectId::from_bytes(number.to_be_bytes());
            ordinary.execute([heap_key(1, id, &[])]).unwrap();
            let mut suffix = [0; 9];
            suffix[0] = 6;
            suffix[1..].copy_from_slice(&id.to_bytes());
            membership
                .execute(params![heap_key(0x1c, map, &suffix), [0u8, 0, 0, 1]])
                .unwrap();
            membership
                .execute(params![heap_key(0x1e, set, &suffix), [1u8]])
                .unwrap();
            payload.execute([heap_key(0x1d, map, &suffix)]).unwrap();
        }
    }
    tx.commit().unwrap();
}

fn weak_family(key: &PointKey) -> Option<u8> {
    (key.space == Space::Heap)
        .then(|| key.key.first().copied())
        .flatten()
        .filter(|prefix| (0x1c..=0x1e).contains(prefix))
}

fn within_entry_budget(trace: &Trace, probe: &Probe) -> bool {
    let mut membership = trace
        .reads
        .iter()
        .filter(|(key, _)| matches!(weak_family(key), Some(0x1c | 0x1e)));
    let mut companion = trace
        .reads
        .iter()
        .filter(|(key, _)| weak_family(key) == Some(0x1d));
    membership.next().map(|(_, width)| *width) == Some(probe.membership)
        && membership.next().is_none()
        && companion.next().map(|(_, width)| *width) == probe.companion.map(Some)
        && companion.next().is_none()
        && trace
            .writes
            .iter()
            .filter(|(key, _)| weak_family(key).is_some())
            .count()
            == probe.weak_writes
}

fn assert_work(trace: &Trace, probe: &Probe) {
    assert!(
        within_entry_budget(trace, probe),
        "{}: {trace:?}",
        probe.name
    );
    let symbol_meta = trace
        .reads
        .iter()
        .filter(|(key, _)| {
            key.space == Space::Execution && key.key.starts_with(b"script-symbol-meta/")
        })
        .map(|(_, width)| *width)
        .collect::<Vec<_>>();
    assert_eq!(
        symbol_meta,
        if probe.symbol { vec![Some(5)] } else { vec![] }
    );
    let selected = &trace
        .reads
        .iter()
        .find(|(key, _)| matches!(weak_family(key), Some(0x1c | 0x1e)))
        .unwrap()
        .0
        .key;
    assert_eq!(selected[9], if probe.symbol { 0x0c } else { 0x06 });
    if !probe.symbol {
        let ordinary_header = [&[1], &selected[10..]].concat();
        assert!(trace
            .reads
            .iter()
            .all(|(key, _)| { key.space != Space::Heap || key.key != ordinary_header }));
    }
    for (space, max_reads, max_bytes, max_writes, max_write_bytes) in [
        (Space::Root, 8, 4096, 0, 0),
        (Space::Code, 2, 16_384, 0, 0),
        (Space::Execution, 32, 4096, 8, 4096),
        (Space::Allocation, 12, 4096, 12, 4096),
        // Heap allowance combines the global, existing headers and newly
        // allocated objects. The entry families have their own exact bounds.
        (Space::Heap, 133, 16_384, 26, 5120),
    ] {
        for (points, limit, byte_limit) in [
            (&trace.reads, max_reads, max_bytes),
            (&trace.writes, max_writes, max_write_bytes),
        ] {
            let ordinary = points
                .iter()
                .filter(|(key, _)| key.space == space && weak_family(key).is_none());
            assert!(ordinary.clone().count() <= limit, "{space:?}: {trace:?}");
            let bytes: usize = ordinary
                .map(|(key, width)| 1 + key.key.len() + width.unwrap_or(0))
                .sum();
            assert!(bytes <= byte_limit, "{space:?}: {bytes}");
        }
    }
    assert!(
        trace.reads.len() <= 512 && trace.writes.len() <= 512,
        "{trace:?}"
    );
    let bytes: usize = trace
        .reads
        .iter()
        .chain(&trace.writes)
        .map(|(key, width)| 1 + key.key.len() + width.unwrap_or(0))
        .sum();
    assert!(bytes <= 262_144, "{bytes}");
    assert!(trace.artifact_lengths.len() <= 2, "{trace:?}");
}

fn wal_bytes(path: &Path) -> u64 {
    fs::metadata(path.with_extension("sqlite-wal")).map_or(0, |metadata| metadata.len())
}

#[test]
fn selected_weak_work_is_size_independent_cold_and_warm() {
    let mut small = std::collections::VecDeque::new();
    for size in [1024, TOP] {
        let original = Fixture::new();
        seed(&original.path(), size);
        let page_census = weak_pages::enabled().then(|| weak_pages::census(&original.path()));
        for probe in PROBES {
            for warm in [false, true] {
                let target = Fixture::new();
                fs::copy(original.path(), target.path()).unwrap();
                let path = target.path();
                let mut command = Command::new(env::current_exe().unwrap());
                if page_census.is_some() {
                    weak_pages::enable(&mut command, &path);
                }
                let output = command
                    .args(["--exact", "weak_workload_child", "--ignored", "--nocapture"])
                    .env("PIGIRON_WEAK_WORKLOAD_DB", target.path())
                    .env("PIGIRON_WEAK_WORKLOAD_PROBE", probe.name)
                    .env("PIGIRON_WEAK_WORKLOAD_WARM", if warm { "1" } else { "0" })
                    .output()
                    .unwrap();
                let stdout = String::from_utf8(output.stdout).unwrap();
                assert!(
                    output.status.success(),
                    "{size} {} {warm} {stdout}\n{}",
                    probe.name,
                    String::from_utf8_lossy(&output.stderr)
                );
                if let Some(census) = &page_census {
                    weak_pages::check(census, &path, size, probe.name, warm, &stdout);
                }
                let logical = stdout
                    .lines()
                    .find(|line| line.starts_with("weak-logical "))
                    .unwrap();
                let storage = stdout
                    .lines()
                    .find(|line| line.starts_with("weak-storage "))
                    .unwrap();
                println!("{size} {} warm={warm}: {logical}; {storage}", probe.name);
                if size != TOP {
                    small.push_back(logical.to_owned());
                } else {
                    assert_eq!(logical, small.pop_front().unwrap());
                }
            }
        }
    }
}

#[test]
#[ignore = "fresh-process entry for selected_weak_work_is_size_independent_cold_and_warm"]
fn weak_workload_child() {
    let path = std::path::PathBuf::from(env::var_os("PIGIRON_WEAK_WORKLOAD_DB").unwrap());
    let name = env::var("PIGIRON_WEAK_WORKLOAD_PROBE").unwrap();
    let probe = PROBES.iter().find(|probe| probe.name == name).unwrap();
    let warm = env::var("PIGIRON_WEAK_WORKLOAD_WARM").unwrap() == "1";
    weak_pages::phase(if warm { "warmup" } else { "open" });
    let store = SqliteStore::open(&path).unwrap();
    assert_eq!(store.snapshot().unwrap().unwrap().revision, "seed");
    if warm {
        let mut group = Observed::new(store.begin(Some("seed")).unwrap());
        run(&mut group, probe.script);
        assert_work(&group.trace, probe);
        group.discard().unwrap();
    }
    let baseline = if warm {
        store.work()
    } else {
        Default::default()
    };
    weak_pages::phase("delivery");
    let wal_before = wal_bytes(&path);
    let mut group = Observed::new(store.begin(Some("seed")).unwrap());
    let fuel = run(&mut group, probe.script);
    assert_work(&group.trace, probe);
    let reads = group.trace.reads.len();
    let writes = group.trace.writes.len();
    let decoded: usize = group.trace.reads.iter().map(|(_, n)| n.unwrap_or(0)).sum();
    let selected_edits: Vec<_> = group
        .trace
        .writes
        .iter()
        .filter(|(key, _)| weak_family(key).is_some())
        .cloned()
        .collect();
    let wal_staged = wal_bytes(&path);
    weak_pages::phase("commit");
    commit(group, "measured");
    let wal_committed = wal_bytes(&path);
    let work = store.work();
    assert_eq!(work.fullscan_steps - baseline.fullscan_steps, 0, "{work:?}");
    assert!(work.read_records - baseline.read_records <= 512, "{work:?}");
    assert!(work.read_bytes - baseline.read_bytes <= 262_144, "{work:?}");
    assert!(
        work.written_records - baseline.written_records <= 512,
        "{work:?}"
    );
    assert!(
        work.written_bytes - baseline.written_bytes <= 262_144,
        "{work:?}"
    );
    assert!(wal_committed.saturating_sub(wal_before) <= 262_144);
    weak_pages::phase("close");
    drop(store);
    weak_pages::phase("end");
    let wal_closed = wal_bytes(&path);
    assert_eq!(wal_closed, 0);
    println!("weak-logical fuel={fuel} probes={reads} staged={writes} decoded={decoded} rows-read={} bytes-read={} rows-written={} bytes-written={}",
        work.read_records - baseline.read_records, work.read_bytes - baseline.read_bytes,
        work.written_records - baseline.written_records, work.written_bytes - baseline.written_bytes);
    println!(
        "weak-storage vm-steps={} wal={wal_before}/{wal_staged}/{wal_committed}/{wal_closed}",
        work.vm_steps - baseline.vm_steps
    );

    if !selected_edits.is_empty() || probe.name == "map-get" {
        let edits = selected_edits
            .iter()
            .map(|(key, width)| (key.key.clone(), *width))
            .collect::<Vec<_>>();
        let mut command = Command::new(env::current_exe().unwrap());
        command.env_remove("PIGIRON_SQLITE_PAGE_PROBE");
        let physical_controls = weak_pages::enabled() && probe.name == "map-get";
        if physical_controls {
            weak_pages::enable(&mut command, &path);
        }
        let result = command
            .args([
                "--exact",
                "weak_workload_verify",
                "--ignored",
                "--nocapture",
            ])
            .env(
                "PIGIRON_WEAK_WORKLOAD_EDITS",
                serde_json::to_string(&edits).unwrap(),
            )
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}\n{}",
            String::from_utf8_lossy(&result.stdout),
            String::from_utf8_lossy(&result.stderr)
        );
        if physical_controls {
            print!(
                "weak-controls\n{}",
                String::from_utf8(result.stdout).unwrap()
            );
        }
    }
}

#[test]
#[ignore = "independent post-measurement verification and controls"]
fn weak_workload_verify() {
    let path = std::path::PathBuf::from(env::var_os("PIGIRON_WEAK_WORKLOAD_DB").unwrap());
    let name = env::var("PIGIRON_WEAK_WORKLOAD_PROBE").unwrap();
    let probe = PROBES.iter().find(|probe| probe.name == name).unwrap();
    let edits = env::var("PIGIRON_WEAK_WORKLOAD_EDITS").unwrap();
    let selected_edits: Vec<(Vec<u8>, Option<usize>)> = serde_json::from_str(&edits).unwrap();
    if !selected_edits.is_empty() {
        let reopened = SqliteStore::open(&path).unwrap();
        let head = reopened.snapshot().unwrap().unwrap();
        assert_eq!(head.revision, "measured");
        for (key, width) in selected_edits {
            let point = PointKey {
                space: Space::Heap,
                key,
            };
            let value = reopened.read(&head, &[point]).unwrap().pop().unwrap();
            assert_eq!(value.as_ref().map(Vec::len), width);
        }
    }

    // These controls run after the measured store closes. A repeated selected
    // seek can preserve zero full-scan steps while exceeding the probe bound.
    if probe.name == "map-get" {
        let store = SqliteStore::open(&path).unwrap();
        let mut group = Observed::new(store.begin(Some("measured")).unwrap());
        run(&mut group, probe.script);
        let key = group
            .trace
            .reads
            .iter()
            .find(|(key, _)| weak_family(key) == Some(0x1c))
            .unwrap()
            .0
            .clone();
        weak_pages::phase("repeat");
        for _ in 0..64 {
            group.read_bounded(&key, 4).unwrap();
        }
        assert!(!within_entry_budget(&group.trace, probe));
        group.discard().unwrap();
        drop(store);

        let raw = Connection::open(&path).unwrap();
        weak_pages::phase("scan");
        let mut scan = raw
            .prepare(
                "SELECT count(*) FROM (
                    SELECT value FROM pigiron_weak_membership LIMIT 1025
                ) WHERE length(value)=4",
            )
            .unwrap();
        let _: u64 = scan.query_row([], |row| row.get(0)).unwrap();
        assert!(scan.get_status(StatementStatus::FullscanStep) >= 1024);
        weak_pages::phase("end");
    }
}
