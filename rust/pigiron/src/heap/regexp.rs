//! Point records for immutable RegExp source and flags.

#[cfg(any(not(target_arch = "wasm32"), feature = "native-sqlite", test))]
use super::property_index::first_property_index_keys;
use super::{
    corrupt, object_change, object_key,
    property::{enumerable_key, prototype_override_change, push_own_property, OwnProperty},
    property_index::{initial_index, validate_first_property_index},
    property_key, Heap, Object, ObjectId, Value, MAX_STRING_UNITS, OBJECT_ALLOCATION_KEY,
};
use crate::{
    compiler::ScriptProfile,
    store::{Change, PointKey, Space, StoreError, StoreGroup},
};

pub(crate) const OBJECT_TAG: u8 = 0x21;
pub(crate) const HEADER_PREFIX: &[u8] = b"script-regexp/";
pub(crate) const SOURCE_PREFIX: &[u8] = b"script-regexp-source/";
const MAX_HEADER_BYTES: usize = 14;
pub(crate) const LAST_INDEX: &[u16] = &[
    b'l' as u16,
    b'a' as u16,
    b's' as u16,
    b't' as u16,
    b'I' as u16,
    b'n' as u16,
    b'd' as u16,
    b'e' as u16,
    b'x' as u16,
];

fn require_profile(profile: ScriptProfile) -> Result<(), StoreError> {
    if !profile.has_regexp() {
        return Err(corrupt("RegExp requires checkpoint format 43"));
    }
    Ok(())
}

fn point(prefix: &[u8], id: ObjectId) -> PointKey {
    let mut key = prefix.to_vec();
    key.extend_from_slice(&id.to_bytes());
    PointKey {
        space: Space::Heap,
        key,
    }
}

#[derive(Debug, Eq, PartialEq)]
struct Header {
    body_units: usize,
    flags: Vec<u8>,
}

#[cfg(all(feature = "gc-queries", not(target_arch = "wasm32")))]
pub(super) fn decode_reachability_header(record: &[u8]) -> Result<(usize, Vec<u8>), StoreError> {
    let header = Header::decode(record)?;
    Ok((header.body_units, header.flags))
}

impl Header {
    fn new(body_units: usize, flags: &[u8]) -> Result<Self, StoreError> {
        if body_units > MAX_STRING_UNITS {
            return Err(corrupt("RegExp source length exceeds limit"));
        }
        let mut seen = 0;
        for &flag in flags {
            let bit = match flag {
                b'd' => 1,
                b'g' => 2,
                b'i' => 4,
                b'm' => 8,
                b's' => 16,
                b'u' => 32,
                b'y' => 64,
                _ => return Err(corrupt("invalid RegExp flag")),
            };
            if seen & bit != 0 {
                return Err(corrupt("duplicate RegExp flag"));
            }
            seen |= bit;
        }
        Ok(Self {
            body_units,
            flags: flags.to_vec(),
        })
    }

    fn decode(bytes: &[u8]) -> Result<Self, StoreError> {
        let [1, a, b, c, d, count, flags @ ..] = bytes else {
            return Err(corrupt("invalid RegExp state framing"));
        };
        if bytes.len() > MAX_HEADER_BYTES || usize::from(*count) != flags.len() {
            return Err(corrupt("invalid RegExp flags length"));
        }
        Self::new(u32::from_be_bytes([*a, *b, *c, *d]) as usize, flags)
    }

    fn encode(&self) -> Vec<u8> {
        let mut bytes = vec![1];
        bytes.extend_from_slice(&(self.body_units as u32).to_be_bytes());
        bytes.push(self.flags.len() as u8);
        bytes.extend_from_slice(&self.flags);
        bytes
    }

    fn decode_source(&self, bytes: &[u8]) -> Result<Vec<u16>, StoreError> {
        if bytes.len() != self.body_units * 2 {
            return Err(corrupt("invalid RegExp source length"));
        }
        Ok(bytes
            .chunks_exact(2)
            .map(|unit| u16::from_be_bytes([unit[0], unit[1]]))
            .collect())
    }
}

#[derive(Debug, Eq, PartialEq)]
pub(crate) struct RegExpData {
    pub(crate) source: Vec<u16>,
    pub(crate) flags: Vec<u8>,
}

/// Reserved before coercion. The unpublished descriptor and prototype are
/// represented here until initialization succeeds. Dropping this token leaves
/// no object points and preserves identities allocated by reentrant calls.
pub(crate) struct RegExpReservation {
    id: ObjectId,
    prototype: Value,
}

impl<G: StoreGroup> Heap<'_, G> {
    pub(crate) fn is_regexp(&mut self, id: ObjectId) -> Result<bool, StoreError> {
        Ok(matches!(self.object(id)?, Object::RegExp))
    }

    pub(crate) fn reserve_regexp(
        &mut self,
        prototype: Value,
    ) -> Result<RegExpReservation, StoreError> {
        require_profile(self.script_profile())?;
        let id = self.reserve_object_identity()?;
        self.check_prototype(id, &prototype)?;
        Ok(RegExpReservation { id, prototype })
    }

    /// Install source and flags after admission, term projection and compile,
    /// or from a verified literal. The caller performs the ordinary strict Set
    /// of lastIndex to positive zero before exposing the instance.
    pub(crate) fn install_regexp(
        &mut self,
        reservation: RegExpReservation,
        source: &[u16],
        flags: &[u8],
    ) -> Result<ObjectId, StoreError> {
        let profile = self.script_profile();
        require_profile(profile)?;
        let header = Header::new(source.len(), flags)?;
        let RegExpReservation { id, prototype } = reservation;
        let mut changes = vec![
            object_change(id, Object::RegExp),
            prototype_override_change(id, &prototype),
            Change::Put(point(HEADER_PREFIX, id), header.encode()),
            Change::Put(
                point(SOURCE_PREFIX, id),
                source.iter().flat_map(|unit| unit.to_be_bytes()).collect(),
            ),
        ];
        let last_index = property_key(id, LAST_INDEX);
        initial_index(id, std::slice::from_ref(&last_index), &mut changes);
        push_own_property(
            profile,
            &mut changes,
            last_index,
            OwnProperty::encode_data(&Value::Undefined, true, false, false),
            false,
        );
        self.stage(&changes)?;
        Ok(id)
    }

    fn read_regexp_header(&mut self, id: ObjectId) -> Result<Header, StoreError> {
        let record = self
            .group
            .read_bounded(&point(HEADER_PREFIX, id), MAX_HEADER_BYTES)?
            .ok_or_else(|| corrupt("missing RegExp state"))?;
        Header::decode(&record)
    }

    /// Read only the immutable header. The caller pays before reading.
    pub(crate) fn regexp_flags(&mut self, id: ObjectId) -> Result<Vec<u8>, StoreError> {
        if id.nonzero().is_none() || !self.is_regexp(id)? {
            return Err(corrupt("invalid RegExp companion owner"));
        }
        Ok(self.read_regexp_header(id)?.flags)
    }

    /// Authenticate the owner before reading either companion. Meter the
    /// state and source reads separately, before accessing each point.
    pub(crate) fn regexp_data<E: From<StoreError>>(
        &mut self,
        id: ObjectId,
        mut charge: impl FnMut(u64) -> Result<(), E>,
    ) -> Result<RegExpData, E> {
        if id.nonzero().is_none() || !self.is_regexp(id)? {
            return Err(corrupt("invalid RegExp companion owner").into());
        }
        charge(1)?;
        let header = self.read_regexp_header(id)?;
        charge((header.body_units as u64).div_ceil(64))?;
        let record = self
            .group
            .read_bounded(&point(SOURCE_PREFIX, id), header.body_units * 2)?
            .ok_or_else(|| corrupt("missing RegExp source"))?;
        Ok(RegExpData {
            source: header.decode_source(&record)?,
            flags: header.flags,
        })
    }
}

pub(crate) fn allocation_frontier(
    read: &mut impl FnMut(&PointKey, usize) -> Result<Option<Vec<u8>>, StoreError>,
) -> Result<ObjectId, StoreError> {
    let key = PointKey {
        space: Space::Allocation,
        key: OBJECT_ALLOCATION_KEY.to_vec(),
    };
    let frontier = read(&key, 8)?.ok_or_else(|| corrupt("missing RegExp allocation frontier"))?;
    decode_frontier(&frontier)
}

pub(crate) fn decode_frontier(frontier: &[u8]) -> Result<ObjectId, StoreError> {
    ObjectId::read(frontier)
}

#[cfg(any(feature = "checkpoint-transfer", test))]
pub(crate) fn validate_owner(
    id: ObjectId,
    frontier: ObjectId,
    read: &mut impl FnMut(&PointKey, usize) -> Result<Option<Vec<u8>>, StoreError>,
) -> Result<(), StoreError> {
    if id > frontier || read(&object_key(id, 1), 1)?.as_deref() != Some(&[OBJECT_TAG]) {
        return Err(corrupt("invalid RegExp companion owner"));
    }
    Ok(())
}

pub(crate) fn validate_instance(
    id: ObjectId,
    profile: ScriptProfile,
    read: &mut impl FnMut(&PointKey, usize) -> Result<Option<Vec<u8>>, StoreError>,
    validate_pattern: &mut impl FnMut(&[u16], &[u8]) -> Result<(), StoreError>,
) -> Result<(), StoreError> {
    let header = read(&point(HEADER_PREFIX, id), MAX_HEADER_BYTES)?
        .ok_or_else(|| corrupt("missing RegExp state"))?;
    let header = Header::decode(&header)?;
    validate_last_index(id, profile, read)?;
    let source = read(&point(SOURCE_PREFIX, id), header.body_units * 2)?
        .ok_or_else(|| corrupt("missing RegExp source"))?;
    validate_pattern(&header.decode_source(&source)?, &header.flags)
}

pub(crate) fn validate_last_index(
    id: ObjectId,
    profile: ScriptProfile,
    read: &mut impl FnMut(&PointKey, usize) -> Result<Option<Vec<u8>>, StoreError>,
) -> Result<(), StoreError> {
    let last_index_key = property_key(id, LAST_INDEX);
    let last_index = read(&last_index_key, 2 + super::promise::MAX_VALUE_BYTES)?
        .ok_or_else(|| corrupt("missing RegExp lastIndex"))?;
    if !matches!(
        OwnProperty::decode(&last_index, profile)?,
        OwnProperty::DataDescriptor {
            enumerable: false,
            configurable: false,
            ..
        }
    ) {
        return Err(corrupt("invalid RegExp lastIndex descriptor"));
    }
    if read(&enumerable_key(last_index_key.clone()), 1)?.as_deref() != Some(&[0]) {
        return Err(corrupt("invalid RegExp lastIndex enumerability record"));
    }
    validate_first_property_index(id, &last_index_key, read)
}

#[cfg(any(not(target_arch = "wasm32"), feature = "native-sqlite"))]
pub(crate) fn validate_removed_instance(
    id: ObjectId,
    read: &mut impl FnMut(&PointKey, usize) -> Result<Option<Vec<u8>>, StoreError>,
) -> Result<(), StoreError> {
    let last_index = property_key(id, LAST_INDEX);
    let keys = [
        point(HEADER_PREFIX, id),
        point(SOURCE_PREFIX, id),
        enumerable_key(last_index.clone()),
        last_index.clone(),
        object_key(id, super::property::PROTOTYPE_PREFIX),
        object_key(id, super::property::EXTENSIBILITY_PREFIX),
    ]
    .into_iter()
    .chain(first_property_index_keys(id, &last_index));
    for key in keys {
        if read(&key, 0)?.is_some() {
            return Err(corrupt("orphaned records after RegExp owner removal"));
        }
    }
    Ok(())
}

/// Validate the RegExp subset of one transfer image. The trusted verifier
/// independently meters admit, term projection and compile for each pair.
#[cfg(any(feature = "checkpoint-transfer", test))]
pub(crate) fn validate_points(
    points: &std::collections::BTreeMap<PointKey, Vec<u8>>,
    profile: ScriptProfile,
    mut validate_pattern: impl FnMut(&[u16], &[u8]) -> Result<(), StoreError>,
) -> Result<(), StoreError> {
    let mut owners = std::collections::BTreeSet::new();
    for (key, record) in points {
        let suffix = key
            .key
            .strip_prefix(HEADER_PREFIX)
            .or_else(|| key.key.strip_prefix(SOURCE_PREFIX));
        let id = if let Some(id) = suffix {
            if key.space != Space::Heap {
                return Err(corrupt("RegExp companion outside Heap space"));
            }
            id
        } else if key.space == Space::Heap
            && key.key.first() == Some(&1)
            && record.first() == Some(&OBJECT_TAG)
        {
            &key.key[1..]
        } else {
            continue;
        };
        require_profile(profile)?;
        owners.insert(ObjectId::read(id)?);
    }
    if profile.has_regexp() {
        let frontier = PointKey {
            space: Space::Allocation,
            key: OBJECT_ALLOCATION_KEY.to_vec(),
        };
        if let Some(frontier) = points.get(&frontier) {
            decode_frontier(frontier)?;
        }
    }
    if owners.is_empty() {
        return Ok(());
    }

    let mut read = |key: &PointKey, max_bytes| {
        if let Some(bytes) = points.get(key) {
            if bytes.len() > max_bytes {
                return Err(corrupt("RegExp point exceeds permitted length"));
            }
            Ok(Some(bytes.clone()))
        } else {
            Ok(None)
        }
    };
    let frontier = allocation_frontier(&mut read)?;
    for id in owners {
        validate_owner(id, frontier, &mut read)?;
        validate_instance(id, profile, &mut read, &mut validate_pattern)?;
    }
    Ok(())
}

#[cfg(not(target_arch = "wasm32"))]
mod publication;

#[cfg(not(target_arch = "wasm32"))]
pub(crate) use publication::validate_memory_publication;

#[cfg(test)]
mod tests;
