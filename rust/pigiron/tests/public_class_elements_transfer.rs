//! Native logical checkpoint validation for dynamic class fields and synthetic arrows.
#![cfg(feature = "browser-cli")]

use pigiron::{
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    store::{
        transfer::LogicalCheckpoint, MemoryStore, NextHead, Publication, Store, StoreErrorKind,
        StoreGroup,
    },
    vm::{
        create_public_class_elements_compartment, initialize_consumer_for_profile, run_delivery,
        DeliveryProgress, Endowment, Lineage,
    },
};
use serde_json::{json, Value};

const PROFILE: ScriptProfile = ScriptProfile::PublicClassElements;
const FIELD: &[u8] = b"script-class-field-key/";
const ARROW: &[u8] = b"script-class-element-arrow/";
const PARK: &str = "
    var sym = Symbol('instance'), held, other, build;
    class Parent { get name() { return this.value; } static get nameOf() { return this.value; } }
    function make() {
        return class extends Parent {
            [sym] = 5;
            value = 11;
            read = () => super.name;
            static value = 6;
            static getName = () => super.nameOf;
        };
    }
    held = new (make())(); other = new (make())();
    function* form() {
        return class {
            m() {}
            [sym] = 4;
            static ['kept'] = 9;
            [yield 2] = 12;
        };
    }
    build = form(); build.next();
";
const RESUME: &str = "
    const C = build.next('late').value;
    const subject = new C();
    if (subject[sym] !== 4 || subject.late !== 12 || C.kept !== 9 ||
        held.read() !== 11 || other.read() !== 11 ||
        held.constructor.getName() !== 6) throw 7;
    out(new Uint8Array([74]));
";

fn seed(retained: bool) -> (String, Value) {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    if retained {
        initialize_consumer_for_profile(&mut group, Lineage::new([37; 32]), PROFILE).unwrap();
    }
    create_public_class_elements_compartment(
        &mut group,
        1,
        &[Endowment {
            name: "out".into(),
            tag: 37,
        }],
    )
    .unwrap();
    for source in [PARK, RESUME] {
        let program = compile_artifact_for_profile(source, PROFILE).unwrap();
        install_for_profile(&mut group, 1, &program, PROFILE).unwrap();
    }
    assert!(matches!(
        run_delivery(&mut group, 1, PARK, 1_000_000).unwrap(),
        DeliveryProgress::Quiescent { .. }
    ));
    let format = group.checkpoint_format().to_owned();
    assert!(matches!(
        group.commit(
            NextHead {
                revision: "park".into(),
                format_version: format,
                consumer: vec![]
            },
            &[]
        ),
        Publication::Committed(_)
    ));
    let lineage = if retained {
        "25".repeat(32)
    } else {
        "bare".into()
    };
    let image = store.export_checkpoint(&lineage).unwrap().to_json();
    (lineage, image)
}

fn family(image: &Value, prefix: &[u8]) -> Vec<usize> {
    image["points"]
        .as_array()
        .unwrap()
        .iter()
        .enumerate()
        .filter_map(|(i, point)| {
            let bytes: Vec<u8> = serde_json::from_value(point[0][1].clone()).unwrap();
            bytes.starts_with(prefix).then_some(i)
        })
        .collect()
}

#[test]
fn both_tuples_retain_completed_classes_and_a_suspended_computed_key() {
    for retained in [false, true] {
        let (lineage, image) = seed(retained);
        assert_eq!(family(&image, FIELD).len(), 4);
        assert_eq!(family(&image, ARROW).len(), 4);
        let cp = LogicalCheckpoint::from_json(&image, &lineage).unwrap();
        let restored = MemoryStore::from_checkpoint(cp);
        let head = restored.snapshot().unwrap().unwrap();
        let mut group = if retained {
            pigiron::vm::open_consumer(&restored, &head, Lineage::new([37; 32])).unwrap()
        } else {
            restored.begin(Some(&head.revision)).unwrap()
        };
        let observed = run_delivery(&mut group, 1, RESUME, 1_000_000).unwrap();
        assert!(
            matches!(observed, DeliveryProgress::Quiescent { .. }),
            "{observed:?}"
        );
        let next = NextHead {
            revision: "resumed".into(),
            format_version: head.format_version.clone(),
            consumer: vec![],
        };
        assert!(matches!(group.commit(next, &[]), Publication::Committed(_)));
        let settled = restored.snapshot().unwrap().unwrap();
        let outputs = restored.batch(&settled, "resumed").unwrap().unwrap();
        assert_eq!(outputs.len(), 1);
        assert_eq!(outputs[0].payload, [74]);
        let image = restored.export_checkpoint(&lineage).unwrap().to_json();
        assert_eq!(family(&image, FIELD).len(), 4);
        LogicalCheckpoint::from_json(&image, &lineage).unwrap();
    }
}

#[test]
fn transfer_rejects_missing_stale_and_mismatched_private_class_points() {
    let (lineage, image) = seed(true);
    let fields = family(&image, FIELD);
    let arrows = family(&image, ARROW);
    let reject = |bad: &Value| match LogicalCheckpoint::from_json(bad, &lineage) {
        Err(err) => assert_eq!(err.kind, StoreErrorKind::Corrupt, "{err:?}"),
        Ok(_) => panic!("transfer unexpectedly accepted altered class state"),
    };
    for &index in fields.iter().chain(&arrows) {
        let mut missing = image.clone();
        missing["points"].as_array_mut().unwrap().remove(index);
        reject(&missing);
    }
    for &index in &fields {
        let mut wrong_site = image.clone();
        let key = wrong_site["points"][index][0][1].as_array_mut().unwrap();
        let last = key.len() - 4;
        key[last..].fill(json!(255));
        reject(&wrong_site);
        let mut invalid = image.clone();
        invalid["points"][index][1] = json!([0]);
        reject(&invalid);
    }
    for &index in &arrows {
        let mut other = image.clone();
        let replacement = arrows
            .iter()
            .copied()
            .find(|&i| image["points"][i][1] != image["points"][index][1])
            .unwrap();
        other["points"][index][1] = image["points"][replacement][1].clone();
        reject(&other);
    }
}
