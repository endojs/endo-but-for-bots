use pigiron_map_order_index::{self as order_index, Mutation, Node, OrderError};

use crate::compiler::ScriptProfile;
use crate::store::{problem, Change, PointKey, StoreError, StoreErrorKind, StoreGroup};

use super::map::entry_record;
use super::promise::MAX_VALUE_BYTES;
use super::value::encode_map_key;
use super::{
    corrupt, decode_value_for_profile, object_change, object_key, u64_record, Heap, Object,
    ObjectId, Value,
};

#[derive(Clone, Copy, Default)]
pub(super) struct MapMetadata {
    size: u64,
    next: u64,
    first: u64,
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
        let value = decode_value_for_profile(self.value_bytes(), self.profile)?;
        // Order keys use the exact bytes that point lookup derives.
        // String framing was checked in new(), and every UTF-16 code unit is legal.
        if self.offset == 0
            && !matches!(value, Value::String(_))
            && encode_map_key(&value) != self.value_bytes()
        {
            return Err(corrupt("noncanonical indexed collection order key"));
        }
        Ok(value)
    }
}

impl<G: StoreGroup> Heap<'_, G> {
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

    pub(crate) fn map_order_key(
        &mut self,
        position: MapPosition,
    ) -> Result<IndexedValueRecord, StoreError> {
        let order = position_key(position.id, position.metadata.first, position.ordinal);
        let record = self
            .group
            .read_bounded(&order, MAX_VALUE_BYTES)?
            .ok_or_else(|| corrupt("missing Map order record"))?;
        IndexedValueRecord::new(record, 0, self.script_profile())
    }

    /// Read the point entry after processing and validating the selected order key.
    pub(crate) fn map_order_value(
        &mut self,
        position: MapPosition,
        key_record: &IndexedValueRecord,
    ) -> Result<IndexedValueRecord, StoreError> {
        let entry = entry_key(
            position.id,
            position.metadata.first,
            key_record.value_bytes(),
        );
        let (entry_ordinal, value) = self
            .read_indexed_map_entry(&entry, position.metadata)?
            .ok_or_else(|| corrupt("missing Map entry for order record"))?;
        if entry_ordinal != position.ordinal {
            return Err(corrupt("Map entry position disagrees with order record"));
        }
        Ok(value)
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
        let Some(ordinal) = record.get(..8) else {
            return Err(corrupt("truncated Map entry"));
        };
        let ordinal = u64_record(ordinal)?;
        metadata.validate_position(ordinal)?;
        let value = IndexedValueRecord::new(record, 8, self.script_profile())?;
        Ok(Some((ordinal, value)))
    }

    fn read_map_mask(
        &mut self,
        id: ObjectId,
        first: u64,
        node: Node,
    ) -> Result<Option<u16>, StoreError> {
        self.group
            .read_bounded(&mask_key(id, first, node), 2)?
            .map(|record| {
                record
                    .try_into()
                    .map(u16::from_be_bytes)
                    .map_err(|_| corrupt("invalid Map order mask"))
            })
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
    let mut point = generation_key(id, 3, first);
    point.key.extend(canonical_key);
    point
}

fn position_key(id: ObjectId, first: u64, ordinal: u64) -> PointKey {
    let mut point = generation_key(id, 4, first);
    point.key.extend(ordinal.to_be_bytes());
    point
}

fn mask_key(id: ObjectId, first: u64, node: Node) -> PointKey {
    let mut point = generation_key(id, 0x12, first);
    point.key.push(node.depth);
    point.key.extend(node.prefix.to_be_bytes());
    point
}

#[cfg(test)]
mod tests;

/// Dynamic Map keys are projected in both the entry and ordinal order record.
/// Include retired generations retained by Map.clear in explicit image checks.
#[cfg(feature = "browser-cli")]
pub(super) fn validate_dynamic_map_transfer(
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
        let has_dynamic_key = key.is_some_and(|key| key.first() == Some(&DYNAMIC));
        let has_dynamic_value = value.is_some_and(|value| value.first() == Some(&DYNAMIC));
        if !has_dynamic_key && !has_dynamic_value {
            continue;
        }
        if !profile.has_guest_symbols() {
            return Err(corrupt(
                "dynamic Symbol Map reference requires checkpoint format 19",
            ));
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
