//! Logical checkpoint validation for native Promise combinator functions.
#![cfg(feature = "browser-cli")]
#![forbid(unsafe_code)]

use pigiron::{
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    store::{
        transfer::LogicalCheckpoint, Change, MemoryStore, NextHead, PointKey, Publication, Space,
        Store, StoreErrorKind, StoreGroup,
    },
    vm::{create_promise_combinators_compartment, run_delivery, DeliveryProgress, Endowment},
};
use serde_json::{json, Value};

const PROFILE: ScriptProfile = ScriptProfile::PromiseCombinators;
const LINEAGE: &str = "promise-combinator-transfer";
const BUDGET: u64 = 200_000;
const AGGREGATE: &[u8] = b"script-promise-combinator/";
const ELEMENT: &[u8] = b"script-promise-combinator-element/";
const SLOT: &[u8] = b"script-promise-combinator-slot/";

const SETUP: &str = r#"
    var payload = {}, result, duplicate, finish;
    function C(executor) {
        executor(function (v) { result = v; }, function () {});
    }
    C.resolve = function (i) {
        return { then: function (yes, no) {
            if (i === 0) {
                yes(payload);
                duplicate = no;
            } else {
                finish = no;
            }
        }};
    };
    Promise.allSettled.call(C, [0, 1]);
"#;
const FINISH: &str = r#"
    finish();
    var snap = result[0];
    snap.self = snap;
    Object.freeze(result);
    out(new Uint8Array([result.length === 2 && snap.value === payload
        && result[1].status === 'rejected' && result[1].reason === undefined
        && snap.self === snap && duplicate({}) === undefined ? 1 : 0]));
"#;
const DUPLICATE: &str = r#"
    out(new Uint8Array([duplicate({}) === undefined ? 2 : 0]));
"#;

fn install(group: &mut impl StoreGroup, source: &str) {
    let artifact = compile_artifact_for_profile(source, PROFILE).unwrap();
    install_for_profile(group, 1, &artifact, PROFILE).unwrap();
}

fn execute(group: &mut impl StoreGroup, source: &str) {
    assert!(matches!(
        run_delivery(group, 1, source, BUDGET).unwrap(),
        DeliveryProgress::Quiescent { .. }
    ));
}

fn publish(group: impl StoreGroup, revision: &str) {
    let format_version = group.checkpoint_format().to_owned();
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

fn fixture() -> Value {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_promise_combinators_compartment(
        &mut group,
        1,
        &[Endowment {
            name: "out".into(),
            tag: 29,
        }],
    )
    .unwrap();
    for source in [SETUP, FINISH, DUPLICATE] {
        install(&mut group, source);
    }
    execute(&mut group, SETUP);
    publish(group, "pending");
    store.export_checkpoint(LINEAGE).unwrap().to_json()
}

fn key(row: &Value) -> Vec<u8> {
    serde_json::from_value(row[0][1].clone()).unwrap()
}

fn record(row: &Value) -> Vec<u8> {
    serde_json::from_value(row[1].clone()).unwrap()
}

fn point(image: &Value, prefix: &[u8]) -> usize {
    image["points"]
        .as_array()
        .unwrap()
        .iter()
        .position(|row| key(row).starts_with(prefix))
        .unwrap()
}

fn restored(image: &Value) -> MemoryStore {
    let checkpoint = LogicalCheckpoint::from_json(image, LINEAGE).unwrap();
    assert_eq!(checkpoint.to_json(), *image);
    MemoryStore::from_checkpoint(checkpoint)
}

fn assert_output(store: &MemoryStore, revision: &str, expected: u8) {
    let snapshot = store.snapshot().unwrap().unwrap();
    let output = store.batch(&snapshot, revision).unwrap().unwrap();
    assert_eq!(output.len(), 1);
    assert_eq!(output[0].tag, 29);
    assert_eq!(output[0].payload, [expected]);
}

#[test]
fn transfer_resumes_saved_elements_and_keeps_completed_snapshot_identity() {
    let image = fixture();
    let aggregate = record(&image["points"][point(&image, AGGREGATE)]);
    assert_eq!(aggregate.len(), 46);
    assert_eq!(&aggregate[33..], &[0, 0, 0, 2, 0, 0, 0, 2, 0, 0, 0, 1, 1]);
    let slots = image["points"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|row| key(row).starts_with(SLOT))
        .map(record)
        .collect::<Vec<_>>();
    assert_eq!(slots.len(), 2);
    assert_ne!(&slots[0][16..], &[0; 8]);
    assert_eq!(&slots[1][16..], &[0; 8]);

    let store = restored(&image);
    let mut group = store.begin(Some("pending")).unwrap();
    execute(&mut group, FINISH);
    publish(group, "finished");
    assert_output(&store, "finished", 1);

    let complete = store.export_checkpoint(LINEAGE).unwrap().to_json();
    let store = restored(&complete);
    let mut group = store.begin(Some("finished")).unwrap();
    execute(&mut group, DUPLICATE);
    publish(group, "duplicate");
    assert_output(&store, "duplicate", 2);
}

#[test]
fn transfer_rejects_corrupt_points_and_cannot_import_an_enumerating_phase() {
    let image = fixture();
    let aggregate = point(&image, AGGREGATE);
    let element = point(&image, ELEMENT);
    let slot = point(&image, SLOT);
    let metadata = image["points"]
        .as_array()
        .unwrap()
        .iter()
        .position(|row| row[0][0] == 1 && key(row).first() == Some(&1) && row[1] == json!([0x1b]))
        .unwrap();

    let rejected = |invalid: &Value| {
        assert_eq!(
            LogicalCheckpoint::from_json(invalid, LINEAGE)
                .err()
                .expect("corruption accepted")
                .kind,
            StoreErrorKind::Corrupt
        );
    };
    for (point, offset, byte) in [
        (metadata, 0, 4),
        (aggregate, 0, 2),
        (aggregate, 8, 88),
        (aggregate, 16, 0xff),
        (aggregate, 24, 0xff),
        (aggregate, 44, 2),
        (aggregate, 45, 0),
        (element, 0, 2),
        (element, 8, 88),
        (element, 20, 3),
        (slot, 7, 0xff),
        (slot, 23, 0xff),
    ] {
        let mut invalid = image.clone();
        invalid["points"][point][1][offset] = json!(byte);
        rejected(&invalid);
    }
    for point in [metadata, aggregate, element, slot] {
        let mut invalid = image.clone();
        invalid["points"].as_array_mut().unwrap().remove(point);
        rejected(&invalid);
        let mut invalid = image.clone();
        invalid["points"][point][1]
            .as_array_mut()
            .unwrap()
            .push(json!(0));
        rejected(&invalid);
    }
}

#[test]
fn duplicate_gate_does_not_read_the_filled_value_but_materialization_validates_it() {
    let image = fixture();
    let row = &image["points"][point(&image, SLOT)];
    let point = PointKey {
        space: Space::Execution,
        key: key(row),
    };
    let mut slot = record(row);
    slot[16..].fill(0xff);
    let store = restored(&image);
    let mut group = store.begin(Some("pending")).unwrap();
    group.stage_group(&[Change::Put(point, slot)]).unwrap();
    execute(&mut group, DUPLICATE);
    assert_eq!(
        run_delivery(&mut group, 1, FINISH, BUDGET)
            .unwrap_err()
            .kind,
        StoreErrorKind::Corrupt
    );
    assert_eq!(store.snapshot().unwrap().unwrap().revision, "pending");
}
