//! Disposable join image over one exact quiescent writer view.

use std::{
    collections::{BTreeMap, BTreeSet},
    ops::Bound,
};

use crate::heap::{
    continuation::{SuspendedForIn, SuspensionId},
    for_in::{allocation_key, MAX_ACTIVATION_NAME_BYTES},
    u64_record, Value,
};

use super::{
    super::{async_frames, generator_slots},
    *,
};

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) enum Key {
    Cursor(u64),
    Visit(u64, u32),
}

pub(crate) enum Joined {
    NoEdges,
    Cursor { id: u64, object: Value },
}

#[derive(Clone, Copy, Eq, Ord, PartialEq, PartialOrd)]
enum Owner {
    Async(u64),
    Generator(u64),
    AsyncGenerator(u64),
}

impl From<SuspensionId> for Owner {
    fn from(owner: SuspensionId) -> Self {
        match owner {
            SuspensionId::Async(id) => Self::Async(id.0),
            SuspensionId::Generator(id) => Self::Generator(u64::from_be_bytes(id.to_bytes())),
            SuspensionId::AsyncGenerator(id) => Self::AsyncGenerator(id.0),
        }
    }
}

#[derive(Clone, Copy, Eq, PartialEq)]
struct Link {
    owner: Owner,
    index: u32,
    offset: u32,
}

#[derive(Default)]
struct Names {
    indices: BTreeSet<u32>,
    bytes: u64,
}

impl Names {
    fn observe(&mut self, index: u32, name: &[u8]) -> Result<(), StoreError> {
        if !self.indices.insert(index) {
            return Err(corrupt("duplicate for-in name index"));
        }
        self.bytes += name.len() as u64;
        if self.bytes > MAX_ACTIVATION_NAME_BYTES as u64 {
            return Err(corrupt("for-in name table exceeds byte limit"));
        }
        Ok(())
    }

    fn agrees(&self, count: u32, bytes: u32) -> bool {
        self.indices.len() == count as usize
            && self.indices.last().copied() == count.checked_sub(1)
            && self.bytes == u64::from(bytes)
    }
}

#[derive(Default)]
struct Enumeration {
    cursor: Option<(ForInCursor, Link)>,
    slot: Option<Link>,
    snapshot: Names,
    snapshot_level: Option<u32>,
    snapshot_names: BTreeSet<Vec<u8>>,
    visited: Names,
    seen_bytes: u64,
}

#[derive(Default)]
struct Membership {
    visit: Option<Vec<u8>>,
    seen: Option<Vec<u8>>,
}

#[derive(Default)]
pub(crate) struct Image {
    allocation: Option<u64>,
    rows: BTreeSet<Key>,
    enumerations: BTreeMap<u64, Enumeration>,
    memberships: BTreeMap<(u64, u32), Membership>,
    frame_bytes: BTreeMap<Owner, u64>,
}

impl Image {
    pub(crate) fn observe(&mut self, key: &PointKey, record: &[u8]) -> Result<(), StoreError> {
        if *key == allocation_key() {
            let last = u64_record(record)?;
            if last == 0 || self.allocation.replace(last).is_some() {
                return Err(corrupt("invalid for-in allocation watermark"));
            }
        } else if let Some(role) = decode_point(key, record)? {
            self.observe_enumeration(role)?;
        } else if key.space == Space::Execution && key.key.starts_with(b"script-async-for-in/") {
            if let Some(async_frames::Role::Slot {
                continuation,
                index,
                slot: async_frames::Slot::ForIn(link),
            }) = async_frames::decode_point(key, record)?
            {
                self.observe_slot(SuspensionId::Async(continuation), index, link)?;
            }
        } else if key.space == Space::Execution
            && (key.key.starts_with(b"script-generator-for-in/")
                || key.key.starts_with(b"script-async-generator-for-in/"))
        {
            if let Some(generator_slots::Role::Slot {
                owner,
                index,
                slot: async_frames::Slot::ForIn(link),
            }) = generator_slots::decode_point(key, record)?
            {
                self.observe_slot(owner, index, link)?;
            }
        }
        Ok(())
    }

    fn entry(&mut self, id: u64) -> &mut Enumeration {
        self.rows.insert(Key::Cursor(id));
        self.enumerations.entry(id).or_default()
    }

    fn observe_slot(
        &mut self,
        owner: SuspensionId,
        index: u32,
        slot: SuspendedForIn,
    ) -> Result<(), StoreError> {
        let link = Link {
            owner: owner.into(),
            index,
            offset: slot.acquire_offset,
        };
        if self.entry(slot.enumeration).slot.replace(link).is_some() {
            return Err(corrupt("for-in cursor selected by multiple slots"));
        }
        Ok(())
    }

    fn observe_enumeration(&mut self, role: Role<'_>) -> Result<(), StoreError> {
        match role {
            Role::Cursor { cursor, owner } => {
                let (owner, index) = match owner {
                    ForInOwner::Suspended(id, index) => (SuspensionId::Async(id), index),
                    ForInOwner::Generator(id, index) => (SuspensionId::Generator(id), index),
                    ForInOwner::AsyncGenerator(id, index) => {
                        (SuspensionId::AsyncGenerator(id), index)
                    }
                    ForInOwner::Active => {
                        return Err(corrupt("active for-in cursor at quiescence"))
                    }
                };
                let link = Link {
                    owner: owner.into(),
                    index,
                    offset: cursor.acquire_offset,
                };
                let bytes = cursor.name_bytes() as u64;
                if self
                    .entry(cursor.id)
                    .cursor
                    .replace((cursor, link))
                    .is_some()
                {
                    return Err(corrupt("duplicate for-in cursor"));
                }
                let total = self.frame_bytes.entry(link.owner).or_default();
                *total += bytes;
                if *total > MAX_ACTIVATION_NAME_BYTES as u64 {
                    return Err(corrupt("for-in activation exceeds name byte limit"));
                }
            }
            Role::Snapshot {
                id,
                level,
                index,
                name,
            } => {
                let enumeration = self.entry(id);
                if enumeration.snapshot_level.is_some_and(|old| old != level) {
                    return Err(corrupt("for-in snapshots span multiple levels"));
                }
                enumeration.snapshot_level = Some(level);
                enumeration.snapshot.observe(index, name)?;
                if !enumeration.snapshot_names.insert(name.to_vec()) {
                    return Err(corrupt("duplicate for-in snapshot name"));
                }
            }
            Role::Visit { id, index, name } => {
                self.entry(id).visited.observe(index, name)?;
                self.rows.insert(Key::Visit(id, index));
                self.memberships.entry((id, index)).or_default().visit = Some(name.to_vec());
            }
            Role::Seen { id, index, name } => {
                let enumeration = self.entry(id);
                enumeration.seen_bytes += name.len() as u64;
                if enumeration.seen_bytes > MAX_ACTIVATION_NAME_BYTES as u64 {
                    return Err(corrupt("for-in seen table exceeds byte limit"));
                }
                self.rows.insert(Key::Visit(id, index));
                let membership = self.memberships.entry((id, index)).or_default();
                if membership.seen.replace(name.to_vec()).is_some() {
                    return Err(corrupt("multiple names select a for-in visit index"));
                }
            }
        }
        Ok(())
    }

    pub(crate) fn next_key(&self, after: Option<Key>) -> Option<Key> {
        self.rows
            .range((
                after.map_or(Bound::Unbounded, Bound::Excluded),
                Bound::Unbounded,
            ))
            .next()
            .copied()
    }

    pub(crate) fn verify(&self, key: Key) -> Result<Joined, StoreError> {
        match key {
            Key::Cursor(id) => {
                let enumeration = self
                    .enumerations
                    .get(&id)
                    .ok_or_else(|| corrupt("missing for-in enumeration"))?;
                let (cursor, link) = enumeration
                    .cursor
                    .as_ref()
                    .ok_or_else(|| corrupt("missing for-in cursor"))?;
                if id > self.allocation.unwrap_or(0)
                    || enumeration.slot.as_ref() != Some(link)
                    || enumeration.snapshot_level
                        != (cursor.snapshot_count != 0).then_some(cursor.levels)
                    || !enumeration
                        .snapshot
                        .agrees(cursor.snapshot_count, cursor.snapshot_bytes)
                    || !enumeration
                        .visited
                        .agrees(cursor.visited_count, cursor.visited_bytes)
                    || enumeration.seen_bytes != u64::from(cursor.visited_bytes)
                {
                    return Err(corrupt(
                        "inconsistent for-in cursor, slot or name dimensions",
                    ));
                }
                Ok(Joined::Cursor {
                    id,
                    object: cursor.object.clone(),
                })
            }
            Key::Visit(id, index) => {
                let membership = self
                    .memberships
                    .get(&(id, index))
                    .ok_or_else(|| corrupt("missing for-in visit membership"))?;
                if membership.visit.is_none() || membership.visit != membership.seen {
                    return Err(corrupt("inconsistent for-in visit membership"));
                }
                Ok(Joined::NoEdges)
            }
        }
    }
}

#[cfg(test)]
mod tests;
