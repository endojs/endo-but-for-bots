use super::*;
use crate::{
    heap::{
        encode_value, object_key,
        property::{ENUMERABLE_PREFIX, PROTOTYPE_PREFIX},
        property_index::{COUNT, POSITION, SLOT},
        property_key, Heap, OwnProperty, Value,
    },
    program_wire::{compile_artifact_for_profile, install_for_profile},
    store::{
        finalization_inventory::{Budget, FinalizationInventorySource, InventoryResult},
        MemoryStore, Store, StoreErrorKind,
    },
    vm::{
        compartment_global, create_finalization_cells_compartment, run_delivery, DeliveryProgress,
    },
};

fn units(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

fn verify_all(
    image: &Image,
    authority: &authority::Image,
) -> Result<Vec<(LocalNode, LocalNode)>, StoreError> {
    let mut edges = Vec::new();
    let mut after = None;
    while let Some(key) = image.next_key(after.as_ref()) {
        edges.extend(image.verify(&key, authority)?.edges());
        after = Some(key);
    }
    Ok(edges)
}

fn fixture(owner: ObjectId) -> Vec<(PointKey, Vec<u8>)> {
    let descriptor = property_key(owner, &units("x"));
    let mut marker = descriptor.clone();
    marker.key[0] = ENUMERABLE_PREFIX;
    let mut slot = object_key(owner, SLOT);
    slot.key.extend_from_slice(&0_u64.to_be_bytes());
    let mut reverse = object_key(owner, POSITION);
    reverse.key.extend_from_slice(&descriptor.key[..1]);
    reverse.key.extend_from_slice(&descriptor.key[9..]);
    let mut slot_record = 5_u64.to_be_bytes().to_vec();
    slot_record.extend_from_slice(&reverse.key[9..]);
    vec![
        (object_key(owner, 1), Object::Ordinary.encode()),
        (
            object_key(owner, COUNT),
            [1_u64.to_be_bytes(), 6_u64.to_be_bytes()].concat(),
        ),
        (
            descriptor,
            OwnProperty::encode_accessor(None, None, true, true),
        ),
        (marker, vec![1]),
        (slot, slot_record),
        (reverse, 0_u64.to_be_bytes().to_vec()),
    ]
}

fn image(rows: &[(PointKey, Vec<u8>)]) -> Result<Image, StoreError> {
    let mut image = Image::default();
    for (key, record) in rows {
        image.observe(key, record)?;
    }
    Ok(image)
}

#[test]
fn shared_prototype_tails_are_settled_once_and_only_ordinary_cycles_fail() {
    const COUNT: u64 = 512;
    let id = |number: u64| ObjectId::read(&number.to_be_bytes()).unwrap();
    let mut rows = Vec::new();
    for number in 1..=COUNT {
        rows.push((object_key(id(number), 1), Object::Ordinary.encode()));
        if number < COUNT {
            rows.push((
                object_key(id(number), PROTOTYPE_PREFIX),
                encode_value(&Value::Object(id(number + 1))),
            ));
        }
    }
    let acyclic = image(&rows).unwrap();
    let authority = authority::Image::default();
    verify_all(&acyclic, &authority).unwrap();
    let mut walk = PrototypeWalk::default();
    assert!((0..4 * COUNT).any(|_| acyclic.prototype_step(&mut walk).unwrap()));
    assert!(acyclic.prototype_step(&mut walk).unwrap());

    rows.push((
        object_key(id(COUNT), PROTOTYPE_PREFIX),
        encode_value(&Value::Object(id(1))),
    ));
    let cyclic = image(&rows).unwrap();
    verify_all(&cyclic, &authority).unwrap();
    let mut walk = PrototypeWalk::default();
    for _ in 0..=COUNT {
        assert!(!cyclic.prototype_step(&mut walk).unwrap());
    }
    assert_eq!(
        cyclic.prototype_step(&mut walk).unwrap_err().kind,
        StoreErrorKind::Corrupt
    );
}

#[test]
fn indexed_shape_uses_dense_positions_and_sparse_ordinals_with_exact_companions() {
    let owner = ObjectId::read(&1_u64.to_be_bytes()).unwrap();
    let rows = fixture(owner);
    let authority = authority::Image::default();
    assert!(verify_all(&image(&rows).unwrap(), &authority)
        .unwrap()
        .is_empty());

    for missing in 0..rows.len() {
        let mut malformed = rows.clone();
        malformed.remove(missing);
        assert_eq!(
            verify_all(&image(&malformed).unwrap(), &authority)
                .unwrap_err()
                .kind,
            StoreErrorKind::Corrupt,
            "accepted fixture missing row {missing}"
        );
    }
    for (index, offset, byte) in [(1, 7, 2), (3, 0, 0), (4, 7, 6), (4, 10, b'y'), (5, 7, 1)] {
        let mut malformed = rows.clone();
        malformed[index].1[offset] = byte;
        assert_eq!(
            verify_all(&image(&malformed).unwrap(), &authority)
                .unwrap_err()
                .kind,
            StoreErrorKind::Corrupt,
            "accepted mutation of row {index}"
        );
    }

    let mut duplicate = rows.clone();
    let mut second_slot = rows[4].clone();
    second_slot.0.key[16] = 1;
    duplicate.push(second_slot);
    assert!(image(&duplicate).is_err());
}

#[test]
fn guest_properties_join_without_invoking_proxy_traps() {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_finalization_cells_compartment(&mut group, 1, &[]).unwrap();
    let source = r#"
        globalThis.value = {};
        globalThis.key = Symbol();
        globalThis.target = function () {};
        globalThis.proxy = new Proxy(target, {
            getPrototypeOf() { throw 0; },
            ownKeys() { throw 0; },
            getOwnPropertyDescriptor() { throw 0; }
        });
        globalThis.owner = Object.create(proxy);
        owner.x = 1;
        owner.y = 2;
        owner.z = 3;
        delete owner.y;
        Object.defineProperty(owner, key, {get: proxy});
        owner[Symbol.species] = value;
        Object.preventExtensions(owner);
        globalThis.nullPrototype = Object.create(null);
        globalThis.array = [, value];
        Object.defineProperty(array, 'length', {writable: false});
        globalThis.string = new String('s');
        string[1] = value;
        globalThis.bytes = new Uint8Array(1);
        bytes['01'] = value;
        globalThis.args = (function () { return arguments; })(value);
        Object.setPrototypeOf(target, owner);
    "#;
    let artifact = compile_artifact_for_profile(source, PROFILE).unwrap();
    install_for_profile(&mut group, 1, &artifact, PROFILE).unwrap();
    assert!(matches!(
        run_delivery(&mut group, 1, source, 120_000).unwrap(),
        DeliveryProgress::Quiescent { .. }
    ));
    let global = compartment_global(&mut group, 1).unwrap().unwrap();
    let get = |group: &mut <MemoryStore as Store>::Group<'_>, name: &str| {
        Heap::new(group).get_property(global, &units(name)).unwrap()
    };
    let Value::Object(owner) = get(&mut group, "owner") else {
        panic!("missing owner")
    };
    let Value::Object(proxy) = get(&mut group, "proxy") else {
        panic!("missing Proxy")
    };
    let Value::Object(value) = get(&mut group, "value") else {
        panic!("missing value")
    };
    let Value::Object(args) = get(&mut group, "args") else {
        panic!("missing arguments")
    };
    let Value::DynamicSymbol(symbol) = get(&mut group, "key") else {
        panic!("missing Symbol")
    };

    let inventory = group.finalization_inventory().unwrap();
    let budget = Budget {
        record_operations: 32,
        logical_bytes: 262_144,
    };
    let mut rows = Vec::new();
    let mut authority = authority::Image::default();
    let mut after = None;
    loop {
        match inventory
            .next_point(after.as_ref(), budget)
            .outcome
            .unwrap()
        {
            InventoryResult::Point { cursor, value } => {
                authority.observe(cursor.key(), &value).unwrap();
                rows.push((cursor.key().clone(), value));
                after = Some(cursor);
            }
            InventoryResult::Exhausted => break,
            InventoryResult::Deferred => panic!("expected an advancing allowance"),
        }
    }
    let guest = image(&rows).unwrap();
    let edges = verify_all(&guest, &authority).unwrap();
    let mut walk = PrototypeWalk::default();
    assert!((0..4 * rows.len()).any(|_| guest.prototype_step(&mut walk).unwrap()));
    for (origin, target) in [
        (owner, Identity::Object(proxy)),
        (owner, Identity::Object(value)),
        (owner, Identity::DynamicSymbol(symbol)),
        (
            owner,
            Identity::WellKnownSymbol(PROFILE.manifest().symbol("species").unwrap()),
        ),
        (args, Identity::Object(value)),
        (
            args,
            Identity::Intrinsic(PROFILE.manifest().intrinsic("ThrowTypeError").unwrap()),
        ),
    ] {
        assert!(edges.contains(&(LocalNode::Object(origin), target.into())));
    }

    let callee = arguments::callee_key(args);
    let stored = rows.iter_mut().find(|(key, _)| key == &callee).unwrap();
    stored.1 = OwnProperty::encode_accessor(None, None, false, false);
    assert_eq!(
        verify_all(&image(&rows).unwrap(), &authority)
            .unwrap_err()
            .kind,
        StoreErrorKind::Corrupt
    );
}
