//! Growth-class gate for `FinalizationRegistry`: `unregister` removes the
//! cells carrying its token, and the cleanup removes each dead cell, in time
//! proportional to the cells removed, not to every cell the registry holds.
//! A run of `n` unregisters, or a cleanup of `n` dead cells, must take less
//! than 2.5x as long when `n` doubles, the policy of `scaling_bench.rs`; a
//! per-call scan of the cells made both quadratic (about 3.5x per doubling).
//! The computrons, which never saw the scan, stay linear and deterministic.
//! `#[ignore]`d: run explicitly, in release mode —
//!
//! ```sh
//! cargo test --release -p ironhorse-vm --test finalization_registry_scaling -- --ignored --nocapture
//! ```
use ironhorse_vm::{parse_symbols, Interp};
use std::time::Instant;

const ROUNDS: usize = 6;

fn compiled(source: &str) -> (Vec<u8>, Vec<ironhorse_vm::SymbolName>) {
    let (code, symbols) = ironhorse_compile::compile_atoms(source).expect("fixture compiles");
    (code, parse_symbols(&symbols))
}

/// The median seconds and the computrons of one crank running
/// `n` registrations, each with its own token, then `n` unregisters.
fn unregister_run(n: usize) -> (f64, u64) {
    let (code, names) = compiled(&format!(
        "var r = new FinalizationRegistry(function () {{}}); var t = []; \
         for (var i = 0; i < {n}; i++) {{ var o = {{}}; t.push(o); r.register(o, i, o); }} \
         var removed = 0; \
         for (var i = 0; i < {n}; i++) {{ if (r.unregister(t[i])) removed++; }} removed"
    ));
    let mut times = Vec::new();
    let mut meter = None;
    for round in 0..ROUNDS {
        let mut machine = Interp::new();
        machine.link_intrinsics(&names);
        let start = Instant::now();
        let outcome = machine.run(&code);
        let elapsed = start.elapsed().as_secs_f64();
        assert!(outcome.completed, "{:?}", outcome.halt);
        assert_eq!(outcome.result, n.to_string());
        if let Some(previous) = meter {
            assert_eq!(outcome.computrons, previous, "deterministic meter");
        }
        meter = Some(outcome.computrons);
        if round > 0 {
            times.push(elapsed);
        }
    }
    times.sort_by(f64::total_cmp);
    (times[times.len() / 2], meter.unwrap())
}

/// The median seconds and the computrons of the crank whose job boundary
/// runs the cleanup for `n` cells whose targets a collection found dead.
fn cleanup_run(n: usize) -> (f64, u64) {
    let (setup, setup_names) = compiled(&format!(
        "var count = 0; var r = new FinalizationRegistry(function () {{ count++; }}); \
         for (var i = 0; i < {n}; i++) {{ r.register({{}}, i); }} 0"
    ));
    let (code, names) = compiled("0");
    let mut times = Vec::new();
    let mut meter = None;
    for round in 0..ROUNDS {
        let mut machine = Interp::new();
        machine.link_intrinsics(&setup_names);
        assert!(machine.run(&setup).completed);
        machine.collect_garbage().unwrap();
        assert!(machine.finalization_cleanup_pending());
        let code = machine.relink_crank(&code, &names).unwrap();
        let start = Instant::now();
        let outcome = machine.run(&code);
        let elapsed = start.elapsed().as_secs_f64();
        assert!(outcome.completed, "{:?}", outcome.halt);
        assert!(!machine.finalization_cleanup_pending());
        if let Some(previous) = meter {
            assert_eq!(outcome.computrons, previous, "deterministic meter");
        }
        meter = Some(outcome.computrons);
        if round > 0 {
            times.push(elapsed);
        }
    }
    times.sort_by(f64::total_cmp);
    (times[times.len() / 2], meter.unwrap())
}

#[test]
#[ignore = "growth-class benchmark: run explicitly in --release"]
fn unregister_and_cleanup_scale_linearly() {
    assert!(!cfg!(debug_assertions), "scaling requires --release");
    let mut failures = Vec::new();
    for (name, run) in [
        ("unregister", unregister_run as fn(usize) -> (f64, u64)),
        ("cleanup", cleanup_run),
    ] {
        let mut previous: Option<(f64, u64)> = None;
        for n in [10_000, 20_000, 40_000] {
            let current = run(n);
            println!(
                "SCALING finalization_{name} n={n} seconds={:.9} computrons={}",
                current.0, current.1
            );
            if let Some(old) = previous {
                let time_ratio = current.0 / old.0;
                let meter_ratio = current.1 as f64 / old.1 as f64;
                println!(
                    "SCALING_RATIO finalization_{name} n={n} time={time_ratio:.3} meter={meter_ratio:.3}"
                );
                if time_ratio >= 2.5 || meter_ratio >= 2.5 {
                    failures.push(format!(
                        "{name} n={n}: time {time_ratio:.3}x, computrons {meter_ratio:.3}x"
                    ));
                }
            }
            previous = Some(current);
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}
