use super::*;
use crate::{
    heap::{
        encode_value,
        indexed_map::{ENTRY_PREFIX, MASK_PREFIX, ORDER_PREFIX},
        map_iterator::CURSOR_PREFIX,
        object_key, set, Value,
    },
    store::StoreErrorKind,
};

type Record = (PointKey, Vec<u8>);

fn id(number: u64) -> ObjectId {
    ObjectId::from_bytes(number.to_be_bytes())
}

fn header(kind: Kind, owner: ObjectId, first: u64, next: u64, size: u64) -> Record {
    let tag = match kind {
        Kind::Map => 2,
        Kind::Set => set::SET_TAG,
    };
    (
        object_key(owner, 1),
        [
            &[tag][..],
            &size.to_be_bytes(),
            &next.to_be_bytes(),
            &first.to_be_bytes(),
        ]
        .concat(),
    )
}

fn point(owner: ObjectId, tag: u8, generation: u64, suffix: &[u8]) -> PointKey {
    let mut key = object_key(owner, tag);
    key.key.extend_from_slice(&generation.to_be_bytes());
    key.key.extend_from_slice(suffix);
    key
}

fn mask(kind: Kind, owner: ObjectId, generation: u64, depth: u8, prefix: u64, bits: u16) -> Record {
    let tag = match kind {
        Kind::Map => MASK_PREFIX,
        Kind::Set => set::MASK,
    };
    (
        point(
            owner,
            tag,
            generation,
            &[&[depth][..], &prefix.to_be_bytes()].concat(),
        ),
        bits.to_be_bytes().to_vec(),
    )
}

fn rows(kind: Kind, owner: ObjectId, generation: u64, ordinal: u64, member: Value) -> Vec<Record> {
    let (entry_tag, order_tag) = match kind {
        Kind::Map => (ENTRY_PREFIX, ORDER_PREFIX),
        Kind::Set => (set::MEMBER, set::ORDER),
    };
    let canonical = encode_value(&member);
    let mut body = ordinal.to_be_bytes().to_vec();
    if kind == Kind::Map {
        body.extend(encode_value(&Value::Object(id(55))));
    }
    let mut rows = vec![
        (point(owner, entry_tag, generation, &canonical), body),
        (
            point(owner, order_tag, generation, &ordinal.to_be_bytes()),
            canonical,
        ),
    ];
    let mut prefix = 0;
    for (depth, nibble) in format!("{ordinal:016x}").chars().enumerate() {
        let digit = nibble.to_digit(16).unwrap();
        rows.push(mask(
            kind,
            owner,
            generation,
            depth as u8,
            prefix,
            1 << digit,
        ));
        prefix = (prefix << 4) | u64::from(digit);
    }
    rows
}

fn image(records: impl IntoIterator<Item = Record>) -> Image {
    let mut image = Image::default();
    for (key, record) in records {
        assert!(image.observe(&key, &record).unwrap(), "{key:?}");
    }
    image
}

fn joined(image: &Image) -> Result<Vec<Joined>, StoreError> {
    let mut result = Vec::new();
    let mut after = None;
    while let Some(key) = image.next_key(after) {
        result.push(image.verify(key)?);
        after = Some(key);
    }
    Ok(result)
}

fn assert_corrupt(image: &Image, reason: &str) {
    let error = joined(image).unwrap_err();
    assert_eq!(error.kind, StoreErrorKind::Corrupt);
    assert!(error.diagnostic.contains(reason), "{}", error.diagnostic);
}

#[test]
fn only_exact_current_pairs_at_full_width_supply_edges() {
    let owner = id(1);
    let member = Value::Object(id(33));
    let ordinal = u64::MAX - 8;
    for kind in [Kind::Map, Kind::Set] {
        let mut records = rows(kind, owner, 1, ordinal, member.clone());
        // One orphaned archived record is allowed. It can have no active edge.
        records.push(rows(kind, owner, 0, 0, Value::Object(id(34))).remove(0));
        records.push(header(kind, owner, 1, u64::MAX, 1));
        records.reverse();
        let image = image(records);
        assert_eq!(image.next_key(None), Some(Key::Header(owner)));
        assert_eq!(
            image.verify(Key::Slot(kind, owner, 0, 0)).unwrap(),
            Joined::NoEdges
        );
        assert_eq!(
            joined(&image)
                .unwrap()
                .into_iter()
                .filter(|fact| *fact != Joined::NoEdges)
                .collect::<Vec<_>>(),
            [Joined::Entry {
                owner,
                key: Some(LocalNode::Object(id(33))),
                value: (kind == Kind::Map).then_some(LocalNode::Object(id(55))),
            }],
        );
    }
}

#[test]
fn missing_converse_rows_mask_coordinates_and_header_counts_fail_closed() {
    let owner = id(1);
    for kind in [Kind::Map, Kind::Set] {
        let mut valid = rows(kind, owner, 1, 1, Value::Object(id(2)));
        valid.push(header(kind, owner, 1, 3, 1));
        for (missing, reason) in [
            (0, "size disagrees"),
            (1, "entry or order"),
            (2, "root mask disagrees"),
            (6, "mask path"),
        ] {
            let mut records = valid.clone();
            records.remove(missing);
            assert_corrupt(&image(records), reason);
        }
        let mut wrong_order = valid.clone();
        wrong_order[1].1 = encode_value(&Value::Object(id(3)));
        assert_corrupt(&image(wrong_order), "canonical key");

        let mut wrong_leaf = valid.clone();
        wrong_leaf[17].1 = 0b110u16.to_be_bytes().to_vec();
        assert_corrupt(&image(wrong_leaf), "mask path");

        let mut stray_mask = valid.clone();
        stray_mask.push(mask(kind, owner, 1, 15, 1, 1));
        assert_corrupt(&image(stray_mask), "mask disagrees");

        let other_kind = if kind == Kind::Map {
            Kind::Set
        } else {
            Kind::Map
        };
        let mut wrong_owner = valid.clone();
        *wrong_owner.last_mut().unwrap() = header(other_kind, owner, 1, 3, 0);
        assert_corrupt(&image(wrong_owner), "owner brand");

        let mut future = valid.clone();
        future.push(mask(kind, owner, 2, 0, 0, 1));
        assert_corrupt(&image(future), "future generation");

        let mut later_ordinal = valid;
        *later_ordinal.last_mut().unwrap() = header(kind, owner, 1, 2, 1);
        later_ordinal.push(rows(kind, owner, 1, 2, Value::Object(id(3))).remove(1));
        assert_corrupt(&image(later_ordinal), "ordinal outside");
    }
}

#[test]
fn duplicate_rows_are_rejected_without_changing_the_preceding_image() {
    let owner = id(1);
    let mut valid = rows(Kind::Map, owner, 0, 0, Value::Object(id(2)));
    valid.push(header(Kind::Map, owner, 0, 2, 1));
    let mut image = image(valid.clone());
    for (key, record) in valid {
        assert_eq!(
            image.observe(&key, &record).unwrap_err().kind,
            StoreErrorKind::Corrupt
        );
    }
    for (key, record) in [
        rows(Kind::Map, owner, 0, 1, Value::Object(id(2))).remove(0),
        rows(Kind::Map, owner, 0, 0, Value::Object(id(3))).remove(0),
    ] {
        assert_eq!(
            image.observe(&key, &record).unwrap_err().kind,
            StoreErrorKind::Corrupt
        );
    }
    assert_eq!(joined(&image).unwrap().len(), 18);
}

fn iterator_header(owner: ObjectId) -> Record {
    (object_key(owner, 1), vec![11, 0])
}

fn cursor(owner: ObjectId, source: ObjectId, next: u64) -> Record {
    (
        object_key(owner, CURSOR_PREFIX),
        [&[1][..], &next.to_be_bytes(), &source.to_bytes()].concat(),
    )
}

#[test]
fn iterator_requires_both_brands_and_a_cursor_within_the_source_frontier() {
    let source = id(1);
    let owner = id(2);
    let header = header(Kind::Map, source, 6, 6, 0);
    let cursor_key = Key::Iterator(Kind::Map, owner);
    assert_corrupt(
        &image([header.clone(), iterator_header(owner)]),
        "missing collection iterator cursor",
    );
    assert_corrupt(
        &image([header.clone(), cursor(owner, source, 0)]),
        "iterator owner",
    );
    assert_corrupt(
        &image([iterator_header(owner), cursor(owner, source, 0)]),
        "collection owner brand",
    );
    assert_corrupt(
        &image([
            header.clone(),
            iterator_header(owner),
            cursor(owner, source, 7),
        ]),
        "cursor exceeds",
    );
    for next in [0, 6] {
        assert_eq!(
            image([
                header.clone(),
                iterator_header(owner),
                cursor(owner, source, next)
            ])
            .verify(cursor_key)
            .unwrap(),
            Joined::Iterator {
                owner,
                source: Some(source)
            },
        );
    }
    assert_eq!(
        image([
            iterator_header(owner),
            (object_key(owner, CURSOR_PREFIX), vec![0])
        ])
        .verify(cursor_key)
        .unwrap(),
        Joined::Iterator {
            owner,
            source: None
        },
    );
}

#[test]
fn guest_checkpoint_joins_only_current_map_and_set_entries() {
    use super::super::PROFILE;
    use crate::{
        heap::Heap,
        program_wire::{compile_artifact_for_profile, install_for_profile},
        store::{
            finalization_inventory::{Budget, FinalizationInventorySource, InventoryResult},
            MemoryStore, Store, StoreGroup,
        },
        vm::{
            compartment_global, create_finalization_cells_compartment, run_delivery,
            DeliveryProgress,
        },
    };

    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_finalization_cells_compartment(&mut group, 1, &[]).unwrap();
    let source = r#"
        globalThis.map = new Map();
        globalThis.set = new Set();
        globalThis.dead = {};
        globalThis.key = {};
        globalThis.value = {};
        map.set(dead, dead);
        set.add(dead);
        globalThis.iterator = set.values();
        map.clear();
        set.clear();
        map.set(key, value);
        map.set(value, dead);
        map.delete(value);
        set.add(value);
        iterator.next();
    "#;
    let artifact = compile_artifact_for_profile(source, PROFILE).unwrap();
    install_for_profile(&mut group, 1, &artifact, PROFILE).unwrap();
    assert!(matches!(
        run_delivery(&mut group, 1, source, 100_000).unwrap(),
        DeliveryProgress::Quiescent { .. }
    ));
    fn object(group: &mut impl StoreGroup, global: ObjectId, key: &str) -> ObjectId {
        let Value::Object(id) = Heap::new(group)
            .get_property(global, &key.encode_utf16().collect::<Vec<_>>())
            .unwrap()
        else {
            panic!("{key} is not an object");
        };
        id
    }
    let global = compartment_global(&mut group, 1).unwrap().unwrap();
    let map = object(&mut group, global, "map");
    let set = object(&mut group, global, "set");
    let iterator = object(&mut group, global, "iterator");
    let key = object(&mut group, global, "key");
    let value = object(&mut group, global, "value");
    let inventory = group.finalization_inventory().unwrap();
    let budget = Budget {
        record_operations: 32,
        logical_bytes: 262_144,
    };
    let mut after = None;
    let mut image = Image::default();
    loop {
        match inventory
            .next_point(after.as_ref(), budget)
            .outcome
            .unwrap()
        {
            InventoryResult::Point { cursor, value } => {
                image.observe(cursor.key(), &value).unwrap();
                after = Some(cursor);
            }
            InventoryResult::Exhausted => break,
            InventoryResult::Deferred => panic!("budget should advance"),
        }
    }
    assert_eq!(
        joined(&image)
            .unwrap()
            .into_iter()
            .filter(|fact| *fact != Joined::NoEdges)
            .collect::<Vec<_>>(),
        [
            Joined::Entry {
                owner: map,
                key: Some(LocalNode::Object(key)),
                value: Some(LocalNode::Object(value))
            },
            Joined::Entry {
                owner: set,
                key: Some(LocalNode::Object(value)),
                value: None
            },
            Joined::Iterator {
                owner: iterator,
                source: Some(set)
            },
        ],
    );
}
