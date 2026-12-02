//! Logical-image checks for source generator objects and their execution points.

use std::collections::{BTreeMap, BTreeSet};

use super::{
    compartment::CONSTRUCTOR,
    continuation::{generator_key, GeneratorHeader, GENERATOR_TABLES},
    corrupt,
    method_home::method_home_key,
    method_transfer::validate_explicit_generator_prototype,
    object_key, u64_record, GeneratorStatus, Object, ObjectId,
};
use crate::{
    compiler::ScriptProfile,
    store::{PointKey, Space, StoreError, StoreGroup},
    vm::{arrow_this_key, closure_key, is_guest_compartment, validate_generator_frame},
};

const PREFIX: &[u8] = b"script-generator-";

pub(crate) fn validate_transfer(
    points: &BTreeMap<PointKey, Vec<u8>>,
    profile: ScriptProfile,
    view: &mut impl StoreGroup,
) -> Result<(), StoreError> {
    let mut remaining: BTreeSet<_> = points
        .keys()
        .filter(|point| point.key.starts_with(PREFIX))
        .collect();
    let mut code_cache = BTreeMap::new();
    for (point, record) in points {
        if point.space != Space::Heap
            || point.key.first() != Some(&1)
            || record.first() != Some(&0x1a)
        {
            continue;
        }
        let id = ObjectId::read(&point.key[1..])?;
        let Object::Generator(status) = Object::decode(record, true, profile)? else {
            return Err(corrupt("invalid generator brand in transfer"));
        };
        let allocation = PointKey {
            space: Space::Allocation,
            key: b"object".to_vec(),
        };
        let last = points
            .get(&allocation)
            .map(|value| u64_record(value))
            .transpose()?
            .unwrap_or(0);
        if u64::from_be_bytes(id.to_bytes()) > last
            || points.contains_key(&closure_key(id))
            || points.contains_key(&method_home_key(id))
            || points.contains_key(&arrow_this_key(id))
            || points.contains_key(&object_key(id, CONSTRUCTOR))
        {
            return Err(corrupt("invalid generator identity in transfer"));
        }
        validate_explicit_generator_prototype(points, profile, view, id)?;
        if status == GeneratorStatus::Completed {
            continue;
        }

        let frame_key = generator_key(b"frame/", id, None);
        let record = points
            .get(&frame_key)
            .ok_or_else(|| corrupt("missing transferred generator frame"))?;
        let header = GeneratorHeader::decode(record, profile.supports_base_classes())?;
        validate_admission(points, view, &header)?;
        let delegated = validate_generator_frame(view, profile, id, status, &mut code_cache)?;

        // The bounded VM reader already validated the expected points. Mark
        // their exact addresses to reject surplus slots and unowned frames.
        remaining.remove(&frame_key);
        for (table, count) in GENERATOR_TABLES.into_iter().zip(header.counts) {
            for index in 0..count {
                remaining.remove(&generator_key(table, id, Some(index)));
            }
        }
        if delegated {
            remaining.remove(&generator_key(b"delegate/", id, None));
        }
    }
    if !remaining.is_empty() {
        return Err(corrupt("orphan or malformed generator points in transfer"));
    }
    Ok(())
}

fn validate_admission(
    points: &BTreeMap<PointKey, Vec<u8>>,
    view: &mut impl StoreGroup,
    header: &GeneratorHeader,
) -> Result<(), StoreError> {
    // The artifact pass and VM frame reader both check the content digest and
    // profile. Match its verified source digest against the frame home's grant.
    let artifact = points
        .get(&PointKey {
            space: Space::Code,
            key: header.artifact.to_vec(),
        })
        .ok_or_else(|| corrupt("missing transferred generator artifact"))?;
    let source = artifact
        .get(24..56)
        .ok_or_else(|| corrupt("missing generator artifact source digest"))?;
    let namespace: &[u8] = if is_guest_compartment(view, header.home.0)? {
        b"admit-guest:"
    } else {
        b"admit:"
    };
    let key = PointKey {
        space: Space::Execution,
        key: [namespace, &header.home.0.to_be_bytes(), source].concat(),
    };
    if points.get(&key).map(Vec::as_slice) != Some(&header.artifact) {
        return Err(corrupt(
            "generator frame artifact is not admitted in its home",
        ));
    }
    Ok(())
}
