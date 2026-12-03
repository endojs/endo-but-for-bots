//! Replay a genuine primitive-only BigInt checkpoint with its original behavior.
#![forbid(unsafe_code)]
#![cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]

use std::{fs, path::Path};

use pigiron::{
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    sqlite::SqliteStore,
    store::{NextHead, Publication, StoreGroup, ARRAY_PROTOTYPE_TO_STRING_FORMAT},
    vm::{create_array_prototype_to_string_compartment, run_delivery, DeliveryProgress, Endowment},
};

#[allow(dead_code)]
#[path = "support/checkpoint_points.rs"]
mod checkpoint_points;
#[allow(dead_code)]
#[path = "support/cold.rs"]
mod cold;

const PROFILE: ScriptProfile = ScriptProfile::ArrayPrototypeToString56;
const SETUP: &str = r#"
    'use strict';
    globalThis.oldInteger = 9007199254740993n;
    const waiting = new Promise(resolve => { globalThis.finish = resolve; });
    async function witness() {
        const original = oldInteger;
        const settled = await waiting;
        if (typeof BigInt === 'undefined' && original === oldInteger &&
            settled === original + 1n && String(original) === '9007199254740993') {
            emit(new Uint8Array([56, 1]));
        }
    }
    witness();
"#;
const REPLAY: &str = "finish(oldInteger + 1n);";
const BOX: &str = "emit(new Uint8Array([0])); Object(oldInteger);";
const NUMBER: &str = "emit(new Uint8Array([0])); Number(oldInteger);";
const BUDGET: u64 = 100_000;
const REPLAY_FUEL: u64 = 660;
const PARKED: &str = "6123a9e3b9551a10c9e5457f5e31933568e995ae5b0105c043f8935781dbdbcd";
const SETTLED: &str = "e01efd1cdb1bca30fd4d474fa3f5626409776b68a3a8e0cd0a0fd02285a9761c";

fn publish(group: impl StoreGroup, revision: &str) {
    assert!(matches!(
        group.commit(
            NextHead {
                revision: revision.to_owned(),
                format_version: ARRAY_PROTOTYPE_TO_STRING_FORMAT.to_owned(),
                consumer: vec![],
            },
            &[]
        ),
        Publication::Committed(_)
    ));
}

#[test]
#[ignore = "historical producer; supply an unused PIGIRON_BIGINT56_SEED destination"]
fn seed_primitive_checkpoint() {
    let path = std::env::var_os("PIGIRON_BIGINT56_SEED").unwrap();
    assert!(!Path::new(&path).exists());
    let store = SqliteStore::open(&path).unwrap();
    let mut group = store.begin(None).unwrap();
    create_array_prototype_to_string_compartment(
        &mut group,
        1,
        &[Endowment {
            name: "emit".into(),
            tag: 56,
        }],
    )
    .unwrap();
    for source in [SETUP, REPLAY, BOX, NUMBER] {
        let artifact = compile_artifact_for_profile(source, PROFILE).unwrap();
        install_for_profile(&mut group, 1, &artifact, PROFILE).unwrap();
    }
    assert!(matches!(
        run_delivery(&mut group, 1, SETUP, BUDGET).unwrap(),
        DeliveryProgress::Quiescent { .. }
    ));
    publish(group, "parked");
}

#[test]
fn primitive_checkpoint_retains_conversion_failures_and_exact_resume() {
    let fixture = cold::Fixture::new();
    let path = fixture.path();
    fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/support/bigint-objects56/profile56.sqlite"),
        &path,
    )
    .unwrap();
    let store = SqliteStore::open(&path).unwrap();
    assert_eq!(
        checkpoint_points::point_digest(&checkpoint_points::points(&path)),
        PARKED
    );
    let mut group = store.begin(Some("parked")).unwrap();
    for source in [BOX, NUMBER] {
        assert_eq!(
            run_delivery(&mut group, 1, source, BUDGET).unwrap(),
            DeliveryProgress::Rejected
        );
    }
    assert!(matches!(
        run_delivery(&mut group, 1, REPLAY, REPLAY_FUEL - 1).unwrap(),
        DeliveryProgress::FuelExhausted { fuel } if fuel.consumed == REPLAY_FUEL - 1
    ));
    assert_eq!(
        checkpoint_points::point_digest(&checkpoint_points::points(&path)),
        PARKED
    );
    let progress = run_delivery(&mut group, 1, REPLAY, REPLAY_FUEL).unwrap();
    let DeliveryProgress::Quiescent { fuel } = progress else {
        panic!("{progress:?}")
    };
    assert_eq!(fuel.remaining, 0);
    assert_eq!(fuel.schedule, PROFILE.schedule());
    publish(group, "settled");
    let head = store.snapshot().unwrap().unwrap();
    let batch = store.batch(&head, "settled").unwrap().unwrap();
    assert_eq!(batch.len(), 1);
    assert_eq!(
        (batch[0].ordinal, batch[0].tag, batch[0].payload.as_slice()),
        (0, 56, &[56, 1][..])
    );
    assert_eq!(
        checkpoint_points::point_digest(&checkpoint_points::points(&path)),
        SETTLED
    );
}
