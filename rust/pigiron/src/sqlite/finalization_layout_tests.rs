//! Native development layout routing, snapshot and reopening checks.

use super::*;

fn heap(prefix: u8) -> PointKey {
    PointKey {
        space: Space::Heap,
        key: vec![prefix],
    }
}

fn next(format: &str) -> NextHead {
    NextHead {
        revision: "first".into(),
        format_version: format.into(),
        consumer: vec![],
    }
}

#[test]
fn crossed_guest_provisioning_leaves_an_empty_lineage_usable() {
    use crate::vm::{create_compartment, create_finalization_cells_compartment};

    let fixture = layout_tests::Fixture::new();
    let candidate = SqliteStore::open_finalization_cells(fixture.database()).unwrap();
    let mut group = candidate.begin(None).unwrap();
    assert_eq!(
        create_compartment(&mut group, 1, &[]).unwrap_err().kind,
        StoreErrorKind::UnsupportedFormat
    );
    assert_eq!(
        group.begin_delivery().unwrap_err().kind,
        StoreErrorKind::UnsupportedFormat
    );
    create_finalization_cells_compartment(&mut group, 1, &[]).unwrap();
    group.discard().unwrap();
    assert!(candidate.snapshot().unwrap().is_none());

    let fixture = layout_tests::Fixture::new();
    let historical = SqliteStore::open(fixture.database()).unwrap();
    let mut group = historical.begin(None).unwrap();
    assert_eq!(
        create_finalization_cells_compartment(&mut group, 1, &[])
            .unwrap_err()
            .kind,
        StoreErrorKind::UnsupportedFormat
    );
    create_compartment(&mut group, 1, &[]).unwrap();
    group.discard().unwrap();
    assert!(historical.snapshot().unwrap().is_none());
}

#[test]
fn finalization_layout_routes_records_and_preserves_rollback_and_backup() {
    let fixture = layout_tests::Fixture::new();
    let path = fixture.database();
    let store = SqliteStore::open_finalization_cells(&path).unwrap();
    assert_eq!(
        physical_version(&store.reader).unwrap(),
        FINALIZATION_CELLS_LAYOUT
    );

    // Bare prefixes exercise physical routing even when suffix framing is absent.
    let keys = [
        heap(0x1e),
        heap(0x1f),
        heap(0x20),
        heap(0x21),
        heap(0x22),
        heap(0x23),
        PointKey {
            space: Space::Allocation,
            key: vec![0x21],
        },
    ];
    let values = [
        vec![0],
        vec![1],
        vec![2],
        vec![3; 8192],
        vec![4],
        vec![5],
        vec![6],
    ];
    let edits: Vec<_> = keys
        .iter()
        .cloned()
        .zip(values.iter().cloned())
        .map(|(key, value)| Change::Put(key, value))
        .collect();

    let mut group = store.begin(None).unwrap();
    assert_eq!(
        group.stage_group(&edits).unwrap_err().kind,
        StoreErrorKind::UnsupportedFormat
    );
    assert_eq!(
        group.enable_weak_collections_format().unwrap_err().kind,
        StoreErrorKind::UnsupportedFormat
    );
    assert!(!group.supports_consumer_message_delivery());
    group.select_format(FINALIZATION_CELLS_FORMAT).unwrap();
    group.stage_group(&edits).unwrap();

    group.begin_delivery().unwrap();
    group
        .stage(
            &[
                Change::Delete(keys[2].clone()),
                Change::Delete(keys[3].clone()),
            ],
            &[],
        )
        .unwrap();
    assert_eq!(group.read(&keys[2..4]).unwrap(), vec![None, None]);
    assert!(store.snapshot().unwrap().is_none());
    group.discard_delivery().unwrap();
    assert_eq!(
        group.read(&keys[2..4]).unwrap(),
        vec![Some(values[2].clone()), Some(values[3].clone())]
    );
    assert!(matches!(
        group.commit(next(FINALIZATION_CELLS_FORMAT), &[]),
        Publication::Failed(_)
    ));
    let mut group = store.begin(None).unwrap();
    group.enable_finalization_cells_format().unwrap();
    assert!(matches!(
        group.commit(next(FINALIZATION_CELLS_FORMAT), &[]),
        Publication::Committed(_)
    ));
    // Inject deliberately malformed suffixes at the storage boundary to check
    // partition routing and backup without admitting them through publication.
    let prior_records = store
        .reader
        .query_row("SELECT count(*) FROM pigiron_record", [], |row| {
            row.get::<_, i64>(0)
        })
        .unwrap();
    for (key, value) in keys.iter().zip(&values) {
        store
            .reader
            .execute(
                store.layout.table(key).put(),
                params![key.space as u8, key.key, value],
            )
            .unwrap();
    }

    for (table, count) in [
        ("pigiron_record", prior_records + 2),
        ("pigiron_weak_membership", 1),
        ("pigiron_finalization_cell", 3),
        ("pigiron_finalization_held", 1),
    ] {
        assert_eq!(
            store
                .reader
                .query_row(&format!("SELECT count(*) FROM {table}"), [], |row| row
                    .get::<_, i64>(0))
                .unwrap(),
            count
        );
    }
    for (table, space, prefix) in [
        ("pigiron_record", 1, 0x1f_u8),
        ("pigiron_finalization_cell", 1, 0x21),
        ("pigiron_finalization_held", 1, 0x22),
        ("pigiron_finalization_cell", 4, 0x22),
    ] {
        let result = store.reader.execute(
            &format!("INSERT INTO {table} (space, key, value) VALUES (?1, ?2, X'01')"),
            params![space, &[prefix][..]],
        );
        assert!(matches!(
            result,
            Err(Error::SqliteFailure(error, _))
                if error.extended_code == rusqlite::ffi::SQLITE_CONSTRAINT_CHECK
        ));
    }

    let backup_fixture = layout_tests::Fixture::new();
    let backup = backup_fixture.database();
    store.backup(&backup).unwrap();
    drop(store);
    for store in [
        SqliteStore::open_finalization_cells(&path).unwrap(),
        SqliteStore::open(backup).unwrap(),
    ] {
        let head = store.snapshot().unwrap().unwrap();
        assert_eq!(head.format_version, FINALIZATION_CELLS_FORMAT);
        assert_eq!(
            store.read(&head, &keys).unwrap(),
            values.iter().cloned().map(Some).collect::<Vec<_>>()
        );

        let budget = InventoryBudget {
            record_operations: 100,
            logical_bytes: 16384,
        };
        let projected = projection::verify_point(&store, &head, &keys[1], budget);
        assert_eq!(
            projected.progress.unwrap_err().kind,
            StoreErrorKind::UnsupportedFormat
        );
        assert_eq!(projected.work, InventoryWork::default());

        let mut group = store.begin(Some("first")).unwrap();
        assert_eq!(group.checkpoint_format(), FINALIZATION_CELLS_FORMAT);
        assert_eq!(
            group
                .read_bounded(&keys[3], values[3].len() - 1)
                .unwrap_err()
                .kind,
            StoreErrorKind::Corrupt
        );
        drop(group);
        #[cfg(feature = "checkpoint-transfer")]
        assert_eq!(
            store.export_transfer("unused").unwrap_err().kind,
            StoreErrorKind::UnsupportedFormat
        );
    }
}

#[test]
fn finalization_layout_rejects_crossed_heads_and_unpublished_records() {
    for (layout, version) in [
        (PACKED_SET_LAYOUT, FINALIZATION_CELLS_FORMAT),
        (WEAK_COLLECTIONS_LAYOUT, FINALIZATION_CELLS_FORMAT),
        (FINALIZATION_CELLS_LAYOUT, WEAK_COLLECTIONS_FORMAT),
        (FINALIZATION_CELLS_LAYOUT, FORMAT),
    ] {
        let fixture = layout_tests::Fixture::new();
        let path = fixture.database();
        let store = SqliteStore::open_layout(&path, Some(layout)).unwrap();
        store
            .reader
            .execute(
                "UPDATE pigiron_meta SET version = ?1, revision = 'crossed'",
                [version],
            )
            .unwrap();
        drop(store);
        assert_eq!(
            SqliteStore::open(path).err().unwrap().kind,
            StoreErrorKind::UnsupportedFormat
        );
    }

    for (table, prefix) in [
        ("pigiron_finalization_cell", 0x20_u8),
        ("pigiron_finalization_held", 0x21),
    ] {
        let fixture = layout_tests::Fixture::new();
        let path = fixture.database();
        let store = SqliteStore::open_finalization_cells(&path).unwrap();
        store
            .reader
            .execute(
                &format!("INSERT INTO {table} (space, key, value) VALUES (1, ?1, X'01')"),
                [&[prefix][..]],
            )
            .unwrap();
        drop(store);
        assert_eq!(
            SqliteStore::open_finalization_cells(path)
                .err()
                .unwrap()
                .kind,
            StoreErrorKind::Corrupt
        );
    }
}

#[test]
fn finalization_layout_caps_indexed_key_widths() {
    let fixture = layout_tests::Fixture::new();
    let store = SqliteStore::open_finalization_cells(fixture.database()).unwrap();
    let max_token_key = crate::heap::finalization_cells::MAX_TOKEN_INDEX_KEY_BYTES;
    for (table, prefix, width) in [
        ("pigiron_finalization_cell", 0x22, max_token_key),
        ("pigiron_finalization_held", 0x21, 17),
    ] {
        let mut key = vec![0_u8; width];
        key[0] = prefix;
        store
            .reader
            .execute(
                &format!("INSERT INTO {table} VALUES (1, ?1, X'00')"),
                [&key],
            )
            .unwrap();
        let mut oversized = key.clone();
        oversized.push(0);
        for result in [
            store.reader.execute(
                &format!("INSERT INTO {table} VALUES (1, ?1, X'00')"),
                [&oversized],
            ),
            store.reader.execute(
                &format!("UPDATE {table} SET key = ?1 WHERE space = 1 AND key = ?2"),
                params![&oversized, &key],
            ),
        ] {
            assert!(matches!(
                result,
                Err(Error::SqliteFailure(error, _))
                    if error.extended_code == rusqlite::ffi::SQLITE_CONSTRAINT_CHECK
            ));
        }
    }
}

#[test]
fn finalization_layout_requires_exact_table_schema() {
    for (table, schema, limit) in [
        ("pigiron_finalization_cell", FINALIZATION_CELL, 148),
        ("pigiron_finalization_held", FINALIZATION_HELD, 17),
    ] {
        let unbounded = schema.replace(&format!(" CHECK (length(key) <= {limit})"), "");
        for suffix in ["", ", WITHOUT ROWID"] {
            let fixture = layout_tests::Fixture::new();
            let path = fixture.database();
            let store = SqliteStore::open_finalization_cells(&path).unwrap();
            store
                .reader
                .execute_batch(&format!("DROP TABLE {table}; {unbounded}{suffix};"))
                .unwrap();
            drop(store);
            assert_eq!(
                SqliteStore::open_finalization_cells(path)
                    .err()
                    .unwrap()
                    .kind,
                StoreErrorKind::Corrupt,
            );
        }
    }
}

#[test]
fn historical_layout_preserves_finalization_prefixes_as_opaque_points() {
    let fixture = layout_tests::Fixture::new();
    let path = fixture.database();
    let store = SqliteStore::open(&path).unwrap();
    let keys: Vec<_> = (0x1f..=0x22).map(heap).collect();
    let mut group = store.begin(None).unwrap();
    let edits: Vec<_> = keys
        .iter()
        .cloned()
        .map(|key| Change::Put(key, vec![7]))
        .collect();
    group.stage_group(&edits).unwrap();
    assert!(matches!(
        group.commit(next(FORMAT), &[]),
        Publication::Committed(_)
    ));
    drop(store);

    assert_eq!(
        SqliteStore::open_finalization_cells(&path)
            .err()
            .unwrap()
            .kind,
        StoreErrorKind::UnsupportedFormat
    );
    let store = SqliteStore::open(path).unwrap();
    let head = store.snapshot().unwrap().unwrap();
    assert_eq!(store.read(&head, &keys).unwrap(), vec![Some(vec![7]); 4]);
}
