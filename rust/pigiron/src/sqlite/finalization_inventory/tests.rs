use super::*;
use crate::{
    sqlite::{layout_tests::Fixture, SqliteStore},
    store::Change,
};

const GRANT: Budget = Budget {
    record_operations: 64,
    logical_bytes: 1 << 20,
};

fn point(space: Space, key: impl Into<Vec<u8>>) -> PointKey {
    PointKey {
        space,
        key: key.into(),
    }
}

fn mask(owner: u64, hash: u64, depth: u8, prefix: u64) -> PointKey {
    let mut key = [0; 26];
    key[0] = 0x1a;
    key[1..9].copy_from_slice(&owner.to_be_bytes());
    key[9..17].copy_from_slice(&hash.to_be_bytes());
    key[17] = depth;
    key[18..].copy_from_slice(&prefix.to_be_bytes());
    point(Space::Heap, key)
}

#[test]
fn merged_inventory_is_sorted_across_tables_and_mask_depths() {
    let fixture = Fixture::new();
    let store = SqliteStore::open_finalization_cells(fixture.database()).unwrap();
    let mut group = store.begin(None).unwrap();
    assert_eq!(
        group.finalization_inventory().err().unwrap().kind,
        StoreErrorKind::UnsupportedFormat
    );
    group.select_format(FINALIZATION_CELLS_FORMAT).unwrap();

    let mut expected = vec![
        (point(Space::Root, b"root"), vec![0]),
        (point(Space::Heap, [3; 17]), vec![3]),
        (point(Space::Heap, [0x1c; 12]), vec![4]),
        (point(Space::Heap, [0x1d; 12]), vec![5]),
        (point(Space::Heap, [0x20; 17]), vec![6]),
        (point(Space::Heap, [0x21; 17]), vec![7; 32_768]),
        (point(Space::Allocation, b"counter"), vec![8]),
        (mask(1, 7, 5, 0), vec![0, 1]),
        (mask(1, 7, 1, 1), vec![0, 2]),
        (mask(1, 7, 2, 0), vec![0, 3]),
        (mask(1, 7, 2, 1), vec![0, 7]),
        (mask(1, 7, 2, 0x19), vec![1, 2, 3]),
        (mask(1, 7, 2, 0x1f), vec![0, 4]),
        (mask(1, 8, 3, 0), vec![0, 5]),
        (mask(1, 8, 2, 0x22), vec![0, 6]),
    ];
    let deleted = mask(1, 7, 1, 0);
    group.begin_delivery().unwrap();
    let mut changes: Vec<_> = expected
        .iter()
        .cloned()
        .map(|(key, value)| Change::Put(key, value))
        .collect();
    changes.push(Change::Put(deleted.clone(), vec![0, 9]));
    group.stage(&changes, &[]).unwrap();
    assert_eq!(
        group.finalization_inventory().err().unwrap().kind,
        StoreErrorKind::Stale
    );
    group.finish_delivery().unwrap();

    group.begin_delivery().unwrap();
    group.stage(&[Change::Delete(deleted)], &[]).unwrap();
    group.finish_delivery().unwrap();

    group.begin_delivery().unwrap();
    group
        .stage(&[Change::Delete(expected[0].0.clone())], &[])
        .unwrap();
    group.discard_delivery().unwrap();

    expected.sort_by(|(left, _), (right, _)| left.cmp(right));
    let inventory = group.finalization_inventory().unwrap();
    let mut after = None;
    for (expected_key, expected_value) in expected {
        let step = inventory.read_after(after.as_ref(), GRANT);
        let InventoryProgress::Point { key, value } = step.outcome.unwrap() else {
            panic!("expected {expected_key:?}");
        };
        assert_eq!((key.clone(), value), (expected_key, expected_value));
        after = Some(key);
    }
    assert!(matches!(
        inventory.read_after(after.as_ref(), GRANT).outcome.unwrap(),
        InventoryProgress::Exhausted
    ));
}

#[test]
fn length_gate_and_partition_errors_do_not_return_points() {
    let fixture = Fixture::new();
    let store = SqliteStore::open_finalization_cells(fixture.database()).unwrap();
    let mut group = store.begin(None).unwrap();
    group.select_format(FINALIZATION_CELLS_FORMAT).unwrap();
    let connection = group.connection.as_ref().unwrap();
    let key = point(Space::Heap, [0x21; 17]);
    connection
        .execute(
            PointTable::FinalizationHeld.put(),
            params![Space::Heap as u8, key.key, vec![0u8; 65_536]],
        )
        .unwrap();
    let view = group.finalization_inventory().unwrap();
    let metadata = Budget {
        record_operations: 7,
        logical_bytes: 7 * 17 + 17,
    };
    let exact = Budget {
        record_operations: metadata.record_operations + 1,
        logical_bytes: metadata.logical_bytes + 9 + 17 + 65_536,
    };
    for short in [
        Budget {
            record_operations: exact.record_operations - 1,
            ..exact
        },
        Budget {
            logical_bytes: exact.logical_bytes - 1,
            ..exact
        },
    ] {
        let step = view.read_after(None, short);
        assert!(matches!(step.outcome.unwrap(), InventoryProgress::Deferred));
        assert_eq!(step.work, metadata);
    }
    let step = view.read_after(None, exact);
    assert!(matches!(
        step.outcome.unwrap(),
        InventoryProgress::Point { .. }
    ));
    assert_eq!(step.work, exact);
    drop(view);

    connection
        .execute_batch("PRAGMA ignore_check_constraints=ON")
        .unwrap();
    connection
        .execute(
            PointTable::Record.put(),
            params![Space::Heap as u8, key.key, vec![0u8]],
        )
        .unwrap();
    connection
        .execute_batch("PRAGMA ignore_check_constraints=OFF")
        .unwrap();
    let view = group.finalization_inventory().unwrap();
    assert_eq!(
        view.read_after(None, GRANT).outcome.err().unwrap().kind,
        StoreErrorKind::Corrupt
    );
}

#[test]
fn successor_search_uses_two_column_bounds_in_all_partitions() {
    let fixture = Fixture::new();
    let store = SqliteStore::open_finalization_cells(fixture.database()).unwrap();
    let group = store.begin(None).unwrap();
    let connection = group.connection.as_ref().unwrap();
    for sql in TABLES
        .map(plain_successor_sql)
        .into_iter()
        .chain([PROBE_SQL])
    {
        let explain = format!("EXPLAIN {sql}");
        let mut statement = connection.prepare(&explain).unwrap();
        let opcodes = statement
            .query_map(params![1024, Space::Heap as u8, [0x00u8, 0x01]], |row| {
                Ok((row.get::<_, String>(1)?, row.get::<_, Option<String>>(5)?))
            })
            .unwrap()
            .collect::<rusqlite::Result<Vec<_>>>()
            .unwrap();
        assert!(
            opcodes.iter().any(
                |(opcode, width)| matches!(opcode.as_str(), "SeekGE" | "SeekGT")
                    && width.as_deref() == Some("2")
            ),
            "{opcodes:?}"
        );
        assert!(
            opcodes.iter().all(|(opcode, _)| !matches!(
                opcode.as_str(),
                "Rewind" | "Sort" | "SorterOpen" | "OpenAutoindex"
            )),
            "{opcodes:?}"
        );
    }
}

#[test]
fn malformed_pack_and_spill_relationships_fail_closed() {
    let key = mask(1, 7, 0, 0);
    let mut inline = [0u8; mask_pack::WIDTH];
    inline[1] = 1;
    let mut escaped = [0u8; mask_pack::WIDTH];
    escaped[3] = 1;
    for (pack, spill) in [
        (Some([0u8; mask_pack::WIDTH]), None),
        (Some(escaped), None),
        (Some(escaped), Some(vec![1u8; 2])),
        (Some(inline), Some(vec![1u8; 3])),
        (None, Some(vec![1u8; 3])),
    ] {
        let fixture = Fixture::new();
        let store = SqliteStore::open_finalization_cells(fixture.database()).unwrap();
        let mut group = store.begin(None).unwrap();
        group.select_format(FINALIZATION_CELLS_FORMAT).unwrap();
        let connection = group.connection.as_ref().unwrap();
        if let Some(pack) = pack {
            connection
                .execute(
                    "INSERT INTO pigiron_set_mask_pack VALUES (?1, ?2, ?3)",
                    params![Space::Heap as u8, key.key, pack],
                )
                .unwrap();
        }
        if let Some(spill) = spill {
            connection
                .execute(
                    PointTable::Collection.put(),
                    params![Space::Heap as u8, key.key, spill],
                )
                .unwrap();
        }
        let view = group.finalization_inventory().unwrap();
        assert_eq!(
            view.read_after(None, GRANT).outcome.err().unwrap().kind,
            StoreErrorKind::Corrupt
        );
    }
}

#[test]
fn noncanonical_representative_cannot_hide_inside_a_logical_slot_gap() {
    let fixture = Fixture::new();
    let store = SqliteStore::open_finalization_cells(fixture.database()).unwrap();
    let mut group = store.begin(None).unwrap();
    group.select_format(FINALIZATION_CELLS_FORMAT).unwrap();
    group
        .stage_group(&[Change::Put(mask(1, 7, 2, 0x1f), vec![0, 9])])
        .unwrap();
    let malformed = mask(1, 7, 2, 0x19);
    let mut inline = [0u8; mask_pack::WIDTH];
    inline[1] = 1;
    group
        .connection
        .as_ref()
        .unwrap()
        .execute(
            "INSERT INTO pigiron_set_mask_pack VALUES (?1, ?2, ?3)",
            params![Space::Heap as u8, malformed.key, inline],
        )
        .unwrap();
    let view = group.finalization_inventory().unwrap();
    let error = view.read_after(None, GRANT).outcome.err().unwrap();
    assert_eq!(error.kind, StoreErrorKind::Corrupt);
    assert!(error
        .diagnostic
        .contains("representative before logical slot"));
}
