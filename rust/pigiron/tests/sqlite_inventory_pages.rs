#![forbid(unsafe_code)]
#![cfg(all(
    feature = "native-sqlite",
    feature = "conformance-cli",
    not(target_arch = "wasm32")
))]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::{fs, process::Command};

use pigiron::sqlite::{
    Head, InventoryBudget, InventoryCursor, InventoryProgress, InventoryStep, InventoryWork,
    PointKey, RowidInventoryCursor, RowidInventoryProgress, RowidInventoryStep, Space, SqliteStore,
};
use rusqlite::{params, Connection};

#[path = "support/inventory_fixture.rs"]
mod inventory_fixture;

const FULL: InventoryBudget = InventoryBudget {
    record_operations: 4,
    logical_bytes: u64::MAX,
};
const SHORT: InventoryBudget = InventoryBudget {
    record_operations: 4,
    logical_bytes: 256,
};

#[derive(Clone, Copy)]
enum Traversal {
    Shared,
    Locator,
    Rowid,
}

impl Traversal {
    fn name(self) -> &'static str {
        match self {
            Self::Shared => "shared",
            Self::Locator => "locator",
            Self::Rowid => "rowid",
        }
    }
}

fn check_point(reply: InventoryStep, key: &[u8], expected: &[u8]) -> InventoryCursor {
    assert_eq!(reply.work.fullscan_steps, 0);
    assert_eq!(reply.work.sorts, 0);
    assert_eq!(reply.work.autoindex_rows, 0);
    let InventoryProgress::Point { cursor, value } = reply.progress.unwrap() else {
        panic!("expected point with key length {}", key.len());
    };
    check_point_data(cursor.key().unwrap(), &value, key, expected);
    cursor
}

fn check_point_data(point_key: &PointKey, value: &[u8], key: &[u8], expected: &[u8]) {
    assert_eq!(point_key.space, Space::Root);
    assert_eq!(point_key.key, key);
    assert_eq!(value, expected);
}

fn report_step(label: &str, work: InventoryWork) {
    assert_eq!(work.fullscan_steps, 0);
    assert_eq!(work.sorts, 0);
    assert_eq!(work.autoindex_rows, 0);
    println!("inventory-step {label} {work:?}");
}

#[test]
#[ignore = "fresh process entry point"]
fn inventory_page_probe_child() {
    let Some(path) = std::env::var_os("PIGIRON_INVENTORY_PROBE_DB") else {
        return;
    };
    let path = PathBuf::from(path);
    let traversal = match std::env::var("PIGIRON_INVENTORY_PROBE_TRAVERSAL")
        .unwrap()
        .as_str()
    {
        "shared" => Traversal::Shared,
        "locator" => Traversal::Locator,
        "rowid" => Traversal::Rowid,
        name => panic!("unknown traversal {name}"),
    };
    let mode = std::env::var("PIGIRON_INVENTORY_PROBE_MODE").unwrap();
    let width: usize = std::env::var("PIGIRON_INVENTORY_PROBE_WIDTH")
        .unwrap()
        .parse()
        .unwrap();

    let key_width: usize = std::env::var("PIGIRON_INVENTORY_PROBE_KEY_WIDTH")
        .unwrap()
        .parse()
        .unwrap();

    let expected = Head {
        revision: "r1".into(),
        format_version: "16".into(),
        frontier: "0".into(),
        consumer: Vec::new(),
    };
    match traversal {
        Traversal::Shared => {
            let store = SqliteStore::open(&path).unwrap();
            assert_eq!(store.snapshot().unwrap().unwrap(), expected);
            run_inventory(&mode, traversal, width, key_width, |cursor, budget| {
                store.inventory_next(&expected, cursor, budget)
            });
        }
        Traversal::Locator => {
            let store = SqliteStore::open_inventory_locator_fixture(&path).unwrap();
            assert_eq!(store.snapshot().unwrap().unwrap(), expected);
            run_inventory(&mode, traversal, width, key_width, |cursor, budget| {
                store.inventory_next(&expected, cursor, budget)
            });
        }
        Traversal::Rowid => {
            let store = SqliteStore::open_inventory_locator_fixture(&path).unwrap();
            assert_eq!(store.snapshot().unwrap().unwrap(), expected);
            run_rowid_inventory(&mode, width, key_width, |cursor, budget| {
                store.inventory_next_by_rowid(&expected, cursor, budget)
            });
        }
    }
}

fn run_inventory(
    mode: &str,
    traversal: Traversal,
    width: usize,
    key_width: usize,
    inventory: impl Fn(Option<&InventoryCursor>, InventoryBudget) -> InventoryStep,
) {
    let first = check_point(inventory(None, FULL), &[1], &[0x11]);
    let locator = u64::from(matches!(traversal, Traversal::Locator));
    if matches!(mode, "deferred" | "retry") {
        let reply = inventory(Some(&first), SHORT);
        report_step("deferred", reply.work);
        assert!(matches!(reply.progress, Ok(InventoryProgress::Deferred)));
        assert_eq!(reply.work.logical_bytes, 55 + 8 * locator);
        assert_eq!(reply.work.record_operations, 3 + locator);
    }
    if matches!(mode, "admitted" | "retry" | "following") {
        let budget = InventoryBudget {
            logical_bytes: 56 + 8 * locator + (key_width + width) as u64,
            ..FULL
        };
        let reply = inventory(Some(&first), budget);
        report_step("admitted", reply.work);
        assert_eq!(reply.work.logical_bytes, budget.logical_bytes);
        assert_eq!(reply.work.record_operations, 3 + locator);
        let second = check_point(reply, &vec![2; key_width], &vec![0x22; width]);
        if mode == "following" {
            let reply = inventory(Some(&second), SHORT);
            check_point(reply, &[3], &[0x33]);
        }
    }
}

fn check_rowid_point(
    reply: RowidInventoryStep,
    expected_key: &[u8],
    expected_value: &[u8],
) -> RowidInventoryCursor {
    let RowidInventoryProgress::Point { cursor, key, value } = reply.progress.unwrap() else {
        panic!("expected point with key length {}", expected_key.len());
    };
    check_point_data(&key, &value, expected_key, expected_value);
    cursor
}

fn run_rowid_inventory(
    mode: &str,
    width: usize,
    key_width: usize,
    inventory: impl Fn(Option<&RowidInventoryCursor>, InventoryBudget) -> RowidInventoryStep,
) {
    let first = check_rowid_point(inventory(None, FULL), &[1], &[0x11]);
    // Two head operations (32 length bytes + 5 contents bytes), one successor
    // operation (16 length bytes + 8 for the lower bound), and, when admitted,
    // 8 bytes for the new rowid plus the full encoded point.
    let base = 32 + 5 + 16 + 8;
    if matches!(mode, "deferred" | "retry") {
        let reply = inventory(Some(&first), SHORT);
        report_step("deferred", reply.work);
        assert!(matches!(
            reply.progress,
            Ok(RowidInventoryProgress::Deferred)
        ));
        assert_eq!(reply.work.logical_bytes, base);
        assert_eq!(reply.work.record_operations, 3);
    }
    if matches!(mode, "admitted" | "retry" | "following") {
        let budget = InventoryBudget {
            record_operations: 3,
            logical_bytes: base + 8 + 1 + (key_width + width) as u64,
        };
        let reply = inventory(Some(&first), budget);
        report_step("admitted", reply.work);
        assert_eq!(reply.work.logical_bytes, budget.logical_bytes);
        assert_eq!(reply.work.record_operations, 3);
        let second = check_rowid_point(reply, &vec![2; key_width], &vec![0x22; width]);
        if mode == "following" {
            let reply = inventory(Some(&second), SHORT);
            report_step("following", reply.work);
            assert_eq!(reply.work.logical_bytes, base + 8 + 1 + 1 + 1);
            assert_eq!(reply.work.record_operations, 3);
            check_rowid_point(reply, &[3], &[0x33]);
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
struct Work {
    ordinary: u64,
    head: u64,
    record: u64,
    key_index: u64,
    overflow: u64,
    requested_payload_bytes: u64,
}

impl Work {
    fn after(self, baseline: Self) -> Self {
        Self {
            ordinary: self.ordinary.checked_sub(baseline.ordinary).unwrap(),
            head: self.head.checked_sub(baseline.head).unwrap(),
            record: self.record.checked_sub(baseline.record).unwrap(),
            key_index: self.key_index.checked_sub(baseline.key_index).unwrap(),
            overflow: self.overflow.checked_sub(baseline.overflow).unwrap(),
            requested_payload_bytes: self
                .requested_payload_bytes
                .checked_sub(baseline.requested_payload_bytes)
                .unwrap(),
        }
    }
}

fn census_pages(path: &Path) -> BTreeMap<u32, (String, String)> {
    // Census outside the measured processes. In particular, no measured child
    // warms its SQLite cache by walking the payload or consulting dbstat.
    let reader = Connection::open(path).unwrap();
    let mut query = reader
        .prepare("SELECT pageno, pagetype, name FROM dbstat WHERE schema = 'main'")
        .unwrap();
    query
        .query_map([], |row| Ok((row.get(0)?, (row.get(1)?, row.get(2)?))))
        .unwrap()
        .map(Result::unwrap)
        .collect()
}

fn run_child(
    path: &Path,
    traversal: Traversal,
    width: usize,
    key_width: usize,
    mode: &str,
    page_types: &BTreeMap<u32, (String, String)>,
    original: &[u8],
) -> Work {
    let output = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "inventory_page_probe_child",
            "--ignored",
            "--nocapture",
        ])
        .env("PIGIRON_INVENTORY_PROBE_DB", path)
        .env("PIGIRON_INVENTORY_PROBE_TRAVERSAL", traversal.name())
        .env("PIGIRON_INVENTORY_PROBE_WIDTH", width.to_string())
        .env("PIGIRON_INVENTORY_PROBE_KEY_WIDTH", key_width.to_string())
        .env("PIGIRON_INVENTORY_PROBE_MODE", mode)
        .env("PIGIRON_SQLITE_PAGE_PROBE", "1")
        .env("PIGIRON_SQLITE_PAGE_EVENTS", "1")
        .env_remove("PIGIRON_SQLITE_PROBE_MAP")
        .output()
        .unwrap();
    let report = String::from_utf8(output.stdout).unwrap();
    assert!(
        output.status.success(),
        "{} {width} {mode}:\n{report}\n{}",
        traversal.name(),
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(fs::read(path).unwrap(), original);
    // A read-only SQLite connection can leave an empty WAL and its shared
    // memory index behind. Verify no frames were written and start every child
    // with the same settled files.
    let wal = path.with_extension("sqlite-wal");
    if wal.exists() {
        assert_eq!(fs::metadata(&wal).unwrap().len(), 0);
        fs::remove_file(wal).unwrap();
    }
    let shm = path.with_extension("sqlite-shm");
    if shm.exists() {
        fs::remove_file(shm).unwrap();
    }
    assert!(!path.with_extension("sqlite-journal").exists());

    let mut work = Work::default();
    let mut pager = None;
    for line in report.lines() {
        match line.split_whitespace().collect::<Vec<_>>().as_slice() {
            ["sqlite-page", _, method, handle, page, _] => {
                assert_eq!(*pager.get_or_insert(*handle), *handle);
                let page = page.parse().unwrap();
                let (kind, name) = &page_types[&page];
                if kind == "overflow" {
                    work.overflow += 1;
                } else {
                    assert_ne!(*method, "direct-overflow");
                    work.ordinary += 1;
                    match name.as_str() {
                        "pigiron_meta" => work.head += 1,
                        "pigiron_record" => work.record += 1,
                        "sqlite_autoindex_pigiron_record_1" => work.key_index += 1,
                        _ => {}
                    }
                }
            }
            ["sqlite-work", _, "btree-payload", _, bytes] => {
                work.requested_payload_bytes += bytes.parse::<u64>().unwrap();
            }
            ["sqlite-work", _, "vfs-write", _, _] => panic!("unexpected SQLite write: {line}"),
            ["inventory-step", ..] => {
                println!(
                    "{} key={key_width} value={width} {mode} {line}",
                    traversal.name()
                );
            }
            _ => {}
        }
    }
    assert!(
        work.ordinary > 0 && report.lines().any(|line| line.starts_with("sqlite-probe ")),
        "missing bundled SQLite instrumentation: {report}"
    );
    work
}

fn seed(path: &Path, traversal: Traversal, width: usize, key_width: usize, following_width: usize) {
    let ddl = inventory_fixture::schema(!matches!(traversal, Traversal::Shared));
    let connection = Connection::open(path).unwrap();
    connection.execute_batch(&ddl).unwrap();
    // Match the historic format-16 probe. The checkpoint is settled before
    // starting any child; keep WAL setup out of the measured window.
    connection
        .execute_batch("PRAGMA journal_mode = WAL; PRAGMA synchronous = FULL; BEGIN;")
        .unwrap();
    connection
        .execute(
            "UPDATE pigiron_meta SET version = '16', revision = 'r1'",
            [],
        )
        .unwrap();
    let mut insert = connection
        .prepare("INSERT INTO pigiron_record (space, key, value) VALUES (0, ?1, ?2)")
        .unwrap();
    for (key, value) in [
        (vec![1_u8], vec![0x11_u8]),
        (vec![2; key_width], vec![0x22; width]),
        (vec![3], vec![0x33; following_width]),
    ] {
        insert.execute(params![key, value]).unwrap();
    }
    connection.execute_batch("COMMIT").unwrap();
}

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        let dir =
            std::env::temp_dir().join(format!("pigiron-inventory-pages-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

#[test]
#[ignore = "requires the bundled SQLite page probe; run sqlite-page-probe.py --inventory"]
fn native_inventory_page_probe() {
    let fixture = Fixture::new();
    for traversal in [Traversal::Shared, Traversal::Locator] {
        let mut small_deferred = None;
        for width in [512, 131_072] {
            let path = fixture
                .0
                .join(format!("{}-{width}.sqlite", traversal.name()));
            seed(&path, traversal, width, 1, 1);
            let page_types = census_pages(&path);
            let original = fs::read(&path).unwrap();
            let run = |mode| run_child(&path, traversal, width, 1, mode, &page_types, &original);
            let baseline = run("baseline");
            let deferred = run("deferred");
            let admitted = run("admitted");
            let retry = run("retry");
            run("following");
            let deferred_delta = deferred.after(baseline);
            let admitted_delta = admitted.after(baseline);
            let retry_delta = retry.after(deferred);
            println!(
                "inventory-pages {} {width} deferred {deferred_delta:?}, admitted {admitted_delta:?}, retry {retry_delta:?}",
                traversal.name()
            );
            assert_eq!(
                deferred_delta.overflow > 0,
                width > 512 && matches!(traversal, Traversal::Shared)
            );
            if width == 512 && matches!(traversal, Traversal::Locator) {
                small_deferred = Some(deferred_delta);
            }
            if width > 512 {
                assert!(admitted_delta.overflow > 0);
                assert!(retry_delta.overflow > 0);
                assert!(admitted_delta.requested_payload_bytes >= width as u64);
                assert!(retry_delta.requested_payload_bytes >= width as u64);
                if let Some(small) = small_deferred {
                    assert_eq!(deferred_delta, small);
                } else {
                    assert!(deferred_delta.requested_payload_bytes >= width as u64);
                }
            }
        }
        let path = fixture
            .0
            .join(format!("{}-large-neighbor.sqlite", traversal.name()));
        seed(&path, traversal, 512, 1, 131_072);
        let page_types = census_pages(&path);
        let original = fs::read(&path).unwrap();
        let run = |mode| run_child(&path, traversal, 512, 1, mode, &page_types, &original);
        let baseline = run("baseline");
        let admitted = run("admitted").after(baseline);
        println!(
            "inventory-pages {} admitted 512 with untouched 131072-byte neighbor {admitted:?}",
            traversal.name()
        );
        if matches!(traversal, Traversal::Locator) {
            assert_eq!(admitted.overflow, 0);
            assert_eq!(admitted.requested_payload_bytes, 0);
        }
    }
    let traversal = Traversal::Locator;
    let width = 512;
    let key_width = 131_072;
    let path = fixture.0.join("locator-large-successor-key.sqlite");
    seed(&path, traversal, width, key_width, 1);
    let page_types = census_pages(&path);
    let original = fs::read(&path).unwrap();
    let run = |mode| {
        run_child(
            &path,
            traversal,
            width,
            key_width,
            mode,
            &page_types,
            &original,
        )
    };
    let baseline = run("baseline");
    let deferred = run("deferred");
    let retry = run("retry");
    let deferred_delta = deferred.after(baseline);
    let retry_delta = retry.after(deferred);
    println!(
        "inventory-pages locator {key_width}-byte successor key deferred {deferred_delta:?}, retry {retry_delta:?}"
    );
    assert!(deferred_delta.overflow > 0);
    assert!(deferred_delta.requested_payload_bytes >= key_width as u64);

    let traversal = Traversal::Rowid;
    for (key_width, width) in [(1, 512), (1, 131_072), (512, 1), (131_072, 1)] {
        let path = fixture.0.join(format!("rowid-{key_width}-{width}.sqlite"));
        seed(&path, traversal, width, key_width, 1);
        let page_types = census_pages(&path);
        let original = fs::read(&path).unwrap();
        let run = |mode| {
            run_child(
                &path,
                traversal,
                width,
                key_width,
                mode,
                &page_types,
                &original,
            )
        };
        let baseline = run("baseline");
        let deferred = run("deferred");
        let admitted = run("admitted");
        let retry = run("retry");
        let following = run("following");
        let deferred_delta = deferred.after(baseline);
        let admitted_delta = admitted.after(baseline);
        let retry_delta = retry.after(deferred);
        let following_delta = following.after(admitted);
        println!(
            "inventory-pages rowid key={key_width} value={width} deferred {deferred_delta:?}, admitted {admitted_delta:?}, retry {retry_delta:?}, following {following_delta:?}"
        );
        for delta in [deferred_delta, following_delta] {
            assert_eq!(delta.overflow, 0);
            assert_eq!(delta.requested_payload_bytes, 0);
            assert_eq!(delta.key_index, 0);
            assert!(delta.record <= 2);
        }
        assert_eq!(admitted_delta, retry_delta);
        assert_eq!(admitted_delta.key_index, 0);
        assert!(admitted_delta.requested_payload_bytes <= (key_width + width) as u64);
        if key_width.max(width) == 131_072 {
            assert!(admitted_delta.overflow > 0);
            assert!(admitted_delta.requested_payload_bytes >= 131_072);
        }
    }
}
