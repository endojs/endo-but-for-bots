//! Out-of-band page attribution for the instrumented bundled SQLite workload.
use std::{
    collections::BTreeMap,
    env,
    fs::File,
    io::{Read, Seek, SeekFrom},
    path::Path,
    process::Command,
};

use rusqlite::Connection;

const PAGE_SIZE: usize = 4096;
const PAGE_PROBE: &str = "PIGIRON_WEAK_NATIVE_PAGE_PROBE";
const MEMBERSHIP: usize = 1;
const VALUE_TREE: usize = 2;
const OBJECT_OVERFLOW: usize = 3;
const SYMBOL_OVERFLOW: usize = 4;

pub(super) fn enabled() -> bool {
    env::var_os(PAGE_PROBE).is_some()
}

pub(super) fn enable(command: &mut Command, path: &Path) {
    command
        .env("PIGIRON_SQLITE_PAGE_PROBE", "1")
        .env("PIGIRON_SQLITE_PAGE_EVENTS", "1")
        .env("PIGIRON_SQLITE_PROBE_DB", path.canonicalize().unwrap());
}

pub(super) fn phase(name: &str) {
    if enabled() {
        println!("weak-phase {name}");
    }
}

pub(super) struct Census {
    pages: Vec<usize>,
    membership_root: usize,
    value_root: usize,
}

// Resolve the cell number corresponding to SQLite's offset of the start of
// its payload. WITHOUT ROWID data uses the index cell format on both leaf
// and internal pages. This fixture has 4 KiB pages and no reserved bytes.
fn cell_number(file: &mut File, offset: usize) -> (usize, usize) {
    let page_start = offset / PAGE_SIZE * PAGE_SIZE;
    let page = page_start / PAGE_SIZE + 1;
    assert!(page > 1);
    let mut data = [0u8; PAGE_SIZE];
    file.seek(SeekFrom::Start(page_start as u64)).unwrap();
    file.read_exact(&mut data).unwrap();
    let (header, child) = match data[0] {
        0x02 => (12, 4),
        0x0a => (8, 0),
        kind => panic!("unexpected index page type {kind:#x}"),
    };
    let cells = u16::from_be_bytes([data[3], data[4]]) as usize;
    for cell in 0..cells {
        let pointer = header + 2 * cell;
        let mut body = u16::from_be_bytes([data[pointer], data[pointer + 1]]) as usize + child;
        // Skip the payload-size varint. A ninth byte, if any, terminates it.
        for byte in 0..9 {
            body += 1;
            if byte == 8 || data[body - 1] < 0x80 {
                break;
            }
        }
        if body == offset - page_start {
            return (page, cell);
        }
    }
    panic!("no index cell at SQLite offset {offset}");
}

pub(super) fn census(path: &Path) -> Census {
    let db = Connection::open(path).unwrap();
    let page_size: usize = db
        .pragma_query_value(None, "page_size", |row| row.get(0))
        .unwrap();
    assert_eq!(page_size, PAGE_SIZE);
    let page_count: usize = db
        .pragma_query_value(None, "page_count", |row| row.get(0))
        .unwrap();
    let mut pages = vec![0; page_count + 1];
    let mut file = File::open(path).unwrap();
    let mut selected = BTreeMap::new();
    let mut statement = db
        .prepare(
            "SELECT key, sqlite_offset(value) FROM pigiron_weak_value WHERE length(value)=8193",
        )
        .unwrap();
    for row in statement
        .query_map([], |row| {
            Ok((row.get::<_, Vec<u8>>(0)?, row.get::<_, usize>(1)?))
        })
        .unwrap()
    {
        let (key, offset) = row.unwrap();
        let kind = match key[9] {
            0x06 => OBJECT_OVERFLOW,
            0x0c => SYMBOL_OVERFLOW,
            tag => panic!("unexpected key tag {tag:#x}"),
        };
        assert!(selected
            .insert(cell_number(&mut file, offset), kind)
            .is_none());
    }
    assert_eq!(selected.len(), 2);
    let mut paths = BTreeMap::new();
    let mut overflow = Vec::new();
    let mut roots = [0; 2];
    let mut statement = db
        .prepare(
            "SELECT name,path,pageno FROM dbstat WHERE schema='main'
             AND name IN ('pigiron_weak_membership','pigiron_weak_value')",
        )
        .unwrap();
    for row in statement
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, usize>(2)?,
            ))
        })
        .unwrap()
    {
        let (table, tree_path, page) = row.unwrap();
        if table == "pigiron_weak_membership" {
            assert!(
                !tree_path.contains('+'),
                "overflow in compact membership index"
            );
            assert_eq!(pages[page], 0);
            pages[page] = MEMBERSHIP;
            if tree_path == "/" {
                roots[0] = page;
            }
        } else if tree_path.contains('+') {
            overflow.push((tree_path, page));
        } else {
            if tree_path == "/" {
                roots[1] = page;
            }
            assert_eq!(pages[page], 0);
            pages[page] = VALUE_TREE;
            assert!(paths.insert(tree_path, page).is_none());
        }
    }
    assert!(roots.iter().all(|root| *root > 1));
    for (tree_path, page) in overflow {
        let (cell, _) = tree_path.split_once('+').unwrap();
        let (parent, cell) = cell.rsplit_once('/').unwrap();
        let parent_page = paths[&format!("{parent}/")];
        let kind = selected[&(parent_page, usize::from_str_radix(cell, 16).unwrap())];
        assert_eq!(pages[page], 0);
        pages[page] = kind;
    }
    for kind in [OBJECT_OVERFLOW, SYMBOL_OVERFLOW] {
        assert_eq!(pages.iter().filter(|owner| **owner == kind).count(), 2);
    }
    Census {
        pages,
        membership_root: roots[0],
        value_root: roots[1],
    }
}

#[derive(Debug, Default)]
struct Counts {
    acquisitions: [usize; 5],
    cache: [usize; 5],
    direct_overflow: [usize; 5],
    frames: [usize; 5],
    checkpoint: [usize; 5],
    recover: [usize; 5],
    compare: [usize; 5],
    advances: [usize; 5],
    examined: [usize; 5],
    column: [usize; 5],
    wal_index: usize,
    /// Bytes by file role and method, with mappings recorded as extents
    /// and syncs as call counts. Short reads still count against requests.
    traffic: BTreeMap<(String, String), usize>,
    requests: usize,
    request_bytes: usize,
}

fn parse<'a>(census: &Census, report: &'a str) -> BTreeMap<&'a str, Counts> {
    let mut phases = BTreeMap::<&str, Counts>::new();
    let mut phase = "";
    for line in report.lines() {
        if let Some(next) = line.strip_prefix("weak-phase ") {
            phase = next;
            if phase == "end" {
                break;
            }
            assert!(phases.insert(phase, Counts::default()).is_none());
            continue;
        }
        let Some(counts) = phases.get_mut(phase) else {
            continue;
        };
        let parts: Vec<_> = line.split_whitespace().collect();
        match parts.as_slice() {
            ["sqlite-weak-page", kind, _, page, _] => {
                let page = page.parse::<usize>().unwrap();
                let owner = census.pages.get(page).copied().unwrap_or_default();
                match *kind {
                    "get" => counts.acquisitions[owner] += 1,
                    "direct-overflow" => {
                        counts.acquisitions[owner] += 1;
                        counts.direct_overflow[owner] += 1;
                    }
                    "cache-get" => counts.cache[owner] += 1,
                    "cache-lookup" => {
                        counts.acquisitions[owner] += 1;
                        counts.cache[owner] += 1;
                    }
                    "frame" | "overwrite" => counts.frames[owner] += 1,
                    "checkpoint" => counts.checkpoint[owner] += 1,
                    "recover" => counts.recover[owner] += 1,
                    _ => panic!("unknown probe event {line}"),
                }
            }
            ["sqlite-inspect", _, kind, root, _, bytes] => {
                let root = root
                    .strip_prefix("root=")
                    .unwrap()
                    .parse::<usize>()
                    .unwrap();
                let owner = if root == census.membership_root {
                    MEMBERSHIP
                } else if root == census.value_root {
                    VALUE_TREE
                } else {
                    0
                };
                let bytes: usize = bytes.strip_prefix("bytes=").unwrap().parse().unwrap();
                match *kind {
                    "index-compare" => {
                        counts.compare[owner] += 1;
                        counts.examined[owner] += bytes;
                    }
                    "cursor-advance" => counts.advances[owner] += 1,
                    "btree-payload" | "vm-header" => counts.examined[owner] += bytes,
                    "vm-column" => {
                        counts.column[owner] += bytes;
                        counts.examined[owner] += bytes;
                    }
                    "wal-hash" | "wal-sort" | "wal-iterate" => counts.wal_index += bytes,
                    _ => {}
                }
            }
            ["sqlite-unix", role, kind, _, request, result] => {
                let request = request
                    .strip_prefix("requested=")
                    .unwrap()
                    .parse::<usize>()
                    .unwrap();
                let result = result
                    .strip_prefix("result=")
                    .unwrap()
                    .parse::<i64>()
                    .unwrap();
                counts.requests += 1;
                counts.request_bytes += request;
                *counts
                    .traffic
                    .entry(((*role).into(), (*kind).into()))
                    .or_default() += if *kind == "sync" && result == 0 {
                    1
                } else {
                    result.max(0) as usize
                };
            }
            _ => {}
        }
    }
    assert_eq!(phase, "end", "missing probe end: {report}");
    phases
}

pub(super) fn check(census: &Census, path: &Path, size: u64, name: &str, warm: bool, report: &str) {
    assert!(!path.with_extension("sqlite-wal").exists());
    let phases = parse(census, report);
    let context = format!("{size} {name} warm={warm}");
    let first = if warm { "warmup" } else { "open" };
    assert_eq!(phases.len(), 4);
    // Fixed phase ceilings round up the maxima from the 52 pinned fixture
    // runs and keep headroom for harmless changes in catalog and pager work.
    // The scaling registry records those maxima and the limits on attribution.
    for stage in [first, "delivery", "commit", "close"] {
        let counts = &phases[stage];
        println!("weak-physical {context} {stage} {counts:?}");
        assert!(
            counts.acquisitions.iter().sum::<usize>() <= 512,
            "{context} {stage}"
        );
        assert!(
            counts.compare.iter().sum::<usize>() <= 2048,
            "{context} {stage}"
        );
        assert!(
            counts.requests <= 128 && counts.request_bytes <= 512 * 1024,
            "{context} {stage}"
        );
        assert_eq!(counts.recover, [0; 5], "{context} {stage}");
        assert!(counts.wal_index <= 1024, "{context} {stage}");
        assert!(
            counts.examined.iter().sum::<usize>() <= 384 * 1024 && counts.advances[0] <= 256,
            "{context} {stage}"
        );
        assert!(
            counts.advances[MEMBERSHIP..].iter().sum::<usize>() <= 4,
            "{context} {stage}"
        );
        assert!(
            counts.frames.iter().sum::<usize>() <= 8,
            "{context} {stage}"
        );
        assert!(
            counts.checkpoint.iter().sum::<usize>() <= 8,
            "{context} {stage}"
        );
    }
    let collection_limit = if size == 1024 { 48 } else { 84 };
    let foreground = ["delivery", "commit", "close"]
        .into_iter()
        .chain((!warm).then_some("open"));
    // An 8,193-byte selected value owns exactly two overflow pages. The
    // successful get follows the chain twice. Replacement also frees the
    // old chain. Allow six visits per page against the observed maximum of
    // seven total visits per delivery.
    let mut index_acquisitions = 0;
    let mut index_bytes = 0;
    for stage in foreground {
        let counts = &phases[stage];
        index_acquisitions += counts.acquisitions[MEMBERSHIP] + counts.acquisitions[VALUE_TREE];
        index_bytes += counts.examined[MEMBERSHIP] + counts.examined[VALUE_TREE];
        index_bytes +=
            2 * PAGE_SIZE * (counts.checkpoint[MEMBERSHIP] + counts.checkpoint[VALUE_TREE]);
        index_bytes += (PAGE_SIZE + 24) * (counts.frames[MEMBERSHIP] + counts.frames[VALUE_TREE]);
        assert!(
            counts.acquisitions[OBJECT_OVERFLOW..].iter().sum::<usize>() <= 12,
            "{context} {stage}"
        );
    }
    assert!(
        index_acquisitions <= collection_limit
            && index_bytes + index_acquisitions * PAGE_SIZE <= collection_limit * PAGE_SIZE,
        "{context}: index acquisitions {index_acquisitions}, index bytes {index_bytes}"
    );
    let delivery = &phases["delivery"];
    assert!(
        (1..=24).contains(&delivery.acquisitions[MEMBERSHIP]),
        "{context}"
    );
    assert!(
        (1..=128).contains(&delivery.compare[MEMBERSHIP]),
        "{context}"
    );
    if name == "map-get" {
        assert!(
            (1..=24).contains(&delivery.acquisitions[VALUE_TREE]),
            "{context}"
        );
        assert_eq!(delivery.acquisitions[OBJECT_OVERFLOW], 4, "{context}");
    } else if !matches!(name, "map-replace" | "map-delete" | "map-insert") {
        assert_eq!(delivery.acquisitions[VALUE_TREE..], [0; 3], "{context}");
    }
    if name != "map-delete" {
        assert_eq!(delivery.acquisitions[SYMBOL_OVERFLOW], 0, "{context}");
    }
    assert!(
        phases["commit"].frames.iter().sum::<usize>() > 0,
        "{context}"
    );
    assert!(
        phases["close"].checkpoint.iter().sum::<usize>() > 0,
        "{context}"
    );
    if name == "map-get" {
        let (_, controls) = report.split_once("weak-controls\n").unwrap();
        let controls = parse(census, controls);
        let repeat = &controls["repeat"];
        let scan = &controls["scan"];
        println!(
            "weak-controls {context} repeats={} cache={} scan-advances={}",
            repeat.acquisitions[MEMBERSHIP], repeat.cache[MEMBERSHIP], scan.advances[MEMBERSHIP]
        );
        assert!(
            repeat.acquisitions[MEMBERSHIP] > collection_limit,
            "{context}"
        );
        assert!(repeat.cache[MEMBERSHIP] > collection_limit, "{context}");
        assert_eq!(repeat.advances[MEMBERSHIP], 0, "{context}");
        assert!(scan.advances[MEMBERSHIP] >= 1024, "{context}");
    }
}
