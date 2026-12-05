//! Hardened closure objects: frozen objects that share one fixed pattern of
//! methods, each method a closure over its own instance's state.
//! See `benches/README.md` § Hardened closure objects.
use ironhorse_vm::value::{Kind, SlotIndex};
use std::collections::BTreeMap;
use std::time::Instant;

const WORKLOAD: &str = include_str!("../../benches/hardened-closures/workload.js");
const SIZES: [u32; 3] = [1_000, 10_000, 100_000];
const CONTROL_SIZE: u32 = 10_000;
const PHASES: [&str; 4] = ["construct", "calls", "poly", "churn"];
const CONTROLS: [&str; 3] = ["unfrozen", "class", "record"];
// One warmup round and seven measured rounds, alternating which engine runs
// first, as in `xs_performance_bench`.
const ROUNDS: usize = 8;
// XS takes time quadratic in the number of retained closure objects (two
// minutes for one construct run at 100,000), so above this size its oracle run
// is its only sample.
const XS_SAMPLED_MAX: u32 = 10_000;

fn source(variant: &str, phase: &str, size: u32) -> String {
    format!("var VARIANT = '{variant}', PHASE = '{phase}', SIZE = {size};\n{WORKLOAD}")
}

fn median(values: &[f64]) -> f64 {
    let mut sorted = values.to_vec();
    sorted.sort_by(f64::total_cmp);
    sorted[sorted.len() / 2]
}

/// A fresh Iron Horse machine whose slot ceiling admits the largest size.
/// The default ceiling (`DEFAULT_SLOT_CEILING`, one million slots) holds about
/// fourteen thousand of these objects, and nothing is collected within a run.
fn machine() -> ironhorse_vm::Interp {
    let mut machine = ironhorse_vm::Interp::new();
    machine
        .set_slot_ceiling(ironhorse_vm::value::CONSENSUS_MAX_SLOT_CEILING)
        .expect("the consensus ceiling is admissible");
    machine
}

/// Execution time of one fresh Iron Horse machine, including intrinsic linking
/// and excluding compilation and machine creation.
fn ironhorse_ms(code: &[u8], names: &[u8], expected: &str) -> f64 {
    let mut machine = machine();
    let symbols = ironhorse_vm::parse_symbols(names);
    let started = Instant::now();
    machine.link_intrinsics(&symbols);
    let outcome = machine.run(code).host_coerced();
    let elapsed = started.elapsed().as_secs_f64() * 1e3;
    assert!(outcome.completed, "{outcome:?}");
    assert_eq!(outcome.result, expected);
    elapsed
}

/// XS execution time, which includes script preparation and excludes parsing.
fn xs_ms(source: &str, expected: &str) -> f64 {
    let (outcome, timing) = xs_oracle::run_timed(source).expect("XS starts");
    assert!(
        outcome.completed && !outcome.result_truncated,
        "{outcome:?}"
    );
    assert_eq!(outcome.result, expected);
    timing.execute_ns as f64 / 1e6
}

fn kind_name(kind: Kind) -> &'static str {
    match kind {
        Kind::Instance => "instance",
        Kind::Closure => "closure",
        Kind::EnvReference => "env_reference",
        Kind::Reference => "reference",
        Kind::Property => "property",
        Kind::Undefined
        | Kind::Null
        | Kind::Boolean
        | Kind::Integer
        | Kind::Number
        | Kind::Uninitialized => "scalar",
        Kind::String | Kind::Symbol | Kind::BigInt | Kind::At => "other",
    }
}

/// Live slots by kind.
fn census(machine: &ironhorse_vm::Interp) -> BTreeMap<&'static str, i64> {
    let slots = machine.slots();
    let mut counts = BTreeMap::new();
    for index in 0..slots.capacity() {
        if !slots.is_free_index(SlotIndex(index)) {
            *counts
                .entry(kind_name(slots.get(SlotIndex(index)).kind))
                .or_insert(0) += 1;
        }
    }
    counts
}

/// The live slots and chunk bytes a run adds to a freshly linked machine, and
/// the run's computrons. Nothing is collected within a run, so for churn these
/// count every instance made, not the ones alive at the end.
struct Footprint {
    computrons: u64,
    slots_by_kind: BTreeMap<&'static str, i64>,
    live_slots: i64,
    chunk_bytes: i64,
}

fn ironhorse_footprint(code: &[u8], names: &[u8], expected: &str) -> Footprint {
    let mut machine = machine();
    machine.link_intrinsics(&ironhorse_vm::parse_symbols(names));
    let before = census(&machine);
    let live_before = i64::from(machine.slots().live_count());
    let chunks_before = machine.chunks().byte_size() as i64;
    let outcome = machine.run(code).host_coerced();
    assert!(outcome.completed, "{outcome:?}");
    assert_eq!(outcome.result, expected);
    let mut slots_by_kind = census(&machine);
    for (kind, count) in &before {
        *slots_by_kind.entry(kind).or_insert(0) -= count;
    }
    let live_slots = i64::from(machine.slots().live_count()) - live_before;
    let chunk_bytes = machine.chunks().byte_size() as i64 - chunks_before;
    Footprint {
        computrons: outcome.computrons_this_run,
        slots_by_kind,
        live_slots,
        chunk_bytes,
    }
}

struct Measurement {
    ironhorse_ms: f64,
    xs_ms: f64,
}

fn measure(variant: &str, phase: &str, size: u32) -> Measurement {
    let source = source(variant, phase, size);
    let (code, names) = ironhorse_compile::compile_atoms_with(&source, false).unwrap();
    // XS is the oracle: its result is the expectation for Iron Horse.
    let (oracle, oracle_timing) = xs_oracle::run_timed(&source).expect("XS starts");
    assert!(
        oracle.completed,
        "{variant}/{phase}/{size}: {}",
        oracle.error
    );
    let expected = oracle.result.clone();
    assert!(
        expected.starts_with(&format!("{variant}:{phase}:{size}:")),
        "{expected}"
    );
    let footprint = ironhorse_footprint(&code, &names, &expected);

    let mut ironhorse = Vec::new();
    let mut xs = Vec::new();
    for round in 0..ROUNDS {
        if size > XS_SAMPLED_MAX {
            let b = ironhorse_ms(&code, &names, &expected);
            if round != 0 {
                ironhorse.push(b);
            }
            continue;
        }
        let (a, b) = if round % 2 == 0 {
            let a = xs_ms(&source, &expected);
            (a, ironhorse_ms(&code, &names, &expected))
        } else {
            let b = ironhorse_ms(&code, &names, &expected);
            (xs_ms(&source, &expected), b)
        };
        if round != 0 {
            xs.push(a);
            ironhorse.push(b);
        }
    }
    if xs.is_empty() {
        xs.push(oracle_timing.execute_ns as f64 / 1e6);
    }
    let measurement = Measurement {
        ironhorse_ms: median(&ironhorse),
        xs_ms: median(&xs),
    };
    let digest = expected.rsplit(':').next().unwrap();
    println!(
        "HARDENED_CLOSURES {variant} {phase} {size} digest={digest} \
         ironhorse_ms={:.3} xs_ms={:.3} ratio={:.3} \
         ironhorse_computrons={} xs_computrons={} \
         ironhorse_live_slots={} ironhorse_chunk_bytes={} \
         ironhorse_slots_by_kind={:?} xs_heap_slots={} xs_chunk_bytes={}",
        measurement.ironhorse_ms,
        measurement.xs_ms,
        measurement.ironhorse_ms / measurement.xs_ms,
        footprint.computrons,
        oracle.computrons,
        footprint.live_slots,
        footprint.chunk_bytes,
        footprint.slots_by_kind,
        oracle.heap_count,
        oracle.chunks_size,
    );
    println!(
        "HARDENED_CLOSURES_SAMPLES {variant} {phase} {size} ironhorse={ironhorse:?} xs={xs:?}"
    );
    measurement
}

#[test]
#[ignore = "hardened closure benchmark: run serially in release mode"]
fn hardened_closure_objects() {
    assert!(!cfg!(debug_assertions), "release measurements only");
    // Every variant's empty run, the subject at every size, and the controls
    // at one size. `HARDENED_CLOSURES_ONLY` keeps the cases whose
    // `variant/phase/size/` starts with it, such as `record`, `closures/churn`
    // or `closures/construct/1000/`.
    let mut cases = Vec::new();
    for variant in ["closures"].into_iter().chain(CONTROLS) {
        cases.push((variant, "empty", 0));
        let sizes: &[u32] = if variant == "closures" {
            &SIZES
        } else {
            &[CONTROL_SIZE]
        };
        for &size in sizes {
            for phase in PHASES {
                cases.push((variant, phase, size));
            }
        }
    }
    let only = std::env::var("HARDENED_CLOSURES_ONLY").unwrap_or_default();
    let mut at_control_size = BTreeMap::new();
    for (variant, phase, size) in cases {
        if !format!("{variant}/{phase}/{size}/").starts_with(&only) {
            continue;
        }
        let measurement = measure(variant, phase, size);
        if size == CONTROL_SIZE || phase == "empty" {
            at_control_size.insert((variant, phase), measurement);
        }
    }

    // The headline: the closure workload against each control, net of each
    // variant's empty run, at the control size.
    let net = |variant: &'static str, phase: &'static str| {
        let run = at_control_size.get(&(variant, phase))?;
        let empty = at_control_size.get(&(variant, "empty"))?;
        Some((
            run.ironhorse_ms - empty.ironhorse_ms,
            run.xs_ms - empty.xs_ms,
        ))
    };
    for phase in PHASES {
        let Some((closures_ironhorse, closures_xs)) = net("closures", phase) else {
            continue;
        };
        for control in CONTROLS {
            if let Some((control_ironhorse, control_xs)) = net(control, phase) {
                println!(
                    "HARDENED_CLOSURES_RATIO {phase} closures/{control} size={CONTROL_SIZE} \
                     ironhorse={:.3} xs={:.3}",
                    closures_ironhorse / control_ironhorse,
                    closures_xs / control_xs,
                );
            }
        }
    }
}
