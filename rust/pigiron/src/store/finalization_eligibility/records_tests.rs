use core::num::NonZeroU64;

use super::{records::*, Cell, Order};
use crate::{
    heap::{
        finalization_cells::{cell_key, decode_token_index_key, held_key, CellFrame},
        ObjectId,
    },
    store::{PointKey, Space, StoreError, StoreErrorKind},
};

fn nonzero(value: u64) -> NonZeroU64 {
    NonZeroU64::new(value).unwrap()
}

fn cell(owner: u64, collection: u64, ordinal: u64) -> Cell {
    Cell {
        owner: nonzero(owner),
        order: Order {
            clearing_input: nonzero(collection),
            ordinal: nonzero(ordinal),
        },
    }
}

fn heap_key(tag: u8, fields: &[u64]) -> PointKey {
    let mut key = vec![tag];
    for field in fields {
        key.extend_from_slice(&field.to_be_bytes());
    }
    PointKey {
        space: Space::Heap,
        key,
    }
}

fn frame_bytes(collection: u64, token: &[u8], held_width: u32) -> Vec<u8> {
    let mut bytes = vec![2];
    bytes.extend_from_slice(&collection.to_be_bytes());
    bytes.push(u8::try_from(token.len()).unwrap());
    bytes.extend_from_slice(token);
    bytes.extend_from_slice(&held_width.to_be_bytes());
    bytes
}

fn object_token(id: u64) -> Vec<u8> {
    [&[6][..], &id.to_be_bytes()].concat()
}

fn assert_corrupt<T>(result: Result<T, StoreError>) {
    let Err(error) = result else {
        panic!("accepted a corrupt record")
    };
    assert_eq!(error.kind, StoreErrorKind::Corrupt);
}

#[test]
fn cleared_frames_preserve_exact_bytes_for_retained_tokens_and_held_widths() {
    let object = object_token(u64::MAX);
    let dynamic_symbol = [&[12][..], &u64::MAX.to_be_bytes()].concat();
    let byte_out = [
        &[7, 8][..],
        &u64::MAX.to_be_bytes(),
        &u32::MAX.to_be_bytes(),
    ]
    .concat();
    let manifest_intrinsic = b"\x07\x11Object";
    let well_known_symbol = b"\x0biterator";
    for suffix in [
        None,
        Some(object.as_slice()),
        Some(dynamic_symbol.as_slice()),
        Some(byte_out.as_slice()),
        Some(manifest_intrinsic.as_slice()),
        Some(well_known_symbol.as_slice()),
    ] {
        for (collection, held_width) in [(1, 1), (255, 131_073), (256, 512), (u64::MAX, 131_073)] {
            let frame = ClearedFrame {
                collection: nonzero(collection),
                token: suffix,
                held_width,
            };
            let encoded = frame.encode().unwrap();
            assert_eq!(
                encoded,
                frame_bytes(collection, suffix.unwrap_or_default(), held_width as u32)
            );
            assert_eq!(ClearedFrame::decode(&encoded).unwrap(), frame);
        }
    }
}

#[test]
fn active_and_cleared_formats_reject_each_others_frames_at_the_same_address() {
    let locator = cell(21, 256, 255);
    let owner = ObjectId::from_bytes(locator.owner.get().to_be_bytes());
    let ordinal = locator.order.ordinal;
    let alias = object_token(99);
    let active = CellFrame::encode(&alias, Some(&alias), 78).unwrap();
    let cleared = ClearedFrame {
        collection: locator.order.clearing_input,
        token: Some(&alias),
        held_width: 78,
    }
    .encode()
    .unwrap();
    assert_eq!(cell_key(owner, ordinal), heap_key(0x20, &[21, 255]));
    assert_eq!(held_key(owner, ordinal), heap_key(0x21, &[21, 255]));
    assert_eq!(CellFrame::decode(&active).unwrap().target, alias);
    assert_eq!(
        ClearedFrame::decode(&cleared).unwrap().token,
        Some(alias.as_slice())
    );
    let mut token_key = heap_key(0x22, &[21]).key;
    token_key.push(alias.len() as u8);
    token_key.extend_from_slice(&alias);
    token_key.extend_from_slice(&ordinal.get().to_be_bytes());
    assert_eq!(
        decode_token_index_key(&token_key).unwrap(),
        (owner, alias.as_slice(), ordinal)
    );
    assert_corrupt(CellFrame::decode(&cleared));
    assert_corrupt(ClearedFrame::decode(&active));

    // An aliased token and held width can recur at distinct registration addresses.
    let second = cell(21, 256, 256);
    assert_ne!(
        cell_key(owner, ordinal),
        cell_key(owner, second.order.ordinal)
    );
    assert_ne!(
        held_key(owner, ordinal),
        held_key(owner, second.order.ordinal)
    );
    assert_ne!(vat_record(locator).0, vat_record(second).0);
    assert_ne!(owner_record(locator).0, owner_record(second).0);
}

#[test]
fn cleared_frame_decoder_rejects_bad_tag_lengths_and_typed_weak_suffixes() {
    let canonical = frame_bytes(1, &object_token(2), 3);
    for end in 0..canonical.len() {
        assert_corrupt(ClearedFrame::decode(&canonical[..end]));
    }
    let mut padded = canonical.clone();
    padded.push(0);
    assert_corrupt(ClearedFrame::decode(&padded));
    for offset in [0, 8, 9] {
        let mut wrong = canonical.clone();
        wrong[offset] = 0;
        assert_corrupt(ClearedFrame::decode(&wrong));
    }

    for bad in [
        Vec::new(),
        vec![6, 1],
        vec![255; 131],
        object_token(0),
        vec![12; 8],
        [&[12][..], &[0; 8]].concat(),
        [&[7, 8][..], &[0; 8], &[1; 4]].concat(),
        b"\x07\x11NoSuchIntrinsic".to_vec(),
        b"\x07\x11\xff".to_vec(),
        b"\x0bnotWellKnown".to_vec(),
        vec![7, 1, 0],
        vec![4, 0, 65],
    ] {
        if !bad.is_empty() {
            assert_corrupt(ClearedFrame::decode(&frame_bytes(1, &bad, 1)));
        }
        assert_corrupt(
            ClearedFrame {
                collection: nonzero(1),
                token: Some(&bad),
                held_width: 1,
            }
            .encode(),
        );
    }
    for held_width in [0, 131_074, u32::MAX] {
        assert_corrupt(ClearedFrame::decode(&frame_bytes(1, &[], held_width)));
        assert_corrupt(
            ClearedFrame {
                collection: nonzero(1),
                token: None,
                held_width: held_width as usize,
            }
            .encode(),
        );
    }
}

#[test]
fn index_keys_use_exact_positive_big_endian_coordinates_and_fixed_values() {
    for expected in [
        cell(1, 255, 255),
        cell(1, 255, 256),
        cell(1, 256, 1),
        cell(u64::MAX, u64::MAX, u64::MAX),
    ] {
        let owner = expected.owner.get();
        let collection = expected.order.clearing_input.get();
        let ordinal = expected.order.ordinal.get();
        let (vat_key, vat_value) = vat_record(expected);
        let (owner_key, owner_value) = owner_record(expected);
        assert_eq!(vat_key, heap_key(0x23, &[collection, ordinal]));
        assert_eq!(vat_value, owner.to_be_bytes());
        assert_eq!(owner_key, heap_key(0x24, &[owner, collection, ordinal]));
        assert_eq!(owner_value, [1]);
        assert_eq!(decode_vat(&vat_key, &vat_value).unwrap(), expected);
        assert_eq!(decode_owner(&owner_key, &owner_value).unwrap(), expected);
        assert_corrupt(decode_owner(&vat_key, &owner_value));
        assert_corrupt(decode_vat(&owner_key, &vat_value));
        assert_corrupt(decode_owner(&owner_key, &vat_value));
        assert_corrupt(decode_vat(&vat_key, &owner_value));
    }

    let orders = [cell(1, 255, 255), cell(1, 255, 256), cell(1, 256, 1)];
    assert!(orders.windows(2).all(|pair| {
        vat_record(pair[0]).0.key < vat_record(pair[1]).0.key
            && owner_record(pair[0]).0.key < owner_record(pair[1]).0.key
    }));
}

#[test]
fn each_index_decoder_rejects_wrong_space_tag_width_and_zero_fields() {
    for (decode, (key, value)) in [
        (
            decode_vat as fn(&PointKey, &[u8]) -> _,
            vat_record(cell(1, 2, 3)),
        ),
        (
            decode_owner as fn(&PointKey, &[u8]) -> _,
            owner_record(cell(1, 2, 3)),
        ),
    ] {
        let mut wrong = key.clone();
        wrong.space = Space::Execution;
        assert_corrupt(decode(&wrong, &value));

        let mut wrong = key.clone();
        wrong.key[0] = 0x20;
        assert_corrupt(decode(&wrong, &value));
        for end in 0..key.key.len() {
            let mut wrong = key.clone();
            wrong.key.truncate(end);
            assert_corrupt(decode(&wrong, &value));
        }
        let mut wrong = key.clone();
        wrong.key.push(0);
        assert_corrupt(decode(&wrong, &value));
        for offset in (1..key.key.len()).step_by(8) {
            let mut wrong = key.clone();
            wrong.key[offset..offset + 8].fill(0);
            assert_corrupt(decode(&wrong, &value));
        }

        let zeroes = vec![0; value.len()];
        assert_corrupt(decode(&key, &zeroes));
        assert_corrupt(decode(&key, &value[..value.len() - 1]));
        let mut padded = value.clone();
        padded.push(0);
        assert_corrupt(decode(&key, &padded));
    }
    assert_corrupt(decode_owner(&heap_key(0x24, &[1, 2, 3]), &[2]));
}
