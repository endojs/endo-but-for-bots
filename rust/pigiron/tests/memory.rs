#![forbid(unsafe_code)]

use pigiron::store::memory::{MemoryFault, MemoryStore};
use pigiron::store::{NextHead, Output, Publication, Reconciliation, Store, StoreGroup};

#[test]
fn pending_publication_must_settle_before_replay_or_dispatch() {
    // STORE-FAILURE-1. Exercise both ways of settling a pending publication.
    for publish in [true, false] {
        let store = MemoryStore::new();
        let mut group = store.begin(None).unwrap();
        group.begin_delivery().unwrap();
        group
            .stage(
                &[],
                &[Output {
                    tag: 11,
                    payload: vec![42],
                }],
            )
            .unwrap();
        group.finish_delivery().unwrap();
        store.inject_fault(MemoryFault::PendingPublication);
        let metadata = NextHead {
            revision: "attempt".into(),
            format_version: "1".into(),
            consumer: vec![],
        };
        assert!(matches!(
            group.commit(metadata, &[]),
            Publication::Indeterminate(_)
        ));
        let reopened = store.clone();
        assert!(reopened.snapshot().unwrap().is_none());
        assert_eq!(
            reopened.reconcile(None, "attempt", true),
            Reconciliation::Unresolved
        );
        assert!(reopened.begin(None).is_err());
        assert!(reopened.settle_pending(publish));
        if publish {
            let head = reopened.snapshot().unwrap().unwrap();
            assert_eq!(head.frontier, "1");
            assert_eq!(
                reopened.batch(&head, "attempt").unwrap().unwrap()[0].payload,
                [42]
            );
            assert!(matches!(
                reopened.reconcile(None, "attempt", true),
                Reconciliation::Committed(_)
            ));
        } else {
            assert!(reopened.snapshot().unwrap().is_none());
            assert_eq!(
                reopened.reconcile(None, "attempt", true),
                Reconciliation::Unpublished
            );
        }
    }
}

#[test]
fn bounded_point_reads_follow_the_overlay_and_abort_on_oversize() {
    use pigiron::store::{Change, PointKey, Space, StoreErrorKind};

    let store = MemoryStore::new();
    let key = PointKey {
        space: Space::Execution,
        key: b"bounded".to_vec(),
    };
    let mut group = store.begin(None).unwrap();
    assert_eq!(group.read_bounded(&key, 0).unwrap(), None);
    group
        .stage_group(&[Change::Put(key.clone(), vec![7])])
        .unwrap();
    assert_eq!(group.read_bounded(&key, 1).unwrap(), Some(vec![7]));

    group.begin_delivery().unwrap();
    group.stage(&[Change::Delete(key.clone())], &[]).unwrap();
    assert_eq!(group.read_bounded(&key, 0).unwrap(), None);
    group
        .stage(&[Change::Put(key.clone(), vec![])], &[])
        .unwrap();
    assert_eq!(group.read_bounded(&key, 0).unwrap(), Some(vec![]));
    group.discard_delivery().unwrap();

    assert_eq!(
        group.read_bounded(&key, 0).unwrap_err().kind,
        StoreErrorKind::Corrupt
    );
    let mut retry = store.begin(None).unwrap();
    assert_eq!(retry.read_bounded(&key, 0).unwrap(), None);
}
