use super::*;
use crate::heap::encode_value;
use crate::store::StoreErrorKind;

type Image = BTreeMap<PointKey, Vec<u8>>;

fn id(value: u64) -> ObjectId {
    ObjectId::from_bytes(value.to_be_bytes())
}

fn check(
    profile: ScriptProfile,
    previous: &Image,
    current: &Image,
    keys: &[PointKey],
) -> Result<(), StoreError> {
    let edits: Vec<_> = keys
        .iter()
        .map(|key| {
            let bytes = current.get(key).map(Vec::as_slice);
            (key, super::super::summarize(profile, key, bytes).unwrap())
        })
        .collect();
    super::super::validate(
        profile,
        edits.iter().map(|(key, point)| (*key, point)),
        |key, bound| {
            let record = current.get(key).cloned();
            assert!(record.as_ref().is_none_or(|bytes| bytes.len() <= bound));
            Ok(record)
        },
        |key| Ok(current.get(key).map(Vec::len)),
        |key, bound| {
            let record = previous.get(key).cloned();
            assert!(record.as_ref().is_none_or(|bytes| bytes.len() <= bound));
            Ok(record)
        },
    )
}

#[test]
fn cleanup_publication_cell_successors_keep_original_registration() {
    let target = encode_value(&Value::Object(id(2)));
    let token = encode_value(&Value::Object(id(3)));
    let active = CellFrame::encode(&target, Some(&token), 1).unwrap();
    let cleared = ClearedFrame {
        collection: NonZeroU64::MIN,
        token: Some(&token),
        held_width: 1,
    };
    let cleared_bytes = cleared.encode().unwrap();

    assert!(Frame::decode(PROFILE, &cleared_bytes).is_err());
    let active = Frame::decode(CLEANUP_PROFILE, &active).unwrap();
    let prior = Frame::decode(CLEANUP_PROFILE, &cleared_bytes).unwrap();
    active.check_successor(&prior).unwrap();
    assert!(prior.check_successor(&active).is_err());

    let no_token = ClearedFrame {
        token: None,
        ..cleared
    }
    .encode()
    .unwrap();
    prior
        .check_successor(&Frame::decode(CLEANUP_PROFILE, &no_token).unwrap())
        .unwrap();

    for invalid in [
        ClearedFrame {
            collection: NonZeroU64::new(2).unwrap(),
            ..cleared
        },
        ClearedFrame {
            token: Some(&target),
            ..cleared
        },
        ClearedFrame {
            held_width: 2,
            ..cleared
        },
    ] {
        let bytes = invalid.encode().unwrap();
        assert!(prior
            .check_successor(&Frame::decode(CLEANUP_PROFILE, &bytes).unwrap())
            .is_err());
    }
}

#[test]
fn cleanup_publication_active_token_removal_checks_companions_and_history() {
    let owner = id(1);
    let ordinal = NonZeroU64::MIN;
    let target = encode_value(&Value::Object(id(2)));
    let token = encode_value(&Value::Object(id(3)));
    let key = cells::cell_key(owner, ordinal);
    let held_key = cells::held_key(owner, ordinal);
    let token_key = TokenRange::new(owner, &token).unwrap().index_key(ordinal);

    let previous = Image::from([
        (object_key(owner, 1), vec![FINALIZATION_REGISTRY_TAG]),
        (object_key(id(2), 1), vec![1]),
        (object_key(id(3), 1), vec![1]),
        (
            PointKey {
                space: Space::Allocation,
                key: OBJECT_ALLOCATION_KEY.to_vec(),
            },
            3u64.to_be_bytes().to_vec(),
        ),
        (
            cells::allocation_key(),
            ordinal.get().to_be_bytes().to_vec(),
        ),
        (
            key.clone(),
            CellFrame::encode(&target, Some(&token), 1).unwrap(),
        ),
        (held_key.clone(), vec![0]),
        (token_key.clone(), TOKEN_INDEX_MARKER.to_vec()),
    ]);
    let mut current = previous.clone();
    current.insert(key.clone(), CellFrame::encode(&target, None, 1).unwrap());

    let error = check(CLEANUP_PROFILE, &previous, &current, &[key.clone()]).unwrap_err();
    assert_eq!(error.kind, StoreErrorKind::Corrupt);
    current.remove(&token_key);
    let edited = [key.clone(), token_key];
    check(CLEANUP_PROFILE, &previous, &current, &edited).unwrap();
    assert!(check(PROFILE, &previous, &current, &edited).is_err());

    let mut held_replacement = current.clone();
    held_replacement.insert(held_key.clone(), vec![1]);
    assert!(check(
        CLEANUP_PROFILE,
        &previous,
        &held_replacement,
        &[key.clone(), held_key],
    )
    .is_err());

    for (point, bytes) in [
        (key.clone(), CellFrame::encode(&token, None, 1).unwrap()),
        (key.clone(), CellFrame::encode(&target, None, 2).unwrap()),
        (object_key(owner, 1), vec![1]),
        (cells::allocation_key(), 2u64.to_be_bytes().to_vec()),
    ] {
        let mut invalid = current.clone();
        invalid.insert(point, bytes);
        assert!(check(CLEANUP_PROFILE, &previous, &invalid, &edited).is_err());
    }

    let symbol = DynamicSymbolId::new(1).unwrap();
    let registered = encode_value(&Value::DynamicSymbol(symbol));
    let next = NonZeroU64::new(2).unwrap();
    let frame_key = cells::cell_key(owner, next);
    let held_key = cells::held_key(owner, next);
    let token_key = TokenRange::new(owner, &registered).unwrap().index_key(next);
    let mut registration = previous.clone();
    registration.extend([
        (symbol::counter_key(), 1u64.to_be_bytes().to_vec()),
        (symbol::symbol_metadata_key(symbol), vec![2, 0, 0, 0, 0]),
        (cells::allocation_key(), next.get().to_be_bytes().to_vec()),
        (
            frame_key.clone(),
            CellFrame::encode(&target, Some(&registered), 1).unwrap(),
        ),
        (held_key.clone(), vec![0]),
        (token_key.clone(), TOKEN_INDEX_MARKER.to_vec()),
    ]);
    let error = check(
        CLEANUP_PROFILE,
        &previous,
        &registration,
        &[cells::allocation_key(), frame_key, held_key, token_key],
    )
    .unwrap_err();
    assert_eq!(
        error.diagnostic,
        "registered Symbol in finalization endpoint"
    );
}

#[test]
fn publication_joins_prior_and_current_eligibility_in_both_directions() {
    use crate::store::finalization_eligibility::{collection_key, records, Cell, Order};
    let one = NonZeroU64::MIN;
    let clock = collection_key();
    let cell = Cell {
        owner: one,
        order: Order {
            ordinal: one,
            clearing_input: NonZeroU64::new(3).unwrap(),
        },
    };
    let owner = id(1);
    let target = encode_value(&Value::Object(id(2)));
    let frame = cells::cell_key(owner, one);
    let held = cells::held_key(owner, one);
    let active = Image::from([
        (object_key(owner, 1), vec![FINALIZATION_REGISTRY_TAG]),
        (object_key(id(2), 1), vec![1]),
        (
            PointKey {
                space: Space::Allocation,
                key: OBJECT_ALLOCATION_KEY.to_vec(),
            },
            2u64.to_be_bytes().to_vec(),
        ),
        (cells::allocation_key(), 1u64.to_be_bytes().to_vec()),
        (clock.clone(), 1u64.to_be_bytes().to_vec()),
        (frame.clone(), CellFrame::encode(&target, None, 1).unwrap()),
        (held.clone(), vec![0]),
    ]);
    let mut pending = active.clone();
    let (vat, owner_bytes) = records::vat_record(cell);
    let (scope, marker) = records::owner_record(cell);
    pending.extend([
        (clock.clone(), 4u64.to_be_bytes().to_vec()),
        (
            frame.clone(),
            ClearedFrame {
                collection: cell.order.clearing_input,
                token: None,
                held_width: 1,
            }
            .encode()
            .unwrap(),
        ),
        (vat.clone(), owner_bytes),
        (scope.clone(), marker),
    ]);
    let changes = [frame.clone(), clock.clone(), vat.clone(), scope.clone()];
    check(CLEANUP_PROFILE, &active, &pending, &changes).unwrap();
    for missing in 0..changes.len() {
        let mut incomplete = changes.to_vec();
        incomplete.remove(missing);
        assert!(check(CLEANUP_PROFILE, &active, &pending, &incomplete).is_err());
    }
    let mut late = active.clone();
    late.insert(clock.clone(), 3u64.to_be_bytes().to_vec());
    assert!(check(CLEANUP_PROFILE, &late, &pending, &changes).is_err());
    let mut early = pending.clone();
    early.insert(clock.clone(), 2u64.to_be_bytes().to_vec());
    assert!(check(CLEANUP_PROFILE, &active, &early, &changes).is_err());

    let mut consumed = pending.clone();
    let deletes = [frame, held, vat, scope];
    for key in &deletes {
        consumed.remove(key);
    }
    check(CLEANUP_PROFILE, &pending, &consumed, &deletes).unwrap();
    for key in &deletes {
        let mut orphan = consumed.clone();
        orphan.insert(key.clone(), pending[key].clone());
        assert!(check(CLEANUP_PROFILE, &pending, &orphan, &deletes).is_err());
    }
    // A group may collect and consume the registration before publishing.
    let mut combined = deletes.to_vec();
    combined.push(clock);
    check(CLEANUP_PROFILE, &active, &consumed, &combined).unwrap();
}
