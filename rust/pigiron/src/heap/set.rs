//! Point-addressed membership and iteration slots for native persistent Sets.

use pigiron_map_order_index::{self as order_index, Mutation, Node, OrderError};

use crate::compiler::ScriptProfile;
use crate::store::{problem, Change, PointKey, StoreError, StoreErrorKind, StoreGroup};

use super::indexed_map::{CollectionMeter, IndexedValueRecord, MapWorkError};
use super::promise::MAX_VALUE_BYTES;
use super::value::{encode_map_key, BIGINT_TAG};
use super::{corrupt, object_change, object_key, u64_record, Heap, Object, ObjectId, Value};

mod builder;
mod capture;

pub(crate) use builder::SetBuilder;
pub(super) use capture::{BeforePoints, CaptureJournal};
pub(crate) use capture::{SetCapture, SetHeapError, SetScratch};

fn check_composition_profile(profile: ScriptProfile) -> Result<(), StoreError> {
    if profile.supports_set_composition() {
        Ok(())
    } else {
        Err(corrupt("Set composition requires checkpoint format 25"))
    }
}

pub(super) const SET_TAG: u8 = 0x14;
pub(super) const ITERATOR_TAG: u8 = 0x15;
pub(super) const MEMBER: u8 = 0x18;
pub(super) const ORDER: u8 = 0x19;
pub(super) const MASK: u8 = 0x1a;
pub(super) const CURSOR: u8 = 0x1b;
const GENERATION_KEY_BYTES: usize = 1 + 8 + 8;
const ORDER_KEY_BYTES: usize = GENERATION_KEY_BYTES + 8;

pub(super) fn check_profile(profile: ScriptProfile) -> Result<(), StoreError> {
    if profile.supports_durable_set() {
        Ok(())
    } else {
        Err(corrupt("Set requires checkpoint format 24"))
    }
}

#[derive(Clone, Copy, Default)]
pub(super) struct SetMetadata {
    pub(super) size: u64,
    pub(super) next: u64,
    pub(super) first: u64,
}

impl SetMetadata {
    pub(super) fn encode(self) -> Vec<u8> {
        let mut record = vec![SET_TAG];
        record.extend(self.size.to_be_bytes());
        record.extend(self.next.to_be_bytes());
        record.extend(self.first.to_be_bytes());
        record
    }

    pub(super) fn decode(record: &[u8]) -> Result<Self, StoreError> {
        if record.len() != 24 {
            return Err(corrupt("invalid Set metadata width"));
        }
        let size = u64_record(&record[..8])?;
        let next = u64_record(&record[8..16])?;
        let first = u64_record(&record[16..])?;
        if next.checked_sub(first).is_none_or(|width| size > width) {
            return Err(corrupt("Set size exceeds allocated positions"));
        }
        Ok(Self { size, next, first })
    }

    fn validate_position(self, ordinal: u64) -> Result<(), StoreError> {
        if self.size == 0 || !(self.first..self.next).contains(&ordinal) {
            return Err(corrupt("invalid Set member position"));
        }
        Ok(())
    }
}

/// A selection from one Set view. Read the order record before guest code runs again.
#[derive(Clone, Copy)]
pub(crate) struct SetPosition {
    pub ordinal: u64,
    id: ObjectId,
    first: u64,
    epoch: Option<u64>,
}

#[derive(Clone, Copy)]
#[repr(u8)]
pub(crate) enum SetIterationKind {
    Value = 0,
    Entry = 1,
}

impl SetIterationKind {
    pub(super) fn decode(byte: u8) -> Result<Self, StoreError> {
        match byte {
            0 => Ok(Self::Value),
            1 => Ok(Self::Entry),
            _ => Err(corrupt("invalid Set Iterator kind")),
        }
    }
}

#[derive(Debug, Eq, PartialEq)]
pub(crate) struct SetIteratorCursor {
    pub next: u64,
    pub set: ObjectId,
}

impl SetIteratorCursor {
    fn encode(&self) -> Vec<u8> {
        let mut record = vec![1];
        record.extend(self.next.to_be_bytes());
        record.extend(self.set.to_bytes());
        record
    }

    pub(super) fn decode(record: &[u8]) -> Result<Option<Self>, StoreError> {
        match record {
            [0] => Ok(None),
            [1, rest @ ..] if rest.len() == 16 => Ok(Some(Self {
                next: u64_record(&rest[..8])?,
                set: ObjectId::read(&rest[8..])?,
            })),
            _ => Err(corrupt("invalid Set Iterator cursor")),
        }
    }
}

/// Brand-checked metadata for a single operation without intervening guest calls.
pub(crate) struct SetData {
    id: ObjectId,
    metadata: SetMetadata,
}

impl SetData {
    pub(crate) fn id(&self) -> ObjectId {
        self.id
    }

    pub(crate) fn size(&self) -> u64 {
        self.metadata.size
    }
}

#[derive(Clone, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) struct SetValueKey(Vec<u8>);

impl SetValueKey {
    pub(crate) fn encode(value: &Value) -> Self {
        Self(encode_map_key(value))
    }

    pub(crate) fn byte_len(&self) -> usize {
        self.0.len()
    }

    pub(crate) fn bigint_width(&self) -> usize {
        if self.0.first() == Some(&BIGINT_TAG) {
            self.0.len()
        } else {
            0
        }
    }

    pub(crate) fn member_key_width(&self) -> usize {
        GENERATION_KEY_BYTES + self.byte_len()
    }

    pub(crate) fn string_units(&self) -> usize {
        match self.0.split_first() {
            Some((5, units)) => units.len() / 2,
            _ => 0,
        }
    }
}

impl<G: StoreGroup> Heap<'_, G> {
    pub(crate) fn set_data(&mut self, id: ObjectId) -> Result<Option<SetData>, StoreError> {
        Ok(match self.object(id)? {
            Object::Set(metadata) => Some(SetData { id, metadata }),
            _ => None,
        })
    }

    pub(crate) fn set_has_data(
        &mut self,
        SetData { id, metadata }: SetData,
        canonical: &SetValueKey,
        debit: &mut dyn FnMut(u64) -> bool,
    ) -> Result<bool, SetHeapError> {
        let bigint = canonical.bigint_width() != 0;
        let mut meter = CollectionMeter { debit };
        let member = metered_member_key(id, metadata.first, canonical, &mut meter)?;
        Ok(self
            .read_set_member(&member, metadata, bigint, &mut meter)?
            .is_some())
    }

    pub(crate) fn set_add_data(
        &mut self,
        SetData { id, mut metadata }: SetData,
        key: SetValueKey,
        debit: &mut dyn FnMut(u64) -> bool,
    ) -> Result<(), SetHeapError> {
        let bigint_width = key.bigint_width();
        let mut meter = CollectionMeter { debit };
        let member = metered_member_key(id, metadata.first, &key, &mut meter)?;
        if self
            .read_set_member(&member, metadata, bigint_width != 0, &mut meter)?
            .is_some()
        {
            return Ok(());
        }

        let ordinal = metadata.next;
        let next = ordinal
            .checked_add(1)
            .ok_or_else(|| problem(StoreErrorKind::Storage, "Set positions exhausted"))?;
        let order = order_key(id, metadata.first, ordinal);
        meter_set_insert(&key, &mut meter)?;
        let SetValueKey(canonical) = key;
        let mut before = self.set_before_metadata(id, metadata);
        if let Some(before) = &mut before {
            if bigint_width != 0 {
                meter.charge(bigint_width)?;
            }
            before.insert(member.clone(), None);
        }
        let mut changes =
            self.set_index_changes(id, metadata, ordinal, Mutation::Insert, &mut before)?;
        metadata.next = next;
        metadata.size += 1;
        changes.extend([
            Change::Put(member, ordinal.to_be_bytes().to_vec()),
            Change::Put(order, canonical),
            object_change(id, Object::Set(metadata)),
        ]);
        self.stage_with_set_before(&changes, before)
    }

    pub(crate) fn set_delete_data(
        &mut self,
        SetData { id, mut metadata }: SetData,
        canonical: &SetValueKey,
        debit: &mut dyn FnMut(u64) -> bool,
    ) -> Result<bool, SetHeapError> {
        let bigint_width = canonical.bigint_width();
        let mut meter = CollectionMeter { debit };
        let member = metered_member_key(id, metadata.first, canonical, &mut meter)?;
        let Some(ordinal) =
            self.read_set_member(&member, metadata, bigint_width != 0, &mut meter)?
        else {
            return Ok(false);
        };
        let order = order_key(id, metadata.first, ordinal);
        let order_record =
            self.metered_collection_read(&order, MAX_VALUE_BYTES, 0, false, &mut meter)?;
        if order_record.as_deref() != Some(canonical.0.as_slice()) {
            return Err(corrupt("Set order record disagrees with membership").into());
        }

        let mut before = self.set_before_metadata(id, metadata);
        if bigint_width != 0 {
            meter.charge(member.key.len() + order.key.len())?;
        }
        if let Some(before) = &mut before {
            if bigint_width != 0 {
                // A capture retains the key and before-image after this operation.
                meter.charge(2 * bigint_width)?;
            }
            before.insert(member.clone(), Some(ordinal.to_be_bytes().to_vec()));
            before.insert(order.clone(), order_record);
        }
        let mut changes =
            self.set_index_changes(id, metadata, ordinal, Mutation::Delete, &mut before)?;
        metadata.size -= 1;
        changes.extend([
            Change::Delete(member),
            Change::Delete(order),
            object_change(id, Object::Set(metadata)),
        ]);
        self.stage_with_set_before(&changes, before)?;
        Ok(true)
    }

    pub(crate) fn set_clear_data(
        &mut self,
        SetData { id, mut metadata }: SetData,
    ) -> Result<(), SetHeapError> {
        if metadata.size == 0 {
            return Ok(());
        }
        let before = self.set_before_metadata(id, metadata);
        metadata.size = 0;
        metadata.first = metadata.next;
        self.stage_with_set_before(&[object_change(id, Object::Set(metadata))], before)
    }

    fn set_before_metadata(&self, id: ObjectId, metadata: SetMetadata) -> Option<BeforePoints> {
        self.set_captures
            .covers(id)
            .then(|| BeforePoints::from([(object_key(id, 1), Some(metadata.encode()))]))
    }

    pub(crate) fn set_successor(
        &mut self,
        id: ObjectId,
        next: u64,
    ) -> Result<Option<SetPosition>, StoreError> {
        let SetData { metadata, .. } = self.require_set_data(id)?;
        self.set_view_successor(id, metadata, None, next)
    }

    fn set_view_successor(
        &mut self,
        id: ObjectId,
        metadata: SetMetadata,
        epoch: Option<u64>,
        next: u64,
    ) -> Result<Option<SetPosition>, StoreError> {
        if next > metadata.next {
            return Err(corrupt("Set cursor exceeds allocated positions"));
        }
        // The shared index selects strictly after its argument. Clamp (or reset)
        // the lower bound without reading a retired generation.
        let after = next.max(metadata.first).checked_sub(1);
        let ordinal = order_index::successor(metadata.size != 0, after, |node| {
            let point = mask_key(id, metadata.first, node);
            self.set_point_read(&point, epoch, 2)?
                .as_deref()
                .map(decode_mask)
                .transpose()
        })
        .map_err(order_error)?;
        let Some(ordinal) = ordinal else {
            return Ok(None);
        };
        metadata.validate_position(ordinal)?;
        Ok(Some(SetPosition {
            ordinal,
            id,
            first: metadata.first,
            epoch,
        }))
    }

    pub(crate) fn metered_set_order_value(
        &mut self,
        position: SetPosition,
        debit: &mut dyn FnMut(u64) -> bool,
    ) -> Result<IndexedValueRecord, SetHeapError> {
        let key = order_key(position.id, position.first, position.ordinal);
        let record = self
            .metered_set_read(
                &key,
                position.epoch,
                MAX_VALUE_BYTES,
                0,
                false,
                &mut CollectionMeter { debit },
            )?
            .ok_or_else(|| corrupt("missing Set order record"))?;
        Ok(IndexedValueRecord::new(record, 0, self.script_profile())?)
    }

    pub(crate) fn allocate_set_iterator(
        &mut self,
        kind: SetIterationKind,
        set: ObjectId,
    ) -> Result<ObjectId, StoreError> {
        check_profile(self.script_profile())?;
        let record = SetIteratorCursor { set, next: 0 }.encode();
        self.allocate_object_with(Object::SetIterator(kind), |id| {
            vec![Change::Put(object_key(id, CURSOR), record)]
        })
    }

    pub(crate) fn set_iterator_kind(
        &mut self,
        id: ObjectId,
    ) -> Result<Option<SetIterationKind>, StoreError> {
        Ok(match self.object(id)? {
            Object::SetIterator(kind) => Some(kind),
            _ => None,
        })
    }

    pub(crate) fn set_iterator_cursor(
        &mut self,
        id: ObjectId,
    ) -> Result<Option<SetIteratorCursor>, StoreError> {
        let record = self
            .group
            .read_bounded(&object_key(id, CURSOR), 17)?
            .ok_or_else(|| corrupt("missing Set Iterator cursor"))?;
        SetIteratorCursor::decode(&record)
    }

    pub(crate) fn advance_set_iterator(
        &mut self,
        id: ObjectId,
        cursor: Option<SetIteratorCursor>,
    ) -> Result<(), StoreError> {
        self.stage(&[Change::Put(
            object_key(id, CURSOR),
            cursor
                .as_ref()
                .map_or_else(|| vec![0], SetIteratorCursor::encode),
        )])
    }

    fn require_set_data(&mut self, id: ObjectId) -> Result<SetData, StoreError> {
        self.set_data(id)?
            .ok_or_else(|| corrupt("Set state is owned by an object without SetData"))
    }

    fn read_set_member(
        &mut self,
        key: &PointKey,
        metadata: SetMetadata,
        bigint: bool,
        meter: &mut CollectionMeter<'_>,
    ) -> Result<Option<u64>, SetHeapError> {
        let record = self.metered_collection_read(key, 8, 8, bigint, meter)?;
        Ok(decode_member(record.as_deref(), metadata)?)
    }

    fn set_index_changes(
        &mut self,
        id: ObjectId,
        metadata: SetMetadata,
        ordinal: u64,
        mutation: Mutation,
        before: &mut Option<BeforePoints>,
    ) -> Result<Vec<Change>, StoreError> {
        let edits = order_index::update(metadata.size != 0, ordinal, mutation, |node| {
            let point = mask_key(id, metadata.first, node);
            let record = self.group.read_bounded(&point, 2)?;
            let mask = record.as_deref().map(decode_mask).transpose()?;
            if let Some(before) = before {
                before.insert(point, record);
            }
            Ok(mask)
        })
        .map_err(order_error)?;
        if mutation == Mutation::Delete {
            let removes_root = edits
                .first()
                .is_some_and(|edit| edit.node.depth == 0 && edit.mask.is_none());
            if removes_root != (metadata.size == 1) {
                return Err(corrupt("Set live size disagrees with index after deletion"));
            }
        }
        Ok(edits
            .into_iter()
            .map(|edit| {
                let key = mask_key(id, metadata.first, edit.node);
                match edit.mask {
                    Some(mask) => Change::Put(key, mask.to_be_bytes().to_vec()),
                    None => Change::Delete(key),
                }
            })
            .collect())
    }
}

fn decode_member(record: Option<&[u8]>, metadata: SetMetadata) -> Result<Option<u64>, StoreError> {
    record
        .map(|record| {
            let ordinal = u64_record(record)?;
            metadata.validate_position(ordinal)?;
            Ok(ordinal)
        })
        .transpose()
}

pub(super) fn decode_mask(record: &[u8]) -> Result<u16, StoreError> {
    let mask = u16::from_be_bytes(
        record
            .try_into()
            .map_err(|_| corrupt("invalid Set order mask width"))?,
    );
    if mask == 0 {
        return Err(corrupt("empty Set order mask"));
    }
    Ok(mask)
}

fn order_error(error: OrderError<StoreError>) -> StoreError {
    match error {
        OrderError::Read(error) => error,
        OrderError::Corrupt => corrupt("invalid Set order index"),
        OrderError::AlreadyPresent => corrupt("Set order position already exists"),
        OrderError::Absent => corrupt("missing Set order position"),
    }
}

fn generation_key(id: ObjectId, kind: u8, first: u64) -> PointKey {
    let mut point = object_key(id, kind);
    point.key.extend(first.to_be_bytes());
    point
}

fn member_key(id: ObjectId, first: u64, value: &[u8]) -> PointKey {
    let mut point = generation_key(id, MEMBER, first);
    point.key.extend(value);
    point
}

fn metered_member_key(
    id: ObjectId,
    first: u64,
    key: &SetValueKey,
    meter: &mut CollectionMeter<'_>,
) -> Result<PointKey, SetHeapError> {
    if key.bigint_width() != 0 {
        meter.charge(key.member_key_width())?;
    }
    Ok(member_key(id, first, &key.0))
}

fn meter_set_insert(
    key: &SetValueKey,
    meter: &mut CollectionMeter<'_>,
) -> Result<(), SetHeapError> {
    let bigint_width = key.bigint_width();
    if bigint_width != 0 {
        meter.charge(key.member_key_width() + 8 + bigint_width)?;
        meter.charge(ORDER_KEY_BYTES + 2 * bigint_width)?;
    }
    Ok(())
}

fn order_key(id: ObjectId, first: u64, ordinal: u64) -> PointKey {
    let mut point = generation_key(id, ORDER, first);
    point.key.extend(ordinal.to_be_bytes());
    point
}

fn mask_key(id: ObjectId, first: u64, node: Node) -> PointKey {
    let mut point = generation_key(id, MASK, first);
    point.key.push(node.depth);
    point.key.extend(node.prefix.to_be_bytes());
    point
}

#[cfg(any(feature = "checkpoint-transfer", test))]
mod transfer;
#[cfg(feature = "checkpoint-transfer")]
pub(crate) use transfer::validate_transfer;

#[cfg(test)]
impl<G: StoreGroup> Heap<'_, G> {
    pub(crate) fn set_order_value(
        &mut self,
        position: SetPosition,
    ) -> Result<IndexedValueRecord, StoreError> {
        self.metered_set_order_value(position, &mut |_| true)
            .map_err(unmetered_set_error)
    }

    pub(crate) fn set_size(&mut self, id: ObjectId) -> Result<u64, StoreError> {
        Ok(self.require_set_data(id)?.size())
    }

    pub(crate) fn set_has(&mut self, id: ObjectId, value: &Value) -> Result<bool, StoreError> {
        let set = self.require_set_data(id)?;
        self.set_has_data(set, &SetValueKey::encode(value), &mut |_| true)
            .map_err(unmetered_set_error)
    }

    pub(crate) fn set_add(&mut self, id: ObjectId, value: &Value) -> Result<(), SetHeapError> {
        let set = self.require_set_data(id)?;
        self.set_add_data(set, SetValueKey::encode(value), &mut |_| true)
    }

    pub(crate) fn set_delete(&mut self, id: ObjectId, value: &Value) -> Result<bool, SetHeapError> {
        let set = self.require_set_data(id)?;
        self.set_delete_data(set, &SetValueKey::encode(value), &mut |_| true)
    }

    pub(crate) fn set_clear(&mut self, id: ObjectId) -> Result<(), SetHeapError> {
        let set = self.require_set_data(id)?;
        self.set_clear_data(set)
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
fn unmetered_set_error(error: SetHeapError) -> StoreError {
    match error {
        SetHeapError::Store(error) => error,
        other => panic!("unexpected unmetered Set error: {other:?}"),
    }
}
