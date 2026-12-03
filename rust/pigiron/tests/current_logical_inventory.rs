//! Public live-cursor qualification for current packed native checkpoints.
#![forbid(unsafe_code)]
#![cfg(all(
    feature = "browser-cli",
    feature = "conformance-cli",
    feature = "native-sqlite",
    not(target_arch = "wasm32")
))]

use std::collections::BTreeMap;

use pigiron::{
    heap::Value,
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    sqlite::{
        InventoryBudget, InventoryPointProgress, InventorySourceId, LogicalInventoryProgress,
        LogicalInventoryStep, SqliteStore,
    },
    store::{Change, Head, NextHead, PointKey, Publication, Space, StoreErrorKind, StoreGroup},
    vm::{
        create_array_prototype_to_string_compartment, create_bigint_objects_compartment, evaluate,
        initialize_consumer_for_profile, open_consumer, DeliveryProgress, Evaluation, Lineage,
    },
};
use rusqlite::{params, Connection};

#[allow(dead_code)]
#[path = "support/cold.rs"]
mod cold;

type Points = BTreeMap<PointKey, Vec<u8>>;

const PROFILE: ScriptProfile = ScriptProfile::ArrayPrototypeToString56;
const SOURCE: InventorySourceId = InventorySourceId([0x85; 32]);
const OTHER_SOURCE: InventorySourceId = InventorySourceId([0x86; 32]);
const ENROLLMENT: Lineage = Lineage::new([0x34; 32]);
const LINEAGE: &str = "3434343434343434343434343434343434343434343434343434343434343434";
const FULL: InventoryBudget = InventoryBudget {
    record_operations: 12,
    logical_bytes: 512 * 1024,
};
const LARGE: usize = 128 * 1024;
const GUEST: &str = r#"
    'use strict';
    globalThis.members = new Set([true, false, 3, 5]);
    members.delete(false);
    globalThis.chosen = new Map([[3, members], [5, /x+/]]);
    globalThis.view = new Uint8Array([1, 2, 3]);
    view.join() === '1,2,3' && members.has(true) && !members.has(false);
"#;

fn publish(store: &SqliteStore, group: impl StoreGroup, revision: &str) -> Head {
    let format_version = group.checkpoint_format().into();
    let outcome = group.commit(
        NextHead {
            revision: revision.into(),
            format_version,
            consumer: vec![7, 0, 9],
        },
        &[],
    );
    assert!(matches!(outcome, Publication::Committed(_)), "{outcome:?}");
    store.snapshot().unwrap().unwrap()
}

fn mask(owner: u64, depth: u8, prefix: u64) -> PointKey {
    PointKey {
        space: Space::Heap,
        key: [
            [0x1a].as_slice(),
            &owner.to_be_bytes(),
            &0u64.to_be_bytes(),
            &[depth],
            &prefix.to_be_bytes(),
        ]
        .concat(),
    }
}

fn point(space: Space, key: &[u8]) -> PointKey {
    PointKey {
        space,
        key: key.to_vec(),
    }
}

fn synthetic_points() -> Vec<(PointKey, Vec<u8>)> {
    // Full-width owner IDs cannot collide with allocations of the real fixture.
    let owner = u64::MAX;
    vec![
        (point(Space::Root, b""), vec![]),
        (point(Space::Heap, b""), vec![0]),
        (point(Space::Execution, b""), vec![7]),
        (mask(owner, 0, 0), vec![0, 0]),
        (mask(owner, 1, 0), vec![]),
        (mask(owner, 2, 0), vec![0x55; LARGE]),
        (mask(owner, 2, 1), vec![0x12, 0x34]),
        (mask(owner, 2, 16), vec![0xff, 0xff]),
        (mask(owner, 2, 31), vec![0xde, 0xad, 0xbe, 0xef]),
        // Invalid depth is opaque and follows the ordinary collection route.
        (mask(owner, 16, 0), vec![0x76, 0x54]),
    ]
}

fn seed(store: &SqliteStore, enrolled: bool, profile: ScriptProfile) -> (Head, Points) {
    let mut group = store.begin(None).unwrap();
    if enrolled {
        initialize_consumer_for_profile(&mut group, ENROLLMENT, profile).unwrap();
    }
    let guest;
    let source = match profile {
        ScriptProfile::ArrayPrototypeToString56 => {
            create_array_prototype_to_string_compartment(&mut group, 1, &[]).unwrap();
            GUEST
        }
        ScriptProfile::BigIntObjects57 => {
            create_bigint_objects_compartment(&mut group, 1, &[]).unwrap();
            guest = format!("'use strict'; globalThis.boxed = Object(0n);{GUEST}");
            &guest
        }
        _ => panic!("unexpected inventory fixture profile {profile:?}"),
    };
    let code = compile_artifact_for_profile(source, profile).unwrap();
    install_for_profile(&mut group, 1, &code, profile).unwrap();
    assert!(matches!(
        evaluate(&mut group, 1, source, 1_000_000).unwrap(),
        (
            DeliveryProgress::Quiescent { .. },
            Some(Evaluation::Completed(Value::Bool(true)))
        )
    ));
    let head = publish(store, group, "guest");
    assert_eq!(
        head.format_version,
        match (profile, enrolled) {
            (ScriptProfile::ArrayPrototypeToString56, false) => "56",
            (ScriptProfile::ArrayPrototypeToString56, true) => "56+consumer-invoke-1",
            (ScriptProfile::BigIntObjects57, false) => "57",
            (ScriptProfile::BigIntObjects57, true) => "57+consumer-invoke-1",
            _ => unreachable!(),
        }
    );

    // Take the independent logical export while every row is real typed guest state.
    // The following opaque StoreGroup cases deliberately include valid physical slots
    // with no corresponding owner, so they are checked directly from their authored keys.
    let image = store.export_transfer(LINEAGE).unwrap().to_json();
    let mut expected: Points = image["points"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| {
            let space = match row[0][0].as_u64().unwrap() {
                0 => Space::Root,
                1 => Space::Heap,
                2 => Space::Code,
                3 => Space::Execution,
                4 => Space::Allocation,
                n => panic!("unknown logical namespace {n}"),
            };
            let key = serde_json::from_value(row[0][1].clone()).unwrap();
            let value = serde_json::from_value(row[1].clone()).unwrap();
            (PointKey { space, key }, value)
        })
        .collect();
    let mut group = if enrolled {
        open_consumer(store, &head, ENROLLMENT).unwrap()
    } else {
        store.begin(Some(&head.revision)).unwrap()
    };
    let additions = synthetic_points();
    let changes: Vec<_> = additions
        .iter()
        .map(|(key, value)| Change::Put(key.clone(), value.clone()))
        .collect();
    group.stage_group(&changes).unwrap();
    for (key, value) in additions {
        assert!(expected.insert(key, value).is_none());
    }
    (publish(store, group, "opaque"), expected)
}

fn check_bounds(step: &LogicalInventoryStep, budget: InventoryBudget) {
    assert!(step.work.record_operations <= budget.record_operations);
    assert!(step.work.logical_bytes <= budget.logical_bytes);
    assert_eq!(step.work.fullscan_steps, 0, "{:?}", step.work);
    assert_eq!(step.work.sorts, 0);
    assert_eq!(step.work.autoindex_rows, 0);
}

#[test]
fn guest_base_and_consumer_reopen_enumerates_every_logical_record_once() {
    guest_base_and_consumer_reopen(PROFILE);
}

#[test]
fn profile_57_guest_base_and_consumer_reopen_enumerates_every_logical_record_once() {
    guest_base_and_consumer_reopen(ScriptProfile::BigIntObjects57);
}

fn guest_base_and_consumer_reopen(profile: ScriptProfile) {
    use LogicalInventoryProgress::{Advanced, Deferred, Exhausted, Point};

    for enrolled in [false, true] {
        let fixture = cold::Fixture::new();
        let path = fixture.path();
        let store = SqliteStore::open(&path).unwrap();
        let (head, expected) = seed(&store, enrolled, profile);
        drop(store);
        let actual_layout: u32 = Connection::open(&path)
            .unwrap()
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .unwrap();
        assert_eq!(actual_layout, 3);
        let store = SqliteStore::open(&path).unwrap();
        let mut found = Points::new();
        let mut cursor = None;
        let mut advanced = 0;
        let mut exhausted = false;
        let mut sample_order = Vec::new();
        let mut long_deferrals = 0;
        let working = InventoryBudget {
            logical_bytes: 32 * 1024,
            ..FULL
        };
        for _ in 0..(expected.len() * 2 + 32) {
            let mut step = store.logical_inventory_next(&head, SOURCE, cursor.as_ref(), working);
            check_bounds(&step, working);
            if matches!(&step.progress, Ok(Deferred)) {
                long_deferrals += 1;
                step = store.logical_inventory_next(&head, SOURCE, cursor.as_ref(), FULL);
                check_bounds(&step, FULL);
                assert!(matches!(&step.progress, Ok(Point { key, value, .. })
                    if *key == mask(u64::MAX, 2, 0) && value.len() == LARGE));
            }
            if matches!(&step.progress, Ok(Point { key, .. })
                if key.key.is_empty() || key.key.starts_with(&[0x1a, 0xff]))
            {
                for short in [
                    InventoryBudget {
                        record_operations: step.work.record_operations - 1,
                        ..FULL
                    },
                    InventoryBudget {
                        logical_bytes: step.work.logical_bytes - 1,
                        ..FULL
                    },
                ] {
                    let reply = store.logical_inventory_next(&head, SOURCE, cursor.as_ref(), short);
                    check_bounds(&reply, short);
                    assert!(matches!(reply.progress, Ok(Deferred)));
                }
            }
            match step.progress.unwrap() {
                Point {
                    cursor: next,
                    key,
                    value,
                } => {
                    assert_eq!(expected.get(&key), Some(&value), "{key:?}");
                    if key.key.is_empty() || key.key.starts_with(&[0x1a, 0xff]) {
                        sample_order.push(key.clone());
                        assert_eq!(
                            store
                                .read_committed_point(&head, &key, FULL)
                                .progress
                                .unwrap(),
                            InventoryPointProgress::Point(value.clone()),
                        );
                    }
                    assert!(found.insert(key, value).is_none());
                    cursor = Some(next);
                }
                Advanced(next) => {
                    advanced += 1;
                    cursor = Some(next);
                }
                Exhausted => {
                    exhausted = true;
                    break;
                }
                Deferred => panic!("full inventory allowance deferred"),
            }
        }
        assert!(exhausted);
        assert_eq!(found, expected);
        assert_eq!(long_deferrals, 1);
        assert!(
            advanced > 3,
            "expected both range transitions and spill audits"
        );
        assert_eq!(
            sample_order,
            [
                point(Space::Root, b""),
                point(Space::Heap, b""),
                point(Space::Execution, b""),
                mask(u64::MAX, 16, 0),
                mask(u64::MAX, 0, 0),
                mask(u64::MAX, 1, 0),
                mask(u64::MAX, 2, 0),
                mask(u64::MAX, 2, 1),
                mask(u64::MAX, 2, 16),
                mask(u64::MAX, 2, 31),
            ],
        );
        assert_eq!(store.snapshot().unwrap(), Some(head));
        assert_eq!(store.work().written_records, 0);
    }
}

fn opaque_checkpoint(store: &SqliteStore, changes: &[Change]) -> Head {
    let mut group = store.begin(None).unwrap();
    group.enable_array_prototype_to_string_format().unwrap();
    group.stage_group(changes).unwrap();
    publish(store, group, "opaque")
}

#[test]
fn allowances_and_source_binding_are_checked_without_consuming_the_cursor() {
    use LogicalInventoryProgress::{Advanced, Deferred, Exhausted, Point};

    let fixture = cold::Fixture::new();
    let store = SqliteStore::open(fixture.path()).unwrap();
    let key = point(Space::Root, b"");
    let head = opaque_checkpoint(&store, &[Change::Put(key.clone(), vec![])]);
    for budget in [
        InventoryBudget {
            record_operations: 0,
            ..FULL
        },
        InventoryBudget {
            logical_bytes: 0,
            ..FULL
        },
    ] {
        let step = store.logical_inventory_next(&head, SOURCE, None, budget);
        check_bounds(&step, budget);
        assert!(matches!(step.progress, Ok(Deferred)));
        assert_eq!(step.work, Default::default());
    }
    let first = store.logical_inventory_next(&head, SOURCE, None, FULL);
    check_bounds(&first, FULL);
    let short = InventoryBudget {
        record_operations: first.work.record_operations - 1,
        ..FULL
    };
    let step = store.logical_inventory_next(&head, SOURCE, None, short);
    check_bounds(&step, short);
    assert!(matches!(step.progress, Ok(Deferred)));
    let Point {
        cursor,
        key: found,
        value,
    } = first.progress.unwrap()
    else {
        panic!("empty root key was lost");
    };
    assert_eq!(found, key);
    assert_eq!(value, Vec::<u8>::new());

    let copied = cold::Fixture::new();
    store.backup(copied.path()).unwrap();
    let copied = SqliteStore::open(copied.path()).unwrap();
    let mut changed = head.clone();
    changed.consumer.push(17);
    for reply in [
        store.logical_inventory_next(&head, OTHER_SOURCE, Some(&cursor), FULL),
        copied.logical_inventory_next(&head, SOURCE, Some(&cursor), FULL),
        store.logical_inventory_next(&changed, SOURCE, Some(&cursor), FULL),
    ] {
        check_bounds(&reply, FULL);
        assert!(matches!(reply.progress, Err(error) if error.kind == StoreErrorKind::Stale));
    }

    let mut position = cursor;
    let mut boundaries = 0;
    let mut exhausted = false;
    for _ in 0..9 {
        let step = store.logical_inventory_next(&head, SOURCE, Some(&position), FULL);
        check_bounds(&step, FULL);
        match step.progress.unwrap() {
            Advanced(next) => {
                boundaries += 1;
                position = next;
            }
            Exhausted => {
                exhausted = true;
                break;
            }
            _ => panic!("empty remaining ranges yielded unexpected data"),
        }
    }
    assert!(exhausted);
    assert!((2..9).contains(&boundaries));
    let successor = publish(
        &store,
        store.begin(Some(&head.revision)).unwrap(),
        "successor",
    );
    for expected in [&head, &successor] {
        let step = store.logical_inventory_next(expected, SOURCE, Some(&position), FULL);
        check_bounds(&step, FULL);
        assert!(matches!(step.progress, Err(error) if error.kind == StoreErrorKind::Stale));
    }
}

#[test]
fn packed_route_corruption_cannot_reach_exhaustion() {
    use LogicalInventoryProgress::{Advanced, Point};

    let owner = 7;
    let inline = mask(owner, 0, 0);
    let escape = mask(owner, 1, 0);
    let orphan = mask(owner, 3, 16);
    let noncanonical = mask(owner, 2, 17);
    let cases = [
        ("missing spill", "DELETE FROM pigiron_collection WHERE space = 1 AND key = ?1", &escape),
        ("orphan spill", "INSERT INTO pigiron_collection VALUES (1, ?1, X'07')", &orphan),
        ("inline collision", "INSERT INTO pigiron_collection VALUES (1, ?1, X'07')", &inline),
        ("two-byte spill", "UPDATE pigiron_collection SET value = X'0707' WHERE space = 1 AND key = ?1", &escape),
        ("empty pack", "UPDATE pigiron_set_mask_pack SET value = zeroblob(36) WHERE space = 1 AND key = ?1", &inline),
        ("bad pack width", "UPDATE pigiron_set_mask_pack SET value = zeroblob(35) WHERE space = 1 AND key = ?1", &inline),
        ("nonzero padding", "UPDATE pigiron_set_mask_pack SET value = CAST(substr(value, 1, 35) || X'01' AS BLOB) WHERE space = 1 AND key = ?1", &inline),
        ("conflicting bits", "UPDATE pigiron_set_mask_pack SET value = CAST(X'00010003' || substr(value, 5) AS BLOB) WHERE space = 1 AND key = ?1", &inline),
        ("reserved slot zero", "INSERT INTO pigiron_set_mask_pack VALUES (1, ?1, CAST(X'00010000' || zeroblob(32) AS BLOB))", &escape),
        ("noncanonical representative", "INSERT INTO pigiron_set_mask_pack VALUES (1, ?1, CAST(X'00010000' || zeroblob(32) AS BLOB))", &noncanonical),
        ("wrong table", "INSERT INTO pigiron_record VALUES (1, ?1, X'07')", &inline),
    ];
    for (diagnostic, sql, key) in cases {
        let fixture = cold::Fixture::new();
        let path = fixture.path();
        let store = SqliteStore::open(&path).unwrap();
        let head = opaque_checkpoint(
            &store,
            &[
                Change::Put(inline.clone(), vec![0, 0]),
                Change::Put(escape.clone(), vec![9]),
            ],
        );
        let connection = Connection::open(&path).unwrap();
        connection
            .pragma_update(None, "ignore_check_constraints", true)
            .unwrap();
        assert_eq!(
            connection.execute(sql, params![key.key]).unwrap(),
            1,
            "{diagnostic}",
        );
        let mut cursor = None;
        let mut corruption = false;
        for _ in 0..20 {
            let step = store.logical_inventory_next(&head, SOURCE, cursor.as_ref(), FULL);
            check_bounds(&step, FULL);
            match step.progress {
                Ok(Advanced(next) | Point { cursor: next, .. }) => cursor = Some(next),
                Err(error) => {
                    assert_eq!(error.kind, StoreErrorKind::Corrupt, "{diagnostic}: {error}");
                    assert!(step.work.record_operations > 10);
                    corruption = true;
                    break;
                }
                _ => panic!("inventory accepted physical fault: {diagnostic}"),
            }
        }
        assert!(corruption, "{diagnostic}");
        assert_eq!(store.snapshot().unwrap(), Some(head));
    }
}

#[test]
fn unsupported_tuple_and_layout_are_refused_at_the_start() {
    let historical = cold::Fixture::new();
    let store = SqliteStore::open(historical.path()).unwrap();
    let old = publish(&store, store.begin(None).unwrap(), "historical");
    let step = store.logical_inventory_next(&old, SOURCE, None, FULL);
    check_bounds(&step, FULL);
    assert!(matches!(step.progress, Err(error) if error.kind == StoreErrorKind::UnsupportedFormat));

    let legacy = cold::Fixture::new();
    let path = legacy.path();
    let store = SqliteStore::open(&path).unwrap();
    let current = opaque_checkpoint(&store, &[]);
    drop(store);
    // An empty layout-3 mask table can be removed to form the exact layout-2
    // schema while keeping the current-format head and existing RegExp proof.
    let connection = Connection::open(&path).unwrap();
    connection
        .execute_batch("DROP TABLE pigiron_set_mask_pack; PRAGMA user_version = 2;")
        .unwrap();
    drop(connection);
    let store = SqliteStore::open(path).unwrap();
    let step = store.logical_inventory_next(&current, SOURCE, None, FULL);
    check_bounds(&step, FULL);
    assert!(matches!(step.progress, Err(error) if error.kind == StoreErrorKind::UnsupportedFormat));
    assert_eq!(store.snapshot().unwrap(), Some(current));
}
