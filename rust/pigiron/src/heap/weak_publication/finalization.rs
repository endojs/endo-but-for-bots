//! Validate only registry points and identities reached by native format-68 edits.

use core::num::NonZeroU64;

use crate::heap::finalization_cells::{
    self as cells, CellFrame, TokenRange, ACTIVE_CELL, HELD, MAX_ACTIVE_CELL_BYTES,
    MAX_OWNER_STATE_BYTES, OWNER_STATE, TOKEN_INDEX, TOKEN_INDEX_MARKER,
};
use crate::heap::FINALIZATION_REGISTRY_TAG;

use super::*;

const PROFILE: ScriptProfile = ScriptProfile::FinalizationRegistry68;

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Point {
    Allocator,
    Owner,
    HeaderDeleted,
    Cell {
        present: bool,
    },
    Held {
        present: bool,
        reference: Option<Reference>,
    },
    Index {
        present: bool,
    },
    Invalid(StoreError),
}

pub(super) fn summarize(
    profile: ScriptProfile,
    key: &PointKey,
    record: Option<&[u8]>,
) -> Option<Point> {
    if profile != PROFILE {
        return None;
    }
    if key.space == Space::Allocation && *key == cells::allocation_key() {
        return Some(Point::Allocator);
    }
    if key.space != Space::Heap {
        return None;
    }
    match *key.key.first()? {
        OWNER_STATE => Some(Point::Owner),
        ACTIVE_CELL => Some(Point::Cell {
            present: record.is_some(),
        }),
        HELD => Some(
            match record
                .map(|bytes| Reference::decode(profile, bytes))
                .transpose()
            {
                Ok(reference) => Point::Held {
                    present: record.is_some(),
                    reference: reference.flatten(),
                },
                Err(error) => Point::Invalid(error),
            },
        ),
        TOKEN_INDEX => Some(Point::Index {
            present: record.is_some(),
        }),
        1 if key.key.len() == 9 && record.is_none() => Some(Point::HeaderDeleted),
        _ => None,
    }
}

fn index_parts(key: &PointKey) -> Result<(ObjectId, &[u8], NonZeroU64), StoreError> {
    let (owner, suffix) = weak::address(&key.key)?;
    let [width, tail @ ..] = suffix else {
        return Err(corrupt("short finalization token index"));
    };
    let (token, cell) = tail
        .split_at_checked(usize::from(*width))
        .ok_or_else(|| corrupt("short finalization token suffix"))?;
    weak::decode_key(PROFILE, token)?;
    let cell = cells::decode_cell_id(cell)?;
    Ok((owner, token, cell))
}

#[derive(Default)]
struct CellEdits<'a> {
    cell_written: Option<bool>,
    held_written: bool,
    indexes: Vec<(&'a [u8], bool)>,
}

impl<'a, R, L> Proof<'a, R, L>
where
    R: FnMut(&PointKey, usize) -> Result<Option<Vec<u8>>, StoreError>,
    L: FnMut(&PointKey) -> Result<Option<usize>, StoreError>,
{
    pub(super) fn finalization(
        &mut self,
        points: Vec<(&PointKey, &Point)>,
        mut changed_headers: Vec<(ObjectId, bool)>,
        previous: &mut impl FnMut(&PointKey, usize) -> Result<Option<Vec<u8>>, StoreError>,
        complete: bool,
    ) -> Result<(), StoreError> {
        let mut pairs: BTreeMap<(ObjectId, NonZeroU64), CellEdits<'_>> = BTreeMap::new();
        let mut owners = BTreeSet::new();
        let mut new_owners = BTreeSet::new();
        let mut allocator_changed = false;
        for (key, point) in points {
            match point {
                Point::Allocator => allocator_changed = true,
                Point::Owner => {
                    let owner = cells::decode_owner_state_key(&key.key)?;
                    if previous(key, MAX_OWNER_STATE_BYTES)?.is_some() {
                        return Err(corrupt("cannot replace finalization owner state"));
                    }
                    owners.insert(owner);
                    new_owners.insert(owner);
                }
                Point::HeaderDeleted => {
                    changed_headers.push((ObjectId::read(&key.key[1..])?, false));
                }
                Point::Cell { present } => {
                    let (owner, cell) = cells::decode_cell_key(&key.key, ACTIVE_CELL)?;
                    owners.insert(owner);
                    pairs.entry((owner, cell)).or_default().cell_written = Some(*present);
                }
                Point::Held { present, reference } => {
                    let (owner, cell) = cells::decode_cell_key(&key.key, HELD)?;
                    owners.insert(owner);
                    pairs.entry((owner, cell)).or_default().held_written = *present;
                    if let Some(reference) = reference {
                        self.finalization_reference(*reference, false)?;
                    }
                }
                Point::Index { present } => {
                    let (owner, token, cell) = index_parts(key)?;
                    owners.insert(owner);
                    pairs
                        .entry((owner, cell))
                        .or_default()
                        .indexes
                        .push((token, *present));
                }
                Point::Invalid(error) => return Err(error.clone()),
            }
        }

        let old_object_frontier = if complete || changed_headers.is_empty() {
            0
        } else {
            previous(
                &PointKey {
                    space: Space::Allocation,
                    key: OBJECT_ALLOCATION_KEY.to_vec(),
                },
                size_of::<u64>(),
            )?
            .as_deref()
            .map(super::super::u64_record)
            .transpose()?
            .unwrap_or(0)
        };
        for (owner, registry) in changed_headers {
            let existed = u64::from_be_bytes(owner.to_bytes()) <= old_object_frontier;
            let previous_registry = if existed {
                let previous = previous(
                    &object_key(owner, 1),
                    pigiron_proxy_record::MAX_RECORD_BYTES,
                )?;
                match previous.as_deref() {
                    Some([FINALIZATION_REGISTRY_TAG]) => true,
                    Some([FINALIZATION_REGISTRY_TAG, ..]) => {
                        return Err(corrupt("malformed previous finalization owner header"));
                    }
                    _ => false,
                }
            } else {
                false
            };
            if existed && previous_registry != registry {
                return Err(corrupt("cannot change finalization owner brand"));
            }
            if registry {
                owners.insert(owner);
                if !previous_registry {
                    new_owners.insert(owner);
                }
            }
        }
        for owner in owners {
            if !matches!(self.header(owner)?, Object::FinalizationRegistry) {
                return Err(corrupt("finalization cells require registry owner brand"));
            }
            if new_owners.contains(&owner) {
                self.finalization_owner(owner)?;
            }
        }

        if pairs.is_empty() && !allocator_changed {
            return Ok(());
        }
        let allocator = cells::allocation_key();
        let old = previous(&allocator, size_of::<u64>())?
            .as_deref()
            .map(cells::decode_cell_id)
            .transpose()?
            .map_or(0, NonZeroU64::get);
        let frontier = self.require(&allocator, size_of::<u64>())?;
        let issued = cells::decode_cell_id(&frontier)?;
        if issued.get() < old {
            return Err(corrupt("cannot rewind finalization cell allocator"));
        }
        let mut new_cells = BTreeSet::new();
        for ((owner, cell), edits) in pairs {
            let key = cells::cell_key(owner, cell);
            let prior = previous(&key, MAX_ACTIVE_CELL_BYTES)?;
            let current = (self.read)(&key, MAX_ACTIVE_CELL_BYTES)?;
            if cell > issued {
                return Err(corrupt("unissued finalization cell"));
            }
            let index_written = edits.indexes.iter().any(|(_, written)| *written);
            let cell_written = edits.cell_written == Some(true);
            let any_write = cell_written || edits.held_written || index_written;
            if any_write && (prior.is_some() || cell.get() <= old) {
                return Err(corrupt("cannot reuse finalization cell identity"));
            }
            if cell.get() > old && edits.cell_written.is_some() && !new_cells.insert(cell) {
                return Err(corrupt("cannot reuse finalization cell identity"));
            }
            let held_width = (self.length)(&cells::held_key(owner, cell))?;
            if let Some(current) = current {
                let frame = CellFrame::decode(&current)?;
                if !complete
                    && any_write
                    && (!cell_written
                        || !edits.held_written
                        || index_written != frame.token.is_some())
                {
                    return Err(corrupt("incomplete staged finalization registration"));
                }
                if held_width != Some(frame.held_width) {
                    return Err(corrupt("missing or mismatched finalization held companion"));
                }
                self.finalization_endpoint(frame.target)?;
                if let Some(token) = frame.token {
                    if token != frame.target {
                        self.finalization_endpoint(token)?;
                    }
                    let index = TokenRange::new(owner, token)?.index_key(cell);
                    if self.require(&index, TOKEN_INDEX_MARKER.len())? != TOKEN_INDEX_MARKER {
                        return Err(corrupt("invalid finalization token marker"));
                    }
                }
                for (token, written) in edits.indexes {
                    if frame.token != Some(token) && written {
                        return Err(corrupt("unmatched finalization token index"));
                    }
                }
            } else {
                if held_width.is_some() {
                    return Err(corrupt("orphan finalization held companion"));
                }
                if index_written {
                    return Err(corrupt("orphan finalization token index"));
                }
                if let Some(prior) = prior {
                    if let Some(token) = CellFrame::decode(&prior)?.token {
                        let index = TokenRange::new(owner, token)?.index_key(cell);
                        if (self.length)(&index)?.is_some() {
                            return Err(corrupt("orphan previous finalization token index"));
                        }
                    }
                }
            }
        }
        // Keep final active rows and registrations removed within this group in
        // the same ordinal range. Each new ordinal has a distinct active-key
        // edit, even when the final overlay contains its tombstone.
        if !complete
            && issued.get() - old != u64::try_from(new_cells.len()).expect("u64-sized allocation")
        {
            return Err(corrupt("missing finalization cell allocation edits"));
        }
        Ok(())
    }

    fn finalization_owner(&mut self, owner: ObjectId) -> Result<(), StoreError> {
        let state = self.require(&cells::owner_state_key(owner), MAX_OWNER_STATE_BYTES)?;
        let (realm, callback) = cells::decode_owner_state(&state)?;
        let global = self.compartment(realm)?;
        if !matches!(self.header(global)?, Object::Ordinary) {
            return Err(corrupt("invalid finalization realm global"));
        }
        let callback = weak::canonical_payload(PROFILE, callback)?;
        let callable = match callback {
            Value::Object(id) => {
                let object = self.header(id)?;
                if object.is_callable() {
                    self.finalization_callback_companions(id, object)?;
                }
                object.is_callable()
            }
            Value::Native(native) => native.is_callable(PROFILE),
            _ => false,
        };
        if !callable {
            return Err(corrupt("invalid finalization callback identity"));
        }
        self.pending.extend(Reference::from_value(callback));
        self.pending.push(Reference::Object(owner));
        Ok(())
    }

    fn finalization_endpoint(&mut self, bytes: &[u8]) -> Result<(), StoreError> {
        if let Some(edge) = Reference::from_value(weak::decode_key(PROFILE, bytes)?) {
            self.finalization_reference(edge, true)?;
        }
        Ok(())
    }

    fn finalization_reference(&mut self, edge: Reference, weak: bool) -> Result<(), StoreError> {
        match edge {
            Reference::Object(id) if matches!(self.header(id)?, Object::DerivedScope) => {
                return Err(corrupt("private scope in finalization reference"));
            }
            Reference::Symbol(id) if weak && self.symbol(id)?.kind == SymbolKind::Registered => {
                return Err(corrupt("registered Symbol in finalization endpoint"));
            }
            _ => {}
        }
        self.pending.push(edge);
        Ok(())
    }
}

pub(crate) fn is_image_point(key: &PointKey, record: &[u8]) -> bool {
    if key.space == Space::Allocation {
        return *key == cells::allocation_key();
    }
    key.space == Space::Heap
        && (matches!(
            key.key.first(),
            Some(&OWNER_STATE | &ACTIVE_CELL | &HELD | &TOKEN_INDEX)
        ) || key.key.first() == Some(&1) && record.first() == Some(&FINALIZATION_REGISTRY_TAG))
}

/// The entire registration partition of one stable image, retaining only keys
/// and typed summaries between reads.
#[derive(Default)]
pub(crate) struct ImageProof {
    points: BTreeMap<PointKey, DirtyPoint>,
}

impl ImageProof {
    pub(crate) fn add(&mut self, key: PointKey, record: &[u8]) -> Result<(), StoreError> {
        if !is_image_point(&key, record) {
            return Err(corrupt("unexpected finalization image point"));
        }
        if key.space == Space::Heap && key.key.first() == Some(&1) {
            ObjectId::read(&key.key[1..])?;
            if record != [FINALIZATION_REGISTRY_TAG] {
                return Err(corrupt("malformed finalization owner header"));
            }
        }
        cells::validate_point(PROFILE, &key, record)?;
        let point = super::summarize(PROFILE, &key, Some(record))
            .ok_or_else(|| corrupt("missing finalization image role"))?;
        if self.points.insert(key, point).is_some() {
            return Err(corrupt("duplicate finalization image point"));
        }
        Ok(())
    }

    pub(crate) fn verify(
        &self,
        read: impl FnMut(&PointKey, usize) -> Result<Option<Vec<u8>>, StoreError>,
        length: impl FnMut(&PointKey) -> Result<Option<usize>, StoreError>,
    ) -> Result<(), StoreError> {
        validate_with_mode(
            PROFILE,
            self.points.iter(),
            read,
            length,
            |_, _| Ok(None),
            true,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_ordinary_headers_never_open_finalization_records() {
        use std::cell::Cell;

        for count in [1, 1024] {
            let records: Vec<_> = (11_u64..11 + count)
                .map(|id| {
                    let key = object_key(ObjectId::from_bytes(id.to_be_bytes()), 1);
                    let point = super::super::summarize(PROFILE, &key, Some(&[1])).unwrap();
                    (key, point)
                })
                .collect();
            let prior_reads = Cell::new(0);
            super::super::validate(
                PROFILE,
                records.iter().map(|(key, point)| (key, point)),
                |key, _| panic!("unexpected current read of {key:?}"),
                |key| panic!("unexpected metadata read of {key:?}"),
                |key, bound| {
                    assert_eq!(key.space, Space::Allocation);
                    assert_eq!(key.key, OBJECT_ALLOCATION_KEY);
                    assert_eq!(bound, size_of::<u64>());
                    prior_reads.set(prior_reads.get() + 1);
                    Ok(Some(10u64.to_be_bytes().to_vec()))
                },
            )
            .unwrap();
            assert_eq!(prior_reads.get(), 1);
        }
    }
}
