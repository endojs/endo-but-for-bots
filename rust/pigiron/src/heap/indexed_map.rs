use pigiron_map_order_index::{self as order_index, Mutation, Node, OrderError};

use crate::compiler::ScriptProfile;
use crate::store::{problem, Change, PointKey, StoreError, StoreErrorKind, StoreGroup};

use super::map::entry_record;
use super::promise::MAX_VALUE_BYTES;
use super::value::{encode_map_key, encoded_value_width, BIGINT_TAG};
use super::{
    corrupt, decode_value_for_profile, object_change, object_key, u64_record, Heap, Object,
    ObjectId, Value,
};

pub(super) const ENTRY_PREFIX: u8 = 3;
pub(super) const ORDER_PREFIX: u8 = 4;
pub(super) const MASK_PREFIX: u8 = 0x12;

#[derive(Clone, Copy, Default)]
pub(super) struct MapMetadata {
    pub(super) size: u64,
    pub(super) next: u64,
    pub(super) first: u64,
}

impl MapMetadata {
    pub(super) fn encode(self) -> Vec<u8> {
        let mut record = vec![2];
        record.extend(self.size.to_be_bytes());
        record.extend(self.next.to_be_bytes());
        record.extend(self.first.to_be_bytes());
        record
    }

    pub(super) fn decode(record: &[u8]) -> Result<Self, StoreError> {
        if record.len() != 24 {
            return Err(corrupt("invalid indexed Map metadata"));
        }
        let size = u64_record(&record[..8])?;
        let next = u64_record(&record[8..16])?;
        let first = u64_record(&record[16..])?;
        if next.checked_sub(first).is_none_or(|length| size > length) {
            return Err(corrupt("Map size exceeds allocated positions"));
        }
        Ok(Self { size, next, first })
    }

    fn validate_position(self, ordinal: u64) -> Result<(), StoreError> {
        if self.size == 0 || !(self.first..self.next).contains(&ordinal) {
            return Err(corrupt("invalid Map entry position"));
        }
        Ok(())
    }
}

/// Selection from one Map view. Read its records before guest code can mutate the Map.
#[derive(Clone, Copy)]
pub(crate) struct MapPosition {
    pub ordinal: u64,
    id: ObjectId,
    metadata: MapMetadata,
}

/// A bounded Value field whose UTF-16 work can be charged before it is decoded.
pub(crate) struct IndexedValueRecord {
    bytes: Vec<u8>,
    offset: usize,
    profile: ScriptProfile,
}

impl IndexedValueRecord {
    pub(super) fn new(
        bytes: Vec<u8>,
        offset: usize,
        profile: ScriptProfile,
    ) -> Result<Self, StoreError> {
        match bytes.get(offset..) {
            Some([5, units @ ..]) if units.len() % 2 != 0 => {
                return Err(corrupt("invalid indexed collection String record length"));
            }
            Some([_, ..]) => {}
            _ => return Err(corrupt("missing indexed collection Value field")),
        }
        Ok(Self {
            bytes,
            offset,
            profile,
        })
    }

    fn value_bytes(&self) -> &[u8] {
        &self.bytes[self.offset..]
    }

    pub(crate) fn string_units(&self) -> usize {
        match self.value_bytes() {
            [5, units @ ..] => units.len() / 2,
            _ => 0,
        }
    }

    fn validate(&self) -> Result<(), StoreError> {
        if matches!(self.value_bytes(), [5, ..]) {
            // The constructor already checked String framing. Every UTF-16 code unit is legal.
            return Ok(());
        }
        self.decode().map(|_| ())
    }

    pub(crate) fn decode(&self) -> Result<Value, StoreError> {
        if self.offset == 0 {
            decode_indexed_key(self.value_bytes(), self.profile)
        } else {
            decode_value_for_profile(self.value_bytes(), self.profile)
        }
    }
}

pub(super) fn decode_indexed_key(
    bytes: &[u8],
    profile: ScriptProfile,
) -> Result<Value, StoreError> {
    let value = decode_value_for_profile(bytes, profile)?;
    // Every UTF-16 code unit is legal and the String codec preserves their bytes.
    if !matches!(value, Value::String(_)) && encode_map_key(&value) != bytes {
        return Err(corrupt("noncanonical indexed collection order key"));
    }
    Ok(value)
}

pub(super) fn decode_entry_fields(record: &[u8]) -> Result<(u64, &[u8]), StoreError> {
    let (ordinal, value) = record
        .split_at_checked(8)
        .ok_or_else(|| corrupt("truncated Map entry"))?;
    Ok((u64_record(ordinal)?, value))
}

pub(super) fn decode_map_mask(record: &[u8]) -> Result<u16, StoreError> {
    record
        .try_into()
        .map(u16::from_be_bytes)
        .map_err(|_| corrupt("invalid Map order mask"))
}

pub(crate) enum MapOp {
    Get,
    Has,
    Set,
    Delete,
}

#[derive(Debug)]
pub(crate) enum MapWorkError {
    Store(StoreError),
    Fuel,
}

impl From<StoreError> for MapWorkError {
    fn from(error: StoreError) -> Self {
        Self::Store(error)
    }
}

#[cfg(test)]
fn unmetered_map_error(error: MapWorkError) -> StoreError {
    match error {
        MapWorkError::Store(error) => error,
        MapWorkError::Fuel => unreachable!("unmetered Map read"),
    }
}

pub(super) struct CollectionMeter<'a> {
    pub(super) debit: &'a mut dyn FnMut(u64) -> bool,
}

impl CollectionMeter<'_> {
    pub(super) fn read(
        &mut self,
        body_len: usize,
        value_tag: Option<u8>,
        value_offset: usize,
        bigint_key: bool,
    ) -> Result<(), MapWorkError> {
        let bigint_width = if value_tag == Some(BIGINT_TAG) {
            body_len - value_offset
        } else {
            0
        };
        if bigint_key || bigint_width != 0 {
            self.charge(body_len + bigint_width)?;
        }
        Ok(())
    }

    pub(super) fn charge(&mut self, work: usize) -> Result<(), MapWorkError> {
        if !(self.debit)(work as u64) {
            return Err(MapWorkError::Fuel);
        }
        Ok(())
    }
}

impl<G: StoreGroup> Heap<'_, G> {
    /// The native BigInt tuple uses the same entry, order, and mask points as
    /// earlier profiles. Only selected BigInt-bearing points add width tariffs.
    pub(crate) fn metered_map(
        &mut self,
        op: MapOp,
        id: ObjectId,
        key: &Value,
        value: &Value,
        debit: &mut dyn FnMut(u64) -> bool,
    ) -> Result<Value, MapWorkError> {
        let mut meter = CollectionMeter { debit };
        let mut metadata = self.indexed_map_metadata(id)?;
        let big_key = matches!(key, Value::BigInt(_));
        let key_width = encoded_value_width(key);
        if big_key {
            meter.charge(key_width)?;
        }
        let canonical_key = encode_map_key(key);
        let entry = entry_key(id, metadata.first, &canonical_key);
        if big_key {
            meter.charge(entry.key.len())?;
        }
        let selected =
            self.metered_collection_read(&entry, 8 + MAX_VALUE_BYTES, 8, big_key, &mut meter)?;
        let selected = selected
            .map(|record| self.decode_map_entry(record, metadata))
            .transpose()?;
        let big_value = matches!(value, Value::BigInt(_));
        let value_width = encoded_value_width(value);
        match (op, selected) {
            (MapOp::Get, Some((_, entry))) => Ok(entry.decode()?),
            (MapOp::Get, None) => Ok(Value::Undefined),
            (MapOp::Has, hit) => {
                if let Some((_, entry)) = hit {
                    entry.validate()?;
                    return Ok(Value::Bool(true));
                }
                Ok(Value::Bool(false))
            }
            (MapOp::Set, hit) => {
                if let Some((_, previous)) = &hit {
                    previous.validate()?;
                }
                if big_key || big_value {
                    meter.charge(
                        usize::from(big_key) * key_width
                            + usize::from(big_value) * value_width
                            + entry.key.len()
                            + 8
                            + value_width,
                    )?;
                }
                if let Some((ordinal, _)) = hit {
                    self.stage(&[Change::Put(entry, entry_record(ordinal, value))])?;
                } else {
                    let ordinal = metadata.next;
                    let order = position_key(id, metadata.first, ordinal);
                    if big_key {
                        meter.charge(key_width + order.key.len() + key_width)?;
                    }
                    let next = ordinal.checked_add(1).ok_or_else(|| {
                        problem(StoreErrorKind::Storage, "Map positions exhausted")
                    })?;
                    let mut changes =
                        self.map_index_changes(id, metadata, ordinal, Mutation::Insert)?;
                    metadata.next = next;
                    metadata.size += 1;
                    changes.extend([
                        Change::Put(entry, entry_record(ordinal, value)),
                        Change::Put(order, canonical_key),
                        object_change(id, Object::IndexedMap(metadata)),
                    ]);
                    self.stage(&changes)?;
                }
                Ok(Value::Object(id))
            }
            (MapOp::Delete, Some((ordinal, value))) => {
                value.validate()?;
                let order = position_key(id, metadata.first, ordinal);
                if self
                    .metered_collection_read(&order, MAX_VALUE_BYTES, 0, false, &mut meter)?
                    .as_deref()
                    != Some(canonical_key.as_slice())
                {
                    return Err(corrupt("Map order key disagrees with entry").into());
                }
                if big_key || value.value_bytes().first() == Some(&BIGINT_TAG) {
                    meter.charge(entry.key.len())?;
                }
                if big_key {
                    meter.charge(order.key.len())?;
                }
                let mut changes =
                    self.map_index_changes(id, metadata, ordinal, Mutation::Delete)?;
                metadata.size -= 1;
                changes.extend([
                    Change::Delete(entry),
                    Change::Delete(order),
                    object_change(id, Object::IndexedMap(metadata)),
                ]);
                self.stage(&changes)?;
                Ok(Value::Bool(true))
            }
            (MapOp::Delete, None) => Ok(Value::Bool(false)),
        }
    }

    pub(super) fn metered_collection_read(
        &mut self,
        key: &PointKey,
        max_bytes: usize,
        value_offset: usize,
        bigint_key: bool,
        meter: &mut CollectionMeter<'_>,
    ) -> Result<Option<Vec<u8>>, MapWorkError> {
        use crate::store::PrecopyRead;
        if !self.script_profile().supports_bigint_primitive() {
            return Ok(self.group.read_bounded(key, max_bytes)?);
        }
        let hit = self
            .group
            .read_bounded_with_probe(key, max_bytes, &mut |body| {
                Ok(meter
                    .read(
                        body.len(),
                        body.byte(value_offset)?,
                        value_offset,
                        bigint_key,
                    )
                    .is_ok())
            })?;
        match hit {
            PrecopyRead::Missing => Ok(None),
            PrecopyRead::Refused => Err(MapWorkError::Fuel),
            PrecopyRead::Present(body) => Ok(Some(body)),
        }
    }

    pub(super) fn is_indexed_map_format(&self) -> bool {
        self.script_profile().has_indexed_maps()
    }

    pub(super) fn indexed_map_get(
        &mut self,
        id: ObjectId,
        key: &Value,
    ) -> Result<Value, StoreError> {
        let metadata = self.indexed_map_metadata(id)?;
        let entry = entry_key(id, metadata.first, &encode_map_key(key));
        match self.read_indexed_map_entry(&entry, metadata)? {
            Some((_, value)) => value.decode(),
            None => Ok(Value::Undefined),
        }
    }

    pub(super) fn indexed_map_has(
        &mut self,
        id: ObjectId,
        key: &Value,
    ) -> Result<bool, StoreError> {
        let metadata = self.indexed_map_metadata(id)?;
        let entry = entry_key(id, metadata.first, &encode_map_key(key));
        let Some((_, value)) = self.read_indexed_map_entry(&entry, metadata)? else {
            return Ok(false);
        };
        value.validate()?;
        Ok(true)
    }

    pub(super) fn indexed_map_size(&mut self, id: ObjectId) -> Result<u64, StoreError> {
        Ok(self.indexed_map_metadata(id)?.size)
    }

    pub(super) fn indexed_map_set(
        &mut self,
        id: ObjectId,
        key: &Value,
        value: &Value,
    ) -> Result<(), StoreError> {
        let mut metadata = self.indexed_map_metadata(id)?;
        let canonical_key = encode_map_key(key);
        let entry = entry_key(id, metadata.first, &canonical_key);
        if let Some((ordinal, old_value)) = self.read_indexed_map_entry(&entry, metadata)? {
            old_value.validate()?;
            return self.stage(&[Change::Put(entry, entry_record(ordinal, value))]);
        }

        let ordinal = metadata.next;
        let next = ordinal
            .checked_add(1)
            .ok_or_else(|| problem(StoreErrorKind::Storage, "Map positions exhausted"))?;
        let mut changes = self.map_index_changes(id, metadata, ordinal, Mutation::Insert)?;
        metadata.next = next;
        metadata.size += 1;
        changes.extend([
            Change::Put(entry, entry_record(ordinal, value)),
            Change::Put(position_key(id, metadata.first, ordinal), canonical_key),
            object_change(id, Object::IndexedMap(metadata)),
        ]);
        self.stage(&changes)
    }

    pub(super) fn indexed_map_delete(
        &mut self,
        id: ObjectId,
        key: &Value,
    ) -> Result<bool, StoreError> {
        let mut metadata = self.indexed_map_metadata(id)?;
        let canonical_key = encode_map_key(key);
        let entry = entry_key(id, metadata.first, &canonical_key);
        let Some((ordinal, value)) = self.read_indexed_map_entry(&entry, metadata)? else {
            return Ok(false);
        };
        value.validate()?;
        let order = position_key(id, metadata.first, ordinal);
        if self.group.read_bounded(&order, MAX_VALUE_BYTES)?.as_deref()
            != Some(canonical_key.as_slice())
        {
            return Err(corrupt("Map order key disagrees with entry"));
        }

        let mut changes = self.map_index_changes(id, metadata, ordinal, Mutation::Delete)?;
        metadata.size -= 1;
        changes.extend([
            Change::Delete(entry),
            Change::Delete(order),
            object_change(id, Object::IndexedMap(metadata)),
        ]);
        self.stage(&changes)?;
        Ok(true)
    }

    pub(crate) fn map_clear(&mut self, id: ObjectId) -> Result<(), StoreError> {
        let mut metadata = self.indexed_map_metadata(id)?;
        if metadata.size == 0 {
            return Ok(());
        }
        metadata.size = 0;
        metadata.first = metadata.next;
        self.stage(&[object_change(id, Object::IndexedMap(metadata))])
    }

    pub(crate) fn map_successor(
        &mut self,
        id: ObjectId,
        after: Option<u64>,
    ) -> Result<Option<MapPosition>, StoreError> {
        let metadata = self.indexed_map_metadata(id)?;
        if after.is_some_and(|ordinal| ordinal >= metadata.next) {
            return Err(corrupt("Map cursor exceeds allocated positions"));
        }
        let after = after.filter(|ordinal| *ordinal >= metadata.first);
        let ordinal = order_index::successor(metadata.size != 0, after, |node| {
            self.read_map_mask(id, metadata.first, node)
        })
        .map_err(order_error)?;
        let Some(ordinal) = ordinal else {
            return Ok(None);
        };
        metadata.validate_position(ordinal)?;
        Ok(Some(MapPosition {
            ordinal,
            id,
            metadata,
        }))
    }

    pub(crate) fn metered_map_order_key(
        &mut self,
        position: MapPosition,
        debit: &mut dyn FnMut(u64) -> bool,
    ) -> Result<IndexedValueRecord, MapWorkError> {
        let order = position_key(position.id, position.metadata.first, position.ordinal);
        let record = self
            .metered_collection_read(
                &order,
                MAX_VALUE_BYTES,
                0,
                false,
                &mut CollectionMeter { debit },
            )?
            .ok_or_else(|| corrupt("missing Map order record"))?;
        Ok(IndexedValueRecord::new(record, 0, self.script_profile())?)
    }

    /// Read the point entry after processing and validating the selected order key.
    pub(crate) fn metered_map_order_value(
        &mut self,
        position: MapPosition,
        key_record: &IndexedValueRecord,
        debit: &mut dyn FnMut(u64) -> bool,
    ) -> Result<IndexedValueRecord, MapWorkError> {
        let key = key_record.value_bytes();
        let big_key = key.first() == Some(&BIGINT_TAG);
        let mut meter = CollectionMeter { debit };
        if big_key {
            // Reuse the canonical bytes from the order record and prepay the full probe key.
            meter.charge(key.len() + 17)?;
        }
        let entry = entry_key(position.id, position.metadata.first, key);
        let body = self
            .metered_collection_read(&entry, 8 + MAX_VALUE_BYTES, 8, big_key, &mut meter)?
            .ok_or_else(|| corrupt("missing Map entry for order record"))?;
        let (entry_ordinal, value) = self.decode_map_entry(body, position.metadata)?;
        if entry_ordinal != position.ordinal {
            return Err(corrupt("Map entry position disagrees with order record").into());
        }
        Ok(value)
    }

    #[cfg(test)]
    pub(crate) fn map_order_key(
        &mut self,
        position: MapPosition,
    ) -> Result<IndexedValueRecord, StoreError> {
        self.metered_map_order_key(position, &mut |_| true)
            .map_err(unmetered_map_error)
    }

    #[cfg(test)]
    pub(crate) fn map_order_value(
        &mut self,
        position: MapPosition,
        key_record: &IndexedValueRecord,
    ) -> Result<IndexedValueRecord, StoreError> {
        self.metered_map_order_value(position, key_record, &mut |_| true)
            .map_err(unmetered_map_error)
    }

    fn indexed_map_metadata(&mut self, id: ObjectId) -> Result<MapMetadata, StoreError> {
        match self.object(id)? {
            Object::IndexedMap(metadata) => Ok(metadata),
            _ => Err(problem(
                StoreErrorKind::Storage,
                "receiver is not an indexed Map",
            )),
        }
    }

    fn read_indexed_map_entry(
        &mut self,
        entry: &PointKey,
        metadata: MapMetadata,
    ) -> Result<Option<(u64, IndexedValueRecord)>, StoreError> {
        let Some(record) = self.group.read_bounded(entry, 8 + MAX_VALUE_BYTES)? else {
            return Ok(None);
        };
        self.decode_map_entry(record, metadata).map(Some)
    }

    fn decode_map_entry(
        &self,
        record: Vec<u8>,
        metadata: MapMetadata,
    ) -> Result<(u64, IndexedValueRecord), StoreError> {
        let (ordinal, _) = decode_entry_fields(&record)?;
        metadata.validate_position(ordinal)?;
        let value = IndexedValueRecord::new(record, 8, self.script_profile())?;
        Ok((ordinal, value))
    }

    fn read_map_mask(
        &mut self,
        id: ObjectId,
        first: u64,
        node: Node,
    ) -> Result<Option<u16>, StoreError> {
        self.group
            .read_bounded(&mask_key(id, first, node), 2)?
            .map(|record| decode_map_mask(&record))
            .transpose()
    }

    fn map_index_changes(
        &mut self,
        id: ObjectId,
        metadata: MapMetadata,
        ordinal: u64,
        mutation: Mutation,
    ) -> Result<Vec<Change>, StoreError> {
        let edits = order_index::update(metadata.size != 0, ordinal, mutation, |node| {
            self.read_map_mask(id, metadata.first, node)
        })
        .map_err(order_error)?;
        if mutation == Mutation::Delete {
            // Edits are shallowest first. Only deletion of the last position removes the root.
            let removes_root = edits
                .first()
                .is_some_and(|edit| edit.node.depth == 0 && edit.mask.is_none());
            if removes_root != (metadata.size == 1) {
                return Err(corrupt("Map live size disagrees with index after deletion"));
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

fn order_error(error: OrderError<StoreError>) -> StoreError {
    match error {
        OrderError::Read(error) => error,
        OrderError::Corrupt => corrupt("invalid Map order index"),
        OrderError::AlreadyPresent => corrupt("Map order position already exists"),
        OrderError::Absent => corrupt("missing Map order position"),
    }
}

fn generation_key(id: ObjectId, kind: u8, first: u64) -> PointKey {
    let mut point = object_key(id, kind);
    point.key.extend(first.to_be_bytes());
    point
}

fn entry_key(id: ObjectId, first: u64, canonical_key: &[u8]) -> PointKey {
    let mut point = generation_key(id, ENTRY_PREFIX, first);
    point.key.extend(canonical_key);
    point
}

fn position_key(id: ObjectId, first: u64, ordinal: u64) -> PointKey {
    let mut point = generation_key(id, ORDER_PREFIX, first);
    point.key.extend(ordinal.to_be_bytes());
    point
}

fn mask_key(id: ObjectId, first: u64, node: Node) -> PointKey {
    let mut point = generation_key(id, MASK_PREFIX, first);
    point.key.push(node.depth);
    point.key.extend(node.prefix.to_be_bytes());
    point
}

#[cfg(test)]
mod tests;

/// Profiled Map keys are projected in both the entry and ordinal order record.
/// Include retired generations retained by Map.clear in explicit image checks.
#[cfg(feature = "checkpoint-transfer")]
pub(super) fn validate_profiled_map_transfer(
    points: &std::collections::BTreeMap<PointKey, Vec<u8>>,
    profile: ScriptProfile,
) -> Result<(), StoreError> {
    use super::symbol::validate_value_reference;
    use crate::store::Space;

    const DYNAMIC: u8 = 0x0c;
    for (point, record) in points {
        if point.space != Space::Heap {
            continue;
        }
        let prefix = point.key.first().copied();
        let header = if profile.has_indexed_maps() { 17 } else { 9 };
        let (key, value) = match prefix {
            Some(3) => (point.key.get(header..), record.get(8..)),
            Some(4) => (Some(record.as_slice()), None),
            _ => continue,
        };
        let profiled = |value: &[u8]| {
            if profile.includes(ScriptProfile::StringCharCodeAt48) {
                return super::value::is_profiled_transfer_reference(value, profile);
            }
            matches!(value.first(), Some(&DYNAMIC | &BIGINT_TAG))
        };
        if !key.is_some_and(profiled) && !value.is_some_and(profiled) {
            continue;
        }
        if !profile.has_guest_symbols() {
            return Err(corrupt("profiled Map reference outside selected format"));
        }
        let owner = ObjectId::read(
            point
                .key
                .get(1..9)
                .ok_or_else(|| corrupt("invalid Map owner address"))?,
        )?;
        let generation = u64_record(
            point
                .key
                .get(9..17)
                .ok_or_else(|| corrupt("invalid Map generation address"))?,
        )?;
        let key = key.ok_or_else(|| corrupt("missing dynamic Map key"))?;
        if key.len() > MAX_VALUE_BYTES {
            return Err(corrupt("invalid Map key width in transfer"));
        }
        let decoded = decode_value_for_profile(key, profile)?;
        if key != encode_map_key(&decoded) {
            return Err(corrupt("invalid canonical Map key in transfer"));
        }
        validate_value_reference(points, &decoded)?;
        if let Some(value) = value {
            if value.len() > MAX_VALUE_BYTES {
                return Err(corrupt("invalid Map value width in transfer"));
            }
            validate_value_reference(points, &decode_value_for_profile(value, profile)?)?;
        }
        let metadata = points
            .get(&object_key(owner, 1))
            .and_then(|bytes| bytes.strip_prefix(&[2]))
            .ok_or_else(|| corrupt("missing indexed Map owner in transfer"))?;
        let metadata = MapMetadata::decode(metadata)?;
        let ordinal = if prefix == Some(3) {
            u64_record(
                record
                    .get(..8)
                    .ok_or_else(|| corrupt("missing Map entry ordinal"))?,
            )?
        } else {
            u64_record(
                point
                    .key
                    .get(17..)
                    .ok_or_else(|| corrupt("missing Map order ordinal"))?,
            )?
        };
        let end = if generation == metadata.first {
            metadata.next
        } else {
            metadata.first
        };
        if generation > metadata.first
            || !(generation..end).contains(&ordinal)
            || generation == metadata.first && metadata.size == 0
        {
            return Err(corrupt("invalid dynamic Map ordinal in transfer"));
        }
        if points
            .get(&position_key(owner, generation, ordinal))
            .map(Vec::as_slice)
            != Some(key)
            || points
                .get(&entry_key(owner, generation, key))
                .and_then(|entry| entry.get(..8))
                != Some(ordinal.to_be_bytes().as_slice())
        {
            return Err(corrupt("dynamic Map entry and order disagree in transfer"));
        }
        order_index::update(true, ordinal, Mutation::Delete, |node| {
            points
                .get(&mask_key(owner, generation, node))
                .map(|record| {
                    record
                        .as_slice()
                        .try_into()
                        .map(u16::from_be_bytes)
                        .map_err(|_| corrupt("invalid Map order mask in transfer"))
                })
                .transpose()
        })
        .map_err(order_error)?;
    }
    Ok(())
}
