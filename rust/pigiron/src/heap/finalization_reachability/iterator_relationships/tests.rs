use super::*;

use crate::{
    heap::{
        array_iterator, encode_value, object_key, regexp, string_iterator, string_object, Heap,
        Value,
    },
    program_wire::{compile_artifact_for_profile, install_for_profile},
    store::{
        finalization_inventory::{Budget, FinalizationInventorySource, InventoryResult},
        memory::MemoryGroup,
        MemoryStore, Store, StoreErrorKind,
    },
    vm::{
        compartment_global, create_finalization_cells_compartment, run_delivery, DeliveryProgress,
        Endowment,
    },
};

fn object(id: u64) -> ObjectId {
    ObjectId::read(&id.to_be_bytes()).unwrap()
}

fn execute(group: &mut MemoryGroup<'_>, source: &str) {
    let artifact = compile_artifact_for_profile(source, PROFILE).unwrap();
    install_for_profile(group, 1, &artifact, PROFILE).unwrap();
    let progress = run_delivery(group, 1, source, 300_000).unwrap();
    assert!(
        matches!(progress, DeliveryProgress::Quiescent { .. }),
        "{progress:?}"
    );
}

fn guest_value(group: &mut MemoryGroup<'_>, global: ObjectId, name: &str) -> Value {
    Heap::new(group)
        .get_property(global, &name.encode_utf16().collect::<Vec<_>>())
        .unwrap()
}

fn guest_object(group: &mut MemoryGroup<'_>, global: ObjectId, name: &str) -> ObjectId {
    let Value::Object(id) = guest_value(group, global, name) else {
        panic!("expected object at {name}");
    };
    id
}

fn joins(group: &MemoryGroup<'_>) -> BTreeMap<Key, Joined> {
    let reader = group.finalization_inventory().unwrap();
    let grant = Budget {
        record_operations: 64,
        logical_bytes: 1 << 20,
    };
    let mut image = Image::default();
    let mut authority = authority::Image::default();
    let mut after = None;
    loop {
        match reader.next_point(after.as_ref(), grant).outcome.unwrap() {
            InventoryResult::Point { cursor, value } => {
                authority.observe(cursor.key(), &value).unwrap();
                image.observe(cursor.key(), &value).unwrap();
                after = Some(cursor);
            }
            InventoryResult::Exhausted => break,
            InventoryResult::Deferred => panic!("guest inventory deferred"),
        }
    }

    let mut after = None;
    let mut results = BTreeMap::new();
    while let Some(key) = image.next_key(after) {
        assert!(after.is_none_or(|old| old < key));
        results.insert(key, image.verify(key, &authority).unwrap());
        after = Some(key);
    }
    results
}

#[test]
fn guest_inventory_joins_each_iterator_and_scalar_role() {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_finalization_cells_compartment(
        &mut group,
        1,
        &[Endowment {
            name: "out".into(),
            tag: 91,
        }],
    )
    .unwrap();
    execute(
        &mut group,
        r#"
        globalThis.array = [0];
        globalThis.arrayIterator = array.values();
        globalThis.nativeIterator = Array.prototype.values.call(out);
        globalThis.box = new String("😀x");
        globalThis.stringIterator = box[Symbol.iterator]();
        stringIterator.next();
        globalThis.scalar = new Boolean(false);
        globalThis.regexp = /a/;
    "#,
    );
    let global = compartment_global(&mut group, 1).unwrap().unwrap();
    let array = guest_object(&mut group, global, "array");
    let array_iterator = guest_object(&mut group, global, "arrayIterator");
    let native_iterator = guest_object(&mut group, global, "nativeIterator");
    let box_owner = guest_object(&mut group, global, "box");
    let string_iterator = guest_object(&mut group, global, "stringIterator");
    let scalar = guest_object(&mut group, global, "scalar");
    let regexp = guest_object(&mut group, global, "regexp");
    let Value::Native(crate::heap::Native::ByteOut { identity, tag }) =
        guest_value(&mut group, global, "out")
    else {
        panic!("expected ByteOut endowment");
    };
    let before = joins(&group);
    assert_eq!(
        before[&Key::Owner(array_iterator)],
        Joined::ArrayIterator {
            owner: array_iterator,
            receiver: Some(LocalNode::Object(array)),
        }
    );
    assert_eq!(
        before[&Key::Owner(native_iterator)],
        Joined::ArrayIterator {
            owner: native_iterator,
            receiver: Some(LocalNode::ByteOut {
                authority: identity,
                operation: tag
            }),
        }
    );
    assert_eq!(before[&Key::Owner(box_owner)], Joined::NoEdges);
    assert_eq!(
        before[&Key::Chunk(box_owner, ChunkKind::Data, 0)],
        Joined::NoEdges
    );
    assert_eq!(before[&Key::Owner(string_iterator)], Joined::NoEdges);
    assert_eq!(
        before[&Key::Chunk(string_iterator, ChunkKind::Iterator, 0)],
        Joined::NoEdges
    );
    assert_eq!(before[&Key::Owner(scalar)], Joined::NoEdges);
    assert_eq!(
        before[&Key::Owner(regexp)],
        Joined::NeedsRegExpValidation { owner: regexp }
    );

    execute(
        &mut group,
        "arrayIterator.next(); arrayIterator.next(); stringIterator.next();",
    );
    let after = joins(&group);
    assert_eq!(
        after[&Key::Owner(array_iterator)],
        Joined::ArrayIterator {
            owner: array_iterator,
            receiver: None,
        }
    );
    assert_eq!(after[&Key::Owner(string_iterator)], Joined::NoEdges);
    assert!(!after.contains_key(&Key::Chunk(string_iterator, ChunkKind::Iterator, 0)));
    assert_eq!(
        after[&Key::Chunk(box_owner, ChunkKind::Data, 0)],
        Joined::NoEdges
    );
}

fn array_cursor(receiver: ObjectId) -> Vec<u8> {
    [
        &[1][..],
        &0u64.to_be_bytes(),
        &encode_value(&Value::Object(receiver)),
    ]
    .concat()
}

fn string_cursor(length: u32, offset: u32) -> Vec<u8> {
    [&[1][..], &length.to_be_bytes(), &offset.to_be_bytes()].concat()
}

fn utf16(units: impl IntoIterator<Item = u16>) -> Vec<u8> {
    units.into_iter().flat_map(u16::to_be_bytes).collect()
}

fn data_chunk(owner: ObjectId, index: u32) -> PointKey {
    let mut key = object_key(owner, string_object::STRING_DATA_PREFIX);
    key.key.extend(index.to_be_bytes());
    key
}

fn regexp_key(prefix: &[u8], owner: ObjectId) -> PointKey {
    PointKey {
        space: Space::Heap,
        key: [prefix, &owner.to_bytes()].concat(),
    }
}

fn reject(image: &Image, key: Key) {
    assert_eq!(
        image
            .verify(key, &authority::Image::default())
            .unwrap_err()
            .kind,
        StoreErrorKind::Corrupt
    );
}

#[test]
fn array_join_checks_owner_and_public_receiver_in_both_directions() {
    let mut image = Image::default();
    let owner = object(10);
    let endpoint = object(1);
    let key = object_key(owner, array_iterator::CURSOR_PREFIX);
    image.observe(&object_key(owner, 1), &[10, 1]).unwrap();
    reject(&image, Key::Owner(owner));
    image.observe(&key, &array_cursor(endpoint)).unwrap();
    reject(&image, Key::Owner(owner));
    image
        .observe(&object_key(endpoint, 1), &[async_generators::HANDLER_TAG])
        .unwrap();
    reject(&image, Key::Owner(owner));
    image.observe(&object_key(endpoint, 1), &[1]).unwrap();
    assert_eq!(
        image
            .verify(Key::Owner(owner), &authority::Image::default())
            .unwrap(),
        Joined::ArrayIterator {
            owner,
            receiver: Some(LocalNode::Object(endpoint))
        }
    );
    assert!(image.observe(&key, &[0]).is_err());
    assert_eq!(
        image
            .verify(Key::Owner(owner), &authority::Image::default())
            .unwrap(),
        Joined::ArrayIterator {
            owner,
            receiver: Some(LocalNode::Object(endpoint))
        }
    );

    let orphan = object(11);
    image
        .observe(&object_key(orphan, array_iterator::CURSOR_PREFIX), &[0])
        .unwrap();
    image.observe(&object_key(orphan, 1), &[1]).unwrap();
    reject(&image, Key::Owner(orphan));
}

#[test]
fn array_join_rejects_derived_scope_receiver() {
    let mut image = Image::default();
    let scope = object(1);
    let owner = object(2);
    image
        .observe(&object_key(scope, 1), &Object::DerivedScope.encode())
        .unwrap();
    image.observe(&object_key(owner, 1), &[10, 1]).unwrap();
    image
        .observe(
            &object_key(owner, array_iterator::CURSOR_PREFIX),
            &array_cursor(scope),
        )
        .unwrap();
    reject(&image, Key::Owner(owner));
}

#[test]
fn indexed_string_extents_reject_holes_wrong_widths_and_stale_chunks() {
    let mut image = Image::default();
    let wrapper = object(1);
    let iterator = object(2);
    image
        .observe(&object_key(wrapper, 1), &[9, 0, 0, 2, 1])
        .unwrap();
    image.observe(&data_chunk(wrapper, 0), &[0; 512]).unwrap();
    image.observe(&data_chunk(wrapper, 2), &[0; 4]).unwrap();
    reject(&image, Key::Owner(wrapper));
    image.observe(&data_chunk(wrapper, 1), &[0; 512]).unwrap();
    reject(&image, Key::Chunk(wrapper, ChunkKind::Data, 2));

    image
        .observe(&object_key(iterator, 1), &[string_iterator::OBJECT_TAG])
        .unwrap();
    image
        .observe(&object_key(iterator, string_iterator::CURSOR_PREFIX), &[0])
        .unwrap();
    assert_eq!(
        image
            .verify(Key::Owner(iterator), &authority::Image::default())
            .unwrap(),
        Joined::NoEdges
    );
    image
        .observe(&string_iterator::chunk_key(iterator, 0), &[0, b'x'])
        .unwrap();
    reject(&image, Key::Owner(iterator));
    reject(&image, Key::Chunk(iterator, ChunkKind::Iterator, 0));

    let scalar = object(3);
    image
        .observe(
            &object_key(scalar, 1),
            &[crate::heap::boxed_scalar::BOOLEAN_TAG, 0],
        )
        .unwrap();
    image.observe(&data_chunk(scalar, 0), &[0, b'x']).unwrap();
    reject(&image, Key::Owner(scalar));
    reject(&image, Key::Chunk(scalar, ChunkKind::Data, 0));
}

#[test]
fn string_cursor_boundary_rejects_split_surrogates_without_retaining_source() {
    let owner = object(1);
    let cursor = object_key(owner, string_iterator::CURSOR_PREFIX);
    let mut first = vec![u16::from(b'a'); 255];
    first.push(0xd83d);
    let first = utf16(first);
    let second = utf16([0xde00, u16::from(b'x')]);
    let first_key = string_iterator::chunk_key(owner, 0);
    let second_key = string_iterator::chunk_key(owner, 1);
    for (offset, valid) in [(256, false), (257, true)] {
        let mut image = Image::default();
        image
            .observe(&object_key(owner, 1), &[string_iterator::OBJECT_TAG])
            .unwrap();
        image.observe(&second_key, &second).unwrap();
        image.observe(&cursor, &string_cursor(258, offset)).unwrap();
        if offset == 256 {
            image.observe(&first_key, &first).unwrap();
        }
        assert_eq!(
            image
                .verify(Key::Owner(owner), &authority::Image::default())
                .is_ok(),
            valid
        );
    }
    let mut image = Image::default();
    image
        .observe(&object_key(owner, 1), &[string_iterator::OBJECT_TAG])
        .unwrap();
    image.observe(&cursor, &string_cursor(3, 1)).unwrap();
    image
        .observe(&first_key, &utf16([0xd83d, 0xde00, 120]))
        .unwrap();
    reject(&image, Key::Owner(owner));
}

#[test]
fn regexp_join_checks_reciprocal_width_and_leaves_pattern_validation_explicit() {
    let mut image = Image::default();
    let owner = object(1);
    image
        .observe(
            &PointKey {
                space: Space::Allocation,
                key: OBJECT_ALLOCATION_KEY.to_vec(),
            },
            &2u64.to_be_bytes(),
        )
        .unwrap();
    let header = regexp_key(regexp::HEADER_PREFIX, owner);
    let source = regexp_key(regexp::SOURCE_PREFIX, owner);
    image
        .observe(&object_key(owner, 1), &[regexp::OBJECT_TAG])
        .unwrap();
    image.observe(&header, &[1, 0, 0, 0, 1, 1, b'u']).unwrap();
    reject(&image, Key::Owner(owner));
    image.observe(&source, &utf16([u16::from(b'(')])).unwrap();
    assert_eq!(
        image
            .verify(Key::Owner(owner), &authority::Image::default())
            .unwrap(),
        Joined::NeedsRegExpValidation { owner }
    );

    let wrong = object(2);
    image
        .observe(&regexp_key(regexp::SOURCE_PREFIX, wrong), &[])
        .unwrap();
    reject(&image, Key::Owner(wrong));
    image
        .observe(&object_key(wrong, 1), &[regexp::OBJECT_TAG])
        .unwrap();
    image
        .observe(
            &regexp_key(regexp::HEADER_PREFIX, wrong),
            &[1, 0, 0, 0, 1, 0],
        )
        .unwrap();
    reject(&image, Key::Owner(wrong));
}

fn regexp_fixture() -> (ObjectId, BTreeMap<PointKey, Vec<u8>>) {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_finalization_cells_compartment(&mut group, 1, &[]).unwrap();
    execute(
        &mut group,
        r#"
        globalThis.regexp = /a/;
        regexp.lastIndex = {};
        Object.freeze(regexp);
    "#,
    );
    let global = compartment_global(&mut group, 1).unwrap().unwrap();
    let owner = guest_object(&mut group, global, "regexp");
    let inventory = group.finalization_inventory().unwrap();
    let grant = Budget {
        record_operations: 64,
        logical_bytes: 1 << 20,
    };
    let mut cursor = None;
    let mut points = BTreeMap::new();
    loop {
        match inventory
            .next_point(cursor.as_ref(), grant)
            .outcome
            .unwrap()
        {
            InventoryResult::Point {
                cursor: next,
                value,
            } => {
                points.insert(next.key().clone(), value);
                cursor = Some(next);
            }
            InventoryResult::Exhausted => break,
            InventoryResult::Deferred => panic!("guest inventory deferred"),
        }
    }
    (owner, points)
}

fn regexp_image(points: &BTreeMap<PointKey, Vec<u8>>) -> Image {
    let mut image = Image::default();
    for (key, value) in points {
        image.observe(key, value).unwrap();
    }
    image
}

#[test]
fn regexp_replay_uses_exact_runtime_points_and_accepts_frozen_object_last_index() {
    let (owner, points) = regexp_fixture();
    let image = regexp_image(&points);
    let selected: BTreeSet<_> = regexp_probe_keys(owner).into_iter().collect();
    assert_eq!(
        image
            .verify(Key::Owner(owner), &authority::Image::default())
            .unwrap(),
        Joined::NeedsRegExpValidation { owner }
    );

    let mut reads = BTreeSet::new();
    image
        .verify_regexp(owner, |key, width| {
            assert!(reads.insert(key.clone()), "duplicate RegExp exact probe");
            let record = &points[key];
            assert!(record.len() <= width);
            Ok(Some(record.clone()))
        })
        .unwrap();
    assert_eq!(reads, selected);
}

#[test]
fn regexp_replay_rejects_bad_pattern_and_each_corrupt_last_index_join() {
    let (owner, points) = regexp_fixture();
    let [_, source, enumerable, descriptor, count, slot, position] = regexp_probe_keys(owner);
    for (key, replacement) in [
        (source, utf16([u16::from(b'(')])),
        (enumerable, vec![1]),
        (
            descriptor,
            crate::heap::property::OwnProperty::encode_data(&Value::Undefined, true, false, true),
        ),
        (count, vec![0; 16]),
        (slot.clone(), vec![0; points[&slot].len()]),
        (position, 1u64.to_be_bytes().to_vec()),
    ] {
        let mut snapshot = points.clone();
        snapshot.insert(key.clone(), replacement);
        let image = regexp_image(&snapshot);
        let error = image
            .verify_regexp(owner, |probe, _| Ok(snapshot.get(probe).cloned()))
            .unwrap_err();
        assert_eq!(error.kind, StoreErrorKind::Corrupt, "{key:?}");
    }
}

#[test]
fn regexp_replay_requires_owner_extent_and_disallows_a_second_last_index_slot() {
    let (owner, points) = regexp_fixture();
    let mut wrong_floor = points.clone();
    wrong_floor.insert(
        PointKey {
            space: Space::Allocation,
            key: OBJECT_ALLOCATION_KEY.to_vec(),
        },
        0u64.to_be_bytes().to_vec(),
    );
    let image = regexp_image(&wrong_floor);
    assert_eq!(
        image
            .verify_regexp(owner, |_, _| panic!("out-of-range RegExp must not read"))
            .unwrap_err()
            .kind,
        StoreErrorKind::Corrupt,
    );

    let mut duplicate = points;
    let [_, _, _, _, _, slot, _] = regexp_probe_keys(owner);
    let mut extra = slot.clone();
    *extra.key.last_mut().unwrap() = 1;
    duplicate.insert(extra, duplicate[&slot].clone());
    let image = regexp_image(&duplicate);
    assert_eq!(
        image
            .verify_regexp(owner, |_, _| panic!("misplaced lastIndex must not read"))
            .unwrap_err()
            .kind,
        StoreErrorKind::Corrupt,
    );
}
