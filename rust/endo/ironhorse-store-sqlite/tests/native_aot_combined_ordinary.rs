//! Ordinary strict Script and shared store control for the frozen R3 inputs.
mod common;

use std::{cell::RefCell, rc::Rc};

use ironhorse_compile::{compile_atoms_units_with_meter, Goal, ParseMeter};
use ironhorse_runtime::IronhorseSourceCompiler;
use ironhorse_snapshot::{
    machine::{begin_shared_store_session, SharedStoreSession},
    store::{HeapStore, MemoryStore, StoreError},
    Signature,
};
use ironhorse_store_sqlite::SqliteHeapStore;
use ironhorse_vm::{
    Compartment, Halt, HostCallContext, HostCallError, HostCallable, HostCallableId, HostResult,
    Interp, Machine, Meter,
};
use serde_json::Value;

const INPUTS: &str =
    include_str!("../../../engine/targets/native/fixtures/native-aot-trial/combined-inputs.json");
const EXPECTED: &str =
    include_str!("../../../engine/targets/native/fixtures/native-aot-trial/combined-expected.json");

struct Recorder {
    active_probe: Option<Box<dyn Fn()>>,
    effects: RefCell<Vec<Vec<u8>>>,
}

impl HostCallable for Recorder {
    fn call<'scope>(&self, cx: &mut HostCallContext<'scope>) -> HostResult<'scope> {
        if let Some(probe) = &self.active_probe {
            probe();
        }
        let units = cx
            .string_units(cx.argument(0))
            .ok_or(HostCallError::Refuse)?;
        self.effects
            .borrow_mut()
            .push(serde_json::from_str(&String::from_utf16(&units).unwrap()).unwrap());
        Ok(cx.undefined())
    }
}

fn service() -> HostCallableId {
    HostCallableId {
        name: "ironhorse-test:m5-r3-ordinary-emit".into(),
        abi: 1,
    }
}

fn run(machine: &Machine, root: &Compartment, source: &str) -> (u64, u64) {
    let (code, symbols) = compile_atoms_units_with_meter(
        &source.encode_utf16().collect::<Vec<_>>(),
        Goal::Script,
        true,
        ParseMeter::new(),
    )
    .unwrap();
    let outcome = machine.evaluate_compartment_with_symbols_continuing_meter_shared(
        root,
        code.into(),
        &symbols,
        Meter::new(),
        None,
    );
    assert!(outcome.completed, "{:?}", outcome.halt);
    assert!(outcome.unhandled_rejection.is_none());
    (outcome.meter_raw_this_run, outcome.dispatched_this_run)
}

fn fresh(
    store: &mut dyn HeapStore,
    signature: &Signature,
    recorder: Rc<Recorder>,
) -> (SharedStoreSession, Compartment) {
    let machine = Machine::new();
    machine
        .set_source_compiler(Rc::new(IronhorseSourceCompiler))
        .unwrap();
    machine
        .register_host_callable(service(), recorder.clone())
        .unwrap();
    let mut root = machine.start_compartment();
    let callback = machine
        .host_function(&root, &service(), "recordBytes", 1, &[])
        .unwrap();
    root.define_global_value("recordBytes", &callback).unwrap();
    run(
        &machine,
        &root,
        r#"globalThis.emit = ((record, ArrayType, from, stringify) => bytes => {
            if (!(bytes instanceof ArrayType)) throw new TypeError("expected Uint8Array");
            record(stringify(from(bytes)));
        })(recordBytes, Uint8Array, Array.from, JSON.stringify);"#,
    );
    let session = begin_shared_store_session(machine, signature, store, 0)
        .unwrap_or_else(|(_, error)| panic!("initialize shared history: {error:?}"));
    (session, root)
}

fn pending(machine: &Interp, phase: usize) {
    let cluster = machine.promise_cluster_snapshot();
    if phase >= 4 {
        assert!(cluster.async_instances.is_empty());
        return;
    }
    let [activation] = &cluster.async_instances[..] else {
        panic!("expected one suspended async frame");
    };
    let result = cluster
        .promises
        .iter()
        .find(|row| row.owner == activation.result_promise)
        .unwrap();
    assert_eq!(result.state, 0);
    assert_eq!(result.reactions.len(), 1);
    let awaits: Vec<_> = cluster
        .promises
        .iter()
        .filter(|promise| {
            promise
                .reactions
                .iter()
                .any(|reaction| reaction.kind == 3 && reaction.a == activation.owner)
        })
        .collect();
    assert_eq!(awaits.len(), 1);
    assert_eq!(awaits[0].state, 0);
}

fn history(store: &mut dyn HeapStore, branch: &str) {
    let inputs: Value = serde_json::from_str(INPUTS).unwrap();
    let expected: Value = serde_json::from_str(EXPECTED).unwrap();
    let signature = Signature::new("m5-r3-ordinary-shared-control");
    let recorder = Rc::new(Recorder {
        active_probe: None,
        effects: RefCell::new(Vec::new()),
    });
    let (mut session, root) = fresh(store, &signature, recorder.clone());
    let predecessor = store.manifest().unwrap();
    let sections = store.small_section_hashes().unwrap();
    let finish = if branch == "fulfill" {
        "finishFulfill"
    } else {
        "finishReject"
    };
    let stages = [
        ("seed", "seed"),
        ("prefix", "prefix"),
        (branch, branch),
        ("finish", finish),
        ("observe", "observe"),
        ("mappedReopen", "mappedReopen"),
    ];
    for (index, &(input, transcript)) in stages.iter().enumerate() {
        let machine = session.machine();
        let (raw, dispatches) = run(machine, &root, inputs["trusted"][input].as_str().unwrap());
        let effects = recorder.effects.take();
        let expected_effects: Vec<Vec<u8>> = if input == "mappedReopen" {
            vec![vec![7, 0]]
        } else {
            serde_json::from_value(expected[transcript].clone()).unwrap()
        };
        assert_eq!(effects, expected_effects);
        machine
            .with_persistence(|machine| pending(machine, index + 1))
            .unwrap();
        if index == 0 {
            session.set_cranks(1);
            let refused = session.checkpoint(&signature, store);
            assert!(
                matches!(
                refused,
                Err(StoreError::PendingStateUnsupported {
                    row: "a live guest `Compartment`, whose environment binding no snapshot carries"
                })
            ),
                "{refused:?}"
            );
            assert_eq!(store.manifest().unwrap(), predecessor);
            assert_eq!(store.small_section_hashes().unwrap(), sections);
            println!("ordinary seed checkpoint refused {refused:?}");
        }
        println!("ordinary {input} raw={raw} dispatches={dispatches} effects={effects:?}");
    }
}

fn publication_probes() {
    let machine = Rc::new(Machine::new());
    let weak = Rc::downgrade(&machine);
    let recorder = Rc::new(Recorder {
        effects: RefCell::new(Vec::new()),
        active_probe: Some(Box::new(move || {
            assert!(matches!(
                weak.upgrade()
                    .unwrap()
                    .with_persistence(|i| i.is_publication_quiescent()),
                Err(Halt::MachineBusy)
            ));
        })),
    });
    let mut root = machine.start_compartment();
    machine
        .register_host_callable(service(), recorder.clone())
        .unwrap();
    let callback = machine
        .host_function(&root, &service(), "recordBytes", 1, &[])
        .unwrap();
    root.define_global_value("recordBytes", &callback).unwrap();
    let (code, symbols) = ironhorse_compile::compile_atoms(
        r#"recordBytes("[1]"); Promise.resolve().then(() => recordBytes("[2]"));"#,
    )
    .unwrap();
    let outcome = root.evaluate_with_symbols(&code, &symbols);
    assert!(outcome.completed);
    assert_eq!(recorder.effects.take(), [vec![1]]);
    machine
        .with_persistence(|i| {
            assert!(i.is_quiescent());
            assert!(!i.is_publication_quiescent());
        })
        .unwrap();
    assert!(machine.run_promise_jobs().completed);
    assert_eq!(recorder.effects.take(), [vec![2]]);
    assert!(machine
        .with_persistence(|i| i.is_publication_quiescent())
        .unwrap());
    println!("ordinary active and between-job publication probes refused");
}

#[test]
fn frozen_combined_shared_history() {
    std::thread::Builder::new()
        .stack_size(ironhorse_vm::NATIVE_STACK_BYTES)
        .spawn(|| {
            publication_probes();
            let directory = common::TempDir::new("ih-combined-ordinary");
            for branch in ["fulfill", "reject"] {
                history(&mut MemoryStore::default(), branch);
                let path = directory.join(format!("ordinary-{branch}.sqlite"));
                history(&mut SqliteHeapStore::open(path).unwrap(), branch);
            }
        })
        .unwrap()
        .join()
        .unwrap();
}
