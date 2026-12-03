#![forbid(unsafe_code)]
#![cfg(all(
    feature = "native-sqlite",
    feature = "conformance-cli",
    not(target_arch = "wasm32")
))]

#[path = "inventory_map/keys.rs"]
mod keys;

use std::{
    collections::BTreeMap,
    fs,
    path::PathBuf,
    sync::atomic::{AtomicUsize, Ordering},
};

use pigiron::{
    heap::{encode_value, Heap, ObjectId, Value},
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    sqlite::{
        classify_point, classify_reachability, InventoryBudget, InventoryProgress, Reachability,
        SqliteStore,
    },
    store::{NextHead, PointKey, Publication, Space, StoreErrorKind, OBJECT_METHODS_FORMAT},
    vm::{compartment_global, create_object_methods_compartment, evaluate, Evaluation},
};

const PROFILE: ScriptProfile = ScriptProfile::ObjectMethods;
const INDEPENDENT_ORDINAL: u64 = 2;
const REINSERTED_ORDINAL: u64 = 3;

// Map-owned names and locals do not escape the call. Only the iterator and
// independently rooted value are installed as checkpoint roots on the host.
const SOURCE: &str = r#"
    'use strict';
    (function () {
        const map = new Map();
        const iterator = map.entries();
        const retiredKey = {};
        const retiredValue = {};
        map.set(retiredKey, retiredValue);
        iterator.next();
        map.clear();

        const key = {};
        const deletedValue = {};
        map.set(key, deletedValue);
        map.delete(key);
        const supersededValue = {};
        map.set('independent', supersededValue);
        const value = {};
        map.set(key, value);
        map.set(map, undefined);
        const independent = {};
        map.set('independent', independent);

        const cycleA = new Map();
        const cycleB = new Map();
        cycleA.set(cycleB, cycleA);
        cycleB.set(cycleA, cycleB);

        const completedMap = new Map();
        const completedValue = {};
        completedMap.set('value', completedValue);
        const completed = completedMap.values();
        completed.next();
        completed.next();
        return [
            map, iterator, key, value, independent, retiredKey, retiredValue,
            deletedValue, supersededValue, cycleA, cycleB, completed, completedMap, completedValue
        ];
    })();
"#;

const RESUME: &str = r#"
    'use strict';
    (function () {
        const first = resumeIterator.next();
        const second = resumeIterator.next();
        const third = resumeIterator.next();
        return !first.done && first.value[0] === 'independent'
            && first.value[1] === resumeIndependent
            && !second.done && second.value[0] === resumeKey && second.value[1] === resumeValue
            && !third.done && third.value[0] === resumeMap && third.value[1] === undefined
            && resumeIterator.next().done && resumeCompleted.next().done;
    })();
"#;

type Points = BTreeMap<PointKey, Vec<u8>>;

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        loop {
            let dir = std::env::temp_dir().join(format!(
                "pigiron-inventory-map-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            match fs::create_dir(&dir) {
                Ok(()) => return Self(dir),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(error) => panic!("create fixture: {error}"),
            }
        }
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

fn heap_key(tag: u8, id: ObjectId, suffix: &[u8]) -> PointKey {
    PointKey {
        space: Space::Heap,
        key: [&[tag][..], &id.to_bytes(), suffix].concat(),
    }
}

fn entry_key(map: ObjectId, generation: u64, key: &Value) -> PointKey {
    heap_key(
        3,
        map,
        &[generation.to_be_bytes().as_slice(), &encode_value(key)].concat(),
    )
}

fn order_key(map: ObjectId, generation: u64, ordinal: u64) -> PointKey {
    heap_key(
        4,
        map,
        &[generation.to_be_bytes(), ordinal.to_be_bytes()].concat(),
    )
}

fn mask_key(map: ObjectId, generation: u64, depth: u8, prefix: u64) -> PointKey {
    heap_key(
        0x12,
        map,
        &[
            generation.to_be_bytes().as_slice(),
            &[depth],
            &prefix.to_be_bytes(),
        ]
        .concat(),
    )
}

fn inventory(store: &SqliteStore) -> Points {
    let head = store.snapshot().unwrap().unwrap();
    assert_eq!(head.format_version, OBJECT_METHODS_FORMAT);
    let mut points = BTreeMap::new();
    let mut cursor = None;
    loop {
        let step = store.inventory_next(
            &head,
            cursor.as_ref(),
            InventoryBudget {
                record_operations: 4,
                logical_bytes: 16 * 1024,
            },
        );
        match step.progress.unwrap() {
            InventoryProgress::Point {
                cursor: next,
                value,
            } => {
                assert!(points.insert(next.key().unwrap().clone(), value).is_none());
                cursor = Some(next);
            }
            InventoryProgress::RangeBoundary(next) => cursor = Some(next),
            InventoryProgress::Exhausted => break,
            InventoryProgress::Deferred => panic!("unexpected Map inventory deferral"),
        }
    }
    assert_eq!(store.snapshot().unwrap().unwrap(), head);
    points
}

fn reach(points: &Points) -> Reachability<'_> {
    classify_reachability(
        OBJECT_METHODS_FORMAT,
        points.iter().map(|(key, bytes)| (key, bytes.as_slice())),
    )
    .unwrap()
}

struct MapFixture {
    points: Points,
    map: ObjectId,
    iterator: ObjectId,
    key: ObjectId,
    value: ObjectId,
    independent: ObjectId,
    retired_key: ObjectId,
    retired_value: ObjectId,
    deleted_value: ObjectId,
    superseded_value: ObjectId,
    cycles: [ObjectId; 2],
    completed: ObjectId,
    completed_map: ObjectId,
    completed_value: ObjectId,
}

fn checkpoint(verify_resume: bool) -> MapFixture {
    let scratch = Scratch::new();
    let path = scratch.0.join("checkpoint.sqlite");
    let store = SqliteStore::open(&path).unwrap();
    let mut group = store.begin(None).unwrap();
    create_object_methods_compartment(&mut group, 1, &[]).unwrap();
    let artifact = compile_artifact_for_profile(SOURCE, PROFILE).unwrap();
    install_for_profile(&mut group, 1, &artifact, PROFILE).unwrap();
    let Some(Evaluation::Completed(Value::Object(array))) =
        evaluate(&mut group, 1, SOURCE, 100_000).unwrap().1
    else {
        panic!("expected fixture array");
    };

    let mut heap = Heap::for_initialization(&mut group);
    let [map, iterator, key, value, independent, retired_key, retired_value, deleted_value, superseded_value, cycle_a, cycle_b, completed, completed_map, completed_value] =
        core::array::from_fn(|index| {
            let name: Vec<u16> = index.to_string().encode_utf16().collect();
            let Value::Object(id) = heap.get_property(array, &name).unwrap() else {
                panic!("missing fixture object at index {index}");
            };
            id
        });
    for (name, id) in [
        ("live-iterator", iterator),
        ("completed-iterator", completed),
        ("independent", independent),
    ] {
        heap.set_root(name, &Value::Object(id)).unwrap();
    }
    assert!(matches!(
        group.commit(
            NextHead {
                revision: "map-graph".into(),
                format_version: OBJECT_METHODS_FORMAT.into(),
                consumer: Vec::new(),
            },
            &[],
        ),
        Publication::Committed(_)
    ));
    drop(store);
    let reader = SqliteStore::open(path).unwrap();
    let points = inventory(&reader);
    if verify_resume {
        let mut reopened = reader.begin(Some("map-graph")).unwrap();
        let global = compartment_global(&mut reopened, 1).unwrap().unwrap();
        let mut heap = Heap::for_initialization(&mut reopened);
        for (name, id) in [
            ("resumeIterator", iterator),
            ("resumeKey", key),
            ("resumeValue", value),
            ("resumeIndependent", independent),
            ("resumeMap", map),
            ("resumeCompleted", completed),
        ] {
            let name: Vec<u16> = name.encode_utf16().collect();
            heap.set_property(global, &name, &Value::Object(id))
                .unwrap();
        }
        let artifact = compile_artifact_for_profile(RESUME, PROFILE).unwrap();
        install_for_profile(&mut reopened, 1, &artifact, PROFILE).unwrap();
        assert!(matches!(
            evaluate(&mut reopened, 1, RESUME, 100_000).unwrap().1,
            Some(Evaluation::Completed(Value::Bool(true)))
        ));
        reopened.discard().unwrap();
    }
    MapFixture {
        points,
        map,
        iterator,
        key,
        value,
        independent,
        retired_key,
        retired_value,
        deleted_value,
        superseded_value,
        cycles: [cycle_a, cycle_b],
        completed,
        completed_map,
        completed_value,
    }
}

fn assert_point(
    points: &Points,
    result: &Reachability<'_>,
    point: &PointKey,
    reached: bool,
    unresolved: bool,
) {
    assert!(points.contains_key(point), "missing {point:?}");
    assert_eq!(result.reached.contains(&point), reached, "{point:?}");
    assert_eq!(result.unresolved.contains(&point), unresolved, "{point:?}");
}

#[test]
fn inventory_reaches_current_map_entries_through_live_iterator() {
    let fixture = checkpoint(true);
    let result = reach(&fixture.points);
    for id in [
        fixture.map,
        fixture.iterator,
        fixture.key,
        fixture.value,
        fixture.independent,
        fixture.completed,
    ] {
        assert_point(&fixture.points, &result, &heap_key(1, id, &[]), true, false);
    }
    for id in [
        fixture.retired_key,
        fixture.retired_value,
        fixture.deleted_value,
        fixture.superseded_value,
        fixture.cycles[0],
        fixture.cycles[1],
        fixture.completed_map,
        fixture.completed_value,
    ] {
        assert_point(
            &fixture.points,
            &result,
            &heap_key(1, id, &[]),
            false,
            false,
        );
    }
    for iterator in [fixture.iterator, fixture.completed] {
        assert_point(
            &fixture.points,
            &result,
            &heap_key(0x13, iterator, &[]),
            true,
            false,
        );
    }

    let current_entry = entry_key(fixture.map, 1, &Value::Object(fixture.key));
    let current_order = order_key(fixture.map, 1, REINSERTED_ORDINAL);
    for point in [
        current_entry,
        current_order,
        order_key(fixture.map, 1, INDEPENDENT_ORDINAL),
        entry_key(fixture.map, 1, &Value::Object(fixture.map)),
        order_key(fixture.map, 1, 4),
    ] {
        assert_point(&fixture.points, &result, &point, true, false);
    }
    assert!(!fixture.points.contains_key(&order_key(fixture.map, 1, 1)));
    for point in [
        entry_key(fixture.map, 0, &Value::Object(fixture.retired_key)),
        order_key(fixture.map, 0, 0),
    ] {
        assert_point(&fixture.points, &result, &point, false, false);
    }

    for depth in 0..16 {
        for (generation, reached) in [(0, false), (1, true)] {
            assert_point(
                &fixture.points,
                &result,
                &mask_key(fixture.map, generation, depth, 0),
                reached,
                false,
            );
        }
    }
    for (index, map) in fixture.cycles.into_iter().enumerate() {
        let other = fixture.cycles[1 - index];
        for point in [
            entry_key(map, 0, &Value::Object(other)),
            order_key(map, 0, 0),
            mask_key(map, 0, 0, 0),
        ] {
            assert_point(&fixture.points, &result, &point, false, false);
        }
    }

    let mut no_cursor_root = fixture.points.clone();
    let cursor_root = PointKey {
        space: Space::Root,
        key: b"heap:live-iterator".to_vec(),
    };
    assert_eq!(
        no_cursor_root.remove(&cursor_root),
        Some(encode_value(&Value::Object(fixture.iterator))),
    );
    let result = reach(&no_cursor_root);
    for id in [fixture.map, fixture.key, fixture.value] {
        assert_point(
            &no_cursor_root,
            &result,
            &heap_key(1, id, &[]),
            false,
            false,
        );
    }
    assert_point(
        &no_cursor_root,
        &result,
        &heap_key(1, fixture.independent, &[]),
        true,
        false,
    );
}

#[test]
fn inventory_does_not_follow_unproven_map_pairs_or_cursors() {
    let fixture = checkpoint(false);
    let entry = entry_key(fixture.map, 1, &Value::Object(fixture.key));
    let order = order_key(fixture.map, 1, REINSERTED_ORDINAL);
    let cursor = heap_key(0x13, fixture.iterator, &[]);
    let root_mask = mask_key(fixture.map, 1, 0, 0);
    let terminal_mask = mask_key(fixture.map, 1, 15, 0);

    for (removed_peer, survivor) in [(&order, &entry), (&entry, &order), (&root_mask, &entry)] {
        let mut damaged = fixture.points.clone();
        assert!(damaged.remove(removed_peer).is_some());
        let result = reach(&damaged);
        assert_point(&damaged, &result, survivor, false, true);
        for id in [fixture.key, fixture.value] {
            assert_point(&damaged, &result, &heap_key(1, id, &[]), false, false);
        }
    }

    let mut damaged = fixture.points.clone();
    let terminal = damaged.get_mut(&terminal_mask).unwrap();
    let mask = u16::from_be_bytes(terminal.as_slice().try_into().unwrap());
    assert_ne!(mask & (1 << INDEPENDENT_ORDINAL), 0);
    assert_ne!(mask & (1 << REINSERTED_ORDINAL), 0);
    terminal.copy_from_slice(&(mask & !(1 << REINSERTED_ORDINAL)).to_be_bytes());
    let result = reach(&damaged);
    assert_point(&damaged, &result, &entry, false, true);
    assert_point(&damaged, &result, &order, false, true);
    for id in [fixture.key, fixture.value] {
        assert_point(&damaged, &result, &heap_key(1, id, &[]), false, false);
    }
    // The other entry's complete path still proves its representation.
    let independent_order = order_key(fixture.map, 1, INDEPENDENT_ORDINAL);
    assert_point(&damaged, &result, &independent_order, true, false);

    let mut missing_cursor = fixture.points.clone();
    assert!(missing_cursor.remove(&cursor).is_some());
    let result = reach(&missing_cursor);
    assert_point(
        &missing_cursor,
        &result,
        &heap_key(1, fixture.iterator, &[]),
        true,
        true,
    );
    assert_point(
        &missing_cursor,
        &result,
        &heap_key(1, fixture.map, &[]),
        false,
        false,
    );

    for (next, target) in [
        (u64::MAX, fixture.map),
        (0, fixture.retired_value),
        (0, ObjectId::from_bytes(u64::MAX.to_be_bytes())),
    ] {
        let mut damaged = fixture.points.clone();
        let body = damaged.get_mut(&cursor).unwrap();
        body[1..9].copy_from_slice(&next.to_be_bytes());
        body[9..17].copy_from_slice(&target.to_bytes());
        let result = reach(&damaged);
        assert!(result.unresolved.contains(&&cursor));
        for id in [
            fixture.map,
            fixture.key,
            fixture.value,
            fixture.retired_value,
        ] {
            assert_point(&damaged, &result, &heap_key(1, id, &[]), false, false);
        }
    }
}

#[test]
fn inventory_map_traversal_is_bounded_by_present_records() {
    let fixture = checkpoint(false);
    let mut sparse = fixture.points;
    let header = heap_key(1, fixture.map, &[]);
    let cursor = heap_key(0x13, fixture.iterator, &[]);
    // Three present entries, plus the same finite masks and retired namespace.
    // Neither the allocated interval nor the cursor's frontier is enumerable.
    sparse.get_mut(&header).unwrap()[9..17].copy_from_slice(&u64::MAX.to_be_bytes());
    sparse.get_mut(&cursor).unwrap()[1..9].copy_from_slice(&u64::MAX.to_be_bytes());
    let result = reach(&sparse);
    for point in [
        header.clone(),
        cursor,
        heap_key(1, fixture.key, &[]),
        heap_key(1, fixture.value, &[]),
    ] {
        assert_point(&sparse, &result, &point, true, false);
    }

    // A misreported (but structurally valid) live count must also be compared
    // with present records directly, without iterating a synthetic population.
    sparse.get_mut(&header).unwrap()[1..9].copy_from_slice(&(u64::MAX - 1).to_be_bytes());
    let result = reach(&sparse);
    assert!(result.unresolved.contains(&&header));
}

#[test]
fn malformed_map_points_fail_local_decoding() {
    let fixture = checkpoint(false);
    let entry = entry_key(fixture.map, 1, &Value::Object(fixture.key));
    let order = order_key(fixture.map, 1, REINSERTED_ORDINAL);
    let cursor = heap_key(0x13, fixture.iterator, &[]);
    let mut long_cursor = cursor.clone();
    long_cursor.key.push(0);
    let mut short_order = order.clone();
    short_order.key.pop();
    let negative_zero_key = entry_key(fixture.map, 1, &Value::Number(-0.0));

    for (key, body) in [
        (long_cursor, fixture.points[&cursor].clone()),
        (cursor, vec![0, 0]),
        (short_order, fixture.points[&order].clone()),
        (negative_zero_key, fixture.points[&entry].clone()),
        (entry.clone(), fixture.points[&entry][..8].to_vec()),
        (mask_key(fixture.map, 1, 16, 0), vec![0, 1]),
        (mask_key(fixture.map, 1, 0, 1), vec![0, 1]),
        (mask_key(fixture.map, 1, 0, 0), vec![0, 0]),
    ] {
        let error = classify_point(OBJECT_METHODS_FORMAT, &key, &body).unwrap_err();
        assert_eq!(error.kind, StoreErrorKind::Corrupt, "{key:?}");
    }
}
