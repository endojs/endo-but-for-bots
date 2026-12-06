#![forbid(unsafe_code)]

use std::{env, time::Instant};

use ironhorse_vm::{parse_symbols, Interp, SymbolName};
use pigiron::{
    heap::Value,
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    store::{MemoryStore, NextHead, Publication, Store, StoreGroup, FINALIZATION_CLEANUP_FORMAT},
    vm::{create_finalization_registry_compartment, evaluate, DeliveryProgress, Evaluation},
};

const FUEL: u64 = 1_000_000_000;
const PROFILE: ScriptProfile = ScriptProfile::FinalizationRegistry69;
const TURNS: usize = 24;
const SEED: &str = "\"use strict\";\nglobalThis.counter = 0; globalThis.counter;";

fn source(iterations: usize, reused: bool) -> String {
    let loop_source = if reused {
        format!("let i = 0; while (i < {iterations}) {{ sum+=i; i+=1; }}")
    } else {
        format!("for (let i=0; i<{iterations}; i+=1) {{ sum+=i; }}")
    };
    format!(
        "\"use strict\";\n{{ let sum = 0; {loop_source} globalThis.counter+=sum+1; }} globalThis.counter;"
    )
}

fn completion(turn: usize, iterations: usize) -> usize {
    turn * (iterations * (iterations - 1) / 2 + 1)
}

fn pi_eval(group: &mut impl StoreGroup, source: &str, expected: usize) -> u64 {
    let (progress, value) = evaluate(group, 1, source, FUEL).unwrap();
    let DeliveryProgress::Quiescent { fuel } = progress else {
        panic!("{progress:?}")
    };
    let Some(Evaluation::Completed(Value::Number(value))) = value else {
        panic!("{value:?}")
    };
    assert_eq!(value, expected as f64);
    assert_eq!(fuel.schedule, "pigiron-script-work-69");
    fuel.consumed
}

fn pi_commit(group: impl StoreGroup, turn: usize) {
    let publication = group.commit(
        NextHead {
            revision: turn.to_string(),
            format_version: FINALIZATION_CLEANUP_FORMAT.into(),
            consumer: Vec::new(),
        },
        &[],
    );
    assert!(matches!(publication, Publication::Committed(_)));
}

fn pi(source: &str, iterations: usize) {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_finalization_registry_compartment(&mut group, 1, &[]).unwrap();
    for source in [SEED, source] {
        let artifact = compile_artifact_for_profile(source, PROFILE).unwrap();
        install_for_profile(&mut group, 1, &artifact, PROFILE).unwrap();
    }
    pi_eval(&mut group, SEED, 0);
    pi_commit(group, 0);
    let mut measurements = Vec::with_capacity(TURNS);
    let session = Instant::now();
    for turn in 1..=TURNS {
        let start = Instant::now();
        let mut group = store.begin(Some(&(turn - 1).to_string())).unwrap();
        let begin = start.elapsed();
        let start = Instant::now();
        let units = pi_eval(&mut group, source, completion(turn, iterations));
        let run = start.elapsed();
        let start = Instant::now();
        pi_commit(group, turn);
        let publish = start.elapsed();
        measurements.push((begin, run, publish, units));
    }
    let session = session.elapsed();
    assert_eq!(
        store.snapshot().unwrap().unwrap().frontier,
        (TURNS + 1).to_string()
    );
    for (i, (begin, run, publish, units)) in measurements.into_iter().enumerate() {
        println!("begin,{},{},0", i + 1, begin.as_nanos());
        println!("run,{},{},{units}", i + 1, run.as_nanos());
        println!("publish,{},{},0", i + 1, publish.as_nanos());
    }
    println!("session,0,{},0", session.as_nanos());
}

fn compile(source: &str) -> (Vec<u8>, Vec<SymbolName>) {
    let (code, names) =
        ironhorse_compile::compile_atoms_goal(source, ironhorse_compile::Goal::Script, true)
            .unwrap();
    (code, parse_symbols(&names))
}

fn ih_eval(machine: &mut Interp, code: &[u8], expected: usize) -> u64 {
    let ceiling = (machine.meter_index() >> 16) + FUEL;
    machine.rearm_meter(1024, Box::new(move |total| total <= ceiling));
    let out = machine.run_bounded(code, FUEL);
    assert!(
        out.completed && out.unhandled_rejection.is_none(),
        "{:?}",
        out.halt
    );
    assert_eq!(out.result, expected.to_string());
    out.computrons_this_run
}

fn ih(source: &str, iterations: usize) {
    let mut machine = Interp::new();
    machine.set_slot_ceiling(1_000_000).unwrap();
    machine.set_chunk_ceiling(256 * (1 << 20)).unwrap();
    let (seed, names) = compile(SEED);
    machine.link_intrinsics(&names);
    ih_eval(&mut machine, &seed, 0);
    let (code, names) = compile(source);
    let mut measurements = Vec::with_capacity(TURNS);
    let session = Instant::now();
    for turn in 1..=TURNS {
        let start = Instant::now();
        let linked = machine.relink_crank(&code, &names).unwrap();
        let link = start.elapsed();
        let start = Instant::now();
        let units = ih_eval(&mut machine, &linked, completion(turn, iterations));
        let run = start.elapsed();
        measurements.push((link, run, units));
    }
    let session = session.elapsed();
    for (i, (link, run, units)) in measurements.into_iter().enumerate() {
        println!("link,{},{},0", i + 1, link.as_nanos());
        println!("run,{},{},{units}", i + 1, run.as_nanos());
    }
    println!("session,0,{},0", session.as_nanos());
}

fn run() {
    let args: Vec<_> = env::args().collect();
    let iterations = args[2].parse().unwrap();
    let source = source(iterations, args[3] == "reuse");
    match args[1].as_str() {
        "pi" => pi(&source, iterations),
        "ih" => ih(&source, iterations),
        _ => panic!("unrecognized engine"),
    }
}

fn main() {
    std::thread::Builder::new()
        .stack_size(ironhorse_vm::NATIVE_STACK_BYTES)
        .spawn(run)
        .unwrap()
        .join()
        .unwrap();
}
