//! Standalone fixture writer linked against the archived profile-40 native library.
#![forbid(unsafe_code)]

use std::{env, fs, path::Path};

use pigiron::{
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    sqlite::SqliteStore,
    store::{NextHead, Publication, StoreGroup},
    vm::{create_async_iteration_compartment, run_delivery, DeliveryProgress, Endowment},
};

const PROFILE: ScriptProfile = ScriptProfile::AsyncIteration;
const SEED: &str = include_str!("v40-seed.js");
const REPLAY: &str = "ready({value: 40, done: false});";
const LIMIT: u64 = 1_000_000;

fn publish(group: impl StoreGroup, revision: &str) {
    assert_eq!(group.checkpoint_format(), "40");
    assert!(matches!(
        group.commit(
            NextHead {
                revision: revision.into(),
                format_version: "40".into(),
                consumer: vec![],
            },
            &[]
        ),
        Publication::Committed(_)
    ));
}

fn work(group: &mut impl StoreGroup, source: &str) -> u64 {
    let DeliveryProgress::Quiescent { fuel } = run_delivery(group, 1, source, LIMIT).unwrap()
    else {
        panic!("delivery did not quiesce");
    };
    assert_eq!(fuel.schedule, "pigiron-script-work-40");
    fuel.consumed
}

fn main() {
    let dir = env::args_os().nth(1).unwrap();
    let parked = Path::new(&dir).join("v40-parked.sqlite");
    let settled = Path::new(&dir).join("v40-settled.sqlite");
    {
        let store = SqliteStore::open(&parked).unwrap();
        let mut group = store.begin(None).unwrap();
        create_async_iteration_compartment(
            &mut group,
            1,
            &[Endowment {
                name: "out".into(),
                tag: 40,
            }],
        )
        .unwrap();
        for source in [SEED, REPLAY] {
            let artifact = compile_artifact_for_profile(source, PROFILE).unwrap();
            assert_eq!(&artifact.bytes()[8..12], &[2, 0, 40, 0]);
            install_for_profile(&mut group, 1, &artifact, PROFILE).unwrap();
        }
        println!("seed {}", work(&mut group, SEED));
        publish(group, "parked");
    }
    fs::copy(parked, &settled).unwrap();
    let store = SqliteStore::open(&settled).unwrap();
    let mut group = store.begin(Some("parked")).unwrap();
    println!("settlement {}", work(&mut group, REPLAY));
    publish(group, "settled");
    let head = store.snapshot().unwrap().unwrap();
    println!("{:?}", store.batch(&head, "settled").unwrap().unwrap());
}
