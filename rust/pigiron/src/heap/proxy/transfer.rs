//! Complete image checks for the Proxy and revoker header family.

use std::collections::{BTreeMap, BTreeSet};

use pigiron_proxy_record::{ObjectReference, ProxyRecord, PROXY_TAG, REVOKER_TAG};
use pigiron_proxy_slots::{ProxyLinks, RevokerSlot};

use crate::{
    compiler::ScriptProfile,
    store::{PointKey, Space, StoreError, StoreGroup},
};

use super::super::{
    promise,
    property::{
        DYNAMIC_SYMBOL_PREFIX, ENUMERABLE_PREFIX, EXTENSIBILITY_PREFIX, PROTOTYPE_PREFIX,
        STRING_PROPERTY_PREFIX, SYMBOL_PREFIX,
    },
    property_index::{COUNT, POSITION, SLOT},
    Heap, ObjectId, OwnKey, OBJECT_ALLOCATION_KEY,
};
use super::{corrupt, decode};

type Points = BTreeMap<PointKey, Vec<u8>>;

#[derive(Default)]
struct OwnPropertyCounts {
    descriptors: usize,
    slots: usize,
    positions: usize,
}

fn header_tag(point: &PointKey, record: &[u8]) -> Option<u8> {
    if point.space == Space::Heap && point.key.first() == Some(&1) {
        record
            .first()
            .copied()
            .filter(|tag| matches!(*tag, PROXY_TAG | REVOKER_TAG))
    } else {
        None
    }
}

pub(crate) fn reject_proxy_headers(points: &Points) -> Result<(), StoreError> {
    if points
        .iter()
        .any(|(point, record)| header_tag(point, record).is_some())
    {
        return Err(corrupt("Proxy or revoker header in predecessor transfer"));
    }
    Ok(())
}

pub(crate) fn validate_transfer(
    points: &Points,
    profile: ScriptProfile,
    view: &mut impl StoreGroup,
) -> Result<(), StoreError> {
    if !profile.has_proxy() {
        return reject_proxy_headers(points);
    }
    let mut heap = Heap::new(view);
    let frontier = points
        .get(&PointKey {
            space: Space::Allocation,
            key: OBJECT_ALLOCATION_KEY.to_vec(),
        })
        .map(|record| ObjectId::read(record))
        .transpose()?;
    let check_identity = |id| {
        if frontier.is_none_or(|last| id > last) {
            return Err(corrupt(
                "Proxy or revoker identity exceeds the allocation frontier",
            ));
        }
        Ok(())
    };
    let check_reference = |reference| match reference {
        ObjectReference::Heap(identity) | ObjectReference::ByteOut { identity, .. } => {
            check_identity(ObjectId::from(identity))
        }
        ObjectReference::Intrinsic(_) => Ok(()),
    };
    let mut revocation_links = BTreeSet::new();
    let mut proxies = BTreeSet::new();
    let mut revokers = BTreeMap::new();
    for (point, record) in points {
        let Some(tag) = header_tag(point, record) else {
            continue;
        };
        let id = ObjectId::read(&point.key[1..])?;
        check_identity(id)?;
        match decode(record)? {
            ProxyRecord::Proxy(slots) => {
                if let ProxyLinks::Live { target, handler } = slots.links {
                    check_reference(target)?;
                    check_reference(handler)?;
                }
            }
            ProxyRecord::Revoker(RevokerSlot::Active(proxy)) => {
                check_identity(ObjectId::from(proxy))?;
                if !revocation_links.insert(proxy) {
                    return Err(corrupt("multiple active revokers for a Proxy"));
                }
            }
            ProxyRecord::Revoker(RevokerSlot::Inactive) => {}
        }
        // Use the normal bounded readers for raw heap roles, canonical manifest
        // identities, ByteOut home authority and the revoker's live link.
        heap.admit_proxy_header(id, record)?;
        if tag == PROXY_TAG {
            proxies.insert(id.to_bytes());
        } else {
            revokers.insert(id.to_bytes(), OwnPropertyCounts::default());
        }

        if points.contains_key(&crate::vm::closure_key(id))
            || points.contains_key(&crate::vm::arrow_this_key(id))
            || points.contains_key(&promise::resolver_key(id))
            || points.contains_key(&super::super::method_home::method_home_key(id))
            || points.contains_key(&super::super::promise_finally::finally_key(id))
            || points.contains_key(&super::super::bound_function::header_key(id))
        {
            return Err(corrupt("incompatible Proxy or revoker execution companion"));
        }
    }
    if proxies.is_empty() && revokers.is_empty() {
        return Ok(());
    }
    for (point, record) in points
        .iter()
        .filter(|(point, _)| point.space == Space::Heap)
    {
        let Some(owner) = point.key.get(1..9) else {
            continue;
        };
        let prefix = point.key[0];
        if prefix == 1 {
            continue;
        }
        if proxies.contains(owner) {
            return Err(corrupt("Proxy header has ordinary wrapper companions"));
        }
        let Some(counts) = revokers.get_mut(owner) else {
            continue;
        };
        match prefix {
            STRING_PROPERTY_PREFIX | 6 | SYMBOL_PREFIX | DYNAMIC_SYMBOL_PREFIX => {
                counts.descriptors += 1;
            }
            SLOT if point.key.len() == 17 => counts.slots += 1,
            POSITION => counts.positions += 1,
            COUNT if point.key.len() == 9 => {}
            ENUMERABLE_PREFIX => {} // Validated with the string descriptor projection.
            PROTOTYPE_PREFIX if point.key.len() == 9 => {
                heap.prototype_override(ObjectId::read(owner)?)?;
            }
            EXTENSIBILITY_PREFIX if point.key.len() == 9 && record == &[1] => {}
            _ => return Err(corrupt("incompatible revoker heap companion")),
        }
    }
    for (owner, counts) in revokers {
        let id = ObjectId::from_bytes(owner);
        if counts.descriptors != counts.slots || counts.slots != counts.positions {
            return Err(corrupt(
                "revoker own property index disagrees with its descriptors",
            ));
        }
        let keys = heap
            .own_keys(id, counts.descriptors)?
            .ok_or_else(|| corrupt("too many indexed revoker own properties"))?;
        if keys.len() != counts.descriptors {
            return Err(corrupt(
                "revoker own property index disagrees with its descriptors",
            ));
        }
        for key in keys {
            let property = match key {
                OwnKey::String(name) => heap.own_property(id, &name)?,
                OwnKey::Symbol(symbol) => heap.own_symbol_property(id, symbol)?,
                OwnKey::DynamicSymbol(symbol) => heap.own_symbol_property(id, symbol)?,
            };
            if property.is_none() {
                return Err(corrupt("missing indexed revoker own property"));
            }
        }
    }
    Ok(())
}
