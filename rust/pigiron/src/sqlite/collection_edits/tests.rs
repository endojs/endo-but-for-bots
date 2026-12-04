use super::*;

fn key(space: Space, bytes: impl Into<Vec<u8>>) -> PointKey {
    PointKey {
        space,
        key: bytes.into(),
    }
}

fn heap(bytes: impl Into<Vec<u8>>) -> PointKey {
    key(Space::Heap, bytes)
}

fn row_count(scratch: &Scratch) -> u32 {
    scratch
        .connection
        .query_row("SELECT count(*) FROM edits", [], |row| row.get(0))
        .unwrap()
}

#[test]
fn failure_at_a_later_row_rolls_back_the_batch_and_prevents_freezing() {
    let mut scratch = Scratch::new().unwrap();
    let previous = Change::Delete(heap([1]));
    scratch.stage(&[previous]).unwrap();
    scratch
        .connection
        .execute_batch(
            "CREATE TRIGGER fault BEFORE INSERT ON edits WHEN NEW.key = x'03'
             BEGIN SELECT RAISE(ABORT, 'fixture collection edit failure'); END;",
        )
        .unwrap();

    let error = scratch
        .stage(&[Change::Delete(heap([2])), Change::Delete(heap([3]))])
        .unwrap_err();
    assert!(
        error.diagnostic.contains("fixture collection edit failure"),
        "{error}"
    );
    assert_eq!(row_count(&scratch), 1);
    assert_eq!(
        scratch.stage(&[Change::Delete(heap([4]))]).unwrap_err(),
        error
    );
    assert!(matches!(scratch.freeze(), Err(observed) if observed == error));
}

#[test]
fn duplicate_addresses_are_corrupt_within_and_across_batches() {
    let point = heap([2]);
    let put = Change::Put(point.clone(), vec![1]);
    let delete = Change::Delete(point);

    let mut scratch = Scratch::new().unwrap();
    assert_eq!(
        scratch
            .stage(&[put.clone(), delete.clone()])
            .unwrap_err()
            .kind,
        StoreErrorKind::Corrupt
    );
    assert_eq!(row_count(&scratch), 0);

    let mut scratch = Scratch::new().unwrap();
    scratch.stage(&[put]).unwrap();
    let error = scratch
        .stage(&[Change::Delete(heap([1])), delete])
        .unwrap_err();
    assert_eq!(error.kind, StoreErrorKind::Corrupt);
    assert!(error.diagnostic.contains("duplicate"));
    assert_eq!(row_count(&scratch), 1);
    assert!(matches!(scratch.freeze(), Err(observed) if observed == error));
}

#[test]
fn frozen_successors_use_unsigned_key_bytes_and_namespace_order() {
    let put = |space, bytes, len| Change::Put(key(space, bytes), vec![7; len]);
    let heap_width = heap(vec![u8::MAX; MAX_TOKEN_INDEX_KEY_BYTES]);
    let allocation = key(Space::Allocation, [0]);
    let expected = [
        Change::Delete(heap([0])),
        put(Space::Heap, [0, 0x80].to_vec(), 0),
        put(Space::Heap, [0x80].to_vec(), 144),
        Change::Put(heap_width, vec![4; MAX_ACTIVE_CELL_BYTES]),
        Change::Put(allocation, vec![2; ORDINAL_BYTES]),
    ];
    let mut scratch = Scratch::new().unwrap();
    let reversed: Vec<_> = expected.iter().rev().cloned().collect();
    scratch.stage(&reversed).unwrap();
    let frozen = scratch.freeze().unwrap();

    let mut after = None;
    for edit in &expected {
        assert_eq!(frozen.next(after).unwrap().as_ref(), Some(edit));
        after = Some(match edit {
            Change::Put(key, _) | Change::Delete(key) => key,
        });
    }
    assert!(frozen.next(after).unwrap().is_none());
    assert_eq!(
        frozen.next(Some(&heap([0, 1]))).unwrap().as_ref(),
        Some(&expected[1])
    );
    assert!(frozen.connection.execute("DELETE FROM edits", []).is_err());
}

#[test]
fn batch_and_storage_bounds_are_enforced() {
    let oversized_batch = [1_u8, 2, 3, 4, 5, 6].map(|value| Change::Delete(heap([value])));
    let invalid = [
        Change::Put(heap([0]), vec![0; MAX_ACTIVE_CELL_BYTES + 1]),
        Change::Put(key(Space::Allocation, [0]), vec![0; ORDINAL_BYTES + 1]),
        Change::Delete(heap(vec![0; MAX_TOKEN_INDEX_KEY_BYTES + 1])),
        Change::Delete(key(Space::Execution, [0])),
    ];

    let mut scratch = Scratch::new().unwrap();
    assert_eq!(
        scratch.stage(&oversized_batch).unwrap_err().kind,
        StoreErrorKind::Corrupt
    );
    assert_eq!(row_count(&scratch), 0);
    for invalid in invalid {
        let mut scratch = Scratch::new().unwrap();
        assert_eq!(
            scratch.stage(&[invalid]).unwrap_err().kind,
            StoreErrorKind::Corrupt
        );
        assert_eq!(row_count(&scratch), 0);
        assert!(scratch.freeze().is_err());
    }

    let scratch = Scratch::new().unwrap();
    for (space, key, body) in [
        (1, vec![0_u8], vec![0_u8; MAX_ACTIVE_CELL_BYTES + 1]),
        (4, vec![0_u8], vec![0_u8; ORDINAL_BYTES + 1]),
        (1, vec![0_u8; MAX_TOKEN_INDEX_KEY_BYTES + 1], Vec::new()),
    ] {
        let error = scratch
            .connection
            .execute(INSERT, params![space, key, body])
            .unwrap_err();
        assert!(matches!(error, Error::SqliteFailure(cause, _)
            if cause.extended_code == rusqlite::ffi::SQLITE_CONSTRAINT_CHECK));
    }
}

#[test]
fn frozen_seek_uses_the_composite_primary_key() {
    let frozen = Scratch::new().unwrap().freeze().unwrap();
    let mut explain = frozen
        .connection
        .prepare(&format!("EXPLAIN QUERY PLAN {NEXT}"))
        .unwrap();
    let plan = explain
        .query_map(
            params![
                1,
                &[0_u8],
                MAX_TOKEN_INDEX_KEY_BYTES,
                ORDINAL_BYTES,
                MAX_ACTIVE_CELL_BYTES
            ],
            |row| row.get::<_, String>(3),
        )
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    assert_eq!(plan.len(), 1, "{plan:?}");
    assert!(
        plan[0].contains("SEARCH edits USING PRIMARY KEY"),
        "{plan:?}"
    );
    assert!(plan[0].contains("(space,key)>(?,?)"), "{plan:?}");
}

#[test]
fn oversized_stored_body_reports_corruption_instead_of_a_delete_or_miss() {
    let scratch = Scratch::new().unwrap();
    scratch
        .connection
        .pragma_update(None, "ignore_check_constraints", true)
        .unwrap();
    scratch
        .connection
        .execute(INSERT, params![4, &[0_u8], vec![0_u8; ORDINAL_BYTES + 1]])
        .unwrap();
    let frozen = scratch.freeze().unwrap();
    assert_eq!(frozen.next(None).unwrap_err().kind, StoreErrorKind::Corrupt);
}
