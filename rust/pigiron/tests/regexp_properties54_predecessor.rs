//! Replay the original profile 53 property rejection and lookahead result.
#![cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]

use std::fs;

use pigiron::{
    program_wire::{compile_artifact_for_profile, load_artifact, ScriptProfile},
    sqlite::SqliteStore,
    store::{NextHead, Publication, StoreGroup, ARRAY_REDUCTION_FORMAT},
    vm::{run_delivery, DeliveryProgress},
};

#[path = "support/checkpoint_points.rs"]
mod checkpoint_points;
#[allow(dead_code)]
#[path = "support/cold.rs"]
mod cold;

const REPLAY: &str = include_str!("support/regexp53/replay-53.js.txt");
const UNSUPPORTED: &str = include_str!("support/regexp53/unsupported-53.js.txt");
const PARKED: &[u8] = include_bytes!("support/regexp53/v53-base.sqlite");
const CODE: &[u8] = include_bytes!("support/regexp53/v53-replay.code");

#[test]
fn frozen_profile_53_code_and_checkpoint_keep_admission_and_replay() {
    let profile = ScriptProfile::ArrayReduction53;
    assert_eq!(load_artifact(CODE).unwrap().profile(), profile);
    assert_eq!(
        compile_artifact_for_profile(REPLAY, profile)
            .unwrap()
            .bytes(),
        CODE
    );

    let fixture = cold::Fixture::new();
    let path = fixture.path();
    fs::write(&path, PARKED).unwrap();
    assert_eq!(
        checkpoint_points::point_digest(&checkpoint_points::points(&path)),
        "90a874d4831c60da0f4650195ae865a1e8b86d6edcd8bb2ae616d01d186e867a"
    );
    let store = SqliteStore::open(&path).unwrap();
    let mut group = store.begin(Some("parked")).unwrap();
    assert_eq!(group.checkpoint_format(), ARRAY_REDUCTION_FORMAT);

    assert_eq!(
        run_delivery(&mut group, 1, UNSUPPORTED, 100_000).unwrap(),
        DeliveryProgress::Rejected
    );
    assert!(matches!(
        run_delivery(&mut group, 1, REPLAY, 217).unwrap(),
        DeliveryProgress::FuelExhausted { fuel } if fuel.schedule == profile.schedule()
    ));
    assert!(matches!(
        run_delivery(&mut group, 1, REPLAY, 218).unwrap(),
        DeliveryProgress::Quiescent { fuel }
            if fuel.schedule == profile.schedule() && fuel.consumed == 218 && fuel.remaining == 0
    ));
    assert!(matches!(
        group.commit(
            NextHead {
                revision: "replayed".into(),
                format_version: ARRAY_REDUCTION_FORMAT.into(),
                consumer: vec![],
            },
            &[],
        ),
        Publication::Committed(_)
    ));
    let head = store.snapshot().unwrap().unwrap();
    let batch = store.batch(&head, "replayed").unwrap().unwrap();
    assert_eq!(batch.len(), 1);
    assert_eq!((batch[0].ordinal, batch[0].tag), (0, 53));
    assert_eq!(batch[0].payload, [53]);
    assert_eq!(
        checkpoint_points::point_digest(&checkpoint_points::points(&path)),
        "f5be700a6b8256a36bb31fdc11058ba2ebf483053113d80b7b0a888032ea1319"
    );
}
