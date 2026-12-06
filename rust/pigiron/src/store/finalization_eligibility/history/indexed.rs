use super::*;

impl History {
    /// Validate against the unchanged history and stage the frozen rows before
    /// recording any inverse or updating any history index.
    pub(crate) fn install_indexed(
        &mut self,
        rows: &BTreeMap<PointKey, Change>,
        undo: &mut Undo,
        mut stage: impl FnMut(&Change) -> Result<(), StoreError>,
    ) -> Result<(), StoreError> {
        let next = self
            .collection
            .map_or(Some(NonZeroU64::MIN), |last| last.checked_add(1))
            .ok_or_else(|| corrupt("eligibility history collection ordinal exhausted"))?;
        let ordinal_key = collection_key();
        let Some(Change::Put(key, body)) = rows.get(&ordinal_key) else {
            return Err(corrupt(
                "missing collection ordinal edit for eligibility history",
            ));
        };
        if key != &ordinal_key || body.as_slice() != next.get().to_be_bytes() {
            return Err(corrupt("wrong ordinal edit for collection history"));
        }

        for (address, change) in rows {
            let (key, body) = match change {
                Change::Put(key, body) => (key, Some(body.as_slice())),
                Change::Delete(key) => (key, None),
            };
            if address != key {
                return Err(corrupt(
                    "collection history edit key differs from its index",
                ));
            }
            if key.space == Space::Heap {
                match key.key.first() {
                    Some(0x23) => {
                        let cell = if let Some(body) = body {
                            let cell = records::decode_vat(key, body)?;
                            // A put has a unique vat key per ordinal because
                            // all puts are at the new collection. An existing
                            // ordinal cannot be deleted and put in this batch.
                            if cell.order.clearing_input != next
                                || self.by_ordinal.contains_key(&cell.order.ordinal)
                                || self.by_order.contains_key(&cell.order)
                            {
                                return Err(corrupt(
                                    "eligibility edit rewrites a prior order or ordinal",
                                ));
                            }
                            cell
                        } else {
                            let cell = self.vat_deletion(key)?;
                            self.require(cell)?;
                            cell
                        };
                        require_companion(rows, records::owner_record(cell), body.is_some())?;
                    }
                    Some(0x24) => {
                        let cell = records::decode_owner(key, body.unwrap_or(&[1]))?;
                        // A vat deletion carries no owner in its body. Use
                        // its prior locator to reject a second owner deletion
                        // that refers to the same vat key.
                        if body.is_none() && self.by_order.get(&cell.order) != Some(&cell.owner) {
                            return Err(corrupt("owner deletion has no exact prior eligibility"));
                        }
                        require_companion(rows, records::vat_record(cell), body.is_some())?;
                    }
                    _ => {}
                }
            }
            stage(change)?;
        }

        // Every owner row is now known to represent one validated vat edit.
        // Use the immutable keys again so applying the batch needs no edit list.
        undo.collection.get_or_insert(self.collection);
        let owner_rows = PointKey {
            space: Space::Heap,
            key: vec![0x24],
        }..PointKey {
            space: Space::Heap,
            key: vec![0x25],
        };
        for (key, change) in rows.range(owner_rows) {
            let cell = Cell::decode_owner_key(&key.key[1..]).expect("validated owner key");
            match change {
                Change::Put(..) => {
                    undo.record(Edit::Put(cell));
                    self.insert(cell);
                }
                Change::Delete(..) => {
                    undo.record(Edit::Delete(cell));
                    self.delete(cell);
                }
            }
        }
        self.collection = Some(next);
        Ok(())
    }
}

fn require_companion(
    rows: &BTreeMap<PointKey, Change>,
    (key, body): (PointKey, Vec<u8>),
    is_put: bool,
) -> Result<(), StoreError> {
    let matches = match rows.get(&key) {
        Some(Change::Put(actual_key, actual_body)) => {
            is_put && actual_key == &key && actual_body == &body
        }
        Some(Change::Delete(actual_key)) => !is_put && actual_key == &key,
        None => false,
    };
    if !matches {
        return Err(corrupt("unpaired or crossed eligibility history edits"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cell(owner: u64, collection: u64, ordinal: u64) -> Cell {
        Cell {
            owner: NonZeroU64::new(owner).unwrap(),
            order: Order {
                clearing_input: NonZeroU64::new(collection).unwrap(),
                ordinal: NonZeroU64::new(ordinal).unwrap(),
            },
        }
    }

    fn puts(cell: Cell) -> [Change; 2] {
        [records::vat_record(cell), records::owner_record(cell)]
            .map(|(key, body)| Change::Put(key, body))
    }

    fn deletes(cell: Cell) -> [Change; 2] {
        [records::vat_record(cell).0, records::owner_record(cell).0].map(Change::Delete)
    }

    fn rows(ordinal: u64, changes: impl IntoIterator<Item = Change>) -> BTreeMap<PointKey, Change> {
        changes
            .into_iter()
            .chain([Change::Put(
                collection_key(),
                ordinal.to_be_bytes().to_vec(),
            )])
            .map(|change| {
                let key = match &change {
                    Change::Put(key, _) | Change::Delete(key) => key.clone(),
                };
                (key, change)
            })
            .collect()
    }

    #[test]
    fn rejects_unmatched_crossed_duplicate_and_malformed_edits() {
        let prior = cell(2, 1, 3);
        let new = cell(2, 2, 4);
        let crossed = cell(3, 2, 4);
        let extra_owner = cell(3, 1, 3);
        let mut history = History::default();
        let mut undo = Undo::default();
        history
            .install_indexed(&rows(1, puts(prior)), &mut undo, |_| Ok(()))
            .unwrap();

        let mut wrong_address = rows(2, puts(new));
        wrong_address.insert(records::owner_record(new).0, puts(crossed)[1].clone());
        let mut missing_clock = rows(2, puts(new));
        missing_clock.remove(&collection_key());
        let mut deleted_clock = rows(2, puts(new));
        deleted_clock.insert(collection_key(), Change::Delete(collection_key()));
        let bad_owner_body = Change::Put(records::owner_record(new).0, vec![2]);
        let bad_vat_body = Change::Put(records::vat_record(new).0, vec![0]);
        for delta in [
            missing_clock,
            deleted_clock,
            rows(1, puts(new)),
            rows(2, [puts(new)[0].clone()]),
            rows(2, [puts(new)[1].clone()]),
            rows(2, [puts(new)[0].clone(), puts(crossed)[1].clone()]),
            rows(2, [puts(new)[0].clone(), bad_owner_body]),
            rows(2, [bad_vat_body, puts(new)[1].clone()]),
            rows(
                2,
                deletes(prior)
                    .into_iter()
                    .chain([deletes(extra_owner)[1].clone()]),
            ),
            rows(2, deletes(prior).into_iter().chain(puts(cell(3, 2, 3)))),
            rows(2, puts(new).into_iter().chain(puts(cell(3, 1, 4)))),
            wrong_address,
        ] {
            assert_eq!(
                history
                    .install_indexed(&delta, &mut undo, |_| Ok(()))
                    .unwrap_err()
                    .kind,
                StoreErrorKind::Corrupt,
            );
            assert_eq!(history.collection(), Some(prior.order.clearing_input));
            history.require(prior).unwrap();
            assert_eq!(history.next(None), Some(prior));
            assert_eq!(history.next(Some(prior.order)), None);
            assert_eq!(undo.collection, Some(None));
            assert_eq!(undo.prior, BTreeMap::from([(prior.order.ordinal, None)]));
        }
    }

    #[test]
    fn last_staged_point_failure_preserves_history_and_group_undo_for_replay() {
        let prior = cell(2, 1, 1);
        let mut history = History::default();
        let mut undo = Undo::default();
        history
            .install_indexed(&rows(1, puts(prior)), &mut undo, |_| Ok(()))
            .unwrap();
        let unrelated = [0x22, 0x25].map(|tag| {
            Change::Delete(PointKey {
                space: Space::Heap,
                key: vec![tag],
            })
        });
        let delta = rows(
            2,
            deletes(prior)
                .into_iter()
                .chain((2..=128).flat_map(|ordinal| puts(cell(2, 2, ordinal))))
                .chain(unrelated),
        );
        let error = problem(StoreErrorKind::Storage, "fixture last staged point error");
        let mut staged = delta.values();
        assert_eq!(
            history
                .install_indexed(&delta, &mut undo, |change| {
                    assert!(core::ptr::eq(staged.next().unwrap(), change));
                    if staged.len() == 0 {
                        return Err(error.clone());
                    }
                    Ok(())
                })
                .unwrap_err(),
            error,
        );
        assert_eq!(history.collection(), Some(prior.order.clearing_input));
        history.require(prior).unwrap();
        assert_eq!(history.next(Some(prior.order)), None);
        for ordinal in 2..=128 {
            assert!(history.require(cell(2, 2, ordinal)).is_err());
        }
        assert_eq!(undo.collection, Some(None));
        assert_eq!(undo.prior, BTreeMap::from([(prior.order.ordinal, None)]));

        history
            .install_indexed(&delta, &mut undo, |_| Ok(()))
            .unwrap();
        assert_eq!(history.collection(), NonZeroU64::new(2));
        assert!(history.require(prior).is_err());
        for ordinal in 2..=128 {
            history.require(cell(2, 2, ordinal)).unwrap();
        }
        undo.rollback(&mut history);
        assert_eq!(history.collection(), None);
        assert!(history.by_ordinal.is_empty());
        assert!(history.by_order.is_empty());
        assert!(history.by_owner.is_empty());
    }
}
