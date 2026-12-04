use super::*;
use crate::store::finalization_eligibility::Order;
use std::{collections::BTreeMap, num::NonZeroU64};

type Image = BTreeMap<PointKey, Vec<u8>>;

fn nz(n: u64) -> NonZeroU64 {
    NonZeroU64::new(n).unwrap()
}

fn sample() -> (Cell, Image) {
    let cell = Cell {
        owner: nz(23),
        order: Order {
            clearing_input: nz(4),
            ordinal: nz(256),
        },
    };
    let owner = cell.owner.into();
    let ordinal = cell.order.ordinal;
    let token = [&[6u8][..], &9u64.to_be_bytes()].concat();
    let frame = records::ClearedFrame {
        collection: nz(4),
        token: Some(&token),
        held_width: 131_073,
    };
    let allocation = PointKey {
        space: Space::Allocation,
        key: b"object".to_vec(),
    };
    let points = Image::from([
        (allocation, 23u64.to_be_bytes().to_vec()),
        (cells::allocation_key(), 256u64.to_be_bytes().to_vec()),
        (collection_key(), 5u64.to_be_bytes().to_vec()),
        (object_key(owner, 1), vec![0x27]),
        records::vat_record(cell),
        records::owner_record(cell),
        (cells::cell_key(owner, ordinal), frame.encode().unwrap()),
        (
            cells::TokenRange::new(owner, &token)
                .unwrap()
                .index_key(ordinal),
            vec![1],
        ),
        (cells::held_key(owner, ordinal), vec![0; 131_073]),
    ]);
    (cell, points)
}

fn inspect(cell: Cell, image: &Image) -> Result<LocatorCompanions, StoreError> {
    let mut probes = 0;
    let result = inspect_locator(
        cell,
        |key, max| {
            probes += 1;
            assert!(probes <= 8);
            assert!(max <= 144);
            assert_ne!(key.key.first(), Some(&0x21));
            Ok(image.get(key).cloned())
        },
        |key| {
            assert_eq!(key.key.first(), Some(&0x21));
            Ok(image.get(key).map(Vec::len))
        },
    );
    result
}

#[test]
fn locator_checks_every_local_companion_without_fetching_a_held_payload() {
    let (cell, mut image) = sample();
    let result = inspect(cell, &image).unwrap();
    assert_eq!(result.held_width, 131_073);
    for key in image.keys().cloned().collect::<Vec<_>>() {
        let value = image.remove(&key).unwrap();
        assert_eq!(
            inspect(cell, &image).unwrap_err().kind,
            StoreErrorKind::Corrupt
        );
        let mut wrong = value.clone();
        match key.space {
            Space::Allocation => wrong = 1u64.to_be_bytes().to_vec(),
            _ if key == result.held => {
                wrong.pop();
            }
            _ if key == result.frame => wrong[8] = 3,
            _ => wrong[0] ^= 1,
        }
        image.insert(key.clone(), wrong);
        assert_eq!(
            inspect(cell, &image).unwrap_err().kind,
            StoreErrorKind::Corrupt
        );
        image.insert(key, value);
    }
}

#[test]
fn later_token_clearing_preserves_both_eligibility_keys_and_held_address() {
    let (cell, mut image) = sample();
    let mut before = inspect(cell, &image).unwrap();
    image.remove(&before.token.take().unwrap()).unwrap();
    let cleared = records::ClearedFrame {
        collection: cell.order.clearing_input,
        token: None,
        held_width: before.held_width,
    };
    image.insert(before.frame.clone(), cleared.encode().unwrap());
    assert_eq!(inspect(cell, &image).unwrap(), before);
}
