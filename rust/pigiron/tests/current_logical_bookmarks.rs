//! Fresh-process resumption of the current packed SQLite logical inventory.
#![forbid(unsafe_code)]
#![cfg(all(
    feature = "native-sqlite",
    feature = "conformance-cli",
    not(target_arch = "wasm32")
))]

use std::{fs, path::Path, process::Command};

use pigiron::{
    heap::Value,
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    sqlite::{
        InventoryBookmarkProgress, InventoryBookmarkStep, InventoryBudget, InventorySourceId,
        LogicalInventoryCursor, LogicalInventoryProgress, SqliteStore,
    },
    store::{Change, Head, NextHead, PointKey, Publication, Space, StoreErrorKind, StoreGroup},
    vm::{
        create_array_prototype_to_string_compartment, create_bigint_comparisons_compartment,
        create_bigint_objects_compartment, create_json_compartment, evaluate,
        initialize_consumer_for_profile, open_consumer, DeliveryProgress, Evaluation, Lineage,
    },
};
use serde_json::{json, Value as Json};

const HEADER: &[u8; 4] = b"PIB\x02";

#[allow(dead_code)]
#[path = "support/cold.rs"]
mod cold;

const FULL: InventoryBudget = InventoryBudget {
    record_operations: 12,
    logical_bytes: 256 * 1024,
};
const SOURCE: InventorySourceId = InventorySourceId([0x72; 32]);
const REPLACEMENT: InventorySourceId = InventorySourceId([0x73; 32]);
const LINEAGE: Lineage = Lineage::new([0x56; 32]);
const PROFILE: ScriptProfile = ScriptProfile::ArrayPrototypeToString56;
const GUEST: &str = r#"
    'use strict';
    globalThis.members = new Set([1, 2]);
    globalThis.byKey = new Map([[1, members], [2, /x+/]]);
    members.has(2);
"#;

fn root() -> PointKey {
    PointKey {
        space: Space::Root,
        key: vec![],
    }
}

fn mask(depth: u8, prefix: u64) -> PointKey {
    PointKey {
        space: Space::Heap,
        key: [
            [0x1a].as_slice(),
            &u64::MAX.to_be_bytes(),
            &0u64.to_be_bytes(),
            &[depth],
            &prefix.to_be_bytes(),
        ]
        .concat(),
    }
}

fn publish(store: &SqliteStore, group: impl StoreGroup, revision: &str) -> Head {
    let format_version = group.checkpoint_format().into();
    let outcome = group.commit(
        NextHead {
            revision: revision.into(),
            format_version,
            consumer: vec![2, 0, 255],
        },
        &[],
    );
    assert!(matches!(outcome, Publication::Committed(_)), "{outcome:?}");
    store.snapshot().unwrap().unwrap()
}

fn seed(store: &SqliteStore, enrolled: bool) -> Head {
    seed_for_profile(store, enrolled, PROFILE)
}

fn seed_for_profile(store: &SqliteStore, enrolled: bool, profile: ScriptProfile) -> Head {
    let mut group = store.begin(None).unwrap();
    if enrolled {
        initialize_consumer_for_profile(&mut group, LINEAGE, profile).unwrap();
    }
    match profile {
        ScriptProfile::ArrayPrototypeToString56 => {
            create_array_prototype_to_string_compartment(&mut group, 1, &[])
        }
        ScriptProfile::BigIntObjects57 => create_bigint_objects_compartment(&mut group, 1, &[]),
        ScriptProfile::BigIntComparisons58 => {
            create_bigint_comparisons_compartment(&mut group, 1, &[])
        }
        ScriptProfile::Json61 => create_json_compartment(&mut group, 1, &[]),
        _ => panic!("unexpected bookmark fixture profile {profile:?}"),
    }
    .unwrap();
    let artifact = compile_artifact_for_profile(GUEST, profile).unwrap();
    install_for_profile(&mut group, 1, &artifact, profile).unwrap();
    assert!(matches!(
        evaluate(&mut group, 1, GUEST, 100_000).unwrap(),
        (
            DeliveryProgress::Quiescent { .. },
            Some(Evaluation::Completed(Value::Bool(true)))
        )
    ));
    // The first two synthetic masks share the representative whose key has
    // depth zero. The third has a later representative, so the suffix differs
    // observably after the final slot of the first representative.
    group
        .stage_group(&[
            Change::Put(root(), vec![]),
            Change::Put(mask(0, 0), vec![0, 0]),
            Change::Put(mask(2, 0), vec![]),
            Change::Put(mask(2, 17), vec![4, 5]),
        ])
        .unwrap();
    let head = publish(store, group, "start");
    assert_eq!(
        head.format_version,
        match (profile, enrolled) {
            (ScriptProfile::ArrayPrototypeToString56, false) => "56",
            (ScriptProfile::ArrayPrototypeToString56, true) => "56+consumer-invoke-1",
            (ScriptProfile::BigIntObjects57, false) => "57",
            (ScriptProfile::BigIntObjects57, true) => "57+consumer-invoke-1",
            (ScriptProfile::BigIntComparisons58, false) => "58",
            (ScriptProfile::BigIntComparisons58, true) => "58+consumer-invoke-1",
            (ScriptProfile::Json61, true) => "61+consumer-invoke-1",
            _ => unreachable!(),
        }
    );
    head
}

fn check_work<T>(step: &InventoryBookmarkStep<T>, budget: InventoryBudget) {
    assert!(step.work.record_operations <= budget.record_operations.min(10));
    assert!(step.work.logical_bytes <= budget.logical_bytes);
    assert_eq!(step.work.fullscan_steps, 0);
    assert_eq!(step.work.sorts, 0);
    assert_eq!(step.work.autoindex_rows, 0);
}

fn ready<T>(step: InventoryBookmarkStep<T>) -> T {
    check_work(&step, FULL);
    match step.progress.unwrap() {
        InventoryBookmarkProgress::Ready(value) => value,
        InventoryBookmarkProgress::Deferred => panic!("fixture bookmark deferred with full grant"),
    }
}

fn deferred<T>(step: InventoryBookmarkStep<T>, budget: InventoryBudget) {
    check_work(&step, budget);
    assert!(matches!(
        step.progress,
        Ok(InventoryBookmarkProgress::Deferred)
    ));
}

fn rejected<T>(step: InventoryBookmarkStep<T>, kind: StoreErrorKind) {
    check_work(&step, FULL);
    let Err(error) = step.progress else {
        panic!("expected {kind:?} bookmark rejection");
    };
    assert_eq!(error.kind, kind, "{error:?}");
}

#[derive(PartialEq, Eq)]
enum Seen {
    Point(PointKey, Vec<u8>),
    Advanced,
}

impl Seen {
    fn to_json(&self) -> Json {
        match self {
            Self::Point(key, value) => json!([key.space as u8, key.key, value]),
            Self::Advanced => Json::Null,
        }
    }
}

fn walk(
    store: &SqliteStore,
    head: &Head,
    mut cursor: Option<LogicalInventoryCursor>,
    mut inspect: impl FnMut(usize, &Seen, &LogicalInventoryCursor),
) -> Vec<Json> {
    let mut seen = Vec::new();
    for _ in 0..1_000 {
        let step = store.logical_inventory_next(head, SOURCE, cursor.as_ref(), FULL);
        assert!(step.work.record_operations <= FULL.record_operations);
        assert!(step.work.logical_bytes <= FULL.logical_bytes);
        assert_eq!(step.work.fullscan_steps, 0);
        assert_eq!(step.work.sorts, 0);
        assert_eq!(step.work.autoindex_rows, 0);
        let (entry, next) = match step.progress.unwrap() {
            LogicalInventoryProgress::Point { cursor, key, value } => {
                (Seen::Point(key, value), cursor)
            }
            LogicalInventoryProgress::Advanced(cursor) => (Seen::Advanced, cursor),
            LogicalInventoryProgress::Exhausted => return seen,
            LogicalInventoryProgress::Deferred => panic!("fixture scan deferred with full grant"),
        };
        inspect(seen.len(), &entry, &next);
        seen.push(entry.to_json());
        cursor = Some(next);
    }
    panic!("fixture logical inventory did not terminate")
}

fn suffix(store: &SqliteStore, head: &Head, cursor: LogicalInventoryCursor) -> Vec<Json> {
    walk(store, head, Some(cursor), |_, _, _| {})
}

#[test]
#[ignore = "fresh-process entry for current logical inventory bookmarks"]
fn logical_bookmark_child() {
    let database = std::env::var_os("PIGIRON_LOGICAL_BOOKMARK_DB").unwrap();
    let directory = std::env::var_os("PIGIRON_LOGICAL_BOOKMARKS").unwrap();
    let directory = Path::new(&directory);
    let store = SqliteStore::open(database).unwrap();
    let head = store.snapshot().unwrap().unwrap();
    if std::env::var_os("PIGIRON_LOGICAL_BOOKMARK_STALE").is_some() {
        assert_eq!(head.revision, "later");
        let bytes = fs::read(directory.join("0")).unwrap();
        rejected(
            store.restore_logical_inventory_bookmark(&head, SOURCE, &bytes, FULL),
            StoreErrorKind::Stale,
        );
        assert_eq!(store.snapshot().unwrap(), Some(head));
        assert_eq!(store.work().written_records, 0);
        return;
    }
    let live = walk(&store, &head, None, |_, _, _| {});
    let expected: Vec<Json> =
        serde_json::from_slice(&fs::read(directory.join("full.json")).unwrap()).unwrap();
    assert_eq!(live, expected);
    let mut resumed = 0;
    for entry in fs::read_dir(directory).unwrap().map(Result::unwrap) {
        let filename = entry.file_name();
        let Some(index) = filename
            .to_str()
            .and_then(|name| name.parse::<usize>().ok())
        else {
            continue;
        };
        let bytes = fs::read(entry.path()).unwrap();
        rejected(
            store.restore_logical_inventory_bookmark(&head, REPLACEMENT, &bytes, FULL),
            StoreErrorKind::Stale,
        );
        // Reuse the same bookmark to prove that it has no hidden progress or open handle.
        for _ in 0..2 {
            let cursor =
                ready(store.restore_logical_inventory_bookmark(&head, SOURCE, &bytes, FULL));
            assert_eq!(
                ready(store.logical_inventory_bookmark(&head, SOURCE, &cursor, FULL)),
                bytes
            );
            assert_eq!(suffix(&store, &head, cursor), expected[index + 1..]);
        }
        resumed += 1;
    }
    assert_eq!(resumed, 7);
    assert_eq!(store.snapshot().unwrap(), Some(head));
    assert_eq!(store.work().written_records, 0);
}

#[test]
fn fresh_process_resumes_ranges_and_pack_slots_for_both_tuples() {
    fresh_process_resumes_ranges_and_pack_slots(PROFILE);
}

#[test]
fn profile_57_fresh_process_resumes_ranges_and_escaped_pack_slots_for_both_tuples() {
    fresh_process_resumes_ranges_and_pack_slots(ScriptProfile::BigIntObjects57);
}

#[test]
fn profile_58_consumer_fresh_process_resumes_ranges_and_escaped_pack_slots() {
    fresh_process_resumes_ranges_and_pack_slots(ScriptProfile::BigIntComparisons58);
}

#[test]
fn profile_61_consumer_fresh_process_resumes_ranges_and_escaped_pack_slots() {
    fresh_process_resumes_ranges_and_pack_slots(ScriptProfile::Json61);
}

#[test]
fn profile_58_base_has_no_logical_inventory_admission() {
    let fixture = cold::Fixture::new();
    let store = SqliteStore::open(fixture.path()).unwrap();
    let head = seed_for_profile(&store, false, ScriptProfile::BigIntComparisons58);
    let error = store
        .logical_inventory_next(&head, SOURCE, None, FULL)
        .progress
        .err()
        .unwrap();
    assert_eq!(error.kind, StoreErrorKind::UnsupportedFormat);
}

fn fresh_process_resumes_ranges_and_pack_slots(profile: ScriptProfile) {
    let admissions: &[bool] = match profile {
        ScriptProfile::BigIntComparisons58 | ScriptProfile::Json61 => &[true],
        _ => &[false, true],
    };
    for &enrolled in admissions {
        let fixture = cold::Fixture::new();
        let path = fixture.path();
        let directory = path.with_file_name("bookmarks");
        fs::create_dir(&directory).unwrap();
        let store = SqliteStore::open(&path).unwrap();
        let head = seed_for_profile(&store, enrolled, profile);
        let positions = [root(), mask(0, 0), mask(2, 0), mask(2, 17)];
        let mut captures = 0;
        let live = walk(&store, &head, None, |index, entry, cursor| {
            let expected = match entry {
                Seen::Point(key, _) if positions.contains(key) => {
                    let header = if *key == root() {
                        [3, 0, 1, 0]
                    } else if *key == mask(0, 0) {
                        [3, 2, 3, 0]
                    } else {
                        [3, 2, 2, 0]
                    };
                    Some(header)
                }
                // The collection spill is advanced without a logical point, as
                // are the two transitions between the three physical phases.
                Seen::Advanced => Some(match captures {
                    1 => [3, 1, 0, 0],
                    2 => [3, 1, 1, Space::Heap as u8],
                    3 => [3, 2, 0, 0],
                    _ => panic!("unexpected storage advance after {captures} captures"),
                }),
                _ => None,
            };
            if let Some(expected) = expected {
                let bytes = ready(store.logical_inventory_bookmark(&head, SOURCE, cursor, FULL));
                assert_eq!(&bytes[..4], HEADER);
                assert_eq!(&bytes[4..8], &expected);
                assert_eq!(&bytes[8..40], &SOURCE.0);
                if profile == ScriptProfile::Json61 {
                    check_exact_bookmark_grants(&store, &head, cursor, &bytes);
                }
                fs::write(directory.join(index.to_string()), bytes).unwrap();
                captures += 1;
            }
        });
        assert_eq!(captures, 7);
        let escape = live
            .iter()
            .position(|entry| *entry == Seen::Point(mask(2, 0), vec![]).to_json())
            .unwrap();
        assert_eq!(
            live[escape - 1],
            Seen::Point(mask(0, 0), vec![0, 0]).to_json()
        );
        assert_eq!(
            live[escape + 1],
            Seen::Point(mask(2, 17), vec![4, 5]).to_json()
        );
        assert!(directory.join((escape - 1).to_string()).is_file());
        assert!(directory.join(escape.to_string()).is_file());
        fs::write(
            directory.join("full.json"),
            serde_json::to_vec(&live).unwrap(),
        )
        .unwrap();
        drop(store);
        run_child(&path, &directory, false);
        let store = SqliteStore::open(&path).unwrap();
        assert_eq!(store.snapshot().unwrap(), Some(head.clone()));
        if matches!(
            profile,
            ScriptProfile::BigIntObjects57
                | ScriptProfile::BigIntComparisons58
                | ScriptProfile::Json61
        ) {
            let group = if enrolled {
                open_consumer(&store, &head, LINEAGE).unwrap()
            } else {
                store.begin(Some(&head.revision)).unwrap()
            };
            let later = publish(&store, group, "later");
            assert_eq!(later.format_version, head.format_version);
            let bytes = fs::read(directory.join("0")).unwrap();
            rejected(
                store.restore_logical_inventory_bookmark(&head, SOURCE, &bytes, FULL),
                StoreErrorKind::Stale,
            );
            drop(store);
            run_child(&path, &directory, true);
        }
    }
}

fn run_child(path: &Path, directory: &Path, stale: bool) {
    let mut command = Command::new(std::env::current_exe().unwrap());
    command
        .args(["--exact", "logical_bookmark_child", "--ignored"])
        .env("PIGIRON_LOGICAL_BOOKMARK_DB", path)
        .env("PIGIRON_LOGICAL_BOOKMARKS", directory);
    if stale {
        command.env("PIGIRON_LOGICAL_BOOKMARK_STALE", "1");
    }
    let child = command.output().unwrap();
    assert!(
        child.status.success() && String::from_utf8_lossy(&child.stdout).contains("1 passed"),
        "{}
{}",
        String::from_utf8_lossy(&child.stdout),
        String::from_utf8_lossy(&child.stderr),
    );
}

fn first_cursor(store: &SqliteStore, head: &Head) -> LogicalInventoryCursor {
    let LogicalInventoryProgress::Point { cursor, key, value } = store
        .logical_inventory_next(head, SOURCE, None, FULL)
        .progress
        .unwrap()
    else {
        panic!("empty-key root not returned");
    };
    assert_eq!(key, root());
    assert!(value.is_empty());
    cursor
}

fn short_of(work: pigiron::sqlite::InventoryWork) -> [InventoryBudget; 2] {
    [
        InventoryBudget {
            record_operations: work.record_operations - 1,
            ..FULL
        },
        InventoryBudget {
            logical_bytes: work.logical_bytes - 1,
            ..FULL
        },
    ]
}

fn exact(work: pigiron::sqlite::InventoryWork) -> InventoryBudget {
    InventoryBudget {
        record_operations: work.record_operations,
        logical_bytes: work.logical_bytes,
    }
}

fn check_exact_bookmark_grants(
    store: &SqliteStore,
    head: &Head,
    cursor: &LogicalInventoryCursor,
    bytes: &[u8],
) {
    let capture = store.logical_inventory_bookmark(head, SOURCE, cursor, FULL);
    let restore = store.restore_logical_inventory_bookmark(head, SOURCE, bytes, FULL);
    assert_eq!(capture.work.record_operations, 10);
    assert_eq!(restore.work.record_operations, 10);
    assert_eq!(
        ready(store.logical_inventory_bookmark(head, SOURCE, cursor, exact(capture.work))),
        bytes
    );
    let restored =
        ready(store.restore_logical_inventory_bookmark(head, SOURCE, bytes, exact(restore.work)));
    assert_eq!(
        ready(store.logical_inventory_bookmark(head, SOURCE, &restored, exact(capture.work))),
        bytes
    );
    for budget in short_of(capture.work) {
        let attempt = store.logical_inventory_bookmark(head, SOURCE, cursor, budget);
        check_work(&attempt, budget);
        assert!(matches!(
            attempt.progress,
            Ok(InventoryBookmarkProgress::Deferred)
        ));
    }
    for budget in short_of(restore.work) {
        let attempt = store.restore_logical_inventory_bookmark(head, SOURCE, bytes, budget);
        check_work(&attempt, budget);
        assert!(matches!(
            attempt.progress,
            Ok(InventoryBookmarkProgress::Deferred)
        ));
    }
}

#[test]
fn bookmark_budget_preflights_framing_and_retries_both_directions() {
    let fixture = cold::Fixture::new();
    let store = SqliteStore::open(fixture.path()).unwrap();
    let head = seed(&store, false);
    let cursor = first_cursor(&store, &head);
    for budget in [
        InventoryBudget {
            record_operations: 0,
            ..FULL
        },
        InventoryBudget {
            logical_bytes: 0,
            ..FULL
        },
    ] {
        let capture = store.logical_inventory_bookmark(&head, SOURCE, &cursor, budget);
        assert_eq!(capture.work, Default::default());
        deferred(capture, budget);
        let restore = store.restore_logical_inventory_bookmark(&head, SOURCE, b"bad", budget);
        assert_eq!(restore.work, Default::default());
        deferred(restore, budget);
    }

    let capture = store.logical_inventory_bookmark(&head, SOURCE, &cursor, FULL);
    let capture_work = capture.work;
    let bytes = ready(capture);
    for budget in short_of(capture_work) {
        deferred(
            store.logical_inventory_bookmark(&head, SOURCE, &cursor, budget),
            budget,
        );
    }

    let restore = store.restore_logical_inventory_bookmark(&head, SOURCE, &bytes, FULL);
    let restore_work = restore.work;
    let restored = ready(restore);
    let mut bad = bytes.clone();
    bad[3] = 255;
    for budget in short_of(restore_work) {
        deferred(
            store.restore_logical_inventory_bookmark(&head, SOURCE, &bytes, budget),
            budget,
        );
        deferred(
            store.restore_logical_inventory_bookmark(&head, SOURCE, &bad, budget),
            budget,
        );
    }
    let rejected_restore = store.restore_logical_inventory_bookmark(&head, SOURCE, &bad, FULL);
    assert_eq!(rejected_restore.work, restore_work);
    rejected(rejected_restore, StoreErrorKind::Corrupt);
    assert_eq!(capture_work.record_operations, 10);
    assert_eq!(restore_work.record_operations, 10);
    assert_eq!(capture_work.logical_bytes, restore_work.logical_bytes);

    // A well-framed, in-range position is a hint. Its key width affects the
    // grant without requiring either the input or the skipped prefix to exist.
    let long = replace_field(&bytes, 5, &[0xff; 16 * 1024]);
    let long_restore = store.restore_logical_inventory_bookmark(&head, SOURCE, &long, FULL);
    let long_work = long_restore.work;
    let long_cursor = ready(long_restore);
    assert_eq!(
        long_work.logical_bytes - restore_work.logical_bytes,
        2 * (long.len() - bytes.len()) as u64,
    );
    let long_capture = store.logical_inventory_bookmark(&head, SOURCE, &long_cursor, FULL);
    assert_eq!(long_capture.work.logical_bytes, long_work.logical_bytes);
    assert_eq!(ready(long_capture), long);
    for budget in short_of(long_work) {
        deferred(
            store.restore_logical_inventory_bookmark(&head, SOURCE, &long, budget),
            budget,
        );
        deferred(
            store.logical_inventory_bookmark(&head, SOURCE, &long_cursor, budget),
            budget,
        );
    }

    assert_eq!(
        suffix(&store, &head, cursor),
        suffix(&store, &head, restored)
    );
}

fn replace_field(bytes: &[u8], index: usize, replacement: &[u8]) -> Vec<u8> {
    // Six length prefixes follow the fixed header. Locate a field independently
    // by consuming all the preceding widths and replace only that field.
    assert!(index < 6);
    let mut offset = 40;
    for field in 0..=index {
        let width = u64::from_be_bytes(bytes[offset..offset + 8].try_into().unwrap()) as usize;
        let end = offset + 8 + width;
        if field == index {
            let mut changed = bytes[..offset].to_vec();
            changed.extend_from_slice(&(replacement.len() as u64).to_be_bytes());
            changed.extend_from_slice(replacement);
            changed.extend_from_slice(&bytes[end..]);
            return changed;
        }
        offset = end;
    }
    unreachable!("field in bookmark")
}

#[test]
fn bad_framing_and_previous_bookmark_version_cannot_restore() {
    let fixture = cold::Fixture::new();
    let store = SqliteStore::open(fixture.path()).unwrap();
    let head = seed(&store, true);
    let cursor = first_cursor(&store, &head);
    let bytes = ready(store.logical_inventory_bookmark(&head, SOURCE, &cursor, FULL));
    for end in 0..bytes.len() {
        rejected(
            store.restore_logical_inventory_bookmark(&head, SOURCE, &bytes[..end], FULL),
            StoreErrorKind::Corrupt,
        );
    }

    let mut trailing = bytes.clone();
    trailing.push(0);
    let mut oversized = bytes.clone();
    oversized[40..48].fill(255);
    for invalid in [
        trailing,
        oversized,
        replace_field(&bytes, 0, b""),
        replace_field(&bytes, 1, b"not-a-format"),
        replace_field(&bytes, 2, b""),
        replace_field(&bytes, 3, b"00"),
    ] {
        rejected(
            store.restore_logical_inventory_bookmark(&head, SOURCE, &invalid, FULL),
            StoreErrorKind::Corrupt,
        );
    }
    for (offset, value) in [
        (0, b'X'),
        (3, 1),
        (3, 3),
        (4, 255),
        (5, 3),
        (6, 0),
        (6, 3),
        (7, 255),
    ] {
        let mut invalid = bytes.clone();
        invalid[offset] = value;
        // For variant-zero make the selector nonzero. The empty root key is
        // otherwise enough to encode a well-formed range start.
        if offset == 6 && value == 0 {
            invalid[7] = 1;
        }
        rejected(
            store.restore_logical_inventory_bookmark(&head, SOURCE, &invalid, FULL),
            StoreErrorKind::Corrupt,
        );
    }

    let old_fixture = cold::Fixture::new();
    let historical = SqliteStore::open(old_fixture.path()).unwrap();
    let mut group = historical.begin(None).unwrap();
    group.enable_object_methods_format().unwrap();
    group.stage_group(&[Change::Put(root(), vec![0])]).unwrap();
    let old_head = publish(&historical, group, "old");
    let pigiron::sqlite::InventoryProgress::Point { cursor, .. } = historical
        .inventory_next(&old_head, None, FULL)
        .progress
        .unwrap()
    else {
        panic!("historical comparison fixture missing root");
    };
    let old_bytes = ready(historical.inventory_bookmark(&old_head, SOURCE, &cursor, FULL));
    rejected(
        store.restore_logical_inventory_bookmark(&head, SOURCE, &old_bytes, FULL),
        StoreErrorKind::Corrupt,
    );
    rejected(
        historical.restore_inventory_bookmark(&old_head, SOURCE, &bytes, FULL),
        StoreErrorKind::Corrupt,
    );
}

#[test]
fn restore_binds_the_token_absolute_path_and_complete_head() {
    let fixture = cold::Fixture::new();
    let path = fixture.path();
    let store = SqliteStore::open(&path).unwrap();
    let head = seed(&store, true);
    let cursor = first_cursor(&store, &head);
    let bytes = ready(store.logical_inventory_bookmark(&head, SOURCE, &cursor, FULL));

    for (field, replacement) in [
        (0, b"/a/different/database.sqlite".as_slice()),
        (1, b"56".as_slice()),
        (2, b"stale-revision".as_slice()),
        (3, b"9999".as_slice()),
        (4, b"other-consumer".as_slice()),
    ] {
        let changed = replace_field(&bytes, field, replacement);
        rejected(
            store.restore_logical_inventory_bookmark(&head, SOURCE, &changed, FULL),
            StoreErrorKind::Stale,
        );
    }
    let mut old_layout = bytes.clone();
    old_layout[4] = 2;
    rejected(
        store.restore_logical_inventory_bookmark(&head, SOURCE, &old_layout, FULL),
        StoreErrorKind::Stale,
    );
    rejected(
        store.logical_inventory_bookmark(&head, REPLACEMENT, &cursor, FULL),
        StoreErrorKind::Stale,
    );

    let copy_path = path.with_file_name("copy.sqlite");
    store.backup(&copy_path).unwrap();
    let copy = SqliteStore::open(&copy_path).unwrap();
    assert_eq!(copy.snapshot().unwrap(), Some(head.clone()));
    rejected(
        copy.restore_logical_inventory_bookmark(&head, SOURCE, &bytes, FULL),
        StoreErrorKind::Stale,
    );
    drop(copy);

    let later = publish(&store, store.begin(Some(&head.revision)).unwrap(), "later");
    for expected in [&head, &later] {
        rejected(
            store.restore_logical_inventory_bookmark(expected, SOURCE, &bytes, FULL),
            StoreErrorKind::Stale,
        );
        rejected(
            store.logical_inventory_bookmark(expected, SOURCE, &cursor, FULL),
            StoreErrorKind::Stale,
        );
    }
    drop(store);
    fs::rename(&path, path.with_file_name("detached.sqlite")).unwrap();
    fs::rename(&copy_path, &path).unwrap();
    let replaced = SqliteStore::open(path).unwrap();
    assert_eq!(replaced.snapshot().unwrap(), Some(head.clone()));
    rejected(
        replaced.restore_logical_inventory_bookmark(&head, REPLACEMENT, &bytes, FULL),
        StoreErrorKind::Stale,
    );
}

#[test]
fn a_well_framed_in_pack_hint_has_no_occupancy_or_route_proof() {
    let fixture = cold::Fixture::new();
    let store = SqliteStore::open(fixture.path()).unwrap();
    let head = seed(&store, false);
    let mut within = None;
    walk(&store, &head, None, |_, entry, cursor| {
        if matches!(entry, Seen::Point(key, _) if *key == mask(0, 0)) {
            within = Some(ready(
                store.logical_inventory_bookmark(&head, SOURCE, cursor, FULL),
            ));
        }
    });
    let within = within.unwrap();
    assert_eq!(&within[4..8], &[3, 2, 3, 0]);

    let mut empty_slot = within.clone();
    empty_slot[7] = 1;
    let restored =
        ready(store.restore_logical_inventory_bookmark(&head, SOURCE, &empty_slot, FULL));
    let next = store.logical_inventory_next(&head, SOURCE, Some(&restored), FULL);
    assert!(matches!(next.progress, Err(error) if error.kind == StoreErrorKind::Corrupt));

    let mut final_slot = within.clone();
    final_slot[7] = 15;
    for invalid in [
        final_slot,
        replace_field(&within, 5, &mask(2, 17).key),
        replace_field(&within, 5, &mask(2, 0).key),
    ] {
        rejected(
            store.restore_logical_inventory_bookmark(&head, SOURCE, &invalid, FULL),
            StoreErrorKind::Corrupt,
        );
    }
    let ordinary =
        ready(store.logical_inventory_bookmark(&head, SOURCE, &first_cursor(&store, &head), FULL));
    let mut wrong_route = replace_field(&ordinary, 5, &mask(0, 0).key);
    wrong_route[7] = Space::Heap as u8;
    rejected(
        store.restore_logical_inventory_bookmark(&head, SOURCE, &wrong_route, FULL),
        StoreErrorKind::Corrupt,
    );
    assert_eq!(store.snapshot().unwrap(), Some(head));
}
