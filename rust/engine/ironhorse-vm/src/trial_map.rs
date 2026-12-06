//! Experimental native storage seam for append-ordered strong Maps.
//! Keys are Number or object identity. Entry slots cannot hold chunk offsets.
pub mod successor;

use std::cell::Cell;
use std::collections::BTreeMap;
use std::rc::Rc;

use crate::bulk::CollKey;
use crate::{Kind, Payload, Slot};

pub type TrialMapKey = [u8; 9];

pub fn trial_map_key(slot: Slot) -> Option<TrialMapKey> {
    let class = match (slot.kind, slot.value) {
        (Kind::Integer, Payload::Integer(n)) => CollKey::Number(f64::from(n).to_bits()),
        (Kind::Number, Payload::Number(n)) => {
            let bits = if n == 0.0 {
                0
            } else {
                crate::value::canonicalize_nan(n).to_bits()
            };
            CollKey::Number(bits)
        }
        (Kind::Reference, Payload::Reference(index)) => CollKey::Reference(index),
        _ => return None,
    };
    key_of_class(class)
}

fn key_of_class(class: CollKey) -> Option<TrialMapKey> {
    let (tag, payload) = match class {
        CollKey::Number(bits) => (0, bits),
        CollKey::Reference(index) => (1, u64::from(index.0)),
        _ => return None,
    };
    let mut bytes = [tag; 9];
    bytes[1..].copy_from_slice(&payload.to_be_bytes());
    Some(bytes)
}

pub fn trial_map_value_allowed(value: Slot) -> bool {
    matches!(
        (value.kind, value.value),
        (Kind::Integer, Payload::Integer(_))
            | (Kind::Number, Payload::Number(_))
            | (Kind::Boolean, Payload::Boolean(_))
            | (Kind::Null | Kind::Undefined, Payload::None)
            | (Kind::Reference, Payload::Reference(_))
    )
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TrialMapHeader {
    pub owner: u32,
    pub count: u32,
    pub table_length: u32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TrialMapRow {
    pub ordinal: u32,
    pub key: Slot,
    pub value: Slot,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TrialMapUpdate {
    pub header: TrialMapHeader,
    pub rows: Vec<TrialMapRow>,
}

/// Bound current-generation store for indexed Maps. Like the lazy slot arena,
/// a store adapter unwinds through its fault boundary on an operational error.
/// `None` from `by_key` denotes an authoritative absence.
pub trait TrialMapSource {
    fn by_key(&self, owner: u32, key: TrialMapKey) -> Option<TrialMapRow>;
    fn by_ordinal(&self, owner: u32, ordinal: u32) -> TrialMapRow;
    fn order_block(&self, owner: u32, first: u32, count: u32) -> Vec<TrialMapRow>;
    fn visit_order(&self, owner: u32, visit: &mut dyn FnMut(TrialMapRow));
}

pub(crate) struct TrialMap {
    owner: u32,
    source: Rc<dyn TrialMapSource>,
    // One point result bridges the existing find/value_at interface.
    last: Cell<Option<TrialMapRow>>,
    // Host diagnostics only. Include overlay hits and misses that require no SQL.
    pub(crate) searches: Cell<u64>,
    committed_count: u32,
    // Both indexes cover edits since the last acknowledged checkpoint.
    keys: BTreeMap<TrialMapKey, u32>,
    edits: BTreeMap<u32, TrialMapRow>,
}

impl std::fmt::Debug for TrialMap {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TrialMap")
            .field("owner", &self.owner)
            .finish_non_exhaustive()
    }
}

impl TrialMap {
    pub(crate) fn new(header: TrialMapHeader, source: Rc<dyn TrialMapSource>) -> Self {
        Self {
            owner: header.owner,
            source,
            last: Cell::new(None),
            searches: Cell::new(0),
            committed_count: header.count,
            keys: BTreeMap::new(),
            edits: BTreeMap::new(),
        }
    }

    pub(crate) fn find(&self, key: Slot) -> Option<usize> {
        self.searches.set(self.searches.get().saturating_add(1));
        let key = trial_map_key(key)?;
        if let Some(&ordinal) = self.keys.get(&key) {
            return Some(ordinal as usize);
        }
        let row = self.source.by_key(self.owner, key)?;
        self.last.set(Some(row));
        Some(row.ordinal as usize)
    }

    pub(crate) fn at(&self, ordinal: u32) -> TrialMapRow {
        if let Some(&row) = self.edits.get(&ordinal) {
            return row;
        }
        if let Some(row) = self.last.get().filter(|row| row.ordinal == ordinal) {
            return row;
        }
        self.source.by_ordinal(self.owner, ordinal)
    }

    pub(crate) fn write(&mut self, row: TrialMapRow) {
        self.keys.insert(
            trial_map_key(row.key).expect("admitted trial key"),
            row.ordinal,
        );
        self.edits.insert(row.ordinal, row);
    }

    pub(crate) fn update(&self, count: usize, table_length: u32) -> Option<TrialMapUpdate> {
        (!self.edits.is_empty()).then(|| TrialMapUpdate {
            header: TrialMapHeader {
                owner: self.owner,
                count: count.try_into().expect("trial count"),
                table_length,
            },
            rows: self.edits.values().copied().collect(),
        })
    }

    pub(crate) fn visit_references(&self, visit: &mut dyn FnMut(crate::SlotIndex)) {
        let mut visited = 0;
        let mut visit_row = |row: TrialMapRow| {
            row.key.each_ref_slot(&mut *visit);
            row.value.each_ref_slot(&mut *visit);
        };
        self.source.visit_order(self.owner, &mut |original| {
            assert_eq!(original.ordinal, visited);
            visited += 1;
            visit_row(
                self.edits
                    .get(&original.ordinal)
                    .copied()
                    .unwrap_or(original),
            );
        });
        assert_eq!(
            visited, self.committed_count,
            "incomplete trial Map traversal"
        );
        for &appended in self.edits.range(visited..).map(|(_, row)| row) {
            visit_row(appended);
        }
    }

    pub(crate) fn edits_contain(&self, names: impl Fn(&Slot) -> bool) -> bool {
        self.edits
            .values()
            .any(|row| names(&row.key) || names(&row.value))
    }

    pub(crate) fn has_edits(&self) -> bool {
        !self.edits.is_empty()
    }

    pub(crate) fn acknowledge(&mut self, count: u32) {
        self.committed_count = count;
        self.edits.clear();
        self.keys.clear();
        self.last.set(None);
    }
}
