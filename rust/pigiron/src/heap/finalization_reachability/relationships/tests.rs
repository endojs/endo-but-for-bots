use super::*;
use crate::{heap::ObjectId, store::StoreErrorKind};

use super::super::{Identity, PROFILE};

const CELL: NonZeroU64 = NonZeroU64::MIN;

fn id(number: u64) -> ObjectId {
    ObjectId::from_bytes(number.to_be_bytes())
}

fn object(number: u64) -> Identity {
    Identity::Object(id(number))
}

fn brand(owner: u64, kind: OwnerKind) -> PointRole {
    PointRole::OwnerHeader {
        owner: id(owner),
        kind,
    }
}

fn map_membership(owner: u64, key: Identity, width: u32) -> PointRole {
    PointRole::WeakMapMembership {
        owner: id(owner),
        key,
        value_width: width,
    }
}

fn map_value(owner: u64, key: Identity, width: usize) -> PointRole {
    PointRole::WeakMapValue {
        owner: id(owner),
        key,
        value: None,
        width,
    }
}

fn state(owner: u64) -> PointRole {
    PointRole::RegistryState {
        owner: id(owner),
        realm: 99,
        callback: object(3),
    }
}

fn registration(owner: u64, token: Option<Identity>) -> PointRole {
    PointRole::Registration {
        owner: id(owner),
        cell: CELL,
        target: object(4),
        token,
        held_width: 9,
    }
}

fn held(owner: u64, value: Option<Identity>, width: usize) -> PointRole {
    PointRole::Held {
        owner: id(owner),
        cell: CELL,
        value,
        width,
    }
}

fn index(owner: u64, token: Identity) -> PointRole {
    PointRole::TokenIndex {
        owner: id(owner),
        cell: CELL,
        token,
    }
}

fn image(points: impl IntoIterator<Item = PointRole>) -> Image {
    let mut image = Image::default();
    for point in points {
        image.insert(point).unwrap();
    }
    image
}

fn registry_image() -> Image {
    image([
        PointRole::CellAllocationFloor(CELL),
        brand(1, OwnerKind::FinalizationRegistry),
        state(1),
    ])
}

fn corrupt_at(image: &Image, key: Key, reason: &str) {
    let error = image.verify(key).unwrap_err();
    assert_eq!(error.kind, StoreErrorKind::Corrupt);
    assert!(error.diagnostic.contains(reason), "{}", error.diagnostic);
}

#[test]
fn current_group_accepts_both_orders_of_exact_weak_map_pairs_and_keeps_key_types() {
    use crate::heap::DynamicSymbolId;

    let owner = id(1);
    let weak_set = id(5);
    let object_key = object(2);
    let symbol_key = Identity::DynamicSymbol(DynamicSymbolId::new(2).unwrap());
    let points = [
        map_value(1, symbol_key, 1),
        map_membership(1, object_key, 1),
        map_membership(1, symbol_key, 1),
        map_value(1, object_key, 1),
        brand(1, OwnerKind::WeakMap),
        brand(5, OwnerKind::WeakSet),
        PointRole::WeakSetMembership {
            owner: weak_set,
            key: object_key,
        },
    ];
    let mut image = image(points);
    assert_eq!(
        image
            .insert(map_membership(1, symbol_key, 17))
            .unwrap_err()
            .kind,
        StoreErrorKind::Corrupt,
    );
    for duplicate in [map_value(1, object_key, 17), points[6]] {
        assert_eq!(
            image.insert(duplicate).unwrap_err().kind,
            StoreErrorKind::Corrupt,
        );
    }
    for key in [object_key.into(), symbol_key.into()] {
        assert_eq!(
            image.verify(Key::WeakMap(owner, key)).unwrap(),
            Joined::WeakMap {
                owner,
                key,
                value: None,
            },
        );
    }
    assert_eq!(
        image
            .verify(Key::WeakSet(weak_set, object_key.into()))
            .unwrap(),
        Joined::WeakSet {
            owner: weak_set,
            key: object_key.into(),
        },
    );
    let mut after = None;
    let expected = [
        Key::Owner(owner),
        Key::Owner(weak_set),
        Key::WeakMap(owner, object_key.into()),
        Key::WeakMap(owner, symbol_key.into()),
        Key::WeakSet(weak_set, object_key.into()),
    ];
    for expected in expected {
        let next = image.next_key(after);
        assert_eq!(next, Some(expected));
        after = next;
    }
    assert_eq!(image.next_key(after), None);
    corrupt_at(
        &image,
        Key::WeakMap(owner, object(3).into()),
        "unknown weak or finalization relationship key",
    );
}

#[test]
fn weak_map_verification_rejects_stray_companions_widths_and_owner_mismatches() {
    let candidates = [
        (
            vec![
                brand(1, OwnerKind::WeakMap),
                map_membership(1, object(2), 1),
            ],
            "missing WeakMap membership or value",
        ),
        (
            vec![brand(1, OwnerKind::WeakMap), map_value(1, object(2), 1)],
            "missing WeakMap membership or value",
        ),
        (
            vec![
                brand(1, OwnerKind::WeakMap),
                map_membership(1, object(2), 1),
                map_value(1, object(2), 9),
            ],
            "width disagrees",
        ),
        (
            vec![
                brand(1, OwnerKind::WeakSet),
                map_membership(1, object(2), 1),
                map_value(1, object(2), 1),
            ],
            "incorrect weak or finalization owner",
        ),
        (
            vec![map_membership(1, object(2), 1), map_value(1, object(2), 1)],
            "missing weak or finalization owner",
        ),
    ];
    for (roles, reason) in candidates {
        let image = image(roles);
        let map_key = Key::WeakMap(id(1), object(2).into());
        assert_eq!(image.next_key(Some(Key::Owner(id(1)))), Some(map_key));
        corrupt_at(&image, map_key, reason);
    }
}

#[test]
fn cell_join_requires_exact_token_and_held_companions_and_an_issued_ordinal() {
    let key = Key::Cell(CELL);
    for (extra, reason) in [
        (
            vec![
                registration(1, Some(object(4))),
                held(1, Some(object(5)), 9),
            ],
            "token marker disagrees",
        ),
        (
            vec![index(1, object(5))],
            "missing finalization registration or held value",
        ),
        (
            vec![held(1, Some(object(5)), 9)],
            "missing finalization registration or held value",
        ),
        (
            vec![registration(1, None)],
            "missing finalization registration or held value",
        ),
        (
            vec![registration(1, None), held(1, Some(object(5)), 1)],
            "held width disagrees",
        ),
        (
            vec![registration(1, None), held(1, Some(object(4)), 9)],
            "target and held value have the same identity",
        ),
        (
            vec![
                registration(1, None),
                held(1, Some(object(5)), 9),
                index(1, object(4)),
            ],
            "token marker disagrees",
        ),
        (
            vec![
                registration(1, Some(object(5))),
                held(1, Some(object(6)), 9),
                index(1, object(4)),
            ],
            "token marker disagrees",
        ),
    ] {
        let mut image = registry_image();
        for role in extra {
            image.insert(role).unwrap();
        }
        assert_eq!(image.next_key(Some(Key::Owner(id(1)))), Some(key));
        corrupt_at(&image, key, reason);
    }

    let points = [
        brand(1, OwnerKind::FinalizationRegistry),
        state(1),
        registration(1, None),
        held(1, Some(object(5)), 9),
    ];
    corrupt_at(&image(points), key, "unissued finalization cell ordinal");
    let mut low_floor = image(points);
    low_floor
        .insert(PointRole::CellAllocationFloor(CELL))
        .unwrap();
    let next = NonZeroU64::new(2).unwrap();
    let PointRole::Registration {
        owner,
        target,
        token,
        held_width,
        ..
    } = registration(1, None)
    else {
        unreachable!()
    };
    low_floor
        .insert(PointRole::Registration {
            owner,
            cell: next,
            target,
            token,
            held_width,
        })
        .unwrap();
    corrupt_at(
        &low_floor,
        Key::Cell(next),
        "unissued finalization cell ordinal",
    );
}

#[test]
fn duplicate_ordinals_and_duplicate_roles_cannot_replace_staged_relationships() {
    let mut image = registry_image();
    let points = [
        registration(1, Some(object(4))),
        held(1, Some(object(5)), 9),
        index(1, object(4)),
    ];
    for role in points {
        let key = image.insert(role).unwrap();
        assert_eq!(key, Key::Cell(CELL));
    }
    for role in [
        registration(2, None),
        held(2, None, 9),
        index(2, object(4)),
        registration(1, None),
        held(1, None, 1),
        index(1, object(8)),
        state(1),
        PointRole::CellAllocationFloor(NonZeroU64::MAX),
        brand(1, OwnerKind::WeakSet),
    ] {
        assert_eq!(
            image.insert(role).unwrap_err().kind,
            StoreErrorKind::Corrupt
        );
    }
    assert_eq!(
        image.verify(Key::Owner(id(1))).unwrap(),
        Joined::Registry {
            owner: id(1),
            realm: 99,
            callback: object(3).into(),
        },
    );
    assert_eq!(
        image.verify(Key::CellAllocationFloor).unwrap(),
        Joined::CellAllocationFloor(CELL),
    );
    assert_eq!(
        image.verify(Key::Cell(CELL)).unwrap(),
        Joined::Cell {
            owner: id(1),
            cell: CELL,
            target: object(4).into(),
            token: Some(object(4).into()),
            held: Some(object(5).into()),
        },
    );
    for (roles, reason) in [
        (
            vec![brand(1, OwnerKind::FinalizationRegistry)],
            "owner state disagrees",
        ),
        (vec![state(1)], "missing weak or finalization owner"),
        (
            vec![brand(1, OwnerKind::WeakMap), state(1)],
            "owner state disagrees",
        ),
    ] {
        corrupt_at(&self::image(roles), Key::Owner(id(1)), reason);
    }
}

#[test]
fn guest_inventory_joins_weak_values_and_registrations_without_payload_copies() {
    use crate::{
        program_wire::{compile_artifact_for_profile, install_for_profile},
        store::{
            finalization_inventory::{Budget, FinalizationInventorySource, InventoryResult},
            MemoryStore, Store,
        },
        vm::{create_finalization_cells_compartment, run_delivery, DeliveryProgress},
    };

    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_finalization_cells_compartment(&mut group, 1, &[]).unwrap();
    let source = r#"
        const target = {};
        const held = {};
        const map = new WeakMap();
        map.set(target, held);
        const set = new WeakSet();
        set.add(target);
        const registry = new FinalizationRegistry(value => {});
        registry.register(target, held, target);
        registry.register(Symbol(), 'scalar');
    "#;
    let artifact = compile_artifact_for_profile(source, PROFILE).unwrap();
    install_for_profile(&mut group, 1, &artifact, PROFILE).unwrap();
    assert!(matches!(
        run_delivery(&mut group, 1, source, 100_000).unwrap(),
        DeliveryProgress::Quiescent { .. }
    ));
    let source = group.finalization_inventory().unwrap();
    let budget = Budget {
        record_operations: 32,
        logical_bytes: 262_144,
    };
    let mut after = None;
    let mut image = Image::default();
    loop {
        match source.next_point(after.as_ref(), budget).outcome.unwrap() {
            InventoryResult::Point { cursor, value } => {
                if let Some(role) = super::super::decode_point(cursor.key(), &value).unwrap() {
                    image.insert(role).unwrap();
                }
                after = Some(cursor);
            }
            InventoryResult::Exhausted => break,
            InventoryResult::Deferred => panic!("expected funded diagnostic successor"),
        }
    }

    let Joined::Cell {
        owner,
        cell,
        target,
        token,
        held,
    } = image.verify(Key::Cell(CELL)).unwrap()
    else {
        panic!("expected first registered cell");
    };
    assert_eq!(cell, CELL);
    assert_eq!(token, Some(target));
    assert_ne!(held, Some(target));
    assert!(matches!(held, Some(LocalNode::Object(_))));
    assert!(matches!(
        image
            .verify(Key::Cell(NonZeroU64::new(2).unwrap()))
            .unwrap(),
        Joined::Cell {
            target: LocalNode::DynamicSymbol(_),
            token: None,
            held: None,
            ..
        }
    ));
    assert!(matches!(
        image.verify(Key::Owner(owner)).unwrap(),
        Joined::Registry { realm: 1, .. }
    ));
    let mut after = None;
    let mut map = 0;
    let mut set = 0;
    while let Some(key) = image.next_key(after) {
        match image.verify(key).unwrap() {
            Joined::WeakMap { key, value, .. } => {
                assert_eq!((key, value), (target, held));
                map += 1;
            }
            Joined::WeakSet { key, .. } => {
                assert_eq!(key, target);
                set += 1;
            }
            _ => {}
        }
        after = Some(key);
    }
    assert_eq!((map, set), (1, 1));
}

fn cleanup_cell(owner: u64, ordinal: u64, collection: u64) -> Cell {
    Cell {
        owner: NonZeroU64::new(owner).unwrap(),
        order: Order {
            ordinal: NonZeroU64::new(ordinal).unwrap(),
            clearing_input: NonZeroU64::new(collection).unwrap(),
        },
    }
}

fn successor_records(cell: Cell, token: Option<&[u8]>) -> [(PointKey, Vec<u8>); 3] {
    use crate::store::finalization_eligibility::records::{owner_record, vat_record};
    [
        (
            cells::cell_key(cell.owner.into(), cell.order.ordinal),
            ClearedFrame {
                collection: cell.order.clearing_input,
                token,
                held_width: 9,
            }
            .encode()
            .unwrap(),
        ),
        vat_record(cell),
        owner_record(cell),
    ]
}

fn successor_image(owner: u64, floor: u64) -> Image {
    image([
        brand(owner, OwnerKind::FinalizationRegistry),
        state(owner),
        PointRole::CellAllocationFloor(NonZeroU64::new(floor).unwrap()),
    ])
}

fn successor_held(cell: Cell) -> PointRole {
    PointRole::Held {
        owner: cell.owner.into(),
        cell: cell.order.ordinal,
        value: Some(object(19)),
        width: 9,
    }
}

#[test]
fn successor_joins_active_and_cleared_cells_and_seeks_eligible_cells_in_vat_order() {
    let older = cleanup_cell(1, 256, 255);
    let newer = cleanup_cell(1, 255, 256);
    let mut image = successor_image(1, 256);
    let token = crate::heap::encode_value(&crate::heap::Value::Object(id(17)));
    for (cell, retained) in [(newer, Some(token.as_slice())), (older, None)] {
        let [frame, vat, owner] = successor_records(cell, retained);
        for (key, bytes) in [owner, vat, frame] {
            assert!(image.insert_successor(&key, &bytes).unwrap());
        }
        image.insert(successor_held(cell)).unwrap();
        if retained.is_some() {
            image
                .insert(PointRole::TokenIndex {
                    owner: cell.owner.into(),
                    cell: cell.order.ordinal,
                    token: object(17),
                })
                .unwrap();
        }
    }
    image.insert(registration(1, None)).unwrap();
    image.insert(held(1, None, 9)).unwrap();
    let active = cells::CellFrame::encode(&token, None, 9).unwrap();
    assert!(!image
        .insert_successor(&cells::cell_key(id(1), CELL), &active)
        .unwrap());
    assert!(!image
        .insert_successor(&cells::held_key(id(1), CELL), &[1])
        .unwrap());
    assert!(image.collection().is_none());
    assert!(image.verify(Key::Cell(older.order.ordinal)).is_err());
    assert!(image
        .insert_successor(&collection_key(), &256_u64.to_be_bytes())
        .unwrap());
    assert_eq!(image.collection(), Some(newer.order.clearing_input));
    assert!(matches!(
        image.verify(Key::Cell(CELL)).unwrap(),
        Joined::Cell { .. }
    ));
    for (cell, retained) in [(older, None), (newer, Some(LocalNode::Object(id(17))))] {
        assert_eq!(
            image.verify(Key::Cell(cell.order.ordinal)).unwrap(),
            Joined::Cleared {
                owner: id(1),
                cell: cell.order.ordinal,
                collection: cell.order.clearing_input,
                token: retained,
                held: Some(LocalNode::Object(id(19))),
            }
        );
    }
    assert_eq!(image.next_eligible(None), Some(older));
    assert_eq!(image.next_eligible(Some(older.order)), Some(newer));
    assert_eq!(image.next_eligible(Some(newer.order)), None);
}

#[test]
fn successor_requires_both_indexes_frame_held_and_current_collection_bound() {
    let cell = cleanup_cell(1, 1, 2);
    for missing in 0..5 {
        let mut image = successor_image(1, 1);
        for (index, (key, bytes)) in successor_records(cell, None).into_iter().enumerate() {
            if index != missing {
                image.insert_successor(&key, &bytes).unwrap();
            }
        }
        if missing != 3 {
            image.insert(successor_held(cell)).unwrap();
        }
        if missing != 4 {
            image
                .insert_successor(&collection_key(), &2_u64.to_be_bytes())
                .unwrap();
        }
        assert_eq!(
            image.next_key(Some(Key::Owner(id(1)))),
            Some(Key::Cell(CELL))
        );
        assert_eq!(
            image.verify(Key::Cell(CELL)).unwrap_err().kind,
            StoreErrorKind::Corrupt
        );
    }

    // Exercise the independent collection and cell issuance bounds.
    for (chosen, bound) in [(cell, 1_u64), (cleanup_cell(1, 2, 2), 2_u64)] {
        let mut image = successor_image(1, 1);
        for (key, bytes) in successor_records(chosen, None) {
            image.insert_successor(&key, &bytes).unwrap();
        }
        image.insert(successor_held(chosen)).unwrap();
        image
            .insert_successor(&collection_key(), &bound.to_be_bytes())
            .unwrap();
        assert_eq!(
            image
                .verify(Key::Cell(chosen.order.ordinal))
                .unwrap_err()
                .kind,
            StoreErrorKind::Corrupt
        );
    }
}

#[test]
fn successor_rejects_crossed_duplicate_or_active_index_roles() {
    let cell = cleanup_cell(1, 1, 2);
    let [frame, vat, owner] = successor_records(cell, None);

    let mut image = successor_image(1, 1);
    assert!(image.insert_successor(&collection_key(), &[0; 8]).is_err());
    image
        .insert_successor(&collection_key(), &2_u64.to_be_bytes())
        .unwrap();
    assert!(image
        .insert_successor(&collection_key(), &3_u64.to_be_bytes())
        .is_err());
    for (key, bytes) in [&frame, &vat, &owner] {
        image.insert_successor(key, bytes).unwrap();
        assert!(image.insert_successor(key, bytes).is_err());
    }
    assert!(image.insert(registration(1, None)).is_err());
    let (_, crossed_vat) =
        crate::store::finalization_eligibility::records::vat_record(cleanup_cell(2, 1, 2));
    assert!(image.insert_successor(&vat.0, &crossed_vat).is_err());
    let crossed_owner =
        crate::store::finalization_eligibility::records::owner_record(cleanup_cell(2, 1, 1));
    assert!(image
        .insert_successor(&crossed_owner.0, &crossed_owner.1)
        .is_err());
    image.insert(successor_held(cell)).unwrap();
    assert!(matches!(
        image.verify(Key::Cell(CELL)).unwrap(),
        Joined::Cleared { .. }
    ));

    let mut image = successor_image(1, 1);
    image
        .insert_successor(&collection_key(), &2_u64.to_be_bytes())
        .unwrap();
    image.insert_successor(&frame.0, &frame.1).unwrap();
    image.insert_successor(&vat.0, &vat.1).unwrap();
    let crossed_order =
        crate::store::finalization_eligibility::records::owner_record(cleanup_cell(1, 1, 1));
    image
        .insert_successor(&crossed_order.0, &crossed_order.1)
        .unwrap();
    image.insert(successor_held(cell)).unwrap();
    assert_eq!(
        image.verify(Key::Cell(CELL)).unwrap_err().kind,
        StoreErrorKind::Corrupt
    );

    for (key, bytes) in [vat, owner] {
        let mut image = successor_image(1, 1);
        image.insert(registration(1, None)).unwrap();
        image.insert(held(1, None, 9)).unwrap();
        assert!(image.insert_successor(&frame.0, &frame.1).is_err());
        image.insert_successor(&key, &bytes).unwrap();
        assert_eq!(
            image.verify(Key::Cell(CELL)).unwrap_err().kind,
            StoreErrorKind::Corrupt
        );
    }
}

#[test]
fn successor_cleared_cells_pair_held_width_and_retained_token_by_typed_identity() {
    let cell = cleanup_cell(1, 1, 2);
    let token = crate::heap::encode_value(&crate::heap::Value::Object(id(17)));
    let wrong_namespace = Identity::DynamicSymbol(crate::heap::DynamicSymbolId::new(17).unwrap());
    for (retained, marker, width) in [
        (Some(token.as_slice()), None, 9),
        (Some(token.as_slice()), Some(wrong_namespace), 9),
        (None, Some(object(17)), 9),
        (Some(token.as_slice()), Some(object(17)), 8),
    ] {
        let mut image = successor_image(1, 1);
        image
            .insert_successor(&collection_key(), &2_u64.to_be_bytes())
            .unwrap();
        for (key, bytes) in successor_records(cell, retained) {
            image.insert_successor(&key, &bytes).unwrap();
        }
        image.insert(held(1, Some(object(19)), width)).unwrap();
        if let Some(marker) = marker {
            image.insert(index(1, marker)).unwrap();
        }
        assert_eq!(
            image.verify(Key::Cell(CELL)).unwrap_err().kind,
            StoreErrorKind::Corrupt
        );
    }
}
