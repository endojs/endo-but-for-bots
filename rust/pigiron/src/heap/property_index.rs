//! Dense own-property index for operations which explicitly traverse an object's shape.
//! Ordinary lookups do not consult this index. Inserts/deletes touch only selected points.
//! The header stores the live count and next ordinal. Each slot stores its
//! original ordinal followed by a tagged property key suffix. Its reverse
//! point contains the slot position. Deletion moves the last live slot into
//! the gap without changing its ordinal. All integers are u64 big-endian.

use pigiron_intrinsic_manifest::SymbolId;

use crate::compiler::ScriptProfile;

use super::{corrupt, object_key, u64_record, Heap, Object, ObjectId, ObjectKind};
use crate::store::{Change, PointKey, PrecopyRead, StoreError, StoreGroup};

pub(super) const COUNT: u8 = 10;
pub(super) const SLOT: u8 = 11;
pub(super) const POSITION: u8 = 12;
pub(super) const MAX_SLOT_BYTES: usize = 8 + super::promise::MAX_VALUE_BYTES;

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum OwnKey {
    String(Vec<u16>),
    Symbol(SymbolId),
    DynamicSymbol(super::DynamicSymbolId),
}

pub(crate) struct ReflectionKeyShape {
    pub(crate) indices: u32,
    pub(crate) length: bool,
    pub(crate) integer_indexed: bool,
}

pub(crate) struct BoundedKeyScan {
    pub(crate) count: usize,
    next: u64,
}

pub(crate) enum KeyScanWork {
    Slot {
        bytes: usize,
        units: usize,
        reverse: usize,
        enumerable: usize,
    },
    Reverse(usize),
    Enumerable(usize),
}

impl<G: StoreGroup> Heap<'_, G> {
    pub(crate) fn bounded_key_scan(
        &mut self,
        id: ObjectId,
        limit: usize,
    ) -> Result<Option<BoundedKeyScan>, StoreError> {
        let index = self.property_index(id)?;
        Ok(usize::try_from(index.count)
            .ok()
            .filter(|&count| count <= limit)
            .map(|count| BoundedKeyScan {
                count,
                next: index.next,
            }))
    }

    /// Read a slot only after the caller has checked the retained key and
    /// packed record against its active own-key budget.
    pub(crate) fn bounded_own_slot<E: From<StoreError>>(
        &mut self,
        id: ObjectId,
        scan: &BoundedKeyScan,
        position: usize,
        mut check: impl FnMut(usize, usize, usize) -> Result<(), E>,
    ) -> Result<(u64, OwnKey), E> {
        let position = position as u64;
        let mut ordinal = 0;
        let mut failure = None;
        let read = self.group.read_bounded_with_probe(
            &slot_key(id, position),
            MAX_SLOT_BYTES,
            &mut |point| {
                let mut bytes = [0; 8];
                for (index, byte) in bytes.iter_mut().enumerate() {
                    *byte = point
                        .byte(index)?
                        .ok_or_else(|| corrupt("short own key slot"))?;
                }
                ordinal = u64::from_be_bytes(bytes);
                if ordinal >= scan.next {
                    return Err(corrupt("invalid own key ordinal"));
                }
                let tag = point
                    .byte(8)?
                    .ok_or_else(|| corrupt("missing own key tag"))?;
                let payload = point.len() - 9;
                let (units, bytes) = match tag {
                    2 if payload % 2 == 0 && payload <= 2 * 65_536 => (payload / 2, payload),
                    6 if payload == 0 => (0, 1 + "species".len()),
                    8 if payload <= super::value::MAX_MANIFEST_NAME_BYTES => (0, 1 + payload),
                    super::property::DYNAMIC_SYMBOL_PREFIX if payload == 8 => (0, 1 + payload),
                    _ => return Err(corrupt("invalid own key slot width")),
                };
                failure = check(units, bytes, point.len()).err();
                Ok(failure.is_none())
            },
        )?;
        let record = match read {
            PrecopyRead::Present(record) => record,
            PrecopyRead::Missing => return Err(corrupt("missing own key slot").into()),
            PrecopyRead::Refused => {
                return Err(
                    failure.unwrap_or_else(|| corrupt("slot copy refused without a stop").into())
                );
            }
        };
        let suffix = &record[8..];
        if self.property_position(id, suffix)? != Some(position) {
            return Err(corrupt("invalid own key position").into());
        }
        Ok((ordinal, decode_key(suffix, self.script_profile())?))
    }

    pub(crate) fn bounded_enumerable_slot<E: From<StoreError>>(
        &mut self,
        id: ObjectId,
        scan: &BoundedKeyScan,
        position: usize,
        shape: &ReflectionKeyShape,
        integer_index: impl Fn(&[u16]) -> bool,
        mut meter: impl FnMut(KeyScanWork) -> Result<(), E>,
    ) -> Result<(u64, Option<Vec<u16>>), E> {
        let position = position as u64;
        let mut ordinal = 0;
        let mut failure = None;
        let read = self.group.read_bounded_with_probe(
            &slot_key(id, position),
            MAX_SLOT_BYTES,
            &mut |point| {
                let mut ordinal_bytes = [0; 8];
                for (index, byte) in ordinal_bytes.iter_mut().enumerate() {
                    *byte = point
                        .byte(index)?
                        .ok_or_else(|| corrupt("short own key slot"))?;
                }
                ordinal = u64::from_be_bytes(ordinal_bytes);
                let tag = point
                    .byte(8)?
                    .ok_or_else(|| corrupt("missing own key tag"))?;
                let payload = point.len() - 9;
                let units = match tag {
                    2 if payload % 2 == 0 && payload <= 2 * 65_536 => payload / 2,
                    6 if payload == 0 => 0,
                    8 if payload <= super::value::MAX_MANIFEST_NAME_BYTES => 0,
                    super::property::DYNAMIC_SYMBOL_PREFIX if payload == 8 => 0,
                    _ => return Err(corrupt("invalid own key slot width")),
                };
                if ordinal >= scan.next {
                    return Err(corrupt("invalid own key ordinal"));
                }
                let reverse = 10 + payload;
                let enumerable = if tag == 2 { 9 + payload } else { 0 };
                failure = meter(KeyScanWork::Slot {
                    bytes: point.len(),
                    units,
                    reverse,
                    enumerable,
                })
                .err();
                Ok(failure.is_none())
            },
        )?;
        let record = match read {
            PrecopyRead::Present(record) => record,
            PrecopyRead::Missing => return Err(corrupt("missing own key slot").into()),
            PrecopyRead::Refused => {
                return Err(
                    failure.unwrap_or_else(|| corrupt("slot copy refused without a stop").into())
                );
            }
        };
        let suffix = &record[8..];
        meter(KeyScanWork::Reverse(9 + suffix.len()))?;
        if self.property_position(id, suffix)? != Some(position) {
            return Err(corrupt("invalid own key position").into());
        }
        let OwnKey::String(name) = decode_key(suffix, self.script_profile())? else {
            return Ok((ordinal, None));
        };
        if (shape.length && super::is_length(&name))
            || (!shape.integer_indexed && super::string_index(&name, shape.indices).is_some())
        {
            return Err(corrupt("stored own key collides with a virtual key").into());
        }
        if shape.integer_indexed && integer_index(&name) {
            return Ok((ordinal, None));
        }
        meter(KeyScanWork::Enumerable(9 + 2 * name.len()))?;
        let enumerable = self
            .stored_own_enumerable(id, &name)?
            .ok_or_else(|| corrupt("missing indexed own property Enumerable flag"))?;
        Ok((ordinal, enumerable.then_some(name)))
    }

    pub(crate) fn own_keys(
        &mut self,
        id: ObjectId,
        max: usize,
    ) -> Result<Option<Vec<OwnKey>>, StoreError> {
        let (index, array) = self.own_key_layout(id)?;
        if index.len() + usize::from(array) > max {
            return Ok(None);
        }
        let mut entries = Vec::new();
        for position in 0..index.count {
            entries.push(self.indexed_own_key(id, position, index.next)?);
        }
        entries.sort_unstable_by_key(|(ordinal, _)| *ordinal);
        if entries.windows(2).any(|pair| pair[0].0 == pair[1].0) {
            return Err(corrupt("duplicate own key ordinal"));
        }
        let length = array.then(|| OwnKey::String("length".encode_utf16().collect()));
        Ok(Some(
            length
                .into_iter()
                .chain(entries.into_iter().map(|(_, key)| key))
                .collect(),
        ))
    }

    pub(crate) fn own_key_count(&mut self, id: ObjectId) -> Result<usize, StoreError> {
        let (index, array) = self.own_key_layout(id)?;
        Ok(index.len() + usize::from(array))
    }

    fn own_key_layout(&mut self, id: ObjectId) -> Result<(Index, bool), StoreError> {
        let array = self.kind(id)? == ObjectKind::Array;
        let index = self.property_index(id)?;
        if usize::try_from(index.count)
            .ok()
            .and_then(|count| count.checked_add(usize::from(array)))
            .is_none()
        {
            return Err(corrupt("invalid own key count"));
        }
        Ok((index, array))
    }

    /// Visit bounded key-index points without retaining a second copy of the shape.
    /// Each slot is charged before the key and its reverse index are read.
    pub(crate) fn scan_stored_own_keys<E: From<StoreError>, C: FnMut(u64) -> Result<(), E>>(
        &mut self,
        id: ObjectId,
        max_stored_keys: usize,
        charge: &mut C,
        mut visit: impl FnMut(u64, OwnKey, &mut C) -> Result<(), E>,
    ) -> Result<bool, E> {
        let index = self.property_index(id)?;
        if index.count > max_stored_keys as u64 {
            return Ok(false);
        }
        let mut ordinals = std::collections::BTreeSet::new();
        for position in 0..index.count {
            charge(1)?;
            let (ordinal, key) = self.indexed_own_key(id, position, index.next)?;
            if !ordinals.insert(ordinal) {
                return Err(corrupt("duplicate own key ordinal").into());
            }
            visit(ordinal, key, charge)?;
        }
        Ok(true)
    }

    pub(crate) fn reflection_key_shape(
        &mut self,
        id: ObjectId,
    ) -> Result<ReflectionKeyShape, StoreError> {
        let (indices, length, integer_indexed) = match self.object(id)? {
            Object::Array(_) => (0, true, false),
            Object::String(length) => (length, true, false),
            Object::Uint8Array(view) => {
                self.validate_uint8_view(view)?;
                (view.length, false, true)
            }
            _ => (0, false, false),
        };
        Ok(ReflectionKeyShape {
            indices,
            length,
            integer_indexed,
        })
    }

    fn indexed_own_key(
        &mut self,
        id: ObjectId,
        position: u64,
        next: u64,
    ) -> Result<(u64, OwnKey), StoreError> {
        let slot = self.property_slot_at(id, position, next)?;
        if self.property_position(id, slot.suffix())? != Some(position) {
            return Err(corrupt("invalid own key position"));
        }
        let key = decode_key(slot.suffix(), self.script_profile())?;
        Ok((slot.ordinal(), key))
    }

    pub(super) fn index_new_property(
        &mut self,
        id: ObjectId,
        key: &PointKey,
        changes: &mut Vec<Change>,
    ) -> Result<(), StoreError> {
        if !self.is_bindings_format() {
            return Ok(());
        }
        let suffix = key_suffix(key);
        let index = self.property_index(id)?;
        if self.property_position(id, &suffix)?.is_some() {
            return Err(corrupt("orphaned own key position"));
        }
        let next = index
            .next
            .checked_add(1)
            .ok_or_else(|| corrupt("own key ordinals exhausted"))?;
        let position = index.count;
        let updated_index = Index {
            count: position + 1,
            next,
        };
        let mut slot = index.next.to_be_bytes().to_vec();
        slot.extend_from_slice(&suffix);
        changes.extend([
            Change::Put(object_key(id, COUNT), updated_index.encode()),
            Change::Put(slot_key(id, position), slot),
            Change::Put(position_key(id, &suffix), position.to_be_bytes().to_vec()),
        ]);
        Ok(())
    }

    pub(super) fn index_deleted_property(
        &mut self,
        id: ObjectId,
        key: &PointKey,
        changes: &mut Vec<Change>,
    ) -> Result<(), StoreError> {
        if !self.is_bindings_format() {
            return Ok(());
        }
        let suffix = key_suffix(key);
        let index = self.property_index(id)?;
        let position = self
            .property_position(id, &suffix)?
            .filter(|position| *position < index.count)
            .ok_or_else(|| corrupt("missing own key position"))?;
        if self.property_slot_at(id, position, index.next)?.suffix() != suffix {
            return Err(corrupt("own key position mismatch"));
        }
        let last = index.count - 1;
        if position != last {
            let relocated = self.property_slot_at(id, last, index.next)?;
            if self.property_position(id, relocated.suffix())? != Some(last) {
                return Err(corrupt("invalid last own key position"));
            }
            changes.extend([
                Change::Put(
                    position_key(id, relocated.suffix()),
                    position.to_be_bytes().to_vec(),
                ),
                Change::Put(slot_key(id, position), relocated.bytes),
            ]);
        }
        changes.extend([
            Change::Delete(position_key(id, &suffix)),
            Change::Delete(slot_key(id, last)),
            if last == 0 {
                Change::Delete(object_key(id, COUNT))
            } else {
                Change::Put(
                    object_key(id, COUNT),
                    Index {
                        count: last,
                        ..index
                    }
                    .encode(),
                )
            },
        ]);
        Ok(())
    }

    /// Measure the extra slot that a dense-index deletion may relocate.
    /// The known deleted key itself is accounted for by the caller.
    pub(super) fn relocated_key_slot_width(
        &mut self,
        id: ObjectId,
        key: &PointKey,
    ) -> Result<usize, StoreError> {
        let index = self.property_index(id)?;
        let suffix = key_suffix(key);
        let position = self
            .property_position(id, &suffix)?
            .filter(|position| *position < index.count)
            .ok_or_else(|| corrupt("missing own key position"))?;
        let last = index.count - 1;
        if position == last {
            return Ok(0);
        }
        let mut width = 0;
        let result = self.group.read_bounded_with_probe(
            &slot_key(id, last),
            MAX_SLOT_BYTES,
            &mut |point| {
                width = point.len();
                if width <= 8 {
                    return Err(corrupt("short relocated own key slot"));
                }
                Ok(false)
            },
        )?;
        if matches!(result, PrecopyRead::Missing) {
            return Err(corrupt("missing relocated own key slot"));
        }
        Ok(width)
    }

    fn property_index(&mut self, id: ObjectId) -> Result<Index, StoreError> {
        match self.group.read_bounded(&object_key(id, COUNT), 16)? {
            None => Ok(Index { count: 0, next: 0 }),
            Some(record) => {
                let record = record
                    .split_at_checked(8)
                    .ok_or_else(|| corrupt("truncated own key index metadata"))?;
                let count = u64_record(record.0)?;
                let next = u64_record(record.1)?;
                if count == 0 || count > next {
                    return Err(corrupt("invalid own key index metadata"));
                }
                Ok(Index { count, next })
            }
        }
    }

    fn property_position(
        &mut self,
        id: ObjectId,
        suffix: &[u8],
    ) -> Result<Option<u64>, StoreError> {
        self.group
            .read_bounded(&position_key(id, suffix), 8)?
            .as_deref()
            .map(u64_record)
            .transpose()
    }

    fn property_slot_at(
        &mut self,
        id: ObjectId,
        position: u64,
        next: u64,
    ) -> Result<Slot, StoreError> {
        let bytes = self
            .group
            .read_bounded(&slot_key(id, position), MAX_SLOT_BYTES)?
            .ok_or_else(|| corrupt("missing own key slot"))?;
        let (ordinal, suffix) = bytes
            .split_at_checked(8)
            .ok_or_else(|| corrupt("truncated own key slot"))?;
        let ordinal = u64_record(ordinal)?;
        if ordinal >= next || suffix.is_empty() {
            return Err(corrupt("invalid own key slot"));
        }
        Ok(Slot { ordinal, bytes })
    }
}

struct Index {
    count: u64,
    next: u64,
}

impl Index {
    fn encode(&self) -> Vec<u8> {
        let mut record = self.count.to_be_bytes().to_vec();
        record.extend(self.next.to_be_bytes());
        record
    }

    fn len(&self) -> usize {
        usize::try_from(self.count).expect("validated own key count")
    }
}

struct Slot {
    ordinal: u64,
    bytes: Vec<u8>,
}

impl Slot {
    fn ordinal(&self) -> u64 {
        self.ordinal
    }

    fn suffix(&self) -> &[u8] {
        &self.bytes[8..]
    }
}

/// Stage consecutive ordinals for a newly allocated object's first properties.
pub(super) fn initial_index(id: ObjectId, keys: &[PointKey], changes: &mut Vec<Change>) {
    let count = keys.len() as u64;
    changes.push(Change::Put(
        object_key(id, COUNT),
        Index { count, next: count }.encode(),
    ));
    for (position, key) in (0u64..).zip(keys) {
        let suffix = key_suffix(key);
        let mut slot = position.to_be_bytes().to_vec();
        slot.extend_from_slice(&suffix);
        changes.extend([
            Change::Put(slot_key(id, position), slot),
            Change::Put(position_key(id, &suffix), position.to_be_bytes().to_vec()),
        ]);
    }
}

/// The first, nonconfigurable property retains ordinal and position zero.
pub(super) fn first_property_index_keys(id: ObjectId, key: &PointKey) -> [PointKey; 3] {
    [
        object_key(id, COUNT),
        slot_key(id, 0),
        position_key(id, &key_suffix(key)),
    ]
}

pub(super) fn validate_first_property_index(
    id: ObjectId,
    key: &PointKey,
    read: &mut impl FnMut(&PointKey, usize) -> Result<Option<Vec<u8>>, StoreError>,
) -> Result<(), StoreError> {
    let [meta, slot, position] = first_property_index_keys(id, key);
    let index = read(&meta, 16)?.ok_or_else(|| corrupt("missing own key index metadata"))?;
    let (count, next) = index
        .split_at_checked(8)
        .ok_or_else(|| corrupt("truncated own key index metadata"))?;
    let count = u64_record(count)?;
    if count == 0 || count > u64_record(next)? {
        return Err(corrupt("invalid own key index metadata"));
    }
    let ordinal = 0_u64.to_be_bytes();
    let expected = [ordinal.as_slice(), &key_suffix(key)].concat();
    if read(&slot, expected.len())?.as_deref() != Some(expected.as_slice())
        || read(&position, 8)?.as_deref() != Some(&ordinal)
    {
        return Err(corrupt("invalid first own property index"));
    }
    Ok(())
}

fn key_suffix(key: &PointKey) -> Vec<u8> {
    let mut suffix = vec![key.key[0]];
    suffix.extend_from_slice(&key.key[9..]);
    suffix
}

fn position_key(id: ObjectId, suffix: &[u8]) -> PointKey {
    let mut key = object_key(id, POSITION);
    key.key.extend_from_slice(suffix);
    key
}

fn slot_key(id: ObjectId, position: u64) -> PointKey {
    let mut key = object_key(id, SLOT);
    key.key.extend(position.to_be_bytes());
    key
}

pub(super) fn decode_key(suffix: &[u8], profile: ScriptProfile) -> Result<OwnKey, StoreError> {
    let manifest = profile.manifest();
    match suffix {
        [2, units @ ..] if units.len() % 2 == 0 => Ok(OwnKey::String(
            units
                .chunks_exact(2)
                .map(|unit| u16::from_be_bytes([unit[0], unit[1]]))
                .collect(),
        )),
        [6] => manifest
            .symbol("species")
            .map(OwnKey::Symbol)
            .ok_or_else(|| corrupt("missing species symbol")),
        [8, name @ ..] if name.len() <= super::value::MAX_MANIFEST_NAME_BYTES => {
            std::str::from_utf8(name)
                .ok()
                .and_then(|name| manifest.symbol(name))
                .filter(|symbol| symbol.name() != "species")
                .map(OwnKey::Symbol)
                .ok_or_else(|| corrupt("unknown own symbol key"))
        }
        [super::property::DYNAMIC_SYMBOL_PREFIX, bytes @ ..] if profile.has_guest_symbols() => {
            Ok(OwnKey::DynamicSymbol(super::DynamicSymbolId::read(bytes)?))
        }
        _ => Err(corrupt("invalid own key encoding")),
    }
}

/// Verify descriptors, reverse positions and dense slots in both directions.
#[cfg(feature = "checkpoint-transfer")]
pub(super) fn validate_dynamic_property_transfer(
    points: &std::collections::BTreeMap<PointKey, Vec<u8>>,
    profile: ScriptProfile,
) -> Result<(), StoreError> {
    use super::{property::DYNAMIC_SYMBOL_PREFIX, symbol::validate_value_reference, Value};
    use crate::store::Space;

    let mut owners = std::collections::BTreeSet::new();
    for (point, data) in points {
        if point.space != Space::Heap || point.key.len() < 9 {
            if point.space == Space::Heap
                && (point.key.first() == Some(&DYNAMIC_SYMBOL_PREFIX)
                    || (point.key.first() == Some(&SLOT)
                        && data.get(8) == Some(&DYNAMIC_SYMBOL_PREFIX)))
            {
                return Err(corrupt("invalid dynamic own property address"));
            }
            continue;
        }
        let prefix = point.key[0];
        let suffix = &point.key[9..];
        let key_suffix;
        let claimed_position = match prefix {
            DYNAMIC_SYMBOL_PREFIX => {
                key_suffix = [&[DYNAMIC_SYMBOL_PREFIX][..], suffix].concat();
                None
            }
            SLOT if data.get(8) == Some(&DYNAMIC_SYMBOL_PREFIX) => {
                key_suffix = data[8..].to_vec();
                Some(u64_record(suffix)?)
            }
            POSITION if suffix.first() == Some(&DYNAMIC_SYMBOL_PREFIX) => {
                key_suffix = suffix.to_vec();
                Some(u64_record(data)?)
            }
            _ => continue,
        };
        let OwnKey::DynamicSymbol(symbol) = decode_key(&key_suffix, profile)? else {
            return Err(corrupt("invalid dynamic own property suffix"));
        };
        let owner = ObjectId::read(&point.key[1..9])?;
        let required = |key: PointKey| {
            points
                .get(&key)
                .map(Vec::as_slice)
                .ok_or_else(|| corrupt("missing dynamic own property point"))
        };
        Object::decode(
            required(object_key(owner, 1))?,
            profile.has_indexed_maps(),
            profile,
        )?;
        validate_value_reference(points, &Value::DynamicSymbol(symbol))?;
        let descriptor = {
            let mut key = object_key(owner, DYNAMIC_SYMBOL_PREFIX);
            key.key.extend(symbol.to_bytes());
            key
        };
        super::OwnProperty::decode(required(descriptor)?, profile)?;
        let position = u64_record(required(position_key(owner, &key_suffix))?)?;
        if claimed_position.is_some_and(|claimed| claimed != position) {
            return Err(corrupt(
                "inconsistent dynamic own property reverse position",
            ));
        }
        let shape = required(object_key(owner, COUNT))?;
        let (count, next) = shape
            .split_at_checked(8)
            .ok_or_else(|| corrupt("invalid dynamic own property index"))?;
        let count = u64_record(count)?;
        let next = u64_record(next)?;
        let dense = required(slot_key(owner, position))?;
        let (ordinal, suffix) = dense
            .split_at_checked(8)
            .ok_or_else(|| corrupt("invalid dynamic own property slot"))?;
        if position >= count || count > next || u64_record(ordinal)? >= next || suffix != key_suffix
        {
            return Err(corrupt("invalid dynamic own property slot ownership"));
        }
        owners.insert(owner.to_bytes());
    }
    // Stored String and Symbol keys share the same allocation ordinal space.
    let mut ordinals = std::collections::BTreeSet::new();
    for (point, data) in points {
        if point.space == Space::Heap
            && point.key.first() == Some(&SLOT)
            && point
                .key
                .get(1..9)
                .is_some_and(|owner| owners.contains(owner))
        {
            let owner = ObjectId::read(&point.key[1..9])?.to_bytes();
            let ordinal = u64_record(
                data.get(..8)
                    .ok_or_else(|| corrupt("invalid own index ordinal"))?,
            )?;
            if !ordinals.insert((owner, ordinal)) {
                return Err(corrupt("duplicate own key ordinal"));
            }
        }
    }
    Ok(())
}
