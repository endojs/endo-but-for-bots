use super::*;
use crate::{
    heap::{decode_admitted_object, encode_value, object_key, Heap, Object},
    program_wire::{compile_artifact_for_profile, install_for_profile},
    store::{
        finalization_inventory::{Budget, FinalizationInventorySource, InventoryResult},
        MemoryStore, Store, StoreErrorKind, StoreGroup,
    },
    vm::{
        compartment_global, create_finalization_cells_compartment, run_delivery, DeliveryProgress,
    },
};

const COMPARTMENT: u64 = 1;

fn object(group: &mut impl StoreGroup, global: ObjectId, name: &str) -> ObjectId {
    let Value::Object(id) = Heap::new(group)
        .get_property(global, &name.encode_utf16().collect::<Vec<_>>())
        .unwrap()
    else {
        panic!("expected object {name}");
    };
    id
}

#[test]
fn guest_clear_preserves_history_and_iterator_cursor_has_an_edge_only_while_open() {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_finalization_cells_compartment(&mut group, COMPARTMENT, &[]).unwrap();
    let source = r#"
        globalThis.retired = {};
        globalThis.removed = {};
        globalThis.live = {};
        globalThis.collection = new Set();
        collection.add(retired);
        collection.clear();
        collection.add(removed);
        collection.add(live);
        collection.delete(removed);
        collection.add(Symbol.iterator);
        globalThis.openIterator = collection.values();
        openIterator.next();
        globalThis.closedIterator = collection.entries();
        closedIterator.next();
        closedIterator.next();
        closedIterator.next();
    "#;
    let artifact = compile_artifact_for_profile(source, PROFILE).unwrap();
    install_for_profile(&mut group, COMPARTMENT, &artifact, PROFILE).unwrap();
    assert!(matches!(
        run_delivery(&mut group, COMPARTMENT, source, 100_000).unwrap(),
        DeliveryProgress::Quiescent { .. }
    ));
    let global = compartment_global(&mut group, COMPARTMENT)
        .unwrap()
        .unwrap();
    let owner = object(&mut group, global, "collection");
    let retired = object(&mut group, global, "retired");
    let removed = object(&mut group, global, "removed");
    let live = object(&mut group, global, "live");
    let open = object(&mut group, global, "openIterator");
    let closed = object(&mut group, global, "closedIterator");
    let symbol = PROFILE.manifest().symbol("iterator").unwrap();

    let source = group.finalization_inventory().unwrap();
    let allowance = Budget {
        record_operations: 32,
        logical_bytes: 262_144,
    };
    let mut after = None;
    let mut roles = Vec::new();
    let header_key = object_key(owner, 1);
    let mut metadata = None;
    loop {
        match source
            .next_point(after.as_ref(), allowance)
            .outcome
            .unwrap()
        {
            InventoryResult::Point { cursor, value } => {
                if *cursor.key() == header_key {
                    let Object::Set(set) = decode_admitted_object(&value, PROFILE).unwrap() else {
                        panic!("expected Set metadata");
                    };
                    metadata = Some(set);
                }
                roles.extend(decode_point(cursor.key(), &value).unwrap());
                after = Some(cursor);
            }
            InventoryResult::Exhausted => break,
            InventoryResult::Deferred => panic!("expected advancing allowance"),
        }
    }
    let metadata = metadata.unwrap();
    assert_eq!((metadata.size, metadata.first, metadata.next), (2, 1, 4));

    let members: Vec<_> = roles
        .iter()
        .filter_map(|role| match role {
            Role::Member {
                owner: member_owner,
                generation,
                ordinal,
                candidate,
                ..
            } if *member_owner == owner => Some((*generation, *ordinal, *candidate)),
            _ => None,
        })
        .collect();
    assert_eq!(
        members
            .iter()
            .filter(|(generation, _, _)| *generation < metadata.first)
            .copied()
            .collect::<Vec<_>>(),
        [(0, 0, Some(Identity::Object(retired)))],
    );
    let active: Vec<_> = members
        .iter()
        .filter(|(generation, _, _)| *generation == metadata.first)
        .map(|(_, ordinal, candidate)| (*ordinal, *candidate))
        .collect();
    assert_eq!(
        active,
        [
            (2, Some(Identity::Object(live))),
            (3, Some(Identity::WellKnownSymbol(symbol))),
        ]
    );
    assert!(members
        .iter()
        .all(|(_, _, candidate)| *candidate != Some(Identity::Object(removed))));
    assert!(roles.contains(&Role::Order {
        owner,
        generation: 0,
        ordinal: 0,
        encoded_value: encode_value(&Value::Object(retired)),
    }));
    assert!(roles.contains(&Role::Order {
        owner,
        generation: 1,
        ordinal: 2,
        encoded_value: encode_value(&Value::Object(live)),
    }));
    assert!(!roles.iter().any(|role| matches!(
        role,
        Role::Order {
            owner: order_owner,
            generation: 1,
            ordinal: 1,
            ..
        } if *order_owner == owner
    )));
    let leaf = Node {
        depth: 15,
        prefix: 0,
    };
    assert!(roles.contains(&Role::Mask {
        owner,
        generation: 0,
        node: leaf,
        mask: 1,
    }));
    assert!(roles.contains(&Role::Mask {
        owner,
        generation: 1,
        node: leaf,
        mask: 0b1100,
    }));
    assert!(roles.contains(&Role::Iterator {
        owner: open,
        cursor: Some(SetIteratorCursor {
            set: owner,
            next: 3,
        }),
    }));
    assert!(roles.contains(&Role::Iterator {
        owner: closed,
        cursor: None,
    }));
}

fn id(value: u64) -> ObjectId {
    ObjectId::from_bytes(value.to_be_bytes())
}

fn point(owner: ObjectId, prefix: u8, generation: u64, suffix: &[u8]) -> PointKey {
    let mut key = object_key(owner, prefix);
    key.key.extend_from_slice(&generation.to_be_bytes());
    key.key.extend_from_slice(suffix);
    key
}

#[test]
fn scalar_members_have_no_identity_and_bad_set_points_are_corrupt() {
    let owner = id(1);
    let scalar = encode_value(&Value::Number(0.0));
    let member = point(owner, MEMBER, 2, &scalar);
    assert_eq!(
        decode_point(&member, &3u64.to_be_bytes()).unwrap(),
        Some(Role::Member {
            owner,
            generation: 2,
            ordinal: 3,
            encoded_value: scalar,
            candidate: None,
        }),
    );
    let negative_zero = encode_value(&Value::Number(-0.0));
    let mask_key = point(owner, MASK, 0, &[0; 9]);
    let invalid_depth = point(owner, MASK, 0, &[&[16][..], &[0; 8]].concat());
    let invalid_prefix = point(owner, MASK, 0, &[&[0][..], &1u64.to_be_bytes()].concat());
    let self_cursor = [&[1][..], &[0; 8], &owner.to_bytes()].concat();
    for (address, record) in [
        (object_key(owner, MEMBER), vec![0; 8]),
        (point(owner, MEMBER, 0, &negative_zero), vec![0; 8]),
        (point(owner, MEMBER, 0, &[0]), vec![0; 7]),
        (
            point(owner, MEMBER, 0, &[0]),
            u64::MAX.to_be_bytes().to_vec(),
        ),
        (member, 1u64.to_be_bytes().to_vec()),
        (point(owner, ORDER, 0, &[0; 7]), vec![0]),
        (point(owner, ORDER, 0, &u64::MAX.to_be_bytes()), vec![0]),
        (point(owner, ORDER, 0, &[0; 8]), negative_zero),
        (
            point(owner, ORDER, 0, &[0; 8]),
            vec![5; MAX_VALUE_BYTES + 1],
        ),
        (mask_key.clone(), vec![0; 2]),
        (mask_key, vec![1]),
        (invalid_depth, vec![0, 1]),
        (invalid_prefix, vec![0, 1]),
        (object_key(owner, CURSOR), vec![1]),
        (object_key(owner, CURSOR), self_cursor),
        (point(owner, CURSOR, 0, &[]), vec![0]),
    ] {
        assert_eq!(
            decode_point(&address, &record).unwrap_err().kind,
            StoreErrorKind::Corrupt,
            "{address:?}",
        );
    }
    assert_eq!(decode_point(&object_key(owner, 1), &[1]).unwrap(), None);
}
