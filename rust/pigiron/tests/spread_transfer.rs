//! Portable image validation of private builders held across a guest await.
#![cfg(feature = "browser-cli")]

use pigiron::{
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    store::{
        transfer::LogicalCheckpoint, MemoryStore, NextHead, Publication, Store, StoreErrorKind,
        StoreGroup,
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
    let format_version = group.checkpoint_format().to_owned();
    assert!(matches!(
        group.commit(
            NextHead {
                revision: rev.into(),
                format_version,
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

#[test]
fn logical_reopen_matches_literal_operands_to_their_private_owners() {
    use pigiron::vm::create_object_rest_spread_compartment;
    let profile = ScriptProfile::ObjectRestSpread;
    let setup = "
        let release;
        let gate = new Promise(function(r) { release = r; });
        let n = 0;
        let source = {x: 4};
        Object.defineProperty(source, 'seen', {enumerable: true, get: function() { n++; return 12; }});
        async function work() {
            let o = {...source, inner: {...source, value: [...[1], await gate]}};
            emit(new Uint8Array([o.seen, o.inner.x, o.inner.value[1], n]));
        }
        work();
    ";
    let settle = "source.x = 70; release(8);";
    let warm = MemoryStore::new();
    let mut group = warm.begin(None).unwrap();
    create_object_rest_spread_compartment(
        &mut group,
        1,
        &[Endowment {
            name: "emit".into(),
            tag: 15,
        }],
    )
    .unwrap();
    create_object_rest_spread_compartment(&mut group, 2, &[]).unwrap();
    for src in [setup, settle] {
        let artifact = compile_artifact_for_profile(src, profile).unwrap();
        install_for_profile(&mut group, 1, &artifact, profile).unwrap();
    }
    publish(group, setup, "pending");
    let image = warm.export_checkpoint("spread").unwrap().to_json();
    let imported = LogicalCheckpoint::from_json(&image, "spread").unwrap();
    let cold = MemoryStore::from_checkpoint(imported);
    let mut costs = vec![];
    for store in [&warm, &cold] {
        costs.push(publish(
            store.begin(Some("pending")).unwrap(),
            settle,
            "done",
        ));
        let head = store.snapshot().unwrap().unwrap();
        let batch = store.batch(&head, "done").unwrap().unwrap();
        assert_eq!(batch.len(), 1);
        assert_eq!(
            (batch[0].tag, batch[0].payload.as_slice()),
            (15, [12, 4, 8, 2].as_slice())
        );
        let finished = store.export_checkpoint("spread").unwrap().to_json();
        assert!(!finished["points"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| key(r).starts_with(b"script-object-literal-owner/")
                || key(r).starts_with(b"script-async-object-literal/")));
        LogicalCheckpoint::from_json(&finished, "spread").unwrap();
    }
    assert_eq!(costs[0], costs[1]);

    let points = image["points"].as_array().unwrap();
    let slots: Vec<_> = points
        .iter()
        .filter(|r| key(r).starts_with(b"script-async-object-literal/"))
        .collect();
    assert_eq!(slots.len(), 2);
    let slot = slots[0];
    let slot_key = key(slot);
    let role = data(slot);
    let foreign_global = [b"script-global/".as_slice(), &2_u64.to_be_bytes()].concat();
    let global = data(points.iter().find(|r| key(r) == foreign_global).unwrap());
    assert_ne!(global, role[8..]);
    let ordinal = u32::from_be_bytes(role[4..8].try_into().unwrap());
    let frame = &slot_key[b"script-async-object-literal/".len()..slot_key.len() - 4];
    let operand = [
        b"script-async-value/".as_slice(),
        frame,
        &(ordinal + 2).to_be_bytes(),
    ]
    .concat();
    let owner = [b"script-object-literal-owner/".as_slice(), &role[8..]].concat();
    for (k, replacement) in [
        (operand, [vec![6], global.clone()].concat()),
        (slot_key.clone(), [role[..8].to_vec(), global].concat()),
        (owner.clone(), [frame, &1u32.to_be_bytes()].concat()),
    ] {
        damaged(&image, |rows| {
            rows.iter_mut().find(|r| key(r) == k).unwrap()[1] = json!(replacement)
        });
    }
    damaged(&image, |rows| rows.retain(|r| key(r) != owner));
    damaged(&image, |rows| {
        let orphan_key = [
            b"script-object-literal-owner/".as_slice(),
            &u64::MAX.to_be_bytes(),
        ]
        .concat();
        let backlink = [frame, &0u32.to_be_bytes()].concat();
        rows.push(json!([[3, orphan_key], backlink]));
    });
    damaged(&image, |rows| {
        let nonextensible = [&[9][..], &role[8..]].concat();
        rows.push(json!([[1, nonextensible], [1]]));
    });

    let head = json!({"revision":"r","formatVersion":"14","frontier":"0","consumer":[]});
    let previous = json!({"lineage":"spread","head":head,"history":[{"head":head,"parent":null}],"points":[],"batches":[]});
    damaged(&previous, |rows| rows.push((*slot).clone()));
    let back = points.iter().find(|r| key(r) == owner).unwrap();
    damaged(&previous, |rows| rows.push(back.clone()));
    let frame_record = points
        .iter()
        .find(|r| key(r).starts_with(b"script-async-frame/"))
        .unwrap();
    assert_eq!(data(frame_record).len(), 129);
    damaged(&previous, |rows| rows.push(frame_record.clone()));
}
