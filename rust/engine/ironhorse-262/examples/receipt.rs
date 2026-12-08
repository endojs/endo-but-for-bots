//! Resource receipt for one guest program (security-lane measurement).
//!
//! Prints a program's metered cost (computrons, dispatched opcodes, raw 16.16
//! meter index), its completion/halt, its rendered result, and the host's peak
//! resident set, so a security job can compare charge against host wall time
//! and host memory at the engine boundary without running the XS differential.
//! It runs the plain script host (`ironhorse_262::run_script_source`): compile
//! the source to bytecode and symbols, then run on a fresh interpreter. It
//! never calls XS, but `ironhorse-262` links `xs-oracle`, so building it still
//! needs the `c/moddable` sources.
//!
//!   cargo run --release -p ironhorse-262 --example receipt -- path/to/prog.js
//!
//! Every field but `run_ms` and `maxrss_kb` is deterministic: the same source
//! prints the same cost, halt and result in every process.
//! `tests/receipt_example_smoke.rs` pins the output shape.

use std::time::Instant;

/// The process's peak resident set in kilobytes (`VmHWM` in
/// `/proc/self/status`), or -1 where that file is absent (not Linux).
fn maxrss_kb() -> i64 {
    std::fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|status| {
            status
                .lines()
                .find_map(|line| line.strip_prefix("VmHWM:"))
                .and_then(|rest| rest.trim().trim_end_matches("kB").trim().parse().ok())
        })
        .unwrap_or(-1)
}

fn main() {
    let path = std::env::args().nth(1).unwrap_or_else(|| {
        eprintln!("usage: receipt <file.js>");
        std::process::exit(2);
    });
    let source = std::fs::read_to_string(&path).expect("read source");

    let t = Instant::now();
    let outcome = match ironhorse_262::run_script_source(&source) {
        Ok(o) => o,
        Err(e) => {
            println!("compile_error={}", ironhorse_262::compile_failure_name(&e));
            println!("compile_error_kind={:?}", e.kind);
            return;
        }
    };
    let run_ms = t.elapsed().as_secs_f64() * 1000.0;

    println!("computrons={}", outcome.computrons);
    println!("computrons_this_run={}", outcome.computrons_this_run);
    println!("dispatched={}", outcome.dispatched);
    println!("meter_raw={}", outcome.meter_raw);
    println!("completed={}", outcome.completed);
    println!("result={:?}", outcome.result);
    println!("halt={:?}", outcome.halt);
    println!("run_ms={:.3}", run_ms);
    println!("maxrss_kb={}", maxrss_kb());
}
