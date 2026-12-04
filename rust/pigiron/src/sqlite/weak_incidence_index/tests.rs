use std::{
    fs,
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};

use rusqlite::{params, StatementStatus};

use super::*;
use crate::sqlite::SqliteStore;
use crate::store::{
    gc_queries::{PinProgress, SnapshotId},
    Head, NextHead, Publication, StoreGroup, WEAK_COLLECTIONS_FORMAT,
};

const FULL: Budget = Budget {
    record_operations: 100,
    logical_bytes: 1_000_000,
};

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        loop {
            let path = std::env::temp_dir().join(format!(
                "pigiron-guard-index-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed),
            ));
            match fs::create_dir(&path) {
                Ok(()) => return Self(path),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(error) => panic!("create scratch fixture: {error}"),
            }
        }
    }

    fn source(&self) -> (SqliteStore, Head) {
        let store = SqliteStore::open_weak_collections(self.0.join("source.sqlite")).unwrap();
        let mut group = store.begin(None).unwrap();
        group.enable_weak_collections_format().unwrap();
        assert!(matches!(
            group.commit(
                NextHead {
                    revision: "guard-index-fixture".into(),
                    format_version: WEAK_COLLECTIONS_FORMAT.into(),
                    consumer: vec![],
                },
                &[],
            ),
            Publication::Committed(_),
        ));
        let head = store.snapshot().unwrap().unwrap();
        (store, head)
    }
}

fn binding() -> Binding {
    Binding {
        source: SnapshotId([1; 32]),
        scratch: SnapshotId([2; 32]),
    }
}

fn node(id: u8) -> NodeId {
    NodeId([id; 32])
}

fn incidence(ordinal: u64, owner: u8, key: u8, target: u8) -> IncidenceRow {
    IncidenceRow {
        ordinal: Ordinal::from_u64(ordinal),
        owner: node(owner),
        key: node(key),
        target: node(target),
    }
}

#[test]
fn one_guard_seek_merges_owner_and_key_roles_in_strict_order() {
    let scratch = Scratch::new();
    let (store, head) = scratch.source();
    let source = SourcePin::new(&store, binding(), head);
    let mut index = GuardIndex::new(binding(), &source).unwrap();
    let same = incidence(256, 1, 1, 9);
    let as_owner = incidence(2, 1, 2, 9);
    let as_key = incidence(255, 3, 1, 9);
    let only_as_target = incidence(254, 3, 2, 1);
    let mut higher_bytes = [0; 32];
    higher_bytes[23] = 1;
    let higher = IncidenceRow {
        ordinal: Ordinal(higher_bytes),
        ..incidence(0, 1, 3, 9)
    };
    let latest = IncidenceRow {
        ordinal: Ordinal([0xff; 32]),
        ..incidence(0, 1, 4, 9)
    };

    for row in [same, only_as_target, latest, as_key, as_owner, higher] {
        index.stage(row).unwrap();
    }

    for (guard, after, expected) in [
        (node(1), None, Some(as_owner)),
        (node(1), Some(Ordinal::from_u64(1)), Some(as_owner)),
        (node(1), Some(as_owner.ordinal), Some(as_key)),
        (node(1), Some(only_as_target.ordinal), Some(as_key)),
        (node(1), Some(as_key.ordinal), Some(same)),
        (node(1), Some(same.ordinal), Some(higher)),
        (node(1), Some(Ordinal::from_u64(u64::MAX)), Some(higher)),
        (node(1), Some(higher.ordinal), Some(latest)),
        (node(1), Some(latest.ordinal), None),
        (node(2), None, Some(as_owner)),
        (node(2), Some(as_owner.ordinal), Some(only_as_target)),
        (node(2), Some(only_as_target.ordinal), None),
        (node(9), None, None),
    ] {
        assert_eq!(index.seek(guard, after).unwrap(), expected);
    }

    assert_eq!(
        index
            .connection
            .query_row("SELECT count(*) FROM incidence", [], |row| row
                .get::<_, u32>(0))
            .unwrap(),
        11,
        "five distinct guard pairs and one coincident pair"
    );
}

#[test]
fn failed_key_guard_insert_rolls_back_both_identity_and_owner_guard() {
    let scratch = Scratch::new();
    let (store, head) = scratch.source();
    let source = SourcePin::new(&store, binding(), head);
    let mut index = GuardIndex::new(binding(), &source).unwrap();
    let earlier = incidence(1, 4, 5, 9);
    let interrupted = incidence(2, 1, 2, 9);
    index.stage(earlier).unwrap();
    index
        .connection
        .execute_batch(
            "CREATE TEMP TRIGGER interrupt_key BEFORE INSERT ON main.incidence
             WHEN NEW.guard = NEW.weak_key
                AND EXISTS (
                    SELECT 1 FROM main.ephemeron WHERE ordinal = NEW.ordinal
                )
                AND EXISTS (
                    SELECT 1 FROM main.incidence
                    WHERE guard = NEW.owner AND ordinal = NEW.ordinal
                )
             BEGIN SELECT RAISE(FAIL, 'interrupt key guard insertion'); END",
        )
        .unwrap();

    assert!(index.stage(interrupted).is_err());
    for (table, count) in [("ephemeron", 1), ("incidence", 2)] {
        assert_eq!(
            index
                .connection
                .query_row(&format!("SELECT count(*) FROM {table}"), [], |row| {
                    row.get::<_, u32>(0)
                })
                .unwrap(),
            count,
            "{table}"
        );
    }
    assert!(index.connection.is_autocommit());
    assert_eq!(index.seek(earlier.owner, None).unwrap(), Some(earlier));
    assert_eq!(index.seek(interrupted.owner, None).unwrap(), None);
    assert_eq!(index.seek(interrupted.key, None).unwrap(), None);

    index
        .connection
        .execute_batch("DROP TRIGGER interrupt_key")
        .unwrap();
    index.stage(interrupted).unwrap();
    index.stage(interrupted).unwrap();
    assert_eq!(
        index.seek(interrupted.owner, None).unwrap(),
        Some(interrupted)
    );
    assert_eq!(
        index.seek(interrupted.key, None).unwrap(),
        Some(interrupted)
    );
    // Neither an existing ordinal nor another ordinal for the same
    // owner/key may replace a row already staged.
    for duplicate in [incidence(2, 2, 3, 9), incidence(3, 1, 2, 9)] {
        assert!(index.stage(duplicate).is_err());
    }
    assert_eq!(
        index.seek(interrupted.key, None).unwrap(),
        Some(interrupted)
    );
    assert_eq!(
        index
            .seek(interrupted.key, Some(interrupted.ordinal))
            .unwrap(),
        None
    );
}

#[test]
fn staged_rows_and_empty_ranges_are_excluded_until_sealed_on_the_same_live_pin() {
    let scratch = Scratch::new();
    let (store, head) = scratch.source();
    let mut source = SourcePin::new(&store, binding(), head.clone());
    let mut index = GuardIndex::new(binding(), &source).unwrap();
    let row = incidence(1, 1, 2, 3);
    index.stage(row).unwrap();

    let binding_work = Work {
        record_operations: 1,
        logical_bytes: BIND_BYTES,
    };
    assert_eq!(
        index.next_incidence(&source, binding(), row.key, None, FULL),
        (Err(IndexError::Stale), binding_work)
    );
    assert_eq!(
        source.establish_pin(binding(), FULL).0,
        Ok(PinProgress::Pinned)
    );
    for guard in [row.key, node(42)] {
        let mut meter = new_meter(FULL);
        assert_eq!(
            index.next_incidence_measured(&source, binding(), guard, None, &mut meter),
            Err(IndexError::Unsealed)
        );
        assert_eq!(meter.work.vm_steps, 0);
        assert_eq!(work(&meter), binding_work);
    }
    for budget in [
        Budget {
            record_operations: 0,
            ..SEEK_BUDGET
        },
        Budget {
            logical_bytes: 0,
            ..SEEK_BUDGET
        },
        Budget {
            record_operations: 1,
            ..SEEK_BUDGET
        },
        Budget {
            logical_bytes: SEEK_BUDGET.logical_bytes - 1,
            ..SEEK_BUDGET
        },
    ] {
        assert_eq!(
            index.next_incidence(&source, binding(), row.key, None, budget),
            (Ok(IncidenceProgress::Deferred), Work::default())
        );
    }

    // Only descendants can construct this stand-in. This fixture exercises
    // the read gate and does not claim that the source was exhaustively read.
    index.seal = Some(Seal);
    let (result, charged) = index.next_incidence(&source, binding(), row.key, None, SEEK_BUDGET);
    assert_eq!(result, Ok(IncidenceProgress::Ready(Some(row))));
    assert_eq!(charged.record_operations, SEEK_BUDGET.record_operations);
    assert_eq!(charged.logical_bytes, SEEK_BUDGET.logical_bytes);
    assert_eq!(
        index
            .next_incidence(&source, binding(), row.key, Some(row.ordinal), SEEK_BUDGET)
            .0,
        Ok(IncidenceProgress::Ready(None))
    );
    assert_eq!(index.stage(row), Err(IndexError::Stale));

    let mut other = SourcePin::new(&store, binding(), head);
    assert_eq!(
        other.establish_pin(binding(), FULL).0,
        Ok(PinProgress::Pinned)
    );
    assert_eq!(
        index.next_incidence(&other, binding(), row.key, None, FULL),
        (Err(IndexError::Stale), binding_work)
    );
    let wrong_binding = Binding {
        scratch: SnapshotId([33; 32]),
        ..binding()
    };
    assert_eq!(
        index.next_incidence(&source, wrong_binding, row.key, None, FULL),
        (Err(IndexError::Stale), binding_work)
    );
    source.release();
    assert_eq!(
        index.next_incidence(&source, binding(), row.key, None, FULL),
        (Err(IndexError::Stale), binding_work)
    );
}

const VM_STEP_CEILING: u64 = 256;
const SELECTED: u64 = 1_100_000;

fn seed_guard_index(index: &mut GuardIndex, unrelated: u64, row: IncidenceRow) {
    let tx = index.connection.transaction().unwrap();
    // Each unrelated ephemeron has the same owner and its own weak key.
    // Use fixed-width ordinal and node encodings so blob order is numeric.
    assert_eq!(
        tx.execute(
            "WITH RECURSIVE ids(n) AS (
                 VALUES (1) UNION ALL SELECT n + 1 FROM ids WHERE n < ?1
             )
             INSERT INTO ephemeron (ordinal, owner, weak_key, target)
             SELECT unhex(printf('%064x', n)), ?2,
                    unhex(printf('%064x', n)), ?3
             FROM ids",
            params![unrelated, row.owner.0.as_slice(), row.target.0.as_slice()],
        )
        .unwrap(),
        unrelated as usize
    );
    for role in ["owner", "weak_key"] {
        assert_eq!(
            tx.execute(
                &format!(
                    "INSERT INTO incidence (guard, ordinal, owner, weak_key, target)
                     SELECT {role}, ordinal, owner, weak_key, target FROM ephemeron"
                ),
                [],
            )
            .unwrap(),
            unrelated as usize
        );
    }
    tx.commit().unwrap();
    index.stage(row).unwrap();
}

// Bulk SQL populates unrelated rows with the production schema and stages the
// selected row via the production insert. This observes the private scratch
// lookup's VM work. It does not qualify source, seal, pager, or cold I/O costs.
#[test]
fn reverse_guard_lookup_skips_a_million_unrelated_ephemerons() {
    let row = incidence(SELECTED, 1, 2, 3);
    let measure = |unrelated| {
        let scratch = Scratch::new();
        let (store, head) = scratch.source();
        let mut source = SourcePin::new(&store, binding(), head);
        assert_eq!(
            source.establish_pin(binding(), FULL).0,
            Ok(PinProgress::Pinned)
        );
        let connection = Connection::open(scratch.0.join("incidences.sqlite")).unwrap();
        let mut index = GuardIndex::with_connection(binding(), &source, connection).unwrap();
        seed_guard_index(&mut index, unrelated, row);
        // Stand in for a future builder's certificate in this SQL fixture.
        index.seal = Some(Seal);

        let by_key = |after, expected| {
            let mut meter = new_meter(SEEK_BUDGET);
            let found = index
                .next_incidence_measured(&source, binding(), row.key, after, &mut meter)
                .unwrap();
            assert_eq!(found, IncidenceProgress::Ready(expected));
            let work = meter.work;
            assert_eq!(work.record_operations, SEEK_BUDGET.record_operations);
            assert_eq!(work.logical_bytes, SEEK_BUDGET.logical_bytes);
            assert_eq!(work.fullscan_steps, 0);
            assert_eq!(work.sorts, 0);
            assert_eq!(work.autoindex_rows, 0);
            assert!((1..=VM_STEP_CEILING).contains(&work.vm_steps), "{work:?}");
            work.vm_steps
        };
        let steps = [
            by_key(None, Some(row)),
            by_key(Some(Ordinal::from_u64(SELECTED - 1)), Some(row)),
            by_key(Some(row.ordinal), None),
        ];

        // An owner-range lookup with a residual key filter enters the owner
        // index but must advance through every earlier row before the hit.
        let mut control = index
            .connection
            .prepare(
                "SELECT weak_key FROM incidence WHERE guard = ?1 AND +weak_key = ?2
                 ORDER BY ordinal LIMIT 1",
            )
            .unwrap();
        assert_eq!(
            control
                .query_row(
                    params![row.owner.0.as_slice(), row.key.0.as_slice()],
                    |found| { found.get::<_, Vec<u8>>(0) }
                )
                .unwrap(),
            row.key.0
        );
        assert_eq!(control.get_status(StatementStatus::FullscanStep), 0);
        let control_steps = control.get_status(StatementStatus::VmStep);
        assert!(control_steps as u64 > VM_STEP_CEILING);
        assert!(control_steps as u64 >= unrelated, "{control_steps}");
        eprintln!("guard seek with {unrelated} unrelated rows: {steps:?}, owner-range filter: {control_steps}");
        steps
    };
    assert_eq!(measure(1_024), measure(1_000_000));
}
