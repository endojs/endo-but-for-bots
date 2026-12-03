use pigiron::{
    heap::{Native, ObjectKind},
    sqlite::{PointEdge, PointRole},
    vm::Endowment,
};
use pigiron_intrinsic_manifest::{intrinsic, symbol};

use super::{
    assert_point, checkpoint, classify_point, compartment_global,
    create_object_methods_compartment, encode_value, entry_key, heap_key, inventory, mask_key,
    order_key, reach, Heap, NextHead, PointKey, Publication, Scratch, Space, SqliteStore, Value,
    INDEPENDENT_ORDINAL, OBJECT_METHODS_FORMAT, REINSERTED_ORDINAL,
};

#[test]
fn mixed_map_keys_keep_canonical_bytes_and_typed_targets_after_reopen() {
    let scratch = Scratch::new();
    let path = scratch.0.join("mixed-keys.sqlite");
    let store = SqliteStore::open(&path).unwrap();
    let mut group = store.begin(None).unwrap();
    let tag = 93;
    create_object_methods_compartment(
        &mut group,
        1,
        &[Endowment {
            name: "emit".into(),
            tag,
        }],
    )
    .unwrap();
    let global = compartment_global(&mut group, 1).unwrap().unwrap();
    let mut heap = Heap::for_initialization(&mut group);
    let name: Vec<u16> = "emit".encode_utf16().collect();
    let bound = heap.get_property(global, &name).unwrap();
    let Value::Native(Native::ByteOut {
        identity,
        tag: binding_tag,
    }) = bound
    else {
        panic!("expected a provisioned ByteOut identity");
    };
    assert_eq!(binding_tag, tag);
    // Keep the trusted home association while making Map membership the only
    // path to this endowment.
    heap.set_property(global, &name, &Value::Undefined).unwrap();
    let map = heap.allocate(ObjectKind::Map).unwrap();
    heap.set_root("mixed-map", &Value::Object(map)).unwrap();
    let surrogate = Value::String(vec![0xd800, 0x61, 0xdc00]);
    let iterator = symbol("iterator").unwrap();
    let map_intrinsic = intrinsic("Map").unwrap();
    let keys = [
        (
            Value::Number(-0.0),
            Value::Number(0.0),
            Value::Number(-0.0),
            None,
        ),
        (
            Value::Number(f64::from_bits(0x7ff8_0000_0000_0042)),
            Value::Number(f64::NAN),
            Value::from("NaN"),
            None,
        ),
        (surrogate.clone(), surrogate, Value::from("UTF-16"), None),
        (
            Value::Symbol(iterator),
            Value::Symbol(iterator),
            Value::from("Symbol"),
            Some(PointEdge::WellKnownSymbol(iterator)),
        ),
        (
            Value::Native(Native::Intrinsic(map_intrinsic)),
            Value::Native(Native::Map),
            Value::from("native"),
            Some(PointEdge::Intrinsic(Native::Map)),
        ),
        (
            bound.clone(),
            bound.clone(),
            Value::from("endowment"),
            Some(PointEdge::Endowment { identity, tag }),
        ),
    ];
    for (input, _, value, _) in &keys {
        heap.map_set(map, input, value).unwrap();
    }
    assert!(matches!(
        group.commit(
            NextHead {
                revision: "mixed-map".into(),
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
    let result = reach(&points);
    let mut reopened = reader.begin(Some("mixed-map")).unwrap();
    let mut heap = Heap::for_initialization(&mut reopened);
    assert_eq!(heap.get_root("mixed-map").unwrap(), Value::Object(map));
    assert_eq!(heap.map_size(map).unwrap(), keys.len() as u64);
    for (ordinal, (input, canonical, value, edge)) in keys.iter().enumerate() {
        let entry = entry_key(map, 0, canonical);
        let order = order_key(map, 0, ordinal as u64);
        assert_eq!(points[&order], encode_value(canonical));
        assert_eq!(points[&entry][..8], (ordinal as u64).to_be_bytes());
        assert_eq!(points[&entry][8..], encode_value(value));
        for point in [entry, order] {
            assert_point(&points, &result, &point, true, false);
            assert_eq!(
                classify_point(OBJECT_METHODS_FORMAT, &point, &points[&point]).unwrap(),
                PointRole::ObjectCompanion {
                    owner: map,
                    edges: edge.iter().cloned().collect(),
                }
            );
        }
        for lookup in [input, canonical] {
            let read = heap.map_get(map, lookup).unwrap();
            assert_eq!(encode_value(&read), encode_value(value));
        }
    }
    assert!(!points.contains_key(&entry_key(map, 0, &Value::Number(-0.0))));
    assert!(
        matches!(heap.map_get(map, &Value::Number(0.0)).unwrap(), Value::Number(n) if n.to_bits() == (-0.0_f64).to_bits())
    );
    reopened.discard().unwrap();

    let home = PointKey {
        space: Space::Execution,
        key: [
            b"script-endowment-home/".as_slice(),
            &identity.to_bytes(),
            &tag.to_be_bytes(),
        ]
        .concat(),
    };
    assert_point(&points, &result, &home, true, false);
    assert_point(&points, &result, &heap_key(1, identity, &[]), true, false);
    let entry = entry_key(map, 0, &bound);
    let mut wrong_home = points;
    let body = wrong_home.remove(&home).unwrap();
    let mut wrong_tag = home;
    let tag_offset = wrong_tag.key.len() - 4;
    wrong_tag.key[tag_offset..].copy_from_slice(&(tag + 1).to_be_bytes());
    wrong_home.insert(wrong_tag.clone(), body);
    let result = reach(&wrong_home);
    assert_point(&wrong_home, &result, &entry, true, true);
    assert_point(&wrong_home, &result, &wrong_tag, false, false);
    assert_point(
        &wrong_home,
        &result,
        &heap_key(1, identity, &[]),
        false,
        false,
    );
}

#[test]
fn sparse_map_sibling_at_u64_boundary_requires_its_own_child_mask() {
    let fixture = checkpoint(false);
    let mut points = fixture.points;
    let map = fixture.map;
    let first = 1;
    // Move the sole-path object entry from its insertion ordinal to the last
    // allocatable ordinal. The other entries in the original low branch stay untouched.
    let last = u64::MAX - 1;
    let entry = entry_key(map, first, &Value::Object(fixture.key));
    let old_order = points
        .remove(&order_key(map, first, REINSERTED_ORDINAL))
        .unwrap();
    let last_order = order_key(map, first, last);
    points.insert(last_order.clone(), old_order);
    points.get_mut(&entry).unwrap()[..8].copy_from_slice(&last.to_be_bytes());
    points.get_mut(&heap_key(1, map, &[])).unwrap()[9..17].copy_from_slice(&u64::MAX.to_be_bytes());
    let old_leaf = points.get_mut(&mask_key(map, first, 15, 0)).unwrap();
    let old_bits = u16::from_be_bytes(old_leaf.as_slice().try_into().unwrap());
    old_leaf.copy_from_slice(&(old_bits & !(1 << REINSERTED_ORDINAL)).to_be_bytes());
    let root = mask_key(map, first, 0, 0);
    points
        .get_mut(&root)
        .unwrap()
        .copy_from_slice(&(1_u16 | 1 << 15).to_be_bytes());
    let mut prefix = 0xf;
    for depth in 1..16 {
        let digit = (last >> (4 * (15 - depth))) & 0xf;
        points.insert(
            mask_key(map, first, depth, prefix),
            (1_u16 << digit).to_be_bytes().to_vec(),
        );
        prefix = (prefix << 4) | digit;
    }
    let key = heap_key(1, fixture.key, &[]);
    let value = heap_key(1, fixture.value, &[]);
    let low_order = order_key(map, first, INDEPENDENT_ORDINAL);
    let high_branch = mask_key(map, first, 1, 0xf);
    let result = reach(&points);
    for point in [
        &root,
        &high_branch,
        &entry,
        &last_order,
        &low_order,
        &key,
        &value,
    ] {
        assert_point(&points, &result, point, true, false);
    }

    assert!(points.remove(&high_branch).is_some());
    let result = reach(&points);
    for point in [&entry, &last_order] {
        assert_point(&points, &result, point, false, true);
    }
    for point in [&key, &value] {
        assert_point(&points, &result, point, false, false);
    }
    assert_point(&points, &result, &root, true, true);
    assert_point(&points, &result, &low_order, true, false);
}
