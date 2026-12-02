use super::*;
use crate::store::MAP_ITERATION_FORMAT;
use crate::store::{MemoryStore, NextHead, Output, Publication, Space, Store};

struct Traced<G> {
    group: G,
    reads: Vec<(PointKey, usize)>,
    writes: Vec<Vec<Change>>,
}

impl<G: StoreGroup> Traced<G> {
    fn new(group: G) -> Self {
        Self {
            group,
            reads: Vec::new(),
            writes: Vec::new(),
        }
    }

    fn reset(&mut self) {
        self.reads.clear();
        self.writes.clear();
    }

    fn reads_in(&self, kind: u8) -> usize {
        self.reads
            .iter()
            .filter(|(key, _)| key.space == Space::Heap && key.key[0] == kind)
            .count()
    }

    fn assert_generation(&self, first: u64) {
        for (key, _) in &self.reads {
            if key.space == Space::Heap && matches!(key.key[0], 3 | 4 | 0x12) {
                assert_eq!(key.key[9..17], first.to_be_bytes());
            }
        }
    }

    fn assert_successor_reads(&self, order: usize, entries: usize) {
        assert_eq!(self.reads_in(1), 1, "one map wrapper and no value body");
        assert_eq!(self.reads_in(3), entries);
        assert_eq!(self.reads_in(4), order);
        assert!((1..=31).contains(&self.reads_in(0x12)));
        assert_eq!(self.reads.len(), 1 + order + entries + self.reads_in(0x12));
        for (key, limit) in &self.reads {
            let expected = match key.key[0] {
                1 => 25,
                3 => 8 + MAX_VALUE_BYTES,
                4 => MAX_VALUE_BYTES,
                0x12 => 2,
                _ => unreachable!(),
            };
            assert_eq!(*limit, expected);
        }
    }
}

impl<G: StoreGroup> StoreGroup for Traced<G> {
    fn checkpoint_format(&self) -> &str {
        self.group.checkpoint_format()
    }

    fn stage_group(&mut self, changes: &[Change]) -> Result<(), StoreError> {
        self.writes.push(changes.to_vec());
        self.group.stage_group(changes)
    }

    fn begin_delivery(&mut self) -> Result<(), StoreError> {
        self.group.begin_delivery()
    }

    fn stage(&mut self, changes: &[Change], outputs: &[Output]) -> Result<(), StoreError> {
        self.writes.push(changes.to_vec());
        self.group.stage(changes, outputs)
    }

    fn read(&mut self, keys: &[PointKey]) -> Result<Vec<Option<Vec<u8>>>, StoreError> {
        self.reads
            .extend(keys.iter().cloned().map(|key| (key, usize::MAX)));
        self.group.read(keys)
    }

    fn read_bounded(
        &mut self,
        key: &PointKey,
        max_bytes: usize,
    ) -> Result<Option<Vec<u8>>, StoreError> {
        self.reads.push((key.clone(), max_bytes));
        self.group.read_bounded(key, max_bytes)
    }

    fn finish_delivery(&mut self) -> Result<(), StoreError> {
        self.group.finish_delivery()
    }

    fn discard_delivery(&mut self) -> Result<(), StoreError> {
        self.group.discard_delivery()
    }

    fn discard(self) -> Result<(), StoreError> {
        self.group.discard()
    }

    fn commit(self, next: NextHead, retire: &[String]) -> Publication {
        self.group.commit(next, retire)
    }
}

fn open_format(group: &mut impl StoreGroup) {
    group.enable_map_iteration_format().unwrap();
    assert_eq!(group.checkpoint_format(), MAP_ITERATION_FORMAT);
}

fn stage_map(group: &mut impl StoreGroup, next: u64) -> (ObjectId, ObjectId) {
    group.begin_delivery().unwrap();
    let mut heap = Heap::new(group);
    let id = heap.allocate(super::super::ObjectKind::Map).unwrap();
    let value = heap.allocate(super::super::ObjectKind::Ordinary).unwrap();
    heap.map_set(id, &Value::from("first"), &Value::Object(value))
        .unwrap();
    // Seed an equivalent sparse history without building a large in-memory fixture.
    let record = MapMetadata {
        size: 1,
        next,
        first: 0,
    };
    group
        .stage(&[object_change(id, Object::IndexedMap(record))], &[])
        .unwrap();
    (id, value)
}

fn publish(group: impl StoreGroup) {
    assert!(matches!(
        group.commit(
            NextHead {
                revision: "indexed".into(),
                format_version: MAP_ITERATION_FORMAT.into(),
                consumer: vec![],
            },
            &[],
        ),
        Publication::Committed(_)
    ));
}

struct Selected {
    ordinal: u64,
    key: Value,
    value: Option<Value>,
}

fn successor(
    heap: &mut Heap<'_, impl StoreGroup>,
    id: ObjectId,
    after: Option<u64>,
    include_value: bool,
) -> Result<Option<Selected>, StoreError> {
    let Some(position) = heap.map_successor(id, after)? else {
        return Ok(None);
    };
    let key_record = heap.map_order_key(position)?;
    let key = key_record.decode()?;
    let value = include_value
        .then(|| heap.map_order_value(position, &key_record)?.decode())
        .transpose()?;
    Ok(Some(Selected {
        ordinal: position.ordinal,
        key,
        value,
    }))
}

fn check_sparse_successors<S: Store>(open: impl Fn() -> S) {
    let store = open();
    let gap = 1 << 40;
    let mut group = store.begin(None).unwrap();
    open_format(&mut group);
    let (id, value) = stage_map(&mut group, gap);
    let mut group = Traced::new(group);
    Heap::new(&mut group)
        .map_set(id, &Value::from("last"), &Value::Object(value))
        .unwrap();
    assert!((1..=16).contains(&group.reads_in(0x12)));
    assert_eq!(group.writes.len(), 1);
    assert!((4..=19).contains(&group.writes[0].len()));
    let record = MapMetadata {
        size: 2,
        next: u64::MAX,
        first: 0,
    };
    group
        .stage(&[object_change(id, Object::IndexedMap(record))], &[])
        .unwrap();
    group.finish_delivery().unwrap();
    publish(group);
    drop(store);

    let store = open();
    let head = store.snapshot().unwrap().unwrap();
    let mut group = Traced::new(store.begin(Some(&head.revision)).unwrap());
    assert_eq!(group.checkpoint_format(), MAP_ITERATION_FORMAT);
    group.begin_delivery().unwrap();
    assert_eq!(Heap::new(&mut group).map_size(id).unwrap(), 2);
    assert_eq!(
        Heap::new(&mut group)
            .map_get(id, &Value::from("last"))
            .unwrap(),
        Value::Object(value)
    );
    assert!(!Heap::new(&mut group)
        .map_has(id, &Value::from("absent"))
        .unwrap());
    assert_eq!(group.reads.len(), 5);
    assert_eq!(group.reads_in(1), 3);
    assert_eq!(group.reads_in(3), 2);
    group.reset();

    let first = successor(&mut Heap::new(&mut group), id, None, false)
        .unwrap()
        .unwrap();
    assert_eq!(
        (first.ordinal, first.key, first.value),
        (0, Value::from("first"), None)
    );
    group.assert_successor_reads(1, 0);
    group.reset();

    let last = successor(&mut Heap::new(&mut group), id, Some(0), true)
        .unwrap()
        .unwrap();
    assert_eq!(
        (last.ordinal, last.key, last.value),
        (gap, Value::from("last"), Some(Value::Object(value)))
    );
    group.assert_successor_reads(1, 1);
    group.reset();

    assert!(successor(&mut Heap::new(&mut group), id, Some(gap), true)
        .unwrap()
        .is_none());
    group.assert_successor_reads(0, 0);
    group.reset();

    let error = Heap::new(&mut group)
        .map_set(id, &Value::from("new"), &Value::Undefined)
        .unwrap_err();
    assert_eq!(error.kind, StoreErrorKind::Storage);
    assert_eq!(group.reads.len(), 2);
    assert!(group.writes.is_empty());
}

#[test]
fn sparse_successors_and_cold_lookup_have_bounded_reads() {
    let store = MemoryStore::new();
    check_sparse_successors(|| store.clone());
}

#[cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]
#[test]
fn sqlite_sparse_successors_and_cold_lookup_have_bounded_reads() {
    use std::{
        fs,
        path::PathBuf,
        sync::atomic::{AtomicUsize, Ordering},
    };

    struct Fixture(PathBuf);
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    static SERIAL: AtomicUsize = AtomicUsize::new(0);
    let fixture = loop {
        let path = std::env::temp_dir().join(format!(
            "pigiron-indexed-map-{}-{}",
            std::process::id(),
            SERIAL.fetch_add(1, Ordering::Relaxed)
        ));
        match fs::create_dir(&path) {
            Ok(()) => break Fixture(path),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => panic!("create indexed Map fixture: {error}"),
        }
    };
    check_sparse_successors(|| {
        crate::sqlite::SqliteStore::open(fixture.0.join("fixture.sqlite")).unwrap()
    });
}

#[test]
fn generation_retirement_and_rollback_preserve_earlier_deliveries() {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    open_format(&mut group);
    let (id, value) = stage_map(&mut group, 1);
    group.finish_delivery().unwrap();
    let mut group = Traced::new(group);
    group.begin_delivery().unwrap();
    Heap::new(&mut group).map_clear(id).unwrap();
    assert_eq!(group.reads_in(0x12), 0);
    assert_eq!(
        group.writes,
        vec![vec![object_change(
            id,
            Object::IndexedMap(MapMetadata {
                size: 0,
                next: 1,
                first: 1,
            })
        )]]
    );
    assert!(!Heap::new(&mut group)
        .map_has(id, &Value::from("first"))
        .unwrap());
    Heap::new(&mut group)
        .map_set(id, &Value::from("first"), &Value::Object(value))
        .unwrap();
    group.assert_generation(1);
    group.finish_delivery().unwrap();

    group.begin_delivery().unwrap();
    group.reset();
    let mut heap = Heap::new(&mut group);
    assert!(heap.map_delete(id, &Value::from("first")).unwrap());
    heap.map_set(id, &Value::from("rolled back"), &Value::Undefined)
        .unwrap();
    assert_eq!(
        successor(&mut heap, id, Some(0), false)
            .unwrap()
            .unwrap()
            .ordinal,
        2
    );
    group.discard_delivery().unwrap();
    group.assert_generation(1);

    group.begin_delivery().unwrap();
    group.reset();
    let mut heap = Heap::new(&mut group);
    assert!(!heap.map_has(id, &Value::from("rolled back")).unwrap());
    assert_eq!(heap.map_size(id).unwrap(), 1);
    let restored = successor(&mut heap, id, Some(0), true).unwrap().unwrap();
    assert_eq!(
        (restored.ordinal, restored.key, restored.value),
        (1, Value::from("first"), Some(Value::Object(value)))
    );
    assert!(successor(&mut heap, id, Some(restored.ordinal), true)
        .unwrap()
        .is_none());
    group.assert_generation(1);
    group.reset();

    Heap::new(&mut group)
        .map_set(id, &Value::from("first"), &Value::Null)
        .unwrap();
    assert_eq!(group.reads.len(), 2);
    assert_eq!(
        group.writes,
        vec![vec![Change::Put(
            entry_key(id, 1, &encode_map_key(&Value::from("first"))),
            entry_record(1, &Value::Null)
        )]]
    );
    group.finish_delivery().unwrap();
    publish(group);

    let mut group = store.begin(Some("indexed")).unwrap();
    group.begin_delivery().unwrap();
    let successor = successor(&mut Heap::new(&mut group), id, Some(0), true)
        .unwrap()
        .unwrap();
    assert_eq!(
        (successor.ordinal, successor.key, successor.value),
        (1, Value::from("first"), Some(Value::Null))
    );
}

#[test]
fn deletion_rejects_an_entry_that_names_another_live_position() {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    open_format(&mut group);
    let (id, value) = stage_map(&mut group, 1);
    let second = Value::from("second");
    Heap::new(&mut group)
        .map_set(id, &second, &Value::Null)
        .unwrap();
    group.finish_delivery().unwrap();

    let mut group = Traced::new(group);
    group.begin_delivery().unwrap();
    let first = Value::from("first");
    group
        .stage(
            &[Change::Put(
                entry_key(id, 0, &encode_map_key(&first)),
                entry_record(1, &Value::Null),
            )],
            &[],
        )
        .unwrap();
    group.reset();

    let error = Heap::new(&mut group).map_delete(id, &first).unwrap_err();
    assert_eq!(error.kind, StoreErrorKind::Corrupt);
    assert_eq!(group.reads_in(4), 1);
    assert!(group.writes.is_empty());
    group.discard_delivery().unwrap();

    group.begin_delivery().unwrap();
    let mut heap = Heap::new(&mut group);
    let original = successor(&mut heap, id, None, true).unwrap().unwrap();
    assert_eq!(
        (original.ordinal, original.key, original.value),
        (0, first.clone(), Some(Value::Object(value)))
    );
    assert!(heap.map_delete(id, &first).unwrap());
    let remaining = successor(&mut heap, id, None, true).unwrap().unwrap();
    assert_eq!(
        (remaining.ordinal, remaining.key, remaining.value),
        (1, second, Some(Value::Null))
    );
}

#[test]
fn deletion_detects_size_disagreement_before_applying_index_edits() {
    for actual_size in [1, 2] {
        let store = MemoryStore::new();
        let mut group = store.begin(None).unwrap();
        open_format(&mut group);
        let (id, _) = stage_map(&mut group, 2);
        let second = Value::from("second");
        if actual_size == 2 {
            Heap::new(&mut group)
                .map_set(id, &second, &Value::Null)
                .unwrap();
        }
        group.finish_delivery().unwrap();

        let mut group = Traced::new(group);
        group.begin_delivery().unwrap();
        let bad = MapMetadata {
            size: 3 - actual_size,
            next: 3,
            first: 0,
        };
        group
            .stage(&[object_change(id, Object::IndexedMap(bad))], &[])
            .unwrap();
        group.reset();
        let first = Value::from("first");
        let error = Heap::new(&mut group).map_delete(id, &first).unwrap_err();
        assert_eq!(error.kind, StoreErrorKind::Corrupt);
        assert_eq!(group.reads_in(0x12), 16);
        assert!(group.writes.is_empty());
        group.discard_delivery().unwrap();

        group.begin_delivery().unwrap();
        let mut heap = Heap::new(&mut group);
        assert_eq!(heap.map_size(id).unwrap(), actual_size);
        assert!(heap.map_delete(id, &first).unwrap());
        assert_eq!(heap.map_size(id).unwrap(), actual_size - 1);
        assert_eq!(heap.map_has(id, &second).unwrap(), actual_size == 2);
    }
}

#[test]
fn malformed_masks_and_inconsistent_selected_entries_fail_locally() {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    open_format(&mut group);
    let (id, _) = stage_map(&mut group, 2);
    group.finish_delivery().unwrap();

    group.begin_delivery().unwrap();
    let root = Node {
        depth: 0,
        prefix: 0,
    };
    group
        .stage(&[Change::Put(mask_key(id, 0, root), vec![0])], &[])
        .unwrap();
    match successor(&mut Heap::new(&mut group), id, None, false) {
        Err(error) => assert_eq!(error.kind, StoreErrorKind::Corrupt),
        Ok(_) => panic!("short Map order mask accepted"),
    }
    group.discard_delivery().unwrap();

    group.begin_delivery().unwrap();
    group
        .stage(
            &[Change::Put(
                entry_key(id, 0, &encode_map_key(&Value::from("first"))),
                entry_record(1, &Value::Null),
            )],
            &[],
        )
        .unwrap();
    assert_eq!(
        successor(&mut Heap::new(&mut group), id, None, false)
            .unwrap()
            .unwrap()
            .ordinal,
        0
    );
    match successor(&mut Heap::new(&mut group), id, None, true) {
        Err(error) => assert_eq!(error.kind, StoreErrorKind::Corrupt),
        Ok(_) => panic!("inconsistent Map order position accepted"),
    }
    group.discard_delivery().unwrap();
    assert_eq!(
        successor(&mut Heap::new(&mut group), id, None, true)
            .unwrap()
            .unwrap()
            .ordinal,
        0
    );
}

#[test]
fn map_order_keys_reject_the_alternate_name_of_a_compact_intrinsic() {
    use super::super::Native;

    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    open_format(&mut group);
    group.begin_delivery().unwrap();
    let map = {
        let mut heap = Heap::new(&mut group);
        let map = heap.allocate(super::super::ObjectKind::Map).unwrap();
        let key = Value::Native(Native::Map);
        heap.map_set(map, &key, &Value::Null).unwrap();
        assert_eq!(heap.map_get(map, &key).unwrap(), Value::Null);
        map
    };
    group
        .stage(
            &[Change::Put(
                position_key(map, 0, 0),
                b"\x07\x11Map".to_vec(),
            )],
            &[],
        )
        .unwrap();

    let mut heap = Heap::new(&mut group);
    match successor(&mut heap, map, None, false) {
        Err(error) => assert_eq!(error.kind, StoreErrorKind::Corrupt),
        Ok(_) => panic!("alternate Map order key accepted"),
    }
}
