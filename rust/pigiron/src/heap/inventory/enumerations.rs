//! Present-point checks for suspended for-in enumerations.

use std::collections::{HashMap, HashSet};

use super::{corrupt, u32_record, u64_record, value_edge, InventoryPoint, PointEdge, PointRole};
use crate::{
    compiler::ScriptProfile,
    heap::{
        continuation::InventorySlotPayload,
        for_in::{self, ForInCursor, ForInOwner, MAX_ACTIVATION_NAME_BYTES, MAX_KEYS},
    },
    store::StoreError,
};

pub(super) enum Record<'a> {
    Cursor(ForInCursor, ForInOwner),
    Snapshot {
        level: u32,
        slot: u32,
        name: &'a [u8],
    },
    Visit {
        slot: u32,
        name: &'a [u8],
    },
    Seen {
        name: &'a [u8],
        slot: u32,
    },
}

pub(super) fn nonzero(bytes: &[u8]) -> Result<u64, StoreError> {
    let id = u64_record(bytes)?;
    if id == 0 {
        return Err(corrupt("zero for-in identity"));
    }
    Ok(id)
}

fn slot(bytes: &[u8]) -> Result<u32, StoreError> {
    let slot = u32_record(bytes)?;
    if slot >= MAX_KEYS {
        return Err(corrupt("for-in name index exceeds bounds"));
    }
    Ok(slot)
}

pub(super) fn classify<'a>(
    key: &'a [u8],
    bytes: &'a [u8],
    profile: ScriptProfile,
) -> Result<Option<(PointRole, Record<'a>)>, StoreError> {
    for prefix in [
        for_in::CURSOR,
        for_in::SNAPSHOT,
        for_in::VISIT,
        for_in::SEEN,
    ] {
        let Some(key) = key.strip_prefix(prefix) else {
            continue;
        };
        let (id, suffix) = key
            .split_at_checked(8)
            .ok_or_else(|| corrupt("short for-in key"))?;
        let id = nonzero(id)?;
        let name_record = match prefix {
            for_in::CURSOR => {
                if !suffix.is_empty() {
                    return Err(corrupt("invalid for-in cursor key"));
                }
                let (cursor, owner) = ForInCursor::decode(id, bytes, profile)?;
                let edges = value_edge(cursor.object.clone()).into_iter().collect();
                return Ok(Some((
                    PointRole::ForInCursor { id, edges },
                    Record::Cursor(cursor, owner),
                )));
            }
            for_in::SNAPSHOT => {
                let (level, index) = suffix
                    .split_at_checked(4)
                    .ok_or_else(|| corrupt("short for-in snapshot key"))?;
                let level = u32_record(level)?;
                if level == 0 || level > for_in::MAX_LEVELS {
                    return Err(corrupt("invalid for-in snapshot level"));
                }
                for_in::legal_name(bytes)?;
                Record::Snapshot {
                    level,
                    slot: slot(index)?,
                    name: bytes,
                }
            }
            for_in::VISIT => {
                for_in::legal_name(bytes)?;
                Record::Visit {
                    slot: slot(suffix)?,
                    name: bytes,
                }
            }
            for_in::SEEN => {
                for_in::legal_name(suffix)?;
                Record::Seen {
                    name: suffix,
                    slot: slot(bytes)?,
                }
            }
            _ => unreachable!("known for-in point prefix"),
        };
        return Ok(Some((PointRole::ForInName { id }, name_record)));
    }
    Ok(None)
}

#[derive(Default)]
struct Enumeration<'a> {
    cursor: Option<(usize, &'a ForInCursor, ForInOwner)>,
    names: Vec<(usize, &'a Record<'a>)>,
}

impl Enumeration<'_> {
    fn select_names(&self, cursor: &ForInCursor, unresolved: &mut [bool]) -> (Vec<usize>, bool) {
        let mut membership = HashMap::new();
        let mut snapshots = HashMap::new();
        let mut visits = HashSet::new();
        for &(point, record) in &self.names {
            match *record {
                Record::Seen { name, slot } => {
                    membership.insert((name, slot), point);
                }
                Record::Snapshot { level, slot, name }
                    if level == cursor.levels && slot < cursor.snapshot_count =>
                {
                    let first = snapshots.entry(name).or_insert(point);
                    if *first != point {
                        unresolved[*first] = true;
                        unresolved[point] = true;
                    }
                }
                _ => {}
            }
        }
        let mut snapshot_count = 0;
        let mut snapshot_bytes = 0u64;
        let mut visited_bytes = 0u64;
        let mut selected = Vec::new();
        for &(point, record) in &self.names {
            match *record {
                Record::Snapshot { level, slot, name }
                    if level == cursor.levels
                        && slot < cursor.snapshot_count
                        && !unresolved[point] =>
                {
                    snapshot_count += 1;
                    snapshot_bytes += name.len() as u64;
                    selected.push(point);
                }
                Record::Visit { slot, name } if slot < cursor.visited_count => {
                    if let Some(&seen) = membership.get(&(name, slot)) {
                        visits.insert(seen);
                        visited_bytes += name.len() as u64;
                        selected.extend([point, seen]);
                    } else {
                        unresolved[point] = true;
                    }
                }
                Record::Seen { .. } => {}
                _ => unresolved[point] = true,
            }
        }
        for &point in membership.values() {
            unresolved[point] |= !visits.contains(&point);
        }
        let complete = snapshot_count == cursor.snapshot_count
            && snapshot_bytes == u64::from(cursor.snapshot_bytes)
            && visits.len() == cursor.visited_count as usize
            && visited_bytes == u64::from(cursor.visited_bytes)
            && selected.len() == self.names.len();
        (selected, complete)
    }
}

pub(super) fn select(
    roles: &[InventoryPoint<'_>],
    valid_slots: &HashSet<usize>,
    unresolved: &mut [bool],
    value_exists: impl Fn(&PointEdge) -> bool,
) -> HashMap<usize, Vec<usize>> {
    let mut enumerations = HashMap::<u64, Enumeration<'_>>::new();
    let mut floor = 0;
    for (point, (_, role, details)) in roles.iter().enumerate() {
        match (&details.enumeration, role) {
            (Some(Record::Cursor(cursor, owner)), PointRole::ForInCursor { id, .. }) => {
                enumerations.entry(*id).or_default().cursor = Some((point, cursor, *owner));
            }
            (Some(record), PointRole::ForInName { id }) => {
                enumerations
                    .entry(*id)
                    .or_default()
                    .names
                    .push((point, record));
            }
            (_, PointRole::ForInAllocationFloor(last)) => floor = *last,
            _ => {}
        }
    }
    let mut adjacency = HashMap::new();
    let mut linked = HashSet::new();
    let mut frame_totals = HashMap::<_, (u64, Vec<usize>)>::new();
    for (point, (_, _, details)) in roles.iter().enumerate() {
        let Some(super::FrameRecord::Slot(slot)) = &details.frame else {
            continue;
        };
        let InventorySlotPayload::ForIn(link) = &slot.payload else {
            continue;
        };
        let cursor = enumerations
            .get(&link.enumeration)
            .and_then(|state| state.cursor);
        match cursor {
            Some((cursor_point, cursor, owner))
                if valid_slots.contains(&point)
                    && owner == ForInOwner::Suspended(slot.frame, slot.index)
                    && cursor.acquire_offset == link.acquire_offset
                    && link.enumeration <= floor =>
            {
                let total = frame_totals.entry(slot.frame.0).or_default();
                total.0 += cursor.name_bytes() as u64;
                total.1.push(point);
                linked.insert(cursor_point);
                adjacency.insert(point, vec![cursor_point]);
            }
            _ => unresolved[point] = true,
        }
    }
    for (bytes, slots) in frame_totals.into_values() {
        if bytes > MAX_ACTIVATION_NAME_BYTES as u64 {
            for point in slots {
                unresolved[point] = true;
            }
        }
    }
    for state in enumerations.into_values() {
        if let Some((point, cursor, _)) = state.cursor.filter(|(point, ..)| linked.contains(point))
        {
            let (names, complete) = state.select_names(cursor, unresolved);
            let PointRole::ForInCursor { edges, .. } = &roles[point].1 else {
                unreachable!("enumeration cursor role");
            };
            unresolved[point] |= !complete || edges.iter().any(|edge| !value_exists(edge));
            adjacency.insert(point, names);
        } else {
            if let Some((point, ..)) = state.cursor {
                unresolved[point] = true;
            }
            for (point, _) in state.names {
                unresolved[point] = true;
            }
        }
    }
    for (point, targets) in &adjacency {
        if matches!(roles[*point].2.frame, Some(super::FrameRecord::Slot(_))) {
            unresolved[*point] |= unresolved[targets[0]];
        }
    }
    adjacency
}
