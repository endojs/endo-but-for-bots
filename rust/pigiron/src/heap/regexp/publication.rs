//! Validate profile 64 RegExp records affected by a memory publication.

use std::collections::{BTreeMap, BTreeSet};

use super::{
    corrupt, decode_frontier, object_key, validate_instance, validate_last_index,
    validate_removed_instance, ObjectId, PointKey, ScriptProfile, Space, StoreError, HEADER_PREFIX,
    LAST_INDEX, OBJECT_ALLOCATION_KEY, OBJECT_TAG, SOURCE_PREFIX,
};
use crate::heap::{
    property::{ENUMERABLE_PREFIX, STRING_PROPERTY_PREFIX},
    property_index::{COUNT, POSITION, SLOT},
};

fn last_index_bytes(bytes: &[u8]) -> bool {
    bytes
        .iter()
        .copied()
        .eq(LAST_INDEX.iter().flat_map(|unit| unit.to_be_bytes()))
}

fn index_slot_names_last_index(record: &[u8]) -> bool {
    matches!(record.get(8..), Some([STRING_PROPERTY_PREFIX, suffix @ ..]) if last_index_bytes(suffix))
}

// req: REGUESTSCOPE-STATE-1
pub(crate) fn validate_memory_publication(
    committed: &BTreeMap<PointKey, Vec<u8>>,
    delta: &BTreeMap<PointKey, Option<Vec<u8>>>,
) -> Result<(), StoreError> {
    let profile = ScriptProfile::RegExpModifiers64;
    let overlay = |key: &PointKey| match delta.get(key) {
        Some(value) => value.as_deref(),
        None => committed.get(key).map(Vec::as_slice),
    };
    let mut read = |key: &PointKey, limit| match overlay(key) {
        Some(bytes) if bytes.len() > limit => Err(corrupt("RegExp point exceeds permitted length")),
        bytes => Ok(bytes.map(<[u8]>::to_vec)),
    };
    let brand = |id| overlay(&object_key(id, 1));
    let frontier = PointKey {
        space: Space::Allocation,
        key: OBJECT_ALLOCATION_KEY.to_vec(),
    };
    let previous_frontier = committed.get(&frontier).map(Vec::as_slice);
    let next_frontier = overlay(&frontier);
    if previous_frontier != next_frontier {
        let next = next_frontier
            .ok_or_else(|| corrupt("missing RegExp allocation frontier"))
            .and_then(decode_frontier)?;
        if let Some(previous) = previous_frontier {
            if next < decode_frontier(previous)? {
                return Err(corrupt("RegExp allocation frontier moved backwards"));
            }
        }
    }

    let mut instances = BTreeSet::new();
    let mut descriptors = BTreeSet::new();
    for (key, next) in delta {
        let prior = committed.get(key).map(Vec::as_slice);
        let next = next.as_deref();
        if let Some(owner) = key
            .key
            .strip_prefix(HEADER_PREFIX)
            .or_else(|| key.key.strip_prefix(SOURCE_PREFIX))
        {
            if key.space != Space::Heap {
                return Err(corrupt("RegExp companion outside Heap space"));
            }
            let id = ObjectId::read(owner)?;
            if prior != next {
                instances.insert(id);
            }
            continue;
        }
        if key.space != Space::Heap {
            continue;
        }
        let tagged = |record: &[u8]| record.first() == Some(&OBJECT_TAG);
        if let [1, owner @ ..] = key.key.as_slice() {
            if (prior.is_some_and(tagged) || next.is_some_and(tagged)) && prior != next {
                instances.insert(ObjectId::read(owner)?);
            }
            continue;
        }

        let Some((&prefix, owner_and_suffix)) = key.key.split_first() else {
            continue;
        };
        let Some((owner, suffix)) = owner_and_suffix.split_at_checked(8) else {
            continue;
        };
        let slot_zero = suffix == [0; 8];
        let misplaced_slot = prefix == SLOT
            && !slot_zero
            && (prior.is_some_and(index_slot_names_last_index)
                || next.is_some_and(index_slot_names_last_index));
        let descriptor = match prefix {
            STRING_PROPERTY_PREFIX | ENUMERABLE_PREFIX => last_index_bytes(suffix),
            COUNT => suffix.is_empty(),
            SLOT => slot_zero || misplaced_slot,
            POSITION => {
                matches!(suffix, [STRING_PROPERTY_PREFIX, rest @ ..] if last_index_bytes(rest))
            }
            _ => false,
        };
        if descriptor {
            let id = ObjectId::from_bytes(owner.try_into().expect("eight-byte owner"));
            if brand(id).is_some_and(tagged) {
                if misplaced_slot {
                    return Err(corrupt("invalid RegExp lastIndex slot address"));
                }
                descriptors.insert(ObjectId::read(owner)?);
            }
        }
    }

    let mut bound = None;
    for id in instances.union(&descriptors).copied() {
        let changed_instance = instances.contains(&id);
        match brand(id) {
            None if changed_instance => {
                validate_removed_instance(id, &mut read)?;
                continue;
            }
            Some([OBJECT_TAG]) => {}
            _ => return Err(corrupt("invalid RegExp point owner")),
        }
        let limit = match bound {
            Some(limit) => limit,
            None => {
                let limit = super::allocation_frontier(&mut read)?;
                bound = Some(limit);
                limit
            }
        };
        if id > limit {
            return Err(corrupt("RegExp owner exceeds the allocation frontier"));
        }
        if changed_instance {
            validate_instance(id, profile, &mut read, &mut |source, flags| {
                crate::regexp::validate_stored_pattern(profile, source, flags)
            })?;
        } else {
            validate_last_index(id, profile, &mut read)?;
        }
    }
    Ok(())
}
