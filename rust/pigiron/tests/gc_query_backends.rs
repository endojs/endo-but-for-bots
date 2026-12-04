//! Exercise the same GC range queries through the portable development interface.
#![forbid(unsafe_code)]
#![cfg(all(feature = "gc-queries", not(target_arch = "wasm32")))]

use pigiron::store::{
    gc_queries::{
        Binding, Budget, PinError, PinProgress, SnapshotId, WeakPointProgress, WeakPointSource,
        WeakPrefix,
    },
    Change, Head, MemoryStore, NextHead, PointKey, Publication, Space, Store, StoreGroup,
    WEAK_COLLECTIONS_FORMAT,
};

const VIEW: Binding = Binding {
    source: SnapshotId([7; 32]),
    scratch: SnapshotId([42; 32]),
};
const FULL: Budget = Budget {
    record_operations: 100,
    logical_bytes: 1_000_000,
};

fn put(space: Space, key: Vec<u8>, bytes: Vec<u8>) -> Change {
    Change::Put(PointKey { space, key }, bytes)
}

fn key(prefix: u8, owner: u64, object: u64) -> Vec<u8> {
    [
        &[prefix][..],
        &owner.to_be_bytes(),
        &[6],
        &object.to_be_bytes(),
    ]
    .concat()
}

fn seed<S: Store>(store: &S) -> Head {
    let mut group = store.begin(None).unwrap();
    group.enable_weak_collections_format().unwrap();
    let mut changes = vec![put(
        Space::Allocation,
        b"object".to_vec(),
        4_u64.to_be_bytes().to_vec(),
    )];
    for (id, brand) in [(1_u64, 0x25), (2, 0x26), (3, 1), (4, 1)] {
        changes.push(put(
            Space::Heap,
            [&[1][..], &id.to_be_bytes()].concat(),
            vec![brand],
        ));
    }
    // Deliberately insert the later key first. Keys and payloads are valid guest records.
    for target in [4_u64, 3] {
        let payload = [&[6][..], &target.to_be_bytes()].concat();
        changes.push(put(
            Space::Heap,
            key(0x1c, 1, target),
            9_u32.to_be_bytes().to_vec(),
        ));
        changes.push(put(Space::Heap, key(0x1d, 1, target), payload));
    }
    changes.push(put(Space::Heap, key(0x1e, 2, 4), vec![1]));
    group.stage_group(&changes).unwrap();
    assert!(matches!(
        group.commit(
            NextHead {
                revision: "base".into(),
                format_version: WEAK_COLLECTIONS_FORMAT.into(),
                consumer: vec![],
            },
            &[]
        ),
        Publication::Committed(_)
    ));
    store.snapshot().unwrap().unwrap()
}

fn verify_indexed_reads(pin: &mut dyn WeakPointSource) {
    assert_eq!(pin.establish_pin(VIEW, FULL).0, Ok(PinProgress::Pinned));
    for (prefix, family, owner, targets) in [
        (WeakPrefix::MapMembership, 0x1c, 1, &[3_u64, 4][..]),
        (WeakPrefix::MapValue, 0x1d, 1, &[3, 4][..]),
        (WeakPrefix::SetMembership, 0x1e, 2, &[4][..]),
    ] {
        let mut after = None::<Vec<u8>>;
        for target in targets {
            let (deferred, spent) =
                pin.next_weak_point(VIEW, prefix, after.as_deref(), Budget::default());
            assert_eq!(deferred, Ok(WeakPointProgress::Deferred));
            assert_eq!(spent, Budget::default());
            let (result, work) = pin.next_weak_point(VIEW, prefix, after.as_deref(), FULL);
            let WeakPointProgress::Point(row) = result.unwrap() else {
                panic!("missing weak row");
            };
            assert!(work.record_operations > 0 && work.record_operations <= FULL.record_operations);
            assert!(work.logical_bytes > 0 && work.logical_bytes <= FULL.logical_bytes);
            assert_eq!(row.key, key(family, owner, *target));
            let payload = (prefix == WeakPrefix::MapMembership)
                .then(|| [&[6][..], &target.to_be_bytes()].concat());
            assert_eq!(row.map_value, payload);
            after = Some(row.key);
        }
        assert_eq!(
            pin.next_weak_point(VIEW, prefix, after.as_deref(), FULL).0,
            Ok(WeakPointProgress::End)
        );
    }
    let other = Binding {
        scratch: SnapshotId([23; 32]),
        ..VIEW
    };
    assert_eq!(
        pin.next_weak_point(other, WeakPrefix::MapValue, None, FULL)
            .0,
        Err(PinError::Stale)
    );
    pin.release();
    assert_eq!(
        pin.next_weak_point(VIEW, WeakPrefix::MapValue, None, FULL)
            .0,
        Err(PinError::Stale)
    );
}

#[test]
fn memory_exposes_ordered_bounded_gc_queries() {
    let store = MemoryStore::new();
    let head = seed(&store);
    verify_indexed_reads(&mut store.weak_point_source(VIEW, head));
}

#[test]
fn memory_pins_follow_the_publication_outcome() {
    use pigiron::store::memory::MemoryFault;

    let store = MemoryStore::new();
    let head = seed(&store);
    let mut pin = store.weak_point_source(VIEW, head.clone());
    assert_eq!(pin.establish_pin(VIEW, FULL).0, Ok(PinProgress::Pinned));

    for publish in [false, true] {
        let group = store.begin(Some(&head.revision)).unwrap();
        store.inject_fault(MemoryFault::PendingPublication);
        let result = group.commit(
            NextHead {
                revision: "next".into(),
                format_version: WEAK_COLLECTIONS_FORMAT.into(),
                consumer: vec![],
            },
            &[],
        );
        assert!(matches!(result, Publication::Indeterminate(_)));
        assert!(matches!(
            pin.next_weak_point(VIEW, WeakPrefix::SetMembership, None, FULL)
                .0,
            Ok(WeakPointProgress::Point(_))
        ));
        assert!(store.settle_pending(publish));
        let observed = pin
            .next_weak_point(VIEW, WeakPrefix::SetMembership, None, FULL)
            .0;
        if publish {
            assert_eq!(observed, Err(PinError::Stale));
        } else {
            assert!(matches!(observed, Ok(WeakPointProgress::Point(_))));
        }
    }
}

#[cfg(feature = "native-sqlite")]
#[allow(dead_code)]
#[path = "support/cold.rs"]
mod cold;

#[cfg(feature = "native-sqlite")]
#[test]
fn sqlite_exposes_the_same_ordered_queries() {
    use pigiron::sqlite::{weak_incidence_pin::SourcePin, SqliteStore};
    let fixture = cold::Fixture::new();
    let store = SqliteStore::open_weak_collections(fixture.path()).unwrap();
    let head = seed(&store);
    verify_indexed_reads(&mut SourcePin::new(&store, VIEW, head));
}

#[cfg(feature = "native-sqlite")]
#[test]
fn sqlite_gc_queries_see_the_pre_delivery_state_without_publishing_it() {
    use pigiron::sqlite::{weak_incidence_pin::SourcePin, SqliteStore};

    let fixture = cold::Fixture::new();
    let store = SqliteStore::open_weak_collections(fixture.path()).unwrap();
    let committed = seed(&store);
    let reader = SqliteStore::open(fixture.path()).unwrap();
    let mut group = store.begin(Some(&committed.revision)).unwrap();

    let entry = |id| PointKey {
        space: Space::Heap,
        key: key(0x1e, 2, id),
    };
    group.begin_delivery().unwrap();
    assert!(group.staged_weak_read().is_err());
    group
        .stage(
            &[Change::Delete(entry(4)), Change::Put(entry(3), vec![1])],
            &[],
        )
        .unwrap();
    group.finish_delivery().unwrap();

    for discard_second in [false, true] {
        if discard_second {
            group.begin_delivery().unwrap();
            group
                .stage(
                    &[Change::Delete(entry(3)), Change::Put(entry(4), vec![1])],
                    &[],
                )
                .unwrap();
            group.discard_delivery().unwrap();
        }
        let view = group.staged_weak_read().unwrap();
        let mut range = view.weak_range(WeakPrefix::SetMembership);
        assert_eq!(
            range.next(Budget::default()).0,
            Ok(WeakPointProgress::Deferred)
        );
        let WeakPointProgress::Point(row) = range.next(FULL).0.unwrap() else {
            panic!("missing staged entry");
        };
        assert_eq!(row.key, entry(3).key);
        assert_eq!(range.next(FULL).0, Ok(WeakPointProgress::End));
    }

    // Another connection can inspect the original head throughout the writer's group.
    assert_eq!(reader.snapshot().unwrap(), Some(committed.clone()));
    let mut original = SourcePin::new(&reader, VIEW, committed.clone());
    assert_eq!(
        original.establish_pin(VIEW, FULL).0,
        Ok(PinProgress::Pinned)
    );
    let WeakPointProgress::Point(row) = original
        .next_weak_point(VIEW, WeakPrefix::SetMembership, None, FULL)
        .0
        .unwrap()
    else {
        panic!("missing committed entry");
    };
    assert_eq!(row.key, entry(4).key);
    group.discard().unwrap();
    assert_eq!(store.snapshot().unwrap(), Some(committed));
}

#[cfg(feature = "native-sqlite")]
#[test]
fn sqlite_gc_seeks_past_staged_deletions_without_walking_the_deleted_range() {
    use pigiron::sqlite::SqliteStore;

    // Create a real committed WeakSet, then mask its entire prefix through the
    // normal delivery savepoint. Only the last added membership survives.
    fn measure(deleted: u64) -> (u64, u64) {
        let fixture = cold::Fixture::new();
        let store = SqliteStore::open_weak_collections(fixture.path()).unwrap();
        let base = seed(&store);
        let last = 10_000_u64;
        let mut edits = vec![put(
            Space::Allocation,
            b"object".to_vec(),
            last.to_be_bytes().to_vec(),
        )];
        let mut removals = vec![Change::Delete(PointKey {
            space: Space::Heap,
            key: key(0x1e, 2, 4),
        })];
        for id in (5..deleted + 5).chain(std::iter::once(last)) {
            edits.push(put(
                Space::Heap,
                [&[1][..], &id.to_be_bytes()].concat(),
                vec![1],
            ));
            let member = key(0x1e, 2, id);
            if id != last {
                removals.push(Change::Delete(PointKey {
                    space: Space::Heap,
                    key: member.clone(),
                }));
            }
            edits.push(put(Space::Heap, member, vec![1]));
        }
        let mut group = store.begin(Some(&base.revision)).unwrap();
        group.stage_group(&edits).unwrap();
        assert!(matches!(
            group.commit(
                NextHead {
                    revision: "members".into(),
                    format_version: WEAK_COLLECTIONS_FORMAT.into(),
                    consumer: vec![],
                },
                &[]
            ),
            Publication::Committed(_)
        ));

        let mut group = store.begin(Some("members")).unwrap();
        group.begin_delivery().unwrap();
        group.stage(&removals, &[]).unwrap();
        group.finish_delivery().unwrap();
        let view = group.staged_weak_read().unwrap();
        let mut range = view.weak_range(WeakPrefix::SetMembership);
        let (row, hit) = range.next_measured(FULL);
        let WeakPointProgress::Point(row) = row.unwrap() else {
            panic!("missing late survivor");
        };
        assert_eq!(row.key, key(0x1e, 2, last));
        let (row, miss) = range.next_measured(FULL);
        assert_eq!(row, Ok(WeakPointProgress::End));
        for work in [hit, miss] {
            assert!(work.vm_steps > 0);
            assert_eq!(
                (work.fullscan_steps, work.sorts, work.autoindex_rows),
                (0, 0, 0)
            );
        }
        group.discard().unwrap();
        (hit.vm_steps, miss.vm_steps)
    }

    assert_eq!(measure(64), measure(4096));
}
