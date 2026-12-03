//! Native SQLite export preserves logical interchange validation.
#![cfg(all(
    feature = "browser-cli",
    feature = "native-sqlite",
    not(target_arch = "wasm32")
))]

use std::fs;

use pigiron::{
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    sqlite::SqliteStore,
    store::{
        transfer::LogicalCheckpoint, NextHead, Publication, StoreError, StoreErrorKind, StoreGroup,
    },
    vm::{
        create_array_callback_methods_compartment, create_async_generators_compartment,
        create_large_byte_views_compartment, initialize_consumer_for_profile, run_delivery,
        DeliveryProgress, Lineage,
    },
};
use rusqlite::{params, Connection};
use serde_json::{json, Value};

#[allow(dead_code)]
#[path = "support/cold.rs"]
mod cold;

const LINEAGE_HEX: &str = "2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b";
const VALID_REGEXP43_JSON: &[u8] = include_bytes!("support/regexp43/v43-consumer.json");
const VALID_REGEXP43_SQLITE: &[u8] = include_bytes!("support/regexp43/v43-consumer.sqlite");

fn rejection(result: Result<LogicalCheckpoint, StoreError>) -> StoreError {
    match result {
        Ok(_) => panic!("invalid transfer was accepted"),
        Err(error) => error,
    }
}

fn check_rejection(store: &SqliteStore, image: &Value, enrollment: &str, kind: StoreErrorKind) {
    let logical = rejection(LogicalCheckpoint::from_json(image, enrollment));
    assert_eq!(logical.kind, kind, "{logical}");
    let native = rejection(store.export_transfer(enrollment));
    assert_eq!(
        native.kind, logical.kind,
        "native: {native}; JSON: {logical}"
    );
}

fn regexp43() -> (cold::Fixture, SqliteStore, Value) {
    let fixture = cold::Fixture::new();
    fs::write(fixture.path(), VALID_REGEXP43_SQLITE).unwrap();
    let store = SqliteStore::open(fixture.path()).unwrap();
    let image = serde_json::from_slice(VALID_REGEXP43_JSON).unwrap();
    assert_eq!(store.export_transfer(LINEAGE_HEX).unwrap().to_json(), image);
    (fixture, store, image)
}

fn remove_point(image: &mut Value, space: u8, prefix: &[u8]) -> Vec<u8> {
    let points = image["points"].as_array_mut().unwrap();
    let (index, key) = points
        .iter()
        .enumerate()
        .filter(|(_, point)| point[0][0] == json!(space))
        .find_map(|(index, point)| {
            let key: Vec<u8> = serde_json::from_value(point[0][1].clone()).unwrap();
            key.starts_with(prefix).then_some((index, key))
        })
        .unwrap_or_else(|| panic!("missing point prefix {prefix:?}"));
    points.remove(index);
    key
}

fn delete_point(connection: &Connection, space: u8, key: &[u8]) {
    assert_eq!(
        connection
            .execute(
                "DELETE FROM pigiron_record WHERE space = ?1 AND key = ?2",
                params![space, key]
            )
            .unwrap(),
        1
    );
}

#[test]
fn retained_regexp_consumer_export_checks_enrollment_and_reserved_records() {
    let (_fixture, store, image) = regexp43();
    for (enrollment, kind) in [
        ("", StoreErrorKind::Corrupt),
        ("2B".repeat(32).as_str(), StoreErrorKind::Corrupt),
        ("2a".repeat(32).as_str(), StoreErrorKind::Conflict),
    ] {
        let mut candidate = image.clone();
        candidate["lineage"] = json!(enrollment);
        check_rejection(&store, &candidate, enrollment, kind);
    }

    let (fixture, store, mut image) = regexp43();
    let key = remove_point(&mut image, 0, b"consumer-invoke-1/issued");
    let connection = Connection::open(fixture.path()).unwrap();
    delete_point(&connection, 0, &key);
    check_rejection(&store, &image, LINEAGE_HEX, StoreErrorKind::Corrupt);

    let (fixture, store, mut image) = regexp43();
    let key = remove_point(&mut image, 0, b"consumer-invoke-1/pin/");
    let connection = Connection::open(fixture.path()).unwrap();
    delete_point(&connection, 0, &key);
    connection
        .execute("INSERT INTO pigiron_record VALUES (0, ?1, X'00')", [&key])
        .unwrap();
    image["points"]
        .as_array_mut()
        .unwrap()
        .push(json!([[0, key], [0]]));
    check_rejection(&store, &image, LINEAGE_HEX, StoreErrorKind::Corrupt);
}

#[test]
fn export_validates_regexp_companions_independently_of_the_native_proof() {
    let (fixture, store, mut image) = regexp43();
    let key = remove_point(&mut image, 1, b"script-regexp-source/");
    let mut connection = Connection::open(fixture.path()).unwrap();
    let transaction = connection.transaction().unwrap();
    delete_point(&transaction, 1, &key);
    // Preserve the existing proof to exercise the full transfer validation.
    assert_eq!(
        transaction
            .execute("DELETE FROM pigiron_regexp_dirty WHERE kind <> 4", [])
            .unwrap(),
        1
    );
    transaction.commit().unwrap();
    assert!(store.snapshot().unwrap().is_some());
    check_rejection(&store, &image, LINEAGE_HEX, StoreErrorKind::Corrupt);
}

#[test]
fn export_validates_retained_frontiers_and_batch_ownership() {
    let (fixture, store, mut image) = regexp43();
    let connection = Connection::open(fixture.path()).unwrap();
    // Insert an earlier retained revision without altering the current head.
    connection
        .execute_batch(
            "UPDATE pigiron_retained_head SET position = 2 WHERE revision = 'parked';
         INSERT INTO pigiron_retained_head VALUES (1, 'earlier', '1', X'AA');
         INSERT INTO pigiron_outbox VALUES ('earlier', 0, 12, X'01');
         INSERT INTO pigiron_outbox VALUES ('earlier', 1, 4294967295, X'02');",
        )
        .unwrap();
    let format = image["head"]["formatVersion"].clone();
    image["history"][0]["parent"] = json!("earlier");
    image["history"].as_array_mut().unwrap().insert(
        0,
        json!({
            "head": {
                "revision": "earlier",
                "formatVersion": format,
                "frontier": "1",
                "consumer": [170],
            },
            "parent": null,
        }),
    );
    image["batches"].as_array_mut().unwrap().insert(
        0,
        json!(["earlier", [
            {"tag": 12, "payload": [1]},
            {"tag": u32::MAX, "payload": [2]},
        ]]),
    );
    assert_eq!(store.export_transfer(LINEAGE_HEX).unwrap().to_json(), image);

    for frontier in ["", "!", "01", "3"] {
        connection
            .execute(
                "UPDATE pigiron_retained_head SET frontier = ?1 WHERE revision = 'earlier'",
                [frontier],
            )
            .unwrap();
        image["history"][0]["head"]["frontier"] = json!(frontier);
        check_rejection(&store, &image, LINEAGE_HEX, StoreErrorKind::Corrupt);
    }
    connection
        .execute_batch(
            "UPDATE pigiron_retained_head SET frontier = '1' WHERE revision = 'earlier';
         UPDATE pigiron_outbox SET revision = 'unretained' WHERE revision = 'earlier';",
        )
        .unwrap();
    image["history"][0]["head"]["frontier"] = json!("1");
    image["batches"][0][0] = json!("unretained");
    check_rejection(&store, &image, LINEAGE_HEX, StoreErrorKind::Corrupt);
}

fn publish(group: impl StoreGroup) {
    let format_version = group.checkpoint_format().into();
    let publication = group.commit(
        NextHead {
            revision: "parked".into(),
            format_version,
            consumer: vec![],
        },
        &[],
    );
    assert!(
        matches!(publication, Publication::Committed(_)),
        "{publication:?}"
    );
}

#[test]
fn export_validates_parked_async_generator_ownership() {
    let fixture = cold::Fixture::new();
    let store = SqliteStore::open(fixture.path()).unwrap();
    let mut group = store.begin(None).unwrap();
    let profile = ScriptProfile::AsyncGenerators;
    initialize_consumer_for_profile(&mut group, Lineage::new([43; 32]), profile).unwrap();
    create_async_generators_compartment(&mut group, 1, &[]).unwrap();
    let source = "async function* park() { yield new Promise(() => {}); }
                  const generator = park(); generator.next(); generator.next();";
    let artifact = compile_artifact_for_profile(source, profile).unwrap();
    install_for_profile(&mut group, 1, &artifact, profile).unwrap();
    assert!(matches!(
        run_delivery(&mut group, 1, source, 1_000_000).unwrap(),
        DeliveryProgress::Quiescent { .. }
    ));
    publish(group);
    let mut image = store.export_transfer(LINEAGE_HEX).unwrap().to_json();
    let checkpoint = LogicalCheckpoint::from_json(&image, LINEAGE_HEX).unwrap();
    assert_eq!(checkpoint.to_json(), image);

    let key = remove_point(&mut image, 3, b"script-async-generator-request/");
    let connection = Connection::open(fixture.path()).unwrap();
    delete_point(&connection, 3, &key);
    check_rejection(&store, &image, LINEAGE_HEX, StoreErrorKind::Corrupt);
}

#[test]
fn base_export_requires_a_nonempty_opaque_lineage() {
    for profile in [49, 50] {
        let fixture = cold::Fixture::new();
        let store = SqliteStore::open(fixture.path()).unwrap();
        let mut group = store.begin(None).unwrap();
        match profile {
            49 => create_array_callback_methods_compartment(&mut group, 1, &[]).unwrap(),
            50 => create_large_byte_views_compartment(&mut group, 1, &[]).unwrap(),
            _ => unreachable!(),
        }
        publish(group);
        let enrollment = "base lineage";
        let mut image = store.export_transfer(enrollment).unwrap().to_json();
        assert_eq!(image["lineage"], enrollment);
        assert_eq!(image["head"]["formatVersion"], profile.to_string());
        assert_eq!(
            LogicalCheckpoint::from_json(&image, enrollment)
                .unwrap()
                .to_json(),
            image
        );
        image["lineage"] = json!("");
        check_rejection(&store, &image, "", StoreErrorKind::Corrupt);
    }
}
