#![forbid(unsafe_code)]
#[path = "ironhorse_engine.rs"]
#[allow(dead_code, unused_imports)]
mod ironhorse_engine;
use ironhorse_engine::engine::{
    CadencePolicy, HeapStoreOptions, MachineError, MeterBounds, PersistentMachine,
};
use pigiron::{
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    sqlite::{NextHead, Publication, Reconciliation, SqliteStore},
    store::FINALIZATION_CLEANUP_FORMAT,
    vm::{create_finalization_registry_compartment, run_delivery, DeliveryProgress, Endowment},
};
use std::path::Path;
const SEED: &str = r#""use strict"; globalThis.n = 7;"#;
const A: &str = r#""use strict"; globalThis.n = 41;"#;
const B: &str =
    r#""use strict"; globalThis.n += 1; let i = 0; while(i < 5000) { i += 1; } globalThis.n;"#;
const READ: &str = r#""use strict"; globalThis.n;"#;
const EMIT: &str = r#""use strict"; emit(new Uint8Array([globalThis.n]));"#;
fn iron(path: &Path, retry: bool) {
    let mut options = HeapStoreOptions {
        path: path.to_owned(),
        signature: "paired-rollback-v1".into(),
        cadence: CadencePolicy::default(),
        meter: MeterBounds::per_crank(5_000_000),
        global_names: None,
    };
    options.cadence.checkpoint_every = 10;
    let mut machine = PersistentMachine::open(&options).unwrap();
    machine.eval(SEED).unwrap();
    machine.close().unwrap();
    if retry {
        options.meter = MeterBounds::per_crank(5_000);
    }
    let mut machine = PersistentMachine::open(&options).unwrap();
    let initial = machine.epoch().unwrap();
    let first = machine.eval(A).unwrap();
    assert_eq!(first.result, "41");
    assert_eq!(machine.epoch().unwrap(), initial);
    if retry {
        let error = machine.eval(B).unwrap_err();
        assert!(
            matches!(error, MachineError::MeterAbort { .. }),
            "{error:?}"
        );
        assert_eq!(machine.epoch().unwrap(), initial);
        let after = machine.eval(READ).unwrap().result;
        println!("IronHorse after abort: {after}");
        assert_eq!(after, "7");
        machine.close().unwrap();
        options.meter = MeterBounds::per_crank(5_000_000);
        machine = PersistentMachine::open(&options).unwrap();
        machine.eval(A).unwrap();
    }
    assert_eq!(machine.eval(B).unwrap().result, "42");
    machine.close().unwrap();
    let mut reopened = PersistentMachine::open(&options).unwrap();
    assert_eq!(reopened.eval(READ).unwrap().result, "42");
    println!("IronHorse retry={retry} reopened=42");
    reopened.close().unwrap();
}
fn pig(path: &Path, retry: bool) {
    let store = SqliteStore::open_finalization_registry(path).unwrap();
    let mut g = store.begin(None).unwrap();
    create_finalization_registry_compartment(
        &mut g,
        1,
        &[Endowment {
            name: "emit".into(),
            tag: 1,
        }],
    )
    .unwrap();
    let p = ScriptProfile::FinalizationRegistry69;
    let a = format!("{A} {EMIT}");
    let b = B.replace("let i", "emit(new Uint8Array([globalThis.n])); let i");
    for s in [SEED, &a, &b, EMIT] {
        let compiled = compile_artifact_for_profile(s, p).unwrap();
        install_for_profile(&mut g, 1, &compiled, p).unwrap();
    }
    let next = |r: &str| NextHead {
        revision: r.into(),
        format_version: FINALIZATION_CLEANUP_FORMAT.into(),
        consumer: vec![],
    };
    assert!(matches!(
        run_delivery(&mut g, 1, SEED, 1_000_000).unwrap(),
        DeliveryProgress::Quiescent { .. }
    ));
    assert!(matches!(
        g.commit(next("seed"), &[]),
        Publication::Committed(_)
    ));
    let mut g = store.begin(Some("seed")).unwrap();
    assert!(matches!(
        run_delivery(&mut g, 1, &a, 1_000_000).unwrap(),
        DeliveryProgress::Quiescent { .. }
    ));
    if retry {
        assert!(matches!(
            run_delivery(&mut g, 1, &b, 1_000).unwrap(),
            DeliveryProgress::FuelExhausted { .. }
        ));
        assert_eq!(store.snapshot().unwrap().unwrap().revision, "seed");
    }
    assert!(matches!(
        run_delivery(&mut g, 1, &b, 1_000_000).unwrap(),
        DeliveryProgress::Quiescent { .. }
    ));
    assert!(matches!(
        g.commit(next("pair"), &[]),
        Publication::Committed(_)
    ));
    drop(store);
    let store = SqliteStore::open_finalization_registry(path).unwrap();
    assert!(matches!(
        store.reconcile(Some("seed"), "pair", true),
        Reconciliation::Committed(_)
    ));
    let head = store.snapshot().unwrap().unwrap();
    let batch = store.batch(&head, "pair").unwrap().unwrap();
    assert_eq!(head.frontier, "3");
    let outputs: Vec<_> = batch.iter().map(|r| r.payload.clone()).collect();
    assert_eq!(outputs, [vec![41], vec![42]]);
    let mut g = store.begin(Some("pair")).unwrap();
    assert!(matches!(
        run_delivery(&mut g, 1, EMIT, 1_000_000).unwrap(),
        DeliveryProgress::Quiescent { .. }
    ));
    assert!(matches!(
        g.commit(next("read"), &[]),
        Publication::Committed(_)
    ));
    let head = store.snapshot().unwrap().unwrap();
    let batch = store.batch(&head, "read").unwrap().unwrap();
    assert_eq!(batch[0].payload, vec![42]);
    println!("PigIron retry={retry} reopened=42 outputs={outputs:?}");
}
fn main() {
    let dir = std::env::temp_dir().join(format!("paired-rollback-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    for retry in [false, true] {
        iron(&dir.join(format!("iron-{retry}.db")), retry);
        pig(&dir.join(format!("pig-{retry}.db")), retry);
    }
    std::fs::remove_dir_all(dir).unwrap();
}
