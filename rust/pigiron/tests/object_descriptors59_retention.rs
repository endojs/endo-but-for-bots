//! Retain the exact profile 59 consumer checkpoint and descriptor behavior.
#![forbid(unsafe_code)]
#![cfg(all(
    feature = "conformance-cli",
    feature = "native-sqlite",
    not(target_arch = "wasm32")
))]

use std::{fs, num::NonZeroU128, path::Path};

use pigiron::{
    heap::Value,
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    sqlite::SqliteStore,
    store::{
        Head, NextHead, Publication, StoreGroup, BIGINT_OPERATORS_CONSUMER_MESSAGE_DELIVERY_FORMAT,
    },
    vm::{
        evaluate, open_consumer, recover_resolver, release_resolver, run_resolver_delivery,
        DeliveryProgress, Evaluation, GuestError, Lineage, Origin, PinToken, Scalar,
    },
};

#[allow(dead_code)]
#[path = "support/checkpoint_points.rs"]
mod checkpoint_points;
#[allow(dead_code)]
#[path = "support/cold.rs"]
mod cold;

const PROFILE: ScriptProfile = ScriptProfile::BigIntOperators59;
const LINEAGE: Lineage = Lineage::new([0x35; 32]);
const ORIGIN: Origin = Origin::new(LINEAGE, 1);
const CONSUMER_SCHEDULE: &str = "pigiron-script-work-59+consumer-invoke-1";
const REPLAY_FUEL: u64 = 2598;
const DESCRIPTOR_FUEL: u64 = 532;
const REJECTED_GRANT: u64 = 100_000;
const SOURCE: &[u8] = include_bytes!("support/object-descriptors59/profile59-consumer.sqlite");
const OLD_DESCRIPTORS: &str = include_str!("support/object-descriptors59/old-descriptors.js");
const REJECTED_CREATE: &str = include_str!("support/object-descriptors59/rejected-create.js");
const SOURCE_DIGEST: &str = "3b19433f58b7d1a36e2cee8cf0de3d75be9ed30f6d4900d971a178c886a37955";
const PENDING_DIGEST: &str = "3ac73f542b635ce5532552177bd21ab678fe3e14c914026dd832b6abf29f47ca";
const RETIRED_DIGEST: &str = "b5f4e49718d7ad10edb7d8b7272e03db32f9486d3ca8b938ade2c875ac19ee78";

fn point_digest(path: &Path) -> String {
    checkpoint_points::point_digest(&checkpoint_points::points(path))
}

fn restore_fixture(path: &Path) -> (SqliteStore, Head) {
    assert_eq!(checkpoint_points::digest(SOURCE), SOURCE_DIGEST);
    assert!(!path.exists());
    fs::write(path, SOURCE).unwrap();
    let store = SqliteStore::open(path).unwrap();
    let head = store.snapshot().unwrap().unwrap();
    assert_eq!(
        head.format_version,
        BIGINT_OPERATORS_CONSUMER_MESSAGE_DELIVERY_FORMAT
    );
    assert_eq!(head.revision, "pending");
    assert_eq!(head.frontier, "2");
    assert_eq!(head.consumer, 1u128.to_be_bytes());
    assert!(store.batch(&head, "retired").unwrap().is_none());
    assert_eq!(point_digest(path), PENDING_DIGEST);
    (store, head)
}

fn publish(group: impl StoreGroup, before: &Head, revision: &str) {
    assert!(matches!(
        group.commit(
            NextHead {
                revision: revision.into(),
                format_version: before.format_version.clone(),
                consumer: before.consumer.clone(),
            },
            &[],
        ),
        Publication::Committed(_)
    ));
}

fn reply(group: &mut impl StoreGroup, token: &PinToken, budget: u64) -> DeliveryProgress {
    run_resolver_delivery(
        group,
        ORIGIN,
        token,
        Scalar::NumberBits(42.0f64.to_bits()),
        budget,
    )
    .unwrap()
}

#[test]
fn pinned_compound_reference_rolls_back_and_replays_at_the_predecessor_grant() {
    let fixture = cold::Fixture::new();
    let path = fixture.path();
    let (store, pending) = restore_fixture(&path);
    let serial = NonZeroU128::new(u128::from_be_bytes(
        pending.consumer.as_slice().try_into().unwrap(),
    ))
    .unwrap();
    {
        let token = recover_resolver(&store, &pending, ORIGIN, serial)
            .unwrap()
            .unwrap();
        let mut group = open_consumer(&store, &pending, LINEAGE).unwrap();
        let DeliveryProgress::FuelExhausted { fuel } = reply(&mut group, &token, REPLAY_FUEL - 1)
        else {
            panic!("expected one-credit-short predecessor resume to exhaust");
        };
        assert_eq!(fuel.schedule, CONSUMER_SCHEDULE);
        assert_eq!(fuel.initial, REPLAY_FUEL - 1);
        assert_eq!(fuel.consumed, REPLAY_FUEL - 1);
        assert_eq!(fuel.remaining, 0);
        group.discard().unwrap();
    }
    drop(store);

    let store = SqliteStore::open(&path).unwrap();
    assert_eq!(store.snapshot().unwrap(), Some(pending.clone()));
    assert_eq!(point_digest(&path), PENDING_DIGEST);
    assert!(store.batch(&pending, "retired").unwrap().is_none());
    let token = recover_resolver(&store, &pending, ORIGIN, serial)
        .unwrap()
        .unwrap();
    let mut group = open_consumer(&store, &pending, LINEAGE).unwrap();
    let DeliveryProgress::Quiescent { fuel } = reply(&mut group, &token, REPLAY_FUEL) else {
        panic!("expected exact predecessor replay to complete");
    };
    assert_eq!(fuel.schedule, CONSUMER_SCHEDULE);
    assert_eq!(
        (fuel.initial, fuel.consumed, fuel.remaining),
        (REPLAY_FUEL, REPLAY_FUEL, 0)
    );
    assert!(release_resolver(&mut group, ORIGIN, &token).unwrap());
    publish(group, &pending, "retired");

    let retired = store.snapshot().unwrap().unwrap();
    assert_eq!(retired.frontier, "3");
    assert_eq!(retired.format_version, pending.format_version);
    assert_eq!(retired.consumer, pending.consumer);
    assert!(recover_resolver(&store, &retired, ORIGIN, serial)
        .unwrap()
        .is_none());
    let batch = store.batch(&retired, "retired").unwrap().unwrap();
    assert_eq!(batch.len(), 1);
    assert_eq!(
        (batch[0].ordinal, batch[0].tag, batch[0].payload.as_slice()),
        (0, 35, &[42][..])
    );
    assert_eq!(point_digest(&path), RETIRED_DIGEST);
}

#[test]
fn retained_consumer_observes_predecessor_singular_order_and_bulk_boundaries() {
    let fixture = cold::Fixture::new();
    let (store, pending) = restore_fixture(&fixture.path());
    let mut group = open_consumer(&store, &pending, LINEAGE).unwrap();
    for source in [REJECTED_CREATE, OLD_DESCRIPTORS] {
        let artifact = compile_artifact_for_profile(source, PROFILE).unwrap();
        install_for_profile(&mut group, 1, &artifact, PROFILE).unwrap();
    }
    let (progress, outcome) = evaluate(&mut group, 1, REJECTED_CREATE, REJECTED_GRANT).unwrap();
    assert_eq!(progress, DeliveryProgress::Rejected);
    assert!(matches!(
        outcome,
        Some(Evaluation::Abrupt(GuestError::Unsupported))
    ));
    let (progress, outcome) = evaluate(&mut group, 1, OLD_DESCRIPTORS, DESCRIPTOR_FUEL).unwrap();
    let DeliveryProgress::Quiescent { fuel } = progress else {
        panic!("expected the predecessor descriptor witness to complete: {progress:?}");
    };
    assert!(matches!(
        outcome,
        Some(Evaluation::Completed(Value::Bool(true)))
    ));
    assert_eq!(fuel.schedule, PROFILE.schedule());
    assert_eq!(
        (fuel.initial, fuel.consumed, fuel.remaining),
        (DESCRIPTOR_FUEL, DESCRIPTOR_FUEL, 0)
    );
    publish(group, &pending, "descriptors");
    let head = store.snapshot().unwrap().unwrap();
    let batch = store.batch(&head, "descriptors").unwrap().unwrap();
    assert_eq!(batch.len(), 2);
    for (ordinal, output) in batch.iter().enumerate() {
        assert_eq!(output.ordinal, ordinal as u64);
        assert_eq!(output.revision, "descriptors");
        assert_eq!(output.tag, 35);
        assert_eq!(output.payload, [59, ordinal as u8]);
    }
}
