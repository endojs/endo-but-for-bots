//! Replay Code admitted by a profile 55 producer after the Array surface changes.
#![forbid(unsafe_code)]
#![cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]

use std::{env, fs, path::Path, process::Command};

use pigiron::{
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    sqlite::SqliteStore,
    store::{NextHead, Publication, StoreGroup, STRING_FROM_CODE_POINT_FORMAT},
    vm::{create_string_from_code_point_compartment, run_delivery, DeliveryProgress, Endowment},
};

#[allow(dead_code)]
#[path = "support/checkpoint_points.rs"]
mod checkpoint_points;
#[allow(dead_code)]
#[path = "support/cold.rs"]
mod cold;

const SETUP: &str = include_str!("support/array-string55/setup.js.txt");
const REPLAY: &str = include_str!("support/array-string55/replay.js.txt");
const PROFILE: ScriptProfile = ScriptProfile::StringFromCodePoint55;
const EXACT: u64 = 140;
const PARKED: &str = "45307f50eacc86f1ccd2e591d583497fabfc13a5b5b5043997cc15ccb310b617";
const REPLAYED: &str = "f32a026e3b84023939ce0882c2286a7365c8287087b1a171a741b191632db037";

fn publish(group: impl StoreGroup, revision: &str) {
    assert_eq!(group.checkpoint_format(), STRING_FROM_CODE_POINT_FORMAT);
    assert!(matches!(
        group.commit(
            NextHead {
                revision: revision.into(),
                format_version: STRING_FROM_CODE_POINT_FORMAT.into(),
                consumer: vec![],
            },
            &[]
        ),
        Publication::Committed(_)
    ));
}

#[test]
#[ignore = "producer and child process entry for predecessor replay"]
fn profile55_child() {
    let path = env::var_os("PIGIRON_ARRAY_STRING55_DB").unwrap();
    let path = Path::new(&path);
    let mode = env::var("PIGIRON_ARRAY_STRING55_STEP").unwrap();
    let store = SqliteStore::open(path).unwrap();
    if mode == "seed" {
        let mut group = store.begin(None).unwrap();
        create_string_from_code_point_compartment(
            &mut group,
            1,
            &[Endowment {
                name: "out".into(),
                tag: 55,
            }],
        )
        .unwrap();
        for src in [SETUP, REPLAY] {
            let code = compile_artifact_for_profile(src, PROFILE).unwrap();
            install_for_profile(&mut group, 1, &code, PROFILE).unwrap();
        }
        assert!(matches!(
            run_delivery(&mut group, 1, SETUP, 10_000).unwrap(),
            DeliveryProgress::Quiescent { .. }
        ));
        publish(group, "parked");
        println!(
            "parked={}",
            checkpoint_points::point_digest(&checkpoint_points::points(path))
        );
        return;
    }
    let budget = match mode.as_str() {
        "measure" => 10_000,
        "short" => EXACT - 1,
        "replay" => EXACT,
        _ => panic!("unknown predecessor replay step"),
    };
    let mut group = store.begin(Some("parked")).unwrap();
    let progress = run_delivery(&mut group, 1, REPLAY, budget).unwrap();
    if mode == "short" {
        let DeliveryProgress::FuelExhausted { fuel } = progress else {
            panic!("expected short fuel stop: {progress:?}")
        };
        assert_eq!(fuel.consumed, budget);
        group.discard().unwrap();
        return;
    }
    let DeliveryProgress::Quiescent { fuel } = progress else {
        panic!("predecessor failed: {progress:?}")
    };
    assert_eq!(fuel.schedule, PROFILE.schedule());
    if mode == "replay" {
        assert_eq!(fuel.consumed, budget);
    }
    publish(group, "replayed");
    let head = store.snapshot().unwrap().unwrap();
    let batch = store.batch(&head, "replayed").unwrap().unwrap();
    assert_eq!(batch.len(), 1);
    assert_eq!(
        (batch[0].ordinal, batch[0].tag, batch[0].payload.as_slice()),
        (0, 55, &[7, 8][..])
    );
    println!(
        "fuel={} replayed={}",
        fuel.consumed,
        checkpoint_points::point_digest(&checkpoint_points::points(path))
    );
}

#[test]
fn profile55_keeps_its_original_array_and_typed_array_surfaces_on_reopen() {
    let fixture = cold::Fixture::new();
    let path = fixture.path();
    fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/support/array-string55/profile55.sqlite"),
        &path,
    )
    .unwrap();
    assert_eq!(
        checkpoint_points::point_digest(&checkpoint_points::points(&path)),
        PARKED
    );
    for (step, expected) in [("short", PARKED), ("replay", REPLAYED)] {
        let output = Command::new(env::current_exe().unwrap())
            .args(["--exact", "profile55_child", "--ignored", "--nocapture"])
            .env("PIGIRON_ARRAY_STRING55_DB", &path)
            .env("PIGIRON_ARRAY_STRING55_STEP", step)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(
            checkpoint_points::point_digest(&checkpoint_points::points(&path)),
            expected
        );
    }
}
