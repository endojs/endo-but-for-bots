use super::*;
use crate::{
    heap::{encode_value, object_key, property_key, value::encode_intrinsic_reference, Heap},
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

fn string(text: &str) -> OwnKey {
    OwnKey::String(text.encode_utf16().collect())
}

fn global_property(group: &mut impl StoreGroup, global: ObjectId, name: &str) -> Value {
    Heap::new(group)
        .get_property(global, &name.encode_utf16().collect::<Vec<_>>())
        .unwrap()
}

fn object(group: &mut impl StoreGroup, global: ObjectId, name: &str) -> ObjectId {
    let Value::Object(id) = global_property(group, global, name) else {
        panic!("expected object {name}");
    };
    id
}

#[test]
fn guest_shapes_preserve_live_keys_and_separate_descriptor_edges_from_indexes() {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_finalization_cells_compartment(&mut group, COMPARTMENT, &[]).unwrap();
    let source = r#"
        globalThis.proto = {};
        globalThis.valueObject = {};
        globalThis.getter = () => valueObject;
        globalThis.setter = value => {};
        globalThis.symbol = Symbol();
        globalThis.deleted = Symbol();
        globalThis.receiver = Object.create(proto);
        receiver.x = valueObject;
        receiver[deleted] = getter;
        Object.defineProperty(receiver, symbol, {get: getter, set: setter});
        receiver[Symbol.species] = 1;
        receiver[Symbol.iterator] = getter;
        delete receiver[deleted];
        Object.preventExtensions(receiver);
        globalThis.array = [];
        Object.defineProperty(array, 'length', {writable: false});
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
    let owner = object(&mut group, global, "receiver");
    let proto = object(&mut group, global, "proto");
    let value = object(&mut group, global, "valueObject");
    let getter = object(&mut group, global, "getter");
    let setter = object(&mut group, global, "setter");
    let array = object(&mut group, global, "array");
    let Value::DynamicSymbol(symbol) = global_property(&mut group, global, "symbol") else {
        panic!("expected dynamic symbol");
    };
    let Value::DynamicSymbol(deleted) = global_property(&mut group, global, "deleted") else {
        panic!("expected deleted dynamic symbol");
    };
    let species = PROFILE.manifest().symbol("species").unwrap();
    let iterator = PROFILE.manifest().symbol("iterator").unwrap();
    let relevant = [
        &owner.to_bytes()[..],
        &array.to_bytes()[..],
        &getter.to_bytes()[..],
    ];
    let source = group.finalization_inventory().unwrap();
    let allowance = Budget {
        record_operations: 32,
        logical_bytes: 262_144,
    };
    let mut after = None;
    let mut roles = Vec::new();
    loop {
        match source
            .next_point(after.as_ref(), allowance)
            .outcome
            .unwrap()
        {
            InventoryResult::Point { cursor, value } => {
                let key = cursor.key();
                if key
                    .key
                    .get(1..9)
                    .is_some_and(|bytes| relevant.contains(&bytes))
                {
                    roles.extend(decode_point(key, &value).unwrap());
                }
                after = Some(cursor);
            }
            InventoryResult::Exhausted => break,
            InventoryResult::Deferred => panic!("expected advancing allowance"),
        }
    }

    assert!(roles.contains(&Role::Prototype {
        owner,
        target: Some(Identity::Object(proto)),
    }));
    assert!(roles.contains(&Role::Property {
        owner,
        key: string("x"),
        symbol_key: None,
        descriptor: Descriptor::Data {
            value: Some(Identity::Object(value)),
            writable: true,
        },
        enumerable: true,
        configurable: true,
    }));
    assert!(roles.contains(&Role::Enumerable {
        owner,
        key: string("x"),
        enumerable: true,
    }));
    assert!(roles.contains(&Role::Property {
        owner,
        key: OwnKey::DynamicSymbol(symbol),
        symbol_key: Some(Identity::DynamicSymbol(symbol)),
        descriptor: Descriptor::Accessor {
            get: Some(Identity::Object(getter)),
            set: Some(Identity::Object(setter)),
        },
        enumerable: false,
        configurable: false,
    }));
    assert!(roles.contains(&Role::Property {
        owner,
        key: OwnKey::Symbol(species),
        symbol_key: Some(Identity::WellKnownSymbol(species)),
        descriptor: Descriptor::Data {
            value: None,
            writable: true,
        },
        enumerable: true,
        configurable: true,
    }));
    assert!(roles.contains(&Role::Property {
        owner,
        key: OwnKey::Symbol(iterator),
        symbol_key: Some(Identity::WellKnownSymbol(iterator)),
        descriptor: Descriptor::Data {
            value: Some(Identity::Object(getter)),
            writable: true,
        },
        enumerable: true,
        configurable: true,
    }));
    assert!(roles.contains(&Role::KeyCount {
        owner,
        count: 4,
        next_ordinal: 5,
    }));
    assert!(roles.contains(&Role::KeySlot {
        owner,
        position: 1,
        ordinal: 4,
        key: OwnKey::Symbol(iterator),
    }));
    assert!(roles.contains(&Role::KeyPosition {
        owner,
        key: OwnKey::Symbol(iterator),
        position: 1,
    }));
    assert!(!roles.iter().any(|role| matches!(
        role,
        Role::Property { key: OwnKey::DynamicSymbol(id), .. }
        | Role::KeySlot { key: OwnKey::DynamicSymbol(id), .. }
        | Role::KeyPosition { key: OwnKey::DynamicSymbol(id), .. } if *id == deleted
    )));
    assert!(roles.contains(&Role::NonExtensible(owner)));
    assert!(roles.contains(&Role::NonWritableArrayLength(array)));
    assert!(roles.contains(&Role::Property {
        owner: getter,
        key: string("length"),
        symbol_key: None,
        descriptor: Descriptor::FunctionMetadata,
        enumerable: false,
        configurable: true,
    }));
}

fn point(owner: ObjectId, prefix: u8, suffix: &[u8]) -> PointKey {
    let mut key = object_key(owner, prefix);
    key.key.extend_from_slice(suffix);
    key
}

#[test]
fn prototype_accepts_null_and_intrinsic_names_and_rejects_bad_local_roles() {
    let owner = ObjectId::from_bytes(1u64.to_be_bytes());
    let prototype_key = object_key(owner, PROTOTYPE_PREFIX);
    let intrinsic = PROFILE.manifest().intrinsic("Map").unwrap();
    assert_eq!(
        decode_point(&prototype_key, &[1]).unwrap(),
        Some(Role::Prototype {
            owner,
            target: None
        }),
    );
    assert_eq!(
        decode_point(&prototype_key, &encode_intrinsic_reference(intrinsic)).unwrap(),
        Some(Role::Prototype {
            owner,
            target: Some(Identity::Intrinsic(intrinsic)),
        }),
    );
    let authority = ObjectId::from_bytes(2u64.to_be_bytes());
    let output = Native::ByteOut {
        identity: authority,
        tag: u32::MAX,
    };
    assert_eq!(
        decode_point(&prototype_key, &encode_value(&Value::Native(output))).unwrap(),
        Some(Role::Prototype {
            owner,
            target: Some(Identity::ByteOut {
                authority,
                operation: u32::MAX,
            }),
        }),
    );
    let name_key = property_key(owner, &"name".encode_utf16().collect::<Vec<_>>());
    assert_eq!(
        decode_point(&name_key, &[9, 5, 0, b'f']).unwrap(),
        Some(Role::Property {
            owner,
            key: string("name"),
            symbol_key: None,
            descriptor: Descriptor::FunctionMetadata,
            enumerable: false,
            configurable: true,
        }),
    );
    let length_key = property_key(owner, &"length".encode_utf16().collect::<Vec<_>>());
    let length_record = [&[9][..], &encode_value(&Value::Number(2.0))].concat();
    assert_eq!(
        decode_point(&length_key, &length_record).unwrap(),
        Some(Role::Property {
            owner,
            key: string("length"),
            symbol_key: None,
            descriptor: Descriptor::FunctionMetadata,
            enumerable: false,
            configurable: true,
        }),
    );

    let malformed = [
        (name_key, length_record),
        (length_key, vec![9, 5, 0, b'f']),
        (property_key(owner, &[0]), vec![9, 5, 0, b'f']),
        (
            point(owner, SPECIES_PROPERTY_PREFIX, &[]),
            vec![9, 5, 0, b'f'],
        ),
        (point(owner, STRING_PROPERTY_PREFIX, &[0]), vec![0]),
        (property_key(owner, &[0]), vec![10, 7, 0]),
        (property_key(owner, &[0]), vec![8, 0, 1, 1]),
        (
            property_key(owner, &[0]),
            [&[5][..], &vec![0; MAX_VALUE_BYTES + 1]].concat(),
        ),
        (point(owner, SYMBOL_PREFIX, b"species"), vec![0]),
        (point(owner, SPECIES_PROPERTY_PREFIX, &[0]), vec![0]),
        (point(owner, DYNAMIC_SYMBOL_PREFIX, &[0; 8]), vec![0]),
        (point(owner, ENUMERABLE_PREFIX, &[0, 1]), vec![2]),
        (object_key(owner, property_index::COUNT), vec![0; 16]),
        (
            point(owner, property_index::SLOT, &[0; 8]),
            [&[0; 8][..], &[STRING_PROPERTY_PREFIX, 0]].concat(),
        ),
        (
            point(owner, property_index::POSITION, &[DYNAMIC_SYMBOL_PREFIX]),
            vec![0; 8],
        ),
        (prototype_key.clone(), encode_value(&Value::Object(owner))),
        (prototype_key, encode_value(&Value::Native(Native::Map))),
        (object_key(owner, EXTENSIBILITY_PREFIX), vec![0]),
        (point(owner, ARRAY_LENGTH_PREFIX, &[1]), vec![1]),
    ];
    for (key, record) in malformed {
        assert_eq!(
            decode_point(&key, &record).unwrap_err().kind,
            StoreErrorKind::Corrupt,
            "{key:?}",
        );
    }

    assert_eq!(decode_point(&object_key(owner, 1), &[1]).unwrap(), None);
}
