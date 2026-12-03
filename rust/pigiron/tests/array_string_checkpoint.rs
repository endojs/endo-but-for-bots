//! Native and consumer checkpoints with saved Array and TypedArray method identities.
#![forbid(unsafe_code)]
#![cfg(all(
    feature = "browser-cli",
    feature = "conformance-cli",
    feature = "native-sqlite",
    not(target_arch = "wasm32")
))]

use std::{env, fs, num::NonZeroU128, path::Path, process::Command};

use pigiron::{
    heap::Value,
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    sqlite::SqliteStore,
    store::{transfer::LogicalCheckpoint, NextHead, Publication, Space, StoreGroup},
    vm::{
        create_array_prototype_to_string_compartment, evaluate, initialize_consumer_for_profile,
        open_consumer, recover_resolver, retain_resolver, run_resolver_delivery, DeliveryProgress,
        Endowment, Evaluation, Lineage, Origin, PinEntropy, Scalar,
    },
};
use serde_json::Value as Json;

#[allow(dead_code)]
#[path = "support/cold.rs"]
mod cold;

const PROFILE: ScriptProfile = ScriptProfile::ArrayPrototypeToString56;
const LINEAGE: Lineage = Lineage::new([56; 32]);
const LINEAGE_HEX: &str = "3838383838383838383838383838383838383838383838383838383838383838";
const ORIGIN: Origin = Origin::new(LINEAGE, 1);
const BUDGET: u64 = 1_000_000;
const ARRAY_REF: &[u8] = b"\x07\x11Array.prototype.toString";
const JOIN_REF: &[u8] = b"\x07\x11TypedArray.prototype.join";
const TAG: u32 = 56;

const SETUP: &str = r#"
    'use strict';
    var reply;
    const gate = new Promise(resolve => { reply = resolve; });
    const peer = new Compartment();
    globalThis.savedArray = Array.prototype.toString;
    const backing = new Uint8Array([9, 1, 2, 3, 8]);
    const view = backing.subarray(1, 4);
    globalThis.savedJoin = view.join;
    globalThis.boundJoin = savedJoin.bind(view);
    globalThis.boundArray = view.toString.bind(view);
    var trace = '';
    var rendered = '';
    const receiver = { get join() {
        if (this !== receiver) throw 1;
        trace += 'G';
        out(new Uint8Array([71]));
        return function () {
            if (this !== receiver || arguments.length !== 0) throw 2;
            return view;
        };
    }};
    const separator = {
        [Symbol.toPrimitive](hint) {
            if (this !== separator || hint !== 'string') throw 3;
            trace += 'S';
            backing[2] = 42;
            out(new Uint8Array([83]));
            Promise.resolve().then(() => {
                trace += 'J';
                out(new Uint8Array([74]));
            });
            return ':';
        }
    };
    function run(value) {
        if (savedArray !== view.toString ||
            savedArray !== peer.globalThis.Array.prototype.toString ||
            savedJoin !== peer.globalThis.Uint8Array.prototype.join ||
            savedJoin !== view.join || boundArray() !== '1,2,3' ||
            savedArray.call(receiver, 99) !== view) throw 4;
        rendered = boundJoin(separator);
        if (rendered !== '1:42:3' || boundArray() !== '1,42,3' ||
            backing.join('') !== '914238') throw 5;
        out(new Uint8Array([value, rendered.length]));
        return true;
    }
    async function resume() { run(await gate); }
    resume();
    true;
"#;
const CLEAR: &str = "reply = undefined; true;";
const RUN: &str = "reply(42); true;";
const CLEAN: &str = "trace === '' && rendered === '' && boundArray() === '1,2,3';";
const CHECK: &str = "trace === 'GSJ' && rendered === '1:42:3' && boundArray() === '1,42,3';";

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
    create_array_prototype_to_string_compartment(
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
            PinEntropy::new([56; 16]),
            "parked",
        )
        .unwrap()
        .unwrap();
        evaluate_true(&mut group, CLEAR);
    }
    assert_eq!(
        group.checkpoint_format(),
        if enrolled {
            "56+consumer-invoke-1"
        } else {
            "56"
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
            "pigiron-script-work-56+consumer-invoke-1"
        } else {
            PROFILE.schedule()
        }
    );
    evaluate_true(&mut group, CHECK);
    publish(group, "done");
    let head = store.snapshot().unwrap().unwrap();
    let batch = store.batch(&head, "done").unwrap().unwrap();
    let expected: &[&[u8]] = &[&[71], &[83], &[42, 6], &[74]];
    assert_eq!(batch.len(), expected.len());
    for (ordinal, (entry, &expected)) in batch.iter().zip(expected).enumerate() {
        assert_eq!((entry.tag, entry.ordinal), (TAG, ordinal as u64));
        assert_eq!(entry.payload, expected);
    }
    fuel.consumed
}

#[test]
#[ignore = "fresh process entry for Array string checkpoint transfer"]
fn array_string_child() {
    let store = SqliteStore::open(env::var_os("PIGIRON_ARRAY_STRING_DB").unwrap()).unwrap();
    let file = env::var_os("PIGIRON_ARRAY_STRING_IMAGE").unwrap();
    let mode = env::var("PIGIRON_ARRAY_STRING_MODE").unwrap();
    if mode == "import" {
        let json = serde_json::from_slice(&fs::read(file).unwrap()).unwrap();
        let checkpoint = LogicalCheckpoint::from_json(&json, LINEAGE_HEX).unwrap();
        store.import_transfer(&checkpoint, LINEAGE_HEX).unwrap();
    } else {
        let budget: u64 = env::var("PIGIRON_ARRAY_STRING_FUEL")
            .unwrap()
            .parse()
            .unwrap();
        let enrolled = mode == "consumer";
        replay(&store, enrolled, budget - 1, true);
        assert_eq!(replay(&store, enrolled, budget, false), budget);
    }
}

fn child(path: &Path, image: &Path, mode: &str, budget: u64) {
    let output = Command::new(env::current_exe().unwrap())
        .args(["--exact", "array_string_child", "--ignored"])
        .env("PIGIRON_ARRAY_STRING_DB", path)
        .env("PIGIRON_ARRAY_STRING_IMAGE", image)
        .env("PIGIRON_ARRAY_STRING_MODE", mode)
        .env("PIGIRON_ARRAY_STRING_FUEL", budget.to_string())
        .output()
        .unwrap();
    assert!(
        output.status.success() && String::from_utf8_lossy(&output.stdout).contains("1 passed"),
        "{mode}: {}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

fn assert_saved_references(image: &Json) {
    let points = image["points"].as_array().unwrap();
    for reference in [ARRAY_REF, JOIN_REF] {
        let mut property = false;
        let mut bound_target = false;
        for point in points {
            let bytes: Vec<u8> = serde_json::from_value(point[1].clone()).unwrap();
            if bytes != reference {
                continue;
            }
            let space = point[0][0].as_u64().unwrap();
            let key: Vec<u8> = serde_json::from_value(point[0][1].clone()).unwrap();
            property |= space == Space::Heap as u64 && key.first() == Some(&2);
            bound_target |= space == Space::Execution as u64
                && key
                    .strip_prefix(b"script-bound-function/")
                    .is_some_and(|suffix| suffix.len() == 9 && suffix[8] == 1);
        }
        assert!(
            property && bound_target,
            "missing saved reference {reference:?}"
        );
    }
}

#[test]
fn transfer_and_cold_replay_preserve_callable_identity_work_and_rollback() {
    for enrolled in [false, true] {
        let warm = cold::Fixture::new();
        let warm_store = SqliteStore::open(warm.path()).unwrap();
        seed(&warm_store, enrolled);
        let parked = image(&warm_store);
        assert_saved_references(&parked);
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
