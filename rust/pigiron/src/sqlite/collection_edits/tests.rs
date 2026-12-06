use std::num::NonZeroU64;

use super::*;
use crate::heap::{ObjectId, Value};

fn cell(tag: u8, ordinal: u64) -> PointKey {
    let owner = ObjectId::from_bytes(1u64.to_be_bytes());
    let ordinal = NonZeroU64::new(ordinal).unwrap();
    if tag == cells::HELD {
        cells::held_key(owner, ordinal)
    } else {
        cells::cell_key(owner, ordinal)
    }
}

fn encoded_target() -> Vec<u8> {
    crate::heap::encode_value(&Value::Object(ObjectId::from_bytes(1u64.to_be_bytes())))
}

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
    let previous = Change::Delete(cell(cells::HELD, 1));
    scratch.stage(&[previous]).unwrap();
    scratch
        .connection
        .execute_batch(
            "CREATE TRIGGER fault BEFORE INSERT ON edits WHEN NEW.key = x'2100000000000000010000000000000003'
             BEGIN SELECT RAISE(ABORT, 'fixture collection edit failure'); END;",
        )
        .unwrap();

    let error = scratch
        .stage(&[
            Change::Delete(cell(cells::HELD, 2)),
            Change::Delete(cell(cells::HELD, 3)),
        ])
        .unwrap_err();
    assert!(
        error.diagnostic.contains("fixture collection edit failure"),
        "{error}"
    );
    assert_eq!(row_count(&scratch), 1);
    assert_eq!(
        scratch
            .stage(&[Change::Delete(cell(cells::HELD, 4))])
            .unwrap_err(),
        error
    );
    assert!(matches!(scratch.freeze(), Err(observed) if observed == error));
}

#[test]
fn duplicate_addresses_are_corrupt_within_and_across_batches() {
    let point = cell(cells::ACTIVE_CELL, 2);
    let put = Change::Put(
        point.clone(),
        CellFrame::encode(&encoded_target(), None, 1).unwrap(),
    );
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
        .stage(&[Change::Delete(cell(cells::HELD, 1)), delete])
        .unwrap_err();
    assert_eq!(error.kind, StoreErrorKind::Corrupt);
    assert!(error.diagnostic.contains("duplicate"));
    assert_eq!(row_count(&scratch), 1);
    assert!(matches!(scratch.freeze(), Err(observed) if observed == error));
}

#[test]
fn frozen_successors_use_unsigned_key_bytes_and_namespace_order() {
    let expected = [
        Change::Delete(cell(cells::ACTIVE_CELL, 0x7f)),
        Change::Delete(cell(cells::ACTIVE_CELL, 0x80)),
        Change::Delete(cell(cells::HELD, 0x80)),
        Change::Put(collection_key(), 1u64.to_be_bytes().to_vec()),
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
        frozen
            .next(Some(&cell(cells::ACTIVE_CELL, 0x7f)))
            .unwrap()
            .as_ref(),
        Some(&expected[1])
    );
    assert!(frozen.connection.execute("DELETE FROM edits", []).is_err());
}

#[test]
fn batch_and_storage_bounds_are_enforced() {
    let oversized_batch = [1_u8, 2, 3, 4, 5, 6].map(|value| Change::Delete(heap([value])));
    let invalid = [
        Change::Put(heap([0]), vec![0; MAX_CLEARED_BODY + 1]),
        Change::Put(key(Space::Allocation, [0]), vec![0; ORDINAL_BYTES + 1]),
        Change::Delete(heap(vec![0; MAX_TOKEN_INDEX_KEY_BYTES + 1])),
        Change::Delete(key(Space::Execution, [0])),
        Change::Put(collection_key(), vec![1; ORDINAL_BYTES - 1]),
        Change::Delete(collection_key()),
        Change::Put(cell(cells::HELD, 1), vec![1]),
        Change::Delete(heap([VAT_INDEX; 16])),
        Change::Put(
            cell(cells::ACTIVE_CELL, 1),
            CellFrame::encode(&encoded_target(), Some(&encoded_target()), 1).unwrap(),
        ),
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
        (1, vec![0_u8], vec![0_u8; MAX_CLEARED_BODY + 1]),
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
            rusqlite::named_params! {
                ":space": 1,
                ":key": &[0_u8],
                ":clock_key": collection_key().key.len(),
                ":heap_key": MAX_TOKEN_INDEX_KEY_BYTES,
                ":clock_body": ORDINAL_BYTES,
                ":heap_body": MAX_CLEARED_BODY,
            },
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
fn invalid_frozen_rows_report_corruption_instead_of_a_delete_or_miss() {
    for (space, key, body) in [
        (-2, cell(cells::HELD, 1).key, None),
        (1, vec![0_u8; MAX_TOKEN_INDEX_KEY_BYTES + 1], None),
        (
            1,
            cell(cells::ACTIVE_CELL, 1).key,
            Some(vec![0_u8; MAX_CLEARED_BODY + 1]),
        ),
        (1, cell(cells::ACTIVE_CELL, 1).key, Some(vec![0; 8])),
        (1, cell(cells::HELD, 1).key, Some(vec![1])),
        (1, vec![VAT_INDEX; 16], None),
        (
            1,
            vec![0; MAX_TOKEN_INDEX_KEY_BYTES],
            Some(vec![0; MAX_CLEARED_BODY]),
        ),
        (4, collection_key().key, Some(vec![0; ORDINAL_BYTES + 1])),
        (4, collection_key().key, Some(vec![1; ORDINAL_BYTES - 1])),
        (4, collection_key().key, None),
    ] {
        let scratch = Scratch::new().unwrap();
        scratch
            .connection
            .pragma_update(None, "ignore_check_constraints", true)
            .unwrap();
        scratch
            .connection
            .execute(INSERT, params![space, key, body])
            .unwrap();
        let frozen = scratch.freeze().unwrap();
        assert_eq!(frozen.next(None).unwrap_err().kind, StoreErrorKind::Corrupt);
    }
}

#[test]
fn non_blob_frozen_body_is_not_a_deletion() {
    let scratch = Scratch::new().unwrap();
    scratch
        .connection
        .execute_batch(
            "DROP TABLE edits;
         CREATE TABLE edits (space, key, body, PRIMARY KEY (space, key)) WITHOUT ROWID;",
        )
        .unwrap();
    scratch
        .connection
        .execute(
            INSERT,
            params![1, cell(cells::ACTIVE_CELL, 1).key, "invalid"],
        )
        .unwrap();
    let frozen = scratch.freeze().unwrap();
    assert_eq!(frozen.next(None).unwrap_err().kind, StoreErrorKind::Corrupt);
}

#[test]
fn first_history_rehearsal_preserves_the_read_only_edit_stream() {
    use crate::store::finalization_eligibility::records::{owner_record, vat_record};

    let one = NonZeroU64::MIN;
    let cell = Cell {
        owner: one,
        order: Order {
            clearing_input: one,
            ordinal: one,
        },
    };
    let (vat, owner) = vat_record(cell);
    let (owner_index, marker) = owner_record(cell);
    let expected = Change::Put(vat.clone(), owner);
    let mut scratch = Scratch::new().unwrap();
    scratch
        .stage(&[
            Change::Put(collection_key(), one.get().to_be_bytes().to_vec()),
            Change::Put(owner_index, marker),
            expected.clone(),
        ])
        .unwrap();
    let frozen = scratch.freeze().unwrap();
    frozen.rehearse_first().unwrap();
    assert_eq!(frozen.next(None).unwrap(), Some(expected));
    assert!(frozen.connection.execute("DELETE FROM edits", []).is_err());
}

#[test]
fn successor_rejects_an_oversized_body_before_resuming() {
    let mut scratch = Scratch::new().unwrap();
    let first = cell(cells::ACTIVE_CELL, 1);
    scratch.stage(&[Change::Delete(first.clone())]).unwrap();
    scratch
        .connection
        .pragma_update(None, "ignore_check_constraints", true)
        .unwrap();
    let huge = vec![0_u8; 1 << 20];
    scratch
        .connection
        .execute(INSERT, params![1, cell(cells::ACTIVE_CELL, 2).key, huge])
        .unwrap();
    let frozen = scratch.freeze().unwrap();
    assert_eq!(
        frozen.next(None).unwrap(),
        Some(Change::Delete(first.clone()))
    );
    assert_eq!(
        frozen.next(Some(&first)).unwrap_err().kind,
        StoreErrorKind::Corrupt
    );
}
