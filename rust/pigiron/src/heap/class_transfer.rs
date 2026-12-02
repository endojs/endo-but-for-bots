//! Enumerate all class records only during explicit checkpoint transfer.

use std::{
    collections::{BTreeMap, BTreeSet},
    rc::Rc,
};

use pigiron_promise_jobs::ContinuationId;

use super::{
    classes::{
        class_builder_key, class_builder_owner_key, class_constructor_key, ClassBuilder,
        ClassBuilderOwner, ClassConstructor, ClassLifecycle, ClassMember,
        CLASS_BUILDER_OWNER_PREFIX, CLASS_BUILDER_PREFIX, CLASS_CONSTRUCTOR_PREFIX,
        CLASS_MEMBER_PREFIX,
    },
    continuation::{GeneratorHeader, SuspendedHeader},
    corrupt, u64_record, ObjectId,
};
use crate::{
    compiler::{ScriptProfile, ScriptProgram},
    store::{PointKey, Space, StoreError, StoreGroup},
    vm::{class_transfer::validate_class_async_frame, closure_key},
};

type Points = BTreeMap<PointKey, Vec<u8>>;
const ASYNC_FRAME: &[u8] = b"script-async-frame/";
const GENERATOR_FRAME: &[u8] = b"script-generator-frame/";

fn record(points: &Points, key: PointKey) -> Result<&[u8], StoreError> {
    points
        .get(&key)
        .map(Vec::as_slice)
        .ok_or_else(|| corrupt("missing transferred class point"))
}

pub(super) fn allocation_frontier(points: &Points, counter: &[u8]) -> Result<u64, StoreError> {
    Ok(points
        .get(&PointKey {
            space: Space::Allocation,
            key: counter.to_vec(),
        })
        .map(|bytes| u64_record(bytes))
        .transpose()?
        .unwrap_or(0))
}

fn check_object(id: ObjectId, frontier: u64) -> Result<(), StoreError> {
    if u64::from_be_bytes(id.to_bytes()) > frontier {
        return Err(corrupt(
            "transferred class identity exceeds allocation frontier",
        ));
    }
    Ok(())
}

fn validate_owner(
    points: &Points,
    constructor: ObjectId,
    owner: ClassBuilderOwner,
    async_frontier: u64,
    object_frontier: u64,
) -> Result<(u32, u32), StoreError> {
    let (prefix, frontier) = if owner.kind == 0 {
        (ASYNC_FRAME, async_frontier)
    } else {
        (GENERATOR_FRAME, object_frontier)
    };
    if owner.id > frontier {
        return Err(corrupt("class frame identity exceeds allocation frontier"));
    }
    let frame = record(
        points,
        PointKey {
            space: Space::Execution,
            key: [prefix, &owner.id.to_be_bytes()].concat(),
        },
    )?;
    let (count, offset) = if owner.kind == 0 {
        let header = SuspendedHeader::decode(frame, true)?;
        (header.class_count, header.await_offset)
    } else {
        let header = GeneratorHeader::decode(frame, true)?;
        (header.class_count, header.offset)
    };
    if count.is_none_or(|count| owner.slot >= count) {
        return Err(corrupt("class builder slot exceeds transferred frame"));
    }
    let slot = ClassBuilder::decode(record(
        points,
        class_builder_key(owner.kind, owner.id, owner.slot),
    )?)?;
    if slot.constructor != constructor {
        return Err(corrupt(
            "class builder owner points to a different constructor",
        ));
    }
    Ok((slot.next_member, offset))
}

pub(crate) fn validate_transfer(
    points: &Points,
    profile: ScriptProfile,
    view: &mut impl StoreGroup,
) -> Result<(), StoreError> {
    let enabled = profile.supports_base_classes();
    let object_frontier = if enabled {
        allocation_frontier(points, b"object")?
    } else {
        0
    };
    let async_frontier = if enabled {
        allocation_frontier(points, b"script-promise")?
    } else {
        0
    };
    let mut cache = BTreeMap::<[u8; 32], Rc<ScriptProgram>>::new();
    let mut class_objects = BTreeSet::new();
    let mut member_sites = BTreeMap::<ObjectId, BTreeSet<u32>>::new();
    let mut suspended = BTreeMap::new();
    for (key, bytes) in points {
        let families = [
            CLASS_CONSTRUCTOR_PREFIX,
            CLASS_MEMBER_PREFIX,
            CLASS_BUILDER_PREFIX,
            CLASS_BUILDER_OWNER_PREFIX,
        ];
        if let Some((family, suffix)) = families
            .iter()
            .enumerate()
            .find_map(|(index, prefix)| key.key.strip_prefix(*prefix).map(|suffix| (index, suffix)))
        {
            if !enabled || key.space != Space::Execution {
                return Err(corrupt("unavailable class point in transfer"));
            }
            match family {
                0 => {
                    let id = ObjectId::read(suffix)?;
                    let class = ClassConstructor::decode(bytes)?;
                    check_object(id, object_frontier)?;
                    check_object(class.prototype, object_frontier)?;
                    check_object(class.scope, object_frontier)?;
                    if !class_objects.insert(class.prototype) || !class_objects.insert(class.scope)
                    {
                        return Err(corrupt("transferred class prototype or scope is shared"));
                    }
                    record(points, closure_key(id))?;
                    let owner = points.get(&class_builder_owner_key(id));
                    if owner.is_some() != (class.lifecycle == ClassLifecycle::Building) {
                        return Err(corrupt("class ownership disagrees with lifecycle"));
                    }
                }
                1 => {
                    let id = ObjectId::read(suffix)?;
                    let member = ClassMember::decode(bytes)?;
                    check_object(id, object_frontier)?;
                    record(points, closure_key(id))?;
                    record(points, class_constructor_key(member.constructor))?;
                    if !member_sites
                        .entry(member.constructor)
                        .or_default()
                        .insert(member.offset)
                    {
                        return Err(corrupt("duplicate transferred class member association"));
                    }
                }
                2 => {
                    let owner = ClassBuilderOwner::decode(suffix)?;
                    let slot = ClassBuilder::decode(bytes)?;
                    let reverse = record(points, class_builder_owner_key(slot.constructor))?;
                    if ClassBuilderOwner::decode(reverse)? != owner {
                        return Err(corrupt("orphan or duplicate transferred class builder"));
                    }
                }
                3 => {
                    let id = ObjectId::read(suffix)?;
                    let owner = ClassBuilderOwner::decode(bytes)?;
                    record(points, class_constructor_key(id))?;
                    let progress =
                        validate_owner(points, id, owner, async_frontier, object_frontier)?;
                    suspended.insert(id, progress);
                }
                _ => unreachable!(),
            }
        } else if enabled && key.space == Space::Execution {
            if let Some(suffix) = key.key.strip_prefix(ASYNC_FRAME) {
                let id = u64_record(suffix)?;
                if id == 0 || id > async_frontier {
                    return Err(corrupt("invalid transferred async frame identity"));
                }
                let header = SuspendedHeader::decode(bytes, true)?;
                validate_class_async_frame(view, profile, ContinuationId(id), header, &mut cache)?;
            }
        }
    }
    for (id, (next_member, offset)) in suspended {
        let sites = member_sites.get(&id);
        if sites.map_or(0, BTreeSet::len) != next_member as usize
            || sites
                .and_then(BTreeSet::last)
                .is_some_and(|site| *site >= offset)
        {
            return Err(corrupt(
                "transferred member associations disagree with suspended progress",
            ));
        }
    }
    Ok(())
}
