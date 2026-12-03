//! Cross-point checks for the indexed Map and Map Iterator graph.

use std::{collections::HashMap, convert::Infallible};

use pigiron_map_order_index::{self as order_index, Mutation, Node};

use super::{
    companion, corrupt, u64_record, value_edge, value_edges, InventoryPoint, ObjectId, PointEdge,
    PointRole, ScriptProfile, StoreError, MAX_VALUE_BYTES,
};
use crate::heap::{
    indexed_map::{
        decode_entry_fields, decode_indexed_key, decode_map_mask, MapMetadata, ENTRY_PREFIX,
        MASK_PREFIX, ORDER_PREFIX,
    },
    map_iterator::{MapIteratorCursor, CURSOR_PREFIX},
};

pub(super) enum MapRecord<'a> {
    Header(MapMetadata),
    IteratorHeader,
    Cursor {
        owner: ObjectId,
        cursor: Option<MapIteratorCursor>,
    },
    Generation {
        owner: ObjectId,
        first: u64,
        point: GenerationPoint<'a>,
    },
}

impl MapRecord<'_> {
    pub(super) fn is_companion(&self) -> bool {
        matches!(self, Self::Cursor { .. } | Self::Generation { .. })
    }
}

pub(super) enum GenerationPoint<'a> {
    Entry { ordinal: u64, key: &'a [u8] },
    Order { ordinal: u64, key: &'a [u8] },
    Mask { node: Node, bits: u16 },
}

pub(super) fn classify<'a>(
    prefix: u8,
    key: &'a [u8],
    record: &'a [u8],
    profile: ScriptProfile,
) -> Result<Option<(PointRole, MapRecord<'a>)>, StoreError> {
    if !matches!(
        prefix,
        ENTRY_PREFIX | ORDER_PREFIX | MASK_PREFIX | CURSOR_PREFIX
    ) {
        return Ok(None);
    }
    let (owner, suffix) = key
        .split_at_checked(8)
        .ok_or_else(|| corrupt("short Map inventory key"))?;
    let owner = ObjectId::read(owner)?;
    if prefix == CURSOR_PREFIX {
        if !suffix.is_empty() {
            return Err(corrupt("invalid Map Iterator cursor key"));
        }
        let cursor = MapIteratorCursor::decode(record)?;
        let edges = cursor
            .iter()
            .map(|cursor| PointEdge::Object(cursor.map))
            .collect();
        return Ok(Some((
            companion(owner, edges),
            MapRecord::Cursor { owner, cursor },
        )));
    }

    let (generation, suffix) = suffix
        .split_at_checked(8)
        .ok_or_else(|| corrupt("missing Map inventory generation"))?;
    let first = u64_record(generation)?;
    let (point, edges) = match prefix {
        ENTRY_PREFIX => {
            let (ordinal, value) = decode_entry_fields(record)?;
            let mut edges = key_edge(suffix, profile)?.into_iter().collect::<Vec<_>>();
            edges.extend(value_edges(value, profile)?);
            (
                GenerationPoint::Entry {
                    ordinal,
                    key: suffix,
                },
                edges,
            )
        }
        ORDER_PREFIX => {
            let ordinal = u64_record(suffix)?;
            let edges = key_edge(record, profile)?.into_iter().collect();
            (
                GenerationPoint::Order {
                    ordinal,
                    key: record,
                },
                edges,
            )
        }
        MASK_PREFIX => {
            let (&depth, prefix) = suffix
                .split_first()
                .ok_or_else(|| corrupt("missing Map inventory mask depth"))?;
            let prefix = u64_record(prefix)?;
            if depth >= 16 || prefix >= 1 << (4 * depth) {
                return Err(corrupt("invalid Map inventory mask address"));
            }
            let bits = decode_map_mask(record)?;
            if bits == 0 {
                return Err(corrupt("empty Map inventory mask"));
            }
            (
                GenerationPoint::Mask {
                    node: Node { depth, prefix },
                    bits,
                },
                vec![],
            )
        }
        _ => unreachable!("Map record tag was checked"),
    };
    Ok(Some((
        companion(owner, edges),
        MapRecord::Generation {
            owner,
            first,
            point,
        },
    )))
}

fn key_edge(bytes: &[u8], profile: ScriptProfile) -> Result<Option<PointEdge>, StoreError> {
    if bytes.len() > MAX_VALUE_BYTES {
        return Err(corrupt("Map key exceeds inventory bounds"));
    }
    Ok(value_edge(decode_indexed_key(bytes, profile)?))
}

#[derive(Default)]
struct Pair<'a> {
    entry: Option<(usize, &'a [u8])>,
    order: Option<(usize, &'a [u8])>,
    duplicate: bool,
}

impl Pair<'_> {
    fn matches(&self) -> bool {
        matches!((self.entry, self.order), (Some((_, entry)), Some((_, order))) if entry == order)
            && !self.duplicate
    }

    fn points(&self) -> impl Iterator<Item = usize> {
        [self.entry, self.order]
            .map(|point| point.map(|(index, _)| index))
            .into_iter()
            .flatten()
    }
}

struct MapState<'a> {
    header: usize,
    metadata: MapMetadata,
    pairs: HashMap<u64, Pair<'a>>,
    masks: HashMap<(u8, u64), (usize, u16)>,
}

/// Select the validated Map companions of objects, including checks for every
/// present collection point without requiring a root path to its owner.
pub(super) fn select(
    points: &[InventoryPoint<'_>],
    unresolved: &mut [bool],
    has_target: impl Fn(&PointEdge) -> bool,
) -> Vec<(ObjectId, usize)> {
    let mut maps = HashMap::new();
    let mut iterators = HashMap::new();
    for (index, (_, role, details)) in points.iter().enumerate() {
        let PointRole::ObjectHeader { owner, .. } = role else {
            continue;
        };
        match &details.map {
            Some(MapRecord::Header(metadata)) => {
                maps.insert(
                    *owner,
                    MapState {
                        header: index,
                        metadata: *metadata,
                        pairs: HashMap::new(),
                        masks: HashMap::new(),
                    },
                );
            }
            Some(MapRecord::IteratorHeader) => {
                iterators.insert(*owner, index);
            }
            _ => {}
        }
    }

    let mut owned = Vec::new();
    for (index, (_, _, details)) in points.iter().enumerate() {
        match &details.map {
            Some(MapRecord::Generation {
                owner,
                first,
                point,
            }) => {
                if let Some(map) = maps.get_mut(owner) {
                    map.record(index, *first, point, unresolved);
                } else {
                    unresolved[index] = true;
                }
            }
            Some(MapRecord::Cursor { owner, cursor }) => {
                let has_owner = iterators.remove(owner).is_some();
                let source_exists = cursor.as_ref().is_none_or(|cursor| {
                    maps.get(&cursor.map)
                        .is_some_and(|source| cursor.next <= source.metadata.next)
                });
                unresolved[index] = !has_owner || !source_exists;
                if !unresolved[index] {
                    owned.push((*owner, index));
                }
            }
            _ => {}
        }
    }
    for &missing_cursor in iterators.values() {
        unresolved[missing_cursor] = true;
    }

    let mut selected_masks = vec![false; points.len()];
    for (owner, map) in maps {
        map.select(
            owner,
            points,
            unresolved,
            &has_target,
            &mut selected_masks,
            &mut owned,
        );
    }
    owned
}

impl<'a> MapState<'a> {
    fn record(
        &mut self,
        index: usize,
        first: u64,
        point: &GenerationPoint<'a>,
        unresolved: &mut [bool],
    ) {
        let active = first == self.metadata.first;
        let end = if active {
            self.metadata.next
        } else {
            self.metadata.first
        };
        if first > self.metadata.first {
            unresolved[index] = true;
            return;
        }
        match *point {
            GenerationPoint::Entry { ordinal, key } | GenerationPoint::Order { ordinal, key } => {
                if !(first..end).contains(&ordinal) {
                    unresolved[index] = true;
                } else if active {
                    let pair = self.pairs.entry(ordinal).or_default();
                    let half = if matches!(point, GenerationPoint::Entry { .. }) {
                        &mut pair.entry
                    } else {
                        &mut pair.order
                    };
                    if half.is_some() {
                        unresolved[index] = true;
                        pair.duplicate = true;
                    } else {
                        *half = Some((index, key));
                    }
                }
            }
            GenerationPoint::Mask { node, bits } if active => {
                self.masks.insert((node.depth, node.prefix), (index, bits));
            }
            GenerationPoint::Mask { .. } => {}
        }
    }

    fn select(
        &self,
        owner: ObjectId,
        points: &[InventoryPoint<'_>],
        unresolved: &mut [bool],
        has_target: &impl Fn(&PointEdge) -> bool,
        selected_masks: &mut [bool],
        owned: &mut Vec<(ObjectId, usize)>,
    ) {
        let mut pairs = 0;
        let mut path = Vec::with_capacity(16);
        for (&ordinal, pair) in &self.pairs {
            path.clear();
            let matching = pair.matches();
            pairs += u64::from(matching);
            // The generated index checks all bits on the path to a live ordinal.
            // Its proposed deletion edits are discarded.
            let indexed = matching
                && order_index::update(true, ordinal, Mutation::Delete, |node| {
                    Ok::<_, Infallible>(self.masks.get(&(node.depth, node.prefix)).map(
                        |&(index, bits)| {
                            path.push(index);
                            bits
                        },
                    ))
                })
                .is_ok();
            if indexed {
                for &mask in &path {
                    selected_masks[mask] = true;
                }
            }
            for index in pair.points() {
                if indexed {
                    owned.push((owner, index));
                    let PointRole::ObjectCompanion { edges, .. } = &points[index].1 else {
                        unreachable!("Map entries and order points are object companions");
                    };
                    unresolved[index] = !edges.iter().all(has_target);
                } else {
                    unresolved[index] = true;
                }
            }
        }

        let mut leaves = 0;
        for (&(depth, prefix), &(index, bits)) in &self.masks {
            let has_parent = depth == 0
                || self
                    .masks
                    .get(&(depth - 1, prefix >> 4))
                    .is_some_and(|&(_, parent)| parent & (1 << (prefix & 0xf)) != 0);
            let children = (0..16).filter(|digit| bits & (1 << digit) != 0);
            let children_exist = if depth == 15 {
                leaves += u64::from(bits.count_ones());
                children.into_iter().all(|digit| {
                    self.pairs
                        .get(&((prefix << 4) | digit))
                        .is_some_and(Pair::matches)
                })
            } else {
                children
                    .into_iter()
                    .all(|digit| self.masks.contains_key(&(depth + 1, (prefix << 4) | digit)))
            };
            unresolved[index] =
                !has_parent || !children_exist || (depth == 0 && self.metadata.size == 0);
            if selected_masks[index] {
                owned.push((owner, index));
            }
        }
        unresolved[self.header] = pairs != self.metadata.size
            || leaves != self.metadata.size
            || self.masks.contains_key(&(0, 0)) != (self.metadata.size != 0);
    }
}
