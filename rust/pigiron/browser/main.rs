#![forbid(unsafe_code)]

use pigiron::{
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    store::{
        browser::{read_frame, write_frame, BrowserStore},
        transfer::LogicalCheckpoint,
        MemoryStore, NextHead, Publication, Store, StoreGroup, ASYNC_FORMAT,
    },
    vm::{create_async_compartment, run_delivery, DeliveryProgress, Endowment, FuelAccounting},
};
use serde_json::{json, Value};

include!("async-fixture.rs");

const COMPARTMENT: u64 = 1;
const BUDGET: u64 = 10_000;
const OUT: &str = "function out(x) { emit(new Uint8Array([x])); }";

fn fuel_json(fuel: FuelAccounting) -> Value {
    json!({
        "schedule": fuel.schedule,
        "initial": fuel.initial,
        "consumed": fuel.consumed,
        "remaining": fuel.remaining,
    })
}

fn execute(group: &mut impl StoreGroup, source: &str) -> FuelAccounting {
    let progress = run_delivery(group, COMPARTMENT, source, BUDGET).unwrap();
    let DeliveryProgress::Quiescent { fuel } = progress else {
        panic!("fixture delivery did not quiesce: {progress:?}");
    };
    fuel
}

fn publish(group: impl StoreGroup, revision: &str, consumer: &[u8]) {
    let result = group.commit(
        NextHead {
            revision: revision.into(),
            format_version: ASYNC_FORMAT.into(),
            consumer: consumer.into(),
        },
        &[],
    );
    assert!(matches!(result, Publication::Committed(_)), "{result:?}");
}

fn inspect(store: &impl Store, retained: &[&str]) -> Value {
    let head = store.snapshot().unwrap().unwrap();
    let batches: Vec<_> = retained
        .iter()
        .map(|revision| {
            store
                .batch(&head, revision)
                .unwrap()
                .unwrap()
                .into_iter()
                .map(|record| {
                    json!({
                        "revision": record.revision, "ordinal": record.ordinal,
                        "tag": record.tag, "payload": record.payload,
                    })
                })
                .collect::<Vec<_>>()
        })
        .collect();
    json!({
        "revision": head.revision, "formatVersion": head.format_version,
        "frontier": head.frontier, "consumer": head.consumer, "batches": batches,
    })
}

fn seed(store: &impl Store) -> Value {
    let mut group = store.begin(None).unwrap();
    create_async_compartment(
        &mut group,
        COMPARTMENT,
        &[Endowment {
            name: "emit".into(),
            tag: 7,
        }],
    )
    .unwrap();
    for source in [OUT, SETUP, EARLIER, SETTLE, VERIFY] {
        let artifact = compile_artifact_for_profile(source, ScriptProfile::Async).unwrap();
        install_for_profile(&mut group, COMPARTMENT, &artifact, ScriptProfile::Async).unwrap();
    }
    let define = execute(&mut group, OUT);
    let setup = execute(&mut group, SETUP);
    publish(group, "pending", &[1]);
    json!({
        "compileCount": 5, "define": fuel_json(define), "setup": fuel_json(setup),
        "state": inspect(store, &["pending"]),
    })
}

fn resume(store: &impl Store, short_budget: Option<u64>) -> Value {
    let mut group = store.begin(Some("pending")).unwrap();
    let earlier = execute(&mut group, EARLIER);
    let exhausted = short_budget.map(|budget| {
        let progress = run_delivery(&mut group, COMPARTMENT, SETTLE, budget).unwrap();
        let DeliveryProgress::FuelExhausted { fuel } = progress else {
            panic!("one-credit-short delivery did not exhaust fuel: {progress:?}");
        };
        fuel_json(fuel)
    });
    let settle = execute(&mut group, SETTLE);
    publish(group, "settled", &[2]);
    json!({
        "compileCount": 0, "earlier": fuel_json(earlier), "settle": fuel_json(settle),
        "exhausted": exhausted, "state": inspect(store, &["pending", "settled"]),
    })
}

fn verify(store: &impl Store) -> Value {
    let mut group = store.begin(Some("settled")).unwrap();
    let fuel = execute(&mut group, VERIFY);
    publish(group, "verified", &[3]);
    json!({
        "compileCount": 0, "verify": fuel_json(fuel),
        "state": inspect(store, &["pending", "settled", "verified"]),
    })
}

fn main() {
    let command = read_frame().unwrap();
    let short_budget = command["shortBudget"].as_u64();
    let result = match command["command"].as_str() {
        Some("native") => {
            let store = MemoryStore::new();
            let seed = seed(&store);
            let resume = resume(&store, short_budget);
            let verify = verify(&store);
            json!({"seed": seed, "resume": resume, "verify": verify})
        }
        Some("nativeExport") => {
            let store = MemoryStore::new();
            let observation = seed(&store);
            let image = store.export_checkpoint("native-to-browser").unwrap();
            json!({"seed": observation, "transfer": image.to_json()})
        }
        Some("nativeImport") => {
            match LogicalCheckpoint::from_json(&command["transfer"], "browser-to-native") {
                Ok(image) => {
                    let store = MemoryStore::from_checkpoint(image);
                    let resume = resume(&store, None);
                    let verify = verify(&store);
                    json!({"resume": resume, "verify": verify})
                }
                Err(error) => json!({"error": format!("{error}")}),
            }
        }
        Some("validateTransfer") => {
            let validation =
                LogicalCheckpoint::from_json(&command["transfer"], "native-to-browser");
            json!({"valid": validation.is_ok(), "error": validation.err().map(|error| error.to_string())})
        }
        Some("seed") => seed(&BrowserStore::default()),
        Some("resume") => resume(&BrowserStore::default(), short_budget),
        Some("verify") => verify(&BrowserStore::default()),
        Some("inspect") => {
            let store = BrowserStore::default();
            let revisions: Vec<_> = command["revisions"]
                .as_array()
                .unwrap()
                .iter()
                .map(|revision| revision.as_str().unwrap())
                .collect();
            inspect(&store, &revisions)
        }
        _ => panic!("unrecognized trusted browser fixture command"),
    };
    write_frame(&json!({"result": result})).unwrap();
}
