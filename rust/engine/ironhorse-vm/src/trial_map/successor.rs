//! Bounded, staged Map edits over an immutable, scoped source.

use std::collections::{BTreeMap, BTreeSet};
use std::convert::Infallible;
use std::ops::Bound::{Excluded, Included};
use std::rc::Rc;

use super::{trial_map_key, trial_map_value_allowed, TrialMapKey};
use crate::{Payload, Slot};

const TERMINAL: u64 = i64::MAX as u64;
pub(crate) const LIVE_CAP: u32 = 1_004_096;
pub(crate) const CALL_CAP: u32 = 4_096;
const PRIVATE_PER_EDIT: u64 = 1_024;
pub(crate) const PRIVATE_CAP: u64 = 4 * 1_024 * 1_024;
pub(crate) const DELTA_ROW_CAP: u64 = 2_048;
pub(crate) const DELTA_BYTE_CAP: u64 = 96 * 1_024;
pub(crate) const HISTORY_ROW_CAP: u64 = 4_194_304;
pub(crate) const HISTORY_BYTE_CAP: u64 = 260 * 1_024 * 1_024;
const DELETE_BYTES: u64 = 24;
const PUT_BYTES: u64 = 65;
const HEADER_BYTES: u64 = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Scope {
    pub namespace: u64,
    pub generation: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Header {
    pub owner: u32,
    pub scope: Scope,
    pub count: u32,
    pub next_ordinal: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Base {
    pub epoch: u64,
    pub header: Header,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Order {
    pub scope: Scope,
    pub ordinal: u64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Row {
    pub order: Order,
    pub canonical_key: TrialMapKey,
    pub key: Slot,
    pub value: Slot,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SourceFault {
    StaleBase,
    Unavailable,
    Corrupt,
}

/// Selects immutable base rows and their ordinal neighbors.
///
/// A source for reference publication validates each reference position in a
/// selected row against its committed heap before returning the row. Neighbor
/// seeks return orders alone and do not validate or load entry payloads.
pub trait Source {
    fn by_key(&self, base: Base, key: TrialMapKey) -> Result<Option<Row>, SourceFault>;
    fn at_or_after(&self, base: Base, q: u64) -> Result<Option<Row>, SourceFault>;
    fn predecessor(&self, base: Base, ordinal: u64) -> Result<Option<Order>, SourceFault>;
    fn successor(&self, base: Base, ordinal: u64) -> Result<Option<Order>, SourceFault>;
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Edit {
    Set { key: Slot, value: Slot },
    Delete { key: Slot },
    Clear,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    Replaced,
    Inserted,
    Deleted(bool),
    Cleared(bool),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    Owner,
    Header,
    Key,
    Value,
    Cursor,
    Calls,
    Capacity,
    Counter,
    PrivateBudget,
    DeltaRows,
    DeltaBytes,
    HistoryRows,
    HistoryBytes,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error<E> {
    Refused(Refusal),
    Source(SourceFault),
    Admission(E),
}

impl<E> From<Refusal> for Error<E> {
    fn from(reason: Refusal) -> Self {
        Self::Refused(reason)
    }
}

impl<E> From<SourceFault> for Error<E> {
    fn from(fault: SourceFault) -> Self {
        Self::Source(fault)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Inventory {
    pub rows: u64,
    pub bytes: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Delta {
    pub base: Base,
    pub header: Header,
    pub deletes: Vec<Order>,
    pub puts: Vec<Row>,
}

#[derive(Clone, Copy)]
enum Point {
    BaseReplacement(u64),
    Append { ordinal: u64, tombstone: bool },
    Tombstone,
}

#[derive(Default)]
struct Roots {
    points: BTreeMap<TrialMapKey, Point>,
    replacements: BTreeMap<u64, Row>,
    deletes: BTreeSet<u64>,
    appends: BTreeMap<u64, Row>,
    masks: BTreeMap<u64, u64>,
}

impl Roots {
    fn mask_end(&self, q: u64) -> Option<u64> {
        self.masks
            .range(..=q)
            .next_back()
            .map(|(_, &end)| end)
            .filter(|&end| q < end)
    }

    fn counts(&self) -> Counts {
        Counts {
            deletes: self.deletes.len() as u64,
            replacements: self.replacements.len() as u64,
            appends: self.appends.len() as u64,
        }
    }
}

struct Owner {
    base: Base,
    header: Header,
    roots: Roots,
}

#[derive(Clone, Copy)]
enum Selected {
    Base(Row),
    Append { row: Row, tombstone: bool },
}

impl Selected {
    fn row(self) -> Row {
        match self {
            Self::Base(row) | Self::Append { row, .. } => row,
        }
    }
}

#[derive(Clone, Copy, Default)]
struct Counts {
    deletes: u64,
    replacements: u64,
    appends: u64,
}

impl Counts {
    fn puts(self) -> u64 {
        self.replacements + self.appends
    }

    fn dirty(self, header: Header, base: Base) -> bool {
        header != base.header || self.deletes != 0 || self.puts() != 0
    }
}

#[derive(Default)]
struct Totals {
    deletes: u64,
    appends: u64,
    rows: u64,
    bytes: u64,
}

impl Totals {
    fn add(&mut self, counts: Counts, header: Header, base: Base) {
        // Each quantity is bounded by a constant number of actions per call.
        self.deletes += counts.deletes;
        self.appends += counts.appends;
        self.rows += counts.deletes + counts.puts();
        self.bytes += counts.deletes * DELETE_BYTES + counts.puts() * PUT_BYTES;
        if counts.dirty(header, base) {
            self.bytes += HEADER_BYTES;
        }
    }

    fn project(self, inventory: Inventory) -> Result<Inventory, Refusal> {
        if self.rows > DELTA_ROW_CAP {
            return Err(Refusal::DeltaRows);
        }
        if self.bytes > DELTA_BYTE_CAP {
            return Err(Refusal::DeltaBytes);
        }
        let rows = inventory
            .rows
            .checked_sub(self.deletes)
            .and_then(|rows| rows.checked_add(self.appends))
            .filter(|&rows| rows <= HISTORY_ROW_CAP)
            .ok_or(Refusal::HistoryRows)?;
        let bytes = inventory
            .bytes
            .checked_sub(self.deletes * PUT_BYTES)
            .and_then(|bytes| bytes.checked_add(self.appends * PUT_BYTES))
            .filter(|&bytes| bytes <= HISTORY_BYTE_CAP)
            .ok_or(Refusal::HistoryBytes)?;
        Ok(Inventory { rows, bytes })
    }
}

struct Mask {
    start: u64,
    end: u64,
    left: Option<u64>,
    right: Option<u64>,
}

impl Mask {
    fn prepare(roots: &Roots, start: u64, end: u64) -> Result<Self, SourceFault> {
        let left = roots
            .masks
            .range(..=start)
            .next_back()
            .filter(|(_, prior_end)| **prior_end >= start);
        let mut right_runs = roots.masks.range((Excluded(start), Included(end)));
        let right = right_runs.next();
        // Nearest physical neighbors can touch one run on each side only.
        if right_runs.next().is_some() {
            return Err(SourceFault::Corrupt);
        }
        Ok(Self {
            start: left.map_or(start, |(&start, _)| start),
            end: end
                .max(left.map_or(end, |(_, &end)| end))
                .max(right.map_or(end, |(_, &end)| end)),
            left: left.map(|(&start, _)| start),
            right: right.map(|(&start, _)| start),
        })
    }

    fn apply(self, roots: &mut Roots) {
        if let Some(left) = self.left {
            roots.masks.remove(&left);
        }
        if let Some(right) = self.right {
            roots.masks.remove(&right);
        }
        roots.masks.insert(self.start, self.end);
    }
}

enum Change {
    ReplaceBase(Row),
    PutAppend { row: Row, tombstone: bool },
    DeleteBase { row: Row, mask: Option<Mask> },
    DeleteAppend { row: Row, tombstone: bool },
    Clear,
}

struct Plan {
    header: Header,
    counts: Counts,
    change: Option<Change>,
    effect: Effect,
    debit: u64,
}

/// Canonical tagged Number or non-null object identity for reference publication.
pub fn reference_key(slot: Slot) -> Option<TrialMapKey> {
    if matches!(slot.value, Payload::Reference(index) if index.is_null()) {
        return None;
    }
    trial_map_key(slot)
}

/// Fixed-width guest values admitted by the durable primitive profiles.
pub fn primitive_value_allowed(slot: Slot) -> bool {
    trial_map_value_allowed(slot) && slot.kind != crate::Kind::Reference
}

/// Fixed-width guest values admitted by reference publication.
pub fn reference_value_allowed(slot: Slot) -> bool {
    trial_map_value_allowed(slot)
        && !matches!(slot.value, Payload::Reference(index) if index.is_null())
}

fn canonical_entry(slot: Slot) -> bool {
    slot.next.is_null()
        && slot.id == 0
        && slot.flag == 0
        && !matches!(slot.value, Payload::Number(n)
            if n.to_bits() != crate::value::canonicalize_nan(n).to_bits())
}

enum Input {
    Set {
        canonical: TrialMapKey,
        key: Slot,
        value: Slot,
    },
    Delete(TrialMapKey),
    Clear,
}

impl Input {
    fn validate(edit: Edit, mode: Mode) -> Result<Self, Refusal> {
        match edit {
            Edit::Set { key, value } => {
                let canonical = mode.key(key)?;
                if !reference_value_allowed(value) {
                    return Err(Refusal::Value);
                }
                let key = match key.value {
                    Payload::Number(n) if n == 0.0 => Slot::number(0.0),
                    _ => Slot::of(key.kind, key.value),
                };
                Ok(Self::Set {
                    canonical,
                    key,
                    value: Slot::of(value.kind, value.value),
                })
            }
            Edit::Delete { key } => Ok(Self::Delete(mode.key(key)?)),
            Edit::Clear => Ok(Self::Clear),
        }
    }
}

impl Owner {
    fn uses_base(&self) -> bool {
        self.header.scope == self.base.header.scope
    }

    fn check_order(&self, order: Order) -> Result<(), SourceFault> {
        if order.scope != self.base.header.scope || order.ordinal >= self.base.header.next_ordinal {
            return Err(SourceFault::Corrupt);
        }
        Ok(())
    }

    fn check_row(&self, row: Row, mode: Mode) -> Result<(), SourceFault> {
        self.check_order(row.order)?;
        if self.base.header.count == 0
            || !canonical_entry(row.key)
            || matches!(row.key.value, Payload::Number(n) if n.to_bits() == (-0.0_f64).to_bits())
            || !canonical_entry(row.value)
            || mode.key(row.key) != Ok(row.canonical_key)
            || !reference_value_allowed(row.value)
            || (mode.primitive_values_only() && !primitive_value_allowed(row.value))
            || (mode != Mode::Point && self.roots.mask_end(row.order.ordinal).is_some())
        {
            return Err(SourceFault::Corrupt);
        }
        Ok(())
    }

    fn select(
        &self,
        source: &dyn Source,
        key: TrialMapKey,
        mode: Mode,
    ) -> Result<Option<Selected>, SourceFault> {
        let roots = &self.roots;
        match roots.points.get(&key).copied() {
            Some(Point::BaseReplacement(ordinal)) => {
                Ok(Some(Selected::Base(roots.replacements[&ordinal])))
            }
            Some(Point::Append { ordinal, tombstone }) => Ok(Some(Selected::Append {
                row: roots.appends[&ordinal],
                tombstone,
            })),
            Some(Point::Tombstone) => Ok(None),
            None if !self.uses_base() => Ok(None),
            None => {
                let Some(row) = source.by_key(self.base, key)? else {
                    return Ok(None);
                };
                self.check_row(row, mode)?;
                if row.canonical_key != key
                    || roots.replacements.contains_key(&row.order.ordinal)
                    || roots.deletes.contains(&row.order.ordinal)
                {
                    return Err(SourceFault::Corrupt);
                }
                Ok(Some(Selected::Base(row)))
            }
        }
    }

    fn next_base(
        &self,
        source: &dyn Source,
        q: u64,
        mode: Mode,
    ) -> Result<Option<Row>, SourceFault> {
        let bound = self.roots.mask_end(q).unwrap_or(q);
        if !self.uses_base()
            || self.base.header.count == 0
            || bound >= self.base.header.next_ordinal
        {
            return Ok(None);
        }
        let Some(row) = source.at_or_after(self.base, bound)? else {
            return Ok(None);
        };
        self.check_row(row, mode)?;
        if row.order.ordinal < bound {
            return Err(SourceFault::Corrupt);
        }
        match self.roots.points.get(&row.canonical_key) {
            Some(Point::BaseReplacement(ordinal)) if *ordinal == row.order.ordinal => {
                Ok(Some(self.roots.replacements[ordinal]))
            }
            None if !self.roots.replacements.contains_key(&row.order.ordinal) => Ok(Some(row)),
            _ => Err(SourceFault::Corrupt),
        }
    }

    fn deletion_mask(&self, source: &dyn Source, ordinal: u64) -> Result<Mask, SourceFault> {
        let start = match source.predecessor(self.base, ordinal)? {
            Some(order) => {
                self.check_order(order)?;
                if order.ordinal >= ordinal {
                    return Err(SourceFault::Corrupt);
                }
                // A validated live ordinal is strictly below TERMINAL.
                order.ordinal + 1
            }
            None => 0,
        };
        let end = match source.successor(self.base, ordinal)? {
            Some(order) => {
                self.check_order(order)?;
                if order.ordinal <= ordinal {
                    return Err(SourceFault::Corrupt);
                }
                order.ordinal
            }
            None => self.base.header.next_ordinal,
        };
        Mask::prepare(&self.roots, start, end)
    }

    fn plan<E>(&self, source: &dyn Source, input: Input, mode: Mode) -> Result<Plan, Error<E>> {
        let mut header = self.header;
        let mut counts = self.roots.counts();
        let (change, effect, debit) = match input {
            Input::Set {
                canonical,
                key,
                value,
            } => match self.select(source, canonical, mode)? {
                Some(Selected::Base(row)) => {
                    if !self.roots.replacements.contains_key(&row.order.ordinal) {
                        counts.replacements += 1;
                    }
                    (
                        Some(Change::ReplaceBase(Row { value, ..row })),
                        Effect::Replaced,
                        32_797,
                    )
                }
                Some(Selected::Append { row, tombstone }) => (
                    Some(Change::PutAppend {
                        row: Row { value, ..row },
                        tombstone,
                    }),
                    Effect::Replaced,
                    32_797,
                ),
                None => {
                    let order = Order {
                        scope: header.scope,
                        ordinal: header.next_ordinal,
                    };
                    header.next_ordinal = order
                        .ordinal
                        .checked_add(1)
                        .filter(|&next| next <= TERMINAL)
                        .ok_or(Refusal::Counter)?;
                    header.count = header
                        .count
                        .checked_add(1)
                        .filter(|&count| count <= LIVE_CAP)
                        .ok_or(Refusal::Capacity)?;
                    counts.appends += 1;
                    let row = Row {
                        order,
                        canonical_key: canonical,
                        key,
                        value,
                    };
                    let tombstone =
                        matches!(self.roots.points.get(&canonical), Some(Point::Tombstone));
                    (
                        Some(Change::PutAppend { row, tombstone }),
                        Effect::Inserted,
                        49_201,
                    )
                }
            },
            Input::Delete(key) => match self.select(source, key, mode)? {
                None => (None, Effect::Deleted(false), 16_393),
                Some(selected) => {
                    header.count = header.count.checked_sub(1).ok_or(SourceFault::Corrupt)?;
                    let change = match selected {
                        Selected::Base(row) => {
                            let ordinal = row.order.ordinal;
                            let mask = if mode == Mode::Point {
                                None
                            } else {
                                Some(self.deletion_mask(source, ordinal)?)
                            };
                            counts.deletes += 1;
                            if self.roots.replacements.contains_key(&ordinal) {
                                counts.replacements -= 1;
                            }
                            Change::DeleteBase { row, mask }
                        }
                        Selected::Append { row, tombstone } => {
                            counts.appends -= 1;
                            Change::DeleteAppend { row, tombstone }
                        }
                    };
                    (Some(change), Effect::Deleted(true), 32_777)
                }
            },
            Input::Clear => {
                let debit = u64::from(header.count)
                    .checked_mul(8)
                    .and_then(|debit| debit.checked_add(16_384))
                    .ok_or(Refusal::Counter)?;
                if header.count == 0 {
                    (None, Effect::Cleared(false), debit)
                } else {
                    header.scope.generation = header
                        .scope
                        .generation
                        .checked_add(1)
                        .filter(|&generation| generation <= TERMINAL)
                        .ok_or(Refusal::Counter)?;
                    header.count = 0;
                    counts = Counts::default();
                    (Some(Change::Clear), Effect::Cleared(true), debit)
                }
            }
        };
        Ok(Plan {
            header,
            counts,
            change,
            effect,
            debit,
        })
    }

    fn apply(&mut self, header: Header, change: Change, retired: &mut Vec<Roots>) {
        let roots = &mut self.roots;
        match change {
            Change::ReplaceBase(row) => {
                let ordinal = row.order.ordinal;
                roots
                    .points
                    .insert(row.canonical_key, Point::BaseReplacement(ordinal));
                roots.replacements.insert(ordinal, row);
            }
            Change::PutAppend { row, tombstone } => {
                let ordinal = row.order.ordinal;
                roots
                    .points
                    .insert(row.canonical_key, Point::Append { ordinal, tombstone });
                roots.appends.insert(ordinal, row);
            }
            Change::DeleteBase { row, mask } => {
                let ordinal = row.order.ordinal;
                roots.replacements.remove(&ordinal);
                roots.points.insert(row.canonical_key, Point::Tombstone);
                roots.deletes.insert(ordinal);
                if let Some(mask) = mask {
                    mask.apply(roots);
                }
            }
            Change::DeleteAppend { row, tombstone } => {
                roots.appends.remove(&row.order.ordinal);
                if tombstone {
                    roots.points.insert(row.canonical_key, Point::Tombstone);
                } else {
                    roots.points.remove(&row.canonical_key);
                }
            }
            Change::Clear => retired.push(std::mem::take(roots)),
        }
        self.header = header;
    }

    fn delta(&self) -> Option<Delta> {
        self.roots
            .counts()
            .dirty(self.header, self.base)
            .then(|| Delta {
                base: self.base,
                header: self.header,
                deletes: self
                    .roots
                    .deletes
                    .iter()
                    .map(|&ordinal| Order {
                        scope: self.base.header.scope,
                        ordinal,
                    })
                    .collect(),
                // Replacements are below the base fence and appends are at or above it.
                puts: self
                    .roots
                    .replacements
                    .values()
                    .chain(self.roots.appends.values())
                    .copied()
                    .collect(),
            })
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Experimental,
    Point,
    Cursor,
    Reference,
    CollectionReference,
}

impl Mode {
    fn durable(self) -> bool {
        self != Self::Experimental
    }

    fn primitive_values_only(self) -> bool {
        matches!(self, Self::Point | Self::Cursor)
    }

    fn key(self, slot: Slot) -> Result<TrialMapKey, Refusal> {
        reference_key(slot)
            .filter(|key| {
                key[0] == 0 || matches!(self, Self::Reference | Self::CollectionReference)
            })
            .ok_or(Refusal::Key)
    }
}

pub struct Group {
    mode: Mode,
    source: Rc<dyn Source>,
    epoch: u64,
    collected: bool,
    owners: BTreeMap<u32, Owner>,
    committed: Inventory,
    projected: Inventory,
    calls: u32,
    private_bytes: u64,
    retired: Vec<Roots>,
}

impl Group {
    pub fn new(
        source: Rc<dyn Source>,
        epoch: u64,
        headers: &[Header],
        inventory: Inventory,
    ) -> Result<Self, Error<Infallible>> {
        Self::with_mode(source, epoch, headers, inventory, Mode::Experimental)
    }

    /// Attach the durable primitive point-only profile.
    pub fn new_point_only(
        source: Rc<dyn Source>,
        epoch: u64,
        headers: &[Header],
        inventory: Inventory,
    ) -> Result<Self, Error<Infallible>> {
        Self::with_mode(source, epoch, headers, inventory, Mode::Point)
    }

    /// Attach the durable primitive profile with live successor cursors.
    pub fn new_cursor(
        source: Rc<dyn Source>,
        epoch: u64,
        headers: &[Header],
        inventory: Inventory,
    ) -> Result<Self, Error<Infallible>> {
        Self::with_mode(source, epoch, headers, inventory, Mode::Cursor)
    }

    /// Attach the durable reference profile with live successor cursors.
    pub fn new_reference(
        source: Rc<dyn Source>,
        epoch: u64,
        headers: &[Header],
        inventory: Inventory,
    ) -> Result<Self, Error<Infallible>> {
        Self::with_mode(source, epoch, headers, inventory, Mode::Reference)
    }

    /// Attach the collection trial's reference profile, including a retired directory.
    pub fn new_collection_reference(
        source: Rc<dyn Source>,
        epoch: u64,
        headers: &[Header],
        inventory: Inventory,
    ) -> Result<Self, Error<Infallible>> {
        Self::with_mode(source, epoch, headers, inventory, Mode::CollectionReference)
    }

    fn with_mode(
        source: Rc<dyn Source>,
        epoch: u64,
        headers: &[Header],
        inventory: Inventory,
        mode: Mode,
    ) -> Result<Self, Error<Infallible>> {
        let valid_count = match mode {
            Mode::Experimental => (1..=2).contains(&headers.len()),
            Mode::CollectionReference => headers.len() <= 1,
            _ => headers.len() == 1,
        };
        if !valid_count {
            return Err(Refusal::Header.into());
        }
        let mut owners = BTreeMap::<u32, Owner>::new();
        for &header in headers {
            let scope = header.scope;
            if scope.namespace == 0
                || scope.namespace > TERMINAL
                || scope.generation > TERMINAL
                || header.next_ordinal > TERMINAL
                || header.count > LIVE_CAP
                || u64::from(header.count) > header.next_ordinal
                || owners.contains_key(&header.owner)
                || owners
                    .values()
                    .any(|owner| owner.header.scope.namespace == scope.namespace)
            {
                return Err(Refusal::Header.into());
            }
            owners.insert(
                header.owner,
                Owner {
                    base: Base { epoch, header },
                    header,
                    roots: Roots::default(),
                },
            );
        }
        // Inventory also counts retained generations. Its live subset must fit.
        if inventory.rows < headers.iter().map(|h| u64::from(h.count)).sum::<u64>() {
            return Err(Refusal::HistoryRows.into());
        }
        let projected = Totals::default().project(inventory)?;
        Ok(Self {
            mode,
            source,
            epoch,
            collected: false,
            owners,
            committed: inventory,
            projected,
            calls: 0,
            private_bytes: 0,
            retired: Vec::with_capacity(CALL_CAP as usize),
        })
    }

    pub(crate) fn admits_map_cursors(&self) -> bool {
        matches!(
            self.mode,
            Mode::Cursor | Mode::Reference | Mode::CollectionReference
        )
    }

    pub(crate) fn matches_durable_header(&self, header: Header) -> bool {
        self.mode.durable()
            && self
                .owners
                .get(&header.owner)
                .is_some_and(|owner| owner.base.header == header)
            && self.calls == 0
    }

    pub(crate) fn matches_empty_collection_directory(&self) -> bool {
        self.clean_collection_base(self.epoch) == Some(None)
    }

    pub(crate) fn is_collection_reference(&self) -> bool {
        self.mode == Mode::CollectionReference
    }

    /// The current base, or an empty directory, if this group has no staged edits.
    pub(crate) fn clean_collection_base(&self, epoch: u64) -> Option<Option<Base>> {
        if !self.is_collection_reference()
            || self.epoch != epoch
            || self.collected
            || self.calls != 0
            || self.private_bytes != 0
            || !self.retired.is_empty()
            || self.committed != self.projected
        {
            return None;
        }
        match self.owners.values().next() {
            Some(owner) if owner.base.epoch == epoch && owner.header == owner.base.header => {
                Some(Some(owner.base))
            }
            None => Some(None),
            _ => None,
        }
    }

    pub(crate) fn stage_collection(&mut self, retired: Option<Header>) {
        if let Some(header) = retired {
            let owner = self
                .owners
                .remove(&header.owner)
                .expect("marked collection base");
            assert_eq!(owner.header, header);
        }
        self.collected = true;
    }

    pub(crate) fn contains_owner(&self, owner: u32) -> bool {
        self.owners.contains_key(&owner)
    }

    /// Rebase the private group after the bound store proves publication.
    pub(crate) fn acknowledge(&mut self, epoch: u64) {
        for owner in self.owners.values_mut() {
            owner.base = Base {
                epoch,
                header: owner.header,
            };
            owner.roots = Roots::default();
        }
        self.epoch = epoch;
        self.collected = false;
        self.retired.clear();
        self.calls = 0;
        self.private_bytes = 0;
        self.committed = self.projected;
    }

    pub fn header(&self, owner: u32) -> Result<Header, Error<Infallible>> {
        Ok(self.owner(owner)?.header)
    }

    pub fn point(&self, owner: u32, key: Slot) -> Result<Option<Row>, Error<Infallible>> {
        let owner = self.owner(owner)?;
        Ok(owner
            .select(self.source.as_ref(), self.mode.key(key)?, self.mode)?
            .map(Selected::row))
    }

    pub fn next(&self, owner: u32, q: u64) -> Result<Option<Row>, Error<Infallible>> {
        let owner = self.owner(owner)?;
        if self.mode == Mode::Point || q > TERMINAL {
            return Err(Refusal::Cursor.into());
        }
        // An eligible base row always precedes any eligible append.
        if let Some(row) = owner.next_base(self.source.as_ref(), q, self.mode)? {
            return Ok(Some(row));
        }
        Ok(owner.roots.appends.range(q..).next().map(|(_, &row)| row))
    }

    pub fn edit<E>(
        &mut self,
        owner: u32,
        edit: Edit,
        admit: impl FnOnce(u64) -> Result<(), E>,
    ) -> Result<Effect, Error<E>> {
        if !self.owners.contains_key(&owner) {
            return Err(Refusal::Owner.into());
        }
        if self.mode.primitive_values_only()
            && matches!(edit, Edit::Set { value, .. } if !primitive_value_allowed(value))
        {
            return Err(Refusal::Value.into());
        }
        let input = Input::validate(edit, self.mode)?;
        if self.calls == CALL_CAP {
            return Err(Refusal::Calls.into());
        }
        self.calls += 1;

        let plan = self.owners[&owner].plan(self.source.as_ref(), input, self.mode)?;
        let Some(change) = plan.change else {
            admit(plan.debit).map_err(Error::Admission)?;
            return Ok(plan.effect);
        };
        let private_bytes = self
            .private_bytes
            .checked_add(PRIVATE_PER_EDIT)
            .filter(|&used| used <= PRIVATE_CAP)
            .ok_or(Refusal::PrivateBudget)?;
        if matches!(change, Change::Clear) && self.retired.len() == self.retired.capacity() {
            return Err(Refusal::PrivateBudget.into());
        }
        // Summarize at most two owners. The plan changes only the touched trees, and
        // their lengths give exact row/byte actions without traversing or cloning them.
        let mut totals = Totals::default();
        for (&index, current) in &self.owners {
            if index == owner {
                totals.add(plan.counts, plan.header, current.base);
            } else {
                totals.add(current.roots.counts(), current.header, current.base);
            }
        }
        let projected = totals.project(self.committed)?;

        admit(plan.debit).map_err(Error::Admission)?;

        self.owners.get_mut(&owner).expect("selected owner").apply(
            plan.header,
            change,
            &mut self.retired,
        );
        self.private_bytes = private_bytes;
        self.projected = projected;
        Ok(plan.effect)
    }

    pub fn deltas(&self) -> Vec<Delta> {
        self.owners.values().filter_map(Owner::delta).collect()
    }

    pub fn projected_inventory(&self) -> Inventory {
        self.projected
    }

    pub fn mutator_calls(&self) -> u32 {
        self.calls
    }

    fn owner<E>(&self, owner: u32) -> Result<&Owner, Error<E>> {
        self.owners.get(&owner).ok_or_else(|| Refusal::Owner.into())
    }
}
