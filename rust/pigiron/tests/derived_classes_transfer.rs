#![forbid(unsafe_code)]
#![cfg(feature = "browser-cli")]

use pigiron::{
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    store::{
        transfer::LogicalCheckpoint, MemoryStore, NextHead, Publication, Space, Store,
        StoreErrorKind, StoreGroup,
    },
    vm::{
        create_derived_classes_compartment, initialize_consumer_for_profile, open_consumer,
        run_delivery, DeliveryProgress, Endowment, Lineage,
    },
};
use serde_json::{json, Value};

const PROFILE: ScriptProfile = ScriptProfile::DerivedClasses;
const LINEAGE: Lineage = Lineage::new([34; 32]);
const BINDING: &[u8] = b"script-derived-binding/";
const ARROW: &[u8] = b"script-derived-arrow/";
const HERITAGE: &[u8] = b"script-derived-heritage/";
const OWNER: &[u8] = b"script-derived-heritage-owner/";
const SEED: &str = "
    let saved, bind, read, release, parked;
    class Base { constructor(x) { this.x = x; } }
    class Child extends Base {
        constructor(init) {
            read = () => this;
            bind = n => super(n);
            if (init) super(init);
            return {};
        }
    }
    new Child(17);
    saved = read;
    new Child(0);
    const gate = new Promise(r => { release = r; });
    (async function () { class Parked extends (await gate, Base) {} parked = Parked; })();
";
const RESUME: &str = "
    let failed = false;
    try { read(); } catch (err) { failed = err instanceof ReferenceError; }
    const found = bind(41);
    release();
    out(new Uint8Array([failed, found === read(), read().x, saved().x]));
";
const VERIFY: &str = "out(new Uint8Array([new parked(19).x, read().x, saved().x]));";

fn publish(group: impl StoreGroup, rev: &str) {
    let format_version = group.checkpoint_format().into();
    let r = group.commit(
        NextHead {
            revision: rev.into(),
            format_version,
            consumer: vec![],
        },
        &[],
    );
    assert!(matches!(r, Publication::Committed(_)), "{r:?}");
}

fn execute(group: &mut impl StoreGroup, source: &str) {
    let r = run_delivery(group, 1, source, 200_000).unwrap();
    assert!(matches!(r, DeliveryProgress::Quiescent { .. }), "{r:?}");
}

fn image(consumer: bool, lineage: &str) -> Value {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    if consumer {
        initialize_consumer_for_profile(&mut group, LINEAGE, PROFILE).unwrap();
    }
    create_derived_classes_compartment(
        &mut group,
        1,
        &[Endowment {
            name: "out".into(),
            tag: 34,
        }],
    )
    .unwrap();
    for s in [SEED, RESUME, VERIFY] {
        install_for_profile(
            &mut group,
            1,
            &compile_artifact_for_profile(s, PROFILE).unwrap(),
            PROFILE,
        )
        .unwrap();
    }
    execute(&mut group, SEED);
    publish(group, "seed");
    store.export_checkpoint(lineage).unwrap().to_json()
}

fn bytes(v: &Value) -> Vec<u8> {
    serde_json::from_value(v.clone()).unwrap()
}

fn rows_with(image: &Value, prefix: &[u8]) -> Vec<usize> {
    image["points"]
        .as_array()
        .unwrap()
        .iter()
        .enumerate()
        .filter(|(_, row)| bytes(&row[0][1]).starts_with(prefix))
        .map(|(index, _)| index)
        .collect()
}

fn reject(image: Value, lineage: &str, reason: &str) {
    let e = LogicalCheckpoint::from_json(&image, lineage)
        .err()
        .unwrap_or_else(|| panic!("accepted {reason}"));
    assert_eq!(e.kind, StoreErrorKind::Corrupt, "{reason}: {e}");
}

#[test]
fn two_constructor_activations_and_unfinished_heritage_survive_transfer() {
    let lineage = "22".repeat(32);
    for consumer in [false, true] {
        let wire = image(consumer, &lineage);
        let store =
            MemoryStore::from_checkpoint(LogicalCheckpoint::from_json(&wire, &lineage).unwrap());
        assert_eq!(store.export_checkpoint(&lineage).unwrap().to_json(), wire);
        for (source, rev, expected) in [
            (RESUME, "resume", &[1, 1, 41, 17][..]),
            (VERIFY, "verify", &[19, 41, 17][..]),
        ] {
            let head = store.snapshot().unwrap().unwrap();
            let mut group = if consumer {
                open_consumer(&store, &head, LINEAGE).unwrap()
            } else {
                store.begin(Some(&head.revision)).unwrap()
            };
            execute(&mut group, source);
            publish(group, rev);
            let head = store.snapshot().unwrap().unwrap();
            let batch = store.batch(&head, rev).unwrap().unwrap();
            assert_eq!(batch.len(), 1);
            assert_eq!(batch[0].payload, expected);
        }
    }
}

#[test]
fn derived_transfer_checks_both_owners_and_rejects_another_activation_of_the_same_constructor() {
    let lineage = "22".repeat(32);
    for consumer in [false, true] {
        let wire = image(consumer, &lineage);
        LogicalCheckpoint::from_json(&wire, &lineage).unwrap();
        let bindings = rows_with(&wire, BINDING);
        let arrows = rows_with(&wire, ARROW);
        assert_eq!(bindings.len(), 2);
        assert_eq!(arrows.len(), 4);
        let first = arrows[0];
        let scope = &wire["points"][first][1];
        let other = arrows
            .iter()
            .find(|i| wire["points"][**i][1] != *scope)
            .unwrap();
        let mut swapped = wire.clone();
        swapped["points"][first][1] = wire["points"][*other][1].clone();
        reject(
            swapped,
            &lineage,
            "another activation of the same constructor",
        );

        for prefix in [BINDING, ARROW, HERITAGE, OWNER] {
            let index = rows_with(&wire, prefix)[0];
            let mut missing = wire.clone();
            missing["points"].as_array_mut().unwrap().remove(index);
            reject(missing, &lineage, "missing point");
            let mut wrong_space = wire.clone();
            wrong_space["points"][index][0][0] = json!(Space::Heap as u8);
            reject(wrong_space, &lineage, "wrong namespace");
            let mut damaged = wire.clone();
            damaged["points"][index][1]
                .as_array_mut()
                .unwrap()
                .push(json!(0));
            reject(damaged, &lineage, "noncanonical record");
        }
        let mut retagged = wire.clone();
        let scope_key = [&[1u8][..], bytes(scope).as_slice()].concat();
        let row = retagged["points"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|row| row[0][0] == json!(Space::Heap as u8) && bytes(&row[0][1]) == scope_key)
            .unwrap();
        assert_eq!(row[1], json!([0x1c]));
        row[1] = json!([0x1b]);
        reject(
            retagged,
            &lineage,
            "receiver binding on Promise combinator metadata",
        );
    }
}
