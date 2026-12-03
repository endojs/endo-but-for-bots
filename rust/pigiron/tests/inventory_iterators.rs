#![forbid(unsafe_code)]
#![cfg(all(
    feature = "native-sqlite",
    feature = "conformance-cli",
    not(target_arch = "wasm32")
))]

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
    store::{
        NextHead, PointKey, Publication, Space, StoreErrorKind, StoreGroup, OBJECT_METHODS_FORMAT,
    },
    vm::{compartment_global, create_object_methods_compartment, evaluate, Endowment, Evaluation},
};

const PROFILE: ScriptProfile = ScriptProfile::ObjectMethods;
const REVISION: &str = "iterator-inventory";
type Points = BTreeMap<PointKey, Vec<u8>>;

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        loop {
            let path = std::env::temp_dir().join(format!(
                "pigiron-inventory-iterators-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed),
            ));
            match fs::create_dir(&path) {
                Ok(()) => return Self(path),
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
            InventoryProgress::Deferred => panic!("unexpected iterator inventory deferral"),
        }
    }
    assert_eq!(store.snapshot().unwrap().unwrap(), head);
    points
}

fn guest(group: &mut impl StoreGroup, source: &str) -> Value {
    let artifact = compile_artifact_for_profile(source, PROFILE).unwrap();
    install_for_profile(group, 1, &artifact, PROFILE).unwrap();
    match evaluate(group, 1, source, 500_000).unwrap().1 {
        Some(Evaluation::Completed(value)) => value,
        result => panic!("unexpected guest completion {result:?}"),
    }
}

fn checkpoint<const N: usize>(
    scratch: &Scratch,
    source: &str,
    roots: &[usize],
    endowments: &[Endowment],
) -> (SqliteStore, [ObjectId; N]) {
    let path = scratch.0.join("store.sqlite");
    let writer = SqliteStore::open(&path).unwrap();
    let mut group = writer.begin(None).unwrap();
    create_object_methods_compartment(&mut group, 1, endowments).unwrap();
    let Value::Object(result) = guest(&mut group, source) else {
        panic!("expected guest result array");
    };
    let mut heap = Heap::for_initialization(&mut group);
    let ids = core::array::from_fn(|index| {
        let name: Vec<u16> = index.to_string().encode_utf16().collect();
        let Value::Object(id) = heap.get_property(result, &name).unwrap() else {
            panic!("missing object at result index {index}");
        };
        id
    });
    for &index in roots {
        heap.set_root(&format!("witness-{index}"), &Value::Object(ids[index]))
            .unwrap();
    }
    assert!(matches!(
        group.commit(
            NextHead {
                revision: REVISION.into(),
                format_version: OBJECT_METHODS_FORMAT.into(),
                consumer: Vec::new(),
            },
            &[]
        ),
        Publication::Committed(_)
    ));
    drop(writer);
    (SqliteStore::open(path).unwrap(), ids)
}

fn key(tag: u8, owner: ObjectId) -> PointKey {
    PointKey {
        space: Space::Heap,
        key: [&[tag][..], &owner.to_bytes()].concat(),
    }
}

fn chunk(tag: u8, owner: ObjectId, index: u32) -> PointKey {
    let mut point = key(tag, owner);
    point.key.extend(index.to_be_bytes());
    point
}

fn reach(points: &Points) -> Reachability<'_> {
    classify_reachability(
        OBJECT_METHODS_FORMAT,
        points.iter().map(|(key, body)| (key, body.as_slice())),
    )
    .unwrap()
}

fn reached(result: &Reachability<'_>, key: PointKey) {
    assert!(result.reached.contains(&&key), "{key:?}");
    assert!(!result.unresolved.contains(&&key), "{key:?}");
}

fn dead(points: &Points, result: &Reachability<'_>, key: PointKey) {
    assert!(points.contains_key(&key), "{key:?}");
    assert!(!result.reached.contains(&&key), "{key:?}");
    assert!(!result.unresolved.contains(&&key), "{key:?}");
}

const ARRAY_SOURCE: &str = r#"
    'use strict';
    (function (getLength) {
        const values = Array.prototype.values;
        const retained = {};
        const proto = {1: retained};
        const receiver = Object.create(proto);
        receiver.n = 2;
        Object.defineProperty(receiver, 'length', { get: getLength });
        receiver[0] = 1;
        const live = values.call(receiver);
        if (live.next().value !== 1) throw 'wrong initial yield';
        receiver.n = 0;

        const former = {length: 0};
        const completed = values.call(former);
        if (!completed.next().done) throw 'expected completed iterator';
        const boxed = values.call('boxed');
        const bytes = new Uint8Array(1);
        bytes[0] = 7;
        const viewIterator = values.call(bytes);
        const intrinsicIterator = values.call(Object);
        const endowmentIterator = values.call(emit);
        return [live, receiver, proto, retained, completed, former, boxed,
            viewIterator, bytes, intrinsicIterator, endowmentIterator];
    })(function () { return this.n; });
"#;

#[test]
fn reopened_array_cursors_keep_generic_receivers_and_ignore_current_length() {
    let scratch = Scratch::new();
    let (
        reader,
        [live, receiver, proto, retained, completed, former, boxed, view_iter, view, intrinsic_iter, endowment_iter],
    ) = checkpoint(
        &scratch,
        ARRAY_SOURCE,
        &[0, 4, 6, 7, 9, 10],
        &[Endowment {
            name: "emit".into(),
            tag: 91,
        }],
    );
    let points = inventory(&reader);
    let result = reach(&points);
    for id in [
        live,
        receiver,
        proto,
        retained,
        completed,
        boxed,
        view_iter,
        view,
        intrinsic_iter,
        endowment_iter,
    ] {
        reached(&result, key(1, id));
    }
    for id in [
        live,
        completed,
        boxed,
        view_iter,
        intrinsic_iter,
        endowment_iter,
    ] {
        reached(&result, key(0x11, id));
    }
    assert_eq!(points[&key(0x11, completed)], [0]);
    dead(&points, &result, key(1, former));
    let live_cursor = key(0x11, live);
    assert_eq!(&points[&live_cursor][1..9], &1_u64.to_be_bytes());
    let wrapper = ObjectId::from_bytes(points[&key(0x11, boxed)][10..18].try_into().unwrap());
    reached(&result, key(1, wrapper));
    reached(&result, chunk(0x10, wrapper, 0));
    let buffer = ObjectId::from_bytes(points[&key(1, view)][1..9].try_into().unwrap());
    reached(&result, key(1, buffer));
    reached(&result, chunk(5, buffer, 0));

    let mut sparse = points.clone();
    sparse.get_mut(&live_cursor).unwrap()[1..9].copy_from_slice(&((1_u64 << 53) - 1).to_be_bytes());
    let result = reach(&sparse);
    reached(&result, live_cursor.clone());
    reached(&result, key(1, receiver));

    let mut dangling = points.clone();
    dangling.get_mut(&live_cursor).unwrap()[10..18].copy_from_slice(&u64::MAX.to_be_bytes());
    let result = reach(&dangling);
    assert!(result.unresolved.contains(&&live_cursor));
    dead(&dangling, &result, key(1, receiver));
    dead(&dangling, &result, key(1, retained));

    let mut missing = points.clone();
    missing.remove(&live_cursor).unwrap();
    let result = reach(&missing);
    assert!(result.unresolved.contains(&&key(1, live)));
    dead(&missing, &result, key(1, receiver));

    let mut invalid_index = points[&live_cursor].clone();
    invalid_index[1..9].copy_from_slice(&(1_u64 << 53).to_be_bytes());
    let invalid_receiver = [
        &points[&live_cursor][..9],
        &encode_value(&Value::Number(1.0)),
    ]
    .concat();
    for (point, bytes) in [
        (live_cursor.clone(), invalid_index),
        (live_cursor.clone(), invalid_receiver),
        (live_cursor.clone(), vec![2]),
        (live_cursor, vec![1; 9]),
        (key(1, live), vec![0x0a, 3]),
    ] {
        assert_eq!(
            classify_point(OBJECT_METHODS_FORMAT, &point, &bytes)
                .unwrap_err()
                .kind,
            StoreErrorKind::Corrupt
        );
    }
}

fn string_setup() -> String {
    format!(
        r#"
        'use strict';
        (function () {{
            const text = '{}\uD83D\uDE00\uD800X\uDC00';
            const converted = {{ toString: function () {{ return text; }} }};
            const wrap = new String(text);
            function advance(count) {{
                const iterator = String.prototype[Symbol.iterator].call(converted);
                for (let i = 0; i < count; i++) iterator.next();
                return iterator;
            }}
            return [advance(255), advance(256), advance(259), advance(260), converted,
                wrap, new String('')];
        }})();
        "#,
        "a".repeat(255),
    )
}

#[test]
fn reopened_string_iterators_and_wrappers_keep_their_own_required_chunks() {
    let scratch = Scratch::new();
    let (reader, [before, after, end, completed, converted, wrap, empty_wrap]) =
        checkpoint(&scratch, &string_setup(), &[0, 1, 2, 3, 5, 6], &[]);
    let points = inventory(&reader);
    let result = reach(&points);
    for iterator in [before, after, end, completed] {
        reached(&result, key(1, iterator));
        reached(&result, key(0x14, iterator));
    }
    dead(&points, &result, key(1, converted));
    reached(&result, key(1, wrap));
    reached(&result, key(1, empty_wrap));
    assert!(!points.contains_key(&chunk(0x10, empty_wrap, 0)));

    for index in 0..2 {
        let source = chunk(0x15, before, index);
        let data = chunk(0x10, wrap, index);
        assert_eq!(points[&source], points[&data]);
        reached(&result, source);
        reached(&result, data);
    }
    assert!(!points.contains_key(&chunk(0x15, after, 0)));
    reached(&result, chunk(0x15, after, 1));
    for iterator in [end, completed] {
        assert!(!points.contains_key(&chunk(0x15, iterator, 0)));
        assert!(!points.contains_key(&chunk(0x15, iterator, 1)));
    }
    assert_eq!(points[&key(0x14, completed)], [0]);
    assert_eq!(&points[&key(0x14, end)][5..9], &260_u32.to_be_bytes());

    let mut resumed = reader.begin(Some(REVISION)).unwrap();
    let global = compartment_global(&mut resumed, 1).unwrap().unwrap();
    let name: Vec<u16> = "resumeString".encode_utf16().collect();
    Heap::for_initialization(&mut resumed)
        .set_property(global, &name, &Value::Object(before))
        .unwrap();
    assert_eq!(
        guest(
            &mut resumed,
            r#"
            'use strict';
            resumeString.next().value === '\uD83D\uDE00'
                && resumeString.next().value === '\uD800'
                && resumeString.next().value === 'X'
                && resumeString.next().value === '\uDC00'
                && resumeString.next().done;
        "#
        ),
        Value::Bool(true),
    );
    resumed.discard().unwrap();

    let cursor = key(0x14, before);
    let lookbehind = chunk(0x15, before, 0);
    let suffix = chunk(0x15, before, 1);
    let wrapper_data = chunk(0x10, wrap, 0);
    let mut split = points.clone();
    split.get_mut(&cursor).unwrap()[5..9].copy_from_slice(&256_u32.to_be_bytes());
    let result = reach(&split);
    assert!(result.unresolved.contains(&&cursor));
    assert!(!result.reached.contains(&&lookbehind));
    assert!(!result.reached.contains(&&suffix));
    reached(&result, wrapper_data.clone());

    split.remove(&lookbehind).unwrap();
    let result = reach(&split);
    assert!(result.unresolved.contains(&&cursor));
    assert!(!result.reached.contains(&&suffix));
    reached(&result, wrapper_data.clone());

    let mut missing_suffix = points.clone();
    missing_suffix.remove(&suffix).unwrap();
    let result = reach(&missing_suffix);
    assert!(result.unresolved.contains(&&key(1, before)));
    reached(&result, cursor.clone());
    reached(&result, lookbehind);
    reached(&result, wrapper_data);

    let mut damaged = points.clone();
    for point in [
        chunk(0x15, after, 0),
        chunk(0x15, completed, 0),
        chunk(0x15, wrap, 0),
        chunk(0x10, before, 0),
        chunk(0x10, wrap, 255),
    ] {
        assert!(damaged.insert(point.clone(), vec![0, 0]).is_none());
        let result = reach(&damaged);
        assert!(result.unresolved.contains(&&point), "{point:?}");
        assert!(!result.reached.contains(&&point), "{point:?}");
        damaged.remove(&point);
    }
    let final_data = chunk(0x10, wrap, 1);
    damaged.get_mut(&final_data).unwrap().truncate(2);
    let result = reach(&damaged);
    assert!(result.unresolved.contains(&&final_data));
    assert!(!result.reached.contains(&&final_data));

    for (point, bytes) in [
        (chunk(0x15, before, 1), vec![0]),
        (chunk(0x10, wrap, 0), vec![0; 514]),
        (chunk(0x10, wrap, u32::MAX), vec![0, 0]),
        (key(0x14, before), vec![1; 8]),
        (
            key(0x14, before),
            [
                vec![1],
                1_u32.to_be_bytes().to_vec(),
                2_u32.to_be_bytes().to_vec(),
            ]
            .concat(),
        ),
    ] {
        assert_eq!(
            classify_point(OBJECT_METHODS_FORMAT, &point, &bytes)
                .unwrap_err()
                .kind,
            StoreErrorKind::Corrupt
        );
    }
}
