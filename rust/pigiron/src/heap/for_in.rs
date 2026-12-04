//! Private point records and bounded key-only traversal for Script for-in.

use pigiron_promise_jobs::ContinuationId;

use crate::{
    compiler::ScriptProfile,
    realm_manifest::Key,
    store::{Change, PointKey, Space, StoreError, StoreGroup},
};

use super::{
    array_index, corrupt, decode_value_for_profile, encode_value, is_length,
    promise::MAX_VALUE_BYTES, string_index, u32_record, u64_record, Heap, Native, Object, ObjectId,
    OwnKey, Value, MAX_STRING_UNITS,
};

pub(super) const ALLOCATION: &[u8] = b"script-for-in";
pub(super) const CURSOR: &[u8] = b"script-for-in-cursor/";
pub(super) const SNAPSHOT: &[u8] = b"script-for-in-snapshot/";
pub(super) const SEEN: &[u8] = b"script-for-in-seen/";
pub(super) const VISIT: &[u8] = b"script-for-in-visit/";
pub(super) const MAX_KEYS: u32 = 65_536;
pub(super) const MAX_LEVELS: u32 = 256;
pub(crate) const MAX_NAME_BYTES: usize = 1 + 2 * MAX_STRING_UNITS;
pub(crate) const MAX_ACTIVATION_NAME_BYTES: usize = 16 * 1024 * 1024;
pub(super) const MAX_CURSOR_BYTES: usize = 41 + MAX_VALUE_BYTES;

#[derive(Debug)]
pub(crate) struct EnumerationLimit(pub &'static str);

#[derive(Debug)]
pub(crate) enum ForInError {
    Store(StoreError),
    Limit(EnumerationLimit),
}

impl From<StoreError> for ForInError {
    fn from(error: StoreError) -> Self {
        Self::Store(error)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ForInOwner {
    Active,
    Suspended(ContinuationId, u32),
    Generator(ObjectId, u32),
    AsyncGenerator(ContinuationId, u32),
}

#[derive(Debug)]
pub(crate) struct ForInCursor {
    pub(crate) id: u64,
    pub(crate) acquire_offset: u32,
    pub(crate) object: Value,
    pub(super) levels: u32,
    pub(super) snapshot_count: u32,
    next: u32,
    pub(super) snapshot_bytes: u32,
    pub(super) visited_count: u32,
    pub(super) visited_bytes: u32,
}

pub(crate) enum ForInCandidate {
    Yield(Vec<u16>),
    Skip,
    Exhausted,
}

pub(crate) enum ForInProbe {
    Unseen(Vec<u8>),
    Skip,
    Exhausted,
}

pub(super) fn for_in_cursor_fields(
    record: &[u8],
    profile: ScriptProfile,
) -> Result<(u32, ForInOwner, &[u8], &[u8]), StoreError> {
    let (offset, body) = record
        .split_at_checked(5)
        .ok_or_else(|| corrupt("short for-in cursor"))?;
    let acquire_offset = u32_record(&offset[..4])?;
    let (owner, body) = match offset[4] {
        0 => (ForInOwner::Active, body),
        tag if tag == 1
            || tag == 2 && profile.supports_generators()
            || tag == 3 && profile.supports_async_generators() =>
        {
            let (owner, body) = body
                .split_at_checked(12)
                .ok_or_else(|| corrupt("short for-in cursor owner"))?;
            let id = u64_record(&owner[..8])?;
            if id == 0 {
                return Err(corrupt("zero for-in frame owner"));
            }
            (
                if tag == 1 {
                    ForInOwner::Suspended(ContinuationId(id), u32_record(&owner[8..])?)
                } else if tag == 3 {
                    ForInOwner::AsyncGenerator(ContinuationId(id), u32_record(&owner[8..])?)
                } else {
                    ForInOwner::Generator(
                        ObjectId::from_bytes(id.to_be_bytes()),
                        u32_record(&owner[8..])?,
                    )
                },
                body,
            )
        }
        _ => return Err(corrupt("invalid for-in cursor owner")),
    };
    let (counters, encoded_object) = body
        .split_at_checked(24)
        .ok_or_else(|| corrupt("short for-in cursor counters"))?;
    Ok((acquire_offset, owner, counters, encoded_object))
}

impl ForInCursor {
    pub(crate) fn name_bytes(&self) -> usize {
        self.snapshot_bytes as usize + self.visited_bytes as usize
    }

    pub(crate) fn has_snapshot(&self) -> bool {
        self.snapshot_count != 0
    }

    pub(crate) fn owner_change(&self, owner: ForInOwner) -> Change {
        let mut record = self.acquire_offset.to_be_bytes().to_vec();
        match owner {
            ForInOwner::Active => record.push(0),
            ForInOwner::Suspended(id, slot) => {
                record.push(1);
                record.extend(id.0.to_be_bytes());
                record.extend(slot.to_be_bytes());
            }
            ForInOwner::AsyncGenerator(id, slot) => {
                record.push(3);
                record.extend(id.0.to_be_bytes());
                record.extend(slot.to_be_bytes());
            }
            ForInOwner::Generator(id, slot) => {
                record.push(2);
                record.extend(id.to_bytes());
                record.extend(slot.to_be_bytes());
            }
        }
        for field in [
            self.levels,
            self.snapshot_count,
            self.next,
            self.snapshot_bytes,
            self.visited_count,
            self.visited_bytes,
        ] {
            record.extend(field.to_be_bytes());
        }
        record.extend(encode_value(&self.object));
        Change::Put(execution_key(CURSOR, self.id, &[]), record)
    }

    pub(super) fn decode(
        id: u64,
        record: &[u8],
        profile: ScriptProfile,
    ) -> Result<(Self, ForInOwner), StoreError> {
        if id == 0 || record.len() > MAX_CURSOR_BYTES {
            return Err(corrupt("invalid for-in cursor identity or size"));
        }
        let (acquire_offset, owner, counters, encoded_object) =
            for_in_cursor_fields(record, profile)?;
        if encoded_object.len() > super::value::MAX_REFERENCE_BYTES {
            return Err(corrupt("oversized for-in cursor object reference"));
        }
        let object = decode_value_for_profile(encoded_object, profile)?;
        check_object_value(&object, profile)?;
        if encode_value(&object) != encoded_object {
            return Err(corrupt("noncanonical for-in cursor object"));
        }
        let mut counters = counters
            .chunks_exact(4)
            .map(|word| u32::from_be_bytes(word.try_into().expect("fixed for-in counter width")));
        let cursor = Self {
            id,
            acquire_offset,
            object,
            levels: counters.next().unwrap(),
            snapshot_count: counters.next().unwrap(),
            next: counters.next().unwrap(),
            snapshot_bytes: counters.next().unwrap(),
            visited_count: counters.next().unwrap(),
            visited_bytes: counters.next().unwrap(),
        };
        if cursor.levels > MAX_LEVELS
            || cursor.next > cursor.snapshot_count
            || !legal_name_total(cursor.snapshot_count, cursor.snapshot_bytes as usize)
            || !legal_name_total(cursor.visited_count, cursor.visited_bytes as usize)
            || u64::from(cursor.snapshot_bytes) + u64::from(cursor.visited_bytes)
                > MAX_ACTIVATION_NAME_BYTES as u64
            || (cursor.levels == 0 && (cursor.snapshot_count != 0 || cursor.visited_count != 0))
            || (!matches!(owner, ForInOwner::Active)
                && (cursor.levels == 0
                    || cursor.next == 0
                    || cursor.visited_count == 0
                    || (cursor.levels == 1 && cursor.visited_count > cursor.next)))
        {
            return Err(corrupt("invalid for-in cursor dimensions"));
        }
        Ok((cursor, owner))
    }

    pub(super) fn snapshot_key(&self, index: u32) -> PointKey {
        let mut key = execution_key(SNAPSHOT, self.id, &self.levels.to_be_bytes());
        key.key.extend(index.to_be_bytes());
        key
    }

    pub(super) fn visit_key(&self, index: u32) -> PointKey {
        execution_key(VISIT, self.id, &index.to_be_bytes())
    }

    pub(super) fn seen_key(&self, name: &[u8]) -> PointKey {
        execution_key(SEEN, self.id, name)
    }
}

fn check_object_value(object: &Value, profile: ScriptProfile) -> Result<(), StoreError> {
    match object {
        Value::Object(_) | Value::Native(Native::ByteOut { .. }) => Ok(()),
        Value::Native(native)
            if native
                .intrinsic_identity()
                .and_then(|id| profile.manifest().object(id))
                .is_some() =>
        {
            Ok(())
        }
        _ => Err(corrupt("invalid for-in cursor object")),
    }
}

fn legal_name_total(count: u32, bytes: usize) -> bool {
    let count = count as usize;
    count <= MAX_KEYS as usize
        && bytes >= count
        && bytes as u64 <= count as u64 * MAX_NAME_BYTES as u64
        && (bytes - count).is_multiple_of(2)
}

pub(super) fn legal_name(record: &[u8]) -> Result<usize, StoreError> {
    match record {
        [5, units @ ..] if record.len() <= MAX_NAME_BYTES && units.len() % 2 == 0 => {
            Ok(units.len() / 2)
        }
        _ => Err(corrupt("invalid for-in name record")),
    }
}

pub(crate) fn name_units(record: &[u8]) -> impl Iterator<Item = u16> + '_ {
    record[1..]
        .chunks_exact(2)
        .map(|unit| u16::from_be_bytes([unit[0], unit[1]]))
}

fn charge_units<E>(
    units: usize,
    charge: &mut (impl FnMut(u64) -> Result<(), E> + ?Sized),
) -> Result<(), E> {
    let surcharge = units.div_ceil(64);
    if surcharge != 0 {
        charge(surcharge as u64)?;
    }
    Ok(())
}

fn check_growth<E: From<EnumerationLimit>>(bytes: usize) -> Result<(), E> {
    if bytes > MAX_ACTIVATION_NAME_BYTES {
        return Err(EnumerationLimit("for-in-name-bytes").into());
    }
    Ok(())
}

pub(super) fn execution_key(prefix: &[u8], id: u64, suffix: &[u8]) -> PointKey {
    PointKey {
        space: Space::Execution,
        key: [prefix, &id.to_be_bytes(), suffix].concat(),
    }
}

pub(super) fn allocation_key() -> PointKey {
    PointKey {
        space: Space::Allocation,
        key: ALLOCATION.to_vec(),
    }
}

impl<G: StoreGroup> Heap<'_, G> {
    pub(crate) fn for_in_acquire(
        &mut self,
        acquire_offset: u32,
        object: Value,
    ) -> Result<ForInCursor, ForInError> {
        self.check_for_in_object(&object)?;
        let key = allocation_key();
        let last = self
            .group
            .read_bounded(&key, 8)?
            .as_deref()
            .map(u64_record)
            .transpose()?;
        if last == Some(0) {
            return Err(corrupt("zero allocated for-in identity").into());
        }
        let id = last
            .unwrap_or(0)
            .checked_add(1)
            .ok_or(ForInError::Limit(EnumerationLimit("for-in-identities")))?;
        let cursor = ForInCursor {
            id,
            acquire_offset,
            object,
            levels: 0,
            snapshot_count: 0,
            next: 0,
            snapshot_bytes: 0,
            visited_count: 0,
            visited_bytes: 0,
        };
        self.stage(&[
            Change::Put(key, id.to_be_bytes().to_vec()),
            cursor.owner_change(ForInOwner::Active),
        ])?;
        Ok(cursor)
    }

    #[cfg(test)]
    pub(crate) fn for_in_read_suspended(
        &mut self,
        frame: ContinuationId,
        slot: u32,
        acquire: u32,
        id: u64,
    ) -> Result<ForInCursor, StoreError> {
        self.for_in_read_owned(ForInOwner::Suspended(frame, slot), acquire, id)
    }

    pub(crate) fn for_in_read_owned(
        &mut self,
        expected_owner: ForInOwner,
        acquire: u32,
        id: u64,
    ) -> Result<ForInCursor, StoreError> {
        let record = self
            .group
            .read_bounded(&execution_key(CURSOR, id, &[]), MAX_CURSOR_BYTES)?
            .ok_or_else(|| corrupt("missing suspended for-in cursor"))?;
        let (cursor, owner) = ForInCursor::decode(id, &record, self.script_profile())?;
        if owner != expected_owner || cursor.acquire_offset != acquire {
            return Err(corrupt("for-in cursor owner or acquisition mismatch"));
        }
        self.check_for_in_object(&cursor.object)?;
        Ok(cursor)
    }

    fn check_for_in_object(&mut self, object: &Value) -> Result<(), StoreError> {
        check_object_value(object, self.script_profile())?;
        match object {
            Value::Object(id) => {
                self.object(*id)?;
            }
            Value::Native(Native::ByteOut { identity, tag }) => {
                self.promise_endowment_home(*identity, *tag)?;
            }
            _ => {}
        }
        Ok(())
    }
    pub(crate) fn for_in_snapshot<E: From<StoreError> + From<EnumerationLimit>>(
        &mut self,
        cursor: &mut ForInCursor,
        other_bytes: usize,
        mut charge: impl FnMut(u64) -> Result<(), E>,
        integer_index: impl Fn(&[u16]) -> Option<Option<u32>>,
    ) -> Result<(), E> {
        self.for_in_start_snapshot(cursor, &mut charge)?;
        let mut indices = Vec::new();
        let mut strings = Vec::new();
        let mut bytes = 0;
        let base = other_bytes + cursor.name_bytes();
        let mut retain = |ordinal: u64,
                          name: Vec<u16>,
                          charge: &mut dyn FnMut(u64) -> Result<(), E>|
         -> Result<(), E> {
            let units = name.len();
            if units > MAX_STRING_UNITS {
                return Err(corrupt("oversized own key name").into());
            }
            let updated = bytes + 1 + 2 * units;
            check_growth::<E>(base + updated)?;
            charge_units(units, charge)?;
            bytes = updated;
            if let Some(index) = array_index(&name) {
                indices.push((index, name));
            } else {
                strings.push((ordinal, name));
            }
            Ok(())
        };

        match cursor.object {
            Value::Object(id) => {
                let object = self.object(id)?;
                let (indexed, length, typed) = match object {
                    Object::Array(_) => (0, true, false),
                    Object::String(length) => (length, true, false),
                    Object::Uint8Array(_) => (self.uint8_length(id)?, false, true),
                    _ => (0, false, false),
                };
                let virtual_count = u64::from(indexed) + u64::from(length);
                if virtual_count > u64::from(MAX_KEYS) {
                    return Err(EnumerationLimit("own-properties").into());
                }
                if !self.scan_stored_own_keys(
                    id,
                    MAX_KEYS as usize - virtual_count as usize,
                    &mut charge,
                    |ordinal, key, charge| {
                        if let OwnKey::String(name) = key {
                            if typed && integer_index(&name).is_some() {
                                return Ok(());
                            }
                            if (length && is_length(&name))
                                || (matches!(object, Object::String(_))
                                    && string_index(&name, indexed).is_some())
                            {
                                return Err(
                                    corrupt("stored own key collides with a virtual key").into()
                                );
                            }
                            retain(ordinal + 1, name, charge)?;
                        }
                        Ok(())
                    },
                )? {
                    return Err(EnumerationLimit("own-properties").into());
                }
                for index in 0..indexed {
                    charge(1)?;
                    retain(0, index.to_string().encode_utf16().collect(), &mut charge)?;
                }
                if length {
                    charge(1)?;
                    retain(0, "length".encode_utf16().collect(), &mut charge)?;
                }
            }
            Value::Native(native) => {
                if let Some(id) = native.intrinsic_identity() {
                    let shape = self
                        .script_profile()
                        .manifest()
                        .object(id)
                        .ok_or_else(|| corrupt("missing for-in intrinsic shape"))?;
                    if shape.own_keys().size_hint().0 > MAX_KEYS as usize {
                        return Err(EnumerationLimit("own-properties").into());
                    }
                    for (ordinal, (key, _)) in shape.own_keys().enumerate() {
                        charge(1)?;
                        if let Key::String(name) = key {
                            retain(ordinal as u64, name.encode_utf16().collect(), &mut charge)?;
                        }
                    }
                }
            }
            _ => return Err(corrupt("invalid for-in snapshot object").into()),
        }

        indices.sort_unstable_by_key(|(index, _)| *index);
        strings.sort_unstable_by_key(|(ordinal, _)| *ordinal);
        let count = indices.len() + strings.len();
        let ordered = indices
            .into_iter()
            .map(|(_, name)| name)
            .chain(strings.into_iter().map(|(_, name)| name));
        self.for_in_write_snapshot(cursor, count, bytes, ordered)
    }

    pub(crate) fn for_in_start_snapshot<E: From<StoreError> + From<EnumerationLimit>>(
        &self,
        cursor: &ForInCursor,
        mut charge: impl FnMut(u64) -> Result<(), E>,
    ) -> Result<(), E> {
        if cursor.has_snapshot() {
            return Err(corrupt("for-in snapshot already exists").into());
        }
        if cursor.levels == MAX_LEVELS {
            return Err(EnumerationLimit("prototype-depth").into());
        }
        charge(1)
    }

    pub(crate) fn for_in_guest_snapshot<E: From<StoreError> + From<EnumerationLimit>>(
        &mut self,
        cursor: &mut ForInCursor,
        other_bytes: usize,
        count: usize,
        names: impl Iterator<Item = Vec<u16>>,
        mut charge: impl FnMut(u64) -> Result<(), E>,
    ) -> Result<(), E> {
        if count > MAX_KEYS as usize {
            return Err(EnumerationLimit("own-properties").into());
        }
        let base = other_bytes + cursor.name_bytes();
        let mut bytes = 0;
        cursor.levels += 1;
        for (index, name) in names.enumerate() {
            let units = name.len();
            if units > MAX_STRING_UNITS {
                return Err(corrupt("oversized own key name").into());
            }
            bytes += 1 + 2 * units;
            check_growth::<E>(base + bytes)?;
            charge(1)?;
            charge_units(units, &mut charge)?;
            self.for_in_write_snapshot_name(cursor, index, name)?;
            cursor.snapshot_count += 1;
        }
        cursor.snapshot_bytes = bytes as u32;
        self.stage(&[cursor.owner_change(ForInOwner::Active)])?;
        Ok(())
    }

    fn for_in_write_snapshot<E: From<StoreError>>(
        &mut self,
        cursor: &mut ForInCursor,
        count: usize,
        bytes: usize,
        names: impl Iterator<Item = Vec<u16>>,
    ) -> Result<(), E> {
        cursor.levels += 1;
        cursor.snapshot_count = count as u32;
        cursor.snapshot_bytes = bytes as u32;
        for (index, name) in names.enumerate() {
            self.for_in_write_snapshot_name(cursor, index, name)?;
        }
        self.stage(&[cursor.owner_change(ForInOwner::Active)])?;
        Ok(())
    }

    fn for_in_write_snapshot_name(
        &mut self,
        cursor: &ForInCursor,
        index: usize,
        name: Vec<u16>,
    ) -> Result<(), StoreError> {
        self.stage(&[Change::Put(
            cursor.snapshot_key(index as u32),
            encode_value(&Value::String(name)),
        )])
    }

    pub(crate) fn for_in_candidate<E: From<StoreError> + From<EnumerationLimit>>(
        &mut self,
        cursor: &mut ForInCursor,
        other_bytes: usize,
        charge: impl FnMut(u64) -> Result<(), E>,
        integer_index: impl Fn(&[u16]) -> Option<Option<u32>>,
    ) -> Result<ForInCandidate, E> {
        match self.for_in_probe(cursor, charge)? {
            ForInProbe::Unseen(name) => {
                let units: Vec<_> = name_units(&name).collect();
                let enumerable =
                    self.own_string_enumerable(&cursor.object, &units, integer_index)?;
                self.for_in_finish_candidate(cursor, other_bytes, name, units, enumerable)
            }
            ForInProbe::Skip => Ok(ForInCandidate::Skip),
            ForInProbe::Exhausted => Ok(ForInCandidate::Exhausted),
        }
    }

    pub(crate) fn for_in_probe<E: From<StoreError>>(
        &mut self,
        cursor: &mut ForInCursor,
        mut charge: impl FnMut(u64) -> Result<(), E>,
    ) -> Result<ForInProbe, E> {
        if cursor.next == cursor.snapshot_count {
            return Ok(ForInProbe::Exhausted);
        }
        charge(1)?;
        let name = self.read_for_in_name(
            cursor.snapshot_key(cursor.next),
            cursor.snapshot_count,
            cursor.snapshot_bytes,
        )?;
        charge_units(legal_name(&name)?, &mut charge)?;
        if let Some(index) = self.group.read_bounded(&cursor.seen_key(&name), 4)? {
            let index = u32_record(&index)?;
            if index >= cursor.visited_count
                || self.read_for_in_name(
                    cursor.visit_key(index),
                    cursor.visited_count,
                    cursor.visited_bytes,
                )? != name
            {
                return Err(corrupt("inconsistent for-in membership").into());
            }
            cursor.next += 1;
            self.stage(&[cursor.owner_change(ForInOwner::Active)])?;
            Ok(ForInProbe::Skip)
        } else {
            charge(1)?;
            Ok(ForInProbe::Unseen(name))
        }
    }

    pub(crate) fn for_in_finish_candidate<E: From<StoreError> + From<EnumerationLimit>>(
        &mut self,
        cursor: &mut ForInCursor,
        other_bytes: usize,
        name: Vec<u8>,
        units: Vec<u16>,
        enumerable: Option<bool>,
    ) -> Result<ForInCandidate, E> {
        let mut changes = Vec::with_capacity(3);
        let result = if let Some(enumerable) = enumerable {
            if cursor.visited_count == MAX_KEYS {
                return Err(EnumerationLimit("for-in-visited-names").into());
            }
            check_growth::<E>(other_bytes + cursor.name_bytes() + name.len())?;
            cursor.visited_bytes += name.len() as u32;
            changes.extend([
                Change::Put(
                    cursor.seen_key(&name),
                    cursor.visited_count.to_be_bytes().to_vec(),
                ),
                Change::Put(cursor.visit_key(cursor.visited_count), name),
            ]);
            cursor.visited_count += 1;
            if enumerable {
                ForInCandidate::Yield(units)
            } else {
                ForInCandidate::Skip
            }
        } else {
            ForInCandidate::Skip
        };
        cursor.next += 1;
        changes.push(cursor.owner_change(ForInOwner::Active));
        self.stage(&changes)?;
        Ok(result)
    }

    pub(crate) fn own_string_enumerable(
        &mut self,
        object: &Value,
        name: &[u16],
        integer_index: impl Fn(&[u16]) -> Option<Option<u32>>,
    ) -> Result<Option<bool>, StoreError> {
        Ok(self.probe_own_string(object, name, integer_index)?.0)
    }

    // Integer-indexed misses terminate HasProperty at this prototype level.
    pub(crate) fn probe_own_string(
        &mut self,
        object: &Value,
        name: &[u16],
        integer_index: impl Fn(&[u16]) -> Option<Option<u32>>,
    ) -> Result<(Option<bool>, bool), StoreError> {
        match *object {
            Value::Object(id) => {
                match self.object(id)? {
                    Object::Array(_) | Object::String(_) if is_length(name) => {
                        return Ok((Some(false), false));
                    }
                    Object::String(length) if string_index(name, length).is_some() => {
                        return Ok((Some(true), false));
                    }
                    Object::Uint8Array(_) => {
                        if let Some(index) = integer_index(name) {
                            let length = self.uint8_length(id)?;
                            return Ok((index.filter(|index| *index < length).map(|_| true), true));
                        }
                    }
                    _ => {}
                }
                Ok((self.stored_own_enumerable(id, name)?, false))
            }
            Value::Native(native) => Ok((
                native.intrinsic_identity().and_then(|id| {
                    self.script_profile()
                        .manifest()
                        .own_string(id, name)
                        .map(|own| own.enumerable)
                }),
                false,
            )),
            _ => Err(corrupt("invalid for-in descriptor object")),
        }
    }

    fn read_for_in_name(
        &mut self,
        key: PointKey,
        count: u32,
        claimed_bytes: u32,
    ) -> Result<Vec<u8>, StoreError> {
        let name = self
            .group
            .read_bounded(&key, MAX_NAME_BYTES)?
            .ok_or_else(|| corrupt("missing for-in name point"))?;
        legal_name(&name)?;
        if count == 0
            || (claimed_bytes as usize)
                .checked_sub(name.len())
                .is_none_or(|rest| !legal_name_total(count - 1, rest))
        {
            return Err(corrupt("for-in name contradicts cursor dimensions"));
        }
        Ok(name)
    }

    pub(crate) fn for_in_leave_level<E: From<StoreError>>(
        &mut self,
        cursor: &mut ForInCursor,
        mut charge: impl FnMut(u64) -> Result<(), E>,
    ) -> Result<(), E> {
        if cursor.next != cursor.snapshot_count {
            return Err(corrupt("for-in snapshot has unexamined candidates").into());
        }
        self.delete_for_in_snapshot(cursor, &mut charge)?;
        cursor.snapshot_count = 0;
        cursor.snapshot_bytes = 0;
        cursor.next = 0;
        self.stage(&[cursor.owner_change(ForInOwner::Active)])?;
        Ok(())
    }

    fn delete_for_in_snapshot<E: From<StoreError>>(
        &mut self,
        cursor: &ForInCursor,
        charge: &mut impl FnMut(u64) -> Result<(), E>,
    ) -> Result<(), E> {
        for index in 0..cursor.snapshot_count {
            charge(1)?;
            self.stage(&[Change::Delete(cursor.snapshot_key(index))])?;
        }
        Ok(())
    }

    pub(crate) fn for_in_retire<E: From<StoreError>>(
        &mut self,
        cursor: &ForInCursor,
        mut charge: impl FnMut(u64) -> Result<(), E>,
    ) -> Result<(), E> {
        self.delete_for_in_snapshot(cursor, &mut charge)?;
        let mut total = 0;
        for index in 0..cursor.visited_count {
            charge(1)?;
            let dense = cursor.visit_key(index);
            let name =
                self.read_for_in_name(dense.clone(), cursor.visited_count, cursor.visited_bytes)?;
            charge_units(legal_name(&name)?, &mut charge)?;
            total += name.len();
            if total > cursor.visited_bytes as usize {
                return Err(corrupt("inconsistent retired for-in name bytes").into());
            }
            let seen = cursor.seen_key(&name);
            if self
                .group
                .read_bounded(&seen, 4)?
                .as_deref()
                .map(u32_record)
                .transpose()?
                != Some(index)
            {
                return Err(corrupt("inconsistent retired for-in membership").into());
            }
            self.stage(&[Change::Delete(dense), Change::Delete(seen)])?;
        }
        if total != cursor.visited_bytes as usize {
            return Err(corrupt("inconsistent retired for-in name bytes").into());
        }
        self.stage(&[Change::Delete(execution_key(CURSOR, cursor.id, &[]))])?;
        Ok(())
    }
}

/// Validate private enumeration links and all their points only on explicit logical import.
#[cfg(feature = "checkpoint-transfer")]
pub(crate) fn validate_transfer(
    points: &std::collections::BTreeMap<PointKey, Vec<u8>>,
    profile: ScriptProfile,
) -> Result<(), StoreError> {
    use std::collections::{BTreeMap, BTreeSet};

    use super::{
        async_generators::{key as async_generator_key, FrameHeader as AsyncGeneratorFrameHeader},
        class_transfer::ASYNC_GENERATOR_FRAME,
        continuation::{
            async_close_key, async_frame_site, for_in_key, GeneratorHeader, SuspendedForIn,
            SuspendedHeader, SuspensionId, ASYNC_CLOSE_BIT,
        },
    };
    use crate::{
        compiler::{AsyncGeneratorMode, LoopKind, Phase, ScriptProgram},
        program_wire::load_for_profile,
    };

    const FRAME: &[u8] = b"script-async-frame/";
    const GENERATOR_FRAME: &[u8] = b"script-generator-frame/";
    const ROOT: &[u8] = b"script-async/";
    const SLOT: &[u8] = b"script-async-for-in/";
    const ASYNC_GENERATOR_SLOT: &[u8] = b"script-async-generator-for-in/";
    const FAMILIES: [&[u8]; 7] = [
        CURSOR,
        SNAPSHOT,
        SEEN,
        VISIT,
        SLOT,
        b"script-generator-for-in/",
        ASYNC_GENERATOR_SLOT,
    ];

    super::property::validate_enumerable_transfer(points, profile)?;

    let mut expressions = super::expression_transfer::ExpressionTransfer::new(points, profile)?;
    let enabled = profile.has_for_in();
    let last = points
        .get(&allocation_key())
        .map(|record| {
            let last = u64_record(record)?;
            if !enabled || last == 0 {
                return Err(corrupt("invalid for-in allocation watermark in transfer"));
            }
            Ok(last)
        })
        .transpose()?
        .unwrap_or(0);

    let mut programs = BTreeMap::<[u8; 32], ScriptProgram>::new();
    let mut linked = BTreeSet::new();
    let mut private_points = 0;
    let mut validated_points = 0;
    for (key, record) in points {
        if FAMILIES.iter().any(|prefix| key.key.starts_with(prefix)) {
            if !enabled
                || key.space != Space::Execution
                || key.key.starts_with(ASYNC_GENERATOR_SLOT) && !profile.supports_async_generators()
            {
                return Err(corrupt("unavailable for-in point in transfer"));
            }
            private_points += 1;
        }
        if key.space != Space::Execution {
            continue;
        }
        let (owner, generator, async_header, async_generator_mode) =
            if let Some(id) = key.key.strip_prefix(ASYNC_GENERATOR_FRAME) {
                let id = u64_record(id)?;
                if !profile.supports_async_generators() || id == 0 {
                    return Err(corrupt("unavailable async generator frame in transfer"));
                }
                let frame = AsyncGeneratorFrameHeader::decode(record)?;
                (
                    SuspensionId::AsyncGenerator(ContinuationId(id)),
                    Some(frame.layout),
                    None,
                    Some(frame.mode),
                )
            } else if let Some(id) = key.key.strip_prefix(GENERATOR_FRAME) {
                if !profile.supports_generators() {
                    return Err(corrupt("unavailable generator frame in transfer"));
                }
                (
                    SuspensionId::Generator(super::ObjectId::read(id)?),
                    Some(GeneratorHeader::decode(
                        record,
                        profile.supports_base_classes(),
                    )?),
                    None,
                    None,
                )
            } else if let Some(frame_key) = key.key.strip_prefix(FRAME) {
                if record.len() == 129 && !profile.has_object_rest_spread() {
                    return Err(corrupt("literal frame requires checkpoint format 15"));
                }
                if record.len() == 125 && !profile.has_spread() {
                    return Err(corrupt("spread frame requires checkpoint format 14"));
                }
                if !enabled && record.len() != 121 {
                    continue;
                }
                if !enabled {
                    return Err(corrupt("for-in frame requires checkpoint format 11"));
                }
                let frame = u64_record(frame_key)?;
                if frame == 0 {
                    return Err(corrupt("zero for-in frame identity in transfer"));
                }
                (
                    SuspensionId::Async(ContinuationId(frame)),
                    None,
                    Some(SuspendedHeader::decode(
                        record,
                        profile.supports_base_classes(),
                    )?),
                    None,
                )
            } else {
                continue;
            };
        let (artifact, function, offset) = match (generator, async_header) {
            (Some(frame), _) => (frame.artifact, frame.function, frame.offset),
            (_, Some(frame)) => (frame.artifact, frame.function, frame.await_offset),
            _ => unreachable!("transfer frame must have one header"),
        };
        let program = match programs.entry(artifact) {
            std::collections::btree_map::Entry::Occupied(entry) => entry.into_mut(),
            std::collections::btree_map::Entry::Vacant(entry) => {
                let key = PointKey {
                    space: Space::Code,
                    key: artifact.to_vec(),
                };
                let bytes = points
                    .get(&key)
                    .ok_or_else(|| corrupt("missing suspended frame artifact in transfer"))?;
                let program = load_for_profile(bytes, profile)
                    .map_err(|_| corrupt("invalid suspended frame artifact in transfer"))?;
                if program.identity() != Some(artifact) {
                    return Err(corrupt("incompatible suspended frame artifact in transfer"));
                }
                entry.insert(program)
            }
        };
        let function = function as usize;
        let site = match owner {
            SuspensionId::Generator(_) => program.generator_site_at_offset(function, offset),
            SuspensionId::Async(id) => {
                let close = points.get(&async_close_key(id)).map(Vec::as_slice);
                Some(async_frame_site(program, profile, function, offset, close)?.0)
            }
            SuspensionId::AsyncGenerator(id) => {
                let mode = async_generator_mode.expect("async generator transfer mode");
                let close = points
                    .get(&async_generator_key(b"-close/", id.0, &[]))
                    .map(Vec::as_slice);
                if offset & ASYNC_CLOSE_BIT != 0
                    || close.is_some() != (mode == AsyncGeneratorMode::LoopClose)
                    || !function
                        .checked_sub(1)
                        .and_then(|i| program.functions().get(i))
                        .is_some_and(|entry| entry.is_async && entry.is_generator)
                {
                    return Err(corrupt(
                        "invalid async generator transfer mode or Code role",
                    ));
                }
                if mode == AsyncGeneratorMode::LoopClose {
                    Some(
                        async_frame_site(
                            program,
                            profile,
                            function,
                            offset | ASYNC_CLOSE_BIT,
                            close,
                        )?
                        .0,
                    )
                } else {
                    program.async_generator_site_at_offset(function, offset, mode)
                }
            }
        }
        .ok_or_else(|| corrupt("missing verified suspension site in transfer"))?;
        let header = match (generator, async_header) {
            (Some(frame), _) => frame.layout(site.operand_count, site.saved_completion_count)?,
            (_, Some(frame)) => frame.into(),
            _ => unreachable!("transfer frame must have one header"),
        };
        expressions.validate_frame(owner, &header, async_header.as_ref(), &site)?;
        let layouts: Vec<_> = site
            .active_loops
            .iter()
            .filter(|layout| layout.kind == LoopKind::ForIn)
            .collect();
        let pending = site
            .active_regions
            .iter()
            .filter(|region| region.phase == Phase::Finally)
            .count();
        if layouts.len() != header.for_in_count as usize
            || site.active_loops.len() - layouts.len() != header.loop_count as usize
            || site.active_patterns.len() != header.pattern_count as usize
            || site.binding_references.len() != header.reference_count as usize
            || header.pending_count != Some(pending as u32)
            || site.operand_count != header.operand_count as usize
            || site.saved_completion_count != header.saved_completion_count as usize
        {
            return Err(corrupt("invalid for-in frame layout in transfer"));
        }
        if layouts.is_empty() {
            continue;
        }
        if let SuspensionId::Async(frame) = owner {
            let root = PointKey {
                space: Space::Root,
                key: [ROOT, &frame.0.to_be_bytes()].concat(),
            };
            if points.get(&root).map(Vec::as_slice) != Some(&[1]) {
                return Err(corrupt("missing for-in frame root in transfer"));
            }
        }
        let mut total_bytes = 0;
        for (slot, layout) in (0..).zip(layouts) {
            let record = points
                .get(&for_in_key(owner, slot))
                .ok_or_else(|| corrupt("missing for-in frame slot in transfer"))?;
            let link = SuspendedForIn::decode(record)?;
            let id = link.enumeration;
            if id > last || !linked.insert(id) || link.acquire_offset != layout.byte_offset {
                return Err(corrupt("invalid for-in slot link in transfer"));
            }
            let record = points
                .get(&execution_key(CURSOR, id, &[]))
                .ok_or_else(|| corrupt("missing for-in cursor in transfer"))?;
            let (cursor, actual_owner) = ForInCursor::decode(id, record, profile)?;
            let expected_owner = match owner {
                SuspensionId::Async(frame) => ForInOwner::Suspended(frame, slot),
                SuspensionId::Generator(generator) => ForInOwner::Generator(generator, slot),
                SuspensionId::AsyncGenerator(id) => ForInOwner::AsyncGenerator(id, slot),
            };
            if actual_owner != expected_owner || cursor.acquire_offset != link.acquire_offset {
                return Err(corrupt("inconsistent for-in cursor owner in transfer"));
            }
            total_bytes += cursor.name_bytes();
            if total_bytes > MAX_ACTIVATION_NAME_BYTES {
                return Err(corrupt("invalid for-in activation bytes in transfer"));
            }
            validate_transfer_object(points, &cursor.object, profile)?;
            validate_transfer_names(points, &cursor)?;
            // Slot, cursor, snapshot names, visited names and each reverse index.
            validated_points +=
                2 + cursor.snapshot_count as usize + 2 * cursor.visited_count as usize;
        }
    }
    if private_points != validated_points {
        return Err(corrupt("orphaned for-in records in transfer"));
    }
    expressions.finish()
}

#[cfg(any(feature = "checkpoint-transfer", test))]
pub(super) fn validate_transfer_object(
    points: &std::collections::BTreeMap<PointKey, Vec<u8>>,
    object: &Value,
    profile: ScriptProfile,
) -> Result<(), StoreError> {
    use super::{compartment_key, object_key, promise::endowment_home_key, ObjectId};

    super::symbol::validate_value_reference(points, object)?;
    let metadata = |id| points.get(&object_key(id, 1)).map(Vec::as_slice);
    match *object {
        Value::Object(id) => {
            let data = metadata(id)
                .filter(|record| record.len() <= super::transfer_header_bound(profile))
                .ok_or_else(|| corrupt("missing or oversized object reference in transfer"))?;
            Object::decode(data, true, profile)?;
        }
        Value::Native(Native::ByteOut { identity, tag }) => {
            if metadata(identity) != Some(&[4]) {
                return Err(corrupt("invalid endowment identity in transfer"));
            }
            let home = points
                .get(&endowment_home_key(identity, tag))
                .ok_or_else(|| corrupt("missing endowment authority in transfer"))?;
            let global = points
                .get(&compartment_key(u64_record(home)?))
                .ok_or_else(|| corrupt("missing endowment compartment in transfer"))?;
            if metadata(ObjectId::read(global)?) != Some(&[1]) {
                return Err(corrupt("invalid endowment compartment in transfer"));
            }
        }
        _ => {}
    }
    Ok(())
}

#[cfg(feature = "checkpoint-transfer")]
fn validate_transfer_names(
    points: &std::collections::BTreeMap<PointKey, Vec<u8>>,
    cursor: &ForInCursor,
) -> Result<(), StoreError> {
    use std::collections::BTreeSet;

    for (visited, count, claimed_bytes) in [
        (false, cursor.snapshot_count, cursor.snapshot_bytes),
        (true, cursor.visited_count, cursor.visited_bytes),
    ] {
        let mut names = BTreeSet::new();
        let mut bytes = 0;
        for index in 0..count {
            let key = if visited {
                cursor.visit_key(index)
            } else {
                cursor.snapshot_key(index)
            };
            let name = points
                .get(&key)
                .ok_or_else(|| corrupt("missing for-in name in transfer"))?;
            legal_name(name)?;
            bytes += name.len();
            if bytes > claimed_bytes as usize || !names.insert(name.as_slice()) {
                return Err(corrupt("invalid for-in name list in transfer"));
            }
            if visited {
                let membership = points
                    .get(&cursor.seen_key(name))
                    .ok_or_else(|| corrupt("missing for-in name membership in transfer"))?;
                if u32_record(membership)? != index {
                    return Err(corrupt("inconsistent for-in name membership in transfer"));
                }
            }
        }
        if bytes != claimed_bytes as usize {
            return Err(corrupt("invalid for-in name total in transfer"));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        heap::ObjectKind,
        store::{MemoryStore, Store},
    };

    impl From<EnumerationLimit> for ForInError {
        fn from(error: EnumerationLimit) -> Self {
            Self::Limit(error)
        }
    }

    fn key(name: &str) -> Vec<u16> {
        name.encode_utf16().collect()
    }

    fn index(name: &[u16]) -> Option<Option<u32>> {
        array_index(name).map(Some)
    }

    #[test]
    fn snapshot_order_is_fixed_and_visited_uses_the_live_descriptor() {
        let store = MemoryStore::new();
        let mut group = store.begin(None).unwrap();
        group.enable_for_in_format().unwrap();
        group.begin_delivery().unwrap();
        let mut heap = Heap::new(&mut group);
        let object = heap.allocate(ObjectKind::Array).unwrap();
        for name in ["z", "12", "2", "gone"] {
            heap.set_property(object, &key(name), &Value::Undefined)
                .unwrap();
        }
        heap.define_symbol_data_property(
            object,
            ScriptProfile::ForIn.manifest().symbol("species").unwrap(),
            &Value::Null,
            true,
            true,
            true,
        )
        .unwrap();
        let mut cursor = heap.for_in_acquire(15, Value::Object(object)).unwrap();
        let mut snapshot_debit = 0;
        heap.for_in_snapshot(
            &mut cursor,
            0,
            |work| {
                snapshot_debit += work;
                Ok::<_, ForInError>(())
            },
            index,
        )
        .unwrap();
        assert_eq!(snapshot_debit, 1 + 6 + 5);

        let step = |heap: &mut Heap<'_, _>, cursor: &mut ForInCursor| {
            heap.for_in_candidate(cursor, 0, |_| Ok::<_, ForInError>(()), index)
                .unwrap()
        };
        assert!(
            matches!(step(&mut heap, &mut cursor), ForInCandidate::Yield(name) if name == key("2"))
        );

        let frame = ContinuationId(123);
        heap.stage(&[cursor.owner_change(ForInOwner::Suspended(frame, 0))])
            .unwrap();
        assert!(heap.for_in_read_suspended(frame, 1, 15, cursor.id).is_err());
        let mut cursor = heap.for_in_read_suspended(frame, 0, 15, cursor.id).unwrap();
        heap.stage(&[cursor.owner_change(ForInOwner::Active)])
            .unwrap();

        heap.define_data_property(object, &key("12"), &Value::Null, true, false, true)
            .unwrap();
        assert!(heap.delete_property(object, &key("gone")).unwrap());
        heap.set_property(object, &key("added"), &Value::Null)
            .unwrap();
        assert!(matches!(step(&mut heap, &mut cursor), ForInCandidate::Skip));
        assert!(matches!(step(&mut heap, &mut cursor), ForInCandidate::Skip));
        assert!(
            matches!(step(&mut heap, &mut cursor), ForInCandidate::Yield(name) if name == key("z"))
        );
        assert!(matches!(step(&mut heap, &mut cursor), ForInCandidate::Skip));
        assert!(matches!(
            step(&mut heap, &mut cursor),
            ForInCandidate::Exhausted
        ));
        assert_eq!(cursor.visited_count, 4);
        assert!(heap
            .read(cursor.seen_key(&encode_value(&Value::from("gone"))))
            .unwrap()
            .is_none());

        let mut cleanup_debit = 0;
        heap.for_in_retire(&cursor, |work| {
            cleanup_debit += work;
            Ok::<_, ForInError>(())
        })
        .unwrap();
        assert_eq!(cleanup_debit, 5 + 8);
        assert!(heap.read(cursor.snapshot_key(0)).unwrap().is_none());
        assert!(heap.read(cursor.visit_key(0)).unwrap().is_none());
        assert!(heap
            .read(cursor.seen_key(&encode_value(&Value::from("2"))))
            .unwrap()
            .is_none());
        assert!(heap
            .read(execution_key(CURSOR, cursor.id, &[]))
            .unwrap()
            .is_none());
        assert_eq!(
            heap.for_in_acquire(15, Value::Object(object)).unwrap().id,
            cursor.id + 1
        );
    }

    #[test]
    fn candidate_reads_only_the_one_byte_projection_for_data_and_accessors() {
        use crate::heap::{property_key, test_trace::Traced};

        let store = MemoryStore::new();
        let mut group = store.begin(None).unwrap();
        group.enable_for_in_format().unwrap();
        group.begin_delivery().unwrap();
        let mut trace = Traced::new(group);
        let name = key("candidate");
        let mut reference = None;
        for descriptor in [
            Some(Value::Undefined),
            Some(Value::String(vec![0xd800; MAX_STRING_UNITS])),
            None,
        ] {
            let mut heap = Heap::new(&mut trace);
            let object = heap.allocate(ObjectKind::Ordinary).unwrap();
            if let Some(value) = descriptor {
                heap.set_property(object, &name, &value).unwrap();
            } else {
                assert!(heap
                    .define_accessor(
                        object,
                        &name,
                        Some(Value::Native(Native::ObjectToString)),
                        None,
                        true,
                        true,
                    )
                    .unwrap());
            }
            let mut cursor = heap.for_in_acquire(0, Value::Object(object)).unwrap();
            heap.for_in_snapshot(&mut cursor, 0, |_| Ok::<_, ForInError>(()), index)
                .unwrap();
            trace.reset();

            let mut debit = 0;
            let result = Heap::new(&mut trace)
                .for_in_candidate(
                    &mut cursor,
                    0,
                    |work| {
                        debit += work;
                        Ok::<_, ForInError>(())
                    },
                    index,
                )
                .unwrap();
            assert!(matches!(result, ForInCandidate::Yield(ref actual) if *actual == name));
            let payload = property_key(object, &name);
            let mut flag = payload.clone();
            flag.key[0] = 22;
            assert!(!trace.reads.iter().any(|(key, _)| *key == payload));
            assert_eq!(
                trace
                    .reads
                    .iter()
                    .filter(|(key, _)| *key == flag)
                    .collect::<Vec<_>>(),
                vec![&(flag, 1)],
            );

            let cost = (
                debit,
                trace
                    .reads
                    .iter()
                    .map(|(_, bound)| *bound)
                    .collect::<Vec<_>>(),
            );
            if let Some(reference) = &reference {
                assert_eq!(&cost, reference);
            } else {
                reference = Some(cost);
            }
        }
    }

    #[test]
    fn cursor_rejects_name_totals_that_wrap_a_32_bit_sum() {
        let cursor = ForInCursor {
            id: 1,
            acquire_offset: 0,
            object: Value::Native(Native::Map),
            levels: 2,
            snapshot_count: 16_384,
            next: 1,
            snapshot_bytes: 1 << 31,
            visited_count: 16_384,
            visited_bytes: 1 << 31,
        };
        assert!(legal_name_total(
            cursor.snapshot_count,
            cursor.snapshot_bytes as usize
        ));
        assert!(legal_name_total(
            cursor.visited_count,
            cursor.visited_bytes as usize
        ));
        let Change::Put(_, record) =
            cursor.owner_change(ForInOwner::Suspended(ContinuationId(1), 0))
        else {
            unreachable!("cursor serialization puts the point");
        };
        assert!(ForInCursor::decode(1, &record, ScriptProfile::ForIn).is_err());
    }

    #[test]
    fn virtual_string_descriptor_never_reads_string_data() {
        let store = MemoryStore::new();
        let mut group = store.begin(None).unwrap();
        group.enable_for_in_format().unwrap();
        group.begin_delivery().unwrap();
        let mut heap = Heap::new(&mut group);
        let object = heap
            .allocate_object_with(Object::String(1), |_| Vec::new())
            .unwrap();
        assert!(heap.own_property(object, &key("0")).is_err());

        let mut cursor = heap.for_in_acquire(0, Value::Object(object)).unwrap();
        heap.for_in_snapshot(&mut cursor, 0, |_| Ok::<_, ForInError>(()), index)
            .unwrap();
        let result = heap
            .for_in_candidate(&mut cursor, 0, |_| Ok::<_, ForInError>(()), index)
            .unwrap();
        assert!(matches!(result, ForInCandidate::Yield(name) if name == key("0")));
    }
}
