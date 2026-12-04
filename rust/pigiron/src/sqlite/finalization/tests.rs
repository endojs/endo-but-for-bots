use crate::heap::{
    encode_value,
    finalization_cells::{allocation_key, validated_token_cell, CellFrame, TOKEN_INDEX_MARKER},
    object_key, ObjectId, Value, OBJECT_ALLOCATION_KEY,
};

use super::*;

mod pages;

fn object(id: u64) -> ObjectId {
    ObjectId::from_bytes(id.to_be_bytes())
}

fn token(id: u64) -> Vec<u8> {
    encode_value(&Value::Object(object(id)))
}

fn index(count: u64) -> NonZeroU64 {
    NonZeroU64::new(count).unwrap()
}

fn puts(range: &TokenRange, cell: NonZeroU64, held: Vec<u8>) -> [Change; 3] {
    let frame = CellFrame::encode(&token(7), Some(range.token()), held.len()).unwrap();
    let [cell, companion, index] = range.deletion_keys(cell);
    [
        Change::Put(cell, frame),
        Change::Put(companion, held),
        Change::Put(index, TOKEN_INDEX_MARKER.to_vec()),
    ]
}

fn issued_endpoints() -> [Change; 3] {
    [
        Change::Put(
            PointKey {
                space: Space::Allocation,
                key: OBJECT_ALLOCATION_KEY.to_vec(),
            },
            object(7).to_bytes().to_vec(),
        ),
        // These two issued endpoints have the one-byte ordinary object header.
        Change::Put(object_key(object(5), 1), vec![1]),
        Change::Put(object_key(object(7), 1), vec![1]),
    ]
}

fn seed_unrelated(connection: &Connection, count: u64, range: &TokenRange) {
    let other_owner = TokenRange::new(object(2), range.token()).unwrap();
    let other_token = TokenRange::new(object(1), &token(6)).unwrap();
    let target = token(7);
    for (ordinal_start, ordinal_end, excluded) in [
        (1, count / 2, other_owner),
        (count / 2 + 1, count, other_token),
    ] {
        let frame = CellFrame::encode(&target, Some(excluded.token()), 1).unwrap();
        // Seed both row families without materializing them in the Rust process.
        for (prefix, value) in [
            (
                &excluded.deletion_keys(index(1))[0].key[..9],
                frame.as_slice(),
            ),
            (excluded.start.key.as_slice(), TOKEN_INDEX_MARKER.as_slice()),
        ] {
            connection
                .execute(
                    "INSERT INTO pigiron_finalization_cell
                     WITH RECURSIVE ordinal(n) AS (
                       VALUES(?1) UNION ALL SELECT n+1 FROM ordinal WHERE n < ?2
                     )
                     SELECT 1, unhex(hex(?3) || printf('%016x',n)), ?4 FROM ordinal",
                    params![ordinal_start, ordinal_end, prefix, value],
                )
                .unwrap();
        }
    }
    let affected = connection
        .execute(
            "INSERT INTO pigiron_finalization_held
             SELECT space, CAST(X'21' || substr(key, 2) AS BLOB), X'00'
             FROM pigiron_finalization_cell WHERE space = 1 AND key >= X'20' AND key < X'21'",
            [],
        )
        .unwrap();
    assert_eq!(affected, count as usize);
}

// The synthetic records isolate storage cost from heap publication. The
// fixture first publishes the valid empty format discriminator and then
// seeds canonical row families directly below the publication validator.
fn fixture_points(store: &SqliteStore, edits: &[Change]) {
    for edit in edits {
        SqliteGroup::stage_plain(store, &store.reader, edit).unwrap();
    }
}

#[test]
fn token_seek_rejects_malformed_selected_rows_and_companions() {
    let fixture = layout_tests::Fixture::new();
    let store = SqliteStore::open_finalization_cells(fixture.database()).unwrap();
    let range = TokenRange::new(object(1), &token(5)).unwrap();
    let cell = index(1);
    let [cell_key, held_key, index_key] = range.deletion_keys(cell);
    let cases = [
        (
            Change::Put(range.start.clone(), TOKEN_INDEX_MARKER.to_vec()),
            "invalid finalization token index width",
        ),
        (
            Change::Put(index_key.clone(), vec![0; 131073]),
            "invalid finalization token index width",
        ),
        (
            Change::Put(index_key.clone(), vec![0]),
            "invalid finalization token index",
        ),
        (
            Change::Put(range.index_key(index(2)), TOKEN_INDEX_MARKER.to_vec()),
            "unissued finalization token index cell",
        ),
        (
            Change::Delete(cell_key.clone()),
            "missing finalization token cell",
        ),
        (
            Change::Put(
                cell_key,
                CellFrame::encode(&token(7), Some(&token(6)), 1).unwrap(),
            ),
            "mismatched finalization cell token",
        ),
        (
            Change::Delete(held_key.clone()),
            "mismatched finalization held width",
        ),
        (
            Change::Put(held_key, vec![0; 131073]),
            "mismatched finalization held width",
        ),
    ];
    for (edit, message) in cases {
        let mut group = store.begin(None).unwrap();
        let err = StoreGroup::seek_finalization_token(&mut group, &range, None)
            .err()
            .unwrap();
        assert_eq!(err.kind, StoreErrorKind::UnsupportedFormat);
        group.select_format(FINALIZATION_CELLS_FORMAT).unwrap();
        group.stage_group(&issued_endpoints()).unwrap();
        let mut edits = vec![Change::Put(
            allocation_key(),
            cell.get().to_be_bytes().to_vec(),
        )];
        edits.extend(puts(&range, cell, encode_value(&Value::Undefined)));
        // Do not let a valid earlier row mask the unissued row.
        if matches!(&edit, Change::Put(key, _) if *key == range.index_key(index(2))) {
            edits.push(Change::Delete(index_key.clone()));
        }
        edits.push(edit);
        group.stage_group(&edits).unwrap();
        let before = store.work();
        let error = StoreGroup::seek_finalization_token(&mut group, &range, None)
            .and_then(|hit| validated_token_cell(&mut group, &range, hit.unwrap()))
            .unwrap_err();
        assert_eq!(error.kind, StoreErrorKind::Corrupt);
        assert_eq!(error.diagnostic, message);
        assert!(store.work().read_bytes - before.read_bytes < 256);
        if message == "invalid finalization token index width" {
            assert!(group.connection.is_none());
        }
    }
}

fn freelist(connection: &Connection) -> u64 {
    connection
        .pragma_query_value(None, "freelist_count", |row| row.get(0))
        .unwrap()
}

#[test]
fn token_seek_is_selective_and_reclaims_held_overflow_without_reading_body() {
    let range = TokenRange::new(object(1), &token(5)).unwrap();
    let miss = TokenRange::new(object(1), &token(8)).unwrap();
    let mut logical_work = None;
    for count in [1024, 1_000_000] {
        let fixture = layout_tests::Fixture::new();
        let path = fixture.database();
        {
            let store = SqliteStore::open_finalization_cells(&path).unwrap();
            let mut group = store.begin(None).unwrap();
            group.select_format(FINALIZATION_CELLS_FORMAT).unwrap();
            group.stage_group(&issued_endpoints()).unwrap();
            assert!(matches!(
                group.commit(
                    NextHead {
                        revision: "seed".into(),
                        format_version: FINALIZATION_CELLS_FORMAT.into(),
                        consumer: vec![],
                    },
                    &[]
                ),
                Publication::Committed(_)
            ));
            store.reader.execute_batch("BEGIN IMMEDIATE").unwrap();
            seed_unrelated(&store.reader, count, &range);
            store.reader.execute_batch("COMMIT").unwrap();
        }

        let store = SqliteStore::open_finalization_cells(&path).unwrap();
        let mut group = store.begin(Some("seed")).unwrap();
        group.begin_delivery().unwrap();
        let before_register = store.work();
        let first = index(count + 1);
        let second = index(count + 2);
        let payload = encode_value(&Value::String(vec![0; 65536].into()));
        let mut edits = vec![Change::Put(
            allocation_key(),
            second.get().to_be_bytes().to_vec(),
        )];
        edits.extend(puts(&range, first, payload));
        edits.extend(puts(&range, second, encode_value(&Value::Undefined)));
        group.stage(&edits, &[]).unwrap();
        let after_register = store.work();
        assert_eq!(after_register.read_records, before_register.read_records);
        assert_eq!(
            after_register.written_records - before_register.written_records,
            7
        );
        assert!(after_register.vm_steps - before_register.vm_steps < 512);
        group.finish_delivery().unwrap();

        // A committed probe still sees only the seed. The writer view already
        // includes prior staged deliveries, including both selected rows.
        let head = store.snapshot().unwrap().unwrap();
        assert_eq!(
            store.read(&head, &[range.index_key(first)]).unwrap(),
            [None]
        );
        let before = store.work();
        assert!(group
            .seek_finalization_token(&miss, None)
            .unwrap()
            .is_none());
        let after_miss = store.work();
        assert_eq!(after_miss.read_records, before.read_records);
        assert_eq!(after_miss.read_bytes, before.read_bytes);

        let connection = group.connection.as_ref().unwrap();
        let overflow: u64 = connection
            .query_row(
                "SELECT count(*) FROM dbstat WHERE
                 name = 'pigiron_finalization_held' AND pagetype = 'overflow'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert!(overflow >= 32);
        let free_before = freelist(connection);

        group.begin_delivery().unwrap();
        let mut after = None;
        for expected in [first, second] {
            let hit = group
                .seek_finalization_token(&range, after)
                .unwrap()
                .unwrap();
            let (cell, keys) = validated_token_cell(&mut group, &range, hit).unwrap();
            assert_eq!(cell, expected);
            group.stage(&keys.map(Change::Delete), &[]).unwrap();
            after = Some(cell);
        }
        assert!(group
            .seek_finalization_token(&range, after)
            .unwrap()
            .is_none());
        assert!(group
            .seek_finalization_token(&range, None)
            .unwrap()
            .is_none());
        let work = store.work();
        let measured = (
            work.read_records - before.read_records,
            work.read_bytes - before.read_bytes,
            work.written_records - before.written_records,
        );
        assert_eq!(measured.0, 16);
        assert!(measured.1 < 512, "{measured:?}");
        assert_eq!(measured.2, 6);
        assert_eq!(work.fullscan_steps, before.fullscan_steps);
        assert!(after_miss.vm_steps - before.vm_steps < 64);
        assert!(work.vm_steps - after_miss.vm_steps < 512);
        if let Some(previous) = logical_work {
            assert_eq!(measured, previous);
        }
        logical_work = Some(measured);
        assert!(freelist(group.connection.as_ref().unwrap()) >= free_before + overflow);

        group.discard_delivery().unwrap();
        let hit = group
            .seek_finalization_token(&range, None)
            .unwrap()
            .unwrap();
        assert_eq!(
            validated_token_cell(&mut group, &range, hit).unwrap().0,
            first
        );
        let connection = group.connection.as_ref().unwrap();
        assert_eq!(freelist(connection), free_before);
        for (sql, start) in [
            (SEEK_FIRST, range.start.clone()),
            (SEEK_AFTER, range.index_key(first)),
        ] {
            let plan: String = connection
                .query_row(
                    &format!("EXPLAIN QUERY PLAN {sql}"),
                    params![
                        Space::Heap as u8,
                        start.key,
                        range.end.key,
                        start.key.len() + 8,
                        1
                    ],
                    |row| row.get(3),
                )
                .unwrap();
            assert!(
                plan.contains(
                    "USING INDEX sqlite_autoindex_pigiron_finalization_cell_1 (space=? AND key>? AND key<?)"
                ),
                "{plan}"
            );
        }

        // A control with the same owner/token filter and no key bounds must
        // exceed the VM-step ceiling even when it uses a space-only index seek.
        let mut control = connection
            .prepare(
                "SELECT count(*) FROM pigiron_finalization_cell
                 WHERE space = 1 AND substr(key, 1, length(?1)) = ?1",
            )
            .unwrap();
        let hits: u64 = control
            .query_row([range.start.key.as_slice()], |row| row.get(0))
            .unwrap();
        assert_eq!(hits, 2);
        let control_steps = control.get_status(StatementStatus::VmStep);
        assert!(control_steps > 512);
        println!(
            "{count} pairs: register={} miss={} two-delete={} masked-miss included, control={control_steps}, read={} records/{} bytes, overflow={overflow}",
            after_register.vm_steps - before_register.vm_steps,
            after_miss.vm_steps - before.vm_steps,
            work.vm_steps - after_miss.vm_steps,
            measured.0,
            measured.1,
        );
        drop(control);
        group.discard().unwrap();
        drop(store);
        if std::env::var_os("PIGIRON_FINALIZATION_PAGE_PROBE").is_some() {
            pages::measure(&path, count, &range, first, second);
        }
    }
}
