use std::collections::BTreeMap;

use crate::store::Space;

use super::super::{
    decode_value_for_profile, for_in::validate_transfer_object, symbol::validate_value_reference,
};
use super::*;

pub(crate) fn validate_transfer(
    points: &BTreeMap<PointKey, Vec<u8>>,
    profile: ScriptProfile,
) -> Result<(), StoreError> {
    let mut sets = BTreeMap::new();
    let mut expected_masks = BTreeMap::<PointKey, u16>::new();
    let mut generations = BTreeMap::<(ObjectId, u64), u64>::new();
    for (point, record) in points {
        if point.space != Space::Heap {
            continue;
        }
        let Some((&prefix, key)) = point.key.split_first() else {
            continue;
        };
        let (owner_bytes, suffix) = match prefix {
            1 if matches!(record.first(), Some(&SET_TAG | &ITERATOR_TAG)) => (key, &[][..]),
            MEMBER..=CURSOR if key.len() >= 8 => key.split_at(8),
            MEMBER..=CURSOR => return Err(corrupt("invalid Set record owner width")),
            _ => continue,
        };
        check_profile(profile)?;
        let owner = ObjectId::read(owner_bytes)?;
        if prefix == 1 {
            match record.as_slice() {
                [SET_TAG, metadata @ ..] => {
                    sets.insert(owner, SetMetadata::decode(metadata)?);
                }
                [ITERATOR_TAG, kind] => {
                    SetIterationKind::decode(*kind)?;
                    points
                        .get(&object_key(owner, CURSOR))
                        .ok_or_else(|| corrupt("missing Set Iterator cursor in transfer"))?;
                }
                _ => return Err(corrupt("invalid Set Iterator metadata in transfer")),
            }
            continue;
        }

        if prefix == CURSOR {
            if !suffix.is_empty() || !matches!(owner_record(points, owner)?, [ITERATOR_TAG, _]) {
                return Err(corrupt(
                    "invalid Set Iterator cursor owner or key in transfer",
                ));
            }
            if let Some(cursor) = SetIteratorCursor::decode(record)? {
                if cursor.next > metadata(points, cursor.set)?.next {
                    return Err(corrupt(
                        "Set Iterator cursor exceeds allocation in transfer",
                    ));
                }
            }
            continue;
        }

        let owner_metadata = metadata(points, owner)?;
        let (generation, suffix) = suffix
            .split_at_checked(8)
            .ok_or_else(|| corrupt("missing Set generation in transfer"))?;
        let first = u64_record(generation)?;
        if first > owner_metadata.first {
            return Err(corrupt("Set record has future generation in transfer"));
        }
        match prefix {
            MEMBER => {
                let ordinal = u64_record(record)?;
                if points
                    .get(&order_key(owner, first, ordinal))
                    .map(Vec::as_slice)
                    != Some(suffix)
                {
                    return Err(corrupt(
                        "Set member has no matching order record in transfer",
                    ));
                }
            }
            ORDER => {
                let ordinal = u64_record(suffix)?;
                let live = first == owner_metadata.first;
                let end = if live {
                    owner_metadata.next
                } else {
                    owner_metadata.first
                };
                if !(first..end).contains(&ordinal) {
                    return Err(corrupt("invalid Set order ordinal in transfer"));
                }
                if record.len() > MAX_VALUE_BYTES {
                    return Err(corrupt("Set order Value exceeds limit in transfer"));
                }
                let value = decode_value_for_profile(record, profile)?;
                if encode_map_key(&value) != *record {
                    return Err(corrupt("noncanonical Set order Value in transfer"));
                }
                if live {
                    validate_transfer_object(points, &value, profile)?;
                } else {
                    // Preserve the inherited dynamic Symbol identity check on
                    // retired keys without making them retain object edges.
                    validate_value_reference(points, &value)?;
                }
                if points
                    .get(&member_key(owner, first, record))
                    .map(Vec::as_slice)
                    != Some(ordinal.to_be_bytes().as_slice())
                {
                    return Err(corrupt(
                        "Set order has no matching member record in transfer",
                    ));
                }

                let last = generations.entry((owner, first)).or_default();
                *last = (*last).max(ordinal);
                add_expected_masks(&mut expected_masks, owner, first, ordinal);
            }
            MASK => {
                let [depth, suffix @ ..] = suffix else {
                    return Err(corrupt("missing Set mask depth in transfer"));
                };
                let radix = u64_record(suffix)?;
                if *depth >= 16 || radix >= 1 << (4 * *depth) {
                    return Err(corrupt("invalid Set mask address in transfer"));
                }
                decode_mask(record)?;
            }
            _ => unreachable!("Set key prefix was checked"),
        }
    }

    let mut previous = None;
    for ((owner, first), last) in generations {
        if previous.is_some_and(|(id, ordinal)| id == owner && ordinal >= first) {
            return Err(corrupt("overlapping Set generations in transfer"));
        }
        previous = Some((owner, last));
    }
    for (id, metadata) in sets {
        let first = order_key(id, metadata.first, metadata.first);
        let end = order_key(id, metadata.first, metadata.next);
        let size = points.range(first..end).count() as u64;
        if size != metadata.size {
            return Err(corrupt("Set size disagrees with order records in transfer"));
        }
    }
    for (point, record) in points {
        if point.space == Space::Heap
            && point.key.first() == Some(&MASK)
            && expected_masks.remove(point) != Some(decode_mask(record)?)
        {
            return Err(corrupt("incorrect Set order mask in transfer"));
        }
    }
    if !expected_masks.is_empty() {
        return Err(corrupt("missing Set order mask in transfer"));
    }
    Ok(())
}

fn owner_record(points: &BTreeMap<PointKey, Vec<u8>>, id: ObjectId) -> Result<&[u8], StoreError> {
    points
        .get(&object_key(id, 1))
        .map(Vec::as_slice)
        .ok_or_else(|| corrupt("missing Set record owner or reference in transfer"))
}

fn metadata(points: &BTreeMap<PointKey, Vec<u8>>, id: ObjectId) -> Result<SetMetadata, StoreError> {
    let record = owner_record(points, id)?
        .strip_prefix(&[SET_TAG])
        .ok_or_else(|| corrupt("owner or cursor source has no SetData in transfer"))?;
    SetMetadata::decode(record)
}

fn add_expected_masks(
    masks: &mut BTreeMap<PointKey, u16>,
    id: ObjectId,
    generation: u64,
    ordinal: u64,
) {
    let mut prefix = 0;
    for depth in 0..16 {
        let digit = (ordinal >> (4 * (15 - depth))) & 0xf;
        let key = mask_key(id, generation, Node { depth, prefix });
        *masks.entry(key).or_default() |= 1 << digit;
        prefix = (prefix << 4) | digit;
    }
}
