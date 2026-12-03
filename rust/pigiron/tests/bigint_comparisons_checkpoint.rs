//! Fresh SQLite restart and typed transfer witnesses for retained BigInt comparisons.
#![forbid(unsafe_code)]
#![cfg(all(
    feature = "browser-cli",
    feature = "native-sqlite",
    not(target_arch = "wasm32")
))]

use std::{
    io::Write,
    num::NonZeroU128,
    path::Path,
    process::{Command, Stdio},
};

use pigiron::{
    sqlite::SqliteStore,
    store::{Head, NextHead, Publication, StoreGroup},
    vm::{
        open_consumer, recover_resolver, release_resolver, run_delivery, run_resolver_delivery,
        DeliveryProgress, Lineage, Origin, Scalar,
    },
};
use serde_json::{json, Value as Json};

#[allow(dead_code)]
#[path = "support/checkpoint_points.rs"]
mod checkpoint_points;
#[allow(dead_code)]
#[path = "support/cold.rs"]
mod cold;
#[allow(dead_code)]
#[path = "../browser/bigint-comparisons-fixture.rs"]
mod guest;

const LINEAGE: Lineage = Lineage::new([0x35; 32]);
const ORIGIN: Origin = Origin::new(LINEAGE, 1);
const CONSUMER_LINEAGE: &str = "3535353535353535353535353535353535353535353535353535353535353535";
const BASE_LINEAGE: &str = "native-to-browser";

fn native(command: &str, database: &Path, options: Json) -> Json {
    let mut input = json!({
        "command": command,
        "profile": "bigint-comparisons",
        "database": database,
    });
    input
        .as_object_mut()
        .unwrap()
        .extend(options.as_object().unwrap().clone());
    let mut child = Command::new(env!("CARGO_BIN_EXE_pigiron-browser"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    writeln!(child.stdin.take().unwrap(), "{input}").unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(
        output.status.success(),
        "{command}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let response: Json = serde_json::from_slice(&output.stdout).unwrap();
    let result = &response["result"];
    assert_eq!(result["backend"], "sqlite", "{result:?}");
    assert!(result["error"].is_null(), "{command}: {result:?}");
    result.clone()
}

fn bytes(value: &Json) -> Vec<u8> {
    serde_json::from_value(value.clone()).unwrap()
}

fn retained_records(image: &Json) {
    let mut wrappers = Vec::new();
    let mut value_of = false;
    for row in image["points"].as_array().unwrap() {
        let space = row[0][0].as_u64().unwrap();
        if !matches!(space, 1 | 3) {
            continue;
        }
        let key = bytes(&row[0][1]);
        let body = bytes(&row[1]);
        if space == 3 && key.starts_with(b"script-bigint-wrapper/") {
            assert_eq!(key.len(), b"script-bigint-wrapper/".len() + 8);
            assert_eq!(body.first(), Some(&0x0d));
            wrappers.push(body);
        } else {
            let value = b"\x07\x11BigInt.prototype.valueOf";
            value_of |= body.windows(value.len()).any(|window| window == value);
        }
    }
    assert!(
        value_of,
        "expected saved canonical BigInt.prototype.valueOf"
    );
    assert_eq!(wrappers.len(), 2);
    for wrapper in wrappers {
        assert_eq!(wrapper, [0x0d, 0x00, 0x20, 0, 0, 0, 0, 0, 1]);
    }
}

fn publish(group: impl StoreGroup, prior: &Head, revision: &str, consumer: Vec<u8>) {
    assert!(matches!(
        group.commit(
            NextHead {
                revision: revision.into(),
                format_version: prior.format_version.clone(),
                consumer
            },
            &[],
        ),
        Publication::Committed(_),
    ));
}

fn outbox(store: &SqliteStore, head: &Head, revision: &str) -> Vec<Vec<u8>> {
    store
        .batch(head, revision)
        .unwrap()
        .unwrap()
        .into_iter()
        .map(|row| row.payload)
        .collect()
}

fn run(group: &mut impl StoreGroup, source: &str, fuel: u64) -> DeliveryProgress {
    run_delivery(group, 1, source, fuel).unwrap()
}

// req: BIGINT-COMPARE-ORDER-1, BIGINT-COMPARE-WORK-1, BIGINT-COMPARE-ABI-1
#[test]
fn base_fixture_reopens_then_discards_one_short_and_transfers_exact_retry() {
    let source = cold::Fixture::new();
    let seed = native("scriptSqliteExport", &source.path(), json!({}));
    retained_records(&seed["transfer"]);
    let control = cold::Fixture::new();
    let control = native("scriptSqlite", &control.path(), json!({}));
    let exact = control["resume"]["settle"]["consumed"].as_u64().unwrap();

    // The producer has exited. Reopen the original committed SQLite file.
    let store = SqliteStore::open(source.path()).unwrap();
    let pending = store.snapshot().unwrap().unwrap();
    assert_eq!(pending.format_version, "58");
    let mut group = store.begin(Some(&pending.revision)).unwrap();
    assert!(matches!(
        run(&mut group, "out(8);", 10_000),
        DeliveryProgress::Quiescent { .. }
    ));
    assert!(matches!(
        run(&mut group, guest::SETTLE, exact - 1),
        DeliveryProgress::FuelExhausted { fuel }
            if fuel.initial == exact - 1 && fuel.consumed == exact - 1 && fuel.remaining == 0
    ));
    group.discard().unwrap();
    assert_eq!(store.snapshot().unwrap(), Some(pending.clone()));
    assert_eq!(
        store.export_transfer(BASE_LINEAGE).unwrap().to_json(),
        seed["transfer"]
    );
    assert!(store.batch(&pending, "settled").unwrap().is_none());
    assert_eq!(outbox(&store, &pending, "pending"), [vec![119]]);

    let mut group = store.begin(Some(&pending.revision)).unwrap();
    assert!(matches!(
        run(&mut group, "out(8);", 10_000),
        DeliveryProgress::Quiescent { .. }
    ));
    let DeliveryProgress::Quiescent { fuel } = run(&mut group, guest::SETTLE, exact) else {
        panic!("exact retry must settle");
    };
    assert_eq!((fuel.consumed, fuel.remaining), (exact, 0));
    publish(group, &pending, "settled", vec![2]);
    let head = store.snapshot().unwrap().unwrap();
    assert_eq!(
        outbox(&store, &head, "settled"),
        [vec![8], vec![120], vec![121]]
    );

    let target = cold::Fixture::new();
    let mut transfer = seed["transfer"].clone();
    transfer["lineage"] = "browser-to-native".into();
    let restored = native(
        "scriptSqliteImport",
        &target.path(),
        json!({
            "transfer": transfer, "shortBudget": exact - 1,
        }),
    );
    assert_eq!(restored["resume"]["settle"]["remaining"], 0);
    assert_eq!(restored["resume"]["state"], control["resume"]["state"]);
    assert_eq!(restored["verify"], control["verify"]);
    assert_eq!(
        restored["verify"]["state"]["batches"][2][0]["payload"],
        json!([122])
    );
}

// req: BIGINT-COMPARE-EQUAL-1, BIGINT-COMPARE-WORK-1, BIGINT-COMPARE-ABI-1
#[test]
fn consumer_fixture_restarts_with_live_pin_and_transfers_retired_reply() {
    let source = cold::Fixture::new();
    let seed = native("consumerNativeExport", &source.path(), json!({}));
    retained_records(&seed["transfer"]);
    let exact = seed["reply"]["fuel"]["consumed"].as_u64().unwrap();
    assert_eq!(
        seed["retry"]["exhausted"]["exhausted"]["initial"],
        exact - 1
    );

    let store = SqliteStore::open(source.path()).unwrap();
    let pending = store.snapshot().unwrap().unwrap();
    assert_eq!(pending.format_version, "58+consumer-invoke-1");
    let serial = NonZeroU128::new(u128::from_be_bytes(
        pending.consumer.as_slice().try_into().unwrap(),
    ))
    .unwrap();
    let pin = recover_resolver(&store, &pending, ORIGIN, serial)
        .unwrap()
        .unwrap();
    let mut group = open_consumer(&store, &pending, LINEAGE).unwrap();
    let reply = |group: &mut _, fuel| {
        run_resolver_delivery(
            group,
            ORIGIN,
            &pin,
            Scalar::NumberBits(42.0f64.to_bits()),
            fuel,
        )
        .unwrap()
    };
    assert!(matches!(
        reply(&mut group, exact - 1),
        DeliveryProgress::FuelExhausted { fuel }
            if fuel.initial == exact - 1 && fuel.consumed == exact - 1 && fuel.remaining == 0
    ));
    group.discard().unwrap();
    assert_eq!(
        store.export_transfer(CONSUMER_LINEAGE).unwrap().to_json(),
        seed["transfer"]
    );
    assert!(store.batch(&pending, "retired").unwrap().is_none());

    let mut group = open_consumer(&store, &pending, LINEAGE).unwrap();
    let DeliveryProgress::Quiescent { fuel } = reply(&mut group, exact) else {
        panic!("exact retained reply must settle");
    };
    assert_eq!((fuel.consumed, fuel.remaining), (exact, 0));
    assert!(release_resolver(&mut group, ORIGIN, &pin).unwrap());
    publish(group, &pending, "retired", pending.consumer.clone());
    let retired = store.snapshot().unwrap().unwrap();
    assert!(recover_resolver(&store, &retired, ORIGIN, serial)
        .unwrap()
        .is_none());
    assert_eq!(
        retired.frontier,
        seed["reply"]["state"]["frontier"].as_str().unwrap()
    );
    assert_eq!(outbox(&store, &retired, "retired"), [vec![42]]);

    let target = cold::Fixture::new();
    let imported = native(
        "consumerNativeImport",
        &target.path(),
        json!({"transfer": seed["transfer"]}),
    );
    assert_eq!(imported["reply"], seed["reply"]);
}

#[test]
fn preserved_58_consumer_keeps_comparison_fuel_and_old_operator_boundaries() {
    use pigiron::program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile};

    let fixture = cold::Fixture::new();
    let source = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/support/bigint-operators58/profile58-consumer.sqlite");
    std::fs::copy(source, fixture.path()).unwrap();
    let digest = || checkpoint_points::point_digest(&checkpoint_points::points(&fixture.path()));
    let initial = "219c6c6f4b2ce8c9ea7e83170bb67799b3a284d1aaefde81436b2d4de7789b9b";
    assert_eq!(digest(), initial);

    let store = SqliteStore::open(fixture.path()).unwrap();
    let pending = store.snapshot().unwrap().unwrap();
    assert_eq!(pending.format_version, "58+consumer-invoke-1");
    let serial = NonZeroU128::new(u128::from_be_bytes(
        pending.consumer.as_slice().try_into().unwrap(),
    ))
    .unwrap();
    let pin = recover_resolver(&store, &pending, ORIGIN, serial)
        .unwrap()
        .unwrap();
    let mut attempt = open_consumer(&store, &pending, LINEAGE).unwrap();
    for source in [
        "emit(new Uint8Array([99])); ~1n;",
        "emit(new Uint8Array([99])); 8n << -2n;",
        "emit(new Uint8Array([99])); 2n ** 10n;",
    ] {
        let profile = ScriptProfile::BigIntComparisons58;
        let artifact = compile_artifact_for_profile(source, profile).unwrap();
        install_for_profile(&mut attempt, 1, &artifact, profile).unwrap();
        assert_eq!(
            run(&mut attempt, source, 100_000),
            DeliveryProgress::Rejected
        );
    }
    let value = Scalar::NumberBits(42.0f64.to_bits());
    assert!(matches!(
        run_resolver_delivery(&mut attempt, ORIGIN, &pin, value.clone(), 2069).unwrap(),
        DeliveryProgress::FuelExhausted { fuel } if fuel.consumed == 2069
    ));
    attempt.discard().unwrap();
    assert_eq!(store.snapshot().unwrap(), Some(pending.clone()));
    assert!(store.batch(&pending, "retired").unwrap().is_none());
    assert_eq!(digest(), initial);

    let mut attempt = open_consumer(&store, &pending, LINEAGE).unwrap();
    assert!(matches!(
        run_resolver_delivery(&mut attempt, ORIGIN, &pin, value, 2070).unwrap(),
        DeliveryProgress::Quiescent { fuel }
            if fuel.consumed == 2070 && fuel.remaining == 0 &&
                fuel.schedule == "pigiron-script-work-58+consumer-invoke-1"
    ));
    assert!(release_resolver(&mut attempt, ORIGIN, &pin).unwrap());
    publish(attempt, &pending, "retired", pending.consumer.clone());
    let retired = store.snapshot().unwrap().unwrap();
    assert_eq!(outbox(&store, &retired, "retired"), [vec![42]]);
    assert!(recover_resolver(&store, &retired, ORIGIN, serial)
        .unwrap()
        .is_none());
    assert_eq!(
        digest(),
        "f382abc4939dd6b4fc00be3c34b4bf69418e68958cb407418735b75b0dee9646"
    );
}
