//! FINREACH-BUILD-1: a disposable address index for a single borrowed writer.
//! An entry is an obligation to check a point, never evidence about liveness.

use std::collections::BTreeMap;

use super::{
    advancing_budget, corrupt,
    fuel::{Fuel, Probe},
    next_point_with, Budget, InventoryCursor, InventoryReader, InventoryResult, PointKey,
    StoreError, Work,
};

#[cfg(feature = "native-sqlite")]
mod sqlite;

#[derive(Debug)]
pub struct DirectoryStep<T> {
    pub outcome: Result<T, StoreError>,
    pub work: Work,
}

#[derive(Debug, Eq, PartialEq)]
pub enum DirectoryProgress {
    Deferred,
    Point { key: PointKey, value: Vec<u8> },
    Exhausted,
}

#[derive(Debug, Eq, PartialEq)]
pub enum LookupProgress {
    Deferred,
    Incomplete,
    Absent,
    TooWide { value_bytes: u64 },
    Point(Vec<u8>),
}

#[derive(Debug, Eq, PartialEq)]
struct Locator {
    after: Option<PointKey>,
    value_bytes: u64,
}

#[derive(Debug, Eq, PartialEq)]
enum Lookup {
    Deferred,
    Absent,
    Found(Locator),
}

enum Index {
    Memory(BTreeMap<PointKey, Locator>),
    #[cfg(feature = "native-sqlite")]
    Sqlite(sqlite::Scratch),
}

/// Private scratch tied to the borrowed, quiescent writer inventory.
/// Dropping it loses the index. It cannot be attached to a different writer.
pub struct InventoryDirectory<'a> {
    source: &'a dyn InventoryReader,
    index: Index,
    after: Option<InventoryCursor>,
    complete: bool,
    fuel: Fuel,
}

// Logical framing: namespace and u64 length, plus a presence byte for
// optional addresses. A locator includes the u64 value width. The CAS
// compares the previous position and writes a position and exhaustion flag.
const ADDRESS: u64 = 1 + 8;
const POSITION: u64 = 1 + ADDRESS;
const LOCATOR: u64 = ADDRESS + POSITION + 8;
const CAS: u64 = POSITION * 2 + 1;

/// Sufficient for either one advancing or one exact lookup call, given
/// bounds on all keys and bodies in the view. Includes the live check,
/// source successor, locator insertion and checked position update.
pub fn directory_budget(max_key_bytes: u64, max_body_bytes: u64) -> Option<Budget> {
    let source = advancing_budget(max_key_bytes, max_body_bytes)?;
    let scratch = max_key_bytes
        .checked_mul(4)?
        .checked_add(1 + LOCATOR + CAS)?;
    Some(Budget {
        record_operations: source.record_operations + 3,
        logical_bytes: source.logical_bytes.checked_add(scratch)?,
    })
}

struct Allowance {
    remaining: Budget,
    work: Work,
}

impl Allowance {
    fn take(&mut self, operations: u64, bytes: u64) -> bool {
        if self.remaining.record_operations < operations || self.remaining.logical_bytes < bytes {
            return false;
        }
        self.remaining.record_operations -= operations;
        self.remaining.logical_bytes -= bytes;
        self.work.record_operations += operations;
        self.work.logical_bytes += bytes;
        true
    }

    fn next(
        &mut self,
        source: &dyn InventoryReader,
        after: Option<&InventoryCursor>,
        before_copy: &mut dyn FnMut(&PointKey, u64) -> Result<(), StoreError>,
    ) -> Result<InventoryResult, StoreError> {
        let read = next_point_with(source, after, self.remaining, before_copy);
        if !self.take(read.work.record_operations, read.work.logical_bytes) {
            return Err(corrupt("inventory reader exceeded its grant"));
        }
        read.outcome
    }
}

fn measured<T: PartialEq>(
    budget: Budget,
    fuel: &Fuel,
    deferred: T,
    run: impl FnOnce(&mut Allowance, &mut Probe<'_>) -> Result<T, StoreError>,
) -> DirectoryStep<T> {
    let mut meter = Allowance {
        remaining: budget,
        work: Work::default(),
    };
    let mut probe = fuel.probe();
    let outcome = run(&mut meter, &mut probe);
    // Failed calls retain all debits preceding the error. Only a deferred
    // I/O attempt can retry the same logical read without charging twice.
    if !matches!(&outcome, Ok(progress) if progress == &deferred) {
        probe.commit();
    }
    DirectoryStep {
        outcome,
        work: meter.work,
    }
}

impl<'a> InventoryDirectory<'a> {
    pub(crate) fn memory(source: &'a impl InventoryReader) -> Self {
        Self {
            source,
            index: Index::Memory(BTreeMap::new()),
            after: None,
            complete: false,
            fuel: Fuel::default(),
        }
    }

    #[cfg(feature = "native-sqlite")]
    pub(crate) fn sqlite(source: &'a impl InventoryReader) -> Result<Self, StoreError> {
        Ok(Self {
            source,
            index: Index::Sqlite(sqlite::Scratch::new()?),
            after: None,
            complete: false,
            fuel: Fuel::default(),
        })
    }

    #[cfg(feature = "native-sqlite")]
    pub(super) fn sqlite_scratch(&self) -> bool {
        matches!(self.index, Index::Sqlite(_))
    }

    pub(super) fn projection_builder(
        &self,
        binding: pigiron_ephemeron_mark::SnapshotId,
    ) -> Result<super::marker::GraphBuilder, StoreError> {
        match &self.index {
            Index::Memory(_) => Ok(super::marker::GraphBuilder::new(binding)),
            #[cfg(feature = "native-sqlite")]
            Index::Sqlite(_) => super::marker::GraphBuilder::sqlite(binding),
        }
    }

    pub(super) fn registration_profile(
        &self,
    ) -> crate::heap::finalization_reachability::RegistrationProfile {
        self.source.registration_profile()
    }

    /// Only the private collection driver supplies a fuel balance.
    pub(crate) fn set_fuel(&mut self, fuel: Fuel) {
        self.fuel = fuel;
    }

    pub(super) fn ready(&self) -> Result<(), StoreError> {
        self.index.ready(self.source)
    }

    /// Return one logical point after committing its locator and cursor to
    /// scratch. A deferred attempt may have paid for a source read.
    pub fn advance(&mut self, budget: Budget) -> DirectoryStep<DirectoryProgress> {
        use DirectoryProgress::*;
        measured(budget, &self.fuel, Deferred, |meter, probe| {
            if !meter.take(1, 1) {
                return Ok(Deferred);
            }
            self.index.ready(self.source)?;
            if self.complete {
                return Ok(Exhausted);
            }
            probe.debit(1)?;
            let next = meter.next(self.source, self.after.as_ref(), &mut |_, width| {
                probe.debit(width)
            })?;
            let after = self.after.as_ref().map(InventoryCursor::key);
            let prior = after.map_or(0, |key| key.key.len() as u64);
            match next {
                InventoryResult::Deferred => Ok(Deferred),
                InventoryResult::Exhausted => {
                    let charge = prior
                        .checked_mul(2)
                        .and_then(|bytes| bytes.checked_add(CAS));
                    if !charge.is_some_and(|bytes| meter.take(1, bytes)) {
                        return Ok(Deferred);
                    }
                    self.index.install(after, None)?;
                    self.complete = true;
                    Ok(Exhausted)
                }
                InventoryResult::Point { cursor, value } => {
                    let key = cursor.key();
                    let width = key.key.len() as u64;
                    let charge = prior
                        .checked_add(width)
                        .and_then(|bytes| bytes.checked_mul(2))
                        .and_then(|bytes| bytes.checked_add(LOCATOR + CAS));
                    if !charge.is_some_and(|bytes| meter.take(2, bytes)) {
                        return Ok(Deferred);
                    }
                    probe.debit(1)?;
                    self.index.install(after, Some((key, value.len() as u64)))?;
                    let key = key.clone();
                    self.after = Some(cursor);
                    Ok(Point { key, value })
                }
            }
        })
    }

    /// Probe a logical address after exhaustion. A width rejection does not
    /// fetch the body. A hit rechecks the exact address and recorded length.
    pub fn lookup(
        &self,
        key: &PointKey,
        max_value_bytes: u64,
        budget: Budget,
    ) -> DirectoryStep<LookupProgress> {
        use LookupProgress::*;
        measured(budget, &self.fuel, Deferred, |meter, probe| {
            if !meter.take(1, 1) {
                return Ok(Deferred);
            }
            self.ready()?;
            if !self.complete {
                return Ok(Incomplete);
            }
            if !meter.take(1, LOCATOR + key.key.len() as u64) {
                return Ok(Deferred);
            }
            probe.debit(1)?;
            let locator = match self.index.get(key, meter.remaining.logical_bytes)? {
                Lookup::Deferred => return Ok(Deferred),
                Lookup::Absent => return Ok(Absent),
                Lookup::Found(locator) => locator,
            };
            let prior = locator.after.as_ref().map_or(0, |key| key.key.len() as u64);
            if !meter.take(0, prior) || locator.after.as_ref().is_some_and(|prior| prior >= key) {
                return Err(corrupt("invalid inventory directory predecessor"));
            }
            if locator.value_bytes > max_value_bytes {
                return Ok(TooWide {
                    value_bytes: locator.value_bytes,
                });
            }
            let after = locator.after.map(|key| InventoryCursor {
                source: self.source.identity().clone(),
                key,
            });
            match meter.next(self.source, after.as_ref(), &mut |selected, width| {
                if selected != key || width != locator.value_bytes {
                    return Err(corrupt("inventory point no longer matches directory"));
                }
                probe.debit(width)
            })? {
                InventoryResult::Deferred => Ok(Deferred),
                InventoryResult::Point { cursor, value }
                    if cursor.key() == key && value.len() as u64 == locator.value_bytes =>
                {
                    Ok(Point(value))
                }
                _ => Err(corrupt("inventory point no longer matches directory")),
            }
        })
    }
}

impl Index {
    fn ready(&self, source: &dyn InventoryReader) -> Result<(), StoreError> {
        source.check_current()?;
        #[cfg(feature = "native-sqlite")]
        if let Self::Sqlite(scratch) = self {
            scratch.available()?;
        }
        Ok(())
    }

    fn install(
        &mut self,
        after: Option<&PointKey>,
        row: Option<(&PointKey, u64)>,
    ) -> Result<(), StoreError> {
        match self {
            Self::Memory(rows) => {
                if rows.last_key_value().map(|(k, _)| k) != after {
                    return Err(corrupt("incorrect inventory directory position"));
                }
                if let Some((key, value_bytes)) = row {
                    // The inventory already proved strict increase.
                    rows.insert(
                        key.clone(),
                        Locator {
                            after: after.cloned(),
                            value_bytes,
                        },
                    );
                }
                Ok(())
            }
            #[cfg(feature = "native-sqlite")]
            Self::Sqlite(scratch) => scratch.install(after, row),
        }
    }

    fn get(&self, key: &PointKey, max_predecessor_bytes: u64) -> Result<Lookup, StoreError> {
        match self {
            Self::Memory(rows) => Ok(match rows.get(key) {
                None => Lookup::Absent,
                Some(row)
                    if row
                        .after
                        .as_ref()
                        .is_some_and(|p| p.key.len() as u64 > max_predecessor_bytes) =>
                {
                    Lookup::Deferred
                }
                Some(row) => Lookup::Found(Locator {
                    after: row.after.clone(),
                    value_bytes: row.value_bytes,
                }),
            }),
            #[cfg(feature = "native-sqlite")]
            Self::Sqlite(scratch) => scratch.get(key, max_predecessor_bytes),
        }
    }
}

#[cfg(test)]
mod fuel_tests;
