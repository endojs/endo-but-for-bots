//! CLEANUP69-RECORDS-1: local consistency of one prospective locator.

use super::{records, Cell};
#[cfg(any(test, feature = "native-finalization"))]
use crate::store::Change;
use crate::{
    heap::{
        finalization_cells as cells, object_key, FINALIZATION_REGISTRY_TAG, OBJECT_ALLOCATION_KEY,
    },
    store::{problem, PointKey, Space, StoreError, StoreErrorKind},
};

pub fn collection_key() -> PointKey {
    PointKey {
        space: Space::Allocation,
        key: b"finalization-collection".to_vec(),
    }
}

/// Exact addresses for a registration and its companions. The held payload
/// stays in the store until a separately authorized load.
#[derive(Debug, Eq, PartialEq)]
pub struct LocatorCompanions {
    pub frame: PointKey,
    pub held: PointKey,
    pub held_width: usize,
    pub token: Option<PointKey>,
    pub vat_index: PointKey,
    pub owner_index: PointKey,
}

#[cfg(any(test, feature = "native-finalization"))]
impl LocatorCompanions {
    /// Prepare the exact companion deletes for the caller's atomic stage.
    pub(crate) fn into_deletions(self) -> Vec<Change> {
        let mut deletions = Vec::with_capacity(4 + usize::from(self.token.is_some()));
        deletions.push(Change::Delete(self.frame));
        deletions.push(Change::Delete(self.held));
        deletions.extend(self.token.map(Change::Delete));
        deletions.push(Change::Delete(self.vat_index));
        deletions.push(Change::Delete(self.owner_index));
        deletions
    }
}

pub(crate) trait LocatorReader {
    fn read(&mut self, key: &PointKey, max: usize) -> Result<Option<Vec<u8>>, StoreError>;
    fn length(&mut self, key: &PointKey) -> Result<Option<usize>, StoreError>;
}

#[cfg(any(test, feature = "native-finalization"))]
pub(crate) struct GroupReader<'a, G>(pub(crate) &'a mut G);

#[cfg(any(test, feature = "native-finalization"))]
impl<G: crate::store::StoreGroup> LocatorReader for GroupReader<'_, G> {
    fn read(&mut self, key: &PointKey, max: usize) -> Result<Option<Vec<u8>>, StoreError> {
        self.0.read_bounded(key, max)
    }

    fn length(&mut self, key: &PointKey) -> Result<Option<usize>, StoreError> {
        self.0.read_finalization_held_len(key)
    }
}

struct ClosureReader<R, L> {
    read: R,
    length: L,
}

impl<R, L> LocatorReader for ClosureReader<R, L>
where
    R: FnMut(&PointKey, usize) -> Result<Option<Vec<u8>>, StoreError>,
    L: FnMut(&PointKey) -> Result<Option<usize>, StoreError>,
{
    fn read(&mut self, key: &PointKey, max: usize) -> Result<Option<Vec<u8>>, StoreError> {
        (self.read)(key, max)
    }

    fn length(&mut self, key: &PointKey) -> Result<Option<usize>, StoreError> {
        (self.length)(key)
    }
}

fn corrupt(message: &'static str) -> StoreError {
    problem(StoreErrorKind::Corrupt, message)
}

/// Inspect local addresses, issued bounds and reciprocal metadata against
/// one coherent view. Supply bounded reads and a length-only held probe.
/// The caller owns I/O accounting and must reject oversized reads before
/// copying. This cannot prove index completeness, eligibility history,
/// callback authority or liveness, or authorize a change.
pub fn inspect_locator(
    cell: Cell,
    read: impl FnMut(&PointKey, usize) -> Result<Option<Vec<u8>>, StoreError>,
    length: impl FnMut(&PointKey) -> Result<Option<usize>, StoreError>,
) -> Result<LocatorCompanions, StoreError> {
    inspect_with(cell, &mut ClosureReader { read, length })
}

/// Inspect a locator through one mutable view, without loading the held body.
pub(crate) fn inspect_with(
    cell: Cell,
    reader: &mut impl LocatorReader,
) -> Result<LocatorCompanions, StoreError> {
    let companions = inspect_metadata(cell, reader)?;
    if reader.length(&companions.held)? != Some(companions.held_width) {
        return Err(corrupt("mismatched eligibility held width"));
    }
    Ok(companions)
}

/// Validate the first vat hit without probing its held companion.
#[cfg(any(test, feature = "native-finalization"))]
pub(crate) fn inspect_admission(
    cell: Cell,
    reader: &mut impl LocatorReader,
) -> Result<(), StoreError> {
    inspect_metadata(cell, reader).map(|_| ())
}

fn inspect_metadata(
    cell: Cell,
    reader: &mut impl LocatorReader,
) -> Result<LocatorCompanions, StoreError> {
    let mut required = |key: &PointKey, max: usize| {
        let bytes = reader
            .read(key, max)?
            .ok_or_else(|| corrupt("missing eligibility metadata"))?;
        if bytes.len() > max {
            return Err(corrupt("oversized eligibility metadata"));
        }
        Ok(bytes)
    };
    let owner = cell.owner.into();
    let ordinal = cell.order.ordinal;
    let allocation = PointKey {
        space: Space::Allocation,
        key: OBJECT_ALLOCATION_KEY.to_vec(),
    };
    for (key, id) in [
        (allocation, cell.owner),
        (cells::allocation_key(), ordinal),
        (collection_key(), cell.order.clearing_input),
    ] {
        let last = required(&key, 8)?;
        if cells::decode_cell_id(&last)? < id {
            return Err(corrupt("eligibility locator exceeds issued bound"));
        }
    }
    if required(&object_key(owner, 1), 1)? != [FINALIZATION_REGISTRY_TAG] {
        return Err(corrupt("wrong eligibility owner brand"));
    }
    let (vat_index, expected_vat) = records::vat_record(cell);
    let (owner_index, expected_owner) = records::owner_record(cell);
    if required(&vat_index, expected_vat.len())? != expected_vat
        || required(&owner_index, expected_owner.len())? != expected_owner
    {
        return Err(corrupt("inconsistent eligibility indexes"));
    }
    let frame = cells::cell_key(owner, ordinal);
    // Version, clearing order, token width, optional token, held width.
    let bytes = required(&frame, 1 + 8 + 1 + cells::MAX_TARGET_BYTES + 4)?;
    let cleared = records::ClearedFrame::decode(&bytes)?;
    if cleared.collection != cell.order.clearing_input {
        return Err(corrupt("mismatched eligibility collection"));
    }
    let token = match cleared.token {
        Some(token) => {
            let key = cells::TokenRange::new(owner, token)?.index_key(ordinal);
            if required(&key, 1)? != cells::TOKEN_INDEX_MARKER {
                return Err(corrupt("mismatched eligibility token marker"));
            }
            Some(key)
        }
        None => None,
    };
    let held = cells::held_key(owner, ordinal);
    Ok(LocatorCompanions {
        frame,
        held,
        held_width: cleared.held_width,
        token,
        vat_index,
        owner_index,
    })
}

#[cfg(test)]
mod tests;
