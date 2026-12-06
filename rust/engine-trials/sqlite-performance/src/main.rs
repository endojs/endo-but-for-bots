#![forbid(unsafe_code)]

use std::{
    cell::RefCell,
    env,
    path::Path,
    rc::Rc,
    time::{Duration, Instant},
};

use ironhorse_snapshot::{
    machine::{begin_store_session, checkpoint_to_store, full_collect, resume_from_store_lazy},
    store::HeapStore,
    Signature,
};
use ironhorse_store_sqlite::SqliteHeapStore;
use ironhorse_vm::{parse_symbols, Interp, RunOutcome, SymbolName};
use pigiron::{
    heap::Value,
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    sqlite::{SqliteGroup, SqliteStore},
    store::{NextHead, Publication, Reconciliation, FINALIZATION_CLEANUP_FORMAT},
    vm::{
        create_finalization_registry_compartment, evaluate, run_collection, CollectionInput,
        DeliveryProgress, Evaluation,
    },
};

const PROFILE: ScriptProfile = ScriptProfile::FinalizationRegistry69;
const FUEL: u64 = 1_000_000_000;
const STEP_LIMIT: u64 = 1_000_000_000;
const COMPUTRONS: u64 = 1_000_000_000;
const METER_INTERVAL: u64 = 1024;
const SLOT_LIMIT: u32 = 1_000_000;
const CHUNK_LIMIT: usize = 256 * 1024 * 1024;
const MIB: usize = 1 << 20;

struct Work {
    seed: String,
    step: String,
    probe: String,
    expected: Box<dyn Fn(usize) -> usize>,
}

fn strict(body: &str) -> String {
    format!("\"use strict\";\n{body}")
}

fn work(kind: &str, size: usize) -> Work {
    let (seed, step, probe, expected): (_, _, _, Box<dyn Fn(usize) -> usize>) = match kind {
        "counter" | "compute" | "compute-reuse" => {
            let sum = size * size.saturating_sub(1) / 2;
            let step = if kind == "counter" {
                "globalThis.counter += 1; globalThis.counter;".to_owned()
            } else if kind == "compute-reuse" {
                format!(
                    "{{ let sum = 0; let i = 0; while (i < {size}) {{ sum+=i; i+=1; }} globalThis.counter+=sum+1; }} globalThis.counter;"
                )
            } else {
                format!(
                    "{{ let sum = 0; for (let i=0; i<{size}; i+=1) {{ sum+=i; }} globalThis.counter+=sum+1; }} globalThis.counter;"
                )
            };
            (
                "globalThis.counter = 0; globalThis.counter;".to_owned(),
                step,
                "globalThis.counter;".to_owned(),
                Box::new(move |done| (sum + 1) * done),
            )
        }
        "read" | "replace" => {
            let mid = size / 2;
            let seed = format!(
                "globalThis.table = new Map(); globalThis.middle = null;\n\
                 for (let i=0; i<{size}; i+=1) {{\n\
                   let key = {{ id: i }}; if (i === {mid}) globalThis.middle = key;\n\
                   globalThis.table.set(key, {{ marker: i }});\n\
                 }}\n\
                 if (globalThis.table.size !== {size} || globalThis.table.has({{id:{mid}}})) throw 1;\n\
                 0;"
            );
            let step = if kind == "replace" {
                "globalThis.table.set(globalThis.middle, { marker: globalThis.table.get(globalThis.middle).marker + 1 }); globalThis.table.get(globalThis.middle).marker;"
            } else {
                "globalThis.table.get(globalThis.middle).marker;"
            };
            let replacing = kind == "replace";
            (
                seed,
                step.to_owned(),
                format!("if (globalThis.table.size !== {size} || globalThis.table.has({{id:{mid}}})) throw 2; globalThis.table.get(globalThis.middle).marker;"),
                Box::new(move |done| mid + if replacing { done } else { 0 }),
            )
        }
        "gc" => (
            format!(
                "globalThis.keep = {{ marker: 7 }};\n\
                 for (let i=0; i<{size}; i+=1) {{ let node = {{ marker: i }}; node.next = node; }}\n\
                 0;"
            ),
            "globalThis.keep.marker;".to_owned(),
            "globalThis.keep.marker;".to_owned(),
            Box::new(|_| 7),
        ),
        "view" | "view-expando" | "view-write" | "view-copy" => {
            let bytes = size * MIB;
            let last = bytes - 1;
            let mid = bytes / 2;
            let child = if kind == "view-expando" {
                "globalThis.view.child = { nested: { marker: 7 } };"
            } else {
                ""
            };
            let dense = format!("for (let i=0; i<{bytes}; i+=4096) {{ globalThis.view[i]=23; }}");
            let define_copy = if kind == "view-copy" { "globalThis.copy = null;" } else { "" };
            let (touch, mid_expected) = if kind == "view-write" {
                ("", 0)
            } else {
                (dense.as_str(), 23)
            };
            let step = match kind {
                "view-write" => format!("{dense} globalThis.view.length;"),
                "view-copy" => format!("globalThis.copy = new Uint8Array({bytes}); globalThis.copy.set(globalThis.view); globalThis.copy.length;"),
                _ => "harden(globalThis.view); globalThis.view.length;".to_owned(),
            };
            let probe = if kind == "view-copy" {
                format!(
                    "{{ if (globalThis.copy === globalThis.view || globalThis.copy[0] !== 23 || globalThis.copy[{mid}] !== 23 || globalThis.copy[{last}] !== 91) throw 1; \
                     globalThis.copy[0] = 44; if (globalThis.view[0] !== 23) throw 2; }} globalThis.copy.length;"
                )
            } else {
                let hardened = if kind == "view-write" {
                    ""
                } else {
                    "if (Object.isExtensible(globalThis.view)) throw 1;"
                };
                let check = if kind == "view-expando" {
                    "if (!Object.isFrozen(globalThis.view.child) || !Object.isFrozen(globalThis.view.child.nested) || globalThis.view.child.nested.marker !== 7) throw 2;"
                } else {
                    ""
                };
                format!(
                    "{hardened} if (globalThis.alias[0] !== 23 || globalThis.view[{mid}] !== 23 || globalThis.view[{last}] !== 91) throw 2;\n\
                     {check} globalThis.view[{last}]=92; if (globalThis.alias[{last}] !== 92) throw 3; globalThis.view.length;"
                )
            };
            (
                format!(
                    "globalThis.view = new Uint8Array({bytes}); globalThis.alias = new Uint8Array(globalThis.view.buffer); {define_copy}\n\
                     {touch} globalThis.view[0]=23; globalThis.view[{last}]=91; {child}\n\
                     if (globalThis.alias[0] !== 23 || globalThis.alias[{mid}] !== {mid_expected} || globalThis.alias[{last}] !== 91) throw 1; 0;"
                ),
                step,
                probe,
                Box::new(move |_| bytes),
            )
        }
        _ => panic!("unknown workload {kind}"),
    };
    Work {
        seed: strict(&seed),
        step: strict(&step),
        probe: strict(&probe),
        expected,
    }
}

struct Measurement {
    phase: &'static str,
    index: usize,
    ns: u128,
    units: u64,
    reads: u64,
    writes: u64,
}

thread_local! {
    static MEASUREMENTS: RefCell<Vec<Measurement>> = RefCell::new(Vec::with_capacity(512));
}

fn log(phase: &'static str, index: usize, elapsed: Duration, units: u64, reads: u64, writes: u64) {
    MEASUREMENTS.with_borrow_mut(|rows| {
        rows.push(Measurement {
            phase,
            index,
            ns: elapsed.as_nanos(),
            units,
            reads,
            writes,
        });
    });
}

fn flush() {
    use std::io::{self, Write};

    let mut stdout = io::BufWriter::new(io::stdout().lock());
    MEASUREMENTS.with_borrow_mut(|rows| {
        for Measurement {
            phase,
            index,
            ns,
            units,
            reads,
            writes,
        } in rows.drain(..)
        {
            writeln!(stdout, "{phase},{index},{ns},{units},{reads},{writes}").unwrap();
        }
    });
    stdout.flush().unwrap();
}

fn time(phase: &'static str, index: usize, start: Instant) {
    log(phase, index, start.elapsed(), 0, 0, 0);
}

fn sig() -> Signature {
    Signature::new("paired-native-sqlite-v1")
}

fn pi_run(group: &mut SqliteGroup<'_>, source: &str, expected: usize) -> u64 {
    let (progress, value) = evaluate(group, 1, source, FUEL).unwrap();
    let DeliveryProgress::Quiescent { fuel } = progress else {
        panic!("PigIron progress {progress:?}: {source}");
    };
    let Some(Evaluation::Completed(Value::Number(number))) = value else {
        panic!("PigIron completion {value:?}: {source}");
    };
    assert_eq!(number, expected as f64, "{source}");
    assert_eq!(fuel.schedule, "pigiron-script-work-69");
    assert_eq!(fuel.consumed + fuel.remaining, FUEL);
    fuel.consumed
}

fn pi_commit(group: SqliteGroup<'_>, next: &str) {
    let publication = group.commit(
        NextHead {
            revision: next.into(),
            format_version: FINALIZATION_CLEANUP_FORMAT.into(),
            consumer: Vec::new(),
        },
        &[],
    );
    assert!(
        matches!(publication, Publication::Committed(ref checkpoint) if checkpoint.revision == next),
        "{publication:?}"
    );
}

struct Compiled {
    code: Vec<u8>,
    names: Vec<SymbolName>,
}

fn ih_compile(source: &str) -> Compiled {
    let (code, symbols) =
        ironhorse_compile::compile_atoms_goal(source, ironhorse_compile::Goal::Script, true)
            .unwrap();
    Compiled {
        code,
        names: parse_symbols(&symbols),
    }
}

fn ih_link(machine: &mut Interp, compiled: &Compiled) -> Vec<u8> {
    if machine.program_symbol_names().is_empty() {
        machine.link_intrinsics(&compiled.names);
        compiled.code.clone()
    } else {
        machine
            .relink_crank(&compiled.code, &compiled.names)
            .unwrap()
    }
}

fn ih_run(machine: &mut Interp, code: &[u8], expected: usize) -> RunOutcome {
    let ceiling = (machine.meter_index() >> 16) + COMPUTRONS;
    machine.rearm_meter(METER_INTERVAL, Box::new(move |total| total <= ceiling));
    let start = Instant::now();
    let out = machine.run_bounded(code, STEP_LIMIT);
    if !out.completed {
        log("halt", 0, start.elapsed(), out.computrons_this_run, 0, 0);
        flush();
        panic!("{:?}", out.halt);
    }
    assert!(out.computrons_this_run <= COMPUTRONS);
    assert_eq!(out.result, expected.to_string());
    assert!(out.unhandled_rejection.is_none());
    out
}

fn set_limits(machine: &mut Interp) {
    machine.set_slot_ceiling(SLOT_LIMIT).unwrap();
    machine.set_chunk_ceiling(CHUNK_LIMIT).unwrap();
}

fn seed_pi(path: &Path, work: &Work) {
    let start = Instant::now();
    let store = SqliteStore::open_finalization_registry(path).unwrap();
    let mut group = store.begin(None).unwrap();
    create_finalization_registry_compartment(&mut group, 1, &[]).unwrap();
    time("seed-open", 0, start);
    for (i, source) in [&work.seed, &work.step, &work.probe]
        .into_iter()
        .enumerate()
    {
        let start = Instant::now();
        let artifact = compile_artifact_for_profile(source, PROFILE).unwrap();
        time("compile", i, start);
        let start = Instant::now();
        install_for_profile(&mut group, 1, &artifact, PROFILE).unwrap();
        time("install", i, start);
    }
    let start = Instant::now();
    let charge = pi_run(&mut group, &work.seed, 0);
    log("seed-run", 0, start.elapsed(), charge, 0, 0);
    let start = Instant::now();
    pi_commit(group, "0");
    time("seed-publish", 0, start);
    let start = Instant::now();
    drop(store);
    time("seed-close", 0, start);
}

fn seed_ih(path: &Path, work: &Work) {
    let start = Instant::now();
    let code = ih_compile(&work.seed);
    time("compile", 0, start);
    let start = Instant::now();
    let mut store = SqliteHeapStore::open(path).unwrap();
    let mut machine = Interp::new();
    set_limits(&mut machine);
    let bytecode = ih_link(&mut machine, &code);
    time("seed-open", 0, start);
    let start = Instant::now();
    let outcome = ih_run(&mut machine, &bytecode, 0);
    log(
        "seed-run",
        0,
        start.elapsed(),
        outcome.computrons_this_run,
        0,
        0,
    );
    let start = Instant::now();
    let session = begin_store_session(machine, &sig(), &mut store)
        .map_err(|(_, e)| e)
        .unwrap();
    time("seed-publish", 0, start);
    let start = Instant::now();
    drop(session);
    store.close().unwrap();
    time("seed-close", 0, start);
}

fn session_pi(path: &Path, work: &Work, count: usize, batch: usize, gc: bool) {
    let session = Instant::now();
    let start = Instant::now();
    let store = SqliteStore::open_finalization_registry(path).unwrap();
    time("open", 0, start);
    let mut revision = "0".to_owned();
    for first in (1..=count).step_by(batch) {
        let start = Instant::now();
        let mut group = store.begin(Some(&revision)).unwrap();
        time("begin", first, start);
        let last = count.min(first + batch - 1);
        for turn in first..=last {
            let before = store.work();
            let start = Instant::now();
            let charge = if gc {
                let progress = run_collection(&mut group, CollectionInput, FUEL).unwrap();
                let DeliveryProgress::Quiescent { fuel } = progress else {
                    panic!("PigIron GC: {progress:?}");
                };
                fuel.consumed
            } else {
                pi_run(&mut group, &work.step, (work.expected)(turn))
            };
            let elapsed = start.elapsed();
            let after = store.work();
            log(
                if gc { "collect" } else { "run" },
                turn,
                elapsed,
                charge,
                after.read_records - before.read_records,
                after.written_records - before.written_records,
            );
        }
        let start = Instant::now();
        revision = last.to_string();
        pi_commit(group, &revision);
        time("publish", last, start);
        if first == 1 {
            time("first-publish", first, session);
        }
    }
    let start = Instant::now();
    drop(store);
    time("close", 0, start);
    time("session", 0, session);
}

fn session_ih(path: &Path, work: &Work, count: usize, batch: usize, gc: bool) {
    let start = Instant::now();
    let code = ih_compile(&work.step);
    time("compile", 1, start);
    let whole_session = Instant::now();
    let start = Instant::now();
    let store = Rc::new(RefCell::new(SqliteHeapStore::open(path).unwrap()));
    time("open", 0, start);
    let start = Instant::now();
    let mut session = resume_from_store_lazy(store.clone(), &sig()).unwrap();
    set_limits(session.machine_mut());
    time("attach", 0, start);
    for first in (1..=count).step_by(batch) {
        let last = count.min(first + batch - 1);
        for turn in first..=last {
            if gc {
                let start = Instant::now();
                let stats = full_collect(&mut session, &*store.borrow()).unwrap();
                log(
                    "collect",
                    turn,
                    start.elapsed(),
                    u64::from(stats.slots_reclaimed),
                    0,
                    0,
                );
                assert!(stats.slots_reclaimed > 0);
            } else {
                let start = Instant::now();
                let linked = ih_link(session.machine_mut(), &code);
                time("link", turn, start);
                let start = Instant::now();
                let outcome = ih_run(session.machine_mut(), &linked, (work.expected)(turn));
                log(
                    "run",
                    turn,
                    start.elapsed(),
                    outcome.computrons_this_run,
                    0,
                    0,
                );
            }
        }
        let start = Instant::now();
        if gc {
            session.set_collections(last as u64);
        } else {
            session.set_cranks(last as u64);
        }
        checkpoint_to_store(&mut session, &sig(), &mut *store.borrow_mut()).unwrap();
        time("publish", last, start);
        if first == 1 {
            time("first-publish", first, whole_session);
        }
    }
    let start = Instant::now();
    drop(session);
    Rc::try_unwrap(store)
        .ok()
        .unwrap()
        .into_inner()
        .close()
        .unwrap();
    time("close", 0, start);
    time("session", 0, whole_session);
}

fn verify(path: &Path, work: &Work, engine: &str, count: usize, batch: usize, gc: bool) {
    let start = Instant::now();
    if engine == "pi" {
        let store = SqliteStore::open_finalization_registry(path).unwrap();
        let revision = count.to_string();
        let previous = (count - 1) / batch * batch;
        let previous = previous.to_string();
        assert!(matches!(
            store.reconcile(Some(&previous), &revision, true),
            Reconciliation::Committed(ref result) if result.revision == revision
        ));
        assert_eq!(
            store.snapshot().unwrap().unwrap().frontier,
            (count + 1).to_string()
        );
        let mut group = store.begin(Some(&revision)).unwrap();
        pi_run(&mut group, &work.probe, (work.expected)(count));
        group.discard().unwrap();
    } else {
        let store = Rc::new(RefCell::new(SqliteHeapStore::open(path).unwrap()));
        let manifest = store.borrow().manifest().unwrap();
        assert_eq!(manifest.epoch, (1 + count.div_ceil(batch)) as u64);
        assert_eq!(manifest.cranks, if gc { 0 } else { count as u64 });
        assert_eq!(manifest.collections, if gc { count as u64 } else { 0 });
        let mut session = resume_from_store_lazy(store.clone(), &sig()).unwrap();
        set_limits(session.machine_mut());
        let code = ih_link(session.machine_mut(), &ih_compile(&work.probe));
        ih_run(session.machine_mut(), &code, (work.expected)(count));
        drop(session);
        Rc::try_unwrap(store)
            .ok()
            .unwrap()
            .into_inner()
            .close()
            .unwrap();
    }
    time("verify", 0, start);
}

// Abrupt process exit deliberately bypasses both adapters' Drop paths.
fn interrupt(path: &Path, work: &Work, engine: &str, publish: bool) -> ! {
    let start = Instant::now();
    if engine == "pi" {
        let store = SqliteStore::open_finalization_registry(path).unwrap();
        let mut group = store.begin(Some("0")).unwrap();
        pi_run(&mut group, &work.step, 1);
        if publish {
            pi_commit(group, "1");
        }
        time("before-exit", 0, start);
        flush();
        std::process::exit(71);
    }
    let store = Rc::new(RefCell::new(SqliteHeapStore::open(path).unwrap()));
    let mut session = resume_from_store_lazy(store.clone(), &sig()).unwrap();
    let code = ih_link(session.machine_mut(), &ih_compile(&work.step));
    ih_run(session.machine_mut(), &code, 1);
    if publish {
        session.set_cranks(1);
        checkpoint_to_store(&mut session, &sig(), &mut *store.borrow_mut()).unwrap();
    }
    time("before-exit", 0, start);
    flush();
    std::process::exit(71);
}

fn recover(path: &Path, work: &Work, engine: &str, published: bool) {
    let all = Instant::now();
    let expected = usize::from(published);
    if engine == "pi" {
        let start = Instant::now();
        let store = SqliteStore::open_finalization_registry(path).unwrap();
        time("open", 0, start);
        let start = Instant::now();
        let outcome = store.reconcile(Some("0"), "1", true);
        if published {
            assert!(matches!(
                outcome,
                Reconciliation::Committed(ref check) if check.revision == "1"
            ));
        } else {
            assert_eq!(outcome, Reconciliation::Unpublished);
        }
        time("head", 0, start);
        let start = Instant::now();
        let revision = expected.to_string();
        let mut group = store.begin(Some(&revision)).unwrap();
        pi_run(&mut group, &work.probe, expected);
        group.discard().unwrap();
        drop(store);
        time("probe-close", 0, start);
    } else {
        let start = Instant::now();
        let store = Rc::new(RefCell::new(SqliteHeapStore::open(path).unwrap()));
        time("open", 0, start);
        let start = Instant::now();
        let manifest = store.borrow().manifest().unwrap();
        assert_eq!(manifest.epoch, 1 + expected as u64);
        assert_eq!(manifest.cranks, expected as u64);
        time("head", 0, start);
        let start = Instant::now();
        let mut session = resume_from_store_lazy(store.clone(), &sig()).unwrap();
        let code = ih_link(session.machine_mut(), &ih_compile(&work.probe));
        ih_run(session.machine_mut(), &code, expected);
        drop(session);
        Rc::try_unwrap(store)
            .ok()
            .unwrap()
            .into_inner()
            .close()
            .unwrap();
        time("probe-close", 0, start);
    }
    time("total", 0, all);
}

fn run() {
    let args: Vec<_> = env::args().collect();
    let command = &args[1];
    if command == "sqlite-version" {
        println!("{}", rusqlite::version());
        return;
    }
    let engine = &args[2];
    let path = Path::new(&args[3]);
    let kind = &args[4];
    let size = args[5].parse().unwrap();
    let work = work(kind, size);
    let whole = Instant::now();
    match command.as_str() {
        "seed" if engine == "pi" => seed_pi(path, &work),
        "seed" => seed_ih(path, &work),
        "interrupt" | "lost" => interrupt(path, &work, engine, command == "lost"),
        "recover-interrupt" | "recover-lost" => {
            recover(path, &work, engine, command == "recover-lost")
        }
        "session" | "verify" => {
            let count = args[6].parse().unwrap();
            let batch = args[7].parse().unwrap();
            assert!(count > 0 && batch > 0);
            if kind == "gc" || kind.starts_with("view") {
                assert_eq!(count, 1);
            }
            match (command.as_str(), engine.as_str()) {
                ("session", "pi") => session_pi(path, &work, count, batch, kind == "gc"),
                ("session", "ih") => session_ih(path, &work, count, batch, kind == "gc"),
                ("verify", _) => verify(path, &work, engine, count, batch, kind == "gc"),
                _ => panic!("unrecognized engine"),
            }
        }
        _ => panic!("unrecognized command"),
    }
    time("child", 0, whole);
    flush();
}

fn main() {
    std::thread::Builder::new()
        .stack_size(ironhorse_vm::NATIVE_STACK_BYTES)
        .spawn(run)
        .unwrap()
        .join()
        .unwrap();
}
