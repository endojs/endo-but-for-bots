//! SES `harden` of a large `Uint8Array` on Ironhorse: the inbound-frame
//! shape a vat hardens for every message it receives
//! (`harden({ done: false, value: bytes })`).
//!
//! Runs the real SES boot (`packages/thixotrope/dist-ironhorse/boot.js`,
//! whose prologue deletes the native `harden` so SES installs its own, the
//! one `packages/ses/src/make-hardener.js` builds) and then hardens 64 KiB,
//! 256 KiB and 1 MiB views, on a fresh machine and on one whose 16-bit
//! property key table is full. Each harden must succeed, must mint no
//! property name, and must stay inside the Thixotrope worker's default slot
//! ceiling (`packages/thixotrope/src/ironhorse/ironhorse-limits.js`).
//!
//! Each harden used to name every index in the key table (a 64 KiB view
//! exhausted it) and then to allocate about ten slots per byte, so that a
//! 256 KiB view halted `HeapExhausted` at the worker's ceiling. What remains
//! per byte is the one `Reflect.ownKeys` snapshot the purely indexed fast path
//! keeps (`designs/hardener-indexed-cardinality.md`), which this test bounds
//! and prints.
//!
//! Set `IRONHORSE_HARDEN_BYTES_REPORT=1` to print the measurements without
//! asserting them (how the baseline numbers in the pull request were taken).
mod common;
use common::TestCompiler;

use ironhorse_vm::{parse_symbols, Interp, RunOutcome};

const SIZES: [usize; 3] = [64 * 1024, 256 * 1024, 1024 * 1024];

/// The Thixotrope worker's default `slotCeiling`.
const WORKER_SLOT_CEILING: u32 = 1_000_000;
/// The Thixotrope worker's default `crankBudget`, in computrons.
const WORKER_CRANK_BUDGET: u64 = 10_000_000;
/// The Thixotrope worker's default `chunkCeiling`.
const WORKER_CHUNK_CEILING: usize = 256 * 1024 * 1024;

struct Cranks {
    machine: Interp,
}

impl Cranks {
    fn new() -> Self {
        let mut machine = Interp::new();
        machine.set_source_compiler(std::rc::Rc::new(TestCompiler));
        // The Thixotrope worker's default heap ceilings.
        machine
            .set_slot_ceiling(WORKER_SLOT_CEILING)
            .expect("slot ceiling");
        machine
            .set_chunk_ceiling(WORKER_CHUNK_CEILING)
            .expect("chunk ceiling");
        Cranks { machine }
    }

    fn run(&mut self, source: &str) -> RunOutcome {
        let machine = &mut self.machine;
        let (code, symbols) =
            ironhorse_compile::compile_atoms_goal(source, ironhorse_compile::Goal::Script, false)
                .expect("compiles");
        let names = parse_symbols(&symbols);
        let code = if machine.program_symbol_names().is_empty() {
            machine.link_intrinsics(&names);
            code
        } else {
            machine.relink_crank(&code, &names).expect("relinks")
        };
        machine.run(&code)
    }

    fn eval(&mut self, source: &str) -> String {
        let outcome = self.run(source);
        assert!(outcome.completed, "{source:.80}: {:?}", outcome.halt);
        outcome.result
    }

    fn names(&self) -> usize {
        self.machine.program_symbol_names().len()
    }
}

fn on_big_stack<F: FnOnce() + Send + 'static>(f: F) {
    std::thread::Builder::new()
        .stack_size(ironhorse_vm::NATIVE_STACK_BYTES)
        .spawn(f)
        .unwrap()
        .join()
        .unwrap();
}

fn ses_boot() -> Option<String> {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../packages/thixotrope/dist-ironhorse/boot.js"
    );
    match std::fs::read_to_string(path) {
        Ok(source) => Some(source),
        Err(_) => {
            assert!(
                std::env::var_os("IRONHORSE_SES_SHIM_REQUIRED").is_none(),
                "IRONHORSE_SES_SHIM_REQUIRED is set but {path} is absent"
            );
            eprintln!(
                "harden_large_bytes: dist-ironhorse/boot.js absent \u{2014} run \
                 `yarn workspace @endo/thixotrope build:ironhorse-bundles` to run this"
            );
            None
        }
    }
}

fn report_only() -> bool {
    std::env::var_os("IRONHORSE_HARDEN_BYTES_REPORT").is_some()
}

/// A booted machine with `__mk(n)` (a fresh `Uint8Array`), `__frame(n)`
/// (an inbound frame around one) and `__h(x)` (`harden(x)`, then a census:
/// a TypedArray cannot be frozen, so it must come out non-extensible with a
/// frozen prototype; anything else must come out frozen) bound, all warmed
/// once so that their names and the SES code paths are interned before any
/// measurement.
fn booted(boot: &str) -> Cranks {
    let mut m = Cranks::new();
    assert_eq!(
        m.eval(&format!(
            "var __e; try {{ {boot} }} catch (e) {{ __e = e; }} __e ? 'ERROR ' + __e : 'ok'"
        )),
        "ok"
    );
    assert_eq!(
        m.eval(
            "globalThis.__mk = n => new Uint8Array(n); \
             globalThis.__census = x => ArrayBuffer.isView(x) \
               ? !Object.isExtensible(x) && Object.isFrozen(Object.getPrototypeOf(x)) \
               : Object.isFrozen(x) && __census(x.value); \
             globalThis.__h = x => { harden(x); return String(__census(x)); }; \
             globalThis.__frame = n => ({ done: false, value: __mk(n) }); \
             globalThis.__b = 0; globalThis.__f = 0; \
             [__h(__mk(8)), __h(__frame(8))].join()"
        ),
        "true,true"
    );
    m
}

#[derive(Debug)]
struct Measure {
    completed: String,
    computrons: u64,
    slots: i64,
    chunk_bytes: i64,
    names: usize,
    millis: u128,
}

/// Run `source` as one crank on a collected heap and report what it cost.
fn measure(m: &mut Cranks, source: &str) -> Measure {
    m.machine.collect_garbage().expect("collects");
    let names = m.names();
    let slots = i64::from(m.machine.slots().live_count());
    let chunk_bytes = m.machine.chunks().byte_size() as i64;
    let started = std::time::Instant::now();
    let outcome = m.run(source);
    let millis = started.elapsed().as_millis();
    let completed = if outcome.completed {
        outcome.result.clone()
    } else {
        format!("HALT {:?}", outcome.halt)
    };
    Measure {
        completed,
        computrons: outcome.computrons_this_run,
        slots: i64::from(m.machine.slots().live_count()) - slots,
        chunk_bytes: m.machine.chunks().byte_size() as i64 - chunk_bytes,
        names: m.names() - names,
        millis,
    }
}

/// Allocate outside the measured crank, then harden inside it.
fn harden_bytes(m: &mut Cranks, n: usize) -> Measure {
    m.machine.collect_garbage().expect("collects");
    m.eval(&format!("globalThis.__b = __mk({n}); 0"));
    measure(m, "__h(__b)")
}

fn harden_frame(m: &mut Cranks, n: usize) -> Measure {
    m.machine.collect_garbage().expect("collects");
    m.eval(&format!("globalThis.__f = __frame({n}); 0"));
    measure(m, "__h(__f)")
}

/// Fill the key table until it refuses a name.
fn fill_key_table(m: &mut Cranks) {
    let out = m.eval(
        "{ let o = {}, i = 0; \
          try { for (;;i++) o['zq' + i] = 1; } catch (e) { i = e.message; } String(i) }",
    );
    assert_eq!(out, "property key space exhausted");
}

fn check(label: &str, n: usize, out: &Measure) {
    eprintln!(
        "{label:<24} {n:>8} {:<6} computrons={:>11} slots={:>9} chunk_bytes={:>11} names={:>6} ms={:>6}",
        out.completed, out.computrons, out.slots, out.chunk_bytes, out.names, out.millis
    );
    if report_only() {
        return;
    }
    assert_eq!(out.completed, "true", "{label} {n}: {out:?}");
    assert_eq!(out.names, 0, "{label} {n} minted names: {out:?}");
    // No slot per byte: the frame, its view and SES's bookkeeping only.
    assert!(
        out.slots < 1024,
        "{label} {n} allocated slots per byte: {out:?}"
    );
    // What is left per byte is the one `Reflect.ownKeys` snapshot the fast
    // path keeps (about a quarter computron and 15 chunk bytes per element
    // when this was written, all of it garbage once the crank ends). Bound
    // it at one computron and 32 bytes, and so inside the worker's default
    // 10 M crank budget for every size here.
    let n = n as u64;
    assert!(out.computrons < n, "{label} {n} computrons: {out:?}");
    assert!(
        out.computrons < WORKER_CRANK_BUDGET,
        "{label} {n} exceeds the worker crank budget: {out:?}"
    );
    assert!(
        out.chunk_bytes < 32 * n as i64,
        "{label} {n} chunk bytes: {out:?}"
    );
}

/// One booted machine per size and key-table state, so that a halt in one
/// case (as on the baseline) does not end the others.
fn run_case(boot: &str, n: usize, full_table: bool) -> Option<Measure> {
    let label = if full_table { "full-table" } else { "fresh" };
    let mut m = booted(boot);
    if full_table {
        fill_key_table(&mut m);
    }
    let bytes = harden_bytes(&mut m, n);
    check(&format!("{label} harden(bytes)"), n, &bytes);
    if !bytes.completed.starts_with("HALT") {
        let frame = harden_frame(&mut m, n);
        check(&format!("{label} harden(frame)"), n, &frame);
    }
    Some(bytes).filter(|b| !b.completed.starts_with("HALT"))
}

#[test]
fn hardening_large_byte_frames_mints_no_names_and_fits_the_worker_heap() {
    let Some(boot) = ses_boot() else { return };
    on_big_stack(move || {
        let mut per_byte = Vec::new();
        for n in SIZES {
            if let Some(bytes) = run_case(&boot, n, false) {
                per_byte.push((n, bytes.computrons, bytes.slots, bytes.chunk_bytes));
            }
            run_case(&boot, n, true);
        }
        // The slope between the smallest and largest size that completed:
        // what one more byte of frame costs, with the fixed cost cancelled.
        if let [(n0, c0, s0, b0), .., (n1, c1, s1, b1)] = per_byte[..] {
            let span = (n1 - n0) as f64;
            eprintln!(
                "per byte {n0}..{n1}: computrons={:.3} slots={:.3} chunk_bytes={:.3}",
                (c1 as f64 - c0 as f64) / span,
                (s1 - s0) as f64 / span,
                (b1 - b0) as f64 / span
            );
        }
    });
}
