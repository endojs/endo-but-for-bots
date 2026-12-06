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

struct MutableView {
    image: Image,
    reads: Vec<(PointKey, usize)>,
    lengths: Vec<PointKey>,
}

#[test]
fn vat_admission_checks_reciprocal_metadata_without_probing_held() {
    let (cell, image) = sample();
    let held = cells::held_key(cell.owner.into(), cell.order.ordinal);
    let mut view = MutableView {
        image,
        reads: Vec::new(),
        lengths: Vec::new(),
    };
    let keys: Vec<_> = view.image.keys().cloned().collect();
    for key in keys {
        let value = view.image.remove(&key).unwrap();
        let admitted = inspect_admission(cell, &mut view);
        if key == held {
            admitted.unwrap();
        } else {
            assert_eq!(admitted.unwrap_err().kind, StoreErrorKind::Corrupt);
        }
        view.image.insert(key, value);
    }
    assert!(view.lengths.is_empty());
}

impl LocatorReader for MutableView {
    fn read(&mut self, key: &PointKey, max: usize) -> Result<Option<Vec<u8>>, StoreError> {
        assert!(!self.lengths.iter().any(|held| held == key));
        assert_ne!(key.key.first(), Some(&cells::HELD));
        self.reads.push((key.clone(), max));
        Ok(self.image.get(key).cloned())
    }

    fn length(&mut self, key: &PointKey) -> Result<Option<usize>, StoreError> {
        self.lengths.push(key.clone());
        Ok(self.image.get(key).map(Vec::len))
    }
}

#[test]
fn mutable_inspection_prepares_only_the_selected_companion_deletes() {
    for keep_token in [true, false] {
        let (cell, mut image) = sample();
        let owner = cell.owner.into();
        let ordinal = cell.order.ordinal;
        let frame = cells::cell_key(owner, ordinal);
        let held = cells::held_key(owner, ordinal);
        let mut expected = vec![Change::Delete(frame.clone()), Change::Delete(held.clone())];
        let saved = records::ClearedFrame::decode(&image[&frame]).unwrap();
        let token_key = cells::TokenRange::new(owner, saved.token.unwrap())
            .unwrap()
            .index_key(ordinal);
        if keep_token {
            expected.push(Change::Delete(token_key.clone()));
        } else {
            let cleared = records::ClearedFrame {
                token: None,
                ..saved
            }
            .encode()
            .unwrap();
            image.insert(frame, cleared);
            image.remove(&token_key).unwrap();
        }
        expected.push(Change::Delete(records::vat_record(cell).0));
        expected.push(Change::Delete(records::owner_record(cell).0));

        let mut view = MutableView {
            image,
            reads: Vec::new(),
            lengths: Vec::new(),
        };
        let companions = inspect_with(cell, &mut view).unwrap();
        assert_eq!(companions, inspect(cell, &view.image).unwrap());
        assert_eq!(view.reads.len(), if keep_token { 8 } else { 7 });
        assert_eq!(view.lengths, [held]);
        assert_eq!(companions.into_deletions(), expected);
    }
}
