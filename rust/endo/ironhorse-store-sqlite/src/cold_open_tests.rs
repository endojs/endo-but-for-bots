//! Connection-cold SQL work across the complete allocator publication open.

#[path = "../tests/common/mod.rs"]
mod common;

use super::{publication, HeapStore, SqliteHeapStore};
use rusqlite::{
    hooks::{AuthAction, AuthContext, Authorization},
    Connection, OpenFlags, StatementStatus,
};
use std::{
    cell::RefCell,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    },
};

const OPEN_LIMIT: usize = 4096;
const OPEN_GROWTH_LIMIT: usize = 128;
const AGGREGATE: &str = "SELECT sum(length(value_slot) + length(key)) FROM mutable_map_row";
const ROW_COUNT: &str = "SELECT count(*) FROM mutable_map_row";

#[derive(Default)]
struct Observation {
    progress: Arc<AtomicUsize>,
    statements: Vec<String>,
}

thread_local! {
    static OPEN: RefCell<Option<Observation>> = const { RefCell::new(None) };
}

fn record_statement(sql: &str) {
    OPEN.with_borrow_mut(|observation| {
        if let Some(observation) = observation {
            observation.statements.push(sql.to_owned());
        }
    });
}

fn guard(context: AuthContext<'_>) -> Authorization {
    match context.action {
        AuthAction::Read {
            table_name:
                "mutable_map_row" | "trial_map_row" | "slot_pages" | "chunk_exts" | "free_segs"
                | "side_tables",
            ..
        } => Authorization::Deny,
        _ => Authorization::Allow,
    }
}

pub(super) fn instrument(mut conn: Connection) -> Connection {
    let progress = OPEN.with_borrow(|observation| {
        observation
            .as_ref()
            .map(|observation| observation.progress.clone())
    });
    if let Some(progress) = progress {
        conn.trace(Some(record_statement));
        conn.progress_handler(
            1,
            Some(move || progress.fetch_add(1, Ordering::Relaxed) + 1 >= OPEN_LIMIT),
        );
        conn.authorizer(Some(guard));
    }
    conn
}

fn assert_metadata_sql_only(statements: &[String]) {
    let mut application_id = 0;
    for statement in statements {
        let lower = statement.to_ascii_lowercase();
        let words: Vec<_> = lower.split_whitespace().collect();
        if words[..words.len().min(2)] == ["pragma", "application_id"] {
            application_id += 1;
        }
        for pair in words.windows(2) {
            if matches!(pair[0], "from" | "join") && !pair[1].starts_with('(') {
                let table = pair[1].trim_matches(|c| matches!(c, '"' | '`' | ';' | ')'));
                assert!(
                    matches!(
                        table,
                        "sqlite_schema"
                            | "sqlite_master"
                            | "meta"
                            | "mutable_map_control"
                            | "mutable_map_header"
                            | "small_sections"
                    ),
                    "unexpected SQL source table {table}: {statement}",
                );
            }
        }
    }
    assert_eq!(application_id, 2, "both schema passes must be observed");
}

fn copy_closed(source: &Path, copy: &Path) {
    let wal = source.with_file_name(format!(
        "{}-wal",
        source.file_name().unwrap().to_string_lossy()
    ));
    assert!(!wal.exists() || wal.metadata().unwrap().len() == 0);
    std::fs::copy(source, copy).unwrap();
}

fn compare_one(source: &Path, size: u32) -> (usize, i32) {
    let directory = common::TempDir::new("ih-cold-open");
    let path = directory.join("prepared.sqlite");
    copy_closed(source, &path);
    // Discover the already-published profile through a separate connection.
    // The measured opener receives a fresh SQLite connection and pager.
    let metadata = {
        let conn = Connection::open_with_flags(&path, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
        publication::read_metadata(&conn).unwrap().unwrap()
    };
    assert!(OPEN.replace(Some(Observation::default())).is_none());
    let store = SqliteHeapStore::open_allocator_collection_publication(&path, metadata.profile);
    let observation = OPEN.take().unwrap();
    let mut store = store.unwrap_or_else(|error| {
        panic!(
            "normal open refused {size}: {error:?}\n{:?}",
            observation.statements
        )
    });
    let open_work = observation.progress.load(Ordering::Relaxed);
    assert!(
        open_work > 0 && open_work < OPEN_LIMIT,
        "{size}: {open_work}"
    );
    assert_metadata_sql_only(&observation.statements);
    println!(
        "SQLite {} M6A1 open live={size} progress={open_work} statements={}",
        rusqlite::version(),
        observation.statements.len(),
    );

    // Verify a specialized count and a value-reading aggregate are both
    // caught before SQLite could step either statement during an open.
    for sql in [ROW_COUNT, AGGREGATE] {
        let error = store.conn.prepare(sql).unwrap_err();
        assert_eq!(
            error.sqlite_error_code(),
            Some(rusqlite::ErrorCode::AuthorizationForStatementDenied)
        );
    }
    store
        .conn
        .authorizer(None::<fn(AuthContext<'_>) -> Authorization>);
    store.conn.progress_handler(0, None::<fn() -> bool>);
    store.conn.trace(None);

    let (headers, inventory) = store.mutable_map_directory().unwrap();
    let rows = inventory.rows;
    assert_eq!(headers.len(), 1);
    assert_eq!(headers[0].count, size);
    assert_eq!(rows, u64::from(size) + 2);
    let manifest = store.manifest().unwrap();
    assert_eq!(
        store.read_publication_metadata(metadata.profile).unwrap(),
        metadata
    );
    assert_eq!(manifest.cranks, metadata.frontier);
    assert_eq!(manifest.token, metadata.head.heap);
    assert!(manifest.slot_live > 2 * size);

    let (scan_work, fullscan) = {
        let mut statement = store.conn.prepare(AGGREGATE).unwrap();
        let bytes: u64 = statement.query_row([], |row| row.get(0)).unwrap();
        assert_eq!(bytes, 29 * rows, "all current and two retired rows");
        (
            statement.get_status(StatementStatus::VmStep),
            statement.get_status(StatementStatus::FullscanStep),
        )
    };
    assert!(scan_work >= 5 * i32::try_from(rows).unwrap());
    assert_eq!(i64::from(fullscan), i64::try_from(rows).unwrap() - 1);
    println!(
        "SQLite M6A1 forced body scan live={size} physical={rows} vm_steps={scan_work} fullscan_steps={fullscan}",
    );
    store.close().unwrap();
    (open_work, scan_work)
}

#[test]
#[ignore = "requires closed 1,024-entry and million-entry populated M6A1 fixture paths"]
fn allocator_publication_complete_open_is_bounded_on_populated_fixtures() {
    let fixture =
        |name| PathBuf::from(std::env::var_os(name).unwrap_or_else(|| panic!("set {name}")));
    let small = fixture("IH_SQLITE_OPEN_SMALL");
    let large = fixture("IH_SQLITE_OPEN_MILLION");
    let (small_open, small_scan) = compare_one(&small, 1024);
    let (large_open, large_scan) = compare_one(&large, 1_000_000);
    assert!(
        large_open <= small_open + OPEN_GROWTH_LIMIT,
        "{small_open} -> {large_open}"
    );
    assert!(
        large_scan >= 500 * small_scan,
        "{small_scan} -> {large_scan}"
    );
}
