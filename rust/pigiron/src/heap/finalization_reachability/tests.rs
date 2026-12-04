use super::*;
use crate::{
    heap::{encode_value, object_key, value::encode_intrinsic_reference},
    store::StoreErrorKind,
};

fn id(number: u64) -> ObjectId {
    ObjectId::from_bytes(number.to_be_bytes())
}

fn entry(prefix: u8, owner: ObjectId, suffix: &[u8]) -> PointKey {
    let mut key = object_key(owner, prefix);
    key.key.extend(suffix);
    key
}

#[test]
fn weak_records_preserve_typed_identity_and_do_not_create_strong_key_edges() {
    let owner = id(1);
    let number = 255;
    let symbol = DynamicSymbolId::new(number).unwrap();
    let key = encode_value(&Value::DynamicSymbol(symbol));
    let value = encode_value(&Value::Object(id(number)));
    assert_eq!(
        decode_point(&entry(weak::MAP_MEMBERSHIP, owner, &key), &[0, 0, 0, 9]).unwrap(),
        Some(PointRole::WeakMapMembership {
            owner,
            key: Identity::DynamicSymbol(symbol),
            value_width: 9,
        })
    );
    assert_eq!(
        decode_point(&entry(weak::MAP_VALUE, owner, &key), &value).unwrap(),
        Some(PointRole::WeakMapValue {
            owner,
            key: Identity::DynamicSymbol(symbol),
            value: Some(Identity::Object(id(number))),
            width: 9,
        })
    );
    assert_eq!(
        decode_point(&entry(weak::MAP_VALUE, owner, &key), &[0]).unwrap(),
        Some(PointRole::WeakMapValue {
            owner,
            key: Identity::DynamicSymbol(symbol),
            value: None,
            width: 1,
        })
    );
    assert_eq!(
        decode_point(&entry(weak::SET_MEMBERSHIP, owner, &key), &[1]).unwrap(),
        Some(PointRole::WeakSetMembership {
            owner,
            key: Identity::DynamicSymbol(symbol),
        })
    );
}

#[test]
fn registry_roles_keep_callback_and_held_separate_from_all_weak_roles() {
    let owner = id(1);
    let cell = NonZeroU64::MAX;
    let weak_endpoint = encode_value(&Value::Object(id(6)));
    let byte_out = encode_value(&Value::Native(Native::ByteOut {
        identity: id(6),
        tag: 19,
    }));
    assert_eq!(
        decode_point(
            &cells::owner_state_key(owner),
            &cells::encode_owner_state(u64::MAX, &byte_out).unwrap(),
        )
        .unwrap(),
        Some(PointRole::RegistryState {
            owner,
            realm: u64::MAX,
            callback: Identity::ByteOut {
                authority: id(6),
                operation: 19,
            },
        })
    );
    let intrinsic = PROFILE.manifest().intrinsic("Map").unwrap();
    let held = encode_value(&Value::Native(Native::Map));
    let registration = CellFrame::encode(&weak_endpoint, Some(&weak_endpoint), held.len()).unwrap();
    assert_eq!(
        decode_point(&cells::cell_key(owner, cell), &registration).unwrap(),
        Some(PointRole::Registration {
            owner,
            cell,
            target: Identity::Object(id(6)),
            token: Some(Identity::Object(id(6))),
            held_width: held.len(),
        })
    );
    assert_eq!(
        decode_point(&cells::held_key(owner, cell), &held).unwrap(),
        Some(PointRole::Held {
            owner,
            cell,
            value: Some(Identity::Intrinsic(intrinsic)),
            width: held.len(),
        })
    );
    let range = cells::TokenRange::new(owner, &weak_endpoint).unwrap();
    assert_eq!(
        decode_point(&range.index_key(cell), &cells::TOKEN_INDEX_MARKER).unwrap(),
        Some(PointRole::TokenIndex {
            owner,
            cell,
            token: Identity::Object(id(6)),
        })
    );
    assert_eq!(
        decode_point(&cells::allocation_key(), &cell.get().to_be_bytes()).unwrap(),
        Some(PointRole::CellAllocationFloor(cell))
    );
}

#[test]
fn canonical_manifest_endpoints_keep_intrinsic_and_well_known_symbol_namespaces() {
    let owner = id(1);
    let intrinsic = PROFILE
        .manifest()
        .intrinsic("WeakMap.prototype.set")
        .unwrap();
    let symbol = PROFILE.manifest().symbol("iterator").unwrap();
    let address = entry(
        weak::MAP_VALUE,
        owner,
        &encode_intrinsic_reference(intrinsic),
    );
    assert_eq!(
        decode_point(&address, &encode_value(&Value::Symbol(symbol))).unwrap(),
        Some(PointRole::WeakMapValue {
            owner,
            key: Identity::Intrinsic(intrinsic),
            value: Some(Identity::WellKnownSymbol(symbol)),
            width: 9,
        })
    );
}

#[test]
fn unpaired_registration_and_scalar_held_supply_no_token_or_held_edge() {
    let owner = id(1);
    let cell = NonZeroU64::MIN;
    let callback = encode_value(&Value::Object(id(2)));
    let target = encode_value(&Value::Native(Native::ByteOut {
        identity: id(3),
        tag: u32::MAX,
    }));
    assert_eq!(
        decode_point(
            &cells::owner_state_key(owner),
            &cells::encode_owner_state(0, &callback).unwrap(),
        )
        .unwrap(),
        Some(PointRole::RegistryState {
            owner,
            realm: 0,
            callback: Identity::Object(id(2)),
        })
    );
    assert_eq!(
        decode_point(
            &cells::cell_key(owner, cell),
            &CellFrame::encode(&target, None, 1).unwrap(),
        )
        .unwrap(),
        Some(PointRole::Registration {
            owner,
            cell,
            target: Identity::ByteOut {
                authority: id(3),
                operation: u32::MAX,
            },
            token: None,
            held_width: 1,
        })
    );
    assert_eq!(
        decode_point(&cells::held_key(owner, cell), &[0]).unwrap(),
        Some(PointRole::Held {
            owner,
            cell,
            value: None,
            width: 1,
        })
    );
}

#[test]
fn malformed_local_records_are_corruption_and_other_families_are_unclassified() {
    let owner = id(1);
    let cell = NonZeroU64::MIN;
    let key = encode_value(&Value::Object(id(2)));
    let token = cells::TokenRange::new(owner, &key).unwrap().index_key(cell);
    let noncallable = PROFILE.manifest().intrinsic("Promise.prototype").unwrap();
    let owner_state = cells::encode_owner_state(
        0,
        &encode_value(&Value::Native(Native::from_manifest_id(noncallable))),
    )
    .unwrap();
    let bad_target = CellFrame::encode(&[0, 0, 0], None, 1).unwrap();
    let noncanonical_value =
        encode_intrinsic_reference(PROFILE.manifest().intrinsic("Map").unwrap());
    let corrupt_records = [
        (object_key(owner, 1), vec![weak::MAP_TAG, 0]),
        (object_key(id(0), 1), vec![weak::SET_TAG]),
        (entry(weak::MAP_MEMBERSHIP, owner, &key), vec![0, 0, 0, 0]),
        (entry(weak::MAP_VALUE, owner, &key), noncanonical_value),
        (entry(weak::SET_MEMBERSHIP, owner, &key), vec![0]),
        (entry(weak::SET_MEMBERSHIP, owner, &[7, 1]), vec![1]),
        (cells::owner_state_key(owner), owner_state),
        (cells::cell_key(owner, cell), bad_target),
        (cells::held_key(owner, cell), vec![6, 0]),
        (token.clone(), vec![0]),
        (cells::allocation_key(), vec![0; 8]),
    ];
    for (address, record) in corrupt_records {
        assert_eq!(
            decode_point(&address, &record).unwrap_err().kind,
            StoreErrorKind::Corrupt,
            "{address:?}",
        );
    }
    for (tag, kind) in [
        (weak::MAP_TAG, OwnerKind::WeakMap),
        (weak::SET_TAG, OwnerKind::WeakSet),
        (FINALIZATION_REGISTRY_TAG, OwnerKind::FinalizationRegistry),
    ] {
        assert_eq!(
            decode_point(&object_key(owner, 1), &[tag]).unwrap(),
            Some(PointRole::OwnerHeader { owner, kind })
        );
    }
    assert_eq!(decode_point(&object_key(owner, 1), &[1]).unwrap(), None);
    let wrong_space = PointKey {
        space: Space::Execution,
        key: token.key,
    };
    assert_eq!(decode_point(&wrong_space, &[1]).unwrap(), None);
}
