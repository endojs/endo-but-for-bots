//! The **panic floor over the checked-in seed corpus**, with the engine's
//! `debug_assert!` invariants and overflow checks armed.
//!
//! Every engine crate is `#![forbid(unsafe_code)]`, so a guest can abort the
//! host only through a Rust panic (an index out of bounds, an `unwrap`, an
//! arithmetic overflow, a failed `debug_assert!`) or a native stack
//! overflow. The release profile keeps `overflow-checks` but turns
//! `debug_assertions` off, and the libFuzzer lane runs release, so a
//! `debug_assert!` that a guest input could violate would ship unseen. This
//! test runs every seed under `fuzz/seeds/` through its arm's engine side
//! under the test profile, where both are on, and fails if any seed panics.
//!
//! The arms here are the ones whose seeds no other `cargo test` runs. The
//! one left out, `store_decoder`, is swept by
//! `store::tests::the_seed_corpus_passes_the_store_arms`.
//!
//! The differential arms run their generated program through the
//! ironhorse compiler and the bounded interpreter only. The XS oracle side
//! is not the engine under test, and the oracle's divergence bar belongs to
//! the differential sweeps, not to this floor. Every run is bounded by
//! [`DECODER_STEP_LIMIT`], so a malformed seed cannot wedge the test binary.
//!
//! Run it alone with `scripts/corpus-panic-floor.sh`.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use ironhorse_fuzz::{
    decoder_is_error_free, decoder_is_panic_free, gen_compile_program, gen_crank_sequence,
    gen_program, gen_regexp, gen_stage2b_program, gen_stage3b_regexp_program, parse_is_panic_free,
    roundtrip_generated_is_invariant, DECODER_STEP_LIMIT, STAGE3_SURFACES,
};
use ironhorse_vm::{parse_symbols, Halt, Interp};

#[path = "../../ironhorse-vm/tests/support/utf16_probe.rs"]
mod utf16_probe;

/// The arms this floor covers, each with the engine-side body it runs a
/// seed through.
const ARMS: &[(&str, fn(&[u8]))] = &[
    ("bytecode_decoder", bytecode_decoder),
    ("parser", parser),
    ("differential_compile", differential_compile),
    ("guest_no_abort", guest_no_abort),
    ("differential_source", differential_source),
    ("differential_stage2b", differential_stage2b),
    ("differential_regexp", differential_regexp),
    ("differential_regexp_surface", differential_regexp_surface),
    ("differential_stage3_surface", differential_stage3_surface),
    ("differential_cranks", differential_cranks),
    ("snapshot_decoder", snapshot_decoder),
    ("snapshot_roundtrip", snapshot_roundtrip),
    ("utf16_boundary", utf16_boundary),
];

/// The arms another `cargo test` already runs over their seeds.
const COVERED_ELSEWHERE: &[&str] = &["store_decoder"];

fn bytecode_decoder(data: &[u8]) {
    decoder_is_panic_free(data);
}

fn parser(data: &[u8]) {
    parse_is_panic_free(&gen_compile_program(data));
    parse_is_panic_free(&String::from_utf8_lossy(data));
}

fn differential_compile(data: &[u8]) {
    // The fuzz arm wraps the compiler in `catch_unwind`, which would hide a
    // failed `debug_assert!` as a rejection. This floor calls it bare.
    let _ = ironhorse_compile::compile_with(&gen_compile_program(data), false);
}

fn guest_no_abort(data: &[u8]) {
    let Some((&selector, rest)) = data.split_first() else {
        return;
    };
    let source = match selector % 6 {
        0 => gen_compile_program(rest),
        1 => ironhorse_fuzz::gen_json_parse_program(rest),
        2 => ironhorse_fuzz::gen_json_structured_program(rest),
        3 => ironhorse_fuzz::gen_stage3_reentrant_program(rest),
        4 => gen_stage3b_regexp_program(rest),
        _ => String::from_utf8_lossy(rest).into_owned(),
    };
    run_source(&source);
}

fn differential_source(data: &[u8]) {
    run_source(&gen_program(data));
}

fn differential_stage2b(data: &[u8]) {
    run_source(&gen_stage2b_program(data));
}

fn differential_regexp(data: &[u8]) {
    let (pattern, flags, subject, start) = gen_regexp(data);
    if let Ok(program) = ironhorse_regexp::compile(&pattern, &flags) {
        // Bounded as the fuzz arm bounds it: the regression seed for
        // finding f6302579fdfdffa5 backtracks catastrophically, and the
        // arm abandons it at the same step budget.
        ironhorse_regexp::match_regexp_budgeted(
            &program,
            subject.as_bytes(),
            start,
            ironhorse_fuzz::regexp::REGEXP_MATCH_STEP_BUDGET,
            None,
        );
    }
}

fn differential_regexp_surface(data: &[u8]) {
    run_source(&gen_stage3b_regexp_program(data));
}

fn differential_stage3_surface(data: &[u8]) {
    let Some((&selector, body)) = data.split_first() else {
        return;
    };
    let (_, generate, _) = STAGE3_SURFACES[selector as usize % STAGE3_SURFACES.len()];
    run_source(&generate(body));
}

/// Every crank of the sequence on one machine, as the multi-crank arm runs
/// them: the first links the machine, each later one is relinked onto it.
fn differential_cranks(data: &[u8]) {
    let mut machine: Option<Interp> = None;
    for source in gen_crank_sequence(data) {
        let Ok((bytecode, symbols)) = ironhorse_compile::compile_atoms(&source) else {
            return;
        };
        let names = parse_symbols(&symbols);
        let outcome = match machine.as_mut() {
            None => {
                let mut m = Interp::new();
                m.link_intrinsics(&names);
                let outcome = m.run_bounded(&bytecode, DECODER_STEP_LIMIT);
                machine = Some(m);
                outcome
            }
            Some(m) => match m.relink_crank(&bytecode, &names) {
                Ok(relinked) => m.run_bounded(&relinked, DECODER_STEP_LIMIT),
                Err(_) => return,
            },
        };
        assert_no_engine_invariant(&source, &outcome.halt);
        if !outcome.completed {
            return;
        }
    }
}

fn snapshot_decoder(data: &[u8]) {
    decoder_is_error_free(data);
}

/// The arm's own bar: a divergence is what the libFuzzer target panics on.
fn snapshot_roundtrip(data: &[u8]) {
    if let Err(divergence) = roundtrip_generated_is_invariant(data) {
        panic!("snapshot round-trip divergence: {divergence:?}");
    }
}

fn utf16_boundary(data: &[u8]) {
    utf16_probe::probe(&data[..data.len().min(256)]);
}

/// How many generated sources [`run_source`] was given, and how many of
/// them compiled and ran. A floor whose compiler rejected every seed would
/// pass while exercising nothing, so the sweep holds the second to the first.
static ATTEMPTED: AtomicUsize = AtomicUsize::new(0);
static RAN: AtomicUsize = AtomicUsize::new(0);

/// Compile `source` with the ironhorse compiler and run it, bounded. A
/// source the compiler rejects is not a finding here.
fn run_source(source: &str) {
    ATTEMPTED.fetch_add(1, Ordering::Relaxed);
    let Ok((bytecode, symbols)) = ironhorse_compile::compile_atoms(source) else {
        return;
    };
    let mut machine = Interp::new();
    machine.link_intrinsics(&parse_symbols(&symbols));
    let outcome = machine.run_bounded(&bytecode, DECODER_STEP_LIMIT);
    RAN.fetch_add(1, Ordering::Relaxed);
    assert_no_engine_invariant(source, &outcome.halt);
}

/// On bytecode the compiler emitted, an engine-invariant halt is a defect in
/// the port, the same verdict the differential checks give it. (On hostile
/// bytecode it is the decoder's fail-closed refusal, so the
/// `bytecode_decoder` arm does not apply this.)
fn assert_no_engine_invariant(source: &str, halt: &Halt) {
    if let Halt::EngineInvariant(label) = halt {
        panic!("engine invariant {label} on compiled source {source:?}");
    }
}

fn seed_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("fuzz")
        .join("seeds")
}

fn seeds_of(arm: &str) -> Vec<(String, Vec<u8>)> {
    let dir = seed_root().join(arm);
    let mut seeds: Vec<(String, Vec<u8>)> = std::fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("{} is not readable: {e}", dir.display()))
        .map(|entry| entry.expect("seed directory entry").path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "bin"))
        .map(|path| {
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            (name, std::fs::read(&path).expect("seed is readable"))
        })
        .collect();
    seeds.sort();
    seeds
}

/// The point of the floor is the armed invariants. A profile that drops
/// them would run the corpus and prove nothing, so say so instead.
#[test]
fn the_floor_runs_with_debug_assertions_and_overflow_checks() {
    assert!(
        cfg!(debug_assertions),
        "the corpus panic floor must run with debug assertions on"
    );
    // The probe panics when the checks are on, which is the passing case; its
    // thread name says so in the log.
    let overflowed = std::thread::Builder::new()
        .name("expected-overflow-panic".into())
        .spawn(|| std::hint::black_box(u8::MAX) + 1)
        .expect("spawn the overflow probe")
        .join()
        .is_err();
    assert!(
        overflowed,
        "the corpus panic floor must run with overflow checks on"
    );
}

/// Every seed directory is either swept here or named as swept elsewhere,
/// so a new fuzz target cannot join the corpus without a panic floor.
#[test]
fn every_seeded_arm_has_a_panic_floor() {
    let mut on_disk: Vec<String> = std::fs::read_dir(seed_root())
        .expect("fuzz/seeds is readable")
        .map(|entry| entry.expect("seed root entry"))
        .filter(|entry| entry.path().is_dir())
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    on_disk.sort();
    let mut accounted: Vec<String> = ARMS
        .iter()
        .map(|(arm, _)| arm.to_string())
        .chain(COVERED_ELSEWHERE.iter().map(|arm| arm.to_string()))
        .collect();
    accounted.sort();
    assert_eq!(
        on_disk, accounted,
        "every directory under fuzz/seeds/ needs a panic-floor arm"
    );
}

#[test]
fn no_seed_panics_with_debug_assertions_armed() {
    let mut panicked = Vec::new();
    let mut exercised = 0usize;
    for &(arm, body) in ARMS {
        let seeds = seeds_of(arm);
        assert!(!seeds.is_empty(), "no seeds for {arm}");
        for (name, data) in seeds {
            exercised += 1;
            // The engine's own stack requirement, as every fuzz arm that runs
            // guest code spawns, so a deep seed cannot overflow this thread.
            let outcome = std::thread::Builder::new()
                .name(format!("{arm}/{name}"))
                .stack_size(ironhorse_vm::NATIVE_STACK_BYTES)
                .spawn(move || body(&data))
                .expect("spawn the contract-stack thread")
                .join();
            if outcome.is_err() {
                panicked.push(format!("{arm}/{name}"));
            }
        }
    }
    assert!(
        panicked.is_empty(),
        "{} of {exercised} seeds panicked with debug assertions armed: {panicked:?}",
        panicked.len()
    );
    let (attempted, ran) = (
        ATTEMPTED.load(Ordering::Relaxed),
        RAN.load(Ordering::Relaxed),
    );
    // 119 of 120 at the time of writing.
    assert!(
        ran * 4 > attempted * 3,
        "only {ran} of {attempted} generated sources compiled and ran"
    );
    eprintln!("corpus panic floor: {ran} of {attempted} generated sources ran");
    eprintln!(
        "corpus panic floor: {exercised} seeds over {} arms",
        ARMS.len()
    );
}
