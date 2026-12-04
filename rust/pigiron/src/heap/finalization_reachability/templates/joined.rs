//! Indexed template Array validation on one exact inventory source.

use std::{
    collections::{btree_map::Entry, BTreeMap, BTreeSet},
    ops::Bound::{Excluded, Unbounded},
};

use super::{decode_point, Site};
use crate::{
    compiler::{ScriptProgram, TemplateSegment},
    heap::{
        corrupt, decode_admitted_object,
        finalization_reachability::PROFILE,
        object_key,
        promise::{nonzero_word, MAX_VALUE_BYTES},
        property::{self, OwnProperty, ARRAY_LENGTH_PREFIX, EXTENSIBILITY_PREFIX},
        property_index, property_key, Object, ObjectId, Value, OBJECT_ALLOCATION_KEY,
    },
    store::{PointKey, Space, StoreError},
};

const PROPERTY_POINTS: u64 = 4;
const ARRAY_POINTS: u64 = 4;

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) struct Key {
    pub(crate) site: Site,
    pub(crate) segment: Option<u32>,
}

impl Key {
    pub(crate) fn artifact(self) -> [u8; 32] {
        self.site.artifact
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Joined {
    More,
    Site {
        artifact: [u8; 32],
        cooked: ObjectId,
        raw: ObjectId,
    },
}

#[derive(Clone, Copy)]
struct Arrays {
    raw: ObjectId,
    length: u32,
    checked: u32,
}

struct EntryState {
    cooked: ObjectId,
    arrays: Option<Arrays>,
}

#[derive(Default)]
pub(crate) struct Image {
    sites: BTreeMap<Site, EntryState>,
    owned_points: BTreeMap<ObjectId, u64>,
    claimed_arrays: BTreeSet<ObjectId>,
    object_floor: Option<u64>,
}

fn heap_owner(key: &PointKey) -> Option<ObjectId> {
    (key.space == Space::Heap)
        .then(|| {
            key.key
                .get(1..9)
                .and_then(|bytes| ObjectId::read(bytes).ok())
        })
        .flatten()
}

impl Image {
    /// Count present native Heap points by object owner on the same inventory
    /// pass that supplies the site records. Native template arrays require an
    /// exact set of points, including absence of a prototype override.
    pub(crate) fn observe(&mut self, key: &PointKey, record: &[u8]) -> Result<bool, StoreError> {
        if let Some(role) = decode_point(key, record)? {
            return match self.sites.entry(role.site) {
                Entry::Vacant(entry) => {
                    entry.insert(EntryState {
                        cooked: role.cooked,
                        arrays: None,
                    });
                    Ok(true)
                }
                Entry::Occupied(_) => Err(corrupt("duplicate template site")),
            };
        }
        if key.space == Space::Allocation && key.key == OBJECT_ALLOCATION_KEY {
            if self.object_floor.is_some() {
                return Err(corrupt(
                    "duplicate object issuance frontier for template sites",
                ));
            }
            self.object_floor = Some(nonzero_word(record)?);
        }
        if key.space == Space::Heap && key.key.starts_with(&[1]) && record.starts_with(&[3]) {
            let owner = ObjectId::read(&key.key[1..])?;
            if !matches!(decode_admitted_object(record, PROFILE)?, Object::Array(_)) {
                return Err(corrupt("invalid template candidate Array header"));
            }
            if self.owned_points.insert(owner, 1).is_some() {
                return Err(corrupt("duplicate template candidate Array header"));
            }
        } else if key.space == Space::Heap
            && matches!(
                key.key.first(),
                Some(
                    &(property::STRING_PROPERTY_PREFIX
                | 6 // Compact Symbol.species descriptor.
                | property::SYMBOL_PREFIX
                | property::DYNAMIC_SYMBOL_PREFIX
                | property::ENUMERABLE_PREFIX
                | property_index::COUNT
                | property_index::SLOT
                | property_index::POSITION
                | property::PROTOTYPE_PREFIX
                | ARRAY_LENGTH_PREFIX
                | EXTENSIBILITY_PREFIX)
                ),
            )
        {
            if let Some(count) = heap_owner(key).and_then(|id| self.owned_points.get_mut(&id)) {
                *count = count
                    .checked_add(1)
                    .ok_or_else(|| corrupt("template Array point count overflow"))?;
            }
        }
        Ok(false)
    }

    /// Select addresses worth indexing for bounded point rereads. The first
    /// inventory pass does not yet know which objects a later site will name.
    pub(crate) fn probe_candidate(&self, key: &PointKey) -> bool {
        heap_owner(key).is_some_and(|id| self.owned_points.contains_key(&id))
            && key.key.first().is_some_and(|tag| {
                matches!(
                    *tag,
                    1 | property::STRING_PROPERTY_PREFIX
                        | property::ENUMERABLE_PREFIX
                        | property_index::COUNT
                        | property_index::SLOT
                        | property_index::POSITION
                        | ARRAY_LENGTH_PREFIX
                        | EXTENSIBILITY_PREFIX
                )
            })
    }

    /// Advance one site or one segment. A site must be verified before
    /// its segment keys can be enumerated.
    pub(crate) fn next_key(&self, after: Option<Key>) -> Option<Key> {
        if let Some(after) = after {
            let arrays = self.sites.get(&after.site).and_then(|state| state.arrays)?;
            let segment = after.segment.map_or(Some(0), |index| index.checked_add(1));
            if segment.is_some_and(|index| index < arrays.length) {
                return Some(Key {
                    site: after.site,
                    segment,
                });
            }
            return self
                .sites
                .range((Excluded(after.site), Unbounded))
                .next()
                .map(|(&site, _)| Key {
                    site,
                    segment: None,
                });
        }
        self.sites.first_key_value().map(|(&site, _)| Key {
            site,
            segment: None,
        })
    }

    /// Check constant many point reads for a site header or one pair of
    /// segment descriptors. The caller supplies Code and reads from the
    /// same source and charges their bounded work.
    pub(crate) fn verify(
        &mut self,
        key: Key,
        program: &ScriptProgram,
        mut read: impl FnMut(&PointKey, usize) -> Result<Option<Vec<u8>>, StoreError>,
    ) -> Result<Joined, StoreError> {
        if program.profile() != PROFILE || program.identity() != Some(key.artifact()) {
            return Err(corrupt("wrong Code identity or profile for template site"));
        }
        let segments = program
            .template_at_offset(key.site.function, key.site.offset)
            .ok_or_else(|| corrupt("template site does not select a verified TemplateObject"))?;
        let state = self
            .sites
            .get_mut(&key.site)
            .ok_or_else(|| corrupt("missing template site"))?;
        let cooked = state.cooked;
        let length: u32 = segments
            .len()
            .try_into()
            .map_err(|_| corrupt("template segment count exceeds Array bounds"))?;
        if length == 0 {
            return Err(corrupt("template site has no segments"));
        }

        if let Some(index) = key.segment {
            let arrays = state
                .arrays
                .as_mut()
                .ok_or_else(|| corrupt("unverified template Array shape"))?;
            if length != arrays.length || arrays.checked != index {
                return Err(corrupt(
                    "template segment exceeds the next verified position",
                ));
            }
            let segment = segments
                .get(index as usize)
                .ok_or_else(|| corrupt("template segment outside verified Code"))?;
            check_segment(cooked, arrays.raw, index, segment, &mut read)?;
            arrays.checked += 1;
            return Ok(if arrays.checked == length {
                Joined::Site {
                    artifact: key.artifact(),
                    cooked,
                    raw: arrays.raw,
                }
            } else {
                Joined::More
            });
        }

        if state.arrays.is_some() {
            return Err(corrupt("template Array shape verified twice"));
        }
        let raw_name = [b'r' as u16, b'a' as u16, b'w' as u16];
        let raw_key = property_key(cooked, &raw_name);
        let raw_record =
            read(&raw_key, 11)?.ok_or_else(|| corrupt("missing template raw descriptor"))?;
        let OwnProperty::DataDescriptor {
            value: Value::Object(raw),
            ..
        } = OwnProperty::decode(&raw_record, PROFILE)?
        else {
            return Err(corrupt("invalid template raw descriptor"));
        };
        if cooked == raw
            || [cooked, raw].iter().any(|id| {
                self.claimed_arrays.contains(id)
                    || self
                        .object_floor
                        .is_none_or(|floor| u64::from_be_bytes(id.to_bytes()) > floor)
            })
        {
            return Err(corrupt("unissued or shared template Array identity"));
        }

        for (array, properties) in [(cooked, u64::from(length) + 1), (raw, u64::from(length))] {
            if self.owned_points.get(&array) != Some(&(ARRAY_POINTS + PROPERTY_POINTS * properties))
            {
                return Err(corrupt("unexpected template Array owned point count"));
            }
            check_array(array, length, properties, &mut read)?;
        }
        check_property(
            raw_key,
            u64::from(length),
            &Value::Object(raw),
            false,
            &mut read,
        )?;
        self.claimed_arrays.extend([cooked, raw]);
        state.arrays = Some(Arrays {
            raw,
            length,
            checked: 0,
        });
        Ok(Joined::More)
    }
}

type ReadResult = Result<Option<Vec<u8>>, StoreError>;

fn equal(
    key: PointKey,
    expected: &[u8],
    read: &mut impl FnMut(&PointKey, usize) -> ReadResult,
) -> Result<(), StoreError> {
    if read(&key, expected.len())?.as_deref() != Some(expected) {
        return Err(corrupt("invalid frozen template Array point"));
    }
    Ok(())
}

fn check_array(
    array: ObjectId,
    length: u32,
    properties: u64,
    read: &mut impl FnMut(&PointKey, usize) -> ReadResult,
) -> Result<(), StoreError> {
    equal(object_key(array, 1), &Object::Array(length).encode(), read)?;
    equal(object_key(array, ARRAY_LENGTH_PREFIX), &[1], read)?;
    equal(object_key(array, EXTENSIBILITY_PREFIX), &[1], read)?;
    let property_count = properties.to_be_bytes();
    let shape = [&property_count[..], &property_count].concat();
    equal(object_key(array, property_index::COUNT), &shape, read)
}

fn check_property(
    key: PointKey,
    index: u64,
    value: &Value,
    enumerable: bool,
    read: &mut impl FnMut(&PointKey, usize) -> ReadResult,
) -> Result<(), StoreError> {
    let (owner, name) = key.key[1..].split_at(8);
    let owner = ObjectId::read(owner)?;
    let suffix = [&[property::STRING_PROPERTY_PREFIX][..], name].concat();
    let ordinal = index.to_be_bytes();
    let mut slot = object_key(owner, property_index::SLOT);
    slot.key.extend(ordinal);
    let mut position = object_key(owner, property_index::POSITION);
    position.key.extend(&suffix);
    let descriptor = OwnProperty::encode_data(value, false, enumerable, false);
    if descriptor.len() > 2 + MAX_VALUE_BYTES {
        return Err(corrupt("template descriptor exceeds Value bounds"));
    }
    equal(
        property::enumerable_key(key.clone()),
        &[u8::from(enumerable)],
        read,
    )?;
    equal(key, &descriptor, read)?;
    equal(slot, &[&ordinal[..], &suffix].concat(), read)?;
    equal(position, &ordinal, read)
}

fn check_segment(
    cooked: ObjectId,
    raw: ObjectId,
    index: u32,
    segment: &TemplateSegment,
    read: &mut impl FnMut(&PointKey, usize) -> ReadResult,
) -> Result<(), StoreError> {
    let name: Vec<_> = index.to_string().encode_utf16().collect();
    let (cooked_units, raw_units) = segment;
    let cooked_value = cooked_units
        .as_ref()
        .map_or(Value::Undefined, |units| Value::String(units.clone()));
    let raw_value = Value::String(raw_units.clone());
    check_property(
        property_key(cooked, &name),
        u64::from(index),
        &cooked_value,
        true,
        read,
    )?;
    check_property(
        property_key(raw, &name),
        u64::from(index),
        &raw_value,
        true,
        read,
    )
}
