//! REPROFILE-WIRE-1, REPROFILE-STATE-1, REPROFILE-QUAL-1.
#![cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]

use std::{env, path::Path, process::Command};

use pigiron::{
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    sqlite::SqliteStore,
    store::{NextHead, Publication, StoreGroup},
    vm::{create_regexp_compartment, DeliveryProgress, Endowment},
};

#[allow(dead_code)]
#[path = "support/checkpoint_points.rs"]
mod checkpoint_points;
#[allow(dead_code)]
#[path = "support/cold.rs"]
mod cold;

const SETUP: &str = r#"
globalThis.history = "";
globalThis.start = { valueOf() { history += "v"; return 1; } };
globalThis.make = function () { return /(a)(z)?/dg; };
globalThis.item = make();
globalThis.alias = item;
globalThis.saved = RegExp.prototype.exec;
item.lastIndex = start;
"#;
const MATCH: &str = r#"
if (item !== alias || item.lastIndex !== start || saved !== RegExp.prototype.exec) throw 1;
if (Object.getPrototypeOf(item) !== RegExp.prototype || item.source !== "(a)(z)?") throw 2;
const d = Object.getOwnPropertyDescriptor(item, "lastIndex");
if (!d.writable || d.enumerable || d.configurable) throw 3;
const found = saved.call(item, "ba");
if (found.length !== 3 || found[0] !== "a" || found[1] !== "a" || found[2] !== undefined) throw 4;
if (!Object.getOwnPropertyDescriptor(found, "2") || !Object.getOwnPropertyDescriptor(found.indices, "2")) throw 5;
if (found.index !== 1 || found.indices[0][0] !== 1 || found.indices[1][1] !== 2) throw 6;
if (found.input !== "ba" || found.indices[2] !== undefined || found.groups !== undefined) throw 7;
if (history !== "v" || alias.lastIndex !== 2) throw 8;
globalThis.result = found;
out(new Uint8Array([found.index, item.lastIndex]));
"#;
const VERIFY: &str = r#"
if (item !== alias || alias.lastIndex !== 2 || result.indices[1][0] !== 1) throw 9;
const another = make();
if (another === item || another.lastIndex !== 0 || another.exec !== saved) throw 10;
if (history !== "v") throw 11;
out(new Uint8Array([43]));
"#;
const AMPLE: u64 = 1_000_000;

fn run(group: &mut impl StoreGroup, source: &str, fuel: u64) -> Option<u64> {
    #[cfg(feature = "conformance-cli")]
    let progress = {
        let (progress, completion) = pigiron::vm::evaluate(group, 1, source, fuel).unwrap();
        if let Some(completion) = completion {
            assert!(
                matches!(completion, pigiron::vm::Evaluation::Completed(_)),
                "{completion:?}"
            );
        }
        progress
    };
    #[cfg(not(feature = "conformance-cli"))]
    let progress = pigiron::vm::run_delivery(group, 1, source, fuel).unwrap();
    match progress {
        DeliveryProgress::Quiescent { fuel } => {
            assert_eq!(fuel.schedule, "pigiron-script-work-43");
            Some(fuel.consumed)
        }
        DeliveryProgress::FuelExhausted { .. } => None,
        other => panic!("unexpected result running {source}: {other:?}"),
    }
}

fn publish(group: impl StoreGroup, revision: &str) {
    let next = NextHead {
        revision: revision.into(),
        format_version: "43".into(),
        consumer: vec![],
    };
    assert!(matches!(group.commit(next, &[]), Publication::Committed(_)));
}

fn seed(path: &Path) -> SqliteStore {
    let store = SqliteStore::open(path).unwrap();
    let mut group = store.begin(None).unwrap();
    create_regexp_compartment(
        &mut group,
        1,
        &[Endowment {
            name: "out".into(),
            tag: 43,
        }],
    )
    .unwrap();
    for source in [SETUP, MATCH, VERIFY] {
        let artifact = compile_artifact_for_profile(source, ScriptProfile::RegExp43)
            .unwrap_or_else(|e| panic!("compile {source}: {e:?}"));
        install_for_profile(&mut group, 1, &artifact, ScriptProfile::RegExp43).unwrap();
    }
    run(&mut group, SETUP, AMPLE).unwrap();
    publish(group, "seed");
    store
}

fn step(store: &SqliteStore, mode: &str, fuel: u64) -> Option<u64> {
    let head = store.snapshot().unwrap().unwrap();
    let mut group = store.begin(Some(&head.revision)).unwrap();
    let (source, output) = if mode == "verify" {
        (VERIFY, &[43][..])
    } else {
        (MATCH, &[1, 2][..])
    };
    let used = run(&mut group, source, fuel);
    assert!(store.batch(&head, mode).unwrap().is_none());
    if mode == "short" {
        assert_eq!(used, None);
        drop(group);
        assert_eq!(store.snapshot().unwrap(), Some(head));
        return None;
    }
    let used = used.unwrap();
    publish(group, mode);
    let after = store.snapshot().unwrap().unwrap();
    let records = store.batch(&after, mode).unwrap().unwrap();
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].tag, 43);
    assert_eq!(records[0].ordinal, 0);
    assert_eq!(records[0].payload, output);
    Some(used)
}

#[test]
#[ignore = "fresh native process entry"]
fn cold_step() {
    let mode = env::var("PIGIRON_REGEXP_STEP").unwrap();
    let path = env::var_os("PIGIRON_REGEXP_DB").unwrap();
    let fuel = env::var("PIGIRON_REGEXP_FUEL").unwrap().parse().unwrap();
    let used = step(&SqliteStore::open(path).unwrap(), &mode, fuel);
    println!("credits {}", used.unwrap_or(0));
}

fn child(path: &Path, mode: &str, fuel: u64) -> u64 {
    let result = Command::new(env::current_exe().unwrap())
        .args(["--exact", "cold_step", "--ignored", "--nocapture"])
        .env("PIGIRON_REGEXP_DB", path)
        .env("PIGIRON_REGEXP_STEP", mode)
        .env("PIGIRON_REGEXP_FUEL", fuel.to_string())
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&result.stdout);
    assert!(
        result.status.success(),
        "{stdout}\n{}",
        String::from_utf8_lossy(&result.stderr)
    );
    stdout
        .lines()
        .find_map(|line| line.strip_prefix("credits "))
        .unwrap()
        .parse()
        .unwrap()
}

#[test]
fn native_regexp_restarts_with_identical_aliases_effects_fuel_and_heap() {
    let warm = cold::Fixture::new();
    let restored = cold::Fixture::new();
    let store = seed(&warm.path());
    let exact = step(&store, "match", AMPLE).unwrap();
    let verify = step(&store, "verify", AMPLE).unwrap();
    drop(seed(&restored.path()));
    let parked = checkpoint_points::points(&restored.path());
    assert_eq!(child(&restored.path(), "short", exact - 1), 0);
    assert_eq!(checkpoint_points::points(&restored.path()), parked);
    assert_eq!(child(&restored.path(), "match", exact), exact);
    assert_eq!(child(&restored.path(), "verify", verify), verify);
    assert_eq!(
        checkpoint_points::points(&warm.path()),
        checkpoint_points::points(&restored.path())
    );
    println!("native RegExp match {exact} credits, verify {verify} credits");
}

#[test]
fn frozen_regexp43_checkpoint_replays_at_its_original_cuts() {
    const PARKED: &[u8] = include_bytes!("support/regexp43/v43-base.sqlite");
    const MATCH_COST: u64 = 451;
    const VERIFY_COST: u64 = 102;
    assert_eq!(
        checkpoint_points::digest(PARKED),
        "faf5058aaceaf1f087c78817f933d2dec6d5c86b35d85d4e9d6700826bf1cafc"
    );
    let warm = cold::Fixture::new();
    let cold = cold::Fixture::new();
    for path in [warm.path(), cold.path()] {
        std::fs::write(path, PARKED).unwrap();
    }
    let warm_store = SqliteStore::open(warm.path()).unwrap();
    assert_eq!(step(&warm_store, "match", MATCH_COST), Some(MATCH_COST));
    assert_eq!(step(&warm_store, "verify", VERIFY_COST), Some(VERIFY_COST));

    let path = cold.path();
    let parked = checkpoint_points::points(&path);
    assert_eq!(child(&path, "short", MATCH_COST - 1), 0);
    assert_eq!(checkpoint_points::points(&path), parked);
    assert_eq!(child(&path, "match", MATCH_COST), MATCH_COST);
    assert_eq!(child(&path, "verify", VERIFY_COST), VERIFY_COST);
    let verified = checkpoint_points::points(&path);
    assert_eq!(verified, checkpoint_points::points(&warm.path()));
    assert_eq!(
        checkpoint_points::point_digest(&verified),
        "68c28efbfe78f9e02bbe2b527095d03816b4821ed59ddc711d47c229b9a44fd1"
    );
}
