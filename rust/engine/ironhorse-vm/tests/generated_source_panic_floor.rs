//! A panic floor over generated source: the compiler and the compile-then-run
//! guest path never panic, abort or trip a debug assertion on a fixed corpus
//! of mutated programs.
//!
//! Every guest program and every `eval`/`Function` body flows through
//! `ironhorse_compile::compile_atoms` and then `Interp::run_bounded`, so they
//! are the engine's largest untrusted-input surface. The cargo-fuzz lanes
//! search generated inputs there, but they need the libFuzzer toolchain (and
//! the differential arms need the XS oracle), so they are not in the ordinary
//! `cargo test` gate and pin nothing deterministically. This test is the
//! oracle-free, deterministic floor: a fixed xorshift seed and a fixed
//! iteration budget give the same mutated programs on every run, each seeded
//! from a golden program of `fixtures/computrons.tsv`.
//!
//! Each program is compiled inside `catch_unwind`; one that compiles runs on
//! a thread of `ironhorse_vm::NATIVE_STACK_BYTES` (the size the native
//! recursion budget is calibrated for) under a dispatch ceiling, and a panic
//! on that thread surfaces at `join`. A refusal (`Err` from the compiler, a
//! throw, `Halt::StepLimit`, any other halt) is a structured outcome; only a
//! panic is a finding. A native abort (stack overflow, allocation failure)
//! cannot be caught in-process: it kills the test binary, which fails the
//! test just the same.
//!
//! The test lives here rather than in `ironhorse-compile` because this crate
//! already depends on both the compiler and the VM; `ironhorse-compile` would
//! need a dev-dependency on `ironhorse-vm`, a cycle through the manifest and
//! the lockfile.

use std::panic::{self, AssertUnwindSafe};

/// The xorshift seed. Changing it changes the corpus; keep it fixed so a
/// failure reproduces by iteration number.
const SEED: u64 = 0x1736_5eed_f100_d001;

/// Mutated programs compiled per run. Modest, so the debug gate stays fast;
/// the open-ended search belongs to the fuzz lanes.
const ITERATIONS: u64 = 5_000;

/// Dispatch ceiling for one guest run. Far above what a golden program
/// dispatches; a mutation that loops forever halts here as
/// `Halt::StepLimit`.
const STEP_LIMIT: u64 = 20_000;

/// Most byte edits applied to one seed program.
const MAX_EDITS: u64 = 2;

/// Bytes the substitute and insert edits draw from: the punctuation, digits
/// and letters that steer the lexer and parser into other productions.
const ALPHABET: &[u8] = b"(){}[];,.:?!=+-*/%<>&|^~'\"`$_\\ \n0123456789abcdefnrtuvxyz";

struct XorShift(u64);

impl XorShift {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    fn below(&mut self, bound: u64) -> u64 {
        self.next() % bound
    }

    fn index(&mut self, length: usize) -> usize {
        self.below(length as u64) as usize
    }

    fn alphabet_byte(&mut self) -> u8 {
        ALPHABET[self.index(ALPHABET.len())]
    }
}

fn seed_programs() -> Vec<&'static str> {
    let corpus = include_str!("fixtures/computrons.tsv");
    let programs: Vec<_> = corpus
        .lines()
        .skip(1)
        .map(|line| line.split('\t').nth(1).expect("a source column"))
        .collect();
    assert!(programs.len() >= 50, "the golden corpus seeds the floor");
    programs
}

/// One mutated program: one to `MAX_EDITS` substitutions, insertions,
/// deletions, increments or bit flips over the seed's bytes, read back as
/// (lossy) UTF-8 because the compiler takes `&str`.
fn mutate(random: &mut XorShift, seed: &str) -> String {
    let mut bytes = seed.as_bytes().to_vec();
    for _ in 0..=random.below(MAX_EDITS) {
        if bytes.is_empty() {
            bytes.push(random.alphabet_byte());
            continue;
        }
        let at = random.index(bytes.len());
        match random.below(5) {
            0 => bytes[at] = random.alphabet_byte(),
            1 => {
                let byte = random.alphabet_byte();
                bytes.insert(at, byte);
            }
            2 => {
                bytes.remove(at);
            }
            3 => bytes[at] = bytes[at].wrapping_add(1),
            _ => bytes[at] ^= 1 << random.below(8),
        }
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

fn panic_message(payload: &(dyn std::any::Any + Send)) -> String {
    payload
        .downcast_ref::<&str>()
        .map(|message| message.to_string())
        .or_else(|| payload.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "a non-string panic payload".to_string())
}

/// Compile `source` and, if it compiles, run it; `Err` carries the panic.
fn compile_and_run(source: &str) -> Result<(), String> {
    let compiled = panic::catch_unwind(|| ironhorse_compile::compile_atoms(source))
        .map_err(|payload| format!("compile_atoms panicked: {}", panic_message(&*payload)))?;
    let Ok((bytecode, symbols)) = compiled else {
        return Ok(());
    };
    std::thread::Builder::new()
        .stack_size(ironhorse_vm::NATIVE_STACK_BYTES)
        .spawn(move || {
            let names = ironhorse_vm::parse_symbols(&symbols);
            let mut machine = ironhorse_vm::Interp::new();
            machine.link_intrinsics(&names);
            panic::catch_unwind(AssertUnwindSafe(|| {
                machine.run_bounded(&bytecode, STEP_LIMIT);
            }))
            .map_err(|payload| format!("run_bounded panicked: {}", panic_message(&*payload)))
        })
        .expect("spawn the guest thread")
        .join()
        .map_err(|payload| format!("the guest thread panicked: {}", panic_message(&*payload)))?
}

#[test]
fn no_generated_program_panics_the_compiler_or_the_guest_run() {
    let seeds = seed_programs();
    let mut random = XorShift(SEED);
    let mut findings = Vec::new();
    for iteration in 0..ITERATIONS {
        let seed = seeds[(iteration as usize) % seeds.len()];
        let source = mutate(&mut random, seed);
        if let Err(message) = compile_and_run(&source) {
            findings.push(format!(
                "iteration {iteration}: {message}\n  source: {source:?}"
            ));
        }
    }
    assert!(
        findings.is_empty(),
        "{} of {ITERATIONS} generated programs panicked:\n{}",
        findings.len(),
        findings.join("\n")
    );
}

#[test]
fn the_generated_corpus_is_fixed_and_reaches_the_vm() {
    // The floor is a regression pin only if the corpus is fixed: the same
    // seed yields the same programs. It is a floor over the guest run only
    // if a good share of the mutations still compile and reach the VM: at
    // this seed, 1,825 of the 5,000 do.
    let seeds = seed_programs();
    let generate = || {
        let mut random = XorShift(SEED);
        (0..ITERATIONS)
            .map(|iteration| mutate(&mut random, seeds[(iteration as usize) % seeds.len()]))
            .collect::<Vec<_>>()
    };
    let corpus = generate();
    assert_eq!(corpus, generate());
    let compiled = corpus
        .iter()
        .filter(|source| ironhorse_compile::compile_atoms(source).is_ok())
        .count();
    assert!(
        compiled * 10 >= corpus.len() * 3,
        "only {compiled} of {} generated programs compile",
        corpus.len()
    );
    // `STEP_LIMIT` cuts off only mutations: every seed halts under it.
    for seed in seeds {
        let (bytecode, symbols) = ironhorse_compile::compile_atoms(seed).expect("a seed compiles");
        let mut machine = ironhorse_vm::Interp::new();
        machine.link_intrinsics(&ironhorse_vm::parse_symbols(&symbols));
        let outcome = machine.run_bounded(&bytecode, STEP_LIMIT);
        assert!(
            !matches!(outcome.halt, ironhorse_vm::Halt::StepLimit(..)),
            "{seed}"
        );
    }
}
