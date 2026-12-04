use super::*;
use crate::{
    heap::{test_trace::Traced, ObjectKind},
    store::{MemoryStore, Store, StoreErrorKind},
};
use std::collections::BTreeMap;

const SOURCE: &[u16] = &[0x61];
const FLAGS: &[u8] = b"ig";
const GOLDEN_HEADER: &[u8] = &[1, 0, 0, 0, 1, 2, b'i', b'g'];
const GOLDEN_SOURCE: &[u8] = &[0, 0x61];

fn create(heap: &mut Heap<'_, impl StoreGroup>, source: &[u16]) -> ObjectId {
    let reservation = heap.reserve_regexp(Value::Null).unwrap();
    let id = heap.install_regexp(reservation, source, FLAGS).unwrap();
    heap.set_property(id, LAST_INDEX, &Value::Number(0.0))
        .unwrap();
    id
}

#[test]
fn exact_companion_keys_and_records_and_bounded_reads() {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    group.enable_regexp_format().unwrap();
    let mut group = Traced::new(group);
    group.begin_delivery().unwrap();
    let id = create(&mut Heap::new(&mut group), SOURCE);
    assert_eq!(id.to_bytes(), 1_u64.to_be_bytes());
    let keys = [
        PointKey {
            space: Space::Heap,
            key: b"\x01\0\0\0\0\0\0\0\x01".to_vec(),
        },
        PointKey {
            space: Space::Heap,
            key: b"script-regexp/\0\0\0\0\0\0\0\x01".to_vec(),
        },
        PointKey {
            space: Space::Heap,
            key: b"script-regexp-source/\0\0\0\0\0\0\0\x01".to_vec(),
        },
        PointKey {
            space: Space::Heap,
            key: b"\x02\0\0\0\0\0\0\0\x01\0l\0a\0s\0t\0I\0n\0d\0e\0x".to_vec(),
        },
    ];
    assert_eq!(
        group.read(&keys).unwrap(),
        [
            Some(vec![0x21]),
            Some(GOLDEN_HEADER.to_vec()),
            Some(GOLDEN_SOURCE.to_vec()),
            Some(vec![0x0a, 1, 4, 0, 0, 0, 0, 0, 0, 0, 0]),
        ]
    );

    group.reset();
    let mut work = Vec::new();
    let data = Heap::new(&mut group)
        .regexp_data(id, |charge| {
            work.push(charge);
            Ok::<_, StoreError>(())
        })
        .unwrap();
    assert_eq!(
        data,
        RegExpData {
            source: SOURCE.to_vec(),
            flags: FLAGS.to_vec()
        }
    );
    assert_eq!(work, [1, 1]);
    assert_eq!(
        group.reads,
        [
            (keys[0].clone(), 25),
            (keys[1].clone(), 14),
            (keys[2].clone(), 2)
        ]
    );

    group.reset();
    assert_eq!(Heap::new(&mut group).regexp_flags(id).unwrap(), FLAGS);
    assert_eq!(group.reads, [(keys[0].clone(), 25), (keys[1].clone(), 14)]);

    let empty = create(&mut Heap::new(&mut group), &[]);
    assert_eq!(
        group.read(&[point(SOURCE_PREFIX, empty)]).unwrap(),
        [Some(vec![])]
    );
    group.reset();
    let mut work = Vec::new();
    let empty_source = Heap::new(&mut group)
        .regexp_data(empty, |charge| {
            work.push(charge);
            Ok::<_, StoreError>(())
        })
        .unwrap();
    assert!(empty_source.source.is_empty());
    assert_eq!(work, [1, 0]);
    assert_eq!(group.reads.last(), Some(&(point(SOURCE_PREFIX, empty), 0)));
}

#[test]
fn invalid_headers_and_stopped_meters_do_not_read_source() {
    let store = MemoryStore::new();
    let fixture = || {
        let mut group = store.begin(None).unwrap();
        group.enable_regexp_format().unwrap();
        let mut group = Traced::new(group);
        group.begin_delivery().unwrap();
        let id = create(&mut Heap::new(&mut group), SOURCE);
        (group, id)
    };
    for malformed in [
        vec![0, 0, 0, 0, 1, 0],
        vec![1, 0, 1, 0, 1, 0],
        vec![1, 0, 0, 0, 1, 2, b'g'],
        vec![1, 0, 0, 0, 1, 2, b'g', b'g'],
        vec![1, 0, 0, 0, 1, 2, b'u', b'v'],
        vec![1, 0, 0, 0, 1, 1, 0xff],
        vec![1; 15],
    ] {
        let (mut group, id) = fixture();
        group
            .stage(&[Change::Put(point(HEADER_PREFIX, id), malformed)], &[])
            .unwrap();
        group.reset();
        let error = Heap::new(&mut group)
            .regexp_data(id, |_| Ok::<_, StoreError>(()))
            .unwrap_err();
        assert_eq!(error.kind, StoreErrorKind::Corrupt);
        assert_eq!(group.reads.len(), 2);
    }
    let (mut group, id) = fixture();
    for allowed in 0..=1 {
        group.reset();
        let mut debits = 0;
        let error = Heap::new(&mut group)
            .regexp_data(id, |_| {
                if debits == allowed {
                    return Err(corrupt("test meter stopped"));
                }
                debits += 1;
                Ok(())
            })
            .unwrap_err();
        assert_eq!(error.diagnostic, "test meter stopped");
        assert_eq!(group.reads.len(), 1 + allowed);
    }
    for malformed in [vec![0], vec![0, 0x61, 0]] {
        group
            .stage(&[Change::Put(point(SOURCE_PREFIX, id), malformed)], &[])
            .unwrap();
        assert_eq!(
            Heap::new(&mut group)
                .regexp_data(id, |_| Ok::<_, StoreError>(()))
                .unwrap_err()
                .kind,
            StoreErrorKind::Corrupt,
        );
    }
}

#[test]
fn snapshot_validation_requires_a_complete_pair_and_ordinary_descriptor() {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    group.enable_regexp_format().unwrap();
    group.begin_delivery().unwrap();
    let mut heap = Heap::new(&mut group);
    let id = create(&mut heap, SOURCE);
    let profile = heap.script_profile();
    let last_index = property_key(id, LAST_INDEX);
    let mut keys = vec![
        PointKey {
            space: Space::Allocation,
            key: OBJECT_ALLOCATION_KEY.to_vec(),
        },
        object_key(id, 1),
        point(HEADER_PREFIX, id),
        point(SOURCE_PREFIX, id),
        last_index.clone(),
        enumerable_key(last_index.clone()),
    ];
    keys.extend(first_property_index_keys(id, &last_index));
    let snapshot: BTreeMap<_, _> = keys
        .iter()
        .cloned()
        .zip(group.read(&keys).unwrap().into_iter().map(Option::unwrap))
        .collect();
    let mut calls = 0;
    validate_points(&snapshot, profile, |source, flags| {
        calls += 1;
        assert_eq!(source, SOURCE);
        assert_eq!(flags, FLAGS);
        Ok(())
    })
    .unwrap();
    assert_eq!(calls, 1);
    let fail = corrupt("pattern validation failed");
    assert_eq!(
        validate_points(&snapshot, profile, |_, _| Err(fail.clone())),
        Err(fail)
    );
    assert_eq!(
        validate_points(
            &snapshot,
            ScriptProfile::AsyncGenerators,
            |_, _| unreachable!()
        )
        .unwrap_err()
        .kind,
        StoreErrorKind::Corrupt,
    );
    for key in &keys {
        let mut broken = snapshot.clone();
        broken.remove(key);
        assert_eq!(
            validate_points(&broken, profile, |_, _| unreachable!())
                .unwrap_err()
                .kind,
            StoreErrorKind::Corrupt
        );
    }
    for (key, record) in [
        (keys[0].clone(), 0_u64.to_be_bytes().to_vec()),
        (keys[1].clone(), vec![1]),
        (keys[1].clone(), vec![OBJECT_TAG, 0]),
        (
            keys[4].clone(),
            OwnProperty::encode_data(&Value::Undefined, true, true, false),
        ),
        (
            keys[4].clone(),
            OwnProperty::encode_data(&Value::Undefined, true, false, true),
        ),
        (
            keys[4].clone(),
            OwnProperty::encode_accessor(None, None, false, false),
        ),
        (
            point(HEADER_PREFIX, ObjectId::from_bytes(0_u64.to_be_bytes())),
            GOLDEN_HEADER.to_vec(),
        ),
        (
            point(SOURCE_PREFIX, ObjectId::from_bytes(2_u64.to_be_bytes())),
            GOLDEN_SOURCE.to_vec(),
        ),
    ] {
        let mut broken = snapshot.clone();
        broken.insert(key, record);
        assert_eq!(
            validate_points(&broken, profile, |_, _| Ok(()))
                .unwrap_err()
                .kind,
            StoreErrorKind::Corrupt
        );
    }
    let mut key = point(HEADER_PREFIX, id);
    key.key.push(0);
    let mut broken = snapshot;
    broken.insert(key, GOLDEN_HEADER.to_vec());
    assert_eq!(
        validate_points(&broken, profile, |_, _| unreachable!())
            .unwrap_err()
            .kind,
        StoreErrorKind::Corrupt
    );
}

#[test]
fn abandoned_private_reservation_leaves_nested_allocation_intact() {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    group.enable_regexp_format().unwrap();
    group.begin_delivery().unwrap();
    let mut heap = Heap::new(&mut group);
    let outer = heap.reserve_regexp(Value::Null).unwrap();
    let outer_id = outer.id;
    let nested = create(&mut heap, SOURCE);
    drop(outer);
    let after = create(&mut heap, SOURCE);
    assert!(outer_id < nested && nested < after);
    assert_eq!(
        heap.kind(outer_id).unwrap_err().kind,
        StoreErrorKind::Corrupt
    );
    assert_eq!(heap.kind(nested).unwrap(), ObjectKind::RegExp);
    assert_eq!(heap.kind(after).unwrap(), ObjectKind::RegExp);
}

#[cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]
#[test]
fn sqlite_restart_preserves_brand_and_descriptor_and_discards_delivery() {
    use crate::{
        sqlite::SqliteStore,
        store::{NextHead, Publication},
    };
    use std::{env, fs, path::PathBuf, process::Command};

    const CHILD_PATH: &str = "PIGIRON_REGEXP_HEAP_RESTART_PATH";
    let regexp = ObjectId::from_bytes(1_u64.to_be_bytes());
    let saved = ObjectId::from_bytes(2_u64.to_be_bytes());
    let discarded = ObjectId::from_bytes(3_u64.to_be_bytes());

    if let Some(path) = env::var_os(CHILD_PATH) {
        let store = SqliteStore::open(path).unwrap();
        let mut group = store.begin(Some("1")).unwrap();
        let mut heap = Heap::new(&mut group);
        assert_eq!(heap.kind(regexp).unwrap(), ObjectKind::RegExp);
        assert_eq!(heap.prototype_override(regexp).unwrap(), Some(Value::Null));
        assert!(!heap.is_extensible(regexp).unwrap());
        let last_index = heap.own_property(regexp, LAST_INDEX).unwrap().unwrap();
        assert!(!last_index.writable() && !last_index.configurable() && !last_index.enumerable());
        assert_eq!(last_index.into_data(), Some(Value::Object(saved)));
        assert_eq!(heap.get_root("retained").unwrap(), Value::Object(regexp));
        assert_eq!(heap.own_key_count(regexp).unwrap(), 1);
        assert_eq!(heap.kind(saved).unwrap(), ObjectKind::Ordinary);
        assert_eq!(
            heap.kind(discarded).unwrap_err().kind,
            StoreErrorKind::Corrupt
        );
        let data = heap
            .regexp_data(regexp, |_| Ok::<_, StoreError>(()))
            .unwrap();
        assert_eq!(data.source, SOURCE);
        assert_eq!(data.flags, FLAGS);
        assert_eq!(
            group
                .read(&[
                    point(HEADER_PREFIX, discarded),
                    point(SOURCE_PREFIX, discarded)
                ])
                .unwrap(),
            [None, None],
        );
        return;
    }

    struct Fixture(PathBuf);
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    let dir = env::temp_dir().join(format!("pigiron-regexp-heap-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let fixture = Fixture(dir);
    let path = fixture.0.join("heap.sqlite");
    {
        let store = SqliteStore::open(&path).unwrap();
        let mut group = store.begin(None).unwrap();
        group.enable_regexp_format().unwrap();
        group.begin_delivery().unwrap();
        let mut heap = Heap::new(&mut group);
        assert_eq!(create(&mut heap, SOURCE), regexp);
        assert_eq!(heap.allocate(ObjectKind::Ordinary).unwrap(), saved);
        assert!(heap
            .define_data_property(
                regexp,
                LAST_INDEX,
                &Value::Object(saved),
                false,
                false,
                false
            )
            .unwrap());
        heap.prevent_extensions(regexp).unwrap();
        heap.set_root("retained", &Value::Object(regexp)).unwrap();
        group.finish_delivery().unwrap();

        group.begin_delivery().unwrap();
        let mut heap = Heap::new(&mut group);
        assert_eq!(create(&mut heap, &[0xd800]), discarded);
        heap.set_root("retained", &Value::Object(discarded))
            .unwrap();
        group.discard_delivery().unwrap();
        let format_version = group.checkpoint_format().to_owned();
        assert!(matches!(
            group.commit(
                NextHead {
                    revision: "1".into(),
                    format_version,
                    consumer: vec![]
                },
                &[]
            ),
            Publication::Committed(_)
        ));
    }
    let status = Command::new(env::current_exe().unwrap())
        .args(["--exact", "heap::regexp::tests::sqlite_restart_preserves_brand_and_descriptor_and_discards_delivery"])
        .env(CHILD_PATH, path)
        .status().unwrap();
    assert!(status.success());
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn memory_profile_64_validates_changed_regexp_points_before_publication() {
    use crate::store::{NextHead, Publication, REGEXP_MODIFIERS_FORMAT};

    let store = MemoryStore::new();
    let publish = |group: crate::store::memory::MemoryGroup<'_>, revision: &str| {
        group.commit(
            NextHead {
                revision: revision.into(),
                format_version: REGEXP_MODIFIERS_FORMAT.into(),
                consumer: Vec::new(),
            },
            &[],
        )
    };
    let original = "(?i-:)";
    let source = |pattern: &str| pattern.encode_utf16().flat_map(u16::to_be_bytes).collect();
    let mut group = store.begin(None).unwrap();
    group.enable_regexp_modifiers_format().unwrap();
    group.begin_delivery().unwrap();
    let id = create(
        &mut Heap::new(&mut group),
        &original.encode_utf16().collect::<Vec<_>>(),
    );
    group.finish_delivery().unwrap();
    assert!(matches!(
        publish(group, "original"),
        Publication::Committed(_)
    ));

    let source_key = point(SOURCE_PREFIX, id);
    let header_key = point(HEADER_PREFIX, id);
    let brand_key = object_key(id, 1);
    let last_index = property_key(id, LAST_INDEX);
    let head = store.snapshot().unwrap().unwrap();
    for change in [
        Change::Put(source_key.clone(), source("(?ii:)")),
        Change::Delete(source_key.clone()),
        Change::Delete(header_key),
        Change::Delete(brand_key),
        Change::Delete(last_index),
    ] {
        let mut group = store.begin(Some("original")).unwrap();
        group.stage_group(&[change]).unwrap();
        let Publication::Failed(error) = publish(group, "invalid") else {
            panic!("invalid RegExp publication was not refused");
        };
        assert_eq!(error.kind, StoreErrorKind::Corrupt);
        assert_eq!(store.snapshot().unwrap(), Some(head.clone()));
        assert_eq!(
            store
                .read(&head, std::slice::from_ref(&source_key))
                .unwrap(),
            [Some(source(original))]
        );
    }

    let mut group = store.begin(Some("original")).unwrap();
    group.begin_delivery().unwrap();
    Heap::new(&mut group)
        .set_property(id, LAST_INDEX, &Value::Number(3.0))
        .unwrap();
    group.finish_delivery().unwrap();
    assert!(matches!(
        publish(group, "updated"),
        Publication::Committed(_)
    ));
    let mut reopened = store.begin(Some("updated")).unwrap();
    assert_eq!(
        Heap::new(&mut reopened)
            .regexp_data(id, |_| Ok::<_, StoreError>(()))
            .unwrap()
            .source,
        original.encode_utf16().collect::<Vec<_>>()
    );
}
