//! Structural publication checks for one group. Independent sealed history
//! authenticates the GC decisions that made the registrations eligible.
use core::num::NonZeroU64;

use super::*;
use crate::{
    heap::finalization_cells as cells,
    store::finalization_eligibility::{collection_key, inspect_locator, records, Cell, Order},
};

pub(super) fn is_point(key: &PointKey) -> bool {
    match key.space {
        Space::Allocation => *key == collection_key(),
        Space::Heap => matches!(key.key.first(), Some(0x23 | 0x24)),
        _ => false,
    }
}

fn locator(key: &PointKey, bytes: Option<&[u8]>) -> Result<Option<Cell>, StoreError> {
    let Some(bytes @ [2, ..]) = bytes else {
        return Ok(None);
    };
    let (owner, ordinal) = cells::decode_cell_key(&key.key, cells::ACTIVE_CELL)?;
    let clearing_input = records::ClearedFrame::decode(bytes)?.collection;
    Ok(Some(Cell {
        owner: owner
            .nonzero()
            .ok_or_else(|| corrupt("invalid eligibility owner"))?,
        order: Order {
            clearing_input,
            ordinal,
        },
    }))
}

type Changes = BTreeSet<(Order, NonZeroU64, bool)>;

fn record_edit(changes: &mut Changes, cell: Cell, present: bool) -> Result<(), StoreError> {
    if !changes.insert((cell.order, cell.owner, present)) {
        return Err(corrupt("duplicate eligibility edit"));
    }
    Ok(())
}

impl<R, L> Proof<'_, R, L>
where
    R: FnMut(&PointKey, usize) -> Result<Option<Vec<u8>>, StoreError>,
    L: FnMut(&PointKey) -> Result<Option<usize>, StoreError>,
{
    // req: CLEANUP69-RECORDS-1, CLEANUP69-POSITION-1
    pub(super) fn eligibility(
        &mut self,
        registrations: &[(&PointKey, &finalization::Point)],
        indexes: Vec<(&PointKey, bool)>,
        previous: &mut impl FnMut(&PointKey, usize) -> Result<Option<Vec<u8>>, StoreError>,
    ) -> Result<(), StoreError> {
        let mut frames = registrations
            .iter()
            .filter_map(|(key, point)| {
                matches!(point, finalization::Point::Cell { .. }).then_some(*key)
            })
            .peekable();
        if indexes.is_empty() && frames.peek().is_none() {
            return Ok(());
        }
        let clock = collection_key();
        let base = previous(&clock, 8)?
            .as_deref()
            .map(cells::decode_cell_id)
            .transpose()?;
        let bound = (self.read)(&clock, 8)?
            .as_deref()
            .map(cells::decode_cell_id)
            .transpose()?;
        let clock_edit = indexes
            .iter()
            .any(|(key, present)| *key == &clock && *present);
        if bound < base || clock_edit != (bound > base) {
            return Err(corrupt("inconsistent eligibility clock change"));
        }

        let mut expected = Changes::new();
        for key in frames {
            let before = locator(key, previous(key, cells::MAX_ACTIVE_CELL_BYTES)?.as_deref())?;
            let after = locator(
                key,
                (self.read)(key, cells::MAX_ACTIVE_CELL_BYTES)?.as_deref(),
            )?;
            if let Some(cell) = after {
                inspect_locator(cell, &mut self.read, &mut self.length)?;
            }
            match (before, after) {
                (None, Some(cell)) => {
                    if Some(cell.order.clearing_input) <= base {
                        return Err(corrupt("backdated eligibility"));
                    }
                    record_edit(&mut expected, cell, true)?;
                }
                (Some(cell), None) => {
                    for (index, value) in [records::vat_record(cell), records::owner_record(cell)] {
                        if (self.read)(&index, value.len())?.is_some() {
                            return Err(corrupt("orphan previous eligibility row"));
                        }
                    }
                    record_edit(&mut expected, cell, false)?;
                }
                (before, after) if before != after => return Err(corrupt("moved eligibility")),
                _ => {}
            }
        }

        let mut vat = Changes::new();
        let mut owner = Changes::new();
        for (key, present) in indexes {
            if key == &clock {
                if !present {
                    return Err(corrupt("deleted eligibility clock"));
                }
                continue;
            }
            let (scope, width, decode): (_, _, fn(&PointKey, &[u8]) -> Result<Cell, StoreError>) =
                match key.key.as_slice() {
                    [0x23, suffix @ ..] if Order::decode(suffix).is_some() => {
                        (&mut vat, 8, records::decode_vat)
                    }
                    [0x24, suffix @ ..] if Cell::decode_owner_key(suffix).is_some() => {
                        (&mut owner, 1, records::decode_owner)
                    }
                    _ => return Err(corrupt("invalid eligibility edit address")),
                };
            let before = previous(key, width)?;
            let after = (self.read)(key, width)?;
            if present != after.is_some() {
                return Err(corrupt("inconsistent eligibility edit"));
            }
            match (before, after) {
                (None, Some(bytes)) => record_edit(scope, decode(key, &bytes)?, true)?,
                (Some(bytes), None) => record_edit(scope, decode(key, &bytes)?, false)?,
                (Some(_), Some(_)) => return Err(corrupt("rewritten eligibility row")),
                // A clearing and its consumption can cancel in the same group.
                (None, None) => {}
            }
        }
        if expected != vat || expected != owner {
            return Err(corrupt("unpaired eligibility changes"));
        }
        Ok(())
    }
}

/// Cross-check a structurally valid delta with the writer's independent history.
/// The base is already authenticated. No traversal of unchanged cells is needed.
#[cfg(any(test, feature = "native-finalization"))]
pub(crate) fn check_history<'a>(
    keys: impl IntoIterator<Item = &'a PointKey>,
    mut read: impl FnMut(&PointKey, usize) -> Result<Option<Vec<u8>>, StoreError>,
    clock: Option<NonZeroU64>,
    mut pending: impl FnMut(NonZeroU64) -> Result<Option<Cell>, StoreError>,
) -> Result<(), StoreError> {
    if read(&collection_key(), 8)?
        .as_deref()
        .map(cells::decode_cell_id)
        .transpose()?
        != clock
    {
        return Err(corrupt("eligibility history clock mismatch"));
    }
    for key in keys {
        if key.space != Space::Heap || key.key.first() != Some(&cells::ACTIVE_CELL) {
            continue;
        }
        let (_, ordinal) = cells::decode_cell_key(&key.key, cells::ACTIVE_CELL)?;
        let current = locator(key, read(key, cells::MAX_ACTIVE_CELL_BYTES)?.as_deref())?;
        if pending(ordinal)? != current {
            return Err(corrupt("registration disagrees with eligibility history"));
        }
    }
    Ok(())
}
