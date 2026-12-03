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
        create_array_prototype_to_string_compartment, create_bigint_objects_compartment,
        create_json_compartment, evaluate, initialize_consumer_for_profile, open_consumer,
        DeliveryProgress, Evaluation, Lineage,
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

fn transfer_point(row: &serde_json::Value) -> (PointKey, Vec<u8>) {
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
}

fn transfer_points(image: &serde_json::Value) -> Points {
    image["points"]
        .as_array()
        .unwrap()
        .iter()
        .map(transfer_point)
        .collect()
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
        ScriptProfile::Json61 => {
            create_json_compartment(&mut group, 1, &[]).unwrap();
            GUEST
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
            (ScriptProfile::Json61, true) => "61+consumer-invoke-1",
            _ => unreachable!(),
        }
    );

    // Take the independent logical export while every row is real typed guest state.
    // The following opaque StoreGroup cases deliberately include valid physical slots
    // with no corresponding owner, so they are checked directly from their authored keys.
    let image = store.export_transfer(LINEAGE).unwrap().to_json();
    let mut expected = transfer_points(&image);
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
    guest_reopen(PROFILE, &[false, true]);
}

#[test]
fn profile_57_guest_base_and_consumer_reopen_enumerates_every_logical_record_once() {
    guest_reopen(ScriptProfile::BigIntObjects57, &[false, true]);
}

#[test]
fn profile_61_consumer_reopen_enumerates_every_logical_record_once() {
    guest_reopen(ScriptProfile::Json61, &[true]);
}

fn guest_reopen(profile: ScriptProfile, enrollment_cases: &[bool]) {
    use LogicalInventoryProgress::{Advanced, Deferred, Exhausted, Point};

    for &enrolled in enrollment_cases {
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
        let mut boundaries = 0;
        let mut spill_audits = 0;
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
            if matches!(&step.progress, Ok(Advanced(_) | Exhausted))
                || matches!(&step.progress, Ok(Point { key, .. })
                    if key.key.is_empty() || key.key.starts_with(&[0x1a, 0xff]))
            {
                let exact = InventoryBudget {
                    record_operations: step.work.record_operations,
                    logical_bytes: step.work.logical_bytes,
                };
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
                    let reply = store.logical_inventory_next(&head, SOURCE, cursor.as_ref(), short);
                    check_bounds(&reply, short);
                    assert!(matches!(reply.progress, Ok(Deferred)));
                }
                let retried = store.logical_inventory_next(&head, SOURCE, cursor.as_ref(), exact);
                assert_eq!(retried.work, step.work);
                match (&step.progress, &retried.progress) {
                    (Ok(Advanced(_)), Ok(Advanced(_))) | (Ok(Exhausted), Ok(Exhausted)) => (),
                    (
                        Ok(Point { key, value, .. }),
                        Ok(Point {
                            key: again,
                            value: body,
                            ..
                        }),
                    ) => {
                        assert_eq!((key, value), (again, body));
                    }
                    _ => panic!("exact grant did not reproduce the selected quantum"),
                }
                step = retried;
            }
            match step.progress.unwrap() {
                Point {
                    cursor: next,
                    key,
                    value,
                } => {
                    assert_eq!(step.work.record_operations, 12);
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
                    match step.work.record_operations {
                        11 => boundaries += 1,
                        12 => spill_audits += 1,
                        operations => panic!("unexpected advance cost {operations}"),
                    }
                    cursor = Some(next);
                }
                Exhausted => {
                    assert_eq!(step.work.record_operations, 11);
                    exhausted = true;
                    break;
                }
                Deferred => panic!("full inventory allowance deferred"),
            }
        }
        assert!(exhausted);
        assert_eq!(found, expected);
        assert_eq!(long_deferrals, 1);
        assert_eq!(boundaries, 2);
        assert_eq!(spill_audits, 3);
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

fn opaque_checkpoint(store: &SqliteStore, profile: ScriptProfile, changes: &[Change]) -> Head {
    let mut group = store.begin(None).unwrap();
    match profile {
        PROFILE => group.enable_array_prototype_to_string_format(),
        ScriptProfile::Json61 => group.enable_json_consumer_message_delivery_format(),
        _ => unreachable!("unexpected physical fixture profile"),
    }
    .unwrap();
    group.stage_group(changes).unwrap();
    publish(store, group, "opaque")
}

#[test]
fn allowances_and_source_binding_are_checked_without_consuming_the_cursor() {
    check_allowances_and_source_binding(PROFILE);
}

#[test]
fn profile_61_consumer_checks_allowances_and_source_binding() {
    check_allowances_and_source_binding(ScriptProfile::Json61);
}

fn check_allowances_and_source_binding(profile: ScriptProfile) {
    use LogicalInventoryProgress::{Advanced, Deferred, Exhausted, Point};

    let fixture = cold::Fixture::new();
    let store = SqliteStore::open(fixture.path()).unwrap();
    let key = point(Space::Root, b"");
    let head = opaque_checkpoint(&store, profile, &[Change::Put(key.clone(), vec![])]);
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
    let layout = Connection::open(fixture.path()).unwrap();
    layout.pragma_update(None, "user_version", 2).unwrap();
    let reply = store.logical_inventory_next(&head, SOURCE, Some(&cursor), FULL);
    check_bounds(&reply, FULL);
    assert!(matches!(reply.progress, Err(error) if error.kind == StoreErrorKind::Stale));
    layout.pragma_update(None, "user_version", 3).unwrap();
    drop(layout);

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
    check_packed_route_corruption(PROFILE);
}

#[test]
fn profile_61_consumer_rejects_packed_route_corruption() {
    check_packed_route_corruption(ScriptProfile::Json61);
}

fn check_packed_route_corruption(profile: ScriptProfile) {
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
            profile,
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

    check_unsupported_layout(PROFILE);
    check_unsupported_layout(ScriptProfile::Json61);
}

fn check_unsupported_layout(profile: ScriptProfile) {
    let legacy = cold::Fixture::new();
    let path = legacy.path();
    let store = SqliteStore::open(&path).unwrap();
    let current = opaque_checkpoint(&store, profile, &[]);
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

#[test]
fn profile_61_base_and_profile_59_and_60_tuples_are_unsupported() {
    for (profile, enrolled, expected) in [
        (ScriptProfile::BigIntOperators59, false, "59"),
        (
            ScriptProfile::BigIntOperators59,
            true,
            "59+consumer-invoke-1",
        ),
        (ScriptProfile::ObjectDescriptors60, false, "60"),
        (
            ScriptProfile::ObjectDescriptors60,
            true,
            "60+consumer-invoke-1",
        ),
        (ScriptProfile::Json61, false, "61"),
    ] {
        let fixture = cold::Fixture::new();
        let store = SqliteStore::open(fixture.path()).unwrap();
        let mut group = store.begin(None).unwrap();
        if enrolled {
            initialize_consumer_for_profile(&mut group, ENROLLMENT, profile).unwrap();
        } else {
            match profile {
                ScriptProfile::BigIntOperators59 => group.enable_bigint_operators_format(),
                ScriptProfile::ObjectDescriptors60 => group.enable_object_descriptors_format(),
                ScriptProfile::Json61 => group.enable_json_format(),
                _ => unreachable!(),
            }
            .unwrap();
        }
        let head = publish(&store, group, "unsupported");
        assert_eq!(head.format_version, expected);
        let step = store.logical_inventory_next(&head, SOURCE, None, FULL);
        check_bounds(&step, FULL);
        assert!(
            matches!(step.progress, Err(error) if error.kind == StoreErrorKind::UnsupportedFormat)
        );
        let bookmark = store.restore_logical_inventory_bookmark(&head, SOURCE, b"", FULL);
        assert!(matches!(bookmark.progress, Err(error) if error.kind == StoreErrorKind::Stale));
    }
}

const JSON61_LINEAGE: Lineage = Lineage::new([0x35; 32]);
const JSON61_HEX: &str = "3535353535353535353535353535353535353535353535353535353535353535";
const JSON61_WORKING: InventoryBudget = InventoryBudget {
    record_operations: 12,
    logical_bytes: 32 * 1024,
};
const JSON61_ADDITIONS: &str = r#"
    'use strict';
    let inventoryMembers = new Set([3, 5, 7]);
    inventoryMembers.delete(5);
    let inventoryMap = new Map([['members', inventoryMembers]]);
    let inventoryView = new Uint8Array(104857600);
    let inventoryBuffer = inventoryView.buffer;
    inventoryView[0] = 29;
    inventoryView[inventoryView.length - 1] = 41;
    savedJSON === JSON && savedParse === JSON.parse && savedStringify === JSON.stringify
        && inventoryMap.get('members') === inventoryMembers && inventoryMembers.has(7)
        && !inventoryMembers.has(5) && inventoryView.length === 104857600
        && inventoryView[0] === 29 && inventoryView[4096] === 0
        && inventoryView[inventoryView.length - 1] === 41;
"#;

fn json61_binding(name: &str) -> PointKey {
    point(
        Space::Execution,
        &[
            b"script-lexical/".as_slice(),
            &1u64.to_be_bytes(),
            name.as_bytes(),
        ]
        .concat(),
    )
}

fn json61_object(points: &Points, binding: &str) -> pigiron::heap::ObjectId {
    // The lexical cell begins with its binding-state byte, then the encoded value.
    let value = pigiron::heap::decode_value(&points[&json61_binding(binding)][1..]).unwrap();
    let Value::Object(id) = value else {
        panic!("{binding} did not retain an object: {value:?}");
    };
    id
}

fn json61_walk(
    store: &SqliteStore,
    head: &Head,
    start: Option<pigiron::sqlite::LogicalInventoryCursor>,
    mut on_point: impl FnMut(Option<&pigiron::sqlite::LogicalInventoryCursor>, &LogicalInventoryStep),
) -> Points {
    let mut passed = Points::new();
    let mut cursor = start;
    for _ in 0..4096 {
        let step = store.logical_inventory_next(head, SOURCE, cursor.as_ref(), JSON61_WORKING);
        check_bounds(&step, JSON61_WORKING);
        match &step.progress {
            Ok(LogicalInventoryProgress::Point { .. }) => on_point(cursor.as_ref(), &step),
            Ok(LogicalInventoryProgress::Advanced(_)) => {}
            Ok(LogicalInventoryProgress::Exhausted) => return passed,
            _ => panic!("unexpected inventory progress for format 61 consumer"),
        }
        match step.progress.unwrap() {
            LogicalInventoryProgress::Point {
                key,
                value,
                cursor: next,
            } => {
                assert!(passed.insert(key, value).is_none());
                cursor = Some(next);
            }
            LogicalInventoryProgress::Advanced(next) => cursor = Some(next),
            _ => unreachable!(),
        }
    }
    panic!("profile 61 fixture did not exhaust within 4096 bounded steps");
}

#[test]
fn profile_61_consumer_bounds_and_transfer_parity_with_durable_bookmark() {
    use pigiron::sqlite::InventoryBookmarkProgress::{Deferred, Ready};
    use pigiron::vm::{recover_resolver, Origin};
    use std::{fs, num::NonZeroU128, process::Command};

    let fixture = cold::Fixture::new();
    let path = fixture.path();
    fs::write(
        &path,
        include_bytes!("support/json61/profile61-consumer.sqlite"),
    )
    .unwrap();
    let store = SqliteStore::open(&path).unwrap();
    let pending = store.snapshot().unwrap().unwrap();
    assert_eq!(pending.format_version, "61+consumer-invoke-1");

    let mut group = open_consumer(&store, &pending, JSON61_LINEAGE).unwrap();
    let code = compile_artifact_for_profile(JSON61_ADDITIONS, ScriptProfile::Json61).unwrap();
    install_for_profile(&mut group, 1, &code, ScriptProfile::Json61).unwrap();
    let progress = evaluate(&mut group, 1, JSON61_ADDITIONS, 5_000_000).unwrap();
    assert!(
        matches!(
            progress,
            (
                DeliveryProgress::Quiescent { .. },
                Some(Evaluation::Completed(Value::Bool(true)))
            )
        ),
        "{progress:?}"
    );
    let publication = group.commit(
        NextHead {
            revision: "inventory-fixture".into(),
            format_version: pending.format_version.clone(),
            consumer: pending.consumer.clone(),
        },
        &[],
    );
    assert!(
        matches!(publication, Publication::Committed(_)),
        "{publication:?}"
    );
    drop(store);

    let actual_layout: u32 = Connection::open(&path)
        .unwrap()
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .unwrap();
    assert_eq!(actual_layout, 3);
    let store = SqliteStore::open(&path).unwrap();
    let head = store.snapshot().unwrap().unwrap();
    assert_eq!(head.format_version, pending.format_version);
    assert_eq!(head.consumer, pending.consumer);
    let serial = NonZeroU128::new(u128::from_be_bytes(
        head.consumer.as_slice().try_into().unwrap(),
    ))
    .unwrap();
    assert!(
        recover_resolver(&store, &head, Origin::new(JSON61_LINEAGE, 1), serial)
            .unwrap()
            .is_some()
    );

    let image = store.export_transfer(JSON61_HEX).unwrap().to_json();
    let expected = transfer_points(&image);
    let buffer = json61_object(&expected, "inventoryBuffer");
    let first_page = point(Space::Heap, &cold::heap_key(5, buffer, &0u32.to_be_bytes()));
    let final_page = point(
        Space::Heap,
        &cold::heap_key(5, buffer, &25_599u32.to_be_bytes()),
    );
    let mut seen_prefix = Vec::new();
    let mut bookmark = None;
    let found = json61_walk(&store, &head, None, |before, step| {
        let LogicalInventoryProgress::Point { cursor, key, .. } = step.progress.as_ref().unwrap()
        else {
            unreachable!();
        };
        if bookmark.is_none() {
            seen_prefix.push(key.clone());
        }
        if *key != first_page {
            return;
        }
        for short in [
            InventoryBudget {
                record_operations: step.work.record_operations - 1,
                ..JSON61_WORKING
            },
            InventoryBudget {
                logical_bytes: step.work.logical_bytes - 1,
                ..JSON61_WORKING
            },
        ] {
            let retry = store.logical_inventory_next(&head, SOURCE, before, short);
            check_bounds(&retry, short);
            assert!(matches!(
                retry.progress,
                Ok(LogicalInventoryProgress::Deferred)
            ));
        }
        let capture = store.logical_inventory_bookmark(&head, SOURCE, cursor, JSON61_WORKING);
        assert!(capture.work.record_operations <= 10);
        assert!(capture.work.logical_bytes <= JSON61_WORKING.logical_bytes);
        let short = InventoryBudget {
            logical_bytes: capture.work.logical_bytes - 1,
            ..JSON61_WORKING
        };
        let deferred = store.logical_inventory_bookmark(&head, SOURCE, cursor, short);
        assert!(deferred.work.logical_bytes <= short.logical_bytes);
        assert!(matches!(deferred.progress, Ok(Deferred)));
        let Ready(bytes) = capture.progress.unwrap() else {
            panic!("capture deferred");
        };
        assert_eq!(&bytes[..5], b"PIB\x02\x03");
        bookmark = Some(bytes);
    });
    assert_eq!(found, expected);

    for (binding, value) in [
        ("savedJSON", b"\x02\x07\x11JSON".as_slice()),
        ("savedParse", b"\x02\x07\x11JSON.parse"),
        ("savedStringify", b"\x02\x07\x11JSON.stringify"),
    ] {
        assert_eq!(found[&json61_binding(binding)], value, "{binding}");
    }
    let pin_key = pigiron_consumer_pin_codec::pin_key(serial);
    assert!(found.contains_key(&point(Space::Root, &pin_key)));
    let map_prefix = cold::heap_key(3, json61_object(&found, "inventoryMap"), &[]);
    let set_mask_prefix = cold::heap_key(0x1a, json61_object(&found, "inventoryMembers"), &[]);
    assert!(found
        .keys()
        .any(|key| key.space == Space::Heap && key.key.starts_with(&map_prefix)));
    assert!(found
        .keys()
        .any(|key| key.space == Space::Heap && key.key.starts_with(&set_mask_prefix)));
    let page_prefix = cold::heap_key(5, buffer, &[]);
    assert_eq!(
        found
            .keys()
            .filter(|key| key.space == Space::Heap && key.key.starts_with(&page_prefix))
            .count(),
        2
    );
    assert_eq!(found[&first_page].len(), 4096);
    assert_eq!(found[&first_page][0], 29);
    assert_eq!(found[&final_page].len(), 4096);
    assert_eq!(found[&final_page][4095], 41);
    assert_eq!(store.snapshot().unwrap(), Some(head));
    assert_eq!(store.work().written_records, 0);

    // Hand the second process a durable bookmark and an independent transfer-derived suffix.
    let directory = path.parent().unwrap();
    fs::write(directory.join("json61.bookmark"), bookmark.unwrap()).unwrap();
    let prefix = seen_prefix
        .into_iter()
        .collect::<std::collections::BTreeSet<_>>();
    let mut suffix = image;
    suffix["points"].as_array_mut().unwrap().retain(|row| {
        let key = transfer_point(row).0;
        !prefix.contains(&key)
    });
    fs::write(
        directory.join("json61.suffix"),
        serde_json::to_vec(&suffix).unwrap(),
    )
    .unwrap();
    drop(store);
    let child = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "profile_61_inventory_bookmark_child",
            "--ignored",
        ])
        .env("PIGIRON_JSON61_INVENTORY_DATABASE", &path)
        .output()
        .unwrap();
    assert!(
        child.status.success() && String::from_utf8_lossy(&child.stdout).contains("1 passed"),
        "{}\n{}",
        String::from_utf8_lossy(&child.stdout),
        String::from_utf8_lossy(&child.stderr),
    );
}

#[test]
#[ignore = "fresh-process entry for profile 61 logical inventory"]
fn profile_61_inventory_bookmark_child() {
    use pigiron::sqlite::InventoryBookmarkProgress::{Deferred, Ready};
    use std::{fs, path::PathBuf};

    let path = PathBuf::from(std::env::var_os("PIGIRON_JSON61_INVENTORY_DATABASE").unwrap());
    let directory = path.parent().unwrap();
    let bytes = fs::read(directory.join("json61.bookmark")).unwrap();
    let suffix =
        serde_json::from_slice(&fs::read(directory.join("json61.suffix")).unwrap()).unwrap();
    let store = SqliteStore::open(&path).unwrap();
    let head = store.snapshot().unwrap().unwrap();
    let restored = store.restore_logical_inventory_bookmark(&head, SOURCE, &bytes, JSON61_WORKING);
    assert!(restored.work.record_operations <= 10);
    assert!(restored.work.logical_bytes <= JSON61_WORKING.logical_bytes);
    let short = InventoryBudget {
        record_operations: restored.work.record_operations - 1,
        ..JSON61_WORKING
    };
    let deferred = store.restore_logical_inventory_bookmark(&head, SOURCE, &bytes, short);
    assert!(deferred.work.record_operations <= short.record_operations);
    assert!(matches!(deferred.progress, Ok(Deferred)));
    let Ready(cursor) = restored.progress.unwrap() else {
        panic!("restore deferred");
    };
    assert_eq!(
        json61_walk(&store, &head, Some(cursor), |_, _| {}),
        transfer_points(&suffix)
    );
    assert_eq!(store.snapshot().unwrap(), Some(head));
    assert_eq!(store.work().written_records, 0);
}

#[test]
fn profile_61_base_refuses_logical_inventory_before_selecting_points() {
    let fixture = cold::Fixture::new();
    let store = SqliteStore::open(fixture.path()).unwrap();
    let mut group = store.begin(None).unwrap();
    pigiron::vm::create_json_compartment(&mut group, 1, &[]).unwrap();
    let head = publish(&store, group, "json61-base");
    assert_eq!(head.format_version, "61");
    let step = store.logical_inventory_next(&head, SOURCE, None, JSON61_WORKING);
    check_bounds(&step, JSON61_WORKING);
    assert!(matches!(step.progress, Err(error) if error.kind == StoreErrorKind::UnsupportedFormat));
    assert_eq!(store.snapshot().unwrap(), Some(head));
}
