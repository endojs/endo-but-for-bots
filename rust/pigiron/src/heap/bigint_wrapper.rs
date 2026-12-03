//! Immutable BigIntData slots for otherwise ordinary objects.

use super::{corrupt, encode_value, BigInt, Heap, Object, ObjectId, Value, BIGINT_TAG};
use crate::{
    compiler::bigint_literal::MAX_BIGINT_PAYLOAD,
    store::{Change, PointKey, Space, StoreError, StoreGroup},
};

pub(crate) const WRAPPER_TAG: u8 = 0x22;
pub(crate) const WRAPPER_PREFIX: &[u8] = b"script-bigint-wrapper/";
pub(crate) const WRAPPER_KEY_BYTES: usize = WRAPPER_PREFIX.len() + 8;
pub(crate) const MAX_SLOT_BYTES: usize = 1 + MAX_BIGINT_PAYLOAD;

pub(crate) fn wrapper_key(id: ObjectId) -> PointKey {
    PointKey {
        space: Space::Execution,
        key: [WRAPPER_PREFIX, &id.to_bytes()].concat(),
    }
}

fn slot_payload(record: &[u8]) -> Result<&[u8], StoreError> {
    record
        .strip_prefix(&[BIGINT_TAG])
        .ok_or_else(|| corrupt("invalid BigIntData type"))
}

pub(crate) fn validate_slot(record: &[u8]) -> Result<(), StoreError> {
    BigInt::validate(slot_payload(record)?)
}

pub(crate) fn decode_slot(record: &[u8]) -> Result<BigInt, StoreError> {
    BigInt::from_payload(slot_payload(record)?)
}

impl<G: StoreGroup> Heap<'_, G> {
    // req: BIGINT-OBJECT-STATE-1
    pub(crate) fn allocate_bigint_wrapper(
        &mut self,
        value: &BigInt,
    ) -> Result<ObjectId, StoreError> {
        if !self.script_profile().has_bigint_objects() {
            return Err(corrupt("BigInt wrapper requires checkpoint format 57"));
        }
        self.allocate_object_with(Object::BigIntWrapper, |id| {
            vec![Change::Put(
                wrapper_key(id),
                encode_value(&Value::BigInt(value.clone())),
            )]
        })
    }
}

// req: BIGINT-OBJECT-STATE-1
#[cfg(feature = "checkpoint-transfer")]
pub(crate) fn validate_transfer_point(
    points: &std::collections::BTreeMap<PointKey, Vec<u8>>,
    point: &PointKey,
    record: &[u8],
    profile: crate::compiler::ScriptProfile,
) -> Result<(), StoreError> {
    use super::{object_key, u64_record, OBJECT_ALLOCATION_KEY};
    use crate::compiler::ScriptProfile;

    let admitted = profile == ScriptProfile::BigIntObjects57;
    if point.space == Space::Heap
        && point.key.first() == Some(&1)
        && record.first() == Some(&WRAPPER_TAG)
    {
        if !admitted || record != [WRAPPER_TAG] {
            return Err(corrupt("invalid BigInt wrapper header in transfer"));
        }
        let id = ObjectId::read(&point.key[1..])?;
        let watermark = points
            .get(&PointKey {
                space: Space::Allocation,
                key: OBJECT_ALLOCATION_KEY.to_vec(),
            })
            .ok_or_else(|| corrupt("missing BigInt wrapper allocation frontier"))?;
        if u64::from_be_bytes(id.to_bytes()) > u64_record(watermark)? {
            return Err(corrupt("BigInt wrapper exceeds allocation frontier"));
        }
        if !points.contains_key(&wrapper_key(id)) {
            return Err(corrupt("missing BigIntData in transfer"));
        }
    }
    if let Some(owner) = point.key.strip_prefix(WRAPPER_PREFIX) {
        let id = ObjectId::read(owner)?;
        if !admitted
            || point.space != Space::Execution
            || points.get(&object_key(id, 1)).map(Vec::as_slice) != Some(&[WRAPPER_TAG])
        {
            return Err(corrupt("orphan or misplaced BigIntData in transfer"));
        }
        validate_slot(record)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests;
