//! Genuine BigInt wrappers through native storage and checked transfer.
#![forbid(unsafe_code)]
#![cfg(all(
    feature = "native-sqlite",
    feature = "conformance-cli",
    not(target_arch = "wasm32")
))]

#[cfg(feature = "checkpoint-transfer")]
use pigiron::store::StoreErrorKind;
use pigiron::{
    heap::{encode_value, BigInt, Heap, ObjectId, Value},
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    sqlite::SqliteStore,
    store::{Head, NextHead, PointKey, Publication, Space, StoreGroup},
    vm::{
        compartment_global, create_bigint_objects_compartment, evaluate, DeliveryProgress,
        Evaluation,
    },
};
#[cfg(feature = "checkpoint-transfer")]
use rusqlite::{params, Connection};

#[allow(dead_code)]
#[path = "support/cold.rs"]
mod cold;

const PROFILE: ScriptProfile = ScriptProfile::BigIntObjects57;
const BUDGET: u64 = 2_000_000;
const MAX_PAYLOAD: usize = 131_072;
const SETUP: &str = "globalThis.boxed = Object(candidate); true;";
const UNBOX: &str = "BigInt.prototype.valueOf.call(boxed);";
const CHECK: &str =
    "Object.getPrototypeOf(boxed) === BigInt.prototype && Object.keys(boxed).length === 0;";

fn wrapper_key(id: ObjectId) -> PointKey {
    PointKey {
        space: Space::Execution,
        key: [b"script-bigint-wrapper/".as_slice(), &id.to_bytes()].concat(),
    }
}

fn completed(group: &mut impl StoreGroup, source: &str, budget: u64) -> (u64, Value) {
    match evaluate(group, 1, source, budget).unwrap() {
        (DeliveryProgress::Quiescent { fuel }, Some(Evaluation::Completed(value))) => {
            assert_eq!(fuel.schedule, PROFILE.schedule());
            (fuel.consumed, value)
        }
        result => panic!("unexpected {source} result: {result:?}"),
    }
}

fn seed(store: &SqliteStore, value: &BigInt) -> (Head, ObjectId) {
    let mut group = store.begin(None).unwrap();
    create_bigint_objects_compartment(&mut group, 1, &[]).unwrap();
    let global = compartment_global(&mut group, 1).unwrap().unwrap();
    Heap::for_initialization(&mut group)
        .set_property(
            global,
            &"candidate".encode_utf16().collect::<Vec<_>>(),
            &Value::BigInt(value.clone()),
        )
        .unwrap();
    for source in [SETUP, UNBOX, CHECK] {
        let artifact = compile_artifact_for_profile(source, PROFILE).unwrap();
        install_for_profile(&mut group, 1, &artifact, PROFILE).unwrap();
    }
    assert_eq!(completed(&mut group, SETUP, BUDGET).1, Value::Bool(true));
    let boxed = Heap::for_initialization(&mut group)
        .get_property(global, &"boxed".encode_utf16().collect::<Vec<_>>())
        .unwrap();
    let Value::Object(id) = boxed else {
        panic!("expected a BigInt wrapper");
    };
    let next = NextHead {
        revision: "boxed".to_owned(),
        format_version: group.checkpoint_format().to_owned(),
        consumer: vec![],
    };
    assert!(matches!(group.commit(next, &[]), Publication::Committed(_)));
    (store.snapshot().unwrap().unwrap(), id)
}

// req: BIGINT-OBJECT-STATE-1, BIGINT-OBJECT-WORK-1
#[test]
fn wrapper_brand_is_small_and_large_slot_is_admitted_before_copy() {
    let fixture = cold::Fixture::new();
    let path = fixture.path();
    let store = SqliteStore::open(&path).unwrap();
    let mut payload = vec![0; MAX_PAYLOAD];
    payload[1] = 0x80;
    let integer = BigInt::from_payload(&payload).unwrap();
    let (head, id) = seed(&store, &integer);
    drop(store);

    let store = SqliteStore::open(&path).unwrap();
    let header = PointKey {
        space: Space::Heap,
        key: [b"\x01".as_slice(), &id.to_bytes()].concat(),
    };
    let key = wrapper_key(id);
    let encoded = encode_value(&Value::BigInt(integer.clone()));
    assert_eq!(
        store.read(&head, &[header, key.clone()]).unwrap(),
        [Some(vec![0x22]), Some(encoded.clone())]
    );
    let mut group = cold::Observed::new(store.begin(Some(&head.revision)).unwrap());
    assert_eq!(completed(&mut group, CHECK, BUDGET).1, Value::Bool(true));
    assert!(group
        .trace
        .reads
        .iter()
        .all(|(read_key, _)| read_key != &key));
    group.discard().unwrap();

    let mut group = cold::Observed::new(store.begin(Some(&head.revision)).unwrap());
    let (complete, value) = completed(&mut group, UNBOX, BUDGET);
    assert_eq!(value, Value::BigInt(integer));
    assert_eq!(
        group
            .trace
            .reads
            .iter()
            .filter(|(read_key, _)| read_key == &key)
            .map(|(_, len)| *len)
            .collect::<Vec<_>>(),
        [Some(encoded.len())]
    );
    group.discard().unwrap();

    let saw_slot = |grant| {
        let mut group = cold::Observed::new(store.begin(Some(&head.revision)).unwrap());
        let result = evaluate(&mut group, 1, UNBOX, grant).unwrap();
        let status = group
            .trace
            .reads
            .iter()
            .find_map(|(read_key, len)| (read_key == &key).then_some(*len));
        group.discard().unwrap();
        (result, status)
    };
    let mut low = 0;
    let mut high = complete;
    while low < high {
        let middle = low + (high - low) / 2;
        if matches!(saw_slot(middle).1, Some(Some(_))) {
            high = middle;
        } else {
            low = middle + 1;
        }
    }
    let ((progress, _), read) = saw_slot(low - 1);
    assert!(matches!(progress, DeliveryProgress::FuelExhausted { .. }));
    assert_eq!(
        read,
        Some(None),
        "SQLite rejected the copy after probing the selected slot"
    );
    assert_eq!(saw_slot(low).1, Some(Some(encoded.len())));
    assert_eq!(store.snapshot().unwrap(), Some(head));
}

#[cfg(feature = "checkpoint-transfer")]
#[test]
fn native_export_rejects_corrupt_and_orphan_wrapper_records() {
    const LINEAGE: &str = "bigint-wrapper-storage";
    let fixture = cold::Fixture::new();
    let path = fixture.path();
    let store = SqliteStore::open(&path).unwrap();
    let integer = BigInt::from_payload(&[1, 7]).unwrap();
    let (head, id) = seed(&store, &integer);
    let key = wrapper_key(id);
    let expected = encode_value(&Value::BigInt(integer.clone()));
    let image = store.export_transfer(LINEAGE).unwrap();
    let duplicate = cold::Fixture::new();
    let imported = SqliteStore::open(duplicate.path()).unwrap();
    imported.import_transfer(&image, LINEAGE).unwrap();
    let mut group = imported.begin(Some(&head.revision)).unwrap();
    assert_eq!(
        completed(&mut group, UNBOX, BUDGET).1,
        Value::BigInt(integer)
    );
    group.discard().unwrap();

    let connection = Connection::open(path).unwrap();
    for malformed in [vec![0_u8], vec![13, 0, 0], vec![13; MAX_PAYLOAD + 2]] {
        assert_eq!(
            connection
                .execute(
                    "UPDATE pigiron_record SET value = ?2 WHERE space = 3 AND key = ?1",
                    params![key.key, malformed],
                )
                .unwrap(),
            1
        );
        let mut group = store.begin(Some(&head.revision)).unwrap();
        assert_eq!(
            evaluate(&mut group, 1, UNBOX, BUDGET).unwrap_err().kind,
            StoreErrorKind::Corrupt,
        );
        group.discard().unwrap();
        assert_eq!(
            store
                .export_transfer(LINEAGE)
                .err()
                .expect("expected corrupt transfer")
                .kind,
            StoreErrorKind::Corrupt
        );
    }
    assert_eq!(
        connection
            .execute(
                "DELETE FROM pigiron_record WHERE space = 3 AND key = ?1",
                params![key.key],
            )
            .unwrap(),
        1
    );
    let mut group = store.begin(Some(&head.revision)).unwrap();
    assert_eq!(
        evaluate(&mut group, 1, UNBOX, BUDGET).unwrap_err().kind,
        StoreErrorKind::Corrupt,
    );
    group.discard().unwrap();
    assert_eq!(
        store
            .export_transfer(LINEAGE)
            .err()
            .expect("expected corrupt transfer")
            .kind,
        StoreErrorKind::Corrupt
    );
    assert_eq!(
        connection
            .execute(
                "INSERT INTO pigiron_record (space, key, value) VALUES (3, ?1, ?2)",
                params![key.key, expected],
            )
            .unwrap(),
        1
    );
    assert!(store.export_transfer(LINEAGE).is_ok());

    let orphan = wrapper_key(ObjectId::from_bytes(u64::MAX.to_be_bytes()));
    assert_eq!(
        connection
            .execute(
                "INSERT INTO pigiron_record (space, key, value) VALUES (3, ?1, ?2)",
                params![orphan.key, expected],
            )
            .unwrap(),
        1
    );
    assert_eq!(
        store
            .export_transfer(LINEAGE)
            .err()
            .expect("expected corrupt transfer")
            .kind,
        StoreErrorKind::Corrupt
    );
}

#[cfg(feature = "checkpoint-transfer")]
#[test]
fn a_native_predecessor_rejects_successor_brand_and_companion_independently() {
    use pigiron::{heap::ObjectKind, vm::create_array_prototype_to_string_compartment};

    const LINEAGE: &str = "bigint-wrapper-old-format";
    let fixture = cold::Fixture::new();
    let path = fixture.path();
    let store = SqliteStore::open(&path).unwrap();
    let mut group = store.begin(None).unwrap();
    create_array_prototype_to_string_compartment(&mut group, 1, &[]).unwrap();
    let id = Heap::for_initialization(&mut group)
        .allocate(ObjectKind::Ordinary)
        .unwrap();
    let next = NextHead {
        revision: "legacy".to_owned(),
        format_version: group.checkpoint_format().to_owned(),
        consumer: vec![],
    };
    assert!(matches!(group.commit(next, &[]), Publication::Committed(_)));
    assert!(store.export_transfer(LINEAGE).is_ok());

    let connection = Connection::open(path).unwrap();
    let header = [b"\x01".as_slice(), &id.to_bytes()].concat();
    let replace_header = |tag: u8| {
        assert_eq!(
            connection
                .execute(
                    "UPDATE pigiron_record SET value = ?2 WHERE space = 1 AND key = ?1",
                    params![header, [tag]],
                )
                .unwrap(),
            1
        );
    };
    replace_header(0x22);
    let mut group = store.begin(Some("legacy")).unwrap();
    assert_eq!(
        Heap::for_initialization(&mut group)
            .kind(id)
            .unwrap_err()
            .kind,
        StoreErrorKind::Corrupt
    );
    group.discard().unwrap();
    let error = store
        .export_transfer(LINEAGE)
        .err()
        .expect("expected corrupt successor header");
    assert_eq!(error.kind, StoreErrorKind::Corrupt);
    assert!(error.diagnostic.contains("BigInt wrapper"), "{error}");

    replace_header(1);
    let slot = wrapper_key(id);
    assert_eq!(
        connection
            .execute(
                "INSERT INTO pigiron_record VALUES(3, ?1, X'0D00')",
                params![slot.key],
            )
            .unwrap(),
        1
    );
    let error = store
        .export_transfer(LINEAGE)
        .err()
        .expect("expected corrupt successor companion");
    assert_eq!(error.kind, StoreErrorKind::Corrupt);
    assert!(error.diagnostic.contains("BigIntData"), "{error}");
}

#[cfg(feature = "browser-cli")]
#[test]
fn browser_transfer_validation_rejects_missing_data_and_predecessor_relabeling() {
    use pigiron::store::transfer::LogicalCheckpoint;

    const LINEAGE: &str = "bigint-wrapper-browser";
    let fixture = cold::Fixture::new();
    let store = SqliteStore::open(fixture.path()).unwrap();
    let (_, id) = seed(&store, &BigInt::from_payload(&[0]).unwrap());
    let original = store.export_transfer(LINEAGE).unwrap().to_json();
    assert!(LogicalCheckpoint::from_json(&original, LINEAGE).is_ok());
    let mut missing = original.clone();
    let key = serde_json::json!(wrapper_key(id).key);
    let rows = missing["points"].as_array_mut().unwrap();
    let count = rows.len();
    rows.retain(|row| row[0][0] != 3 || row[0][1] != key);
    assert_eq!(rows.len() + 1, count);
    assert_eq!(
        LogicalCheckpoint::from_json(&missing, LINEAGE)
            .err()
            .expect("expected corrupt transfer")
            .kind,
        StoreErrorKind::Corrupt
    );

    let mut relabeled = original;
    relabeled["head"]["formatVersion"] = "56".into();
    for entry in relabeled["history"].as_array_mut().unwrap() {
        entry["head"]["formatVersion"] = "56".into();
    }
    let error = LogicalCheckpoint::from_json(&relabeled, LINEAGE)
        .err()
        .expect("expected corrupt transfer");
    assert_eq!(error.kind, StoreErrorKind::Corrupt);
    assert!(error.diagnostic.contains("BigInt wrapper"), "{error}");
}
