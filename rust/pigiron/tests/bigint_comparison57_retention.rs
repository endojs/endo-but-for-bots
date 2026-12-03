//! Replay a genuine profile 57 consumer checkpoint across comparison changes.
#![forbid(unsafe_code)]
#![cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]

use std::{fs, path::Path};

use pigiron::{
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    sqlite::SqliteStore,
    store::{NextHead, Publication, StoreGroup, BIGINT_OBJECTS_CONSUMER_MESSAGE_DELIVERY_FORMAT},
    vm::{
        create_bigint_objects_compartment, initialize_consumer_for_profile, open_consumer,
        run_delivery, DeliveryProgress, Endowment, Lineage,
    },
};

#[allow(dead_code)]
#[path = "support/checkpoint_points.rs"]
mod checkpoint_points;
#[allow(dead_code)]
#[path = "support/cold.rs"]
mod cold;

const PROFILE: ScriptProfile = ScriptProfile::BigIntObjects57;
const LINEAGE: Lineage = Lineage::new([0x57; 32]);
const BUDGET: u64 = 100_000;
const SETUP: &str = r#"
    'use strict';
    globalThis.box = Object(9007199254740993n);
    globalThis.peer = Object(box.valueOf());
    const waiting = new Promise(resolve => { globalThis.finish = resolve; });
    async function witness() {
        const original = box;
        const valueOf = BigInt.prototype.valueOf;
        const settled = await waiting;
        if (original === box && original !== peer &&
            valueOf.call(original) === peer.valueOf() &&
            original == 9007199254740993n &&
            settled == 9007199254740994n && settled !== original.valueOf() &&
            String(original) < String(settled) &&
            !(9007199254740993n === 9007199254740992)) {
            emit(new Uint8Array([57, 1]));
        }
    }
    witness();
    emit(new Uint8Array([57, 0]));
"#;
const REPLAY: &str = "finish(box.valueOf() + 1n);";
const REJECTED: &[&str] = &[
    "emit(new Uint8Array([99])); globalThis.peer = box; box == 9007199254740992;",
    "emit(new Uint8Array([99])); globalThis.peer = box; box < 9007199254740994;",
    "emit(new Uint8Array([99])); globalThis.peer = box; '9007199254740993' == box;",
    "emit(new Uint8Array([99])); globalThis.peer = box; '9007199254740994' > box;",
    "emit(new Uint8Array([99])); globalThis.peer = box; box < 9007199254740994n;",
];
const REPLAY_FUEL: u64 = 832;
const PARKED: &str = "78b3ec16d3aba79d4c9916b314da6eb523a0be57de497a620e5ce8d62fae17a3";
const SETTLED: &str = "368c200a2c23c23d850cccb3cd55288baa14bd76ff3999f3ae0f63d619fa8d9f";

fn publish(group: impl StoreGroup, revision: &str) {
    assert!(matches!(
        group.commit(
            NextHead {
                revision: revision.to_owned(),
                format_version: BIGINT_OBJECTS_CONSUMER_MESSAGE_DELIVERY_FORMAT.to_owned(),
                consumer: vec![0x57],
            },
            &[]
        ),
        Publication::Committed(_)
    ));
}

fn point_digest(path: &Path) -> String {
    checkpoint_points::point_digest(&checkpoint_points::points(path))
}

#[test]
#[ignore = "historical producer; supply an unused PIGIRON_BIGINT57_SEED destination"]
fn seed_comparison_checkpoint() {
    let path = std::env::var_os("PIGIRON_BIGINT57_SEED").unwrap();
    let path = Path::new(&path);
    assert!(!path.exists());
    let store = SqliteStore::open(path).unwrap();
    let mut group = store.begin(None).unwrap();
    initialize_consumer_for_profile(&mut group, LINEAGE, PROFILE).unwrap();
    create_bigint_objects_compartment(
        &mut group,
        1,
        &[Endowment {
            name: "emit".into(),
            tag: 57,
        }],
    )
    .unwrap();
    for source in [SETUP, REPLAY].into_iter().chain(REJECTED.iter().copied()) {
        let artifact = compile_artifact_for_profile(source, PROFILE).unwrap();
        install_for_profile(&mut group, 1, &artifact, PROFILE).unwrap();
    }
    let setup = run_delivery(&mut group, 1, SETUP, BUDGET).unwrap();
    assert!(
        matches!(setup, DeliveryProgress::Quiescent { .. }),
        "{setup:?}"
    );
    publish(group, "parked");
    drop(store);

    let scratch = cold::Fixture::new();
    fs::copy(path, scratch.path()).unwrap();
    let store = SqliteStore::open(scratch.path()).unwrap();
    let parked = store.snapshot().unwrap().unwrap();
    assert_eq!(
        parked.format_version,
        BIGINT_OBJECTS_CONSUMER_MESSAGE_DELIVERY_FORMAT
    );
    let mut group = open_consumer(&store, &parked, LINEAGE).unwrap();
    let progress = run_delivery(&mut group, 1, REPLAY, BUDGET).unwrap();
    let DeliveryProgress::Quiescent { fuel } = progress else {
        panic!("{progress:?}")
    };
    publish(group, "settled");
    let settled = store.snapshot().unwrap().unwrap();
    let batch = store.batch(&settled, "settled").unwrap().unwrap();
    assert_eq!(batch.len(), 1, "same-kind witness must emit");
    assert_eq!(batch[0].payload, [57, 1]);
    eprintln!(
        "fuel={} parked={} settled={}",
        fuel.consumed,
        point_digest(path),
        point_digest(&scratch.path())
    );
}

#[test]
fn consumer_checkpoint_retains_comparison_failures_and_exact_resume() {
    let fixture = cold::Fixture::new();
    let path = fixture.path();
    fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/support/bigint-comparison57/profile57-consumer.sqlite"),
        &path,
    )
    .unwrap();
    let store = SqliteStore::open(&path).unwrap();
    let parked = store.snapshot().unwrap().unwrap();
    assert_eq!(
        parked.format_version,
        BIGINT_OBJECTS_CONSUMER_MESSAGE_DELIVERY_FORMAT
    );
    assert_eq!(parked.revision, "parked");
    assert_eq!(parked.consumer, [0x57]);
    assert_eq!(point_digest(&path), PARKED);

    let mut group = open_consumer(&store, &parked, LINEAGE).unwrap();
    for source in REJECTED {
        assert_eq!(
            run_delivery(&mut group, 1, source, BUDGET).unwrap(),
            DeliveryProgress::Rejected
        );
    }
    assert!(matches!(
        run_delivery(&mut group, 1, REPLAY, REPLAY_FUEL - 1).unwrap(),
        DeliveryProgress::FuelExhausted { fuel }
            if fuel.consumed == REPLAY_FUEL - 1 && fuel.remaining == 0
    ));
    assert_eq!(store.snapshot().unwrap(), Some(parked.clone()));
    assert!(store.batch(&parked, "settled").unwrap().is_none());
    assert_eq!(point_digest(&path), PARKED);
    let progress = run_delivery(&mut group, 1, REPLAY, REPLAY_FUEL).unwrap();
    let DeliveryProgress::Quiescent { fuel } = progress else {
        panic!("{progress:?}")
    };
    assert_eq!((fuel.consumed, fuel.remaining), (REPLAY_FUEL, 0));
    assert_eq!(fuel.schedule, PROFILE.schedule());
    publish(group, "settled");

    let head = store.snapshot().unwrap().unwrap();
    for (revision, marker) in [("parked", 0), ("settled", 1)] {
        let batch = store.batch(&head, revision).unwrap().unwrap();
        assert_eq!(batch.len(), 1);
        assert_eq!(
            (batch[0].ordinal, batch[0].tag, batch[0].payload.as_slice()),
            (0, 57, &[57, marker][..])
        );
    }
    assert_eq!(point_digest(&path), SETTLED);
}
