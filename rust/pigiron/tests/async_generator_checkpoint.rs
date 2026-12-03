//! Async generator SQLite cold replay, rollback, and checkpoint-size-independent work.
#![cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]

use std::{env, fs, path::Path, process::Command};

use pigiron::{
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    sqlite::SqliteStore,
    store::{NextHead, Publication, StoreGroup},
    vm::{create_async_generators_compartment, run_delivery, DeliveryProgress, Endowment},
};

#[path = "support/checkpoint_points.rs"]
mod checkpoint_points;
#[path = "support/cold.rs"]
#[allow(dead_code)]
mod cold;
use checkpoint_points::{digest, point_digest, points};

const PROFILE: ScriptProfile = ScriptProfile::AsyncGenerators;
const LIMIT: u64 = 1_000_000;
const OLD_REPLAY: &str = "ready({value: 40, done: false});";
const ADVANCE: &str = "release(7);";
const SEED: &str = r#"
    let release, selected;
    const start = new Promise(yes => { release = yes; });
    async function* body() {
        try {
            const received = yield start;
            selected = yield received;
        } finally {
            yield selected;
        }
    }
    const g = body();
    g.next().then(r => out(new Uint8Array([r.value, r.done ? 1 : 0])));
    g.next(8).then(r => out(new Uint8Array([r.value, r.done ? 1 : 0])));
    g.next(10).then(r => out(new Uint8Array([r.value, r.done ? 1 : 0])));
    g.return(9).then(r => out(new Uint8Array([r.value, r.done ? 1 : 0])));
    g.next().then(r => out(new Uint8Array([r.value, r.done ? 1 : 0])));
"#;

fn publish(group: impl StoreGroup, revision: &str) {
    let format_version = group.checkpoint_format().into();
    assert!(matches!(
        group.commit(
            NextHead {
                revision: revision.into(),
                format_version,
                consumer: vec![],
            },
            &[]
        ),
        Publication::Committed(_)
    ));
}

fn stage_source(group: &mut impl StoreGroup, source: &str) {
    let artifact = compile_artifact_for_profile(source, PROFILE)
        .unwrap_or_else(|error| panic!("{error:?}: {source}"));
    install_for_profile(group, 1, &artifact, PROFILE).unwrap();
}

fn seed(path: &Path, advance: bool) -> Option<u64> {
    let store = SqliteStore::open(path).unwrap();
    let mut group = store.begin(None).unwrap();
    create_async_generators_compartment(
        &mut group,
        1,
        &[Endowment {
            name: "out".into(),
            tag: 41,
        }],
    )
    .unwrap();
    for source in [SEED, ADVANCE] {
        stage_source(&mut group, source);
    }
    assert!(matches!(
        run_delivery(&mut group, 1, SEED, LIMIT).unwrap(),
        DeliveryProgress::Quiescent { .. }
    ));
    if advance {
        let progress = run_delivery(&mut group, 1, ADVANCE, LIMIT).unwrap();
        let DeliveryProgress::Quiescent { fuel } = progress else {
            panic!("{progress:?}");
        };
        publish(group, "settled");
        assert_effects(&store, 41);
        Some(fuel.consumed)
    } else {
        publish(group, "parked");
        None
    }
}

fn step(
    store: &SqliteStore,
    revision: &str,
    source: &str,
    fuel: u64,
    profile: u8,
    exact: bool,
) -> [u64; 12] {
    let head = store.snapshot().unwrap().unwrap();
    assert_eq!(head.revision, revision);
    assert_eq!(head.format_version, profile.to_string());
    let before = store.work();
    let mut group = cold::Observed::new(store.begin(Some(revision)).unwrap());
    let progress = run_delivery(&mut group, 1, source, fuel).unwrap();
    if !exact {
        assert!(
            matches!(progress, DeliveryProgress::FuelExhausted { .. }),
            "{progress:?}"
        );
        drop(group);
        assert_eq!(store.snapshot().unwrap().unwrap(), head);
        return [0; 12];
    }
    let DeliveryProgress::Quiescent { fuel } = progress else {
        panic!("{progress:?}");
    };
    assert_eq!(fuel.schedule, format!("pigiron-script-work-{profile}"));
    let logical_reads = group.trace.reads.len() as u64;
    let logical_writes = group.trace.writes.len() as u64;
    let logical_bytes = group
        .trace
        .reads
        .iter()
        .map(|(key, bytes)| (key.key.len() + bytes.unwrap_or(0)) as u64)
        .sum();
    let after_step = store.work();
    assert_eq!(after_step.fullscan_steps, before.fullscan_steps);
    publish(group, "settled");
    let after_commit = store.work();
    assert_effects(store, profile);
    [
        fuel.consumed,
        logical_reads,
        logical_writes,
        logical_bytes,
        after_step.read_records - before.read_records,
        after_step.read_bytes - before.read_bytes,
        after_step.vm_steps - before.vm_steps,
        after_step.fullscan_steps - before.fullscan_steps,
        after_commit.read_records - after_step.read_records,
        after_commit.read_bytes - after_step.read_bytes,
        after_commit.vm_steps - after_step.vm_steps,
        after_commit.fullscan_steps - after_step.fullscan_steps,
    ]
}

fn assert_effects(store: &SqliteStore, profile: u8) {
    let settled = store.snapshot().unwrap().unwrap();
    let effects = store.batch(&settled, "settled").unwrap().unwrap();
    let expected: &[&[u8]] = if profile == 41 {
        &[&[7, 0], &[8, 0], &[10, 0], &[9, 1], &[0, 1]]
    } else {
        &[&[40], &[1]]
    };
    assert_eq!(effects.len(), expected.len());
    for ((index, record), bytes) in effects.iter().enumerate().zip(expected) {
        assert_eq!(record.ordinal, index as u64);
        assert_eq!(record.tag, u32::from(profile));
        assert_eq!(record.payload, *bytes);
    }
}

#[test]
#[ignore = "fresh native SQLite process"]
fn checkpoint_child() {
    let path = env::var_os("PIGIRON_ASYNC41_COLD_DB").unwrap();
    let profile = env::var("PIGIRON_ASYNC41_PROFILE")
        .unwrap()
        .parse()
        .unwrap();
    let fuel = env::var("PIGIRON_ASYNC41_FUEL").unwrap().parse().unwrap();
    let exact = env::var("PIGIRON_ASYNC41_EXACT").unwrap() == "yes";
    let revision = env::var("PIGIRON_ASYNC41_REVISION").unwrap();
    let source = if profile == 41 { ADVANCE } else { OLD_REPLAY };
    let store = SqliteStore::open(path).unwrap();
    let counts = step(&store, &revision, source, fuel, profile, exact);
    println!("counts {}", counts.map(|value| value.to_string()).join(" "));
}

fn child(path: &Path, profile: u8, fuel: u64, exact: bool, revision: &str) -> Vec<u64> {
    let process = Command::new(env::current_exe().unwrap())
        .args(["--exact", "checkpoint_child", "--ignored", "--nocapture"])
        .env("PIGIRON_ASYNC41_COLD_DB", path)
        .env("PIGIRON_ASYNC41_PROFILE", profile.to_string())
        .env("PIGIRON_ASYNC41_FUEL", fuel.to_string())
        .env("PIGIRON_ASYNC41_EXACT", if exact { "yes" } else { "no" })
        .env("PIGIRON_ASYNC41_REVISION", revision)
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&process.stdout);
    assert!(
        process.status.success(),
        "{stdout} {}",
        String::from_utf8_lossy(&process.stderr)
    );
    stdout
        .lines()
        .find_map(|line| line.strip_prefix("counts "))
        .unwrap()
        .split_whitespace()
        .map(|value| value.parse().unwrap())
        .collect()
}

#[test]
fn cold_queued_generator_matches_warm_and_short_delivery_preserves_all_points() {
    let warm = cold::Fixture::new();
    let cold = cold::Fixture::new();
    let fuel = seed(&warm.path(), true).unwrap();
    assert_eq!(fuel, 605);
    seed(&cold.path(), false);
    let frozen = points(&cold.path());
    child(&cold.path(), 41, fuel - 1, false, "parked");
    assert_eq!(points(&cold.path()), frozen);
    let audit = child(&cold.path(), 41, fuel, true, "parked");
    assert_eq!(audit[0], fuel);
    assert_eq!(points(&warm.path()), points(&cold.path()));
}

#[test]
fn cold_resume_work_does_not_scale_with_unrelated_pending_generators() {
    let mut previous = None;
    for quantity in [1, 256] {
        let fixture = cold::Fixture::new();
        let path = fixture.path();
        seed(&path, false);
        {
            let store = SqliteStore::open(&path).unwrap();
            let mut group = store.begin(Some("parked")).unwrap();
            let script = format!(
                r#"
                const parked = [];
                async function* park() {{ yield new Promise(() => {{}}); }}
                for (let i = 0; i < {quantity}; i++) {{
                    const g = park();
                    g.next();
                    parked.push(g);
                }}
            "#
            );
            stage_source(&mut group, &script);
            assert!(matches!(
                run_delivery(&mut group, 1, &script, LIMIT).unwrap(),
                DeliveryProgress::Quiescent { .. }
            ));
            publish(group, "populated");
        }
        let counts = child(&path, 41, LIMIT, true, "populated");
        println!("{quantity} unrelated generators: {counts:?}");
        if let Some(previous) = &previous {
            assert_eq!(&counts, previous);
        }
        previous = Some(counts);
    }
}

#[test]
fn frozen_profile_40_replays_without_readmission_under_its_original_tuple() {
    let bytes = include_bytes!("support/async-generators/v40-parked.sqlite");
    assert_eq!(
        digest(bytes),
        "6b55c33a67450ff90fc8116f07800fd1f12334af11f13b06ec511ae9d2a4fc5f"
    );
    let fixture = cold::Fixture::new();
    let path = fixture.path();
    fs::write(&path, bytes).unwrap();
    let parked = points(&path);
    assert_eq!(
        point_digest(&parked),
        "434a1de9e6df30f75b5e41880b74aa549aa0df0cb0655edf53613e780a96bb09"
    );
    child(&path, 40, 147, false, "parked");
    assert_eq!(points(&path), parked);
    assert_eq!(child(&path, 40, 148, true, "parked")[0], 148);
    assert_eq!(
        point_digest(&points(&path)),
        "ebcba0b93a63090b55ea13f66ad8c530ba520d9ba1de1f58a1935c760f9bd41d"
    );
}
