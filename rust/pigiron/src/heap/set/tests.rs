use crate::store::{MemoryStore, NextHead, Publication, Space, Store, DURABLE_SET_FORMAT};

use super::super::{test_trace::Traced, ObjectKind};
use super::*;

fn publish(group: impl StoreGroup) {
    assert!(matches!(
        group.commit(
            NextHead {
                revision: "set-snapshot".into(),
                format_version: DURABLE_SET_FORMAT.into(),
                consumer: vec![],
            },
            &[],
        ),
        Publication::Committed(_)
    ));
}

fn seed_sparse_fixture(store: &impl Store) -> (ObjectId, ObjectId, ObjectId) {
    let mut group = store.begin(None).unwrap();
    group.enable_durable_set_format().unwrap();
    group.begin_delivery().unwrap();
    let mut heap = Heap::new(&mut group);
    let set = heap.allocate(ObjectKind::Set).unwrap();
    let member = heap.allocate(ObjectKind::Ordinary).unwrap();
    heap.set_add(set, &Value::Number(-0.0)).unwrap();
    heap.set_add(set, &Value::Number(0.0)).unwrap();
    heap.set_add(set, &Value::Number(f64::NAN)).unwrap();
    heap.set_add(set, &Value::Number(-f64::NAN)).unwrap();
    assert_eq!(heap.set_size(set).unwrap(), 2);

    let sparse = SetMetadata {
        size: 2,
        next: 1 << 40,
        first: 0,
    };
    heap.stage(&[object_change(set, Object::Set(sparse))])
        .unwrap();
    heap.set_add(set, &Value::Object(member)).unwrap();
    let cursor = heap
        .allocate_set_iterator(SetIterationKind::Entry, set)
        .unwrap();
    let selection = heap.set_successor(set, 0).unwrap().unwrap();
    let zero = heap.set_order_value(selection).unwrap().decode().unwrap();
    assert!(matches!(zero, Value::Number(number) if number.to_bits() == 0));
    heap.advance_set_iterator(cursor, Some(SetIteratorCursor { set, next: 2 }))
        .unwrap();
    group.finish_delivery().unwrap();
    publish(group);
    (set, member, cursor)
}

fn check_reopen(store: &impl Store, set: ObjectId, member: ObjectId, cursor: ObjectId) {
    let head = store.snapshot().unwrap().unwrap();
    let mut group = Traced::new(store.begin(Some(&head.revision)).unwrap());
    group.begin_delivery().unwrap();
    let expected = Value::Object(member);
    assert_eq!(Heap::new(&mut group).set_size(set).unwrap(), 3);
    assert_eq!(group.reads, vec![(object_key(set, 1), 25)]);
    group.reset();
    assert!(Heap::new(&mut group).set_has(set, &expected).unwrap());
    assert_eq!(
        group.reads,
        vec![
            (object_key(set, 1), 25),
            (member_key(set, 0, &encode_map_key(&expected)), 8)
        ]
    );
    group.reset();
    assert!(!Heap::new(&mut group)
        .set_has(set, &Value::Undefined)
        .unwrap());
    assert_eq!(
        group.reads,
        vec![
            (object_key(set, 1), 25),
            (member_key(set, 0, &encode_map_key(&Value::Undefined)), 8)
        ]
    );
    assert!(group.writes.is_empty());
    let mut heap = Heap::new(&mut group);
    assert!(matches!(
        heap.set_iterator_kind(cursor).unwrap(),
        Some(SetIterationKind::Entry)
    ));
    let active = heap.set_iterator_cursor(cursor).unwrap().unwrap();
    assert_eq!(active.set, set);
    assert_eq!(active.next, 2);
    group.reset();
    let mut heap = Heap::new(&mut group);
    let position = heap.set_successor(set, active.next).unwrap().unwrap();
    assert_eq!(position.ordinal, 1 << 40);
    assert_eq!(
        heap.set_order_value(position).unwrap().decode().unwrap(),
        expected
    );
    assert_eq!(group.reads[0], (object_key(set, 1), 25));
    assert_eq!(
        group.reads.last(),
        Some(&(order_key(set, 0, 1 << 40), MAX_VALUE_BYTES))
    );
    assert!((1..=31).contains(&(group.reads.len() - 2)));
    assert!(group.reads[1..group.reads.len() - 1]
        .iter()
        .all(|(point, limit)| point.space == Space::Heap && point.key[0] == MASK && *limit == 2));
    group.reset();
    let mut heap = Heap::new(&mut group);
    heap.set_add(set, &expected).unwrap();
    assert!(!heap.set_delete(set, &Value::Undefined).unwrap());
    assert!(group.writes.is_empty());

    Heap::new(&mut group).set_clear(set).unwrap();
    let first = (1_u64 << 40) + 1;
    assert_eq!(group.writes.len(), 1);
    let Change::Put(point, record) = &group.writes[0][0] else {
        panic!("clear did not update wrapper metadata");
    };
    assert_eq!(point, &object_key(set, 1));
    assert_eq!(&record[17..], &first.to_be_bytes());
    group.finish_delivery().unwrap();
    group.begin_delivery().unwrap();
    let mut heap = Heap::new(&mut group);
    assert!(!heap.set_has(set, &expected).unwrap());
    let self_reference = Value::Object(set);
    heap.set_add(set, &self_reference).unwrap();
    let position = heap.set_successor(set, active.next).unwrap().unwrap();
    assert_eq!(position.ordinal, first);
    assert_eq!(
        heap.set_order_value(position).unwrap().decode().unwrap(),
        self_reference
    );
    heap.advance_set_iterator(cursor, None).unwrap();
    group.discard_delivery().unwrap();
    group.begin_delivery().unwrap();
    let mut heap = Heap::new(&mut group);
    assert_eq!(heap.set_size(set).unwrap(), 0);
    assert!(heap.set_successor(set, active.next).unwrap().is_none());
    assert_eq!(heap.set_iterator_cursor(cursor).unwrap().unwrap().next, 2);
    heap.advance_set_iterator(cursor, None).unwrap();
    assert!(heap.set_iterator_cursor(cursor).unwrap().is_none());
    assert_eq!(
        heap.group().read(&[object_key(cursor, CURSOR)]).unwrap(),
        [Some(vec![0])]
    );
    group.discard_delivery().unwrap();
}

#[test]
fn sparse_set_points_and_cursor_survive_reopen() {
    let store = MemoryStore::new();
    let (set, member, cursor) = seed_sparse_fixture(&store);
    check_reopen(&store, set, member, cursor);
}

#[cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]
struct SqliteSetFixture(std::path::PathBuf);

#[cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]
impl Drop for SqliteSetFixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]
impl SqliteSetFixture {
    fn new() -> Self {
        use std::{
            fs,
            sync::atomic::{AtomicUsize, Ordering},
        };

        static SERIAL: AtomicUsize = AtomicUsize::new(0);
        loop {
            let path = std::env::temp_dir().join(format!(
                "pigiron-indexed-set-{}-{}",
                std::process::id(),
                SERIAL.fetch_add(1, Ordering::Relaxed)
            ));
            match fs::create_dir(&path) {
                Ok(()) => return Self(path),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => panic!("create indexed Set fixture: {error}"),
            }
        }
    }
}

#[cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]
#[test]
fn sqlite_sparse_set_points_and_cursor_survive_reopen() {
    use crate::sqlite::SqliteStore;

    let fixture = SqliteSetFixture::new();
    let path = fixture.0.join("fixture.sqlite");
    let (set, member, cursor) = seed_sparse_fixture(&SqliteStore::open(&path).unwrap());
    check_reopen(&SqliteStore::open(&path).unwrap(), set, member, cursor);
}

fn corruption<T>(result: Result<T, StoreError>) {
    assert!(matches!(result, Err(error) if error.kind == StoreErrorKind::Corrupt));
}

#[test]
fn accessed_set_corruption_fails_with_no_staging() {
    let store = MemoryStore::new();
    let (set, _, cursor) = seed_sparse_fixture(&store);
    let head = store.snapshot().unwrap().unwrap();
    let mut group = Traced::new(store.begin(Some(&head.revision)).unwrap());
    let zero = Value::Number(0.0);
    let member = member_key(set, 0, &encode_map_key(&zero));
    let order = order_key(set, 0, 0);
    for payload in [vec![0; 7], u64::MAX.to_be_bytes().to_vec()] {
        group.begin_delivery().unwrap();
        group
            .stage(&[Change::Put(member.clone(), payload)], &[])
            .unwrap();
        group.reset();
        corruption(Heap::new(&mut group).set_has(set, &zero));
        assert_eq!(group.reads.len(), 2);
        assert!(group.writes.is_empty());
        group.discard_delivery().unwrap();
    }
    for damaged in [
        Change::Delete(order.clone()),
        Change::Put(order, super::super::encode_value(&Value::Number(-0.0))),
        Change::Put(
            mask_key(
                set,
                0,
                Node {
                    depth: 0,
                    prefix: 0,
                },
            ),
            vec![0; 2],
        ),
    ] {
        group.begin_delivery().unwrap();
        group.stage(&[damaged], &[]).unwrap();
        group.reset();
        let mut heap = Heap::new(&mut group);
        corruption(
            heap.set_successor(set, 0)
                .and_then(|position| heap.set_order_value(position.unwrap())?.decode()),
        );
        assert!(matches!(
            heap.set_delete(set, &zero),
            Err(SetHeapError::Store(error)) if error.kind == StoreErrorKind::Corrupt
        ));
        assert!(group.writes.is_empty());
        group.discard_delivery().unwrap();
    }

    group.begin_delivery().unwrap();
    let mut heap = Heap::new(&mut group);
    let map = heap.allocate(ObjectKind::Map).unwrap();
    heap.advance_set_iterator(cursor, Some(SetIteratorCursor { set: map, next: 0 }))
        .unwrap();
    let active = heap.set_iterator_cursor(cursor).unwrap().unwrap();
    corruption(heap.set_successor(active.set, active.next));
    corruption(heap.set_successor(set, u64::MAX));
}

#[test]
fn transfer_checks_both_generations_index_and_iterator_edges() {
    use std::collections::BTreeMap;

    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    group.enable_durable_set_format().unwrap();
    let mut group = Traced::new(group);
    group.begin_delivery().unwrap();
    let mut heap = Heap::new(&mut group);
    let set = heap.allocate(ObjectKind::Set).unwrap();
    let map = heap.allocate(ObjectKind::Map).unwrap();
    let cursor = heap
        .allocate_set_iterator(SetIterationKind::Value, set)
        .unwrap();
    heap.set_add(set, &Value::Undefined).unwrap();
    heap.set_clear(set).unwrap();
    heap.set_add(set, &Value::Object(set)).unwrap();
    let mut points = BTreeMap::new();
    for change in group.writes.into_iter().flatten() {
        match change {
            Change::Put(key, value) => {
                points.insert(key, value);
            }
            Change::Delete(key) => {
                points.remove(&key);
            }
        }
    }
    assert!(transfer::validate_transfer(&points, ScriptProfile::DurableSet).is_ok());
    corruption(transfer::validate_transfer(
        &points,
        ScriptProfile::BoxedScalars,
    ));
    for damaged in [
        Change::Delete(object_key(cursor, CURSOR)),
        Change::Delete(order_key(set, 0, 0)),
        Change::Put(object_key(cursor, CURSOR), vec![1, 0]),
        Change::Put(
            object_key(cursor, CURSOR),
            SetIteratorCursor { set, next: 3 }.encode(),
        ),
        Change::Put(
            object_key(cursor, CURSOR),
            SetIteratorCursor { set: map, next: 0 }.encode(),
        ),
        Change::Put(order_key(map, 0, 0), encode_map_key(&Value::Undefined)),
        Change::Put(
            mask_key(
                set,
                0,
                Node {
                    depth: 0,
                    prefix: 0,
                },
            ),
            vec![0, 3],
        ),
        Change::Put(
            mask_key(
                set,
                1,
                Node {
                    depth: 1,
                    prefix: 1,
                },
            ),
            vec![0, 1],
        ),
        object_change(
            set,
            Object::Set(SetMetadata {
                size: 0,
                next: 2,
                first: 1,
            }),
        ),
    ] {
        let mut damaged_points = points.clone();
        match damaged {
            Change::Put(key, value) => {
                damaged_points.insert(key, value);
            }
            Change::Delete(key) => {
                damaged_points.remove(&key);
            }
        }
        corruption(transfer::validate_transfer(
            &damaged_points,
            ScriptProfile::DurableSet,
        ));
    }
}

#[test]
fn set_edit_paths_are_bounded_and_exhausted_frontier_stays_clean() {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    group.enable_durable_set_format().unwrap();
    group.begin_delivery().unwrap();
    let mut group = Traced::new(group);
    let set = Heap::new(&mut group).allocate(ObjectKind::Set).unwrap();
    for add in [true, false] {
        group.reset();
        let mut heap = Heap::new(&mut group);
        if add {
            heap.set_add(set, &Value::Undefined).unwrap();
        } else {
            assert!(heap.set_delete(set, &Value::Undefined).unwrap());
        }
        assert!(
            group
                .reads
                .iter()
                .filter(|(point, _)| point.key[0] == MASK)
                .count()
                <= 16
        );
        assert_eq!(group.writes.len(), 1);
        assert_eq!(group.writes[0].len(), 19);
    }

    group
        .stage(
            &[object_change(
                set,
                Object::Set(SetMetadata {
                    size: 0,
                    next: u64::MAX,
                    first: 0,
                }),
            )],
            &[],
        )
        .unwrap();
    group.reset();
    let mut heap = Heap::new(&mut group);
    assert!(matches!(
        heap.set_add(set, &Value::Undefined),
        Err(SetHeapError::Store(error)) if error.kind == StoreErrorKind::Storage
    ));
    assert_eq!(group.reads.len(), 2);
    assert!(group.writes.is_empty());
}

#[test]
fn transfer_checks_live_endowment_authority_and_rejects_intrinsic_aliases() {
    use std::collections::BTreeMap;

    use super::super::{compartment_key, promise::endowment_home_key, Native};

    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    group.enable_durable_set_format().unwrap();
    let mut group = Traced::new(group);
    group.begin_delivery().unwrap();
    let mut heap = Heap::new(&mut group);
    let set = heap.allocate(ObjectKind::Set).unwrap();
    let identity = heap.allocate(ObjectKind::Function).unwrap();
    let global = heap.allocate(ObjectKind::Ordinary).unwrap();
    let tag = 7;
    let home = 1_u64;
    let authority = endowment_home_key(identity, tag);
    let compartment = compartment_key(home);
    heap.stage(&[
        Change::Put(authority.clone(), home.to_be_bytes().to_vec()),
        Change::Put(compartment.clone(), global.to_bytes().to_vec()),
    ])
    .unwrap();
    heap.set_add(set, &Value::Native(Native::ByteOut { identity, tag }))
        .unwrap();
    heap.set_add(set, &Value::Native(Native::Map)).unwrap();

    let mut points = BTreeMap::new();
    for change in group.writes.into_iter().flatten() {
        match change {
            Change::Put(key, value) => {
                points.insert(key, value);
            }
            Change::Delete(key) => {
                points.remove(&key);
            }
        }
    }
    let profile = ScriptProfile::DurableSet;
    assert!(transfer::validate_transfer(&points, profile).is_ok());

    for key in [
        &authority,
        &compartment,
        &object_key(global, 1),
        &object_key(identity, 1),
    ] {
        let mut damaged = points.clone();
        damaged.remove(key);
        corruption(transfer::validate_transfer(&damaged, profile));
    }
    for (key, record) in [
        (authority.clone(), 2_u64.to_be_bytes().to_vec()),
        (authority.clone(), vec![0; 7]),
        (compartment.clone(), identity.to_bytes().to_vec()),
        (compartment.clone(), vec![0; 8]),
        (object_key(identity, 1), vec![1]),
    ] {
        let mut damaged = points.clone();
        damaged.insert(key, record);
        corruption(transfer::validate_transfer(&damaged, profile));
    }

    for (ordinal, canonical, replacement) in [
        (
            0_u64,
            encode_map_key(&Value::Native(Native::ByteOut { identity, tag })),
            encode_map_key(&Value::Native(Native::ByteOut {
                identity,
                tag: tag + 1,
            })),
        ),
        (
            1,
            encode_map_key(&Value::Native(Native::Map)),
            [7, 17, b'M', b'a', b'p'].to_vec(),
        ),
    ] {
        let mut damaged = points.clone();
        damaged.remove(&member_key(set, 0, &canonical));
        damaged.insert(
            member_key(set, 0, &replacement),
            ordinal.to_be_bytes().to_vec(),
        );
        damaged.insert(order_key(set, 0, ordinal), replacement);
        corruption(transfer::validate_transfer(&damaged, profile));
    }

    // A clear retires the old references. A later transfer need not retain
    // function or compartment objects solely because a retired member names them.
    points.insert(
        object_key(set, 1),
        SetMetadata {
            size: 0,
            first: 2,
            next: 2,
        }
        .encode(),
    );
    points.remove(&authority);
    points.remove(&compartment);
    points.remove(&object_key(identity, 1));
    points.remove(&object_key(global, 1));
    assert!(transfer::validate_transfer(&points, profile).is_ok());
}

fn snapshot_values<G: StoreGroup>(heap: &mut Heap<'_, G>, capture: &SetCapture) -> Vec<Value> {
    let mut next = 0;
    let mut values = Vec::new();
    while let Some(position) = heap.captured_set_successor(capture, next).unwrap() {
        next = position.ordinal + 1;
        values.push(heap.set_order_value(position).unwrap().decode().unwrap());
    }
    values
}

fn check_nested_capture<S: Store>(store: &S, spill: impl Fn(&mut S::Group<'_>, u8)) {
    let mut group = store.begin(None).unwrap();
    group.enable_set_composition_format().unwrap();
    group.begin_delivery().unwrap();
    let mut heap = Heap::new(&mut group);
    let set = heap.allocate(ObjectKind::Set).unwrap();
    let table = [1., 2., 3., 4., 5., 6.].map(Value::Number);
    let [a, b, c, d, e, f] = &table;
    for value in [a, b, c] {
        heap.set_add(set, value).unwrap();
    }
    group.finish_delivery().unwrap();
    group.begin_delivery().unwrap();
    let mut group = Traced::new(group);
    let mut heap = Heap::new(&mut group);
    heap.set_add(set, d).unwrap();
    let data = heap.require_set_data(set).unwrap();
    heap.group().reset();
    let outer = heap.capture_set(data).unwrap();
    assert_eq!(outer.id(), set);
    assert_eq!(outer.size(), 4);
    assert!(heap.group().reads.is_empty());
    assert!(heap.group().writes.is_empty());

    assert!(heap.set_delete(set, b).unwrap());
    heap.set_add(set, e).unwrap();
    spill(&mut heap.group().group, 1);
    let data = heap.require_set_data(set).unwrap();
    heap.group().reset();
    let inner = heap.capture_set(data).unwrap();
    assert_eq!(inner.size(), 4);
    assert!(heap.group().reads.is_empty());
    assert!(heap.group().writes.is_empty());

    assert!(heap.set_delete(set, e).unwrap());
    heap.set_add(set, b).unwrap();
    heap.set_clear(set).unwrap();
    heap.set_add(set, f).unwrap();
    spill(&mut heap.group().group, 2);

    for (capture, expected) in [
        (&outer, [true, true, true, true, false, false]),
        (&inner, [true, false, true, true, true, false]),
    ] {
        for (value, present) in table.iter().zip(expected) {
            assert_eq!(
                heap.captured_set_has(capture, &SetValueKey::encode(value))
                    .unwrap(),
                present
            );
        }
    }
    assert_eq!(
        snapshot_values(&mut heap, &inner),
        [a.clone(), c.clone(), d.clone(), e.clone()]
    );
    heap.release_set_capture(inner);
    assert_eq!(
        snapshot_values(&mut heap, &outer),
        [a.clone(), b.clone(), c.clone(), d.clone()]
    );
    heap.release_set_capture(outer);
    assert!(!heap.set_captures.is_active());
    assert_eq!(heap.set_size(set).unwrap(), 1);
    assert!(heap.set_has(set, f).unwrap());
    assert!(!heap.set_has(set, b).unwrap());

    group.discard_delivery().unwrap();
    group.begin_delivery().unwrap();
    let mut heap = Heap::new(&mut group);
    assert_eq!(heap.set_size(set).unwrap(), 3);
    assert!(!heap.set_has(set, d).unwrap());
    assert!(heap.set_has(set, b).unwrap());
    group.discard_delivery().unwrap();
}

#[test]
fn nested_set_capture_reads_saved_absence_and_retired_generations() {
    check_nested_capture(&MemoryStore::new(), |_, _| {});
}

#[cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]
#[test]
fn nested_set_capture_survives_two_sqlite_wal_spills() {
    let fixture = SqliteSetFixture::new();
    let wal = fixture.0.join("fixture.sqlite-wal");
    let store = crate::sqlite::SqliteStore::open(fixture.0.join("fixture.sqlite")).unwrap();
    check_nested_capture(&store, |group, wave| {
        let before = std::fs::metadata(&wal).map_or(0, |info| info.len());
        for i in 0_u8..64 {
            // Dirty more than SQLite's default cache at both capture points.
            group
                .stage(
                    &[Change::Put(
                        PointKey {
                            space: Space::Root,
                            key: vec![wave, i],
                        },
                        vec![wave; MAX_VALUE_BYTES],
                    )],
                    &[],
                )
                .unwrap();
        }
        assert!(std::fs::metadata(&wal).unwrap().len() > before);
    });
}

#[test]
fn private_set_identity_survives_abrupt_drop_and_rolls_back_with_delivery() {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    group.enable_set_composition_format().unwrap();
    group.begin_delivery().unwrap();
    let mut group = Traced::new(group);
    let mut heap = Heap::new(&mut group);

    let first = heap.allocate(ObjectKind::Ordinary).unwrap();
    let mut builder = heap.allocate_set_builder().unwrap();
    let key = SetValueKey::encode(&Value::Number(-0.));
    assert!(!builder.has(&key));
    builder.append(key).unwrap();
    assert!(builder.has(&SetValueKey::encode(&Value::Number(0.))));
    assert_eq!(heap.group().writes.len(), 2);
    assert_eq!(heap.group().writes[1].len(), 1);
    assert!(
        matches!(&heap.group().writes[1][0], Change::Put(point, _) if point.space == Space::Allocation)
    );
    drop(builder); // A caught guest throw leaves the identity consumed.
    let third = heap.allocate(ObjectKind::Ordinary).unwrap();
    assert_eq!(
        u64::from_be_bytes(third.to_bytes()),
        u64::from_be_bytes(first.to_bytes()) + 2
    );

    group.finish_delivery().unwrap();
    group.begin_delivery().unwrap();
    let mut heap = Heap::new(&mut group);
    let builder = heap.allocate_set_builder().unwrap();
    let installed = heap.install_set_builder(builder).unwrap();
    assert_eq!(heap.set_size(installed).unwrap(), 0);
    group.discard_delivery().unwrap();
    group.begin_delivery().unwrap();
    let mut heap = Heap::new(&mut group);
    assert_eq!(heap.allocate(ObjectKind::Ordinary).unwrap(), installed);
}

#[test]
fn set_scratch_quota_precedes_journal_stage_and_identity_reservation() {
    use super::super::spread::{MAX_SPREAD_TOTAL_BYTES, MAX_SPREAD_TOTAL_ENTRIES};

    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    group.enable_set_composition_format().unwrap();
    group.begin_delivery().unwrap();
    let mut group = Traced::new(group);
    let mut heap = Heap::new(&mut group);
    let set = heap.allocate(ObjectKind::Set).unwrap();
    let data = heap.require_set_data(set).unwrap();
    let capture = heap.capture_set(data).unwrap();
    let mut lease = heap.set_scratch();
    lease
        .grow(
            MAX_SPREAD_TOTAL_ENTRIES as usize - 1,
            MAX_SPREAD_TOTAL_BYTES as usize - 40,
        )
        .unwrap();
    heap.group().reset();
    assert!(matches!(
        heap.allocate_set_builder(),
        Err(SetHeapError::ScratchLimit)
    ));
    assert!(matches!(
        heap.set_add(set, &Value::Undefined),
        Err(SetHeapError::ScratchLimit)
    ));
    assert!(heap.group().writes.is_empty());
    assert_eq!(heap.set_size(set).unwrap(), 0);
    assert!(!heap
        .captured_set_has(&capture, &SetValueKey::encode(&Value::Undefined))
        .unwrap());
    drop(lease);
    heap.release_set_capture(capture);
    let mut builder = heap.allocate_set_builder().unwrap();
    for number in 0..100 {
        builder
            .append(SetValueKey::encode(&Value::Number(f64::from(number))))
            .unwrap();
    }
    let result = heap.install_set_builder(builder).unwrap();
    assert_eq!(
        u64::from_be_bytes(result.to_bytes()),
        u64::from_be_bytes(set.to_bytes()) + 1
    );
    assert_eq!(heap.set_size(result).unwrap(), 100);
    let data = heap.require_set_data(result).unwrap();
    let capture = heap.capture_set(data).unwrap();
    assert_eq!(
        snapshot_values(&mut heap, &capture),
        (0..100)
            .map(|number| Value::Number(f64::from(number)))
            .collect::<Vec<_>>()
    );
    heap.release_set_capture(capture);
}
