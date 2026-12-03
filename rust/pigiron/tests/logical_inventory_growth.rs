//! Point enumeration locality across commits to the same native checkpoint.
#![forbid(unsafe_code)]
#![cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]

use pigiron::{
    sqlite::{
        InventoryBudget, InventorySourceId, InventoryWork, LogicalInventoryCursor,
        LogicalInventoryProgress, SqliteStore,
    },
    store::{Change, Head, NextHead, PointKey, Publication, Space, StoreGroup},
    vm::create_array_prototype_to_string_compartment,
};

#[allow(dead_code)]
#[path = "support/cold.rs"]
mod cold;

const SOURCE: InventorySourceId = InventorySourceId([19; 32]);
const GRANT: InventoryBudget = InventoryBudget {
    record_operations: 12,
    logical_bytes: 64 * 1024,
};

fn heap(key: Vec<u8>) -> PointKey {
    PointKey {
        space: Space::Heap,
        key,
    }
}

fn publish(group: impl StoreGroup, revision: &str) {
    let head = NextHead {
        revision: revision.into(),
        format_version: group.checkpoint_format().into(),
        consumer: vec![],
    };
    assert!(matches!(group.commit(head, &[]), Publication::Committed(_)));
}

fn first_heap_point(
    store: &SqliteStore,
    head: &Head,
) -> (LogicalInventoryCursor, Vec<InventoryWork>) {
    let mut cursor = None;
    let mut prefix = Vec::new();
    loop {
        let step = store.logical_inventory_next(head, SOURCE, cursor.as_ref(), GRANT);
        assert!(step.work.record_operations <= GRANT.record_operations);
        assert!(step.work.logical_bytes <= GRANT.logical_bytes);
        assert_eq!(
            (
                step.work.fullscan_steps,
                step.work.sorts,
                step.work.autoindex_rows
            ),
            (0, 0, 0)
        );
        prefix.push(step.work);
        cursor = Some(match step.progress.unwrap() {
            LogicalInventoryProgress::Point { cursor, key, value } if key.space == Space::Heap => {
                assert!(key.key.is_empty());
                assert_eq!(value, [7, 0, 9]);
                return (cursor, prefix);
            }
            LogicalInventoryProgress::Point { cursor, key, .. } => {
                assert_eq!(key.space, Space::Root);
                cursor
            }
            LogicalInventoryProgress::Advanced(cursor) => cursor,
            _ => panic!("expected progress toward the first Heap point"),
        });
    }
}

// check: RECLAIM-BOUNDS-1, RECLAIM-COMPAT-1
#[test]
fn unrelated_growth_preserves_bounded_work_until_the_large_value_is_selected() {
    let fixture = cold::Fixture::new();
    let path = fixture.path();
    let store = SqliteStore::open(&path).unwrap();
    let mut seed = store.begin(None).unwrap();
    create_array_prototype_to_string_compartment(&mut seed, 1, &[]).unwrap();
    seed.stage_group(&[Change::Put(heap(vec![]), vec![7, 0, 9])])
        .unwrap();
    publish(seed, "v1");
    let before = store.snapshot().unwrap().unwrap();
    let (_, small) = first_heap_point(&store, &before);
    let mut growth = store.begin(Some(&before.revision)).unwrap();
    let rows = (0..4096u32)
        .map(|i| {
            let mut key = vec![0xfe];
            key.extend(i.to_be_bytes());
            Change::Put(heap(key), vec![1])
        })
        .collect::<Vec<_>>();
    growth.stage_group(&rows).unwrap();
    let large_key = heap(vec![0]);
    let length = 1 << 20;
    // The two native Set keys share a representative. The second value must spill.
    let set_mask = |depth: u8| {
        heap(
            [
                &[0x1a][..],
                &1000u64.to_be_bytes(),
                &71u64.to_be_bytes(),
                &[depth],
                &0u64.to_be_bytes(),
            ]
            .concat(),
        )
    };
    growth
        .stage_group(&[
            Change::Put(large_key.clone(), vec![0xa7; length]),
            Change::Put(set_mask(0), vec![0, 0]),
            Change::Put(set_mask(1), vec![0x32; length]),
        ])
        .unwrap();
    publish(growth, "v2");
    drop(store);

    let store = SqliteStore::open(path).unwrap();
    let after = store.snapshot().unwrap().unwrap();
    let (cursor, large) = first_heap_point(&store, &after);
    assert_eq!(small, large, "prefix work changed with unrelated storage");
    let short = store.logical_inventory_next(&after, SOURCE, Some(&cursor), GRANT);
    assert!(matches!(
        short.progress.unwrap(),
        LogicalInventoryProgress::Deferred
    ));
    assert!(short.work.logical_bytes <= GRANT.logical_bytes);
    let sufficient = InventoryBudget {
        logical_bytes: GRANT.logical_bytes + length as u64,
        ..GRANT
    };
    let exact = store.logical_inventory_next(&after, SOURCE, Some(&cursor), sufficient);
    let LogicalInventoryProgress::Point { key, value, .. } = exact.progress.unwrap() else {
        panic!("deferred position failed to produce the selected one-MiB point")
    };
    assert_eq!(key, large_key);
    assert_eq!(value.len(), length);
    assert!(value.iter().all(|byte| *byte == 0xa7));
    assert_eq!(
        (
            exact.work.fullscan_steps,
            exact.work.sorts,
            exact.work.autoindex_rows
        ),
        (0, 0, 0)
    );
}
