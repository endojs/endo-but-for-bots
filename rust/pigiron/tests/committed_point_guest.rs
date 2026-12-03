//! Exact committed point reads on published format-55 guest checkpoints.
#![forbid(unsafe_code)]
#![cfg(all(
    feature = "native-sqlite",
    feature = "conformance-cli",
    not(target_arch = "wasm32")
))]

use std::{path::Path, process::Command};

use pigiron::{
    heap::{encode_value, Heap, ObjectId, Value},
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    sqlite::{InventoryBudget, InventoryPointProgress, SqliteStore},
    store::{Head, NextHead, PointKey, Publication, Space, StoreGroup},
    vm::{
        create_string_from_code_point_compartment, evaluate, initialize_consumer_for_profile,
        open_consumer, DeliveryProgress, Evaluation, Lineage,
    },
};
use rusqlite::{params, Connection};

#[allow(dead_code)]
#[path = "support/cold.rs"]
mod cold;

const PROFILE: ScriptProfile = ScriptProfile::StringFromCodePoint55;
const LINEAGE: Lineage = Lineage::new([55; 32]);
const GRANT: InventoryBudget = InventoryBudget {
    record_operations: 64,
    logical_bytes: 64 * 1024,
};
const SETUP: &str = r#"
    'use strict';
    globalThis.members = new Set([true, false, 'tail']);
    globalThis.bytes = new Uint8Array(8193);
    bytes[8192] = 42;
    globalThis.regexp = /x+/;
    const gate = new Promise(() => {});
    async function parked() { await gate; return bytes[8192]; }
    globalThis.pending = parked();
    [members, bytes, regexp];
"#;
const REMOVE: &str = "members.delete(false);";
const CHECK: &str = "
    members.has(true) && !members.has(false) && members.size === 2 &&
    bytes[8192] === 42 && regexp.test('xx') &&
    String.fromCodePoint(0x1f600).length === 2;
";
const GROW: &str = "
    globalThis.unrelated = new Set();
    for (let i = 0; i < 1024; i += 1) unrelated.add(i);
    unrelated.size === 1024;
";

fn guest(group: &mut impl StoreGroup, source: &str) -> Value {
    let (progress, value) = evaluate(group, 1, source, 5_000_000).unwrap();
    assert!(matches!(progress, DeliveryProgress::Quiescent { .. }));
    let Some(Evaluation::Completed(value)) = value else {
        panic!("guest failed: {value:?}");
    };
    value
}

fn must_object(value: Value) -> ObjectId {
    let Value::Object(id) = value else {
        panic!("expected guest object, got {value:?}");
    };
    id
}

fn named_root(name: &str) -> PointKey {
    PointKey {
        space: Space::Root,
        key: [b"heap:".as_slice(), name.as_bytes()].concat(),
    }
}

fn heap_point(tag: u8, owner: ObjectId, suffix: &[u8]) -> PointKey {
    PointKey {
        space: Space::Heap,
        key: cold::heap_key(tag, owner, suffix),
    }
}

fn set_member(set: ObjectId, member: Value) -> PointKey {
    heap_point(0x18, set, &[&[0; 8][..], &encode_value(&member)].concat())
}

fn publish(store: &SqliteStore, group: impl StoreGroup, revision: &str) -> Head {
    let format_version = group.checkpoint_format().to_owned();
    let publication = group.commit(
        NextHead {
            revision: revision.to_owned(),
            format_version,
            consumer: vec![55, 0, 55],
        },
        &[],
    );
    let Publication::Committed(checkpoint) = publication else {
        panic!("could not publish guest checkpoint: {publication:?}");
    };
    let head = store.snapshot().unwrap().unwrap();
    assert_eq!(head.revision, checkpoint.revision);
    head
}

fn foreground<'a>(store: &'a SqliteStore, head: &Head, enrolled: bool) -> impl StoreGroup + 'a {
    if enrolled {
        open_consumer(store, head, LINEAGE).unwrap()
    } else {
        store.begin(Some(&head.revision)).unwrap()
    }
}

fn seed(store: &SqliteStore, enrolled: bool) {
    let mut group = store.begin(None).unwrap();
    if enrolled {
        initialize_consumer_for_profile(&mut group, LINEAGE, PROFILE).unwrap();
    }
    create_string_from_code_point_compartment(&mut group, 1, &[]).unwrap();
    for source in [SETUP, REMOVE, CHECK, GROW] {
        let artifact = compile_artifact_for_profile(source, PROFILE).unwrap();
        install_for_profile(&mut group, 1, &artifact, PROFILE).unwrap();
    }
    let array = must_object(guest(&mut group, SETUP));
    let mut heap = Heap::for_initialization(&mut group);
    let set = must_object(
        heap.get_property(array, &"0".encode_utf16().collect::<Vec<_>>())
            .unwrap(),
    );
    heap.set_root("point-fixture", &Value::Object(array))
        .unwrap();
    let head = publish(store, group, "setup");
    let mut group = foreground(store, &head, enrolled);
    let removed = set_member(set, Value::Bool(false));
    assert!(group.read(std::slice::from_ref(&removed)).unwrap()[0].is_some());
    assert_eq!(guest(&mut group, REMOVE), Value::Bool(true));
    assert_eq!(group.read(&[removed]).unwrap(), vec![None]);
    publish(store, group, "small");
}

fn async_frame(connection: &Connection) -> PointKey {
    let prefix = b"script-async-frame/";
    let key = connection
        .query_row(
            "SELECT key FROM pigiron_record WHERE space = ?1 AND substr(key, 1, ?2) = ?3",
            params![Space::Execution as u8, prefix.len(), prefix],
            |row| row.get(0),
        )
        .unwrap();
    PointKey {
        space: Space::Execution,
        key,
    }
}

fn assert_packed_mask(connection: &Connection, mask: &PointKey) {
    let (packed, plain): (u64, u64) = connection
        .query_row(
            "SELECT (SELECT count(*) FROM pigiron_set_mask_pack WHERE space = ?1 AND key = ?2),
                    (SELECT count(*) FROM pigiron_record WHERE space = ?1 AND key = ?2)",
            params![mask.space as u8, mask.key],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert_eq!((packed, plain), (1, 0));
}

fn exercise(store: &SqliteStore, path: &Path, enrolled: bool) {
    let small = store.snapshot().unwrap().unwrap();
    assert_eq!(
        small.format_version,
        if enrolled {
            "55+consumer-invoke-1"
        } else {
            "55"
        }
    );
    assert_eq!(small.consumer, vec![55, 0, 55]);

    let mut group = foreground(store, &small, enrolled);
    let mut heap = Heap::for_initialization(&mut group);
    let root = named_root("point-fixture");
    let array = must_object(heap.get_root("point-fixture").unwrap());
    let [set, view, regexp] = std::array::from_fn(|i| {
        must_object(
            heap.get_property(array, &[u16::from(b'0') + i as u16])
                .unwrap(),
        )
    });
    let buffer = heap.uint8_view(view).unwrap().buffer;
    let mask = heap_point(0x1a, set, &[0; 17]);
    let mut child_mask = mask.clone();
    child_mask.key[17] = 1;
    let physical = Connection::open(path).unwrap();
    assert_packed_mask(&physical, &mask);
    let points = [
        (root, true),
        (heap_point(1, set, &[]), true),
        (set_member(set, Value::Bool(true)), true),
        (set_member(set, Value::Bool(false)), false),
        (mask, true),
        (child_mask, true),
        (heap_point(5, buffer, &2_u32.to_be_bytes()), true),
        (heap_point(5, buffer, &1_u32.to_be_bytes()), false),
        (
            PointKey {
                space: Space::Heap,
                key: [b"script-regexp/".as_slice(), &regexp.to_bytes()].concat(),
            },
            true,
        ),
        (async_frame(&physical), true),
        (named_root("absent"), false),
    ];
    let keys = points.each_ref().map(|(key, _)| key.clone());
    let expected: Vec<_> = group
        .read(&keys)
        .unwrap()
        .into_iter()
        .zip(points.iter())
        .map(|(value, (point, present))| {
            assert_eq!(value.is_some(), *present, "{point:?}");
            value.map_or(
                InventoryPointProgress::Missing,
                InventoryPointProgress::Point,
            )
        })
        .collect();
    assert_eq!(guest(&mut group, CHECK), Value::Bool(true));
    group.discard().unwrap();

    let work: Vec<_> = keys
        .iter()
        .zip(&expected)
        .map(|(key, value)| {
            let step = store.read_committed_point(&small, key, GRANT);
            assert_eq!(&step.progress.unwrap(), value, "{key:?}");
            assert!(step.work.record_operations <= GRANT.record_operations);
            assert!(step.work.logical_bytes <= GRANT.logical_bytes);
            assert_eq!(step.work.fullscan_steps, 0);
            assert_eq!(step.work.sorts, 0);
            assert_eq!(step.work.autoindex_rows, 0);
            step.work
        })
        .collect();

    let mut group = foreground(store, &small, enrolled);
    assert_eq!(guest(&mut group, GROW), Value::Bool(true));
    Heap::for_initialization(&mut group)
        .set_root("unrelated", &Value::String(vec![0x61; 65_536]))
        .unwrap();
    let grown = publish(store, group, "grown");
    for ((key, value), work) in keys.iter().zip(&expected).zip(work) {
        let exact = InventoryBudget {
            record_operations: work.record_operations,
            logical_bytes: work.logical_bytes,
        };
        let step = store.read_committed_point(&grown, key, exact);
        assert_eq!(&step.progress.unwrap(), value, "{key:?}");
        assert_eq!(step.work, work, "{key:?}");
        for short in [
            InventoryBudget {
                record_operations: exact.record_operations - 1,
                ..exact
            },
            InventoryBudget {
                logical_bytes: exact.logical_bytes - 1,
                ..exact
            },
        ] {
            let step = store.read_committed_point(&grown, key, short);
            assert_eq!(
                step.progress.unwrap(),
                InventoryPointProgress::Deferred,
                "{key:?}"
            );
            assert!(step.work.record_operations <= short.record_operations);
            assert!(step.work.logical_bytes <= short.logical_bytes);
        }
    }
    assert_eq!(store.snapshot().unwrap(), Some(grown));
}

#[test]
#[ignore = "fresh-process entry for committed point fixtures"]
fn committed_point_child() {
    let path = std::env::var_os("PIGIRON_COMMITTED_POINT_GUEST").unwrap();
    let path = Path::new(&path);
    let store = SqliteStore::open(path).unwrap();
    let enrolled = std::env::var_os("PIGIRON_COMMITTED_POINT_CONSUMER").is_some();
    exercise(&store, path, enrolled);
}

#[test]
fn format_55_guest_points_match_foreground_after_fresh_process_reopen() {
    for enrolled in [false, true] {
        let fixture = cold::Fixture::new();
        let path = fixture.path();
        let store = SqliteStore::open(&path).unwrap();
        seed(&store, enrolled);
        drop(store);
        let mut child = Command::new(std::env::current_exe().unwrap());
        child
            .args([
                "--exact",
                "committed_point_child",
                "--ignored",
                "--nocapture",
            ])
            .env("PIGIRON_COMMITTED_POINT_GUEST", &path)
            .env_remove("PIGIRON_COMMITTED_POINT_CONSUMER");
        if enrolled {
            child.env("PIGIRON_COMMITTED_POINT_CONSUMER", "1");
        }
        let output = child.output().unwrap();
        assert!(
            output.status.success(),
            "enrolled={enrolled}\n{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
    }
}

#[path = "committed_point_guest/verification.rs"]
mod verification;

#[path = "committed_point_guest/symbol_metadata.rs"]
mod symbol_metadata;
