//! Logical transfer validates source-generator state before any guest resume.
#![cfg(feature = "browser-cli")]
#![forbid(unsafe_code)]

use pigiron::{
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    store::{
        transfer::LogicalCheckpoint, MemoryStore, NextHead, Publication, Store, StoreErrorKind,
        StoreGroup,
    },
    vm::{create_generators_compartment, run_delivery, DeliveryProgress, Endowment},
};
use serde_json::{json, Value};

const LINEAGE: &str = "generator-transfer";
const BUDGET: u64 = 100_000;

fn fixture(source: &str, resume: Option<&str>) -> Value {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    let profile = ScriptProfile::Generators;
    create_generators_compartment(
        &mut group,
        1,
        &[Endowment {
            name: "emit".into(),
            tag: 16,
        }],
    )
    .unwrap();
    for script in std::iter::once(source).chain(resume) {
        let artifact = compile_artifact_for_profile(script, profile).unwrap();
        install_for_profile(&mut group, 1, &artifact, profile).unwrap();
    }
    assert!(matches!(
        run_delivery(&mut group, 1, source, BUDGET).unwrap(),
        DeliveryProgress::Quiescent { .. }
    ));
    publish(group, "saved");
    store.export_checkpoint(LINEAGE).unwrap().to_json()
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

fn key(row: &Value) -> Vec<u8> {
    serde_json::from_value(row[0][1].clone()).unwrap()
}

fn point(image: &Value, prefix: &[u8]) -> usize {
    image["points"]
        .as_array()
        .unwrap()
        .iter()
        .position(|row| key(row).starts_with(prefix))
        .unwrap()
}

fn rejected(image: &Value, reason: &str) {
    let error = LogicalCheckpoint::from_json(image, LINEAGE)
        .err()
        .unwrap_or_else(|| panic!("transfer accepted {reason}"));
    assert_eq!(error.kind, StoreErrorKind::Corrupt, "{reason}");
}

#[test]
fn transferred_generators_preserve_their_suspension_and_complete_without_frame_points() {
    let resume = "emit(new Uint8Array([saved.next(2).value.answer]));";
    let image = fixture(
        "function* generate() { return { ['answer']: yield 1 }; }
         var saved = generate(); saved.next();",
        Some(resume),
    );
    let restored = LogicalCheckpoint::from_json(&image, LINEAGE).unwrap();
    assert_eq!(restored.to_json(), image);
    point(&image, b"script-generator-object-literal/");
    let store = MemoryStore::from_checkpoint(restored);
    let mut group = store.begin(Some("saved")).unwrap();
    assert!(matches!(
        run_delivery(&mut group, 1, resume, BUDGET).unwrap(),
        DeliveryProgress::Quiescent { .. }
    ));
    publish(group, "complete");
    let snapshot = store.snapshot().unwrap().unwrap();
    let output = store.batch(&snapshot, "complete").unwrap().unwrap();
    assert_eq!(output.len(), 1);
    assert_eq!(output[0].payload, [2]);
    let completed = store.export_checkpoint(LINEAGE).unwrap().to_json();
    assert!(!completed["points"]
        .as_array()
        .unwrap()
        .iter()
        .any(|row| key(row).starts_with(b"script-generator-")));
    assert!(completed["points"]
        .as_array()
        .unwrap()
        .iter()
        .any(|row| row[0][0] == 1 && key(row).first() == Some(&1) && row[1] == json!([0x1a, 2])));
    LogicalCheckpoint::from_json(&completed, LINEAGE).unwrap();
}

#[test]
fn enrolled_consumer_transfers_and_resumes_a_suspended_generator() {
    use pigiron::vm::{initialize_consumer_for_profile, open_consumer, Lineage};

    let enrolled = Lineage::new([0x42; 32]);
    let lineage = "42".repeat(32);
    let setup = "function* generate() { yield 1; return 9; }
                 var saved = generate(); saved.next();";
    let resume = "emit(new Uint8Array([saved.next().value]));";
    let profile = ScriptProfile::Generators;
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    initialize_consumer_for_profile(&mut group, enrolled, profile).unwrap();
    create_generators_compartment(
        &mut group,
        1,
        &[Endowment {
            name: "emit".into(),
            tag: 16,
        }],
    )
    .unwrap();
    for source in [setup, resume] {
        let artifact = compile_artifact_for_profile(source, profile).unwrap();
        install_for_profile(&mut group, 1, &artifact, profile).unwrap();
    }
    assert!(matches!(
        run_delivery(&mut group, 1, setup, BUDGET).unwrap(),
        DeliveryProgress::Quiescent { .. }
    ));
    publish(group, "saved");

    let image = store.export_checkpoint(&lineage).unwrap().to_json();
    let restored =
        MemoryStore::from_checkpoint(LogicalCheckpoint::from_json(&image, &lineage).unwrap());
    let mut wrong = image;
    let other = "43".repeat(32);
    wrong["lineage"] = json!(other);
    assert_eq!(
        LogicalCheckpoint::from_json(&wrong, &other)
            .err()
            .unwrap()
            .kind,
        StoreErrorKind::Conflict
    );

    let finish = |store: &MemoryStore| {
        let head = store.snapshot().unwrap().unwrap();
        let mut group = open_consumer(store, &head, enrolled).unwrap();
        let progress = run_delivery(&mut group, 1, resume, BUDGET).unwrap();
        assert!(matches!(progress, DeliveryProgress::Quiescent { .. }));
        publish(group, "finished");
        let finished = store.snapshot().unwrap().unwrap();
        assert_eq!(
            store.batch(&finished, "finished").unwrap().unwrap()[0].payload,
            [9]
        );
        (
            progress,
            store.export_checkpoint(&lineage).unwrap().to_json(),
        )
    };
    assert_eq!(finish(&store), finish(&restored));
}

#[test]
fn transfer_rejects_surplus_points_and_damaged_frames() {
    let image = fixture(
        "function* generate() { yield* [1, 2]; }
         var saved = generate(); saved.next();",
        None,
    );
    LogicalCheckpoint::from_json(&image, LINEAGE).unwrap();
    let frame = point(&image, b"script-generator-frame/");
    let delegate = point(&image, b"script-generator-delegate/");
    for (column, value) in [
        (32, 0xff), // Function index.
        (36, 0xff), // Suspension offset.
        (40, 0xff), // Callee closure.
        (48, 0xff), // Home compartment.
        (56, 0xff), // Authorized global.
        (68, 0xff), // Value count.
    ] {
        let mut invalid = image.clone();
        invalid["points"][frame][1][column] = json!(value);
        rejected(&invalid, "damaged generator frame header");
    }
    let mut invalid = image.clone();
    invalid["points"][delegate][1][3] = json!(0);
    rejected(&invalid, "invalid delegated iterator length");
    let mut invalid = image.clone();
    invalid["points"].as_array_mut().unwrap().remove(delegate);
    rejected(&invalid, "missing delegated iterator");

    let mut invalid = image.clone();
    let frame_key = key(&image["points"][frame]);
    let orphan = [
        b"script-generator-value/".as_slice(),
        frame_key.strip_prefix(b"script-generator-frame/").unwrap(),
        &u32::MAX.to_be_bytes(),
    ]
    .concat();
    invalid["points"]
        .as_array_mut()
        .unwrap()
        .push(json!([[3, orphan], [0]]));
    rejected(&invalid, "surplus generator value slot");

    let mut invalid = image.clone();
    let grant = point(&image, b"admit:");
    invalid["points"].as_array_mut().unwrap().remove(grant);
    rejected(&invalid, "missing home artifact admission");
}

#[test]
fn transfer_checks_generator_method_home_and_literal_owner_domain() {
    let image = fixture(
        "var saved = ({ *m() { return { ['answer']: yield 1 }; } }).m();
         saved.next();",
        None,
    );
    LogicalCheckpoint::from_json(&image, LINEAGE).unwrap();
    let literal = point(&image, b"script-object-literal-owner/");
    let mut invalid = image.clone();
    invalid["points"][literal][1][0] = json!(0);
    rejected(&invalid, "inconsistent literal owner domain");

    let mut invalid = image.clone();
    let home = point(&image, b"script-method-home/");
    invalid["points"].as_array_mut().unwrap().remove(home);
    rejected(&invalid, "missing immutable generator method home");
}

#[test]
fn transfer_rejects_orphan_frames_and_delegates_on_other_suspensions() {
    let image = fixture(
        "function* generate() { yield 1; } var saved = generate();",
        None,
    );
    LogicalCheckpoint::from_json(&image, LINEAGE).unwrap();
    let rows = image["points"].as_array().unwrap();
    let object = rows
        .iter()
        .position(|row| {
            row[0][0] == 1 && key(row).first() == Some(&1) && row[1] == json!([0x1a, 0])
        })
        .unwrap();
    let id = key(&rows[object])[1..].to_vec();
    let frame = point(&image, b"script-generator-frame/");
    let prototype = rows
        .iter()
        .position(|row| row[0][0] == 1 && key(row) == [vec![7], id.clone()].concat())
        .unwrap();
    for (index, reason) in [
        (object, "frame without a generator object"),
        (frame, "generator object without a frame"),
        (prototype, "generator without an explicit prototype"),
    ] {
        let mut invalid = image.clone();
        invalid["points"].as_array_mut().unwrap().remove(index);
        rejected(&invalid, reason);
    }
    for status in [1, 2, 3] {
        let mut invalid = image.clone();
        invalid["points"][object][1][1] = json!(status);
        rejected(&invalid, "generator status without corresponding frame");
    }
    let mut invalid = image.clone();
    let delegate = [b"script-generator-delegate/".as_slice(), &id].concat();
    invalid["points"]
        .as_array_mut()
        .unwrap()
        .push(json!([[3, delegate], [0]]));
    rejected(&invalid, "delegate on suspended-start generator");

    let mut predecessor = image.clone();
    predecessor["head"]["formatVersion"] = json!("27");
    predecessor["history"][0]["head"]["formatVersion"] = json!("27");
    predecessor["points"] = json!([image["points"][object]]);
    rejected(&predecessor, "source generator object brand in predecessor");
    predecessor["points"] = json!([image["points"][frame]]);
    rejected(&predecessor, "source generator frame in predecessor");
}

#[test]
fn transfer_checks_private_spread_and_for_in_owners() {
    let image = fixture(
        "function* generate() {
            for (const key in {a: 1, b: 2}) {
                yield [(key), ...(yield [])];
            }
         } var saved = generate(); saved.next();",
        None,
    );
    LogicalCheckpoint::from_json(&image, LINEAGE).unwrap();
    for (prefix, tag_index) in [
        (b"script-spread-builder/".as_slice(), 5),
        (b"script-for-in-cursor/".as_slice(), 4),
    ] {
        let owner = point(&image, prefix);
        let mut invalid = image.clone();
        assert_eq!(invalid["points"][owner][1][tag_index], json!(2));
        invalid["points"][owner][1][tag_index] = json!(1);
        rejected(&invalid, "private owner in the async domain");
    }
}
