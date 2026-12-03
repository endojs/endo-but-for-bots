//! Fresh-process replay of asynchronous iteration and frozen profile 39 checkpoints.
#![forbid(unsafe_code)]
#![cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]

use std::{env, fs, num::NonZeroU128, path::Path, process::Command};

use pigiron::{
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    sqlite::SqliteStore,
    store::{NextHead, Publication, StoreGroup, ASYNC_ITERATION_FORMAT},
    vm::{
        create_async_iteration_compartment, open_consumer, recover_resolver, run_delivery,
        run_resolver_delivery, DeliveryProgress, Endowment, Lineage, Origin, Scalar,
    },
};

#[path = "support/checkpoint_points.rs"]
mod checkpoint_points;
#[path = "support/cold.rs"]
#[allow(dead_code)]
mod cold;
use checkpoint_points::{digest, point_digest, points};

const ALLOWANCE: u64 = 1_000_000;
const PROFILE: ScriptProfile = ScriptProfile::AsyncIteration;
const LINEAGE: Lineage = Lineage::new([40; 32]);
const ORIGIN: Origin = Origin::new(LINEAGE, 1);
const OLD_RESOLVE: &str = "out(new Uint8Array([42])); reply(29);";
const SEED: &str = r#"
    let step, closeYes, closeNo, valueYes, valueNo, reads = 0, closes = 0, adapted = 0;
    const first = new Promise(resolve => { step = resolve; });
    const closing = new Promise((yes,no) => { closeYes = yes; closeNo = no; });
    const input = new Promise((yes,no) => { valueYes = yes; valueNo = no; });
    const it = {
        [Symbol.asyncIterator]() { return this; },
        get next() { reads++; return function () { return first; }; },
        return() { closes++; out(new Uint8Array([closes, reads])); return closing; }
    };
    async function iterate() {
        try {
            for await (const x of it) { out(new Uint8Array([x])); throw 17; }
        } catch (error) { out(new Uint8Array([error, closes])); }
    }
    async function fallback() {
        try {
            for await (let y of [input]) { adapted = y; out(new Uint8Array([adapted,1])); }
        } catch (error) { adapted = error; out(new Uint8Array([adapted,2])); }
    }
    iterate();
    fallback();
"#;
const ADVANCE: &str = "step({value: 7, done: false});";
const SETTLE: &str = "closeYes({}); valueYes(29);";
const REJECT: &str = "closeNo(90); valueNo(91);";
const OBSERVE: &str = "out(new Uint8Array([reads,closes,adapted]));";

fn publish(group: impl StoreGroup, revision: &str) {
    let format_version = group.checkpoint_format().into();
    assert!(matches!(
        group.commit(
            NextHead {
                revision: revision.into(),
                format_version,
                consumer: vec![],
            },
            &[],
        ),
        Publication::Committed(_)
    ));
}

fn assert_batch(store: &SqliteStore, revision: &str, expected: &[&[u8]]) {
    let head = store.snapshot().unwrap().unwrap();
    if expected.is_empty() {
        assert_eq!(store.batch(&head, revision).unwrap(), None);
        return;
    }
    let batch = store.batch(&head, revision).unwrap().unwrap();
    assert_eq!(batch.len(), expected.len(), "{batch:?}");
    for (ordinal, (record, payload)) in batch.iter().zip(expected).enumerate() {
        assert_eq!(record.revision, revision);
        assert_eq!(record.ordinal, ordinal as u64);
        assert_eq!(record.tag, 40);
        assert_eq!(&record.payload, payload);
    }
}

fn seed(path: &Path) {
    let store = SqliteStore::open(path).unwrap();
    let mut group = store.begin(None).unwrap();
    create_async_iteration_compartment(
        &mut group,
        1,
        &[Endowment {
            name: "out".into(),
            tag: 40,
        }],
    )
    .unwrap();
    for source in [SEED, ADVANCE, SETTLE, REJECT, OBSERVE] {
        let artifact = compile_artifact_for_profile(source, PROFILE)
            .unwrap_or_else(|error| panic!("{error:?}: {source}"));
        install_for_profile(&mut group, 1, &artifact, PROFILE).unwrap();
    }
    let progress = run_delivery(&mut group, 1, SEED, ALLOWANCE).unwrap();
    assert!(
        matches!(progress, DeliveryProgress::Quiescent { .. }),
        "{progress:?}"
    );
    publish(group, "parked");
}

#[derive(Clone, Copy)]
enum Expected {
    Quiescent,
    Short,
}

fn replay(path: &Path, action: &str, budget: u64, expected: Expected) -> u64 {
    let store = SqliteStore::open(path).unwrap();
    let head = store.snapshot().unwrap().unwrap();
    let (from, to, outputs): (&str, &str, &[&[u8]]) = match action {
        "advance" => ("parked", "advanced", &[&[7], &[1, 1]]),
        "settle" => ("advanced", "settled", &[&[17, 1], &[29, 1]]),
        "reject" => ("advanced", "rejected", &[&[17, 1], &[91, 2]]),
        "observe-settled" => ("settled", "observed", &[&[1, 1, 29]]),
        "observe-rejected" => ("rejected", "observed", &[&[1, 1, 91]]),
        "old-bare" => ("parked", "settled", &[&[42], &[29, 29, 1, 1]]),
        "old-retained" => ("parked", "settled", &[&[29, 29, 1, 1]]),
        _ => panic!("unknown replay action {action}"),
    };
    let format = match action {
        "old-bare" => "39",
        "old-retained" => "39+consumer-invoke-1",
        _ => ASYNC_ITERATION_FORMAT,
    };
    assert_eq!(head.revision, from);
    assert_eq!(head.format_version, format);
    let (progress, group) = if action == "old-retained" {
        let pin = recover_resolver(&store, &head, ORIGIN, NonZeroU128::new(1).unwrap())
            .unwrap()
            .unwrap();
        let mut group = open_consumer(&store, &head, LINEAGE).unwrap();
        let progress = run_resolver_delivery(
            &mut group,
            ORIGIN,
            &pin,
            Scalar::NumberBits(29.0f64.to_bits()),
            budget,
        );
        (progress, group)
    } else {
        let source = match action {
            "advance" => ADVANCE,
            "settle" => SETTLE,
            "reject" => REJECT,
            "observe-settled" | "observe-rejected" => OBSERVE,
            "old-bare" => OLD_RESOLVE,
            _ => unreachable!(),
        };
        let mut group = store.begin(Some(from)).unwrap();
        let progress = run_delivery(&mut group, 1, source, budget);
        (progress, group)
    };

    match expected {
        Expected::Short => {
            let progress = progress.unwrap();
            assert!(
                matches!(progress, DeliveryProgress::FuelExhausted { .. }),
                "{progress:?}"
            );
        }
        Expected::Quiescent => {
            let DeliveryProgress::Quiescent { fuel } = progress.unwrap() else {
                panic!("replay failed in {action}");
            };
            assert_eq!(fuel.schedule, format!("pigiron-script-work-{format}"));
            if budget != ALLOWANCE {
                assert_eq!(fuel.consumed, budget);
            }
            assert_eq!(store.work().fullscan_steps, 0);
            publish(group, to);
            assert_batch(&store, to, outputs);
            return fuel.consumed;
        }
    }
    group.discard().unwrap();
    assert_eq!(store.snapshot().unwrap().unwrap(), head);
    assert_batch(&store, to, &[]);
    0
}

#[test]
#[ignore = "fresh native SQLite process entry"]
fn checkpoint_child() {
    let path = env::var_os("PIGIRON_ASYNC40_DB").unwrap();
    let action = env::var("PIGIRON_ASYNC40_ACTION").unwrap();
    let budget = env::var("PIGIRON_ASYNC40_BUDGET").unwrap().parse().unwrap();
    let expected = match env::var("PIGIRON_ASYNC40_EXPECT").unwrap().as_str() {
        "exact" => Expected::Quiescent,
        "short" => Expected::Short,
        _ => unreachable!(),
    };
    println!(
        "work {}",
        replay(Path::new(&path), &action, budget, expected)
    );
}

fn child(path: &Path, action: &str, budget: u64, expected: &str) -> u64 {
    let output = Command::new(env::current_exe().unwrap())
        .args(["--exact", "checkpoint_child", "--ignored", "--nocapture"])
        .env("PIGIRON_ASYNC40_DB", path)
        .env("PIGIRON_ASYNC40_ACTION", action)
        .env("PIGIRON_ASYNC40_BUDGET", budget.to_string())
        .env("PIGIRON_ASYNC40_EXPECT", expected)
        .output()
        .unwrap();
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert!(
        output.status.success(),
        "{action} with {expected}: {stdout}\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    stdout
        .lines()
        .find_map(|line| line.strip_prefix("work "))
        .unwrap()
        .parse()
        .unwrap()
}

#[test]
fn parked_async_step_close_and_sync_adaptor_resume_once_across_three_deliveries() {
    let initial = cold::Fixture::new();
    seed(&initial.path());
    for actions in [
        ["advance", "settle", "observe-settled"],
        ["advance", "reject", "observe-rejected"],
    ] {
        let control = cold::Fixture::new();
        let restored = cold::Fixture::new();
        for fixture in [&control, &restored] {
            fs::copy(initial.path(), fixture.path()).unwrap();
        }
        for action in actions {
            let before = points(&restored.path());
            let work = replay(&control.path(), action, ALLOWANCE, Expected::Quiescent);
            child(&restored.path(), action, work - 1, "short");
            assert_eq!(points(&restored.path()), before);
            assert_eq!(child(&restored.path(), action, work, "exact"), work);
            assert_eq!(points(&control.path()), points(&restored.path()));
        }
    }
}
#[test]
fn frozen_v39_checkpoints_replay_exactly_without_readmission() {
    for (action, bytes, file, parked, settled, work) in [
        (
            "old-bare",
            include_bytes!("support/async-iteration/v39-bare.sqlite").as_slice(),
            "e38b39cdda6c0b54a696d1e379458b9e2a491d2e57bcf0690ac5e66874bd4c79",
            "bc2d983079df60f13c17a4c53edcb8ae1416dd066b75330dc9f5b5480f73448e",
            "14f2ec53fb75c008a3304a01caafc0ac78da112d1f649e1d606c570a9281d23f",
            106,
        ),
        (
            "old-retained",
            include_bytes!("support/async-iteration/v39-retained.sqlite").as_slice(),
            "19a63410b254be19c4c5874c0c78f0287650e1a647c776f226b71624282f8306",
            "47155d867d0f1c74b47659116386b158fa8823df76941e89c41384eae211cbc8",
            "72ac78d0e4865d87432823980933ea2cadc0089b02785974d2f1c319a9abe350",
            1064,
        ),
    ] {
        let fixture = cold::Fixture::new();
        let path = fixture.path();
        assert_eq!(digest(bytes), file);
        fs::write(&path, bytes).unwrap();
        let before = points(&path);
        assert_eq!(point_digest(&before), parked);
        child(&path, action, work - 1, "short");
        assert_eq!(points(&path), before);
        assert_eq!(child(&path, action, work, "exact"), work);
        assert_eq!(point_digest(&points(&path)), settled);
    }
}

#[test]
#[ignore = "fresh SQLite process for the selected async iterator"]
fn measure_step_child() {
    let path = env::var_os("PIGIRON_ASYNC40_SCALE_DB").unwrap();
    let store = SqliteStore::open(path).unwrap();
    let mut group = cold::Observed::new(store.begin(Some("populated")).unwrap());
    let DeliveryProgress::Quiescent { fuel } =
        run_delivery(&mut group, 1, ADVANCE, ALLOWANCE).unwrap()
    else {
        panic!("the selected loop failed to suspend at close");
    };
    let reads = group.trace.reads.len();
    let bytes: usize = group
        .trace
        .reads
        .iter()
        .map(|(key, size)| key.key.len() + size.unwrap_or(0))
        .sum();
    assert_eq!(store.work().fullscan_steps, 0);
    publish(group, "advanced");
    let after_publish = store.work().fullscan_steps;
    assert_batch(&store, "advanced", &[&[7], &[1, 1]]);
    let sql = store.work();
    assert_eq!(after_publish, 1, "publishing the two pending effects");
    assert_eq!(sql.fullscan_steps, after_publish);
    println!(
        "selected async step {} {reads} {bytes} {} {} {}",
        fuel.consumed, sql.read_records, sql.read_bytes, sql.vm_steps
    );
}

#[test]
fn selected_step_is_independent_of_unrelated_parked_loops() {
    let mut previous = None;
    for count in [1, 256] {
        let fixture = cold::Fixture::new();
        let path = fixture.path();
        seed(&path);
        {
            let store = SqliteStore::open(&path).unwrap();
            let mut group = store.begin(Some("parked")).unwrap();
            let source = format!(
                "const sleepers = []; async function sleep(input) {{
                for await (const x of [input]) {{ return x; }}
            }} for (let i = 0; i < {count}; i++) {{
                sleepers.push(sleep(new Promise(() => {{}})));
            }}"
            );
            let artifact = compile_artifact_for_profile(&source, PROFILE).unwrap();
            install_for_profile(&mut group, 1, &artifact, PROFILE).unwrap();
            assert!(matches!(
                run_delivery(&mut group, 1, &source, ALLOWANCE).unwrap(),
                DeliveryProgress::Quiescent { .. }
            ));
            publish(group, "populated");
        }
        let result = Command::new(env::current_exe().unwrap())
            .args(["--exact", "measure_step_child", "--ignored", "--nocapture"])
            .env("PIGIRON_ASYNC40_SCALE_DB", &path)
            .output()
            .unwrap();
        let text = String::from_utf8(result.stdout).unwrap();
        assert!(
            result.status.success(),
            "{text} {}",
            String::from_utf8_lossy(&result.stderr)
        );
        let measures = text
            .lines()
            .find_map(|line| line.strip_prefix("selected async step "))
            .unwrap();
        let costs: Vec<u64> = measures
            .split_whitespace()
            .map(|word| word.parse().unwrap())
            .collect();
        assert_eq!(costs.len(), 6);
        println!("profile 40 with {count} unrelated loops: {costs:?}");
        if let Some(earlier) = &previous {
            assert_eq!(&costs, earlier);
        }
        previous = Some(costs);
    }
}
