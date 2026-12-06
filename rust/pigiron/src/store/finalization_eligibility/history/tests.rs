use super::*;

fn nz(value: u64) -> NonZeroU64 {
    NonZeroU64::new(value).unwrap()
}

fn cell(owner: u64, collection: u64, ordinal: u64) -> Cell {
    Cell {
        owner: nz(owner),
        order: Order {
            clearing_input: nz(collection),
            ordinal: nz(ordinal),
        },
    }
}

fn address(change: &Change) -> &PointKey {
    match change {
        Change::Put(key, _) | Change::Delete(key) => key,
    }
}

fn canonical(mut changes: Vec<Change>) -> Vec<Change> {
    changes.sort_by(|a, b| address(a).cmp(address(b)));
    changes
}

fn ordinal(value: u64) -> Change {
    Change::Put(collection_key(), value.to_be_bytes().to_vec())
}

fn put(cell: Cell) -> [Change; 2] {
    [records::vat_record(cell), records::owner_record(cell)]
        .map(|(key, body)| Change::Put(key, body))
}

fn delete(cell: Cell) -> [Change; 2] {
    [records::vat_record(cell).0, records::owner_record(cell).0].map(Change::Delete)
}

fn history(history: &History) -> (Option<NonZeroU64>, Vec<Cell>) {
    let mut cells = Vec::new();
    let mut after = None;
    while let Some(cell) = history.next(after) {
        after = Some(cell.order);
        cells.push(cell);
    }
    (history.collection(), cells)
}

#[test]
fn consecutive_collections_follow_vat_order_and_keep_older_clearings_unchanged() {
    let mut state = History::default();
    assert_eq!(history(&state), (None, vec![]));
    let preserved = cell(u64::MAX, 1, 256);
    let retired = cell(1, 1, 255);
    state
        .apply_collection(canonical(
            put(preserved)
                .into_iter()
                .chain(put(retired))
                .chain([ordinal(1)])
                .collect(),
        ))
        .unwrap();
    assert_eq!(history(&state), (Some(nz(1)), vec![retired, preserved]));

    let new = cell(1, 2, 1);
    let unrelated = Change::Put(
        PointKey {
            space: Space::Heap,
            key: vec![0x21],
        },
        vec![7],
    );
    state
        .apply_collection(canonical(
            put(new)
                .into_iter()
                .chain(delete(retired))
                .chain([ordinal(2), unrelated])
                .collect(),
        ))
        .unwrap();
    assert_eq!(history(&state), (Some(nz(2)), vec![preserved, new]));

    state.apply_collection([ordinal(3)]).unwrap();
    assert_eq!(history(&state), (Some(nz(3)), vec![preserved, new]));
    assert!(state.remove(cell(1, 2, 256)).is_err());
    state.remove(preserved).unwrap();
    assert_eq!(state.next(Some(preserved.order)), Some(new));
    assert_eq!(history(&state), (Some(nz(3)), vec![new]));
    assert!(state.remove(preserved).is_err());
}

#[test]
fn owner_lookup_is_bounded_and_continues_after_a_removed_cursor() {
    let mut state = History::default();
    let earliest = cell(7, 1, 255);
    let next = cell(7, 1, 256);
    let other = cell(8, 1, 257);
    state
        .apply_collection(canonical(
            put(other)
                .into_iter()
                .chain(put(next))
                .chain(put(earliest))
                .chain([ordinal(1)])
                .collect(),
        ))
        .unwrap();
    let newer = cell(7, 2, 1);
    state
        .apply_collection(canonical(
            put(newer).into_iter().chain([ordinal(2)]).collect(),
        ))
        .unwrap();

    let mut range = OwnerRange {
        owner: nz(7),
        after: None,
        through: Order::end_of(nz(1)),
    };
    assert_eq!(state.next_owner(range), Some(earliest));
    range.after = Some(earliest.order);
    state.remove(earliest).unwrap();
    assert_eq!(state.next_owner(range), Some(next));
    range.after = Some(next.order);
    assert_eq!(state.next_owner(range), None);
    range.after = Some(newer.order);
    assert_eq!(state.next_owner(range), None);
    range.owner = nz(8);
    range.after = None;
    assert_eq!(state.next_owner(range), Some(other));
}

#[test]
fn malformed_pairs_and_rewrites_leave_both_old_indexes_and_ordinal_intact() {
    let mut state = History::default();
    let prior = cell(2, 1, 200);
    let new = cell(1, 2, 255);
    state
        .apply_collection(canonical(
            put(prior).into_iter().chain([ordinal(1)]).collect(),
        ))
        .unwrap();
    let bad = [
        vec![ordinal(3)],
        vec![Change::Delete(collection_key())],
        vec![],
        vec![ordinal(2), ordinal(2)],
        vec![ordinal(2), put(new)[0].clone(), put(new)[1].clone()],
        canonical(vec![ordinal(2), put(new)[0].clone()]),
        canonical(vec![
            ordinal(2),
            put(new)[0].clone(),
            put(cell(9, 2, 255))[1].clone(),
        ]),
        canonical(vec![
            ordinal(2),
            delete(prior)[0].clone(),
            delete(cell(9, 1, 200))[1].clone(),
        ]),
        canonical(
            put(cell(2, 2, 200))
                .into_iter()
                .chain(delete(prior))
                .chain([ordinal(2)])
                .collect(),
        ),
        canonical(
            put(cell(3, 1, 201))
                .into_iter()
                .chain([ordinal(2)])
                .collect(),
        ),
    ];
    for changes in bad {
        assert_eq!(
            state.apply_collection(changes).unwrap_err().kind,
            StoreErrorKind::Corrupt
        );
        assert_eq!(history(&state), (Some(nz(1)), vec![prior]));
        assert_eq!(
            state.next_owner(OwnerRange {
                owner: prior.owner,
                after: None,
                through: prior.order
            }),
            Some(prior)
        );
    }
}

#[test]
fn late_stream_failure_preserves_pending_edits_and_source_error() {
    let mut state = History::default();
    let prior = cell(2, 1, 3);
    let new = cell(1, 2, 4);
    state
        .apply_collection(canonical(
            put(prior).into_iter().chain([ordinal(1)]).collect(),
        ))
        .unwrap();
    let delta = canonical(
        put(new)
            .into_iter()
            .chain(delete(prior))
            .chain([ordinal(2)])
            .collect(),
    );
    let error = problem(StoreErrorKind::Storage, "fixture late source error");
    assert_eq!(
        state
            .apply_collection_fallible(delta.iter().cloned().map(Ok).chain([Err(error.clone())]))
            .unwrap_err(),
        error
    );
    assert_eq!(history(&state), (Some(nz(1)), vec![prior]));
    state.apply_collection(delta).unwrap();
    assert_eq!(history(&state), (Some(nz(2)), vec![new]));
}

#[test]
fn maximum_collection_rejects_new_work_before_polling_its_source() {
    let mut state = History {
        collection: Some(NonZeroU64::MAX),
        ..History::default()
    };
    let changes = std::iter::from_fn(|| -> Option<Change> {
        panic!("exhausted history polled");
    });
    assert!(state.apply_collection(changes).is_err());
    assert_eq!(state.collection(), Some(NonZeroU64::MAX));
}

#[test]
fn a_failed_attempt_restores_only_its_own_removals_in_all_three_indexes() {
    let mut state = History::default();
    let [a, b, c, d] = [cell(1, 1, 1), cell(2, 1, 2), cell(1, 1, 3), cell(2, 1, 4)];
    state
        .apply_collection(canonical(
            [a, b, c, d]
                .into_iter()
                .flat_map(put)
                .chain([ordinal(1)])
                .collect(),
        ))
        .unwrap();
    let mut prior = Removals::begin(&mut state);
    prior.remove(a).unwrap();
    prior.seal();
    let range = OwnerRange {
        owner: b.owner,
        after: None,
        through: Order::end_of(nz(1)),
    };
    {
        let mut attempt = Removals::begin(&mut state);
        assert!(attempt.removed.is_empty());
        attempt.remove(b).unwrap();
        attempt.remove(c).unwrap();
        assert_eq!(attempt.current().next_owner(range), Some(d));
        assert!(attempt.remove(c).is_err());
        assert_eq!(attempt.removed, [b, c]);
    }
    assert_eq!(history(&state), (Some(nz(1)), vec![b, c, d]));
    assert_eq!(state.next_owner(range), Some(b));
    assert!(state.require(a).is_err());
    for restored in [b, c, d] {
        state.require(restored).unwrap();
    }
}

#[test]
fn group_rollback_restores_original_clock_and_pending_across_sealed_calls() {
    let mut state = History::default();
    let [consumed, retired, untouched] = [cell(1, 1, 1), cell(2, 1, 2), cell(2, 1, 3)];
    state
        .apply_collection(canonical(
            [consumed, retired, untouched]
                .into_iter()
                .flat_map(put)
                .chain([ordinal(1)])
                .collect(),
        ))
        .unwrap();
    let mut undo = Undo::default();
    let mut cleanup = Removals::begin(&mut state);
    cleanup.remove(consumed).unwrap();
    cleanup.seal_into(&mut undo);

    let transient = cell(1, 2, 4);
    let replacement = cell(3, 2, 1);
    state
        .apply_collection_recording(
            canonical(
                put(transient)
                    .into_iter()
                    .chain(put(replacement))
                    .chain(delete(retired))
                    .chain([ordinal(2)])
                    .collect(),
            )
            .into_iter()
            .map(Ok),
            &mut undo,
        )
        .unwrap();
    let mut cleanup = Removals::begin(&mut state);
    cleanup.remove(transient).unwrap();
    cleanup.seal_into(&mut undo);
    state
        .apply_collection_recording([Ok(ordinal(3))], &mut undo)
        .unwrap();
    assert_eq!(history(&state), (Some(nz(3)), vec![untouched, replacement]));
    assert_eq!(
        undo.prior,
        BTreeMap::from([
            (consumed.order.ordinal, Some(consumed)),
            (retired.order.ordinal, Some(retired))
        ]),
    );

    undo.rollback(&mut state);
    assert_eq!(
        history(&state),
        (Some(nz(1)), vec![consumed, retired, untouched])
    );
    for original in [consumed, retired, untouched] {
        state.require(original).unwrap();
    }
    assert!(state.require(transient).is_err());
    assert!(state.require(replacement).is_err());
}

#[test]
fn failed_calls_preserve_earlier_sealed_work_and_its_undo() {
    let mut state = History::default();
    let mut undo = Undo::default();
    let first = cell(1, 1, 1);
    let second = cell(1, 2, 2);
    state
        .apply_collection_recording(
            canonical(put(first).into_iter().chain([ordinal(1)]).collect())
                .into_iter()
                .map(Ok),
            &mut undo,
        )
        .unwrap();
    let error = problem(StoreErrorKind::Storage, "fixture late source error");
    assert_eq!(
        state
            .apply_collection_recording(
                canonical(
                    put(second)
                        .into_iter()
                        .chain(delete(first))
                        .chain([ordinal(2)])
                        .collect(),
                )
                .into_iter()
                .map(Ok)
                .chain([Err(error.clone())]),
                &mut undo,
            )
            .unwrap_err(),
        error,
    );
    {
        let mut cleanup = Removals::begin(&mut state);
        cleanup.remove(first).unwrap();
        assert!(cleanup.remove(second).is_err());
    }
    assert_eq!(history(&state), (Some(nz(1)), vec![first]));
    state.require(first).unwrap();
    assert_eq!(undo.prior, BTreeMap::from([(first.order.ordinal, None)]));

    undo.rollback(&mut state);
    assert_eq!(history(&state), (None, vec![]));
    assert!(state.require(first).is_err());
    state.apply_collection([ordinal(1)]).unwrap();
}
