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
