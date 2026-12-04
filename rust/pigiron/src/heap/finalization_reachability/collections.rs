//! Indexed companion checks for native strong Map and Set records.
//! The image covers roles supplied by its owning source projection. A checked
//! slot or iterator is local evidence and does not certify inventory closure.

use core::ops::Bound;
use std::collections::{btree_map::Entry, BTreeMap, BTreeSet};
use std::rc::Rc;

use pigiron_map_order_index::Node;

use super::{maps, objects, references::LocalNode, sets};
use crate::{
    heap::{corrupt, Object, ObjectId},
    store::{PointKey, Space, StoreError},
};

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) enum Kind {
    Map,
    Set,
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) enum Key {
    Header(ObjectId),
    Slot(Kind, ObjectId, u64, u64),
    Mask(Kind, ObjectId, u64, u8, u64),
    Iterator(Kind, ObjectId),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Joined {
    NoEdges,
    Entry {
        owner: ObjectId,
        key: Option<LocalNode>,
        value: Option<LocalNode>,
    },
    Iterator {
        owner: ObjectId,
        source: Option<ObjectId>,
    },
}

#[derive(Clone, Copy)]
struct Collection {
    kind: Kind,
    first: u64,
    next: u64,
    size: u64,
}

#[derive(Clone, Copy)]
enum Header {
    Collection(Collection),
    Iterator(Kind),
}

struct Candidate {
    canonical: Rc<[u8]>,
    key: Option<LocalNode>,
    value: Option<LocalNode>,
}

#[derive(Default)]
struct Slot {
    entry: Option<Candidate>,
    order: Option<Vec<u8>>,
}

#[derive(Default)]
struct Mask {
    expected: u16,
    actual: Option<u16>,
}

enum Row {
    Header(Header),
    Slot(Slot),
    Mask(Mask),
    Iterator(Option<(ObjectId, u64)>),
}

#[derive(Clone, Copy)]
struct Generation {
    kind: Kind,
    owner: ObjectId,
    first: u64,
}

impl Generation {
    fn slot(self, ordinal: u64) -> Key {
        Key::Slot(self.kind, self.owner, self.first, ordinal)
    }

    fn mask(self, node: Node) -> Key {
        Key::Mask(self.kind, self.owner, self.first, node.depth, node.prefix)
    }

    fn prefix(self) -> (Kind, ObjectId, u64) {
        (self.kind, self.owner, self.first)
    }
}

fn mask_path(ordinal: u64) -> impl Iterator<Item = (Node, u16)> {
    (0..16).map(move |depth| {
        let digit = (ordinal >> (4 * (15 - depth))) & 0xf;
        let prefix = if depth == 0 {
            0
        } else {
            ordinal >> (4 * (16 - depth))
        };
        (Node { depth, prefix }, 1 << digit)
    })
}

#[derive(Default)]
pub(crate) struct Image {
    rows: BTreeMap<Key, Row>,
    encoded_members: BTreeSet<(Kind, ObjectId, u64, Rc<[u8]>)>,
    counts: BTreeMap<(Kind, ObjectId, u64), u64>,
}

impl Image {
    /// Observe one logical record from the same authenticated source as all
    /// earlier records. True means this record also participates in the
    /// collection companion proof. Staging an entry updates 16 mask coordinates
    /// along its fixed-width path, including masks absent from the source.
    pub(crate) fn observe(&mut self, key: &PointKey, record: &[u8]) -> Result<bool, StoreError> {
        if key.space == Space::Heap && key.key.first() == Some(&1) {
            let Some(objects::Role::Header { owner, brand, .. }) =
                objects::decode_point(key, record)?
            else {
                return Ok(false);
            };
            let header = match brand {
                Object::IndexedMap(meta) => Header::Collection(Collection {
                    kind: Kind::Map,
                    first: meta.first,
                    next: meta.next,
                    size: meta.size,
                }),
                Object::Set(meta) => Header::Collection(Collection {
                    kind: Kind::Set,
                    first: meta.first,
                    next: meta.next,
                    size: meta.size,
                }),
                Object::MapIterator(_) => Header::Iterator(Kind::Map),
                Object::SetIterator(_) => Header::Iterator(Kind::Set),
                _ => return Ok(false),
            };
            self.insert_once(
                Key::Header(owner),
                Row::Header(header),
                "duplicate collection header",
            )?;
        } else if let Some(role) = maps::decode_point(key, record)? {
            self.observe_map(role)?;
        } else if let Some(role) = sets::decode_point(key, record)? {
            self.observe_set(role)?;
        } else {
            return Ok(false);
        }
        Ok(true)
    }

    fn observe_map(&mut self, role: maps::Role) -> Result<(), StoreError> {
        let kind = Kind::Map;
        match role {
            maps::Role::EntryCandidate {
                owner,
                generation,
                ordinal,
                key_bytes,
                key,
                value,
            } => self.insert_entry(
                Generation {
                    kind,
                    owner,
                    first: generation,
                },
                ordinal,
                Candidate {
                    canonical: key_bytes.into(),
                    key: key.map(Into::into),
                    value: value.map(Into::into),
                },
            ),
            maps::Role::Order {
                owner,
                generation,
                ordinal,
                key_bytes,
            } => self.insert_order(
                Generation {
                    kind,
                    owner,
                    first: generation,
                },
                ordinal,
                key_bytes,
            ),
            maps::Role::Mask {
                owner,
                generation,
                node,
                bits,
            } => self.insert_mask(
                Generation {
                    kind,
                    owner,
                    first: generation,
                },
                node,
                bits,
            ),
            maps::Role::IteratorCursor { owner, cursor } => self.insert_once(
                Key::Iterator(kind, owner),
                Row::Iterator(cursor.map(|c| (c.map, c.next))),
                "duplicate Map iterator cursor",
            ),
        }
    }

    fn observe_set(&mut self, role: sets::Role) -> Result<(), StoreError> {
        let kind = Kind::Set;
        match role {
            sets::Role::Member {
                owner,
                generation,
                ordinal,
                encoded_value,
                candidate,
            } => self.insert_entry(
                Generation {
                    kind,
                    owner,
                    first: generation,
                },
                ordinal,
                Candidate {
                    canonical: encoded_value.into(),
                    key: candidate.map(Into::into),
                    value: None,
                },
            ),
            sets::Role::Order {
                owner,
                generation,
                ordinal,
                encoded_value,
            } => self.insert_order(
                Generation {
                    kind,
                    owner,
                    first: generation,
                },
                ordinal,
                encoded_value,
            ),
            sets::Role::Mask {
                owner,
                generation,
                node,
                mask,
            } => self.insert_mask(
                Generation {
                    kind,
                    owner,
                    first: generation,
                },
                node,
                mask,
            ),
            sets::Role::Iterator { owner, cursor } => self.insert_once(
                Key::Iterator(kind, owner),
                Row::Iterator(cursor.map(|c| (c.set, c.next))),
                "duplicate Set iterator cursor",
            ),
        }
    }

    fn insert_once(
        &mut self,
        key: Key,
        row: Row,
        duplicate: &'static str,
    ) -> Result<(), StoreError> {
        match self.rows.entry(key) {
            Entry::Vacant(entry) => {
                entry.insert(row);
                Ok(())
            }
            Entry::Occupied(_) => Err(corrupt(duplicate)),
        }
    }

    fn slot(&mut self, key: Key) -> &mut Slot {
        let Row::Slot(slot) = self
            .rows
            .entry(key)
            .or_insert_with(|| Row::Slot(Slot::default()))
        else {
            unreachable!("slot key fixes its row kind");
        };
        slot
    }

    fn mask(&mut self, key: Key) -> &mut Mask {
        let Row::Mask(mask) = self
            .rows
            .entry(key)
            .or_insert_with(|| Row::Mask(Mask::default()))
        else {
            unreachable!("mask key fixes its row kind");
        };
        mask
    }

    fn insert_entry(
        &mut self,
        generation: Generation,
        ordinal: u64,
        candidate: Candidate,
    ) -> Result<(), StoreError> {
        let key = generation.slot(ordinal);
        if matches!(
            self.rows.get(&key),
            Some(Row::Slot(Slot { entry: Some(_), .. }))
        ) {
            return Err(corrupt("duplicate collection membership ordinal"));
        }
        let prefix = generation.prefix();
        let count = self
            .counts
            .get(&prefix)
            .copied()
            .unwrap_or(0)
            .checked_add(1)
            .ok_or_else(|| corrupt("collection membership count overflow"))?;
        let member = (
            prefix.0,
            prefix.1,
            prefix.2,
            Rc::clone(&candidate.canonical),
        );
        if !self.encoded_members.insert(member) {
            return Err(corrupt("duplicate canonical collection membership key"));
        }
        self.slot(key).entry = Some(candidate);
        self.counts.insert(prefix, count);
        for (node, bit) in mask_path(ordinal) {
            self.mask(generation.mask(node)).expected |= bit;
        }
        Ok(())
    }

    fn insert_order(
        &mut self,
        generation: Generation,
        ordinal: u64,
        canonical: Vec<u8>,
    ) -> Result<(), StoreError> {
        let slot = self.slot(generation.slot(ordinal));
        if slot.order.is_some() {
            return Err(corrupt("duplicate collection order row"));
        }
        slot.order = Some(canonical);
        Ok(())
    }

    fn insert_mask(
        &mut self,
        generation: Generation,
        node: Node,
        actual: u16,
    ) -> Result<(), StoreError> {
        let mask = self.mask(generation.mask(node));
        if mask.actual.is_some() {
            return Err(corrupt("duplicate collection mask row"));
        }
        mask.actual = Some(actual);
        Ok(())
    }

    /// Strict successor over observed and expected keys after staging ends.
    pub(crate) fn next_key(&self, after: Option<Key>) -> Option<Key> {
        let start = after.map_or(Bound::Unbounded, Bound::Excluded);
        self.rows
            .range((start, Bound::Unbounded))
            .next()
            .map(|(&key, _)| key)
    }

    fn collection(&self, owner: ObjectId, kind: Kind) -> Result<Collection, StoreError> {
        match self.rows.get(&Key::Header(owner)) {
            Some(Row::Header(Header::Collection(meta))) if meta.kind == kind => Ok(*meta),
            _ => Err(corrupt("missing or wrong collection owner brand")),
        }
    }

    /// Verify one indexed key. Mask verification is a single-coordinate check:
    /// the exact expected mask map was generated by staging each entry's path.
    pub(crate) fn verify(&self, key: Key) -> Result<Joined, StoreError> {
        let row = self
            .rows
            .get(&key)
            .ok_or_else(|| corrupt("unknown collection relationship key"))?;
        match (key, row) {
            (Key::Header(owner), Row::Header(Header::Collection(meta))) => {
                let generation = Generation {
                    kind: meta.kind,
                    owner,
                    first: meta.first,
                };
                if self.counts.get(&generation.prefix()).copied().unwrap_or(0) != meta.size {
                    return Err(corrupt("collection size disagrees with active membership"));
                }
                let root = generation.mask(Node {
                    depth: 0,
                    prefix: 0,
                });
                let root_present = matches!(
                    self.rows.get(&root),
                    Some(Row::Mask(Mask {
                        actual: Some(_),
                        ..
                    }))
                );
                if root_present != (meta.size != 0) {
                    return Err(corrupt("collection root mask disagrees with active size"));
                }
                Ok(Joined::NoEdges)
            }
            (Key::Header(owner), Row::Header(Header::Iterator(kind))) => {
                if !self.rows.contains_key(&Key::Iterator(*kind, owner)) {
                    return Err(corrupt("missing collection iterator cursor"));
                }
                Ok(Joined::NoEdges)
            }
            (Key::Slot(kind, owner, first, ordinal), Row::Slot(slot)) => {
                let meta = self.collection(owner, kind)?;
                let end = if first == meta.first {
                    meta.next
                } else {
                    meta.first
                };
                if first > meta.first || !(first..end).contains(&ordinal) {
                    return Err(corrupt("collection ordinal outside generation bounds"));
                }
                if first < meta.first {
                    return Ok(Joined::NoEdges);
                }
                let (Some(entry), Some(order)) = (&slot.entry, &slot.order) else {
                    return Err(corrupt("missing active collection entry or order row"));
                };
                if entry.canonical.as_ref() != order {
                    return Err(corrupt(
                        "active collection order disagrees with canonical key",
                    ));
                }
                let generation = Generation { kind, owner, first };
                for (node, _) in mask_path(ordinal) {
                    let valid = matches!(
                        self.rows.get(&generation.mask(node)),
                        Some(Row::Mask(Mask { expected, actual })) if Some(*expected) == *actual
                    );
                    if !valid {
                        return Err(corrupt("missing or incorrect active collection mask path"));
                    }
                }
                Ok(Joined::Entry {
                    owner,
                    key: entry.key,
                    value: entry.value,
                })
            }
            (Key::Mask(kind, owner, first, ..), Row::Mask(mask)) => {
                let meta = self.collection(owner, kind)?;
                if first > meta.first {
                    return Err(corrupt("collection mask belongs to a future generation"));
                }
                if first == meta.first
                    && mask.actual != (mask.expected != 0).then_some(mask.expected)
                {
                    return Err(corrupt("active collection mask disagrees with membership"));
                }
                Ok(Joined::NoEdges)
            }
            (Key::Iterator(kind, owner), Row::Iterator(cursor)) => {
                if !matches!(
                    self.rows.get(&Key::Header(owner)),
                    Some(Row::Header(Header::Iterator(actual))) if *actual == kind
                ) {
                    return Err(corrupt("missing or wrong collection iterator owner"));
                }
                if let Some((source, next)) = cursor {
                    if *next > self.collection(*source, kind)?.next {
                        return Err(corrupt(
                            "collection iterator cursor exceeds source frontier",
                        ));
                    }
                }
                Ok(Joined::Iterator {
                    owner,
                    source: cursor.map(|(source, _)| source),
                })
            }
            _ => unreachable!("collection key fixes its row kind"),
        }
    }
}

#[cfg(test)]
mod tests;
