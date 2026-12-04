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

#[test]
fn consumer_format_and_artifact_length_follow_the_group_view() {
    use pigiron::store::{
        Change, PointKey, Space, StoreErrorKind, CONSUMER_MESSAGE_DELIVERY_FORMAT,
    };

    let store = MemoryStore::new();
    let key = PointKey {
        space: Space::Code,
        key: vec![4; 32],
    };
    let mut group = store.begin(None).unwrap();
    group
        .stage_group(&[Change::Put(key.clone(), vec![])])
        .unwrap();
    assert_eq!(group.read_artifact_len(&key, 0).unwrap(), Some(0));
    assert_eq!(
        group
            .enable_consumer_message_delivery_format()
            .unwrap_err()
            .kind,
        StoreErrorKind::UnsupportedFormat
    );
    assert_eq!(group.checkpoint_format(), "1");
    group.discard().unwrap();

    let mut group = store.begin(None).unwrap();
    group.enable_consumer_message_delivery_format().unwrap();
    group.enable_consumer_message_delivery_format().unwrap();
    assert_eq!(group.read_artifact_len(&key, 0).unwrap(), None);
    group
        .stage_group(&[Change::Put(key.clone(), vec![1, 2])])
        .unwrap();
    assert!(group.enable_consumer_message_delivery_format().is_err());
    group.begin_delivery().unwrap();
    group.stage(&[Change::Delete(key.clone())], &[]).unwrap();
    assert_eq!(group.read_artifact_len(&key, 0).unwrap(), None);
    group.discard_delivery().unwrap();
    assert_eq!(group.read_artifact_len(&key, 2).unwrap(), Some(2));
    assert!(matches!(
        group.commit(
            NextHead {
                revision: "consumer".into(),
                format_version: CONSUMER_MESSAGE_DELIVERY_FORMAT.into(),
                consumer: vec![],
            },
            &[]
        ),
        Publication::Committed(_)
    ));

    let mut group = store.begin(Some("consumer")).unwrap();
    assert_eq!(group.checkpoint_format(), CONSUMER_MESSAGE_DELIVERY_FORMAT);
    assert!(group.enable_consumer_message_delivery_format().is_err());
    assert!(group.enable_exponentiation_format().is_err());
    assert_eq!(group.read_artifact_len(&key, 2).unwrap(), Some(2));
    assert_eq!(
        group.read_artifact_len(&key, 1).unwrap_err().kind,
        StoreErrorKind::Corrupt
    );
    let mut retry = store.begin(Some("consumer")).unwrap();
    assert!(retry.supports_consumer_message_delivery());
    retry.stage_group(&[Change::Delete(key.clone())]).unwrap();
    retry.fail_group();
    retry.fail_group();
    let mut retry = store.begin(Some("consumer")).unwrap();
    assert_eq!(retry.read_artifact_len(&key, 2).unwrap(), Some(2));
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn object_enumeration_memory_is_explicit_and_base_only() {
    use pigiron::store::{StoreErrorKind, OBJECT_ENUMERATION_FORMAT, PROXY_FORMAT};

    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    assert_eq!(group.checkpoint_format(), "1");
    group.enable_object_enumeration_format().unwrap();
    assert_eq!(group.checkpoint_format(), OBJECT_ENUMERATION_FORMAT);
    assert_eq!(
        group
            .enable_proxy_consumer_message_delivery_format()
            .unwrap_err()
            .kind,
        StoreErrorKind::UnsupportedFormat,
    );
    assert!(matches!(
        group.commit(
            NextHead {
                revision: "candidate".into(),
                format_version: OBJECT_ENUMERATION_FORMAT.into(),
                consumer: Vec::new(),
            },
            &[],
        ),
        Publication::Committed(_),
    ));

    let mut group = store.begin(Some("candidate")).unwrap();
    assert_eq!(group.checkpoint_format(), OBJECT_ENUMERATION_FORMAT);
    assert_eq!(
        group.enable_proxy_format().unwrap_err().kind,
        StoreErrorKind::UnsupportedFormat,
    );
    assert!(matches!(
        group.commit(
            NextHead {
                revision: "wrong-format".into(),
                format_version: PROXY_FORMAT.into(),
                consumer: Vec::new(),
            },
            &[],
        ),
        Publication::Failed(_),
    ));
    assert_eq!(store.snapshot().unwrap().unwrap().revision, "candidate");

    #[cfg(feature = "checkpoint-transfer")]
    assert_eq!(
        store.export_checkpoint("lineage").err().unwrap().kind,
        StoreErrorKind::UnsupportedFormat,
    );

    let previous = MemoryStore::new();
    let mut group = previous.begin(None).unwrap();
    group.enable_proxy_format().unwrap();
    assert_eq!(
        group.enable_object_enumeration_format().unwrap_err().kind,
        StoreErrorKind::UnsupportedFormat,
    );
    assert_eq!(group.checkpoint_format(), PROXY_FORMAT);
}
