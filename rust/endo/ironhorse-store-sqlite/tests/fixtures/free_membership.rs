use super::*;
use ironhorse_snapshot::store::{encode_all_free_segs, FREE_SEG_ENTRIES};

fn projection(conn: &Connection) -> Vec<(u32, u32)> {
    let mut rows = conn
        .prepare("SELECT slot, seg FROM trial_free_slot ORDER BY slot")
        .unwrap();
    rows.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

fn expected_projection(free: &[u32]) -> Vec<(u32, u32)> {
    let mut rows: Vec<_> = free
        .iter()
        .enumerate()
        .map(|(position, &slot)| (slot, position as u32 / FREE_SEG_ENTRIES))
        .collect();
    rows.sort_unstable();
    rows
}

#[test]
fn sqlite_free_membership_moves_across_segments_atomically() {
    // This is the transaction helper beneath catalog admission. The
    // legacy indexed envelope still limits published inventory to one
    // segment, so the test exercises the existing packed format here.
    let width = FREE_SEG_ENTRIES as usize;
    let mut free: Vec<_> = (1..=2 * FREE_SEG_ENTRIES + 2).collect();
    let slot_count = free.len() as u32 + 10;
    let counts = Cell::new(TrialReadCounts::default());
    let mut conn = Connection::open_in_memory().unwrap();
    create_projection_layout(&conn).unwrap();
    sync_free_slots(
        &conn,
        &encode_all_free_segs(&free),
        0,
        free.len() as u32,
        slot_count,
        &counts,
    )
    .unwrap();

    // In either insertion order a moved ID still belongs to one of the
    // old segments. Only deleting all replacements first can succeed.
    free.swap(0, width);
    let changed = encode_all_free_segs(&free);
    {
        let tx = conn.transaction().unwrap();
        sync_free_slots(
            &tx,
            &changed[..2],
            free.len() as u32,
            free.len() as u32,
            slot_count,
            &counts,
        )
        .unwrap();
        tx.commit().unwrap();
    }
    assert_eq!(projection(&conn), expected_projection(&free));

    // Try to insert an ID from untouched segment 0 after removing
    // segment 1 and the trailing segment. A constraint error rolls the
    // two preceding deletes back as part of the same transaction.
    let prior = projection(&conn);
    let old_len = free.len() as u32;
    let from_tail = *free.last().unwrap();
    free.truncate(width + 1);
    free[width] = free[0];
    let changed = encode_all_free_segs(&free);
    assert!(old_len > free.len() as u32);
    {
        let tx = conn.transaction().unwrap();
        assert!(sync_free_slots(
            &tx,
            &changed[1..],
            old_len,
            free.len() as u32,
            slot_count,
            &counts,
        )
        .is_err());
    }
    assert_eq!(projection(&conn), prior);

    // Replace the same partial segment with an ID from the dropped
    // tail. Unchanged segment 0 is still present and the old segment 2
    // no longer contains any projection rows.
    free[width] = from_tail;
    let changed = encode_all_free_segs(&free);
    {
        let tx = conn.transaction().unwrap();
        sync_free_slots(
            &tx,
            &changed[1..],
            old_len,
            free.len() as u32,
            slot_count,
            &counts,
        )
        .unwrap();
        tx.commit().unwrap();
    }
    assert_eq!(projection(&conn), expected_projection(&free));
}

#[test]
fn sqlite_exact_free_segment_read_bounds_payload_without_manifest_query() {
    for format in [
        crate::IndexedFormat::Collection,
        crate::IndexedFormat::AllocatorCollection,
    ] {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE free_segs (seg INTEGER PRIMARY KEY, bytes BLOB NOT NULL);
             INSERT INTO free_segs VALUES (0, x'00000007'), (1, zeroblob(1048576));",
        )
        .unwrap();
        // No meta table exists. The caller's already-validated geometry
        // suffices for selecting and bounding a segment.
        let store = SqliteHeapStore::indexed_store(conn, [7; 32], format, None);
        store.start_trial_read_trace();
        assert_eq!(store.read_free_seg_exact(0, 4).unwrap(), [0, 0, 0, 7]);
        assert_eq!(
            store.read_free_seg_exact(1, 4),
            Err(StoreError::RowLength {
                kind: "free segment",
                index: 1,
                expected: 4,
                found: 1_048_576,
            })
        );
        assert_eq!(
            store.read_free_seg_exact(2, 4),
            Err(StoreError::MissingRow("free segment", 2))
        );
        let counts = store.trial_read_counts();
        assert_eq!(counts.free_segments_read, 1);
        assert_eq!(counts.free_segment_bytes_read, 4);
        assert_eq!(
            store.take_trial_read_trace(),
            [TrialReadAccess::FreeSegment {
                segment: 0,
                bytes: 4,
            }]
        );
    }
}

#[test]
fn sqlite_selective_free_segment_preserves_order_and_checks_membership() {
    let conn = Connection::open_in_memory().unwrap();
    create_projection_layout(&conn).unwrap();
    conn.execute_batch(
        "CREATE TABLE free_segs (seg INTEGER PRIMARY KEY, bytes BLOB NOT NULL);
         INSERT INTO free_segs VALUES (0, x'0000000900000004'), (1, x'00000006');
         INSERT INTO trial_free_slot VALUES (4, 0), (9, 0), (6, 1);",
    )
    .unwrap();
    let store = SqliteHeapStore::indexed_store(
        conn,
        [7; 32],
        crate::IndexedFormat::AllocatorCollection,
        None,
    );
    store.trial_slot_count.set(12);
    assert_eq!(store.read_verified_free_segment(0, 2).unwrap(), [9, 4]);
    assert!(store.committed_slot_is_free(6).unwrap());
    assert!(!store.committed_slot_is_free(3).unwrap());
    let reads = store.trial_read_counts();
    assert_eq!(reads.free_segments_read, 1);
    assert_eq!(reads.free_segment_bytes_read, 8);
    assert_eq!(reads.free_membership_probes, 2);
    assert_eq!(reads.free_segment_memberships_read, 2);
    assert_eq!(reads.full_scan_steps, 0);
    for ids in [[9_u32, 9], [9, 6], [0, 4], [12, 4]] {
        let bytes = ironhorse_snapshot::store::encode_free_seg(&ids);
        store
            .conn
            .execute("UPDATE free_segs SET bytes = ?1 WHERE seg = 0", [bytes])
            .unwrap();
        assert_eq!(store.read_verified_free_segment(0, 2), Err(bad_row()));
    }
    store
        .conn
        .execute("INSERT INTO trial_free_slot VALUES (8, 1)", [])
        .unwrap();
    assert_eq!(store.read_verified_free_segment(1, 1), Err(bad_row()));
    store
        .conn
        .execute("DELETE FROM trial_free_slot WHERE seg = 1", [])
        .unwrap();
    assert_eq!(store.read_verified_free_segment(1, 1), Err(bad_row()));
}

#[test]
fn sqlite_free_inventory_audit_rejects_membership_outside_segment_geometry() {
    let conn = Connection::open_in_memory().unwrap();
    create_projection_layout(&conn).unwrap();
    conn.execute_batch(
        "CREATE TABLE free_segs (seg INTEGER PRIMARY KEY, bytes BLOB NOT NULL);
         INSERT INTO free_segs VALUES (0, x'0000000900000004');
         INSERT INTO trial_free_slot VALUES (4, 0), (9, 0);",
    )
    .unwrap();
    let store = SqliteHeapStore::indexed_store(
        conn,
        [7; 32],
        crate::IndexedFormat::AllocatorCollection,
        None,
    );
    store.trial_slot_count.set(12);
    audit_free_inventory(&store, 12, 2).unwrap();
    store
        .conn
        .execute("INSERT INTO trial_free_slot VALUES (8, 1)", [])
        .unwrap();
    assert_eq!(store.read_verified_free_segment(0, 2).unwrap(), [9, 4]);
    assert_eq!(audit_free_inventory(&store, 12, 2), Err(bad_row()));
}
