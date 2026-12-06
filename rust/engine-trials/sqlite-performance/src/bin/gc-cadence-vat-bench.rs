#![forbid(unsafe_code)]

use std::{cell::RefCell, env, path::Path, rc::Rc, time::Instant};

use ironhorse_snapshot::{
    machine::{begin_store_session, checkpoint_to_store, full_collect},
    store::HeapStore,
    Signature,
};
use ironhorse_store_sqlite::SqliteHeapStore;
use ironhorse_vm::{parse_symbols, Interp, SymbolName};
use pigiron::{
    heap::Value,
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    sqlite::SqliteStore,
    store::{NextHead, Publication, StoreGroup, FINALIZATION_CLEANUP_FORMAT},
    vm::{
        create_finalization_registry_compartment, evaluate, run_collection, CollectionInput,
        DeliveryProgress, Evaluation,
    },
};

const TURNS: usize = 24;
const FUEL: u64 = 1_000_000_000;
const PROFILE: ScriptProfile = ScriptProfile::FinalizationRegistry69;
const SEED: &str = "\"use strict\"; globalThis.counter = 0; globalThis.counter;";
const CHURN: &str = r#""use strict";
    for (let i = 0; i < 16; i += 1) { let cycle = { mark: i }; cycle.next = cycle; }
    globalThis.counter += 1; globalThis.counter;
"#;
const CHECK: &str = "\"use strict\"; globalThis.counter;";

#[derive(Default)]
struct Times {
    delivery_ns: u128,
    delivery_publish_ns: u128,
    collect_ns: u128,
    collect_publish_ns: u128,
    collected: u64,
}

impl Times {
    fn report(&self, start: Instant) {
        println!(
            "{},{},{},{},{},{}",
            self.delivery_ns,
            self.delivery_publish_ns,
            self.collect_ns,
            self.collect_publish_ns,
            self.collected,
            start.elapsed().as_nanos(),
        );
    }
}

fn quiescent(progress: DeliveryProgress) -> u64 {
    let DeliveryProgress::Quiescent { fuel } = progress else {
        panic!("{progress:?}")
    };
    assert_eq!(fuel.schedule, "pigiron-script-work-69");
    fuel.consumed
}

fn pi_eval(group: &mut impl StoreGroup, source: &str, expected: usize) {
    let (progress, value) = evaluate(group, 1, source, FUEL).unwrap();
    quiescent(progress);
    let Some(Evaluation::Completed(Value::Number(value))) = value else {
        panic!("{value:?}")
    };
    assert_eq!(value, expected as f64);
}

fn pi_commit(group: impl StoreGroup, revision: &str) {
    assert!(matches!(
        group.commit(
            NextHead {
                revision: revision.into(),
                format_version: FINALIZATION_CLEANUP_FORMAT.into(),
                consumer: Vec::new(),
            },
            &[]
        ),
        Publication::Committed(_)
    ));
}

fn pigiron(path: &Path, cadence: usize) {
    let store = SqliteStore::open_finalization_registry(path).unwrap();
    let mut group = store.begin(None).unwrap();
    create_finalization_registry_compartment(&mut group, 1, &[]).unwrap();
    for source in [SEED, CHURN, CHECK] {
        let artifact = compile_artifact_for_profile(source, PROFILE).unwrap();
        install_for_profile(&mut group, 1, &artifact, PROFILE).unwrap();
    }
    pi_eval(&mut group, SEED, 0);
    pi_commit(group, "seed");
    let mut revision = "seed".to_owned();
    let mut times = Times::default();
    let session = Instant::now();
    for turn in 1..=TURNS {
        let start = Instant::now();
        let mut group = store.begin(Some(&revision)).unwrap();
        pi_eval(&mut group, CHURN, turn);
        times.delivery_ns += start.elapsed().as_nanos();
        let start = Instant::now();
        revision = format!("turn-{turn}");
        pi_commit(group, &revision);
        times.delivery_publish_ns += start.elapsed().as_nanos();
        if cadence > 0 && turn % cadence == 0 {
            let start = Instant::now();
            let mut group = store.begin(Some(&revision)).unwrap();
            times.collected +=
                quiescent(run_collection(&mut group, CollectionInput, FUEL).unwrap());
            times.collect_ns += start.elapsed().as_nanos();
            let start = Instant::now();
            revision = format!("gc-{turn}");
            pi_commit(group, &revision);
            times.collect_publish_ns += start.elapsed().as_nanos();
        }
    }
    times.report(session);
    drop(store);

    let store = SqliteStore::open_finalization_registry(path).unwrap();
    let head = store.snapshot().unwrap().unwrap();
    assert_eq!(head.revision, revision);
    assert_eq!(
        head.frontier,
        (1 + TURNS + TURNS.checked_div(cadence).unwrap_or(0)).to_string()
    );
    let mut probe = store.begin(Some(&revision)).unwrap();
    pi_eval(&mut probe, CHECK, TURNS);
    probe.discard().unwrap();
}

fn compile(source: &str) -> (Vec<u8>, Vec<SymbolName>) {
    let (code, symbols) =
        ironhorse_compile::compile_atoms_goal(source, ironhorse_compile::Goal::Script, true)
            .unwrap();
    (code, parse_symbols(&symbols))
}

fn ih_eval(machine: &mut Interp, code: &[u8], expected: usize) {
    let ceiling = (machine.meter_index() >> 16) + FUEL;
    machine.rearm_meter(1024, Box::new(move |total| total <= ceiling));
    let outcome = machine.run_bounded(code, FUEL);
    assert!(outcome.completed, "{:?}", outcome.halt);
    assert_eq!(outcome.result, expected.to_string());
}

fn ironhorse(path: &Path, cadence: usize) {
    let mut store = SqliteHeapStore::open(path).unwrap();
    let signature = Signature::new("paired-native-cadence-v1");
    let mut machine = Interp::new();
    machine.set_slot_ceiling(1_000_000).unwrap();
    machine.set_chunk_ceiling(256 * (1 << 20)).unwrap();
    let (seed, seed_names) = compile(SEED);
    machine.link_intrinsics(&seed_names);
    ih_eval(&mut machine, &seed, 0);
    let mut session = begin_store_session(machine, &signature, &mut store)
        .map_err(|(_, err)| err)
        .unwrap();
    let (code, code_names) = compile(CHURN);
    let mut times = Times::default();
    let start_session = Instant::now();
    for turn in 1..=TURNS {
        let start = Instant::now();
        let machine = session.machine_mut();
        let linked = machine.relink_crank(&code, &code_names).unwrap();
        ih_eval(machine, &linked, turn);
        times.delivery_ns += start.elapsed().as_nanos();
        let start = Instant::now();
        session.set_cranks(turn as u64);
        checkpoint_to_store(&mut session, &signature, &mut store).unwrap();
        times.delivery_publish_ns += start.elapsed().as_nanos();
        if cadence > 0 && turn % cadence == 0 {
            let start = Instant::now();
            let stats = full_collect(&mut session, &store).unwrap();
            times.collected += u64::from(stats.slots_reclaimed);
            times.collect_ns += start.elapsed().as_nanos();
            let start = Instant::now();
            session.set_collections((turn / cadence) as u64);
            checkpoint_to_store(&mut session, &signature, &mut store).unwrap();
            times.collect_publish_ns += start.elapsed().as_nanos();
        }
    }
    times.report(start_session);
    drop(session);
    store.close().unwrap();

    let store = Rc::new(RefCell::new(SqliteHeapStore::open(path).unwrap()));
    let manifest = store.borrow().manifest().unwrap();
    assert_eq!(manifest.cranks, TURNS as u64);
    assert_eq!(
        manifest.collections,
        TURNS.checked_div(cadence).unwrap_or(0) as u64
    );
    let mut session =
        ironhorse_snapshot::machine::resume_from_store_lazy(store.clone(), &signature).unwrap();
    let machine = session.machine_mut();
    let (probe, probe_names) = compile(CHECK);
    let linked = machine.relink_crank(&probe, &probe_names).unwrap();
    ih_eval(machine, &linked, TURNS);
    drop(session);
    Rc::try_unwrap(store)
        .ok()
        .unwrap()
        .into_inner()
        .close()
        .unwrap();
}

fn main() {
    std::thread::Builder::new()
        .stack_size(ironhorse_vm::NATIVE_STACK_BYTES)
        .spawn(|| {
            let args: Vec<_> = env::args().collect();
            let path = Path::new(&args[2]);
            let cadence = args[3].parse().unwrap();
            match args[1].as_str() {
                "pi" => pigiron(path, cadence),
                "ih" => ironhorse(path, cadence),
                _ => panic!("unrecognized engine"),
            }
        })
        .unwrap()
        .join()
        .unwrap();
}
