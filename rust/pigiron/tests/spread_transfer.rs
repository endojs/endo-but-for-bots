//! Portable image validation of private builders held across a guest await.
#![cfg(feature = "browser-cli")]

use pigiron::{
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    store::{
        transfer::LogicalCheckpoint, MemoryStore, NextHead, Publication, Store, StoreErrorKind,
        StoreGroup, SPREAD_FORMAT,
    },
    vm::{create_spread_compartment, run_delivery, DeliveryProgress, Endowment},
};
use serde_json::{json, Value};

const SETUP: &str = "
    let release;
    const pending = new Promise(function(r) { release = r; });
    function total(x, y) { emit(new Uint8Array([x + y])); }
    async function task() { total(...[4], [...[9], await pending][1]); }
    task();
";
const SETTLE: &str = "release(6);";

fn publish(mut group: impl StoreGroup, source: &str, rev: &str) -> u64 {
    let DeliveryProgress::Quiescent { fuel } = run_delivery(&mut group, 1, source, 10_000).unwrap()
    else {
        panic!("fixture failed to quiesce")
    };
    assert!(matches!(
        group.commit(
            NextHead {
                revision: rev.into(),
                format_version: SPREAD_FORMAT.into(),
                consumer: vec![]
            },
            &[]
        ),
        Publication::Committed(_)
    ));
    fuel.consumed
}

fn seed() -> MemoryStore {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_spread_compartment(
        &mut group,
        1,
        &[Endowment {
            name: "emit".into(),
            tag: 14,
        }],
    )
    .unwrap();
    for source in [SETUP, SETTLE] {
        let artifact = compile_artifact_for_profile(source, ScriptProfile::IterableSpread).unwrap();
        install_for_profile(&mut group, 1, &artifact, ScriptProfile::IterableSpread).unwrap();
    }
    publish(group, SETUP, "pending");
    store
}

fn records(image: &mut Value) -> &mut Vec<Value> {
    image["points"].as_array_mut().unwrap()
}
fn key(point: &Value) -> Vec<u8> {
    serde_json::from_value(point[0][1].clone()).unwrap()
}
fn data(point: &Value) -> Vec<u8> {
    serde_json::from_value(point[1].clone()).unwrap()
}
fn damaged(image: &Value, mutate: impl FnOnce(&mut Vec<Value>)) {
    let mut copy = image.clone();
    mutate(records(&mut copy));
    let error = LogicalCheckpoint::from_json(&copy, "spread")
        .err()
        .expect("invalid spread image accepted");
    assert_eq!(error.kind, StoreErrorKind::Corrupt, "{error:?}");
}

#[test]
fn logical_reopen_preserves_nested_spread_and_rejects_broken_ownership() {
    let warm = seed();
    let image = warm.export_checkpoint("spread").unwrap().to_json();
    let imported = LogicalCheckpoint::from_json(&image, "spread").unwrap();
    assert_eq!(imported.to_json(), image);
    let cold = MemoryStore::from_checkpoint(imported);
    let mut costs = vec![];
    for store in [&warm, &cold] {
        costs.push(publish(
            store.begin(Some("pending")).unwrap(),
            SETTLE,
            "done",
        ));
        let head = store.snapshot().unwrap().unwrap();
        let batch = store.batch(&head, "done").unwrap().unwrap();
        assert_eq!(batch.len(), 1);
        assert_eq!(
            (batch[0].tag, batch[0].payload.as_slice()),
            (14, [10].as_slice())
        );
        let finished = store.export_checkpoint("spread").unwrap().to_json();
        assert_eq!(
            LogicalCheckpoint::from_json(&finished, "spread")
                .unwrap()
                .to_json(),
            finished
        );
        assert!(!finished["points"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| key(r).starts_with(b"script-spread-")));
    }
    assert_eq!(costs[0], costs[1]);

    for bad in [
        vec![],
        vec![0; 8],
        1u64.to_be_bytes().to_vec(),
        vec![255; 9],
    ] {
        damaged(&image, |rows| {
            let counter = rows
                .iter()
                .position(|r| key(r) == b"script-spread")
                .unwrap();
            if bad.is_empty() {
                rows.remove(counter);
            } else {
                rows[counter][1] = json!(bad);
            }
        });
    }
    damaged(&image, |rows| {
        let slots: Vec<_> = rows
            .iter()
            .enumerate()
            .filter_map(|(i, r)| key(r).starts_with(b"script-async-spread/").then_some(i))
            .collect();
        assert_eq!(slots.len(), 2);
        let mut second = data(&rows[slots[1]]);
        second[4..].copy_from_slice(&data(&rows[slots[0]])[4..]);
        rows[slots[1]][1] = json!(second);
    });
    for (offset, value) in [(5, 0), (17, 5), (29, 5)] {
        damaged(&image, |rows| {
            let header = rows
                .iter_mut()
                .find(|r| key(r).starts_with(b"script-spread-builder/"))
                .unwrap();
            let mut bytes = data(header);
            bytes[offset] = value;
            header[1] = json!(bytes);
        });
    }
    damaged(&image, |rows| {
        let mut extra = rows
            .iter()
            .find(|r| key(r).starts_with(b"script-spread-entry/"))
            .unwrap()
            .clone();
        let mut k = key(&extra);
        *k.last_mut().unwrap() = 90;
        extra[0][1] = json!(k);
        rows.push(extra);
    });
    damaged(&image, |rows| {
        let frame = rows
            .iter_mut()
            .find(|r| key(r).starts_with(b"script-async-frame/"))
            .unwrap();
        let mut bytes = data(frame);
        // A well-formed different reaction index cannot own this frame.
        bytes[88] ^= 1;
        frame[1] = json!(bytes);
    });
}

#[test]
fn empty_predecessor_image_rejects_spread_watermark() {
    let head = json!({"revision":"r","formatVersion":"13","frontier":"0","consumer":[]});
    let image = json!({"lineage":"spread","head":head,"history":[{"head":head,"parent":null}],"points":[],"batches":[]});
    LogicalCheckpoint::from_json(&image, "spread").unwrap();
    damaged(&image, |rows| {
        rows.push(json!([[4, b"script-spread".to_vec()], 1u64.to_be_bytes()]))
    });
}
