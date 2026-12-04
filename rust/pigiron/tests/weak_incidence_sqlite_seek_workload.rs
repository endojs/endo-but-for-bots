//! Run the layout-4 weak GC source query in fresh SQLite processes.
#![forbid(unsafe_code)]
#![cfg(all(
    feature = "native-sqlite",
    feature = "conformance-cli",
    not(target_arch = "wasm32")
))]

use std::{collections::BTreeMap, env, path::Path, process::Command};

use pigiron::{
    sqlite::{
        weak_incidence_pin::{
            Binding, Budget, PinProgress, SnapshotId, SourcePin, WeakPointProgress, WeakPrefix,
        },
        InventoryWork, SqliteStore,
    },
    store::{NextHead, Publication, StoreGroup, WEAK_COLLECTIONS_FORMAT},
};
use rusqlite::{params, Connection, OpenFlags, StatementStatus};

#[allow(dead_code)]
#[path = "support/cold.rs"]
mod cold;

const BINDING: Binding = Binding {
    source: SnapshotId([1; 32]),
    scratch: SnapshotId([2; 32]),
};
const SETUP: Budget = Budget {
    record_operations: 64,
    logical_bytes: 1_048_576,
};
const SEEK: Budget = Budget {
    record_operations: 2,
    logical_bytes: 74,
};
const VM_STEP_CEILING: u64 = 256;
const SELECTED: u64 = 1_100_000;
const PAYLOAD: [u8; 9] = [6, 0, 0, 0, 0, 0, 0, 0, 2];

fn address(prefix: u8, object: u64) -> Vec<u8> {
    [
        &[prefix][..],
        &1_u64.to_be_bytes(),
        &[6],
        &object.to_be_bytes(),
    ]
    .concat()
}

// This is a storage-query fixture. Publication installs a valid checkpoint
// head; bulk SQL creates canonical keys and matching pair frames in the real
// tables with the normal partition constraints enabled. The measured path uses
// the production SourcePin. This fixture does not run guest object creation.
fn seed(path: &Path, unrelated: u64) {
    let store = SqliteStore::open_weak_collections(path).unwrap();
    let mut group = store.begin(None).unwrap();
    group.enable_weak_collections_format().unwrap();
    assert!(matches!(
        group.commit(
            NextHead {
                revision: "seek-workload".into(),
                format_version: WEAK_COLLECTIONS_FORMAT.into(),
                consumer: vec![],
            },
            &[]
        ),
        Publication::Committed(_)
    ));

    let mut db = Connection::open(path).unwrap();
    let transaction = db.transaction().unwrap();
    // Use the same key and Value for the selected point at both scales.
    transaction
        .execute(
            "INSERT INTO pigiron_weak_membership VALUES (1, ?1, X'00000009')",
            [address(0x1c, SELECTED)],
        )
        .unwrap();
    transaction
        .execute(
            "INSERT INTO pigiron_weak_value VALUES (1, ?1, ?2)",
            params![address(0x1d, SELECTED), PAYLOAD.as_slice()],
        )
        .unwrap();
    let seed_membership = "WITH RECURSIVE fixture(id) AS (
                SELECT 3 UNION ALL SELECT id + 1 FROM fixture WHERE id < ?1
            )
            INSERT INTO pigiron_weak_membership
            SELECT 1, unhex('1c000000000000000106' || printf('%016x', id)),
                   X'00000001' FROM fixture";
    assert_eq!(
        transaction
            .execute(seed_membership, [unrelated + 2])
            .unwrap(),
        unrelated as usize
    );
    assert_eq!(
        transaction
            .execute(
                "INSERT INTO pigiron_weak_value
             SELECT space, CAST(X'1D' || substr(key, 2) AS BLOB), X'00'
             FROM pigiron_weak_membership WHERE space = 1 AND key < ?1",
                [address(0x1c, SELECTED)],
            )
            .unwrap(),
        unrelated as usize
    );
    transaction.commit().unwrap();
    db.execute_batch("PRAGMA wal_checkpoint(TRUNCATE)").unwrap();
}

fn measure(path: &Path, hit: bool) -> InventoryWork {
    let db = SqliteStore::open_weak_collections(path).unwrap();
    let head = db.snapshot().unwrap().unwrap();
    let mut pin = SourcePin::new(&db, BINDING, head);
    assert_eq!(pin.establish_pin(BINDING, SETUP).0, Ok(PinProgress::Pinned));
    let after = address(0x1c, if hit { SELECTED - 1 } else { SELECTED });
    println!("gc-seek-begin");
    let (progress, work) =
        pin.next_weak_point_measured(BINDING, WeakPrefix::MapMembership, Some(&after), SEEK);
    println!("gc-seek-end");
    if hit {
        let WeakPointProgress::Point(point) = progress.unwrap() else {
            panic!("expected late weak point");
        };
        assert_eq!(point.key, address(0x1c, SELECTED));
        assert_eq!(point.map_value.as_deref(), Some(PAYLOAD.as_slice()));
        assert_eq!(work.record_operations, 2);
        assert_eq!(
            work.logical_bytes,
            16 + 18 + 4 + 9 + 18 + PAYLOAD.len() as u64
        );
    } else {
        assert_eq!(progress, Ok(WeakPointProgress::End));
        assert_eq!(work.record_operations, 1);
        assert_eq!(work.logical_bytes, 16);
    }
    assert!(
        work.vm_steps > 0 && work.vm_steps <= VM_STEP_CEILING,
        "{work:?}"
    );
    assert_eq!(work.fullscan_steps, 0);
    assert_eq!(work.sorts, 0);
    assert_eq!(work.autoindex_rows, 0);
    work
}

// A moving OFFSET is a convincing negative control: it performs a PK search to
// enter the range and can still step through a cardinality-sized prefix. The
// SQLite VM step test catches that even when FullscanStep does not.
fn offset_control(path: &Path, unrelated: u64, hit: bool) -> u64 {
    let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    let mut query = db
        .prepare(
            "SELECT key FROM pigiron_weak_membership
         WHERE space = 1 AND key >= X'1C' AND key < X'1D'
         ORDER BY key LIMIT 1 OFFSET ?1",
        )
        .unwrap();
    let mut rows = query.query([unrelated + u64::from(!hit)]).unwrap();
    let key: Option<Vec<u8>> = rows.next().unwrap().map(|row| row.get(0).unwrap());
    assert_eq!(key, hit.then(|| address(0x1c, SELECTED)));
    drop(rows);
    let vm_steps = query.get_status(StatementStatus::VmStep) as u64;
    assert!(
        vm_steps > VM_STEP_CEILING,
        "negative control used {vm_steps} VM steps"
    );
    vm_steps
}

#[test]
#[ignore = "fresh process entry point"]
fn weak_seek_process() {
    let path = env::var_os("PIGIRON_WEAK_SEEK_DB").unwrap();
    let unrelated = env::var("PIGIRON_WEAK_SEEK_UNRELATED").unwrap();
    let mode = env::var("PIGIRON_WEAK_SEEK_MODE").unwrap();
    let hit = match mode.as_str() {
        "late-hit" => true,
        "late-miss" => false,
        _ => panic!("unexpected seek mode {mode}"),
    };
    let work = measure(Path::new(&path), hit);
    println!("weak-seek {unrelated} {mode} {work:?}");
}

// The uninstrumented parent labels the two trees and measures their actual
// heights. This census never touches the connection executing the lookup.
#[derive(Default)]
struct Census {
    tree: BTreeMap<u32, usize>,
    height: [usize; 2],
}

impl Census {
    fn read(path: &Path) -> Self {
        let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
        let mut statement = db
            .prepare(
                "SELECT name, pageno, path FROM dbstat WHERE name IN
             ('pigiron_weak_membership', 'pigiron_weak_value') AND pagetype IN ('internal','leaf')",
            )
            .unwrap();
        let mut rows = statement.query([]).unwrap();
        let mut census = Self::default();
        while let Some(row) = rows.next().unwrap() {
            let name: String = row.get(0).unwrap();
            let page: u32 = row.get(1).unwrap();
            let path: String = row.get(2).unwrap();
            let index = usize::from(name == "pigiron_weak_value");
            assert!(census.tree.insert(page, index).is_none());
            census.height[index] = census.height[index].max(path.matches('/').count());
        }
        assert!(census.height.iter().all(|height| *height > 1));
        census
    }

    fn check(&self, stdout: &str, hit: bool) -> [usize; 2] {
        let (_, measured) = stdout.split_once("gc-seek-begin\n").unwrap();
        let (measured, _) = measured.split_once("gc-seek-end\n").unwrap();
        let mut visits = [0; 2];
        for line in measured.lines() {
            let mut fields = line.split_whitespace();
            if fields.next() != Some("sqlite-weak-page") {
                continue;
            }
            match fields.next().unwrap() {
                "get" | "cache-lookup" | "direct-overflow" => (),
                "cache-get" => continue, // already counted by the outer get
                operation => panic!("unexpected page mutation during lookup: {operation}"),
            }
            assert_eq!(fields.next(), Some("db"));
            let page: u32 = fields.next().unwrap().parse().unwrap();
            // Both selected records fit inline and the authenticated pin is
            // already open. No other tree or overflow payload is needed.
            visits[self.tree[&page]] += 1;
        }
        for (index, count) in visits.iter().copied().enumerate() {
            let required = index == 0 || hit;
            assert_eq!(count > 0, required, "visits={visits:?}");
            // One descent per selected tree, allowing a second acquisition
            // of each level for cursor positioning at the upper boundary.
            assert!(count <= 2 * self.height[index], "visits={visits:?}");
        }
        visits
    }
}

// WEAKINC-SCAN-1 and WEAKINC-BUDGET-1. This measures SQLite VM work in
// addition to the logical meter. SQLite VM steps are not tree page visits.
#[test]
fn bounded_weak_seek_with_a_million_unrelated_pairs() {
    for unrelated in [1_024, 1_000_000] {
        let fixture = cold::Fixture::new();
        let path = fixture.path();
        seed(&path, unrelated);
        let census = env::var_os("PIGIRON_WEAK_NATIVE_PAGE_PROBE").map(|_| Census::read(&path));
        for mode in ["late-hit", "late-miss"] {
            let mut child = Command::new(env::current_exe().unwrap());
            if census.is_some() {
                child
                    .env("PIGIRON_SQLITE_PAGE_PROBE", "1")
                    .env("PIGIRON_SQLITE_PAGE_EVENTS", "1")
                    .env("PIGIRON_SQLITE_PROBE_DB", path.canonicalize().unwrap());
            }
            let output = child
                .args(["--ignored", "--exact", "weak_seek_process", "--nocapture"])
                .env("PIGIRON_WEAK_SEEK_DB", &path)
                .env("PIGIRON_WEAK_SEEK_UNRELATED", unrelated.to_string())
                .env("PIGIRON_WEAK_SEEK_MODE", mode)
                .output()
                .unwrap();
            let stdout = String::from_utf8(output.stdout).unwrap();
            assert!(
                output.status.success(),
                "{stdout}\n{}",
                String::from_utf8_lossy(&output.stderr)
            );
            let evidence = stdout
                .lines()
                .find(|line| line.starts_with("weak-seek "))
                .unwrap();
            let hit = mode == "late-hit";
            let offset_vm_steps = offset_control(&path, unrelated, hit);
            println!("{evidence} offset_vm_steps={offset_vm_steps}");
            if let Some(census) = &census {
                let visits = census.check(&stdout, hit);
                println!(
                    "gc-seek-pages {unrelated} {mode} heights={:?} membership={} value={}",
                    census.height, visits[0], visits[1]
                );
            }
        }
    }
}
