//! Native-68 byte views and sparse backing pages.
//!
//! A view selects its branded buffer, which owns each present page in its
//! extent. Absent pages are implicit zeroes. Staging retains no page bytes,
//! and verifying a view or page uses only exact bounded index probes.

use std::{
    collections::{btree_map::Entry, BTreeMap},
    ops::Bound::{Excluded, Unbounded},
};

use crate::{
    heap::{
        bytes::{PAGE_BYTES, PAGE_TAG},
        corrupt, Object, ObjectId, Uint8View,
    },
    store::{PointKey, Space, StoreError},
};

use super::objects::{self, Role};

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) enum Key {
    Header(ObjectId),
    Page(ObjectId, u32),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Joined {
    Buffer { owner: ObjectId, length: u32 },
    View { owner: ObjectId, buffer: ObjectId },
    Page { buffer: ObjectId, number: u32 },
}

enum Row {
    Buffer(u32),
    View(Uint8View),
    Page,
}

#[derive(Default)]
pub(crate) struct Image {
    rows: BTreeMap<Key, Row>,
}

impl Image {
    /// Stage only binary addresses and decoded header fields from one view.
    pub(crate) fn observe(&mut self, key: &PointKey, record: &[u8]) -> Result<bool, StoreError> {
        if key.space != Space::Heap
            || !matches!(
                (key.key.first(), record.first()),
                (Some(1), Some(5 | 6)) | (Some(&PAGE_TAG), _)
            )
        {
            return Ok(false);
        }
        let (key, row) = match objects::decode_point(key, record)? {
            Some(Role::Header {
                owner,
                brand: Object::ArrayBuffer(length),
                ..
            }) => (Key::Header(owner), Row::Buffer(length)),
            Some(Role::Header {
                owner,
                brand: Object::Uint8Array(view),
                ..
            }) => (Key::Header(owner), Row::View(view)),
            Some(Role::BinaryPage { buffer, number }) => (Key::Page(buffer, number), Row::Page),
            _ => unreachable!("matched binary record family"),
        };
        match self.rows.entry(key) {
            Entry::Vacant(slot) => {
                slot.insert(row);
                Ok(true)
            }
            Entry::Occupied(_) => Err(corrupt("duplicate binary relationship record")),
        }
    }

    pub(crate) fn next_key(&self, after: Option<Key>) -> Option<Key> {
        let start = after.map_or(Unbounded, Excluded);
        self.rows
            .range((start, Unbounded))
            .next()
            .map(|(&key, _)| key)
    }

    fn buffer_length(&self, buffer: ObjectId) -> Result<u32, StoreError> {
        match self.rows.get(&Key::Header(buffer)) {
            Some(Row::Buffer(length)) => Ok(*length),
            _ => Err(corrupt("missing or wrong-kind ArrayBuffer owner")),
        }
    }

    pub(crate) fn verify(&self, key: Key) -> Result<Joined, StoreError> {
        match (key, self.rows.get(&key)) {
            (Key::Header(owner), Some(Row::Buffer(length))) => Ok(Joined::Buffer {
                owner,
                length: *length,
            }),
            (Key::Header(owner), Some(Row::View(view))) => {
                if !view.fits_buffer(self.buffer_length(view.buffer)?) {
                    return Err(corrupt("Uint8Array view extends past its buffer"));
                }
                Ok(Joined::View {
                    owner,
                    buffer: view.buffer,
                })
            }
            (Key::Page(buffer, number), Some(Row::Page)) => {
                let length = self.buffer_length(buffer)?;
                if u64::from(number) * u64::from(PAGE_BYTES) >= u64::from(length) {
                    return Err(corrupt("present binary page lies outside its buffer"));
                }
                Ok(Joined::Page { buffer, number })
            }
            _ => Err(corrupt("unknown binary relationship record")),
        }
    }
}

#[cfg(test)]
mod tests;
