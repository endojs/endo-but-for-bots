use super::{apply_collection, collection, create, next, next_owner, remove};
use crate::{
    sqlite::layout_tests::Fixture,
    store::{
        finalization_eligibility::{
            collection_key,
            records::{owner_record, vat_record},
            Cell, Order, OwnerRange,
        },
        problem, Change, PointKey, StoreError, StoreErrorKind,
    },
};
use rusqlite::Connection;
use std::{num::NonZeroU64, path::Path};

fn nz(value: u64) -> NonZeroU64 {
    NonZeroU64::new(value).unwrap()
}

fn cell(clearing: u64, ordinal: u64, owner: u64) -> Cell {
    Cell {
        owner: nz(owner),
        order: Order {
            clearing_input: nz(clearing),
            ordinal: nz(ordinal),
        },
    }
}

fn edits(clearing: u64, put: &[Cell], delete: &[Cell]) -> Vec<Change> {
    let mut changes = vec![Change::Put(
        collection_key(),
        clearing.to_be_bytes().to_vec(),
    )];
    for &cell in put {
        for (key, body) in [vat_record(cell), owner_record(cell)] {
            changes.push(Change::Put(key, body));
        }
    }
    for &cell in delete {
        for (key, _) in [vat_record(cell), owner_record(cell)] {
            changes.push(Change::Delete(key));
        }
    }
    changes.sort_by(|a, b| point(a).cmp(point(b)));
    changes
}

fn point(change: &Change) -> &PointKey {
    match change {
        Change::Put(key, _) | Change::Delete(key) => key,
    }
}

fn open(path: &Path) -> Connection {
    Connection::open(path).unwrap()
}

fn install(db: &Connection, changes: Vec<Change>) {
    apply_collection(db, changes.into_iter().map(Ok)).unwrap();
}

fn committed(path: &Path, initial: &[Cell]) -> Connection {
    let mut db = open(path);
    let tx = db.transaction().unwrap();
    create(&tx).unwrap();
    assert_eq!(collection(&tx).unwrap(), None);
    assert_eq!(next(&tx, None).unwrap(), None);
    install(&tx, edits(1, initial, &[]));
    tx.commit().unwrap();
    db
}

fn assert_state(db: &Connection, clearing: u64, expected: &[Cell]) {
    assert_eq!(collection(db).unwrap(), Some(nz(clearing)));
    let mut after = None;
    for cell in expected {
        assert_eq!(next(db, after).unwrap(), Some(*cell));
        after = Some(cell.order);
    }
    assert_eq!(next(db, after).unwrap(), None);
}

fn range(owner: NonZeroU64, after: Option<Order>, through: Order) -> OwnerRange {
    OwnerRange {
        owner,
        after,
        through,
    }
}

fn corrupt<T: std::fmt::Debug>(result: Result<T, StoreError>) {
    assert_eq!(result.unwrap_err().kind, StoreErrorKind::Corrupt);
}

#[test]
fn disk_reopen_preserves_unsigned_order_and_exact_owner_successors() {
    let fixture = Fixture::new();
    let path = fixture.database();
    let max = u64::MAX;
    let last_signed = i64::MAX as u64;
    let a = cell(1, 1, max);
    let b = cell(1, last_signed, 1);
    let c = cell(1, last_signed + 1, max);
    let d = cell(1, max, max);
    let e = cell(2, 255, max);
    let f = cell(2, 256, 1);

    let mut db = committed(&path, &[d, b, a, c]);
    let tx = db.transaction().unwrap();
    install(&tx, edits(2, &[f, e], &[]));
    tx.commit().unwrap();
    drop(db);
    let mut db = open(&path);
    assert_state(&db, 2, &[a, b, c, d, e, f]);

    let upper = Order::end_of(NonZeroU64::MAX);
    assert_eq!(
        next_owner(&db, range(a.owner, None, b.order)).unwrap(),
        Some(a)
    );
    assert_eq!(
        next_owner(&db, range(a.owner, Some(a.order), b.order)).unwrap(),
        None
    );
    assert_eq!(
        next_owner(&db, range(a.owner, Some(a.order), c.order)).unwrap(),
        Some(c)
    );
    assert_eq!(
        next_owner(&db, range(a.owner, Some(c.order), c.order)).unwrap(),
        None
    );
    assert_eq!(
        next_owner(&db, range(a.owner, Some(d.order), c.order)).unwrap(),
        None
    );

    let tx = db.transaction().unwrap();
    // A well-shaped but crossed locator cannot remove an existing ordinal.
    corrupt(remove(
        &tx,
        Cell {
            owner: b.owner,
            ..a
        },
    ));
    corrupt(remove(
        &tx,
        Cell {
            order: Order {
                clearing_input: nz(2),
                ..a.order
            },
            ..a
        },
    ));
    assert_state(&tx, 2, &[a, b, c, d, e, f]);
    remove(&tx, a).unwrap();
    corrupt(remove(&tx, a));
    assert_eq!(next(&tx, Some(a.order)).unwrap(), Some(b));
    assert_eq!(
        next_owner(&tx, range(a.owner, Some(a.order), upper)).unwrap(),
        Some(c)
    );
    remove(&tx, d).unwrap();
    assert_eq!(
        next_owner(&tx, range(a.owner, Some(d.order), upper)).unwrap(),
        Some(e)
    );
    tx.commit().unwrap();
    drop(db);

    let db = open(&path);
    assert_state(&db, 2, &[b, c, e, f]);
    assert_eq!(
        next_owner(&db, range(a.owner, Some(d.order), upper)).unwrap(),
        Some(e)
    );
    assert_eq!(
        next_owner(&db, range(a.owner, Some(e.order), upper)).unwrap(),
        None
    );
}

#[test]
fn a_failed_collection_preserves_earlier_work_and_outer_rollback_discards_it() {
    let fixture = Fixture::new();
    let path = fixture.database();
    let prior = cell(1, 1, 1);
    let retained = cell(1, 2, 2);
    let second = cell(2, 3, 3);
    let third = cell(3, 4, 1);
    let mut db = committed(&path, &[prior, retained]);

    let tx = db.transaction().unwrap();
    install(&tx, edits(2, &[second], &[prior]));
    let error = problem(StoreErrorKind::Storage, "late eligibility input failure");
    let late = edits(3, &[third], &[retained])
        .into_iter()
        .map(Ok)
        .chain([Err(error.clone())]);
    assert_eq!(apply_collection(&tx, late).unwrap_err(), error);
    assert_state(&tx, 2, &[retained, second]);
    install(&tx, edits(3, &[third], &[retained]));
    assert_state(&tx, 3, &[second, third]);
    remove(&tx, second).unwrap();
    assert_state(&tx, 3, &[third]);
    tx.rollback().unwrap();
    drop(db);

    let db = open(&path);
    assert_state(&db, 1, &[prior, retained]);
}

#[test]
fn malformed_collection_streams_leave_the_transaction_usable() {
    let fixture = Fixture::new();
    let path = fixture.database();
    let prior = cell(1, 1, 1);
    let inserted = cell(2, 2, 2);
    let mut db = committed(&path, &[prior]);
    let current = edits(2, &[inserted], &[prior]);

    let mut missing = current.clone();
    missing.retain(|change| point(change) != &owner_record(inserted).0);
    let mut crossed = current.clone();
    let (key, marker) = owner_record(Cell {
        owner: nz(7),
        ..inserted
    });
    crossed.retain(|change| point(change) != &owner_record(inserted).0);
    crossed.push(Change::Put(key, marker));
    crossed.sort_by(|a, b| point(a).cmp(point(b)));
    let mut out_of_order = current.clone();
    out_of_order.swap(0, 1);
    let mut duplicate = current.clone();
    duplicate.insert(1, duplicate[0].clone());
    let mut bad_marker = current.clone();
    let key = owner_record(inserted).0;
    let Change::Put(_, bytes) = bad_marker
        .iter_mut()
        .find(|change| point(change) == &key)
        .unwrap()
    else {
        panic!("missing owner put");
    };
    *bytes = vec![0];
    let mut missing_ordinal = current.clone();
    missing_ordinal.retain(|change| point(change) != &collection_key());

    let tx = db.transaction().unwrap();
    for malformed in [
        missing,
        crossed,
        out_of_order,
        duplicate,
        bad_marker,
        missing_ordinal,
        edits(3, &[cell(3, 2, 2)], &[prior]),
        edits(2, &[cell(1, 2, 2)], &[]),
        edits(2, &[cell(2, 1, 3)], &[prior]),
        edits(2, &[cell(2, 1, 3)], &[]),
        edits(2, &[], &[cell(1, 1, 3)]),
    ] {
        corrupt(apply_collection(&tx, malformed.into_iter().map(Ok)));
        assert_state(&tx, 1, &[prior]);
    }
    install(&tx, current);
    assert_state(&tx, 2, &[inserted]);
    tx.commit().unwrap();
}

#[test]
fn outside_transaction_cannot_change_history() {
    let fixture = Fixture::new();
    let path = fixture.database();
    let prior = cell(1, 5, 8);
    let db = committed(&path, &[prior]);
    assert!(apply_collection(&db, edits(2, &[], &[prior]).into_iter().map(Ok)).is_err());
    assert!(remove(&db, prior).is_err());
    assert_state(&db, 1, &[prior]);
}

#[test]
fn maximum_collection_is_issued_once_and_exhaustion_does_not_read_the_edit_stream() {
    let fixture = Fixture::new();
    let path = fixture.database();
    let mut db = open(&path);
    let tx = db.transaction().unwrap();
    create(&tx).unwrap();
    tx.execute(
        "INSERT INTO pigiron_gc_clock (singleton, last) VALUES (1, ?1)",
        [&(u64::MAX - 1).to_be_bytes()[..]],
    )
    .unwrap();
    let last = cell(u64::MAX, u64::MAX, u64::MAX);
    install(&tx, edits(u64::MAX, &[last], &[]));
    assert_state(&tx, u64::MAX, &[last]);
    let untouched = std::iter::from_fn(|| -> Option<Result<Change, StoreError>> {
        panic!("an exhausted collection must not read its edit stream")
    });
    assert!(apply_collection(&tx, untouched).is_err());
    assert_state(&tx, u64::MAX, &[last]);
    tx.commit().unwrap();
    drop(db);

    let db = open(&path);
    assert_state(&db, u64::MAX, &[last]);
    let ceiling = Order::end_of(NonZeroU64::MAX);
    assert_eq!(
        next_owner(&db, range(last.owner, None, ceiling)).unwrap(),
        Some(last)
    );
    assert_eq!(
        next_owner(&db, range(last.owner, Some(last.order), ceiling)).unwrap(),
        None
    );
}
#[test]
fn provisioning_collision_preserves_prior_writes_and_allows_retry() {
    let mut db = Connection::open_in_memory().unwrap();
    let tx = db.transaction().unwrap();
    tx.execute_batch(
        "CREATE TABLE prior (value INTEGER);
         INSERT INTO prior VALUES (42);
         CREATE TABLE pigiron_gc_pending (placeholder BLOB);",
    )
    .unwrap();

    assert!(create(&tx).is_err());
    let value: i64 = tx
        .query_row("SELECT value FROM prior", [], |row| row.get(0))
        .unwrap();
    assert_eq!(value, 42);
    let clock_exists: bool = tx
        .query_row(
            "SELECT EXISTS (SELECT 1 FROM sqlite_schema WHERE name = 'pigiron_gc_clock')",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert!(!clock_exists);

    tx.execute_batch("DROP TABLE pigiron_gc_pending").unwrap();
    create(&tx).unwrap();
    assert_eq!(collection(&tx).unwrap(), None);
    install(&tx, edits(1, &[], &[]));
    tx.commit().unwrap();
    assert_eq!(collection(&db).unwrap(), Some(nz(1)));
}

// CLEANUP69-TUPLE-1
#[test]
fn schema_check_requires_the_canonical_tables_and_owner_index() {
    for (kind, name, _) in super::SCHEMA {
        let mut db = Connection::open_in_memory().unwrap();
        let tx = db.transaction().unwrap();
        create(&tx).unwrap();
        super::check_schema(&tx).unwrap();
        tx.execute_batch(&format!("DROP {kind} {name}")).unwrap();
        let error = super::check_schema(&tx).unwrap_err();
        assert_eq!(error.kind, StoreErrorKind::Corrupt);
        assert!(error.to_string().contains(name));
    }

    for (name, replacement) in [
        (
            "pigiron_gc_pending_by_owner",
            "DROP INDEX pigiron_gc_pending_by_owner;
             CREATE INDEX pigiron_gc_pending_by_owner ON pigiron_gc_pending (ordering, owner);",
        ),
        (
            "pigiron_gc_clock",
            "DROP TABLE pigiron_gc_clock;
             CREATE TABLE pigiron_gc_clock (singleton INTEGER PRIMARY KEY, last BLOB NOT NULL)
             STRICT, WITHOUT ROWID;",
        ),
    ] {
        let mut db = Connection::open_in_memory().unwrap();
        let tx = db.transaction().unwrap();
        create(&tx).unwrap();
        tx.execute_batch(replacement).unwrap();
        let error = super::check_schema(&tx).unwrap_err();
        assert_eq!(error.kind, StoreErrorKind::Corrupt);
        assert!(error.to_string().contains(name));
    }
}

// CLEANUP69-HISTORY-1
#[test]
fn schema_check_requires_a_clean_delta_and_clock_covering_the_highest_order() {
    let mut db = Connection::open_in_memory().unwrap();
    let tx = db.transaction().unwrap();
    create(&tx).unwrap();
    let first = cell(1, u64::MAX, 1);
    let last = cell(2, 1, 1);
    install(&tx, edits(1, &[first], &[]));
    install(&tx, edits(2, &[last], &[]));
    super::check_schema(&tx).unwrap();

    tx.execute(
        "INSERT INTO pigiron_gc_delta VALUES (?1, ?2, ?3, 0)",
        rusqlite::params![
            first.order.ordinal.get().to_be_bytes(),
            first.order.encode(),
            first.owner.get().to_be_bytes()
        ],
    )
    .unwrap();
    let error = super::check_schema(&tx).unwrap_err();
    assert_eq!(error.kind, StoreErrorKind::Corrupt);
    assert!(error.to_string().contains("delta is not empty"));

    tx.execute("DELETE FROM pigiron_gc_delta", []).unwrap();
    tx.execute(
        "UPDATE pigiron_gc_clock SET last = ?1",
        [1u64.to_be_bytes()],
    )
    .unwrap();
    let error = super::check_schema(&tx).unwrap_err();
    assert_eq!(error.kind, StoreErrorKind::Corrupt);
    assert!(error.to_string().contains("exceeds the history clock"));

    tx.execute("DELETE FROM pigiron_gc_clock", []).unwrap();
    let error = super::check_schema(&tx).unwrap_err();
    assert_eq!(error.kind, StoreErrorKind::Corrupt);
    assert!(error.to_string().contains("without a history clock"));
}

#[test]
fn highest_pending_uses_a_bounded_reverse_primary_key_read() {
    let mut db = Connection::open_in_memory().unwrap();
    let tx = db.transaction().unwrap();
    create(&tx).unwrap();

    let plan = tx
        .query_row(
            &format!("EXPLAIN QUERY PLAN {}", super::LAST_PENDING),
            [],
            |row| row.get::<_, String>(3),
        )
        .unwrap();
    assert!(plan.starts_with("SCAN pigiron_gc_pending"), "{plan}");
    assert!(!plan.contains("INDEX"), "{plan}");

    // EXPLAIN QUERY PLAN calls a LIMIT 1 reverse seek a scan. Check that the
    // VM goes directly to the end of the tree and exits before stepping back.
    let mut query = tx
        .prepare(&format!("EXPLAIN {}", super::LAST_PENDING))
        .unwrap();
    let opcodes = query
        .query_map([], |row| row.get::<_, String>(1))
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    let at = |opcode| opcodes.iter().position(|value| value == opcode).unwrap();
    assert!(at("Last") < at("ResultRow"), "{opcodes:?}");
    assert!(at("ResultRow") < at("DecrJumpZero"), "{opcodes:?}");
    assert!(at("DecrJumpZero") < at("Prev"), "{opcodes:?}");
}
