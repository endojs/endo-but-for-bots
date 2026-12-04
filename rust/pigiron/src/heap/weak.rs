//! Native profile 67 weak collection brands and selected entry points.

use crate::{
    compiler::ScriptProfile,
    store::{Change, PointKey, StoreError, StoreGroup},
};

use super::{
    corrupt, decode_value_for_profile, encode_value, encoded_value_width, object_key,
    promise::MAX_VALUE_BYTES,
    symbol::SymbolKind,
    u32_record,
    value::{encode_intrinsic_reference, MAX_REFERENCE_BYTES},
    Heap, Native, ObjectId, ObjectKind, Value,
};

pub(crate) const MAP_TAG: u8 = 0x25;
pub(crate) const SET_TAG: u8 = 0x26;
pub(crate) const MAP_MEMBERSHIP: u8 = 0x1c;
pub(crate) const MAP_VALUE: u8 = 0x1d;
pub(crate) const SET_MEMBERSHIP: u8 = 0x1e;
pub(crate) const MAP_FRAME_BYTES: usize = 4;
const SET_FRAME: [u8; 1] = [1];

pub(crate) struct WeakKey(Vec<u8>);

impl WeakKey {
    pub(super) fn as_bytes(&self) -> &[u8] {
        &self.0
    }
}

pub(super) fn check_profile(profile: ScriptProfile) -> Result<(), StoreError> {
    if profile.has_weak_collections() {
        Ok(())
    } else {
        Err(corrupt("weak collection requires checkpoint format 67"))
    }
}

fn key_encoding(profile: ScriptProfile, value: &Value) -> Result<Option<WeakKey>, StoreError> {
    let bytes = match *value {
        Value::Object(id) | Value::Native(Native::ByteOut { identity: id, .. }) => {
            id.nonzero()
                .ok_or_else(|| corrupt("zero weak key identity"))?;
            encode_value(value)
        }
        Value::Native(native) => {
            let id = native
                .intrinsic_identity()
                .and_then(|id| profile.manifest().intrinsic(id.name()))
                .ok_or_else(|| corrupt("unadmitted weak intrinsic key"))?;
            encode_intrinsic_reference(id)
        }
        Value::Symbol(id) => {
            if profile.manifest().symbol(id.name()) != Some(id) {
                return Err(corrupt("unadmitted well-known Symbol key"));
            }
            encode_value(value)
        }
        Value::DynamicSymbol(_) => encode_value(value),
        _ => return Ok(None),
    };
    if bytes.len() > MAX_REFERENCE_BYTES {
        return Err(corrupt("oversized weak key"));
    }
    Ok(Some(WeakKey(bytes)))
}

fn point(prefix: u8, owner: ObjectId, key: &WeakKey) -> PointKey {
    let mut address = object_key(owner, prefix);
    address.key.extend_from_slice(&key.0);
    address
}

fn membership_prefix(kind: ObjectKind) -> Result<u8, StoreError> {
    match kind {
        ObjectKind::WeakMap => Ok(MAP_MEMBERSHIP),
        ObjectKind::WeakSet => Ok(SET_MEMBERSHIP),
        _ => Err(corrupt("invalid weak collection kind")),
    }
}

fn checked_width(width: usize) -> Result<u32, StoreError> {
    if (1..=MAX_VALUE_BYTES).contains(&width) {
        Ok(u32::try_from(width).expect("bounded weak Value width"))
    } else {
        Err(corrupt("invalid WeakMap Value width"))
    }
}

pub(crate) fn map_width(record: &[u8]) -> Result<u32, StoreError> {
    checked_width(u32_record(record)? as usize)
}

pub(crate) fn check_set_frame(record: &[u8]) -> Result<(), StoreError> {
    if record == SET_FRAME {
        Ok(())
    } else {
        Err(corrupt("invalid WeakSet membership"))
    }
}

fn payload_native(profile: ScriptProfile, value: Native) -> Result<Native, StoreError> {
    match value {
        Native::ByteOut { identity, .. } => {
            identity
                .nonzero()
                .ok_or_else(|| corrupt("zero WeakMap ByteOut identity"))?;
            Ok(value)
        }
        _ => value
            .intrinsic_identity()
            .and_then(|id| profile.manifest().intrinsic(id.name()))
            .map(Native::from_manifest_id)
            .ok_or_else(|| corrupt("unadmitted WeakMap intrinsic Value")),
    }
}

pub(crate) fn canonical_payload(
    profile: ScriptProfile,
    record: &[u8],
) -> Result<Value, StoreError> {
    checked_width(record.len())?;
    let value = decode_value_for_profile(record, profile)?;
    if let Value::Native(native) = value {
        let canonical = Value::Native(payload_native(profile, native)?);
        if encode_value(&canonical) != record {
            return Err(corrupt("noncanonical WeakMap native Value"));
        }
    }
    Ok(value)
}

// Collection and registration payloads use the ordinary Value encoding with
// native identities normalized under the selected immutable manifest.
pub(super) fn encode_payload(profile: ScriptProfile, value: &Value) -> Result<Vec<u8>, StoreError> {
    let canonical;
    let value = match *value {
        Value::Native(native) => {
            canonical = Value::Native(payload_native(profile, native)?);
            &canonical
        }
        Value::Symbol(id) if profile.manifest().symbol(id.name()) != Some(id) => {
            return Err(corrupt("unadmitted collection Symbol Value"));
        }
        Value::Object(id) if id.nonzero().is_none() => {
            return Err(corrupt("zero collection Object Value"));
        }
        _ => value,
    };
    checked_width(encoded_value_width(value))?;
    Ok(encode_value(value))
}

impl<G: StoreGroup> Heap<'_, G> {
    pub(crate) fn weak_key(&mut self, value: &Value) -> Result<Option<WeakKey>, StoreError> {
        let profile = self.script_profile();
        check_profile(profile)?;
        if let Value::DynamicSymbol(id) = value {
            if self.symbol_meta(*id)?.kind == SymbolKind::Registered {
                return Ok(None);
            }
        }
        key_encoding(profile, value)
    }

    // The caller charges for a map get hit before interpreting the selected frame.
    pub(crate) fn weak_membership_frame(
        &mut self,
        kind: ObjectKind,
        owner: ObjectId,
        key: &WeakKey,
    ) -> Result<Option<Vec<u8>>, StoreError> {
        check_profile(self.script_profile())?;
        let prefix = membership_prefix(kind)?;
        let bound = if prefix == MAP_MEMBERSHIP {
            MAP_FRAME_BYTES
        } else {
            SET_FRAME.len()
        };
        self.group.read_bounded(&point(prefix, owner, key), bound)
    }

    pub(crate) fn weak_membership_width(
        kind: ObjectKind,
        record: &[u8],
    ) -> Result<u32, StoreError> {
        match membership_prefix(kind)? {
            MAP_MEMBERSHIP => map_width(record),
            _ => {
                check_set_frame(record)?;
                Ok(0)
            }
        }
    }

    pub(crate) fn weak_value_width(&self, value: &Value) -> Result<usize, StoreError> {
        let width = match *value {
            Value::Native(native) => {
                let canonical = payload_native(self.script_profile(), native)?;
                encoded_value_width(&Value::Native(canonical))
            }
            _ => encoded_value_width(value),
        };
        Ok(checked_width(width)? as usize)
    }

    pub(crate) fn weak_value(
        &mut self,
        owner: ObjectId,
        key: &WeakKey,
        width: u32,
    ) -> Result<Value, StoreError> {
        let profile = self.script_profile();
        check_profile(profile)?;
        let width = checked_width(width as usize)? as usize;
        let record = self
            .group
            .read_bounded(&point(MAP_VALUE, owner, key), width)?
            .filter(|record| record.len() == width)
            .ok_or_else(|| corrupt("missing or mismatched WeakMap Value"))?;
        canonical_payload(profile, &record)
    }

    // The caller has checked the brand and selected membership and paid for the payload.
    pub(crate) fn weak_set(
        &mut self,
        owner: ObjectId,
        key: &WeakKey,
        value: &Value,
    ) -> Result<(), StoreError> {
        let profile = self.script_profile();
        check_profile(profile)?;
        let encoded = encode_payload(profile, value)?;
        let width = checked_width(encoded.len())?;
        self.stage(&[
            Change::Put(
                point(MAP_MEMBERSHIP, owner, key),
                width.to_be_bytes().to_vec(),
            ),
            Change::Put(point(MAP_VALUE, owner, key), encoded),
        ])
    }

    // A duplicate add is handled by the caller after its membership probe.
    pub(crate) fn weak_add(&mut self, owner: ObjectId, key: &WeakKey) -> Result<(), StoreError> {
        check_profile(self.script_profile())?;
        self.stage(&[Change::Put(
            point(SET_MEMBERSHIP, owner, key),
            SET_FRAME.to_vec(),
        )])
    }

    // A missing delete is handled by the caller after its membership probe.
    pub(crate) fn weak_delete(
        &mut self,
        kind: ObjectKind,
        owner: ObjectId,
        key: &WeakKey,
    ) -> Result<(), StoreError> {
        check_profile(self.script_profile())?;
        let prefix = membership_prefix(kind)?;
        let membership = Change::Delete(point(prefix, owner, key));
        if prefix == MAP_MEMBERSHIP {
            self.stage(&[membership, Change::Delete(point(MAP_VALUE, owner, key))])
        } else {
            self.stage(&[membership])
        }
    }
}

pub(crate) fn decode_key(profile: ScriptProfile, bytes: &[u8]) -> Result<Value, StoreError> {
    if bytes.len() > MAX_REFERENCE_BYTES
        || !matches!(bytes, [6 | 0x0b | 0x0c, ..] | [7, 0x08 | 0x11, ..])
    {
        return Err(corrupt("invalid weak key encoding"));
    }
    let value = decode_value_for_profile(bytes, profile)?;
    let canonical = key_encoding(profile, &value)?;
    if canonical.as_ref().map(|key| key.0.as_slice()) != Some(bytes) {
        return Err(corrupt("noncanonical weak key"));
    }
    Ok(value)
}

pub(crate) fn address(key: &[u8]) -> Result<(ObjectId, &[u8]), StoreError> {
    let (id, suffix) = key
        .get(1..)
        .and_then(|tail| tail.split_at_checked(8))
        .ok_or_else(|| corrupt("short weak collection point address"))?;
    Ok((ObjectId::read(id)?, suffix))
}

pub(super) fn is_entry_prefix(prefix: u8) -> bool {
    matches!(prefix, MAP_MEMBERSHIP | MAP_VALUE | SET_MEMBERSHIP)
}

// Validate individual point encodings. Native publication proves final-state pairs
// and references separately.
pub(super) fn validate_local_point(
    profile: ScriptProfile,
    key: &[u8],
    record: &[u8],
) -> Result<(), StoreError> {
    match key {
        [1, owner @ ..] if matches!(record.first(), Some(&MAP_TAG | &SET_TAG)) => {
            ObjectId::read(owner)?;
            super::decode_admitted_object(record, profile)?;
        }
        [prefix, ..] if profile.has_weak_collections() && is_entry_prefix(*prefix) => {
            let (_, suffix) = address(key)?;
            decode_key(profile, suffix)?;
            match *prefix {
                MAP_MEMBERSHIP => {
                    map_width(record)?;
                }
                SET_MEMBERSHIP => check_set_frame(record)?,
                MAP_VALUE => {
                    checked_width(record.len())?;
                    match record {
                        [5, units @ ..] if units.len() % 2 == 0 => (),
                        [super::BIGINT_TAG, payload @ ..] => super::BigInt::validate(payload)?,
                        _ => {
                            canonical_payload(profile, record)?;
                        }
                    }
                }
                _ => unreachable!("matched weak collection point prefix"),
            }
        }
        _ => (),
    }
    Ok(())
}

#[cfg(any(feature = "checkpoint-transfer", test))]
pub(super) fn validate_transfer(
    points: &std::collections::BTreeMap<PointKey, Vec<u8>>,
    profile: ScriptProfile,
) -> Result<(), StoreError> {
    use crate::store::Space;

    for (key, record) in points {
        if key.space != Space::Heap {
            continue;
        }
        let Some(prefix) = key.key.first().copied() else {
            continue;
        };
        if prefix == 1 && matches!(record.first(), Some(&MAP_TAG | &SET_TAG)) {
            validate_local_point(profile, &key.key, record)?;
        } else if profile.has_weak_collections() && is_entry_prefix(prefix) {
            let (owner, suffix) = address(&key.key)?;
            let tag = if prefix == SET_MEMBERSHIP {
                SET_TAG
            } else {
                MAP_TAG
            };
            if points.get(&object_key(owner, 1)).map(Vec::as_slice) != Some(&[tag]) {
                return Err(corrupt("weak collection point with wrong owner brand"));
            }
            let value = decode_key(profile, suffix)?;
            validate_reference(points, profile, &value)?;
            if let Value::DynamicSymbol(id) = value {
                let meta = points
                    .get(&super::symbol::symbol_metadata_key(id))
                    .ok_or_else(|| corrupt("missing weak key Symbol metadata"))?;
                if super::symbol::SymbolMeta::decode(meta)?.kind == SymbolKind::Registered {
                    return Err(corrupt("registered Symbol in weak collection key"));
                }
            }
            let key = WeakKey(suffix.to_vec());
            match prefix {
                MAP_MEMBERSHIP => {
                    let width = map_width(record)? as usize;
                    if points.get(&point(MAP_VALUE, owner, &key)).map(Vec::len) != Some(width) {
                        return Err(corrupt("missing or mismatched WeakMap Value"));
                    }
                }
                MAP_VALUE => {
                    let frame = points
                        .get(&point(MAP_MEMBERSHIP, owner, &key))
                        .ok_or_else(|| corrupt("orphan WeakMap Value"))?;
                    if map_width(frame)? as usize != record.len() {
                        return Err(corrupt("mismatched WeakMap Value"));
                    }
                    let value = canonical_payload(profile, record)?;
                    validate_reference(points, profile, &value)?;
                }
                SET_MEMBERSHIP => check_set_frame(record)?,
                _ => unreachable!("matched weak collection point prefix"),
            }
        }
    }
    Ok(())
}

#[cfg(any(feature = "checkpoint-transfer", test))]
fn validate_reference(
    points: &std::collections::BTreeMap<PointKey, Vec<u8>>,
    profile: ScriptProfile,
    value: &Value,
) -> Result<(), StoreError> {
    if let Value::Object(id) = *value {
        let record = points
            .get(&object_key(id, 1))
            .filter(|record| record.len() <= super::transfer_header_bound(profile))
            .ok_or_else(|| corrupt("missing or oversized weak collection object reference"))?;
        if matches!(
            super::decode_admitted_object(record, profile)?,
            super::Object::DerivedScope
        ) {
            return Err(corrupt("private scope in weak collection reference"));
        }
        Ok(())
    } else {
        super::for_in::validate_transfer_object(points, value, profile)
    }
}

/// Reverse the typed name using the same canonical encoding as guest lookup.
#[cfg(all(feature = "gc-queries", not(target_arch = "wasm32")))]
pub(crate) fn invalidation(
    owner: ObjectId,
    node: crate::store::finalization_inventory::LocalNode,
    map: bool,
) -> Result<Vec<Change>, StoreError> {
    use crate::store::finalization_inventory::LocalNode;
    let profile = ScriptProfile::FinalizationRegistry68;
    let value = match node {
        LocalNode::Object(id) => Value::Object(id),
        LocalNode::DynamicSymbol(id) => Value::DynamicSymbol(id),
        LocalNode::WellKnownSymbol(name) => Value::Symbol(
            profile
                .manifest()
                .symbol(name)
                .ok_or_else(|| corrupt("unknown weak symbol"))?,
        ),
        LocalNode::Intrinsic(name) => Value::Native(Native::from_manifest_id(
            profile
                .manifest()
                .intrinsic(name)
                .ok_or_else(|| corrupt("unknown weak intrinsic"))?,
        )),
        LocalNode::ByteOut {
            authority,
            operation,
        } => Value::Native(Native::ByteOut {
            identity: authority,
            tag: operation,
        }),
        _ => return Err(corrupt("invalid weak membership endpoint")),
    };
    let key = key_encoding(profile, &value)?.ok_or_else(|| corrupt("invalid weak key"))?;
    Ok(if map {
        vec![
            Change::Delete(point(MAP_MEMBERSHIP, owner, &key)),
            Change::Delete(point(MAP_VALUE, owner, &key)),
        ]
    } else {
        vec![Change::Delete(point(SET_MEMBERSHIP, owner, &key))]
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        heap::test_trace::Traced,
        store::{MemoryStore, Store},
    };
    use std::collections::BTreeMap;

    #[test]
    fn split_entry_work_reads_only_the_selected_membership_or_value() {
        let store = MemoryStore::new();
        let mut group = store.begin(None).unwrap();
        group.enable_weak_collections_format().unwrap();
        let mut group = Traced::new(group);
        group.begin_delivery().unwrap();

        let mut heap = Heap::new(&mut group);
        let owner = heap.allocate(ObjectKind::WeakMap).unwrap();
        let id = heap.allocate(ObjectKind::Ordinary).unwrap();
        let set = heap.allocate(ObjectKind::WeakSet).unwrap();
        group.reset();

        let mut heap = Heap::new(&mut group);
        let key = heap.weak_key(&Value::Object(id)).unwrap().unwrap();
        let membership = point(MAP_MEMBERSHIP, owner, &key);
        let payload = point(MAP_VALUE, owner, &key);
        let set_membership = point(SET_MEMBERSHIP, set, &key);
        assert_eq!(
            membership.key,
            [0x1c, 0, 0, 0, 0, 0, 0, 0, 1, 6, 0, 0, 0, 0, 0, 0, 0, 2]
        );
        assert!(heap
            .weak_membership_frame(ObjectKind::WeakMap, owner, &key)
            .unwrap()
            .is_none());
        heap.weak_set(owner, &key, &Value::Undefined).unwrap();
        heap.weak_add(set, &key).unwrap();
        assert_eq!(group.reads, [(membership.clone(), 4)]);
        assert_eq!(
            group.writes,
            [
                vec![
                    Change::Put(membership.clone(), vec![0, 0, 0, 1]),
                    Change::Put(payload.clone(), vec![0]),
                ],
                vec![Change::Put(set_membership, vec![1])],
            ]
        );
        group.reset();

        let mut heap = Heap::new(&mut group);
        let frame = heap
            .weak_membership_frame(ObjectKind::WeakMap, owner, &key)
            .unwrap()
            .unwrap();
        assert_eq!(frame, [0, 0, 0, 1]);
        assert_eq!(heap.weak_value(owner, &key, 1).unwrap(), Value::Undefined);
        heap.weak_delete(ObjectKind::WeakMap, owner, &key).unwrap();
        assert_eq!(group.reads, [(membership.clone(), 4), (payload.clone(), 1)]);
        assert_eq!(
            group.writes,
            [vec![Change::Delete(membership), Change::Delete(payload)]]
        );
    }

    #[test]
    fn offline_validation_checks_pair_and_alias_directions() {
        let profile = ScriptProfile::from_id(67).unwrap();
        let owner = ObjectId::from_bytes(1u64.to_be_bytes());
        let key = key_encoding(profile, &Value::Native(Native::Map))
            .unwrap()
            .unwrap();
        let named = decode_key(profile, &key.0).unwrap();
        assert_eq!(named, Value::Native(Native::Map));
        assert_eq!(key.0, b"\x07\x11Map");
        assert!(decode_key(profile, &[7, 1]).is_err());
        let membership = point(MAP_MEMBERSHIP, owner, &key);
        let payload = point(MAP_VALUE, owner, &key);
        let header = object_key(owner, 1);
        let image = BTreeMap::from([
            (header.clone(), vec![MAP_TAG]),
            (membership.clone(), vec![0, 0, 0, 1]),
            (payload.clone(), vec![0]),
        ]);
        validate_transfer(&image, profile).unwrap();
        for key in [header, membership, payload] {
            let mut broken = image.clone();
            broken.remove(&key);
            assert!(validate_transfer(&broken, profile).is_err());
        }
    }
}
