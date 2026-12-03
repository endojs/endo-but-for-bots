//! Standalone fixture writer linked against the profile-42 revision at c1405af53.
#![forbid(unsafe_code)]

use std::{env, fs, path::Path};

use pigiron::{
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    sqlite::SqliteStore,
    store::{NextHead, Publication, StoreGroup},
    vm::{create_assignment_patterns_compartment, run_delivery, DeliveryProgress, Endowment},
};

const PROFILE: ScriptProfile = ScriptProfile::AssignmentPatterns;
const SEED: &str = include_str!("async-generator-setup.js");
const REPLAY: &str = include_str!("async-resolve.js");
const VERIFY: &str = include_str!("async-generator-resolved-check.js");
const SEED_LIMIT: u64 = 1_000_000;
const SETTLEMENT_COST: u64 = 298;
const VERIFICATION_COST: u64 = 59;

fn publish(group: impl StoreGroup, revision: &str) {
    assert_eq!(group.checkpoint_format(), "42");
    assert!(matches!(
        group.commit(
            NextHead {
                revision: revision.into(),
                format_version: "42".into(),
                consumer: vec![],
            },
            &[]
        ),
        Publication::Committed(_)
    ));
}

fn work(group: &mut impl StoreGroup, source: &str, budget: u64) -> u64 {
    let DeliveryProgress::Quiescent { fuel } = run_delivery(group, 1, source, budget).unwrap()
    else {
        panic!("delivery did not quiesce");
    };
    assert_eq!(fuel.schedule, "pigiron-script-work-42");
    fuel.consumed
}

fn main() {
    let dir = env::args_os().nth(1).unwrap();
    let parked = Path::new(&dir).join("v42-parked.sqlite");
    let settled = Path::new(&dir).join("v42-settled.sqlite");
    assert!(!parked.exists() && !settled.exists());
    {
        let store = SqliteStore::open(&parked).unwrap();
        let mut group = store.begin(None).unwrap();
        create_assignment_patterns_compartment(
            &mut group,
            1,
            &[Endowment {
                name: "out".into(),
                tag: 42,
            }],
        )
        .unwrap();
        for source in [SEED, REPLAY, VERIFY] {
            let artifact = compile_artifact_for_profile(source, PROFILE).unwrap();
            assert_eq!(&artifact.bytes()[8..12], &[2, 0, 42, 0]);
            install_for_profile(&mut group, 1, &artifact, PROFILE).unwrap();
        }
        println!("seed {}", work(&mut group, SEED, SEED_LIMIT));
        publish(group, "parked");
    }
    fs::copy(parked, &settled).unwrap();
    let store = SqliteStore::open(&settled).unwrap();
    let head = store.snapshot().unwrap().unwrap();
    let mut group = store.begin(Some("parked")).unwrap();
    assert!(matches!(
        run_delivery(&mut group, 1, REPLAY, SETTLEMENT_COST - 1).unwrap(),
        DeliveryProgress::FuelExhausted { .. }
    ));
    drop(group);
    assert_eq!(store.snapshot().unwrap().unwrap(), head);
    let mut group = store.begin(Some("parked")).unwrap();
    let consumed = work(&mut group, REPLAY, SETTLEMENT_COST);
    assert_eq!(consumed, SETTLEMENT_COST);
    println!("settlement {consumed}");
    publish(group, "settled");
    drop(store);
    fs::copy(&settled, Path::new(&dir).join("v42-verified.sqlite")).unwrap();
    let store = SqliteStore::open(Path::new(&dir).join("v42-verified.sqlite")).unwrap();
    let mut group = store.begin(Some("settled")).unwrap();
    let consumed = work(&mut group, VERIFY, VERIFICATION_COST);
    assert_eq!(consumed, VERIFICATION_COST);
    println!("verification {consumed}");
    publish(group, "verified");
    let head = store.snapshot().unwrap().unwrap();
    let batch = store.batch(&head, "verified").unwrap().unwrap();
    assert_eq!(batch.len(), 1);
    assert_eq!((batch[0].ordinal, batch[0].tag), (0, 42));
    assert_eq!(batch[0].payload, [42]);
}
