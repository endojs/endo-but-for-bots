//! Native cold replay of retained descriptor callables and records in both profile 60 tuples.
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
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    sqlite::SqliteStore,
    store::{Head, NextHead, Publication, StoreGroup},
    vm::{
        open_consumer, recover_resolver, release_resolver, run_delivery, run_resolver_delivery,
        DeliveryProgress, Lineage, Origin, PinToken, Scalar,
    },
};
use serde_json::{json, Value as Json};

#[allow(dead_code)]
#[path = "support/cold.rs"]
mod cold;
#[allow(dead_code)]
#[path = "../browser/object-descriptors-fixture.rs"]
mod guest;

const BASE_LINEAGE: &str = "native-to-browser";
const CONSUMER_HEX: &str = "3535353535353535353535353535353535353535353535353535353535353535";
const LINEAGE: Lineage = Lineage::new([0x35; 32]);
const ORIGIN: Origin = Origin::new(LINEAGE, 1);
const BASE_GRANT: u64 = 795;
const VERIFIED_GRANT: u64 = 61;
const CONSUMER_GRANT: u64 = 4101;

fn native(command: &str, path: &Path, args: Json) -> Json {
    let mut message = json!({
        "command": command, "database": path, "profile": "object-descriptors",
    });
    message
        .as_object_mut()
        .unwrap()
        .extend(args.as_object().unwrap().clone());
    let mut child = Command::new(env!("CARGO_BIN_EXE_pigiron-browser"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    writeln!(child.stdin.take().unwrap(), "{message}").unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(
        output.status.success(),
        "{command}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice::<Json>(&output.stdout).unwrap()["result"].clone()
}

fn assert_descriptor_identities(image: &Json) {
    let points = image["points"].as_array().unwrap();
    let references = [
        (
            "read",
            b"\x02\x07\x11Object.getOwnPropertyDescriptor".as_slice(),
        ),
        ("readAll", b"\x02\x07\x11Object.getOwnPropertyDescriptors"),
        ("define", b"\x02\x07\x11Object.defineProperty"),
        ("defineAll", b"\x02\x07\x11Object.defineProperties"),
        ("create", b"\x02\x07\x11Object.create"),
        ("objectPrototype", b"\x02\x07\x11Object.prototype"),
        ("functionPrototype", b"\x02\x07\x11Function.prototype"),
    ];
    for (binding, expected) in references {
        let mut key = b"script-lexical/".to_vec();
        key.extend_from_slice(&1u64.to_be_bytes());
        key.extend_from_slice(binding.as_bytes());
        let record = points
            .iter()
            .find(|row| row[0][0] == 3 && row[0][1] == json!(key))
            .unwrap_or_else(|| panic!("missing retained binding {binding}"));
        assert_eq!(record[1], json!(expected), "{binding}");
    }
}

fn run(group: &mut impl StoreGroup, source: &str, fuel: u64) -> DeliveryProgress {
    run_delivery(group, 1, source, fuel).unwrap()
}

fn reply(group: &mut impl StoreGroup, token: &PinToken, fuel: u64) -> DeliveryProgress {
    run_resolver_delivery(
        group,
        ORIGIN,
        token,
        Scalar::NumberBits(42.0f64.to_bits()),
        fuel,
    )
    .unwrap()
}

fn assert_short(progress: DeliveryProgress, grant: u64, schedule: &str) {
    assert!(
        matches!(progress, DeliveryProgress::FuelExhausted { fuel }
            if fuel.initial == grant && fuel.consumed == grant && fuel.remaining == 0 &&
                fuel.schedule == schedule),
        "{progress:?}"
    );
}

fn assert_exact(progress: DeliveryProgress, grant: u64, schedule: &str) {
    assert!(
        matches!(progress, DeliveryProgress::Quiescent { fuel }
            if fuel.initial == grant && fuel.consumed == grant && fuel.remaining == 0 &&
                fuel.schedule == schedule),
        "{progress:?}"
    );
}

fn publish(group: impl StoreGroup, before: &Head, revision: &str, consumer: Vec<u8>) {
    assert!(matches!(
        group.commit(
            NextHead {
                revision: revision.into(),
                format_version: before.format_version.clone(),
                consumer,
            },
            &[]
        ),
        Publication::Committed(_)
    ));
}

fn assert_wrong_tuple_refuses(
    command: &str,
    original: &Json,
    format: &str,
    replacement_lineage: Option<&str>,
) {
    let mut image = original.clone();
    image["head"]["formatVersion"] = format.into();
    for entry in image["history"].as_array_mut().unwrap() {
        entry["head"]["formatVersion"] = format.into();
    }
    if let Some(lineage) = replacement_lineage {
        image["lineage"] = lineage.into();
    }
    let refused = cold::Fixture::new();
    let result = native(command, &refused.path(), json!({"transfer": image}));
    assert!(result["error"].is_string(), "{result:?}");
    assert!(SqliteStore::open(refused.path())
        .unwrap()
        .snapshot()
        .unwrap()
        .is_none());
}

// req: OBJDESC-ABI-1, OBJDESC-QUAL-1
#[test]
fn base_descriptor_state_rolls_back_and_replays_across_sqlite() {
    let fixture = cold::Fixture::new();
    let seed = native("scriptSqliteExport", &fixture.path(), json!({}));
    assert_eq!(seed["backend"], "sqlite");
    assert_descriptor_identities(&seed["transfer"]);
    let store = SqliteStore::open(fixture.path()).unwrap();
    let pending = store.snapshot().unwrap().unwrap();
    assert_eq!(pending.format_version, "60");
    assert_eq!(
        store.batch(&pending, "pending").unwrap().unwrap()[0].payload,
        [123]
    );
    assert_eq!(
        store.export_transfer(BASE_LINEAGE).unwrap().to_json(),
        seed["transfer"]
    );

    let schedule = "pigiron-script-work-60";
    let mut group = store.begin(Some("pending")).unwrap();
    assert_exact(run(&mut group, "out(8);", 40), 40, schedule);
    assert_short(
        run(&mut group, guest::SETTLE, BASE_GRANT - 1),
        BASE_GRANT - 1,
        schedule,
    );
    group.discard().unwrap();
    drop(store);

    let store = SqliteStore::open(fixture.path()).unwrap();
    assert_eq!(store.snapshot().unwrap(), Some(pending.clone()));
    assert_eq!(
        store.export_transfer(BASE_LINEAGE).unwrap().to_json(),
        seed["transfer"]
    );
    assert!(store.batch(&pending, "settled").unwrap().is_none());
    let mut group = store.begin(Some("pending")).unwrap();
    assert_exact(run(&mut group, "out(8);", 40), 40, schedule);
    assert_exact(
        run(&mut group, guest::SETTLE, BASE_GRANT),
        BASE_GRANT,
        schedule,
    );
    publish(group, &pending, "settled", vec![2]);
    let settled = store.snapshot().unwrap().unwrap();
    assert_eq!(settled.frontier, "4");
    let payloads: Vec<_> = store
        .batch(&settled, "settled")
        .unwrap()
        .unwrap()
        .into_iter()
        .map(|row| row.payload)
        .collect();
    assert_eq!(payloads, [vec![8], vec![42]]);
    let mut group = store.begin(Some("settled")).unwrap();
    assert_exact(
        run(&mut group, guest::VERIFY, VERIFIED_GRANT),
        VERIFIED_GRANT,
        schedule,
    );
    publish(group, &settled, "verified", vec![3]);
    let verified = store.snapshot().unwrap().unwrap();
    assert_descriptor_identities(&store.export_transfer(BASE_LINEAGE).unwrap().to_json());
    assert_eq!(
        store.batch(&verified, "verified").unwrap().unwrap()[0].payload,
        [124]
    );

    let control = cold::Fixture::new();
    let mut inbound = seed["transfer"].clone();
    inbound["lineage"] = "browser-to-native".into();
    let imported = native(
        "scriptSqliteImport",
        &control.path(),
        json!({
            "transfer": inbound, "shortBudget": BASE_GRANT - 1,
        }),
    );
    assert_eq!(imported["resume"]["settle"]["remaining"], 0);
    let uninterrupted = native(
        "native",
        &fixture.path(),
        json!({"shortBudget": BASE_GRANT - 1}),
    );
    assert_eq!(uninterrupted["resume"], imported["resume"]);
    assert_eq!(uninterrupted["verify"], imported["verify"]);
    let control = SqliteStore::open(control.path()).unwrap();
    assert_eq!(
        store.export_transfer(BASE_LINEAGE).unwrap().to_json(),
        control.export_transfer(BASE_LINEAGE).unwrap().to_json()
    );
    assert_wrong_tuple_refuses(
        "scriptSqliteImport",
        &seed["transfer"],
        "59",
        Some("browser-to-native"),
    );
}

// req: OBJDESC-ABI-1, OBJDESC-QUAL-1
#[test]
fn consumer_descriptor_state_reopens_with_live_pin_and_retires_once() {
    let fixture = cold::Fixture::new();
    let regenerated = cold::Fixture::new();
    let seed = native("consumerNativeExport", &regenerated.path(), json!({}));
    assert_eq!(seed["backend"], "sqlite");
    assert_descriptor_identities(&seed["transfer"]);
    assert_eq!(seed["reply"]["fuel"]["consumed"], CONSUMER_GRANT);
    std::fs::write(
        fixture.path(),
        include_bytes!("support/object-descriptors60/profile60-consumer.sqlite"),
    )
    .unwrap();
    let store = SqliteStore::open(fixture.path()).unwrap();
    assert_eq!(
        store.export_transfer(CONSUMER_HEX).unwrap().to_json(),
        seed["transfer"]
    );
    let pending = store.snapshot().unwrap().unwrap();
    assert_eq!(pending.format_version, "60+consumer-invoke-1");
    let serial = NonZeroU128::new(u128::from_be_bytes(
        pending.consumer.as_slice().try_into().unwrap(),
    ))
    .unwrap();
    let pin = recover_resolver(&store, &pending, ORIGIN, serial)
        .unwrap()
        .unwrap();
    let schedule = "pigiron-script-work-60+consumer-invoke-1";
    let profile = ScriptProfile::ObjectDescriptors60;
    let witness = "if (Object.getOwnPropertyDescriptor(globalThis, 'JSON') !== undefined) throw 1; globalThis.JSON = 23; if (globalThis.JSON !== 23) throw 2;";
    let mut probe = open_consumer(&store, &pending, LINEAGE).unwrap();
    let artifact = compile_artifact_for_profile(witness, profile).unwrap();
    install_for_profile(&mut probe, 1, &artifact, profile).unwrap();
    assert_exact(run(&mut probe, witness, 34), 34, profile.schedule());
    probe.discard().unwrap();
    let mut group = open_consumer(&store, &pending, LINEAGE).unwrap();
    assert_short(
        reply(&mut group, &pin, CONSUMER_GRANT - 1),
        CONSUMER_GRANT - 1,
        schedule,
    );
    group.discard().unwrap();
    drop(store);

    let store = SqliteStore::open(fixture.path()).unwrap();
    assert_eq!(store.snapshot().unwrap(), Some(pending.clone()));
    assert_eq!(
        store.export_transfer(CONSUMER_HEX).unwrap().to_json(),
        seed["transfer"]
    );
    assert!(store.batch(&pending, "retired").unwrap().is_none());
    let token = recover_resolver(&store, &pending, ORIGIN, serial)
        .unwrap()
        .unwrap();
    let mut group = open_consumer(&store, &pending, LINEAGE).unwrap();
    assert_exact(
        reply(&mut group, &token, CONSUMER_GRANT),
        CONSUMER_GRANT,
        schedule,
    );
    assert!(release_resolver(&mut group, ORIGIN, &token).unwrap());
    publish(group, &pending, "retired", pending.consumer.clone());
    let retired = store.snapshot().unwrap().unwrap();
    assert_descriptor_identities(&store.export_transfer(CONSUMER_HEX).unwrap().to_json());
    assert_eq!(retired.frontier, "3");
    assert_eq!(
        store.batch(&retired, "retired").unwrap().unwrap()[0].payload,
        [42]
    );
    assert!(recover_resolver(&store, &retired, ORIGIN, serial)
        .unwrap()
        .is_none());

    let control = cold::Fixture::new();
    let imported = native(
        "consumerNativeImport",
        &control.path(),
        json!({"transfer": seed["transfer"]}),
    );
    assert_eq!(imported["reply"], seed["reply"]);
    let control = SqliteStore::open(control.path()).unwrap();
    let replay = store.export_transfer(CONSUMER_HEX).unwrap().to_json();
    let control = control.export_transfer(CONSUMER_HEX).unwrap().to_json();
    for field in ["head", "batches", "points"] {
        assert!(
            replay[field] == control[field],
            "consumer replay diverged in {field}"
        );
    }
    assert_wrong_tuple_refuses(
        "consumerNativeImport",
        &seed["transfer"],
        "59+consumer-invoke-1",
        None,
    );
}
