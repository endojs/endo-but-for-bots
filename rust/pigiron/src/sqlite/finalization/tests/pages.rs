use std::{collections::BTreeMap, env, process::Command};

use super::*;

const MAX_HELD: usize = 131_073;
const CELL_INDEX: usize = 0;
const CELL_TABLE: usize = 1;
const HELD_INDEX: usize = 2;
const HELD_TABLE: usize = 3;
const SELECTED: usize = 4;
const UNRELATED: usize = 5;
const MALFORMED: usize = 6;
const OTHER: usize = 7;

fn large_held() -> Vec<u8> {
    let body = encode_value(&Value::String(vec![0; 65_536].into()));
    assert_eq!(body.len(), MAX_HELD);
    body
}

fn write_fixture(path: &Path, edits: &[Change]) {
    let store = SqliteStore::open_finalization_cells(path).unwrap();
    store.reader.execute_batch("BEGIN IMMEDIATE").unwrap();
    fixture_points(&store, edits);
    store.reader.execute_batch("COMMIT").unwrap();
}

fn inject_oversized_key(path: &Path, key: PointKey) {
    let mut connection = Connection::open(path).unwrap();
    let mut oversized = key.key.clone();
    oversized.resize(MAX_HELD, 0);
    let transaction = connection.transaction().unwrap();
    transaction
        .pragma_update(None, "ignore_check_constraints", true)
        .unwrap();
    assert_eq!(
        transaction
            .execute(
                "DELETE FROM pigiron_finalization_cell WHERE space = 1 AND key = ?1",
                [&key.key],
            )
            .unwrap(),
        1,
    );
    transaction
        .execute(
            "INSERT INTO pigiron_finalization_cell VALUES (1, ?1, ?2)",
            params![oversized, TOKEN_INDEX_MARKER.as_slice()],
        )
        .unwrap();
    transaction
        .pragma_update(None, "ignore_check_constraints", false)
        .unwrap();
    transaction.commit().unwrap();
}

fn census(path: &Path, unrelated: &BTreeMap<u32, usize>) -> BTreeMap<u32, usize> {
    let db = Connection::open(path).unwrap();
    let mut statement = db
        .prepare(
            "SELECT name, pagetype, pageno FROM dbstat WHERE name IN
             ('pigiron_finalization_cell', 'pigiron_finalization_held',
              'sqlite_autoindex_pigiron_finalization_cell_1',
              'sqlite_autoindex_pigiron_finalization_held_1')",
        )
        .unwrap();
    let mut pages = BTreeMap::new();
    for row in statement
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, u32>(2)?,
            ))
        })
        .unwrap()
    {
        let (table, kind, page) = row.unwrap();
        let bucket = match (table.as_str(), kind.as_str()) {
            ("pigiron_finalization_cell", "overflow") => MALFORMED,
            ("pigiron_finalization_cell", _) => CELL_TABLE,
            ("sqlite_autoindex_pigiron_finalization_cell_1", "overflow") => MALFORMED,
            ("sqlite_autoindex_pigiron_finalization_cell_1", _) => CELL_INDEX,
            ("pigiron_finalization_held", "overflow") if unrelated.contains_key(&page) => UNRELATED,
            ("pigiron_finalization_held", "overflow") => SELECTED,
            ("pigiron_finalization_held", _) => HELD_TABLE,
            ("sqlite_autoindex_pigiron_finalization_held_1", _) => HELD_INDEX,
            _ => unreachable!(),
        };
        assert!(pages.insert(page, bucket).is_none());
    }
    pages
}

#[test]
#[ignore = "cold SQLite page probe subprocess"]
fn cold_phase() {
    let path = env::var_os("PIGIRON_FINALIZATION_DB").unwrap();
    let count: u64 = env::var("PIGIRON_FINALIZATION_COUNT")
        .unwrap()
        .parse()
        .unwrap();
    let phase = env::var("PIGIRON_FINALIZATION_PHASE").unwrap();
    let range = TokenRange::new(object(1), &token(5)).unwrap();
    let miss = TokenRange::new(object(1), &token(8)).unwrap();
    let first = index(count + 1);
    let second = index(count + 2);
    let store = SqliteStore::open_finalization_cells(path).unwrap();
    let mut group = store.begin(Some("seed")).unwrap();
    group.begin_delivery().unwrap();
    let initial = store.work();
    println!("finalization-measure-begin");
    match phase.as_str() {
        "lookup" => {
            assert!(group
                .seek_finalization_token(&range, None)
                .unwrap()
                .is_some());
            assert!(group
                .seek_finalization_token(&range, Some(first))
                .unwrap()
                .is_some());
            assert!(group
                .seek_finalization_token(&range, Some(second))
                .unwrap()
                .is_none());
        }
        "miss" => assert!(group
            .seek_finalization_token(&miss, None)
            .unwrap()
            .is_none()),
        "length" => assert_eq!(
            group
                .read_finalization_held_len(&range.deletion_keys(first)[1])
                .unwrap(),
            Some(MAX_HELD)
        ),
        "delete" => group
            .stage(&range.deletion_keys(first).map(Change::Delete), &[])
            .unwrap(),
        "malformed-marker" | "malformed-key" => {
            let error = group.seek_finalization_token(&range, None).err().unwrap();
            assert_eq!(error.kind, StoreErrorKind::Corrupt);
        }
        _ => panic!("unknown finalization probe phase {phase}"),
    }
    println!("finalization-measure-end");
    let work = store.work();
    assert_eq!(work.fullscan_steps, initial.fullscan_steps);
    assert!(work.read_bytes - initial.read_bytes <= 64);
}

fn phase_visits(path: &Path, count: u64, phase: &str, pages: &BTreeMap<u32, usize>) -> [usize; 8] {
    let output = Command::new(env::current_exe().unwrap())
        .args([
            "--exact",
            "sqlite::finalization::tests::pages::cold_phase",
            "--ignored",
            "--nocapture",
        ])
        .env("PIGIRON_FINALIZATION_DB", path)
        .env("PIGIRON_FINALIZATION_COUNT", count.to_string())
        .env("PIGIRON_FINALIZATION_PHASE", phase)
        .env("PIGIRON_SQLITE_PAGE_PROBE", "1")
        .env("PIGIRON_SQLITE_PAGE_EVENTS", "1")
        .env("PIGIRON_SQLITE_PROBE_DB", path.canonicalize().unwrap())
        .env("PIGIRON_WEAK_NATIVE_PAGE_PROBE", "1")
        .output()
        .unwrap();
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert!(
        output.status.success(),
        "{stdout}\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let (_, rest) = stdout.split_once("finalization-measure-begin\n").unwrap();
    let (measured, _) = rest.split_once("finalization-measure-end\n").unwrap();
    let mut visits = [0; 8];
    let mut column_bytes = 0;
    for line in measured.lines() {
        let fields: Vec<_> = line.split_whitespace().collect();
        match fields.as_slice() {
            ["sqlite-weak-page", "get" | "cache-lookup" | "direct-overflow", "db", page, _] => {
                let page = page.parse::<u32>().unwrap();
                visits[pages.get(&page).copied().unwrap_or(OTHER)] += 1;
            }
            ["sqlite-inspect", _, "vm-column", _, _, bytes] => {
                column_bytes += bytes
                    .strip_prefix("bytes=")
                    .unwrap()
                    .parse::<usize>()
                    .unwrap();
            }
            _ => {}
        }
    }
    assert!(visits.iter().sum::<usize>() > 0, "{phase}: {measured}");
    assert!(visits[OTHER] <= 4, "{phase}: {visits:?}");
    let column_limit = match phase {
        "lookup" => 112,
        "malformed-key" | "malformed-marker" => 64,
        _ => 0,
    };
    assert!(column_bytes <= column_limit, "{phase}: {column_bytes}");
    println!(
        "finalization-pages {count} {phase} cell-index={} cell-table={} held-index={} held-table={} selected-overflow={} unrelated-overflow={} malformed-overflow={} other={} column-bytes={column_bytes}",
        visits[CELL_INDEX], visits[CELL_TABLE], visits[HELD_INDEX], visits[HELD_TABLE],
        visits[SELECTED], visits[UNRELATED], visits[MALFORMED], visits[OTHER],
    );
    visits
}

pub(super) fn measure(
    path: &Path,
    count: u64,
    range: &TokenRange,
    first: NonZeroU64,
    second: NonZeroU64,
) {
    let near = range.deletion_keys(index(count))[1].clone();
    let far = TokenRange::new(object(2), range.token())
        .unwrap()
        .deletion_keys(index(1))[1]
        .clone();
    write_fixture(
        path,
        &[
            Change::Put(near, large_held()),
            Change::Put(far, large_held()),
        ],
    );
    let mut unrelated = census(path, &BTreeMap::new());
    unrelated.retain(|_, bucket| *bucket == SELECTED);
    assert_eq!(unrelated.len(), 64);
    let mut edits = vec![Change::Put(
        allocation_key(),
        second.get().to_be_bytes().to_vec(),
    )];
    edits.extend(puts(range, first, large_held()));
    edits.extend(puts(range, second, encode_value(&Value::Undefined)));
    write_fixture(path, &edits);
    let pages = census(path, &unrelated);
    assert_eq!(
        pages.values().filter(|bucket| **bucket == SELECTED).count(),
        32
    );
    assert_eq!(
        pages
            .values()
            .filter(|bucket| **bucket == UNRELATED)
            .count(),
        64
    );
    for phase in ["lookup", "miss"] {
        let visits = phase_visits(path, count, phase, &pages);
        assert!((1..=24).contains(&visits[CELL_INDEX]), "{visits:?}");
        let table_visits = if phase == "miss" { 0..=0 } else { 1..=12 };
        assert!(table_visits.contains(&visits[CELL_TABLE]), "{visits:?}");
        assert_eq!(&visits[HELD_INDEX..=MALFORMED], &[0; 5], "{visits:?}");
    }
    let length = phase_visits(path, count, "length", &pages);
    assert_eq!(&length[CELL_INDEX..=CELL_TABLE], &[0; 2], "{length:?}");
    assert!((1..=8).contains(&length[HELD_INDEX]), "{length:?}");
    assert!((1..=8).contains(&length[HELD_TABLE]), "{length:?}");
    assert_eq!(&length[SELECTED..=MALFORMED], &[0; 3], "{length:?}");
    let delete = phase_visits(path, count, "delete", &pages);
    for tree in [CELL_INDEX, CELL_TABLE, HELD_INDEX, HELD_TABLE] {
        assert!((1..=24).contains(&delete[tree]), "{delete:?}");
    }
    assert!((32..=128).contains(&delete[SELECTED]), "{delete:?}");
    assert_eq!(&delete[UNRELATED..=MALFORMED], &[0; 2], "{delete:?}");

    write_fixture(
        path,
        &[Change::Put(range.index_key(first), vec![0; MAX_HELD])],
    );
    let corrupt = phase_visits(path, count, "malformed-marker", &census(path, &unrelated));
    assert!((1..=12).contains(&corrupt[CELL_INDEX]), "{corrupt:?}");
    assert!((1..=12).contains(&corrupt[CELL_TABLE]), "{corrupt:?}");
    assert_eq!(&corrupt[HELD_INDEX..=MALFORMED], &[0; 5], "{corrupt:?}");

    inject_oversized_key(path, range.index_key(first));
    let corrupt = phase_visits(path, count, "malformed-key", &census(path, &unrelated));
    assert!((1..=12).contains(&corrupt[CELL_INDEX]), "{corrupt:?}");
    assert!((1..=12).contains(&corrupt[CELL_TABLE]), "{corrupt:?}");
    assert_eq!(&corrupt[HELD_INDEX..=UNRELATED], &[0; 4], "{corrupt:?}");
    assert!((1..=128).contains(&corrupt[MALFORMED]), "{corrupt:?}");
}
