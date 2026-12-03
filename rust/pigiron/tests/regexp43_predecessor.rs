//! Native profile 43 reads a suspended profile 42 assignment unchanged.
#![cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]

use std::{env, fs, path::Path, process::Command};

use pigiron::{
    sqlite::SqliteStore,
    store::{NextHead, Publication, StoreGroup},
    vm::{run_delivery, DeliveryProgress},
};

#[path = "support/checkpoint_points.rs"]
mod checkpoint_points;
#[allow(dead_code)]
#[path = "support/cold.rs"]
mod cold;

use checkpoint_points::{digest, point_digest, points};

const PARKED: &[u8] = include_bytes!("support/assignment-patterns/v42-parked.sqlite");
const RESOLVE: &str = include_str!("support/assignment-patterns/async-resolve.js");
const VERIFY: &str = include_str!("support/assignment-patterns/async-generator-resolved-check.js");
const SETTLEMENT_COST: u64 = 298;
const VERIFICATION_COST: u64 = 59;

fn replay(path: &Path, step: &str) {
    let output = Command::new(env::current_exe().unwrap())
        .args(["--exact", "profile_42_child", "--ignored", "--nocapture"])
        .env("PIGIRON_REGEXP_PREDECESSOR_DB", path)
        .env("PIGIRON_REGEXP_PREDECESSOR_STEP", step)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{step}: {} {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
#[ignore = "native subprocess entry for frozen profile 42 replay"]
fn profile_42_child() {
    let store = SqliteStore::open(env::var_os("PIGIRON_REGEXP_PREDECESSOR_DB").unwrap()).unwrap();
    let step = env::var("PIGIRON_REGEXP_PREDECESSOR_STEP").unwrap();
    let (revision, source, budget, next) = match step.as_str() {
        "short" => ("parked", RESOLVE, SETTLEMENT_COST - 1, "settled"),
        "settle" => ("parked", RESOLVE, SETTLEMENT_COST, "settled"),
        "verify" => ("settled", VERIFY, VERIFICATION_COST, "verified"),
        _ => panic!("unexpected predecessor replay step {step}"),
    };

    let head = store.snapshot().unwrap().unwrap();
    assert_eq!(head.revision, revision);
    assert_eq!(head.format_version, "42");
    let mut group = store.begin(Some(revision)).unwrap();
    let progress = run_delivery(&mut group, 1, source, budget).unwrap();
    if step == "short" {
        assert!(matches!(progress, DeliveryProgress::FuelExhausted { .. }));
        drop(group);
        assert_eq!(store.snapshot().unwrap().unwrap(), head);
        assert!(store.batch(&head, next).unwrap().is_none());
        return;
    }

    let DeliveryProgress::Quiescent { fuel } = progress else {
        panic!("{step} failed at {budget} credits: {progress:?}");
    };
    assert_eq!(fuel.schedule, "pigiron-script-work-42");
    assert_eq!(fuel.consumed, budget);
    assert_eq!(group.checkpoint_format(), "42");
    assert!(matches!(
        group.commit(
            NextHead {
                revision: next.into(),
                format_version: "42".into(),
                consumer: vec![],
            },
            &[]
        ),
        Publication::Committed(_)
    ));

    let head = store.snapshot().unwrap().unwrap();
    let batch = store.batch(&head, next).unwrap();
    if step == "verify" {
        let batch = batch.unwrap();
        assert_eq!(batch.len(), 1);
        assert_eq!((batch[0].ordinal, batch[0].tag), (0, 42));
        assert_eq!(batch[0].payload, [42]);
    } else {
        assert!(batch.is_none());
    }
}

#[test]
fn frozen_profile_42_assignment_replays_at_its_original_fuel_and_effects() {
    assert_eq!(
        digest(PARKED),
        "9a888bce26ad7991ae8ee2f47b2c4ac7ef6fd98a46a576ea5c5b6b38801b5dac"
    );
    let fixture = cold::Fixture::new();
    let path = fixture.path();
    fs::write(&path, PARKED).unwrap();
    let parked = points(&path);
    assert_eq!(
        point_digest(&parked),
        "edcb29fbb5f096c5b973409dd15ccff1224c3e7533a756fc88df7d5536cec330"
    );
    replay(&path, "short");
    assert_eq!(points(&path), parked);
    replay(&path, "settle");
    assert_eq!(
        point_digest(&points(&path)),
        "017ccabc8c29bd8c94c768745c3b33b2e0a9e25944926dc89edd889df5ffd828"
    );
    replay(&path, "verify");
    assert_eq!(
        point_digest(&points(&path)),
        "50199dab7307a55a9a941845fbc86df93c1bf3ee1aa24d27c830469d84d68ce4"
    );
}
