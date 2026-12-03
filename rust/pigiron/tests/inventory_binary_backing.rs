#![forbid(unsafe_code)]
#![cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]

use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::PathBuf,
    sync::atomic::{AtomicUsize, Ordering},
};

use pigiron::{
    heap::{Heap, ObjectId, ObjectKind, Value},
    sqlite::{
        classify_point, classify_reachability, InventoryBudget, InventoryProgress, PointRole,
        Reachability, SqliteStore,
    },
    store::{NextHead, PointKey, Publication, Space, StoreErrorKind, OBJECT_METHODS_FORMAT},
    vm::create_object_methods_compartment,
};

const PAGE: u32 = 4096;

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "pigiron-inventory-binary-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

fn heap_key(tag: u8, id: ObjectId) -> PointKey {
    PointKey {
        space: Space::Heap,
        key: [&[tag][..], &id.to_bytes()].concat(),
    }
}

fn page_key(id: ObjectId, index: u32) -> PointKey {
    let mut key = heap_key(5, id);
    key.key.extend(index.to_be_bytes());
    key
}

fn view_body(buffer: ObjectId, offset: u32, length: u32) -> Vec<u8> {
    [
        &[5_u8][..],
        &buffer.to_bytes(),
        &offset.to_be_bytes(),
        &length.to_be_bytes(),
    ]
    .concat()
}

type Points = BTreeMap<PointKey, Vec<u8>>;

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
            InventoryProgress::Deferred => panic!("unexpected binary inventory deferral"),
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

#[test]
fn native_binary_backing_graph_uses_present_pages_and_typed_owners() {
    let scratch = Scratch::new();
    let path = scratch.0.join("checkpoint.sqlite");
    let store = SqliteStore::open(&path).unwrap();
    let mut group = store.begin(None).unwrap();
    create_object_methods_compartment(&mut group, 1, &[]).unwrap();

    let mut heap = Heap::for_initialization(&mut group);
    let whole = heap.allocate_uint8_array(3 * PAGE + 1).unwrap();
    let buffer = heap.uint8_view(whole).unwrap().buffer;
    let alias_a = heap.uint8_subarray(whole, 0, 2).unwrap();
    let alias_b = heap.uint8_subarray(whole, 1, 3).unwrap();
    for (name, id) in [("alias-a", alias_a), ("alias-b", alias_b)] {
        heap.set_root(name, &Value::Object(id)).unwrap();
    }
    for (address, byte) in [(1, 7), (2 * PAGE, 8), (3 * PAGE, 9)] {
        heap.uint8_set(whole, address, byte).unwrap();
    }
    assert_eq!(heap.uint8_get(alias_a, 1).unwrap(), Some(7));
    assert_eq!(heap.uint8_get(alias_b, 0).unwrap(), Some(7));
    assert_eq!(heap.uint8_get(whole, PAGE).unwrap(), Some(0));

    let direct_view = heap.allocate_uint8_array(PAGE + 1).unwrap();
    let direct = heap.uint8_view(direct_view).unwrap().buffer;
    heap.uint8_set(direct_view, PAGE, 10).unwrap();
    heap.set_root("direct-buffer", &Value::Object(direct))
        .unwrap();

    let detached_view = heap.allocate_uint8_array(PAGE + 1).unwrap();
    let detached = heap.uint8_view(detached_view).unwrap().buffer;
    heap.uint8_set(detached_view, PAGE, 11).unwrap();
    let wrong_kind = heap.allocate(ObjectKind::Ordinary).unwrap();
    assert!(matches!(
        group.commit(
            NextHead {
                revision: "binary-graph".into(),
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
    let expected = BTreeSet::from([
        page_key(buffer, 0),
        page_key(buffer, 2),
        page_key(buffer, 3),
        page_key(direct, 1),
    ]);
    let result = reach(&points);
    let reached_pages = result
        .reached
        .iter()
        .filter(|key| key.space == Space::Heap && key.key.first() == Some(&5))
        .copied()
        .cloned()
        .collect::<BTreeSet<_>>();
    assert_eq!(reached_pages, expected);
    for key in &expected {
        assert!(!result.unresolved.contains(&key));
        assert!(!matches!(
            classify_point(OBJECT_METHODS_FORMAT, key, &points[key]).unwrap(),
            PointRole::Unclassified
        ));
    }
    for (id, reached) in [
        (alias_a, true),
        (alias_b, true),
        (buffer, true),
        (direct, true),
        (whole, false),
        (direct_view, false),
        (detached, false),
    ] {
        let key = heap_key(1, id);
        assert!(points.contains_key(&key));
        assert_eq!(result.reached.contains(&&key), reached);
        assert!(!result.unresolved.contains(&&key));
    }
    let detached_page = page_key(detached, 1);
    assert_eq!(points[&detached_page][0], 11);
    assert!(!result.reached.contains(&&detached_page));
    assert!(!result.unresolved.contains(&&detached_page));
    for hole in [page_key(buffer, 1), page_key(direct, 0)] {
        assert!(!points.contains_key(&hole));
        assert!(!result.reached.contains(&&hole));
        assert!(!result.unresolved.contains(&&hole));
    }

    let partial = page_key(buffer, 3);
    assert_eq!(points[&partial].len(), PAGE as usize);
    assert_eq!(points[&partial][0], 9);
    assert!(points[&partial][1..].iter().all(|&byte| byte == 0));

    let mut accepted = points.clone();
    accepted.get_mut(&partial).unwrap()[PAGE as usize - 1] = 99;
    accepted.get_mut(&page_key(buffer, 2)).unwrap().fill(0);
    let accepted_result = reach(&accepted);
    for key in [&partial, &page_key(buffer, 2)] {
        assert!(accepted_result.reached.contains(&key));
        assert!(!accepted_result.unresolved.contains(&key));
    }

    let missing = ObjectId::from_bytes(u64::MAX.to_be_bytes());
    let mut damaged = points.clone();
    let invalid_pages = [
        page_key(missing, 0),
        page_key(wrong_kind, 0),
        page_key(buffer, 4),
        page_key(buffer, u32::MAX),
    ];
    for key in &invalid_pages {
        assert!(damaged
            .insert(key.clone(), vec![42; PAGE as usize])
            .is_none());
    }
    let damaged_result = reach(&damaged);
    for key in &invalid_pages {
        assert!(damaged_result.unresolved.contains(&key));
        assert!(!damaged_result.reached.contains(&key));
    }
    assert!(!damaged_result.reached.contains(&&heap_key(1, wrong_kind)));

    let alias_header = heap_key(1, alias_a);
    for bytes in [
        view_body(wrong_kind, 0, 2),
        view_body(missing, 0, 2),
        view_body(detached, PAGE + 1, 1),
        view_body(buffer, 3 * PAGE + 1, 1),
        view_body(buffer, 3 * PAGE + 2, 0),
    ] {
        let mut damaged = points.clone();
        damaged.insert(alias_header.clone(), bytes);
        let damaged_result = reach(&damaged);
        assert!(damaged_result.unresolved.contains(&&alias_header));
        assert!(!damaged_result.reached.contains(&&heap_key(1, wrong_kind)));
        assert!(!damaged_result.reached.contains(&&heap_key(1, detached)));
        assert!(!damaged_result.reached.contains(&&detached_page));
    }
    let mut boundary = points.clone();
    boundary.insert(alias_header.clone(), view_body(buffer, 3 * PAGE + 1, 0));
    let boundary_result = reach(&boundary);
    assert!(boundary_result.reached.contains(&&alias_header));
    assert!(!boundary_result.unresolved.contains(&&alias_header));

    let mut short_key = partial.clone();
    short_key.key.pop();
    let mut long_key = partial.clone();
    long_key.key.push(0);
    for (key, body) in [
        (short_key, vec![0; PAGE as usize]),
        (long_key, vec![0; PAGE as usize]),
        (
            page_key(ObjectId::from_bytes([0; 8]), 0),
            vec![0; PAGE as usize],
        ),
        (partial.clone(), vec![0; PAGE as usize - 1]),
        (partial, vec![0; PAGE as usize + 1]),
        (alias_header, view_body(buffer, u32::MAX, 1)),
    ] {
        let error = classify_point(OBJECT_METHODS_FORMAT, &key, &body).unwrap_err();
        assert_eq!(error.kind, StoreErrorKind::Corrupt, "{key:?}");
    }
}
