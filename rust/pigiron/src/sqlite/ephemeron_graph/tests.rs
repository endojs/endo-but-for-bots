use super::*;
use rusqlite::Params;

const SNAPSHOT: SnapshotId = SnapshotId([42; 32]);
const ZERO: NodeId = NodeId([0; 32]);
const HIGH: NodeId = NodeId([0x80; 32]);
const LAST: NodeId = NodeId([0xff; 32]);

fn conditional(id: NodeId, owner: NodeId, key: NodeId) -> Ephemeron {
    Ephemeron {
        id: EphemeronId(id.0),
        owner,
        key,
        value: LAST,
    }
}

#[test]
fn seeks_use_full_unsigned_keys_and_stay_in_scope() {
    let mut builder = GraphBuilder::new(SNAPSHOT).unwrap();
    for node in [LAST, ZERO, HIGH, ZERO] {
        builder.add_root(node).unwrap();
        builder.add_strong(HIGH, node).unwrap();
    }
    builder.add_strong(LAST, HIGH).unwrap();

    let first = conditional(ZERO, HIGH, LAST);
    let identical_guards = conditional(HIGH, HIGH, HIGH);
    let last = conditional(LAST, HIGH, LAST);
    for row in [last, identical_guards, first, first] {
        builder.add_ephemeron(row).unwrap();
    }

    let mut source = builder.freeze().unwrap();
    assert_eq!(source.snapshot(), SNAPSHOT);
    assert_eq!(source.next_root(None).unwrap(), Some(ZERO));
    assert_eq!(source.next_root(Some(ZERO)).unwrap(), Some(HIGH));
    assert_eq!(source.next_root(Some(HIGH)).unwrap(), Some(LAST));
    assert_eq!(source.next_root(Some(LAST)).unwrap(), None);
    assert_eq!(source.next_edge(HIGH, None).unwrap(), Some(ZERO));
    assert_eq!(source.next_edge(HIGH, Some(ZERO)).unwrap(), Some(HIGH));
    assert_eq!(source.next_edge(HIGH, Some(LAST)).unwrap(), None);
    assert_eq!(source.next_edge(LAST, Some(HIGH)).unwrap(), None);
    assert_eq!(source.next_edge(ZERO, None).unwrap(), None);
    assert_eq!(source.next_ephemeron(HIGH, None).unwrap(), Some(first));
    assert_eq!(source.next_ephemeron(LAST, None).unwrap(), Some(first));
    assert_eq!(
        source.next_ephemeron(HIGH, Some(first.id)).unwrap(),
        Some(identical_guards)
    );
    assert_eq!(
        source.next_ephemeron(LAST, Some(first.id)).unwrap(),
        Some(last)
    );
    assert_eq!(
        source
            .next_ephemeron(HIGH, Some(identical_guards.id))
            .unwrap(),
        Some(last)
    );
    assert_eq!(source.next_ephemeron(HIGH, Some(last.id)).unwrap(), None);
    assert_eq!(source.next_ephemeron(ZERO, None).unwrap(), None);

    let incident_count: u32 = source
        .connection
        .query_row("SELECT count(*) FROM incidence", [], |row| row.get(0))
        .unwrap();
    assert_eq!(incident_count, 5);
    assert!(source.connection.execute("DELETE FROM roots", []).is_err());
}

#[test]
fn a_conflicting_duplicate_prevents_freezing() {
    let mut builder = GraphBuilder::new(SNAPSHOT).unwrap();
    let row = conditional(ZERO, HIGH, LAST);
    builder.add_ephemeron(row).unwrap();
    assert_eq!(
        builder
            .add_ephemeron(conditional(ZERO, LAST, HIGH))
            .unwrap_err()
            .kind,
        StoreErrorKind::Corrupt
    );
    assert!(matches!(builder.freeze(), Err(error) if error.kind == StoreErrorKind::Corrupt));
}

#[test]
fn an_error_inserting_the_second_guard_rolls_back_the_conditional_and_first_guard() {
    let mut builder = GraphBuilder::new(SNAPSHOT).unwrap();
    builder
        .connection
        .execute_batch(
            "CREATE TRIGGER fail_guard BEFORE INSERT ON incidence
             WHEN substr(NEW.guard, 1, 1) = x'ff'
             BEGIN SELECT RAISE(ABORT, 'fixture second guard failure'); END;",
        )
        .unwrap();
    let row = conditional(ZERO, HIGH, LAST);
    assert!(builder
        .add_ephemeron(row)
        .unwrap_err()
        .diagnostic
        .contains("second guard failure"));
    for table in ["conditionals", "incidence"] {
        let count: u32 = builder
            .connection
            .query_row(&format!("SELECT count(*) FROM {table}"), [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(count, 0);
    }
    builder
        .connection
        .execute_batch("DROP TRIGGER fail_guard")
        .unwrap();
    builder.add_ephemeron(row).unwrap();
    let mut source = builder.freeze().unwrap();
    assert_eq!(source.next_ephemeron(HIGH, None).unwrap(), Some(row));
    assert_eq!(source.next_ephemeron(LAST, None).unwrap(), Some(row));
}

#[test]
fn seek_plans_use_primary_key_ranges_and_exact_payload_lookup() {
    fn searches(conn: &Connection, query: &str, bindings: impl Params, expected: &[&str]) {
        let mut explain = conn
            .prepare(&format!("EXPLAIN QUERY PLAN {query}"))
            .unwrap();
        let steps = explain
            .query_map(bindings, |row| row.get::<_, String>(3))
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap();
        assert_eq!(
            steps
                .iter()
                .filter(|step| step.starts_with("SEARCH "))
                .count(),
            expected.len(),
            "{steps:?}"
        );
        for key in expected {
            assert!(steps.iter().any(|step| step.contains(key)), "{steps:?}");
        }
        assert!(
            steps
                .iter()
                .all(|step| !step.starts_with("SCAN ") && !step.contains("TEMP B-TREE")),
            "{steps:?}"
        );
    }

    let source = GraphBuilder::new(SNAPSHOT).unwrap().freeze().unwrap();
    let connection = &source.connection;
    searches(
        connection,
        NEXT_ROOT,
        [HIGH.0],
        &["roots USING PRIMARY KEY (node>?)"],
    );
    searches(
        connection,
        NEXT_EDGE,
        params![HIGH.0, LAST.0],
        &["edges USING PRIMARY KEY (source=? AND target>?)"],
    );
    searches(
        connection,
        NEXT_EPHEMERON,
        params![HIGH.0, LAST.0],
        &[
            "conditionals USING PRIMARY KEY (id=?)",
            "incidence USING PRIMARY KEY (guard=? AND id>?)",
        ],
    );
    searches(
        connection,
        NEXT_WEAK_LOCATOR,
        params![HIGH.0, weak_locator(2, 1, 1)],
        &["weak_locators USING PRIMARY KEY (target=? AND locator>?)"],
    );
}

#[test]
fn a_later_marked_key_activates_a_row_after_the_owner_range_was_visited() {
    use crate::store::ephemeron::Workspace;
    use pigiron_ephemeron_mark::{Progress, ADVANCING_BUDGET};

    let mut builder = GraphBuilder::new(SNAPSHOT).unwrap();
    let path = NodeId([1; 32]);
    let dead_owner = NodeId([2; 32]);
    builder.add_root(ZERO).unwrap();
    builder.add_root(path).unwrap();
    builder.add_strong(path, HIGH).unwrap();
    builder
        .add_ephemeron(conditional(ZERO, ZERO, HIGH))
        .unwrap();
    builder
        .add_ephemeron(Ephemeron {
            id: EphemeronId(HIGH.0),
            owner: dead_owner,
            key: ZERO,
            value: dead_owner,
        })
        .unwrap();

    let graph = builder.freeze().unwrap();
    let mut source = &graph;
    let mut marker = Workspace::new(SNAPSHOT);
    for _ in 0..32 {
        match marker
            .step(SNAPSHOT, &mut source, ADVANCING_BUDGET)
            .progress
            .unwrap()
        {
            Progress::More => {}
            Progress::Complete => {
                assert_eq!(marker.membership(SNAPSHOT, LAST).unwrap(), Some(true));
                assert_eq!(
                    marker.membership(SNAPSHOT, dead_owner).unwrap(),
                    Some(false)
                );
                return;
            }
            Progress::Deferred => panic!("advancing budget deferred"),
        }
    }
    panic!("marker did not complete");
}

#[test]
fn malformed_incidence_reports_corruption_instead_of_exhaustion_or_payload() {
    let mut builder = GraphBuilder::new(SNAPSHOT).unwrap();
    let valid = conditional(HIGH, HIGH, LAST);
    builder.add_ephemeron(valid).unwrap();

    builder
        .connection
        .pragma_update(None, "foreign_keys", false)
        .unwrap();
    for (guard, id) in [(LAST, ZERO), (ZERO, HIGH)] {
        builder
            .connection
            .execute(
                "INSERT INTO incidence (guard, id) VALUES (?1, ?2)",
                params![guard.0, id.0],
            )
            .unwrap();
    }

    let mut source = builder.freeze().unwrap();
    let missing = source.next_ephemeron(LAST, None).unwrap_err();
    assert_eq!(missing.kind, StoreErrorKind::Corrupt);
    assert_eq!(
        source
            .next_ephemeron(LAST, Some(EphemeronId(ZERO.0)))
            .unwrap(),
        Some(valid)
    );
    let wrong = source.next_ephemeron(ZERO, None).unwrap_err();
    assert_eq!(wrong.kind, StoreErrorKind::Corrupt);
    assert!(wrong.diagnostic.contains("wrong guard"), "{wrong}");
}

fn weak_locator(role: u8, owner: u64, cell: u64) -> [u8; 17] {
    let mut result = [0; 17];
    result[0] = role;
    result[1..9].copy_from_slice(&owner.to_be_bytes());
    result[9..].copy_from_slice(&cell.to_be_bytes());
    result
}

#[test]
fn weak_locators_seek_in_unsigned_role_owner_and_cell_order_within_one_target() {
    let expected = [
        weak_locator(0, 1, 0),
        weak_locator(0, 1 << 63, 0),
        weak_locator(0, u64::MAX, 0),
        weak_locator(1, 1, 0),
        weak_locator(2, 1, 255),
        weak_locator(2, 1, 256),
        weak_locator(2, 1, u64::MAX),
        weak_locator(3, 1, 1),
    ];
    let mut builder = GraphBuilder::new(SNAPSHOT).unwrap();
    for locator in expected.into_iter().rev() {
        builder.add_weak_locator(HIGH, locator).unwrap();
    }
    builder.add_weak_locator(ZERO, expected[0]).unwrap();
    builder
        .add_weak_locator(LAST, weak_locator(0, 2, 0))
        .unwrap();
    let source = builder.freeze().unwrap();

    let mut after = None;
    for locator in expected {
        assert_eq!(
            source.next_weak_locator(HIGH, after).unwrap(),
            Some(locator)
        );
        after = Some(locator);
    }
    assert_eq!(source.next_weak_locator(HIGH, after).unwrap(), None);
    assert_eq!(
        source.next_weak_locator(ZERO, None).unwrap(),
        Some(expected[0])
    );
    assert_eq!(
        source
            .next_weak_locator(HIGH, Some(weak_locator(2, 1, 1)))
            .unwrap(),
        Some(expected[4])
    );
    assert_eq!(
        source
            .next_weak_locator(HIGH, Some(weak_locator(2, 1, 0)))
            .unwrap_err()
            .kind,
        StoreErrorKind::Corrupt
    );
}

#[test]
fn weak_locator_duplicate_and_malformed_rows_poison_the_builder() {
    let well_formed = weak_locator(2, 1, 1);
    for (bad, reason) in [
        (well_formed, "duplicate weak target locator"),
        (weak_locator(4, 1, 0), "malformed weak target locator"),
        (weak_locator(0, 0, 0), "malformed weak target locator"),
        (weak_locator(1, 1, 1), "malformed weak target locator"),
        (weak_locator(2, 1, 0), "malformed weak target locator"),
    ] {
        let mut builder = GraphBuilder::new(SNAPSHOT).unwrap();
        builder.add_weak_locator(ZERO, well_formed).unwrap();
        let error = builder.add_weak_locator(ZERO, bad).unwrap_err();
        assert_eq!(error.kind, StoreErrorKind::Corrupt);
        assert!(error.diagnostic.contains(reason), "{error}");
        assert!(matches!(builder.freeze(), Err(e) if e == error));
    }

    let builder = GraphBuilder::new(SNAPSHOT).unwrap();
    for (target, locator) in [
        (&HIGH.0[..31], well_formed.as_slice()),
        (&HIGH.0[..], &well_formed[..16]),
    ] {
        assert!(builder
            .connection
            .execute(INSERT_WEAK_LOCATOR, params![target, locator])
            .is_err());
    }
}

#[test]
fn malformed_stored_weak_locator_cannot_be_reported_as_a_valid_successor() {
    let builder = GraphBuilder::new(SNAPSHOT).unwrap();
    builder
        .connection
        .pragma_update(None, "ignore_check_constraints", true)
        .unwrap();
    builder
        .connection
        .execute(INSERT_WEAK_LOCATOR, params![ZERO.0, weak_locator(0, 0, 0)])
        .unwrap();
    let graph = builder.freeze().unwrap();
    assert_eq!(
        graph.next_weak_locator(ZERO, None).unwrap_err().kind,
        StoreErrorKind::Corrupt
    );
}

#[test]
fn weak_locator_successor_work_does_not_scan_preceding_fanout() {
    use rusqlite::StatementStatus;

    let mut builder = GraphBuilder::new(SNAPSHOT).unwrap();
    for cell in 1..=4096 {
        for target in [ZERO, HIGH, LAST] {
            builder
                .add_weak_locator(target, weak_locator(2, 1, cell))
                .unwrap();
        }
    }
    let graph = builder.freeze().unwrap();
    let mut query = graph.connection.prepare_cached(NEXT_WEAK_LOCATOR).unwrap();
    let mut measured_seek = |cell| {
        query.reset_status(StatementStatus::VmStep);
        let found = query
            .query_row(params![HIGH.0, weak_locator(2, 1, cell)], |row| {
                row.get::<_, [u8; 17]>(0)
            })
            .optional()
            .unwrap();
        assert_eq!(query.get_status(StatementStatus::FullscanStep), 0);
        (found, query.get_status(StatementStatus::VmStep))
    };
    let (near, near_work) = measured_seek(1);
    let (far, far_work) = measured_seek(4095);
    let (miss, miss_work) = measured_seek(4096);
    assert_eq!(near, Some(weak_locator(2, 1, 2)));
    assert_eq!(far, Some(weak_locator(2, 1, 4096)));
    assert_eq!(miss, None);
    assert_eq!(far_work, near_work);
    assert!(miss_work <= far_work);
}
