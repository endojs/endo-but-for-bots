//! A sealed predecessor checkpoint retains its intrinsic graph on cold replay.
#![cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]

use std::{env, fs, path::Path, process::Command};

use pigiron::{
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    sqlite::SqliteStore,
    store::{NextHead, Publication, StoreGroup, REGEXP_PROPERTIES_FORMAT},
    vm::{create_regexp_properties_compartment, run_delivery, DeliveryProgress, Endowment},
};

#[allow(dead_code)]
#[path = "support/checkpoint_points.rs"]
mod checkpoint_points;
#[allow(dead_code)]
#[path = "support/cold.rs"]
mod cold;

const PROFILE: ScriptProfile = ScriptProfile::RegExpProperties54;
const REPLAY: &str = include_str!("support/string-from-code-point54/replay.js.txt");
const SETUP: &str = include_str!("support/string-from-code-point54/setup.js.txt");
const FIXTURE: &[u8] = include_bytes!("support/string-from-code-point54/profile54.sqlite");
const EXACT: u64 = 215;
const PARKED_POINTS: &str = "2d2da2b7c0b5f9d54f2646a8ef5719231a24d36bc259828f49eb80f48d001dfd";
const REPLAYED_POINTS: &str = "ebbcfbc3e5a57893441a10d1c0ad792a3cedef4e6ec99d84951df9a58670f993";

fn publish(group: impl StoreGroup, revision: &str) {
    assert_eq!(group.checkpoint_format(), REGEXP_PROPERTIES_FORMAT);
    assert!(matches!(
        group.commit(
            NextHead {
                revision: revision.into(),
                format_version: REGEXP_PROPERTIES_FORMAT.into(),
                consumer: vec![],
            },
            &[],
        ),
        Publication::Committed(_)
    ));
}

fn seed(path: &Path) {
    let store = SqliteStore::open(path).unwrap();
    let mut group = store.begin(None).unwrap();
    create_regexp_properties_compartment(
        &mut group,
        1,
        &[Endowment {
            name: "out".into(),
            tag: 54,
        }],
    )
    .unwrap();
    for source in [SETUP, REPLAY] {
        let artifact = compile_artifact_for_profile(source, PROFILE).unwrap();
        install_for_profile(&mut group, 1, &artifact, PROFILE).unwrap();
    }
    let progress = run_delivery(&mut group, 1, SETUP, 10_000).unwrap();
    assert!(matches!(progress, DeliveryProgress::Quiescent { .. }));
    publish(group, "parked");
}

fn replay(path: &Path, budget: u64, expect_stop: bool) -> u64 {
    let store = SqliteStore::open(path).unwrap();
    let head = store.snapshot().unwrap().unwrap();
    assert_eq!(head.format_version, REGEXP_PROPERTIES_FORMAT);
    let mut group = store.begin(Some(&head.revision)).unwrap();
    let progress = run_delivery(&mut group, 1, REPLAY, budget).unwrap();
    assert!(store.batch(&head, "replayed").unwrap().is_none());
    if expect_stop {
        let DeliveryProgress::FuelExhausted { fuel } = progress else {
            panic!("expected profile 54 fuel stop: {progress:?}");
        };
        assert_eq!(fuel.consumed, budget);
        assert_eq!(fuel.schedule, PROFILE.schedule());
        group.discard().unwrap();
        assert_eq!(store.snapshot().unwrap(), Some(head));
        return fuel.consumed;
    }
    let DeliveryProgress::Quiescent { fuel } = progress else {
        panic!("expected profile 54 replay: {progress:?}");
    };
    assert_eq!(fuel.schedule, PROFILE.schedule());
    publish(group, "replayed");
    let head = store.snapshot().unwrap().unwrap();
    let batch = store.batch(&head, "replayed").unwrap().unwrap();
    assert_eq!(batch.len(), 1);
    assert_eq!((batch[0].tag, batch[0].ordinal), (54, 0));
    assert_eq!(batch[0].payload, [54, 2]);
    fuel.consumed
}

#[test]
#[ignore = "fresh process for sealed predecessor checkpoint replay"]
fn profile54_retention_child() {
    let path = env::var_os("PIGIRON_FROM_CODE_POINT54_DB").unwrap();
    let path = Path::new(&path);
    match env::var("PIGIRON_FROM_CODE_POINT54_STEP").unwrap().as_str() {
        "seed" => seed(path),
        "measure" => println!(
            "fuel={} points={}",
            replay(path, 10_000, false),
            checkpoint_points::point_digest(&checkpoint_points::points(path))
        ),
        "short" => assert_eq!(replay(path, EXACT - 1, true), EXACT - 1),
        "replay" => assert_eq!(replay(path, EXACT, false), EXACT),
        mode => panic!("unexpected replay step {mode}"),
    }
}

fn cold_step(path: &Path, mode: &str) {
    let result = Command::new(env::current_exe().unwrap())
        .args([
            "--exact",
            "profile54_retention_child",
            "--ignored",
            "--nocapture",
        ])
        .env("PIGIRON_FROM_CODE_POINT54_DB", path)
        .env("PIGIRON_FROM_CODE_POINT54_STEP", mode)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{mode}: {}\n{}",
        String::from_utf8_lossy(&result.stdout),
        String::from_utf8_lossy(&result.stderr)
    );
}

#[test]
fn sealed_profile54_checkpoint_keeps_from_code_point_absent() {
    let fixture = cold::Fixture::new();
    let path = fixture.path();
    fs::write(&path, FIXTURE).unwrap();
    let parked = checkpoint_points::points(&path);
    assert_eq!(checkpoint_points::point_digest(&parked), PARKED_POINTS);
    cold_step(&path, "short");
    assert_eq!(checkpoint_points::points(&path), parked);
    cold_step(&path, "replay");
    assert_eq!(
        checkpoint_points::point_digest(&checkpoint_points::points(&path)),
        REPLAYED_POINTS
    );
}
