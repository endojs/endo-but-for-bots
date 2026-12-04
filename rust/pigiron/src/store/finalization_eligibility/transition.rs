//! Local format-69 registration edits for a caller-verified GC input.
//! The caller authenticates all companions, mark results, and issuance, and
//! installs the resulting edits with the collection ordinal on the same view.

use core::num::NonZeroU64;

use crate::{
    compiler::ScriptProfile,
    heap::{
        finalization_cells::{cell_key, held_key, CellFrame, TokenRange},
        weak, ObjectId,
    },
    store::{problem, Change, PointKey, StoreError, StoreErrorKind},
};

use super::{
    records::{owner_record, vat_record, ClearedFrame},
    Cell, Order,
};

pub(crate) fn active(
    owner: ObjectId,
    ordinal: NonZeroU64,
    frame: &[u8],
    collection: NonZeroU64,
    mut live: impl FnMut(&[u8]) -> Result<bool, StoreError>,
    owner_live: bool,
) -> Result<Vec<Change>, StoreError> {
    let cell = locator(owner, ordinal, collection)?;
    let frame = CellFrame::decode(frame)?;
    check_weak(frame.target)?;
    if let Some(token) = frame.token {
        check_weak(token)?;
    }
    if !owner_live {
        return retire(owner, ordinal, frame.token, None);
    }

    let target_live = live(frame.target)?;
    let token = match frame.token {
        Some(token) if token == frame.target => target_live.then_some(token),
        Some(token) => live(token)?.then_some(token),
        None => None,
    };
    let mut changes = Vec::new();
    if target_live {
        if token != frame.token {
            let body = CellFrame::encode(frame.target, token, frame.held_width)?;
            changes.push(Change::Put(cell_key(owner, ordinal), body));
        }
    } else {
        let cleared = ClearedFrame {
            collection,
            token,
            held_width: frame.held_width,
        };
        changes.push(Change::Put(cell_key(owner, ordinal), cleared.encode()?));
        let (key, body) = vat_record(cell);
        changes.push(Change::Put(key, body));
        let (key, body) = owner_record(cell);
        changes.push(Change::Put(key, body));
    }
    if token.is_none() {
        if let Some(old) = frame.token {
            changes.push(Change::Delete(token_key(owner, ordinal, old)?));
        }
    }
    Ok(changes)
}

// Only successor fixtures have a prior collection. An active format-68
// inventory must reject cleared frames at admission.
#[cfg(test)]
pub(crate) fn cleared(
    owner: ObjectId,
    ordinal: NonZeroU64,
    frame: &[u8],
    collection: NonZeroU64,
    mut live: impl FnMut(&[u8]) -> Result<bool, StoreError>,
    owner_live: bool,
) -> Result<Vec<Change>, StoreError> {
    // The cleared codec validates token syntax with the existing v34 weak
    // decoder before either retirement or a liveness query is considered.
    let frame = ClearedFrame::decode(frame)?;
    if frame.collection >= collection {
        return Err(corrupt(
            "cleared registration is outside prior collection order",
        ));
    }
    let prior = locator(owner, ordinal, frame.collection)?;
    if !owner_live {
        return retire(owner, ordinal, frame.token, Some(prior));
    }

    let Some(token) = frame.token else {
        return Ok(Vec::new());
    };
    if live(token)? {
        return Ok(Vec::new());
    }
    let body = ClearedFrame {
        token: None,
        ..frame
    }
    .encode()?;
    Ok(vec![
        Change::Put(cell_key(owner, ordinal), body),
        Change::Delete(token_key(owner, ordinal, token)?),
    ])
}

fn retire(
    owner: ObjectId,
    ordinal: NonZeroU64,
    token: Option<&[u8]>,
    eligible: Option<Cell>,
) -> Result<Vec<Change>, StoreError> {
    let mut changes = vec![
        Change::Delete(cell_key(owner, ordinal)),
        Change::Delete(held_key(owner, ordinal)),
    ];
    if let Some(token) = token {
        changes.push(Change::Delete(token_key(owner, ordinal, token)?));
    }
    if let Some(cell) = eligible {
        changes.push(Change::Delete(vat_record(cell).0));
        changes.push(Change::Delete(owner_record(cell).0));
    }
    Ok(changes)
}

fn check_weak(bytes: &[u8]) -> Result<(), StoreError> {
    weak::decode_key(ScriptProfile::FinalizationRegistry68, bytes)?;
    Ok(())
}

fn token_key(owner: ObjectId, ordinal: NonZeroU64, token: &[u8]) -> Result<PointKey, StoreError> {
    Ok(TokenRange::new(owner, token)?.index_key(ordinal))
}

fn locator(
    owner: ObjectId,
    ordinal: NonZeroU64,
    collection: NonZeroU64,
) -> Result<Cell, StoreError> {
    Ok(Cell {
        owner: owner
            .nonzero()
            .ok_or_else(|| corrupt("zero finalization registration owner"))?,
        order: Order {
            clearing_input: collection,
            ordinal,
        },
    })
}

fn corrupt(message: &'static str) -> StoreError {
    problem(StoreErrorKind::Corrupt, message)
}

#[cfg(test)]
mod tests;
