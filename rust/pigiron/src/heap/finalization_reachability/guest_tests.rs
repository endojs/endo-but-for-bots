//! Independent role checks over points written by ordinary profile-68 Script.

use core::num::NonZeroU64;

use crate::{
    heap::{encode_value, Heap},
    program_wire::{compile_artifact_for_profile, install_for_profile},
    store::{
        finalization_inventory::{Budget, FinalizationInventorySource, InventoryResult},
        MemoryStore, Store, StoreErrorKind, StoreGroup,
    },
    vm::{
        compartment_global, create_finalization_cells_compartment, run_delivery, DeliveryProgress,
        Endowment,
    },
};

use super::super::{ObjectId, Value};
use super::{decode_point, Identity, OwnerKind, PointRole, PROFILE};

const COMPARTMENT: u64 = 1;

fn execute(group: &mut impl StoreGroup, source: &str) {
    let artifact = compile_artifact_for_profile(source, PROFILE).unwrap();
    install_for_profile(group, COMPARTMENT, &artifact, PROFILE).unwrap();
    let result = run_delivery(group, COMPARTMENT, source, 100_000).unwrap();
    assert!(
        matches!(result, DeliveryProgress::Quiescent { .. }),
        "{result:?}"
    );
}

fn property(group: &mut impl StoreGroup, global: ObjectId, name: &str) -> Value {
    let key: Vec<_> = name.encode_utf16().collect();
    Heap::new(group).get_property(global, &key).unwrap()
}

fn object(group: &mut impl StoreGroup, global: ObjectId, name: &str) -> ObjectId {
    let Value::Object(id) = property(group, global, name) else {
        panic!("expected a guest object in {name}");
    };
    id
}

fn ordinal(value: u64) -> NonZeroU64 {
    NonZeroU64::new(value).unwrap()
}

// FINREACH-COVERAGE-1, FINREACH-IDENTITY-1
#[test]
fn inventory_preserves_separate_weak_and_strong_roles_from_guest_registrations() {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_finalization_cells_compartment(
        &mut group,
        COMPARTMENT,
        &[Endowment {
            name: "out".into(),
            tag: 73,
        }],
    )
    .unwrap();
    execute(
        &mut group,
        r#"
            globalThis.target = {};
            globalThis.held = {};
            globalThis.callback = value => { out(new Uint8Array([0])); };
            globalThis.registry = new FinalizationRegistry(callback);
            globalThis.weakMap = new WeakMap();
            globalThis.weakSet = new WeakSet();
            globalThis.registeredHeld = Symbol.for('holdable only as value');
        "#,
    );

    let global = compartment_global(&mut group, COMPARTMENT)
        .unwrap()
        .unwrap();
    let target = object(&mut group, global, "target");
    // The symbol allocator is independent. Read its current guest-produced
    // ordinal so the weak object and a fresh Symbol share exactly eight bytes.
    let Value::DynamicSymbol(registered_held) = property(&mut group, global, "registeredHeld")
    else {
        panic!("expected a registered symbol");
    };
    let target_number = u64::from_be_bytes(target.to_bytes());
    let additional_symbols = target_number.checked_sub(registered_held.get()).unwrap();
    assert!(additional_symbols > 0);
    execute(
        &mut group,
        &format!(
            r#"
                globalThis.symbol = undefined;
                for (let i = 0; i < {additional_symbols}; i++) globalThis.symbol = Symbol();
                weakMap.set(target, held);
                weakMap.set(symbol, 7);
                weakSet.add(target);
                weakSet.add(symbol);
                registry.register(target, held, target);
                registry.register(symbol, registeredHeld, Symbol.iterator);
                registry.register(FinalizationRegistry, undefined, out);
            "#,
        ),
    );

    let Value::DynamicSymbol(symbol) = property(&mut group, global, "symbol") else {
        panic!("expected an unregistered symbol");
    };
    assert_eq!(symbol.get().to_be_bytes(), target.to_bytes());
    let held = object(&mut group, global, "held");
    let callback = object(&mut group, global, "callback");
    let registry = object(&mut group, global, "registry");
    let weak_map = object(&mut group, global, "weakMap");
    let weak_set = object(&mut group, global, "weakSet");
    let Value::Native(crate::heap::Native::ByteOut { identity, tag }) =
        property(&mut group, global, "out")
    else {
        panic!("expected a native ByteOut");
    };
    assert_eq!(tag, 73);

    let source = group.finalization_inventory().unwrap();
    let allowance = Budget {
        record_operations: 32,
        logical_bytes: 131_200,
    };
    let mut after = None;
    let mut roles = Vec::new();
    let mut unclassified = 0;
    let mut ordinary_header = false;
    let mut checked_corruption = false;
    loop {
        let step = source.next_point(after.as_ref(), allowance);
        match step.outcome.unwrap() {
            InventoryResult::Point { cursor, value } => {
                let key = cursor.key();
                if let Some(role) = decode_point(key, &value).unwrap() {
                    if matches!(role, PointRole::Registration { .. }) {
                        let mut malformed = value.clone();
                        malformed.push(0);
                        assert_eq!(
                            decode_point(key, &malformed).unwrap_err().kind,
                            StoreErrorKind::Corrupt,
                        );
                        checked_corruption = true;
                    }
                    roles.push(role);
                } else {
                    unclassified += 1;
                    ordinary_header |= key == &crate::heap::object_key(target, 1);
                }
                after = Some(cursor);
            }
            InventoryResult::Exhausted => break,
            InventoryResult::Deferred => panic!("the bounded fixture must fit"),
        }
    }

    assert!(
        checked_corruption,
        "expected reached typed registration points"
    );
    assert!(
        unclassified > 0,
        "other points require their own classifiers"
    );
    assert!(
        ordinary_header,
        "an ordinary header is not a weak owner header"
    );
    let mut unknown = crate::heap::object_key(target, 1);
    unknown.key[0] = 0xff;
    assert!(decode_point(&unknown, &[1]).unwrap().is_none());

    let target = Identity::Object(target);
    let symbol = Identity::DynamicSymbol(symbol);
    assert_ne!(target, symbol);
    let token = Identity::WellKnownSymbol(PROFILE.manifest().symbol("iterator").unwrap());
    let constructor = Identity::Intrinsic(
        PROFILE
            .manifest()
            .intrinsic("FinalizationRegistry")
            .unwrap(),
    );
    let byte_out = Identity::ByteOut {
        authority: identity,
        operation: tag,
    };
    let held_width = encode_value(&Value::Object(held)).len();
    let registered_width = encode_value(&Value::DynamicSymbol(registered_held)).len();
    let scalar_width = encode_value(&Value::Number(7.0)).len();

    let expected = [
        PointRole::OwnerHeader {
            owner: weak_map,
            kind: OwnerKind::WeakMap,
        },
        PointRole::OwnerHeader {
            owner: weak_set,
            kind: OwnerKind::WeakSet,
        },
        PointRole::OwnerHeader {
            owner: registry,
            kind: OwnerKind::FinalizationRegistry,
        },
        PointRole::WeakMapMembership {
            owner: weak_map,
            key: target,
            value_width: held_width as u32,
        },
        PointRole::WeakMapMembership {
            owner: weak_map,
            key: symbol,
            value_width: scalar_width as u32,
        },
        PointRole::WeakMapValue {
            owner: weak_map,
            key: target,
            value: Some(Identity::Object(held)),
            width: held_width,
        },
        PointRole::WeakMapValue {
            owner: weak_map,
            key: symbol,
            value: None,
            width: scalar_width,
        },
        PointRole::WeakSetMembership {
            owner: weak_set,
            key: target,
        },
        PointRole::WeakSetMembership {
            owner: weak_set,
            key: symbol,
        },
        PointRole::RegistryState {
            owner: registry,
            realm: COMPARTMENT,
            callback: Identity::Object(callback),
        },
        PointRole::CellAllocationFloor(ordinal(3)),
        PointRole::Registration {
            owner: registry,
            cell: ordinal(1),
            target,
            token: Some(target),
            held_width,
        },
        PointRole::Held {
            owner: registry,
            cell: ordinal(1),
            value: Some(Identity::Object(held)),
            width: held_width,
        },
        PointRole::TokenIndex {
            owner: registry,
            cell: ordinal(1),
            token: target,
        },
        PointRole::Registration {
            owner: registry,
            cell: ordinal(2),
            target: symbol,
            token: Some(token),
            held_width: registered_width,
        },
        PointRole::Held {
            owner: registry,
            cell: ordinal(2),
            value: Some(Identity::DynamicSymbol(registered_held)),
            width: registered_width,
        },
        PointRole::TokenIndex {
            owner: registry,
            cell: ordinal(2),
            token,
        },
        PointRole::Registration {
            owner: registry,
            cell: ordinal(3),
            target: constructor,
            token: Some(byte_out),
            held_width: 1,
        },
        PointRole::Held {
            owner: registry,
            cell: ordinal(3),
            value: None,
            width: 1,
        },
        PointRole::TokenIndex {
            owner: registry,
            cell: ordinal(3),
            token: byte_out,
        },
    ];
    assert_eq!(
        roles.len(),
        expected.len(),
        "unexpected or duplicate roles: {roles:?}"
    );
    for role in expected {
        assert!(roles.contains(&role), "missing {role:?} in {roles:?}");
    }
}
