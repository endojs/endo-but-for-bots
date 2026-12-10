//! Native hardening pilot. Run the ignored drivers with the release profile
//! and `--features ironhorse-vm/consensus`.

use std::{path::Path, process::Command, time::Instant};

use ironhorse_snapshot::format::IRONHORSE_FORMAT_VERSION;
use ironhorse_snapshot::machine::{begin_store_session, checkpoint_to_store, resume_from_store};
use ironhorse_snapshot::store::{HeapStore, STORE_SCHEMA_VERSION};
use ironhorse_snapshot::Signature;
use ironhorse_store_sqlite::SqliteHeapStore;
use ironhorse_vm::snapshot_api::ROW_SCHEMA_VERSION;
use ironhorse_vm::{parse_symbols, Halt, Interp, RunOutcome, COST_TABLE_VERSION, MATH_PROVIDER};

#[path = "native_view/checks.rs"]
mod checks;
mod common;

const MIB: usize = 1024 * 1024;
const STEP_LIMIT: u64 = 1_000_000_000;
const RECEIPT_LIMIT: u64 = 1_000_000_000;
const CHECK_INTERVAL: u64 = 1024;
const SLOT_LIMIT: u32 = 1_000_000;
const CHUNK_LIMIT: usize = 256 * MIB;
const PARTIAL_CONTROL_EDGES: usize = 1024;
const EMPTY: &str = "'use strict'; 'ok';";
const CHILD_ENV: &str = "IRONHORSE_NATIVE_VIEW_TEST_PHASE";

#[derive(Clone, Copy, Debug)]
struct Case {
    size: usize,
    subview: bool,
    dense: bool,
    edges: usize,
}

impl Case {
    fn seed(self) -> Interp {
        let mut vm = Interp::new();
        vm.set_slot_ceiling(SLOT_LIMIT).unwrap();
        vm.set_chunk_ceiling(CHUNK_LIMIT).unwrap();
        let source = checks::seed(self.size, self.subview, self.dense, self.edges);
        let seed = execute(&mut vm, &source, true, RECEIPT_LIMIT, "seed");
        require_success(&seed, RECEIPT_LIMIT, "seed");
        vm
    }
}

fn sig() -> Signature {
    Signature::new("ironhorse-native-view-pilot-v1")
}

fn execute(vm: &mut Interp, source: &str, first: bool, limit: u64, phase: &str) -> RunOutcome {
    let (code, symbols) = ironhorse_compile::compile_atoms(source).expect("check compiles");
    let symbols = parse_symbols(&symbols);
    let runnable = if first {
        vm.link_intrinsics(&symbols);
        code
    } else {
        vm.relink_crank(&code, &symbols).expect("check relinks")
    };
    assert_eq!(vm.slots().ceiling(), SLOT_LIMIT);
    assert_eq!(vm.chunks().ceiling(), CHUNK_LIMIT);
    let slots = vm.slots().live_count();
    let chunks = vm.chunks().byte_size();
    let start_raw = vm.meter_index();
    // The callback sees the rounded absolute index. Account for its initial
    // fractional part so it cannot refuse a valid relative whole receipt.
    let ceiling = (start_raw >> 16) + limit + u64::from(start_raw & 0xffff != 0);
    vm.rearm_meter(CHECK_INTERVAL, Box::new(move |index| index <= ceiling));
    let started = Instant::now();
    let out = vm.run_bounded(&runnable, STEP_LIMIT);
    assert_eq!(out.meter_raw_this_run, out.meter_raw - start_raw);
    assert_eq!(out.computrons_this_run, out.meter_raw_this_run >> 16);
    // Net arena changes are diagnostics. Scratch and traversed edges require
    // separate instrumentation. The measured delivery excludes compile/link.
    eprintln!(
        "native-view pid={} phase={phase} elapsed_us={} completed={} halt={:?} \
         raw_16_16={} whole={} remaining={} dispatched={} step_limit={STEP_LIMIT} \
         receipt_limit={limit} periodic_interval={CHECK_INTERVAL} slot_limit={SLOT_LIMIT} \
         chunk_limit={CHUNK_LIMIT} live_slots={slots}->{} chunk_bytes={chunks}->{}",
        std::process::id(),
        started.elapsed().as_micros(),
        out.completed,
        out.halt,
        out.meter_raw_this_run,
        out.computrons_this_run,
        limit.saturating_sub(out.computrons_this_run),
        out.dispatched_this_run,
        vm.slots().live_count(),
        vm.chunks().byte_size(),
    );
    out
}

fn require_success(out: &RunOutcome, limit: u64, phase: &str) {
    assert!(
        out.completed,
        "{phase}: VM halt {:?}, guest result {:?}",
        out.halt, out.result
    );
    assert_eq!(out.result, "ok", "{phase}: guest assertion");
    assert!(
        out.computrons_this_run <= limit,
        "{phase}: host receipt budget exhausted"
    );
}

fn run_check(vm: &mut Interp, source: &str, phase: &str) -> RunOutcome {
    let out = execute(vm, source, false, RECEIPT_LIMIT, phase);
    require_success(&out, RECEIPT_LIMIT, phase);
    out
}

fn record(phase: &str, started: Instant, path: &Path) {
    let file_bytes = std::fs::metadata(path).unwrap().len();
    let wal_path = path.with_file_name(format!(
        "{}-wal",
        path.file_name().unwrap().to_str().unwrap()
    ));
    let wal_bytes = std::fs::metadata(wal_path).map_or(0, |m| m.len());
    eprintln!(
        "native-view pid={} phase={phase} elapsed_us={} file_bytes={file_bytes} wal_bytes={wal_bytes}",
        std::process::id(), started.elapsed().as_micros(),
    );
}

fn child(phase: &str, path: &Path, limit: u64) -> Option<(u64, u64)> {
    let out = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "native_view_child", "--ignored", "--nocapture"])
        .env(CHILD_ENV, phase)
        .env("IRONHORSE_NATIVE_VIEW_TEST_PATH", path)
        .env("IRONHORSE_NATIVE_VIEW_TEST_LIMIT", limit.to_string())
        .output()
        .expect("spawn fresh SQLite child");
    let stderr = String::from_utf8(out.stderr).expect("child diagnostic UTF-8");
    eprint!("{stderr}");
    assert!(
        out.status.success(),
        "SQLite child {phase}: {}\n{}",
        out.status,
        String::from_utf8_lossy(&out.stdout),
    );
    assert_eq!(
        stderr
            .lines()
            .filter(|line| line.starts_with("native-view-child-ok "))
            .collect::<Vec<_>>(),
        [format!("native-view-child-ok {phase}")],
        "fresh process completed the requested phase"
    );
    stderr.lines().find_map(|line| {
        line.strip_prefix("native-view-receipt ").map(|receipt| {
            let (raw, whole) = receipt.split_once(' ').unwrap();
            (raw.parse().unwrap(), whole.parse().unwrap())
        })
    })
}

#[test]
#[ignore = "subprocess entry point"]
fn native_view_child() {
    let Ok(phase) = std::env::var(CHILD_ENV) else {
        eprintln!("native-view child entry point requires a driver");
        return;
    };
    let path =
        std::path::PathBuf::from(std::env::var_os("IRONHORSE_NATIVE_VIEW_TEST_PATH").unwrap());
    let limit = std::env::var("IRONHORSE_NATIVE_VIEW_TEST_LIMIT")
        .unwrap()
        .parse::<u64>()
        .unwrap();
    let started = Instant::now();
    let mut store = SqliteHeapStore::open(&path).unwrap();
    let mut session = resume_from_store(&store, &sig()).unwrap();
    let before = store.manifest().unwrap();
    record("sqlite-reopen", started, &path);
    match phase.as_str() {
        "short" | "exact" => {
            assert_eq!(before.epoch, 1);
            let vm = session.machine_mut();
            let out = execute(vm, checks::harden(), false, limit, &phase);
            eprintln!(
                "native-view-receipt {} {}",
                out.meter_raw_this_run, out.computrons_this_run
            );
            if phase == "short" {
                if out.completed {
                    assert_eq!(out.result, "ok");
                    assert_eq!(out.computrons_this_run, limit + 1, "host receipt refusal");
                    run_check(vm, checks::verify(), "staged-after-receipt-refusal");
                    eprintln!("native-view refusal=host-receipt partial-traversal=unobserved");
                } else {
                    assert!(matches!(out.halt, Halt::MeterAbort), "{:?}", out.halt);
                    eprintln!("native-view refusal=vm-meter partial-traversal=unobserved");
                }
                assert_eq!(store.manifest().unwrap(), before, "refusal preserved head");
            } else {
                require_success(&out, limit, "exact");
                assert_eq!(out.computrons_this_run, limit, "exact whole receipt");
                let started = Instant::now();
                assert_eq!(
                    checkpoint_to_store(&mut session, &sig(), &mut store).unwrap(),
                    2
                );
                assert_eq!(store.manifest().unwrap().epoch, 2);
                record("sqlite-publish", started, &path);
            }
        }
        "partial" => {
            assert_eq!(before.epoch, 1);
            let vm = session.machine_mut();
            let out = execute(vm, checks::harden(), false, limit, "partial");
            assert!(!out.completed);
            assert!(matches!(out.halt, Halt::MeterAbort), "{:?}", out.halt);
            // The aborted machine is disposable. Read its guest graph to
            // distinguish an interrupted traversal from a completed one.
            let staged = execute(
                vm,
                r#"'use strict';
                {
                    const f = globalThis.__ihU8hFixture;
                    let frozen = 0;
                    for (const entry of f.extra) {
                        if (Object.isFrozen(entry[1])) frozen += 1;
                    }
                    if (Object.isExtensible(f.view)) throw new Error('view is still extensible');
                    frozen;
                }"#,
                false,
                RECEIPT_LIMIT,
                "staged-verify-partial-traversal",
            );
            assert!(staged.completed, "{:?}: {}", staged.halt, staged.result);
            assert!(staged.computrons_this_run <= RECEIPT_LIMIT);
            let frozen: usize = staged.result.parse().expect("frozen descendant count");
            let total = PARTIAL_CONTROL_EDGES - 1;
            assert!(
                (1..total).contains(&frozen),
                "expected a partly frozen graph"
            );
            eprintln!("native-view staged_frozen_children={frozen} staged_total_children={total}");
            assert_eq!(store.manifest().unwrap(), before, "VM abort preserved head");
        }
        "seed" => {
            assert_eq!(before.epoch, 1);
            run_check(session.machine_mut(), EMPTY, "sqlite-empty-delivery");
            run_check(
                session.machine_mut(),
                checks::verify_seed(),
                "reopened-seed",
            );
            assert_eq!(store.manifest().unwrap(), before);
        }
        "verify" => {
            assert_eq!(before.epoch, 2);
            run_check(session.machine_mut(), checks::verify(), "reopened-verify");
            assert_eq!(store.manifest().unwrap(), before);
        }
        other => panic!("unknown native-view child phase {other}"),
    }
    let started = Instant::now();
    drop(session);
    store.close().unwrap();
    record("sqlite-close", started, &path);
    eprintln!("native-view-child-ok {phase}");
}

fn exercise(case: Case) -> u64 {
    eprintln!("native-view case {case:?}");
    let dir = common::TempDir::new("ironhorse-sqlite-native-view");
    let seed_path = dir.join("seed.sqlite");
    let trial_path = dir.join("trial.sqlite");
    let mut baseline = case.seed();
    let expected = run_check(&mut baseline, checks::harden(), "memory-harden");
    run_check(&mut baseline, checks::verify(), "memory-verify");
    drop(baseline);
    let empty = run_check(&mut case.seed(), EMPTY, "memory-empty-delivery");
    eprintln!(
        "native-view empty_raw={} harden_raw={}",
        empty.meter_raw_this_run, expected.meter_raw_this_run
    );

    let mut store = SqliteHeapStore::open(&seed_path).unwrap();
    let seed = case.seed();
    let started = Instant::now();
    let session = begin_store_session(seed, &sig(), &mut store)
        .map_err(|(_, err)| err)
        .expect("publish seed");
    assert_eq!(session.epoch(), 1);
    record("sqlite-seed-publish", started, &seed_path);
    let started = Instant::now();
    drop(session);
    store.close().unwrap();
    record("sqlite-seed-close", started, &seed_path);
    let started = Instant::now();
    std::fs::copy(&seed_path, &trial_path).expect("copy closed SQLite seed");
    record("sqlite-closed-seed-copy", started, &trial_path);
    let exact = expected.computrons_this_run;
    if case.edges == PARTIAL_CONTROL_EDGES {
        child("partial", &trial_path, exact / 2);
        child("seed", &trial_path, RECEIPT_LIMIT);
    }
    let short = child("short", &trial_path, exact.checked_sub(1).unwrap());
    assert!(short.is_some(), "short child did not report attempted fuel");
    child("seed", &trial_path, RECEIPT_LIMIT);
    let reopened = child("exact", &trial_path, exact).expect("exact child receipt");
    assert_eq!(
        reopened,
        (expected.meter_raw_this_run, exact),
        "resumed fuel"
    );
    child("verify", &trial_path, RECEIPT_LIMIT);
    expected.meter_raw_this_run
}

fn matrix(geometries: &[(usize, bool)]) {
    eprintln!(
        "native-view meter={COST_TABLE_VERSION:?} container={IRONHORSE_FORMAT_VERSION} \
         row={ROW_SCHEMA_VERSION} store={STORE_SCHEMA_VERSION} sqlite={} math={MATH_PROVIDER} \
         missing_probes=indexed_enumeration,indexed_materialization,indexed_name_interns,\
         indexed_payload_reads,backing_walk,scratch_allocations,ordinary_edges,physical_io",
        rusqlite::version(),
    );
    for edges in [0, 1] {
        let mut reference = None;
        for &(size, subview) in geometries {
            for dense in [false, true] {
                let case = Case {
                    size,
                    subview,
                    dense,
                    edges,
                };
                let raw = exercise(case);
                let expected = reference.get_or_insert(raw);
                assert_eq!(
                    raw, *expected,
                    "size- and population-independent fuel: {case:?}"
                );
            }
        }
    }
}

#[test]
#[ignore = "opt-in native pilot, including stock red control"]
fn native_view_small() {
    matrix(&[(8, false), (MIB, false)]);
    let case = Case {
        size: 8,
        subview: false,
        dense: false,
        edges: 1,
    };
    let few = exercise(case);
    let many = exercise(Case {
        edges: PARTIAL_CONTROL_EDGES,
        ..case
    });
    assert!(many > few, "ordinary descriptor edges must increase fuel");
}

#[test]
#[ignore = "100 MiB native qualification matrix"]
fn native_view_large() {
    matrix(&[(8, false), (MIB, false), (8, true), (100 * MIB, false)]);
}
