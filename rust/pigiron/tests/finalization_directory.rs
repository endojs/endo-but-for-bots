//! Exact-view directory checks against independently specified logical points.
#![forbid(unsafe_code)]
#![cfg(all(
    feature = "native-sqlite",
    feature = "gc-queries",
    not(target_arch = "wasm32")
))]

use pigiron::{
    sqlite::SqliteStore,
    store::{
        finalization_inventory::{
            directory_budget, Budget, DirectoryProgress, DirectoryStep,
            FinalizationInventorySource, InventoryDirectory, InventoryResult, LookupProgress,
        },
        Change, MemoryStore, NextHead, PointKey, Publication, Space, Store, StoreGroup,
        FINALIZATION_CELLS_FORMAT,
    },
};

#[allow(dead_code)]
#[path = "support/cold.rs"]
mod cold;

const NONE: Budget = Budget {
    record_operations: 0,
    logical_bytes: 0,
};
const SHORT: Budget = Budget {
    record_operations: 1,
    logical_bytes: 1,
};

fn point(space: Space, key: &[u8]) -> PointKey {
    PointKey {
        space,
        key: key.to_vec(),
    }
}

fn apply(group: &mut impl StoreGroup, changes: &[Change]) {
    group.begin_delivery().unwrap();
    group.stage(changes, &[]).unwrap();
    group.finish_delivery().unwrap();
}

fn seed(group: &mut impl StoreGroup, rows: &[(PointKey, Vec<u8>)]) {
    group.enable_finalization_cells_format().unwrap();
    let changes: Vec<_> = rows
        .iter()
        .map(|(key, value)| Change::Put(key.clone(), value.clone()))
        .collect();
    apply(group, &changes);
}

fn publish(group: impl StoreGroup) {
    let outcome = group.commit(
        NextHead {
            revision: "seed".into(),
            format_version: FINALIZATION_CELLS_FORMAT.into(),
            consumer: Vec::new(),
        },
        &[],
    );
    assert!(matches!(outcome, Publication::Committed(_)), "{outcome:?}");
}

fn checked<T>(step: DirectoryStep<T>, budget: Budget) -> T {
    assert!(step.work.record_operations <= budget.record_operations);
    assert!(step.work.logical_bytes <= budget.logical_bytes);
    step.outcome.unwrap()
}

fn assert_directory(
    source: &impl FinalizationInventorySource,
    mut directory: InventoryDirectory<'_>,
    rows: &[(PointKey, Vec<u8>)],
) {
    let missing = point(Space::Code, b"b");
    let max_key = rows
        .iter()
        .map(|(key, _)| key.key.len())
        .chain([missing.key.len()])
        .max()
        .unwrap() as u64;
    let max_value = rows.iter().map(|(_, value)| value.len()).max().unwrap_or(0) as u64;
    let budget = directory_budget(max_key, max_value).unwrap();

    assert!(matches!(
        checked(directory.lookup(&missing, max_value, budget), budget),
        LookupProgress::Incomplete
    ));
    let step = directory.advance(NONE);
    assert_eq!(step.work.record_operations, 0);
    assert_eq!(step.work.logical_bytes, 0);
    assert!(matches!(checked(step, NONE), DirectoryProgress::Deferred));

    let first = source.next_point(None, budget);
    assert!(matches!(
        first.outcome.unwrap(),
        InventoryResult::Point { .. } | InventoryResult::Exhausted
    ));
    // A grant that covers the full source step can still run out before
    // scratch accepts the transition, including an empty-image transition.
    let source_only = Budget {
        record_operations: first.work.record_operations + 1,
        logical_bytes: first.work.logical_bytes + 1,
    };
    let step = directory.advance(source_only);
    assert_eq!(step.work.record_operations, source_only.record_operations);
    assert!(matches!(
        checked(step, source_only),
        DirectoryProgress::Deferred
    ));
    for (expected_key, expected_value) in rows {
        assert!(matches!(
            checked(directory.advance(SHORT), SHORT),
            DirectoryProgress::Deferred
        ));
        let DirectoryProgress::Point { key, value } = checked(directory.advance(budget), budget)
        else {
            panic!("directory lost point {expected_key:?} after a deferred step");
        };
        assert_eq!(&key, expected_key);
        assert_eq!(&value, expected_value);
    }
    // Even the last point cannot certify a miss before the exhaustion transition.
    assert!(matches!(
        checked(directory.lookup(&missing, max_value, budget), budget),
        LookupProgress::Incomplete
    ));
    for _ in 0..2 {
        assert!(matches!(
            checked(directory.advance(budget), budget),
            DirectoryProgress::Exhausted
        ));
    }
    assert!(matches!(
        checked(directory.lookup(&missing, 0, budget), budget),
        LookupProgress::Absent
    ));
    let deleted = point(Space::Root, b"b");
    if !rows.iter().any(|(key, _)| key == &deleted) {
        assert!(matches!(
            checked(directory.lookup(&deleted, 0, budget), budget),
            LookupProgress::Absent
        ));
    }
    for (key, value) in rows {
        let width = value.len() as u64;
        if width > 0 {
            let wide = directory.lookup(key, width - 1, budget);
            let metadata_grant = Budget {
                record_operations: wide.work.record_operations,
                logical_bytes: wide.work.logical_bytes,
            };
            assert!(matches!(
                checked(wide, budget),
                LookupProgress::TooWide { value_bytes } if value_bytes == width
            ));
            assert!(matches!(
                checked(directory.lookup(key, width, metadata_grant), metadata_grant),
                LookupProgress::Deferred
            ));
        }
        assert!(matches!(
            checked(directory.lookup(key, width, SHORT), SHORT),
            LookupProgress::Deferred
        ));
        assert!(matches!(
            checked(directory.lookup(key, width, budget), budget),
            LookupProgress::Point(found) if &found == value
        ));
    }
}

#[test]
fn directory_tracks_sealed_width_changes_and_rollback_on_each_writer() {
    let fixture = cold::Fixture::new();
    let path = fixture.path();
    let sqlite = SqliteStore::open_finalization_cells(&path).unwrap();
    let memory = MemoryStore::new();

    // The wide key occurs immediately before a point in another namespace.
    // Looking up that point must allow the recorded wide predecessor.
    let overwritten = point(Space::Root, b"a");
    let deleted = point(Space::Root, b"b");
    let wide = point(Space::Root, &vec![b'z'; 8_192]);
    let other_space = point(Space::Execution, b"b");
    let inserted = point(Space::Root, b"c");
    let committed = vec![
        (overwritten.clone(), vec![1]),
        (deleted.clone(), vec![2]),
        (wide.clone(), vec![3; 4_096]),
        (other_space.clone(), vec![4]),
    ];
    let edited = vec![
        (overwritten.clone(), vec![5; 257]),
        (inserted.clone(), Vec::new()),
        (wide, vec![3; 4_096]),
        (other_space, vec![4]),
    ];
    let changes = [
        Change::Put(overwritten.clone(), vec![5; 257]),
        Change::Delete(deleted),
        Change::Put(inserted, Vec::new()),
    ];

    macro_rules! exercise {
        ($store:expr) => {{
            let mut group = $store.begin(None).unwrap();
            seed(&mut group, &committed);
            {
                let source = group.finalization_inventory().unwrap();
                assert_directory(&source, source.directory().unwrap(), &committed);
            }
            publish(group);

            let mut group = $store.begin(Some("seed")).unwrap();
            apply(&mut group, &changes);
            group.begin_delivery().unwrap();
            group
                .stage(&[Change::Delete(overwritten.clone())], &[])
                .unwrap();
            assert!(group.finalization_inventory().is_err());
            group.discard_delivery().unwrap();

            let keys: Vec<_> = edited.iter().map(|(key, _)| key.clone()).collect();
            let expected: Vec<_> = edited
                .iter()
                .map(|(_, value)| Some(value.clone()))
                .collect();
            assert_eq!(group.read(&keys).unwrap(), expected);
            {
                let source = group.finalization_inventory().unwrap();
                assert_directory(&source, source.directory().unwrap(), &edited);
            }
            group.discard().unwrap();
        }};
    }
    exercise!(memory);
    exercise!(sqlite);

    drop(sqlite);
    let sqlite = SqliteStore::open_finalization_cells(&path).unwrap();
    let sql_group = sqlite.begin(Some("seed")).unwrap();
    let mem_group = memory.begin(Some("seed")).unwrap();
    let sql_source = sql_group.finalization_inventory().unwrap();
    let mem_source = mem_group.finalization_inventory().unwrap();
    assert_directory(&sql_source, sql_source.directory().unwrap(), &committed);
    assert_directory(&mem_source, mem_source.directory().unwrap(), &committed);
}

#[test]
fn empty_directories_require_exhaustion_and_budget_bounds_do_not_wrap() {
    assert!(directory_budget(0, 0).is_some());
    assert!(directory_budget(u64::MAX, 0).is_none());
    assert!(directory_budget(0, u64::MAX).is_none());

    let fixture = cold::Fixture::new();
    let sqlite = SqliteStore::open_finalization_cells(&fixture.path()).unwrap();
    let memory = MemoryStore::new();
    let mut sql_group = sqlite.begin(None).unwrap();
    let mut mem_group = memory.begin(None).unwrap();
    sql_group.enable_finalization_cells_format().unwrap();
    mem_group.enable_finalization_cells_format().unwrap();
    let sql_source = sql_group.finalization_inventory().unwrap();
    let mem_source = mem_group.finalization_inventory().unwrap();
    assert_directory(&sql_source, sql_source.directory().unwrap(), &[]);
    assert_directory(&mem_source, mem_source.directory().unwrap(), &[]);
}
