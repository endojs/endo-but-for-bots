//! Oracle-free resource receipt for one guest program (security-lane measurement).
//!
//! Prints a program's metered cost (computrons, dispatched opcodes, raw 16.16
//! meter index), its completion/halt, its rendered result, and the host's peak
//! resident set, so a security job can compare charge against host wall time
//! and host memory at the engine boundary without the XS differential. It runs
//! the plain script host (`ironhorse_262::run_script_source`): compile the
//! source to bytecode and symbols, then run on a fresh interpreter.
//!
//!   cargo run --release -p ironhorse-262 --example receipt -- path/to/prog.js
//!
//! Deterministic fields (everything but `run_ms`/`maxrss_kb`) are a stable
//! receipt: two runs in two processes must print identical cost, halt and
//! result (see `tests/two_process_determinism.rs`).

use std::time::Instant;

fn maxrss_kb() -> i64 {
    // getrusage(RUSAGE_SELF).ru_maxrss, in kilobytes on Linux.
    #[repr(C)]
    struct Timeval {
        sec: i64,
        usec: i64,
    }
    #[repr(C)]
    struct Rusage {
        utime: Timeval,
        stime: Timeval,
        maxrss: i64,
        rest: [i64; 14],
    }
    extern "C" {
        fn getrusage(who: i32, usage: *mut Rusage) -> i32;
    }
    let mut u: Rusage = unsafe { core::mem::zeroed() };
    unsafe {
        getrusage(0, &mut u as *mut Rusage);
    }
    u.maxrss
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
