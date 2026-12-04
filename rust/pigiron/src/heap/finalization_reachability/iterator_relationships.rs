//! Indexed joins for native-68 iterator cursors and scalar companions.
//!
//! The image keeps chunk extents and surrogate-boundary bits. String and
//! RegExp source bytes are not retained or reassembled here.

use std::{
    collections::{btree_map::Entry, BTreeMap, BTreeSet},
    ops::{Bound, Range},
};

use crate::{
    heap::{
        async_from_sync, async_generators, corrupt, decode_admitted_object,
        property::{enumerable_key, STRING_PROPERTY_PREFIX},
        property_index::{first_property_index_keys, SLOT},
        property_key, regexp,
        string_iterator::{is_leading, is_trailing},
        string_object::CHUNK_UNITS,
        u64_record, Object, ObjectId, OBJECT_ALLOCATION_KEY,
    },
    store::{PointKey, Space, StoreError},
};

use super::{
    authority,
    iterators::{self, ArrayCursor, Role, StringCursor},
    references::LocalNode,
    Identity, PROFILE,
};

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) enum ChunkKind {
    Iterator,
    Data,
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) enum Key {
    Owner(ObjectId),
    Chunk(ObjectId, ChunkKind, u32),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Joined {
    NoEdges,
    ArrayIterator {
        owner: ObjectId,
        receiver: Option<LocalNode>,
    },
    /// Pattern admission and the required lastIndex and property-index
    /// companions still need the runtime RegExp verifier.
    NeedsRegExpValidation {
        owner: ObjectId,
    },
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum Brand {
    ArrayIterator,
    StringIterator,
    String(u32),
    RegExp,
    Boxed,
}

#[derive(Default)]
struct Owner {
    brand: Option<Brand>,
    array: Option<Option<ArrayCursor>>,
    string: Option<Option<StringCursor>>,
    regexp_header: Option<usize>,
    regexp_source: Option<usize>,
    iterator_chunks: Extent,
    data_chunks: Extent,
}

#[derive(Default)]
struct Extent {
    count: u32,
    first: Option<u32>,
    last: Option<u32>,
}

impl Extent {
    fn record(&mut self, index: u32) {
        // The unique key and the local codec cap this at 256 chunks.
        self.count += 1;
        self.first = Some(self.first.map_or(index, |first| first.min(index)));
        self.last = Some(self.last.map_or(index, |last| last.max(index)));
    }

    fn agrees(&self, range: Range<u32>) -> bool {
        let count = range.end - range.start;
        self.count == count
            && self.first == (count != 0).then_some(range.start)
            && self.last == range.end.checked_sub(1).filter(|_| count != 0)
    }
}

const BOUNDARY_WORDS: usize = (CHUNK_UNITS as usize).div_ceil(64);

struct Boundaries {
    pairs: [u64; BOUNDARY_WORDS],
    first_trailing: bool,
    last_leading: bool,
}

impl Boundaries {
    fn decode(record: &[u8]) -> Self {
        let mut pairs = [0; BOUNDARY_WORDS];
        let mut first_trailing = false;
        let mut last_leading = false;
        for (index, raw) in record.chunks_exact(2).enumerate() {
            let unit = u16::from_be_bytes([raw[0], raw[1]]);
            let trailing = is_trailing(unit);
            if index == 0 {
                first_trailing = trailing;
            } else if last_leading && trailing {
                pairs[index / 64] |= 1 << (index % 64);
            }
            last_leading = is_leading(unit);
        }
        Self {
            pairs,
            first_trailing,
            last_leading,
        }
    }

    fn splits(&self, index: u32) -> bool {
        let index = index as usize;
        self.pairs[index / 64] & (1 << (index % 64)) != 0
    }
}

struct Chunk {
    units: usize,
    boundaries: Option<Boundaries>,
}

enum Row {
    Owner(Owner),
    Chunk(Chunk),
}

#[derive(Default)]
pub(crate) struct Image {
    rows: BTreeMap<Key, Row>,
    object_headers: BTreeSet<ObjectId>,
    object_frontier: Option<u64>,
    regexp_probes: BTreeSet<PointKey>,
    misplaced_last_index: BTreeSet<ObjectId>,
}

fn install<T>(slot: &mut Option<T>, value: T) -> Result<(), StoreError> {
    if slot.is_some() {
        return Err(corrupt("duplicate iterator or scalar relationship point"));
    }
    *slot = Some(value);
    Ok(())
}

impl Image {
    /// Stage one decoded role from the same logical inventory. Only records
    /// owned by this checker return true; ordinary headers are also retained
    /// for verifying Array Iterator receiver existence.
    pub(crate) fn observe(&mut self, key: &PointKey, record: &[u8]) -> Result<bool, StoreError> {
        if key.space == Space::Allocation && key.key == OBJECT_ALLOCATION_KEY {
            install(&mut self.object_frontier, u64_record(record)?)?;
            return Ok(false);
        }
        if key.space == Space::Heap && key.key.first() == Some(&1) {
            // These headers belong to VM-private callable families and are
            // never legitimate guest receiver endpoints.
            if matches!(
                record.first(),
                Some(&async_from_sync::OBJECT_TAG | &async_generators::HANDLER_TAG)
            ) {
                return Ok(false);
            }
            let owner = ObjectId::read(&key.key[1..])?;
            let raw = decode_admitted_object(record, PROFILE)?;
            let brand = match raw {
                Object::ArrayIterator(_) => Some(Brand::ArrayIterator),
                Object::StringIterator => Some(Brand::StringIterator),
                Object::String(length) => Some(Brand::String(length)),
                Object::RegExp => Some(Brand::RegExp),
                Object::BoxedScalar(_) => Some(Brand::Boxed),
                _ => None,
            };
            if !self.object_headers.insert(owner) {
                return Err(corrupt("duplicate iterator relationship object header"));
            }
            if let Some(brand) = brand {
                install(&mut self.owner_mut(owner).brand, brand)?;
                if brand == Brand::RegExp {
                    self.regexp_probes.extend(regexp_probe_keys(owner));
                }
                return Ok(true);
            }
            return Ok(false);
        }
        if let Some(owner) = misplaced_last_index(key, record)? {
            self.misplaced_last_index.insert(owner);
        }
        let Some(role) = iterators::decode_point(key, record)? else {
            return Ok(false);
        };
        match role {
            Role::ArrayCursor { owner, cursor } => {
                install(&mut self.owner_mut(owner).array, cursor)?
            }
            Role::StringCursor { owner, cursor } => {
                install(&mut self.owner_mut(owner).string, cursor)?
            }
            Role::StringSource {
                owner,
                index,
                units,
            } => {
                self.observe_chunk(
                    owner,
                    ChunkKind::Iterator,
                    index,
                    Chunk {
                        units,
                        boundaries: Some(Boundaries::decode(record)),
                    },
                )?;
            }
            Role::StringData {
                owner,
                index,
                units,
            } => {
                self.observe_chunk(
                    owner,
                    ChunkKind::Data,
                    index,
                    Chunk {
                        units,
                        boundaries: None,
                    },
                )?;
            }
            Role::RegExpHeader {
                owner, body_units, ..
            } => {
                install(&mut self.owner_mut(owner).regexp_header, body_units)?;
            }
            Role::RegExpSource { owner, units } => {
                install(&mut self.owner_mut(owner).regexp_source, units)?;
            }
            Role::StringDataHeader { .. }
            | Role::BoxedBoolean { .. }
            | Role::BoxedNumber { .. } => {
                unreachable!("scalar headers are handled before companion records")
            }
        }
        Ok(true)
    }

    fn owner_mut(&mut self, id: ObjectId) -> &mut Owner {
        let Row::Owner(owner) = self
            .rows
            .entry(Key::Owner(id))
            .or_insert_with(|| Row::Owner(Owner::default()))
        else {
            unreachable!("owner key fixes its row kind")
        };
        owner
    }

    fn observe_chunk(
        &mut self,
        owner: ObjectId,
        kind: ChunkKind,
        index: u32,
        chunk: Chunk,
    ) -> Result<(), StoreError> {
        match self.rows.entry(Key::Chunk(owner, kind, index)) {
            Entry::Vacant(entry) => {
                entry.insert(Row::Chunk(chunk));
            }
            Entry::Occupied(_) => return Err(corrupt("duplicate UTF-16 chunk")),
        }
        let owner = self.owner_mut(owner);
        match kind {
            ChunkKind::Iterator => &mut owner.iterator_chunks,
            ChunkKind::Data => &mut owner.data_chunks,
        }
        .record(index);
        Ok(())
    }

    pub(crate) fn next_key(&self, after: Option<Key>) -> Option<Key> {
        let lower = after.map_or(Bound::Unbounded, Bound::Excluded);
        self.rows
            .range((lower, Bound::Unbounded))
            .next()
            .map(|(&key, _)| key)
    }

    /// Select records for an indexed replay of the runtime RegExp validator.
    /// The source's ordered pass encounters a RegExp brand before its probes.
    pub(crate) fn regexp_probe_candidate(&self, key: &PointKey) -> bool {
        self.regexp_probes.contains(key)
    }

    /// Finish pattern and lastIndex validation with bounded exact reads from
    /// the same immutable writer view used to stage this image.
    pub(crate) fn verify_regexp(
        &self,
        owner: ObjectId,
        mut read: impl FnMut(&PointKey, usize) -> Result<Option<Vec<u8>>, StoreError>,
    ) -> Result<(), StoreError> {
        let Some(Row::Owner(record)) = self.rows.get(&Key::Owner(owner)) else {
            return Err(corrupt("missing RegExp relationship owner"));
        };
        self.require_regexp(owner, record)?;
        regexp::validate_instance(
            owner,
            PROFILE,
            &mut |key, bound| {
                let value = read(key, bound)?;
                if value.as_ref().is_some_and(|record| record.len() > bound) {
                    return Err(corrupt("RegExp point exceeds permitted length"));
                }
                Ok(value)
            },
            &mut |source, flags| crate::regexp::validate_stored_pattern(PROFILE, source, flags),
        )
    }

    fn require_regexp(&self, id: ObjectId, owner: &Owner) -> Result<(), StoreError> {
        if owner.brand != Some(Brand::RegExp) {
            return Err(corrupt("incorrect RegExp owner brand"));
        }
        if owner.regexp_header.is_none() || owner.regexp_header != owner.regexp_source {
            return Err(corrupt("missing or mismatched RegExp header and source"));
        }
        if self.misplaced_last_index.contains(&id) {
            return Err(corrupt("invalid RegExp lastIndex slot address"));
        }
        if self
            .object_frontier
            .is_none_or(|frontier| u64::from_be_bytes(id.to_bytes()) > frontier)
        {
            return Err(corrupt("RegExp owner exceeds the allocation frontier"));
        }
        Ok(())
    }

    pub(crate) fn verify(
        &self,
        key: Key,
        authority: &authority::Image,
    ) -> Result<Joined, StoreError> {
        match (key, self.rows.get(&key)) {
            (Key::Owner(id), Some(Row::Owner(owner))) => self.verify_owner(id, owner, authority),
            (Key::Chunk(id, kind, index), Some(Row::Chunk(chunk))) => {
                let Some(Row::Owner(owner)) = self.rows.get(&Key::Owner(id)) else {
                    return Err(corrupt("orphan UTF-16 chunk"));
                };
                let (length, range) = owner.chunk_range(kind)?;
                if !range.contains(&index) || chunk.units != expected_units(length, index) {
                    return Err(corrupt("UTF-16 chunk width or index disagrees with owner"));
                }
                Ok(Joined::NoEdges)
            }
            _ => Err(corrupt("missing iterator or scalar relationship point")),
        }
    }

    fn verify_owner(
        &self,
        id: ObjectId,
        owner: &Owner,
        authority: &authority::Image,
    ) -> Result<Joined, StoreError> {
        let brand = owner
            .brand
            .ok_or_else(|| corrupt("orphan iterator or scalar companion"))?;
        if owner.array.is_some() != (brand == Brand::ArrayIterator)
            || owner.string.is_some() != (brand == Brand::StringIterator)
            || owner.regexp_header.is_some() != (brand == Brand::RegExp)
            || owner.regexp_source.is_some() != (brand == Brand::RegExp)
            || (owner.iterator_chunks.count != 0 && brand != Brand::StringIterator)
            || (owner.data_chunks.count != 0 && !matches!(brand, Brand::String(_)))
        {
            return Err(corrupt(
                "missing or wrong companion for iterator or scalar brand",
            ));
        }
        match brand {
            Brand::ArrayIterator => {
                let receiver = owner.array.flatten().map(|cursor| cursor.receiver);
                match receiver {
                    Some(Identity::Object(target)) if !self.object_headers.contains(&target) => {
                        return Err(corrupt("missing Array Iterator receiver object"));
                    }
                    Some(Identity::ByteOut {
                        authority: endpoint,
                        operation,
                    }) => {
                        authority.require_endowment(endpoint, operation)?;
                    }
                    Some(Identity::WellKnownSymbol(_) | Identity::DynamicSymbol(_)) => {
                        return Err(corrupt("Array Iterator receiver is not an object"));
                    }
                    _ => (),
                }
                Ok(Joined::ArrayIterator {
                    owner: id,
                    receiver: receiver.map(Into::into),
                })
            }
            Brand::StringIterator => {
                let (_, range) = owner.chunk_range(ChunkKind::Iterator)?;
                if !owner.iterator_chunks.agrees(range) {
                    return Err(corrupt("incorrect remaining String Iterator chunk extent"));
                }
                if let Some(cursor) = owner.string.flatten() {
                    self.verify_string_boundary(id, cursor)?;
                }
                Ok(Joined::NoEdges)
            }
            Brand::String(_) => {
                let (_, range) = owner.chunk_range(ChunkKind::Data)?;
                if !owner.data_chunks.agrees(range) {
                    return Err(corrupt("incorrect StringData chunk extent"));
                }
                Ok(Joined::NoEdges)
            }
            Brand::RegExp => {
                self.require_regexp(id, owner)?;
                Ok(Joined::NeedsRegExpValidation { owner: id })
            }
            Brand::Boxed => Ok(Joined::NoEdges),
        }
    }

    fn boundaries(
        &self,
        owner: ObjectId,
        length: u32,
        index: u32,
    ) -> Result<&Boundaries, StoreError> {
        let Some(Row::Chunk(Chunk {
            units,
            boundaries: Some(boundaries),
        })) = self
            .rows
            .get(&Key::Chunk(owner, ChunkKind::Iterator, index))
        else {
            return Err(corrupt("missing String Iterator cursor boundary chunk"));
        };
        if *units != expected_units(length, index) {
            return Err(corrupt(
                "invalid String Iterator cursor boundary chunk width",
            ));
        }
        Ok(boundaries)
    }

    fn verify_string_boundary(
        &self,
        owner: ObjectId,
        cursor: StringCursor,
    ) -> Result<(), StoreError> {
        if cursor.offset == 0 || cursor.offset == cursor.length {
            return Ok(());
        }
        let number = cursor.offset / CHUNK_UNITS;
        let index = cursor.offset % CHUNK_UNITS;
        let current = self.boundaries(owner, cursor.length, number)?;
        let split = if index == 0 {
            current.first_trailing
                && self
                    .boundaries(owner, cursor.length, number - 1)?
                    .last_leading
        } else {
            current.splits(index)
        };
        if split {
            return Err(corrupt("String Iterator cursor splits a surrogate pair"));
        }
        Ok(())
    }
}

impl Owner {
    fn chunk_range(&self, kind: ChunkKind) -> Result<(u32, Range<u32>), StoreError> {
        let (length, first) = match (kind, self.brand) {
            (ChunkKind::Data, Some(Brand::String(length))) => (length, 0),
            (ChunkKind::Iterator, Some(Brand::StringIterator)) => match self.string {
                Some(Some(cursor)) => (cursor.length, cursor.first_chunk),
                Some(None) => (0, 0),
                None => return Err(corrupt("missing String Iterator cursor")),
            },
            _ => return Err(corrupt("UTF-16 chunk has wrong owner brand")),
        };
        Ok((length, first..length.div_ceil(CHUNK_UNITS)))
    }
}

fn expected_units(length: u32, index: u32) -> usize {
    // Callers check the index belongs to the required positive extent.
    (length - index * CHUNK_UNITS).min(CHUNK_UNITS) as usize
}

fn regexp_probe_keys(owner: ObjectId) -> [PointKey; 7] {
    let point = |prefix: &[u8]| PointKey {
        space: Space::Heap,
        key: [prefix, &owner.to_bytes()].concat(),
    };
    let last_index = property_key(owner, regexp::LAST_INDEX);
    let [count, slot, position] = first_property_index_keys(owner, &last_index);
    [
        point(regexp::HEADER_PREFIX),
        point(regexp::SOURCE_PREFIX),
        enumerable_key(last_index.clone()),
        last_index,
        count,
        slot,
        position,
    ]
}

fn misplaced_last_index(key: &PointKey, record: &[u8]) -> Result<Option<ObjectId>, StoreError> {
    if key.space != Space::Heap || key.key.first() != Some(&SLOT) {
        return Ok(None);
    }
    let Some([STRING_PROPERTY_PREFIX, name @ ..]) = record.get(8..) else {
        return Ok(None);
    };
    if !name.iter().copied().eq(regexp::LAST_INDEX
        .iter()
        .flat_map(|unit| unit.to_be_bytes()))
    {
        return Ok(None);
    }
    let (owner, position) = key.key[1..]
        .split_at_checked(8)
        .ok_or_else(|| corrupt("short lastIndex slot key"))?;
    let owner = ObjectId::read(owner)?;
    Ok((u64_record(position)? != 0).then_some(owner))
}

#[cfg(test)]
mod tests;
