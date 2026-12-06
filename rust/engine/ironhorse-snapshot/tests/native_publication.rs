//! Storage-level controls for M3 publication. Guest delivery is exercised
//! separately; these tests supply fixed ordered effects and input counts.

use ironhorse_snapshot::machine::{
    begin_publication_store_session, checkpoint_publication_to_store, checkpoint_to_store,
    resume_from_store, resume_publication_from_store,
};
use ironhorse_snapshot::publication::{Effect, PublicationRequest, Reconciliation};
use ironhorse_snapshot::store::{HeapStore, MemoryStore, StoreError};
use ironhorse_snapshot::{CommitToken, Signature, SnapshotError};
use ironhorse_vm::Interp;

const PROFILE: [u8; 32] = [7; 32];

#[test]
fn publication_binds_heap_frontier_proof_and_pending_batches() {
    let signature = Signature::new("ironhorse-native-publication-control");
    let mut store = MemoryStore::new();
    let mut session = begin_publication_store_session(
        Interp::new(),
        &signature,
        &mut store,
        PROFILE,
        b"cursor:0",
    )
    .map_err(|(_, error)| error)
    .unwrap();
    let seed = store.read_publication(PROFILE).unwrap();
    assert_eq!(seed.frontier, 0);
    assert_eq!(seed.transaction, b"cursor:0");
    assert!(seed.last_proof.is_none());
    assert!(seed.pending.is_empty());
    assert_eq!(seed.check_checkpoint(seed.head.heap, 0), Ok(()));
    assert_eq!(
        seed.check_checkpoint(CommitToken::ZERO, 0),
        Err(StoreError::Snapshot(SnapshotError::Corrupt(
            "native publication head differs from heap"
        )))
    );
    assert_eq!(
        seed.check_checkpoint(seed.head.heap, 1),
        Err(StoreError::Snapshot(SnapshotError::Corrupt(
            "native publication frontier differs from heap crank count"
        )))
    );
    assert!(store.read_publication([0; 32]).is_err());
    assert!(resume_from_store(&store, &signature).is_err());
    assert!(checkpoint_to_store(&mut session, &signature, &mut store).is_err());

    let request = PublicationRequest {
        expected: seed.head,
        profile: PROFILE,
        id: [1; 16],
        input_count: 2,
        input_digest: [2; 32],
        effects: vec![
            Effect {
                tag: 7,
                bytes: vec![41],
            },
            Effect {
                tag: 7,
                bytes: vec![42],
            },
        ],
        transaction: b"cursor:2".to_vec(),
    };
    assert_eq!(seed.reconcile(&request, false), Reconciliation::Unresolved);
    assert_eq!(seed.reconcile(&request, true), Reconciliation::Absent);
    let mismatch = checkpoint_publication_to_store(&mut session, &signature, &mut store, &request);
    assert_eq!(
        mismatch,
        Err(StoreError::BatchRejected(Box::new(StoreError::Snapshot(
            SnapshotError::Corrupt(
                "native publication frontier differs from checkpoint crank count"
            )
        ))))
    );
    assert_eq!(store.read_publication(PROFILE).unwrap(), seed);
    session.set_cranks(2);
    checkpoint_publication_to_store(&mut session, &signature, &mut store, &request).unwrap();
    drop(session);

    let (mut session, first) = resume_publication_from_store(&store, &signature, PROFILE).unwrap();
    assert_eq!(first.head.heap, store.manifest().unwrap().token);
    assert_eq!(first.frontier, 2);
    assert_eq!(session.cranks(), first.frontier);
    assert_eq!(first.transaction, b"cursor:2");
    assert_eq!(first.pending.len(), 1);
    assert_eq!(first.pending[0].effects, request.effects);
    assert_eq!(first.reconcile(&request, true), Reconciliation::Committed);
    let mut wrong = request.clone();
    wrong.input_digest[1] = 1;
    assert_eq!(first.reconcile(&wrong, true), Reconciliation::Unresolved);
    assert!(
        checkpoint_publication_to_store(&mut session, &signature, &mut store, &request).is_err()
    );
    assert_eq!(store.read_publication(PROFILE).unwrap(), first);

    let silent = PublicationRequest {
        expected: first.head,
        id: [3; 16],
        input_count: 1,
        effects: Vec::new(),
        transaction: b"cursor:3".to_vec(),
        ..request
    };
    session.set_cranks(3);
    checkpoint_publication_to_store(&mut session, &signature, &mut store, &silent).unwrap();
    let second = store.read_publication(PROFILE).unwrap();
    assert_eq!(second.frontier, 3);
    assert_eq!(second.pending, first.pending);
    assert_eq!(second.reconcile(&silent, true), Reconciliation::Committed);
    assert!(store
        .dispose_publication(PROFILE, first.head, first.head, b"stale")
        .is_err());
    assert_eq!(store.read_publication(PROFILE).unwrap(), second);
    store
        .dispose_publication(PROFILE, second.head, first.head, b"disposed")
        .unwrap();
    let disposed = store.read_publication(PROFILE).unwrap();
    assert_eq!(disposed.head.heap, second.head.heap);
    assert_ne!(disposed.head.revision, second.head.revision);
    assert_eq!(disposed.frontier, second.frontier);
    assert_eq!(disposed.transaction, b"disposed");
    assert!(disposed.pending.is_empty());
    assert_eq!(disposed.reconcile(&silent, true), Reconciliation::Committed);
}
