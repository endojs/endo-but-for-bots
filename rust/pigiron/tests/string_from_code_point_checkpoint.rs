//! Native and consumer-invocation checkpoints carrying the new static callable.
#![cfg(all(
    feature = "browser-cli",
    feature = "native-sqlite",
    not(target_arch = "wasm32")
))]

use std::{env, fs, num::NonZeroU128, path::Path, process::Command};

use pigiron::{
    heap::Value,
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    sqlite::SqliteStore,
    store::{transfer::LogicalCheckpoint, NextHead, Publication, StoreGroup},
    vm::{
        create_string_from_code_point_compartment, evaluate, initialize_consumer_for_profile,
        open_consumer, recover_resolver, retain_resolver, run_resolver_delivery, DeliveryProgress,
        Endowment, Evaluation, Lineage, Origin, PinEntropy, Scalar,
    },
};
use serde_json::Value as Json;

#[allow(dead_code)]
#[path = "support/cold.rs"]
mod cold;

const PROFILE: ScriptProfile = ScriptProfile::StringFromCodePoint55;
const LINEAGE: Lineage = Lineage::new([55; 32]);
const LINEAGE_HEX: &str = "3737373737373737373737373737373737373737373737373737373737373737";
const ORIGIN: Origin = Origin::new(LINEAGE, 1);
const BUDGET: u64 = 1_000_000;
const NATIVE_REF: &[u8] = b"\x07\x11String.fromCodePoint";
const TAG: u32 = 55;

const SETUP: &str = r#"
    var reply;
    const gate = new Promise(resolve => { reply = resolve; });
    globalThis.saved = String.fromCodePoint;
    globalThis.bound = saved.bind(undefined, 0xd800, 65);
    const peer = new Compartment();
    var trace = '';
    var result = '';
    var jobRan = false;
    const first = {valueOf() {
        trace += 'A';
        out(new Uint8Array([65]));
        Promise.resolve().then(() => { jobRan = true; out(new Uint8Array([74])); });
        return 0x10000;
    }};
    const second = {get valueOf() {
        trace += 'B';
        return function () { return 0xdfff; };
    }};
    function run(value) {
        if (saved !== String.fromCodePoint || saved !== peer.globalThis.String.fromCodePoint ||
            bound(0x10ffff) !== '\ud800A\udbff\udfff') throw 1;
        result = saved(first, second);
        out(new Uint8Array([value, result.length]));
        return true;
    }
    async function resume() { run(await gate); }
    resume();
    true;
"#;
const CLEAR: &str = "reply = undefined; true;";
const RUN: &str = "run(42);";
const CLEAN: &str = "trace === '' && result === '' && !jobRan;";
const CHECK: &str = r#"trace === 'AB' && result === '\ud800\udc00\udfff' && jobRan;"#;

fn evaluate_true(group: &mut impl StoreGroup, source: &str) {
    let result = evaluate(group, 1, source, BUDGET).unwrap();
    assert!(
        matches!(
            result,
            (
                DeliveryProgress::Quiescent { .. },
                Some(Evaluation::Completed(Value::Bool(true)))
            )
        ),
        "{source}: {result:?}"
    );
}

fn publish(group: impl StoreGroup, revision: &str) {
    let format_version = group.checkpoint_format().to_owned();
    let result = group.commit(
        NextHead {
            revision: revision.into(),
            format_version,
            consumer: vec![],
        },
        &[],
    );
    assert!(matches!(result, Publication::Committed(_)), "{result:?}");
}

fn seed(store: &SqliteStore, enrolled: bool) {
    let mut group = store.begin(None).unwrap();
    if enrolled {
        initialize_consumer_for_profile(&mut group, LINEAGE, PROFILE).unwrap();
    }
    create_string_from_code_point_compartment(
        &mut group,
        1,
        &[Endowment {
            name: "out".into(),
            tag: TAG,
        }],
    )
    .unwrap();
    for source in [SETUP, CLEAR, RUN, CLEAN, CHECK] {
        let artifact = compile_artifact_for_profile(source, PROFILE).unwrap();
        install_for_profile(&mut group, 1, &artifact, PROFILE).unwrap();
    }
    evaluate_true(&mut group, SETUP);
    if enrolled {
        retain_resolver(
            &mut group,
            ORIGIN,
            &"reply".encode_utf16().collect::<Vec<_>>(),
            PinEntropy::new([55; 16]),
            "parked",
        )
        .unwrap()
        .unwrap();
        evaluate_true(&mut group, CLEAR);
    }
    assert_eq!(
        group.checkpoint_format(),
        if enrolled {
            "55+consumer-invoke-1"
        } else {
            "55"
        }
    );
    publish(group, "parked");
}

fn image(store: &SqliteStore) -> Json {
    store.export_transfer(LINEAGE_HEX).unwrap().to_json()
}

fn replay(store: &SqliteStore, enrolled: bool, budget: u64, short: bool) -> u64 {
    let before = image(store);
    let head = store.snapshot().unwrap().unwrap();
    let pin = enrolled.then(|| {
        recover_resolver(store, &head, ORIGIN, NonZeroU128::new(1).unwrap())
            .unwrap()
            .unwrap()
    });
    let mut group = if enrolled {
        open_consumer(store, &head, LINEAGE).unwrap()
    } else {
        store.begin(Some("parked")).unwrap()
    };
    let progress = if let Some(pin) = pin {
        run_resolver_delivery(
            &mut group,
            ORIGIN,
            &pin,
            Scalar::NumberBits(42_f64.to_bits()),
            budget,
        )
        .unwrap()
    } else {
        let (progress, result) = evaluate(&mut group, 1, RUN, budget).unwrap();
        if short {
            assert!(result.is_none());
        } else {
            assert!(matches!(
                result,
                Some(Evaluation::Completed(Value::Bool(true)))
            ));
        }
        progress
    };
    if short {
        let DeliveryProgress::FuelExhausted { fuel } = progress else {
            panic!("expected Fuel at {budget}: {progress:?}");
        };
        assert_eq!(fuel.initial, budget);
        evaluate_true(&mut group, CLEAN);
        group.discard().unwrap();
        assert_eq!(store.snapshot().unwrap(), Some(head.clone()));
        assert!(store.batch(&head, "done").unwrap().is_none());
        assert_eq!(image(store), before);
        return fuel.consumed;
    }
    let DeliveryProgress::Quiescent { fuel } = progress else {
        panic!("expected quiescence at {budget}: {progress:?}");
    };
    assert_eq!(
        fuel.schedule,
        if enrolled {
            "pigiron-script-work-55+consumer-invoke-1"
        } else {
            PROFILE.schedule()
        }
    );
    evaluate_true(&mut group, CHECK);
    publish(group, "done");
    let head = store.snapshot().unwrap().unwrap();
    let batch = store.batch(&head, "done").unwrap().unwrap();
    assert_eq!(batch.len(), 3);
    for (ordinal, (entry, expected)) in batch.iter().zip([&[65][..], &[42, 3], &[74]]).enumerate() {
        assert_eq!((entry.tag, entry.ordinal), (TAG, ordinal as u64));
        assert_eq!(entry.payload, expected);
    }
    fuel.consumed
}

#[test]
#[ignore = "fresh process entry for String.fromCodePoint checkpoint transfer"]
fn from_code_point_child() {
    let store = SqliteStore::open(env::var_os("PIGIRON_FCP_DB").unwrap()).unwrap();
    let file = env::var_os("PIGIRON_FCP_IMAGE").unwrap();
    let mode = env::var("PIGIRON_FCP_MODE").unwrap();
    if mode == "import" {
        let json = serde_json::from_slice(&fs::read(file).unwrap()).unwrap();
        let checkpoint = LogicalCheckpoint::from_json(&json, LINEAGE_HEX).unwrap();
        store.import_transfer(&checkpoint, LINEAGE_HEX).unwrap();
    } else {
        let budget: u64 = env::var("PIGIRON_FCP_FUEL").unwrap().parse().unwrap();
        let enrolled = mode == "consumer";
        replay(&store, enrolled, budget - 1, true);
        assert_eq!(replay(&store, enrolled, budget, false), budget);
    }
}

fn child(path: &Path, image: &Path, mode: &str, budget: u64) {
    let output = Command::new(env::current_exe().unwrap())
        .args(["--exact", "from_code_point_child", "--ignored"])
        .env("PIGIRON_FCP_DB", path)
        .env("PIGIRON_FCP_IMAGE", image)
        .env("PIGIRON_FCP_MODE", mode)
        .env("PIGIRON_FCP_FUEL", budget.to_string())
        .output()
        .unwrap();
    assert!(
        output.status.success() && String::from_utf8_lossy(&output.stdout).contains("1 passed"),
        "{mode}: {}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn transfer_and_cold_replay_preserve_callable_identity_work_and_rollback() {
    for enrolled in [false, true] {
        let warm = cold::Fixture::new();
        let warm_store = SqliteStore::open(warm.path()).unwrap();
        seed(&warm_store, enrolled);
        let parked = image(&warm_store);
        let refs = parked["points"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|point| {
                let bytes: Vec<u8> = serde_json::from_value(point[1].clone()).unwrap();
                bytes
                    .windows(NATIVE_REF.len())
                    .any(|part| part == NATIVE_REF)
            })
            .count();
        assert!(
            refs >= 2,
            "expected stored property and dormant bound target"
        );
        let exact = replay(&warm_store, enrolled, BUDGET, false);
        let completed = image(&warm_store);

        let file = warm.path().with_extension("json");
        fs::write(&file, serde_json::to_vec(&parked).unwrap()).unwrap();
        let mode = if enrolled { "consumer" } else { "base" };

        let cold = cold::Fixture::new();
        let cold_store = SqliteStore::open(cold.path()).unwrap();
        seed(&cold_store, enrolled);
        drop(cold_store);
        child(&cold.path(), &file, mode, exact);
        assert_eq!(image(&SqliteStore::open(cold.path()).unwrap()), completed);

        let transferred = cold::Fixture::new();
        child(&transferred.path(), &file, "import", 0);
        child(&transferred.path(), &file, mode, exact);
        let imported = image(&SqliteStore::open(transferred.path()).unwrap());
        // Import retains the source head as parent history even when the base
        // local store would only export its latest publication.
        for field in ["head", "lineage", "batches"] {
            assert_eq!(imported[field], completed[field], "{mode}: {field}");
        }
        assert!(imported["points"] == completed["points"], "{mode}: points");
    }
}
