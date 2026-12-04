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
