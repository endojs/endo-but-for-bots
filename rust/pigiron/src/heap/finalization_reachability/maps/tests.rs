use crate::{heap::encode_value, store::StoreErrorKind};

#[cfg(feature = "gc-queries")]
use crate::{
    heap::{decode_admitted_object, object_key, Heap, Native, Object},
    program_wire::{compile_artifact_for_profile, install_for_profile},
    store::{MemoryStore, Store, StoreGroup},
    vm::{
        compartment_global, create_finalization_cells_compartment, run_delivery, DeliveryProgress,
        Endowment,
    },
};

use super::*;

#[cfg(feature = "gc-queries")]
fn group_value(group: &mut impl StoreGroup, global: ObjectId, name: &str) -> Value {
    let key: Vec<_> = name.encode_utf16().collect();
    Heap::new(group).get_property(global, &key).unwrap()
}

#[cfg(feature = "gc-queries")]
fn object(group: &mut impl StoreGroup, global: ObjectId, name: &str) -> ObjectId {
    let Value::Object(id) = group_value(group, global, name) else {
        panic!("expected guest object {name}");
    };
    id
}

#[cfg(feature = "gc-queries")]
#[test]
fn guest_map_clear_keeps_history_separate_from_the_active_entry_and_iterator_roles() {
    use crate::store::finalization_inventory::{
        Budget, FinalizationInventorySource, InventoryResult,
    };

    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_finalization_cells_compartment(
        &mut group,
        1,
        &[Endowment {
            name: "emit".into(),
            tag: 7,
        }],
    )
    .unwrap();
    let script = r#"
        globalThis.map = new Map();
        globalThis.oldKey = {};
        globalThis.oldValue = {};
        globalThis.symbolKey = Symbol();
        globalThis.liveValue = {};
        map.set(oldKey, oldValue);
        globalThis.iterator = map.entries();
        globalThis.finished = map.keys();
        finished.next();
        finished.next();
        map.clear();
        map.set(symbolKey, oldValue);
        map.set(symbolKey, liveValue);
        map.set(-0, emit);
        map.set(emit, undefined);
        iterator.next();
    "#;
    let artifact = compile_artifact_for_profile(script, PROFILE).unwrap();
    install_for_profile(&mut group, 1, &artifact, PROFILE).unwrap();
    let completion = run_delivery(&mut group, 1, script, 100_000).unwrap();
    assert!(
        matches!(completion, DeliveryProgress::Quiescent { .. }),
        "{completion:?}"
    );

    let global = compartment_global(&mut group, 1).unwrap().unwrap();
    let map = object(&mut group, global, "map");
    let old_key = object(&mut group, global, "oldKey");
    let old_value = object(&mut group, global, "oldValue");
    let live_value = object(&mut group, global, "liveValue");
    let iterator = object(&mut group, global, "iterator");
    let finished = object(&mut group, global, "finished");
    let symbol = group_value(&mut group, global, "symbolKey");
    let Value::DynamicSymbol(symbol_id) = symbol else {
        panic!("expected an ordinary guest Symbol");
    };
    let emit = group_value(&mut group, global, "emit");
    let Value::Native(Native::ByteOut { identity, tag: 7 }) = emit else {
        panic!("expected the output endowment");
    };
    let byte_out = Identity::ByteOut {
        authority: identity,
        operation: 7,
    };

    let header = object_key(map, 1);
    let inventory = group.finalization_inventory().unwrap();
    let mut after = None;
    let mut roles = Vec::new();
    let mut live_generation = None;
    loop {
        let step = inventory.next_point(
            after.as_ref(),
            Budget {
                record_operations: 32,
                logical_bytes: 1_048_640,
            },
        );
        match step.outcome.unwrap() {
            InventoryResult::Point { cursor, value } => {
                if cursor.key() == &header {
                    let Object::IndexedMap(metadata) =
                        decode_admitted_object(&value, PROFILE).unwrap()
                    else {
                        panic!("expected an indexed Map header");
                    };
                    assert_eq!((metadata.first, metadata.next, metadata.size), (1, 4, 3));
                    live_generation = Some(metadata.first);
                    assert_eq!(decode_point(cursor.key(), &value).unwrap(), None);
                }
                if let Some(role) = decode_point(cursor.key(), &value).unwrap() {
                    roles.push(role);
                }
                after = Some(cursor);
            }
            InventoryResult::Exhausted => break,
            InventoryResult::Deferred => panic!("guest fixture must fit the allowance"),
        }
    }
    let generation = live_generation.expect("Map header is present");

    let entries = [
        (
            0,
            0,
            Value::Object(old_key),
            Some(Identity::Object(old_key)),
            Some(Identity::Object(old_value)),
        ),
        (
            1,
            1,
            symbol,
            Some(Identity::DynamicSymbol(symbol_id)),
            Some(Identity::Object(live_value)),
        ),
        (1, 2, Value::Number(0.0), None, Some(byte_out)),
        (1, 3, emit, Some(byte_out), None),
    ];
    for (generation, ordinal, guest_key, key, value) in entries {
        let key_bytes = encode_value(&guest_key);
        assert!(roles.contains(&Role::EntryCandidate {
            owner: map,
            generation,
            ordinal,
            key_bytes: key_bytes.clone(),
            key,
            value
        }));
        assert!(roles.contains(&Role::Order {
            owner: map,
            generation,
            ordinal,
            key_bytes,
        }));
    }
    for (generation, bits) in [(0, 1), (1, 0b1110)] {
        assert!(roles.contains(&Role::Mask {
            owner: map,
            generation,
            node: Node {
                depth: 15,
                prefix: 0
            },
            bits,
        }));
    }
    assert!(roles.contains(&Role::IteratorCursor {
        owner: iterator,
        cursor: Some(Cursor { map, next: 2 })
    }));
    assert!(roles.contains(&Role::IteratorCursor {
        owner: finished,
        cursor: None
    }));

    let active_roles: Vec<_> = roles
        .iter()
        .filter_map(|role| match role {
            Role::EntryCandidate {
                generation: entry_generation,
                key,
                value,
                ..
            } if *entry_generation == generation => Some((*key, *value)),
            _ => None,
        })
        .collect();
    assert_eq!(active_roles.len(), 3);
    assert!(!active_roles.iter().any(|(key, value)| {
        *key == Some(Identity::Object(old_key)) || *value == Some(Identity::Object(old_value))
    }));
    assert_eq!(roles.len(), 4 * 2 + 16 * 2 + 2, "{roles:?}");
}

fn point(prefix: u8, owner: u64, suffix: &[u8]) -> PointKey {
    PointKey {
        space: Space::Heap,
        key: [&[prefix][..], &owner.to_be_bytes(), suffix].concat(),
    }
}

#[test]
fn map_local_roles_reject_bad_canonical_keys_coordinates_and_frames() {
    let one = 1u64.to_be_bytes();
    let two = 2u64.to_be_bytes();
    let ordinal_one = [&one[..], &[0]].concat();
    let ordinal_max = [&u64::MAX.to_be_bytes()[..], &[0]].concat();
    let entry_key = [&one[..], &[0]].concat();
    let order_key = [&one[..], &one].concat();
    let mask_key = [&one[..], &[0], &[0; 8]].concat();
    let cases = [
        (point(ENTRY_PREFIX, 0, &entry_key), ordinal_one.clone()),
        (point(ENTRY_PREFIX, 1, &one), ordinal_one.clone()),
        (point(ENTRY_PREFIX, 1, &entry_key), one.to_vec()),
        (point(ENTRY_PREFIX, 1, &entry_key), ordinal_max),
        (
            point(ENTRY_PREFIX, 1, &[&two[..], &[0]].concat()),
            ordinal_one.clone(),
        ),
        (
            point(
                ENTRY_PREFIX,
                1,
                &[&one[..], &encode_value(&Value::Number(-0.0))].concat(),
            ),
            ordinal_one,
        ),
        (point(ORDER_PREFIX, 1, &one), vec![0]),
        (
            point(ORDER_PREFIX, 1, &order_key),
            encode_value(&Value::Number(-0.0)),
        ),
        (
            point(ORDER_PREFIX, 1, &order_key),
            vec![5; MAX_VALUE_BYTES + 1],
        ),
        (point(MASK_PREFIX, 1, &mask_key), vec![0, 0]),
        (
            point(MASK_PREFIX, 1, &[&one[..], &[16], &[0; 8]].concat()),
            vec![0, 1],
        ),
        (
            point(MASK_PREFIX, 1, &[&one[..], &[0], &one].concat()),
            vec![0, 1],
        ),
        (point(CURSOR_PREFIX, 1, &[0]), vec![0]),
        (point(CURSOR_PREFIX, 1, &[]), vec![0, 0]),
        (point(CURSOR_PREFIX, 1, &[]), [&[1][..], &[0; 16]].concat()),
    ];
    for (key, value) in cases {
        assert_eq!(
            decode_point(&key, &value).unwrap_err().kind,
            StoreErrorKind::Corrupt,
            "{key:?}"
        );
    }
    let mut shifted = point(ENTRY_PREFIX, 1, &entry_key);
    shifted.space = Space::Execution;
    assert_eq!(decode_point(&shifted, &[]).unwrap(), None);
    assert_eq!(decode_point(&point(1, 1, &[]), &[]).unwrap(), None);
}
