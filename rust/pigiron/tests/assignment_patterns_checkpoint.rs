//! Equal guest state and fuel on a warm delivery and a fresh SQLite process.
#![cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]

use std::{env, fs, path::Path, process::Command};

use pigiron::{
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    sqlite::SqliteStore,
    store::{NextHead, Publication, StoreGroup},
    vm::{create_assignment_patterns_compartment, run_delivery, DeliveryProgress, Endowment},
};

#[path = "support/checkpoint_points.rs"]
mod checkpoint_points;
#[allow(dead_code)]
#[path = "support/cold.rs"]
mod cold;

const LIMIT: u64 = 1_000_000;
const OLD_REPLAY: &str = "release(41);";
const OLD_DB: &[u8] = include_bytes!("support/assignment-patterns/v41-parked.sqlite");

macro_rules! witness {
    ($name:literal) => {
        include_str!(concat!("support/assignment-patterns/", $name, ".js"))
    };
}

struct Case {
    setup: &'static str,
    settle: &'static str,
    verify: &'static str,
}

const CASES: [Case; 6] = [
    Case {
        setup: witness!("generator-setup"),
        settle: witness!("generator-resume"),
        verify: "if (history !== 'rgw7') throw 1; out(new Uint8Array([42]));",
    },
    Case {
        setup: witness!("generator-setup"),
        settle: witness!("generator-throw"),
        verify: "if (history !== 'rg') throw 1; out(new Uint8Array([42]));",
    },
    Case {
        setup: witness!("async-setup"),
        settle: witness!("async-resolve"),
        verify: witness!("async-resolved-check"),
    },
    Case {
        setup: witness!("async-setup"),
        settle: witness!("async-reject"),
        verify: witness!("async-rejected-check"),
    },
    Case {
        setup: witness!("async-generator-setup"),
        settle: witness!("async-resolve"),
        verify: witness!("async-generator-resolved-check"),
    },
    Case {
        setup: witness!("async-generator-setup"),
        settle: witness!("async-reject"),
        verify: witness!("async-rejected-check"),
    },
];

fn publish(group: impl StoreGroup, revision: &str) {
    let format_version = group.checkpoint_format().to_owned();
    let next = NextHead {
        revision: revision.into(),
        format_version,
        consumer: vec![],
    };
    assert!(matches!(group.commit(next, &[]), Publication::Committed(_)));
}

fn run(group: &mut impl StoreGroup, source: &str, budget: u64) -> Option<u64> {
    let schedule = format!("pigiron-script-work-{}", group.checkpoint_format());
    match run_delivery(group, 1, source, budget).unwrap() {
        DeliveryProgress::Quiescent { fuel } => {
            assert_eq!(fuel.schedule, schedule);
            Some(fuel.consumed)
        }
        DeliveryProgress::FuelExhausted { .. } => None,
        failure => panic!("unexpected delivery outcome: {failure:?}"),
    }
}

fn assert_outputs(store: &SqliteStore, revision: &str, tag: u32, expected: &[&[u8]]) {
    let head = store.snapshot().unwrap().unwrap();
    let batch = store.batch(&head, revision).unwrap().unwrap();
    assert_eq!(batch.len(), expected.len());
    for (i, (record, bytes)) in batch.iter().zip(expected).enumerate() {
        assert_eq!(record.ordinal as usize, i);
        assert_eq!(record.tag, tag);
        assert_eq!(&record.payload, bytes);
    }
}

fn seed(db: &Path, case: &Case, warm: bool) -> Option<u64> {
    let store = SqliteStore::open(db).unwrap();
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
    for source in [case.setup, case.settle, case.verify] {
        let artifact = compile_artifact_for_profile(source, ScriptProfile::AssignmentPatterns)
            .unwrap_or_else(|err| panic!("failed to compile witness: {err:?}\n{source}"));
        install_for_profile(&mut group, 1, &artifact, ScriptProfile::AssignmentPatterns).unwrap();
    }
    run(&mut group, case.setup, LIMIT).unwrap();
    if !warm {
        publish(group, "parked");
        return None;
    }
    let cost = run(&mut group, case.settle, LIMIT).unwrap();
    run(&mut group, case.verify, LIMIT).unwrap();
    publish(group, "verified");
    assert_outputs(&store, "verified", 42, &[&[42]]);
    Some(cost)
}

fn in_child(path: &Path, case: usize, operation: &str, budget: u64) -> u64 {
    let result = Command::new(env::current_exe().unwrap())
        .args(["--exact", "fresh_process_step", "--ignored", "--nocapture"])
        .env("PIGIRON_ASSIGN_DB", path)
        .env("PIGIRON_ASSIGN_CASE", case.to_string())
        .env("PIGIRON_ASSIGN_STEP", operation)
        .env("PIGIRON_ASSIGN_BUDGET", budget.to_string())
        .output()
        .unwrap();
    let output = String::from_utf8(result.stdout).unwrap();
    assert!(
        result.status.success(),
        "{operation} case {case}: {output} {}",
        String::from_utf8_lossy(&result.stderr)
    );
    output
        .lines()
        .find_map(|line| line.strip_prefix("credits "))
        .unwrap()
        .parse()
        .unwrap()
}

#[test]
#[ignore = "native subprocess entry for cold SQLite replay"]
fn fresh_process_step() {
    let store = SqliteStore::open(env::var_os("PIGIRON_ASSIGN_DB").unwrap()).unwrap();
    let case = env::var("PIGIRON_ASSIGN_CASE")
        .unwrap()
        .parse::<usize>()
        .unwrap();
    let budget = env::var("PIGIRON_ASSIGN_BUDGET").unwrap().parse().unwrap();
    let operation = env::var("PIGIRON_ASSIGN_STEP").unwrap();
    let verify = operation == "verify";
    let old = case == CASES.len();
    let head = store.snapshot().unwrap().unwrap();
    assert_eq!(head.revision, if verify { "settled" } else { "parked" });
    assert_eq!(head.format_version, if old { "41" } else { "42" });
    let mut group = store.begin(Some(&head.revision)).unwrap();
    let source = if old {
        OLD_REPLAY
    } else if verify {
        CASES[case].verify
    } else {
        CASES[case].settle
    };
    let cost = run(&mut group, source, budget);
    if operation == "short" {
        assert_eq!(cost, None);
        drop(group);
        assert_eq!(store.snapshot().unwrap().unwrap(), head);
        println!("credits 0");
        return;
    }
    publish(group, if verify { "verified" } else { "settled" });
    if old {
        assert_outputs(&store, "settled", 41, &[&[41, 0], &[9, 1]]);
    } else if verify {
        assert_outputs(&store, "verified", 42, &[&[42]]);
    }
    println!("credits {}", cost.unwrap());
}

#[test]
fn cold_reference_assignment_preserves_receivers_iterator_close_and_guest_history() {
    use checkpoint_points::points;
    for (index, case) in CASES.iter().enumerate() {
        let warm = cold::Fixture::new();
        let cold = cold::Fixture::new();
        let exact = seed(&warm.path(), case, true).unwrap();
        seed(&cold.path(), case, false);
        let baseline = points(&cold.path());
        in_child(&cold.path(), index, "short", exact - 1);
        assert_eq!(points(&cold.path()), baseline);
        assert_eq!(in_child(&cold.path(), index, "settle", exact), exact);
        in_child(&cold.path(), index, "verify", LIMIT);
        assert_eq!(points(&cold.path()), points(&warm.path()));
        println!("assignment case {index} settled at {exact} credits");
    }
}

#[test]
fn historical_async_generator_reopens_from_its_original_native_checkpoint() {
    use checkpoint_points::{digest, point_digest, points};
    assert_eq!(
        digest(OLD_DB),
        "cb08ad87c5f42109969b309dc5a804c0c0bf4e7b23946164b45704b325ad7f09"
    );
    let fixture = cold::Fixture::new();
    let path = fixture.path();
    fs::write(&path, OLD_DB).unwrap();
    let parked = points(&path);
    assert_eq!(
        point_digest(&parked),
        "8b650d937027847b3832e088e2d6cbd40baf675d4fd147282df19bf7011b0166"
    );
    in_child(&path, CASES.len(), "short", 246);
    assert_eq!(points(&path), parked);
    assert_eq!(in_child(&path, CASES.len(), "settle", 247), 247);
    assert_eq!(
        point_digest(&points(&path)),
        "da3c569dc6dbaa346ab521a8d208696a7f59e0afb8c8f21990ab8bed0aa4f345"
    );
}
