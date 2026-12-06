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

#[path = "common/compile.rs"]
mod guest_compile;

fn initialized(source: &str) -> Interp {
    let mut interp = Interp::new();
    let (bytes, names) = guest_compile::compile(source);
    let code = interp.relink_crank(&bytes, &names).unwrap();
    assert!(interp.run(&code).completed);
    interp
}

#[test]
fn mutable_seed_partition_and_lease_are_required_for_restore() {
    use std::{cell::RefCell, rc::Rc};

    use ironhorse_snapshot::machine::{
        bootstrap_mutable_publication, full_collect, resume_indexed_publication_at, MachineSnapshot,
    };
    use ironhorse_snapshot::{export_to_container, SmallState};
    use ironhorse_vm::trial_map::{successor::Base, trial_map_key};
    use ironhorse_vm::Slot;

    let signature = Signature::new(format!("IH-M4P-2/{}", "07".repeat(32)));
    let mut store = MemoryStore::new_mutable_publication();
    // Returning an unpartitioned session would bypass the indexed dispatch guards.
    assert!(begin_publication_store_session(
        initialized("var m = new Map([[1, 1]]);"),
        &signature,
        &mut store,
        PROFILE,
        b""
    )
    .is_err());
    assert_eq!(store.manifest(), Err(StoreError::Empty));
    for source in [
        "var m = new Map();",
        "var m = new Map([[1, 1]]); var n = new Map([[2, 2]]);",
        "var m = new Map([[1, {}]]);",
        "var m = new Map([[1, 1]]); var it = m.keys();",
        "var m = new Map([[1, 1]]); var it = m.values();",
        "var m = new Map([[1, 1]]); var it = m.entries();",
    ] {
        let result = bootstrap_mutable_publication(
            initialized(source),
            &signature,
            &mut store,
            PROFILE,
            b"",
        );
        assert!(result.is_err(), "accepted invalid seed: {source}");
        assert_eq!(store.manifest(), Err(StoreError::Empty));
    }

    // Break before the enumerator advances its cursor to the Map's prototype.
    let interp = initialized(
        "var m = new Map([[-0, 1], [2, undefined]]); var n = new Map(); \
         m.x = 9; var observed; for (const k in m) { observed = k + m[k]; break; }",
    );
    assert_eq!(interp.global_string("observed").as_deref(), Some("x9"));
    let result = bootstrap_mutable_publication(interp, &signature, &mut store, PROFILE, b"");
    result.unwrap();
    let metadata = store.read_publication_metadata(PROFILE).unwrap();
    let manifest = store.manifest().unwrap();
    let (headers, inventory) = store.mutable_map_directory().unwrap();
    assert_eq!(headers.len(), 1);
    assert_eq!(inventory.rows, 2);
    assert_eq!(inventory.bytes, 130);
    let header = headers[0];
    let small = SmallState::decode(&store.read_small_state().unwrap()).unwrap();
    assert!(small
        .iterators
        .iter()
        .any(|row| row.kind == 3 && row.iterable == header.owner));
    assert!(small
        .collections
        .iter()
        .all(|row| row.owner != header.owner));
    let row = store
        .mutable_map_by_key(
            Base {
                epoch: manifest.epoch,
                header,
            },
            trial_map_key(Slot::integer(0)).unwrap(),
        )
        .unwrap()
        .unwrap();
    assert_eq!(row.order.ordinal, 0);
    assert!(export_to_container(&store).is_err());

    let store = Rc::new(RefCell::new(store));
    let mut session = resume_indexed_publication_at(store.clone(), &signature, &metadata).unwrap();
    assert!(session.machine().write_snapshot(&signature).is_err());
    assert!(full_collect(&mut session, &*store.borrow()).is_err());
    assert!(resume_indexed_publication_at(store.clone(), &signature, &metadata).is_err());
    drop(session);
    assert!(resume_indexed_publication_at(store, &signature, &metadata).is_ok());
}

#[test]
fn cursor_publication_requires_matching_mode_even_without_iterator_rows() {
    let point = Signature::new(format!("IH-M4P-2/{}", "07".repeat(32)));
    let cursor = Signature::new(format!("IH-M4C-1/{}", "07".repeat(32)));
    assert_publication_mode(MemoryStore::new_mutable_publication(), &point, &cursor);
    assert_publication_mode(MemoryStore::new_cursor_publication(), &cursor, &point);
}

#[test]
fn reference_publication_requires_matching_mode_even_without_iterator_rows() {
    let point = Signature::new(format!("IH-M4P-2/{}", "07".repeat(32)));
    let cursor = Signature::new(format!("IH-M4C-1/{}", "07".repeat(32)));
    let reference = Signature::new(format!("IH-M4R-1/{}", "07".repeat(32)));
    assert_publication_mode(MemoryStore::new_mutable_publication(), &point, &reference);
    assert_publication_mode(MemoryStore::new_cursor_publication(), &cursor, &reference);
    for wrong in [&point, &cursor] {
        assert_publication_mode(MemoryStore::new_reference_publication(), &reference, wrong);
    }
}

fn assert_publication_mode(mut store: MemoryStore, correct: &Signature, wrong: &Signature) {
    use std::{cell::RefCell, rc::Rc};

    use ironhorse_snapshot::export_to_container;
    use ironhorse_snapshot::machine::{
        bootstrap_mutable_publication, resume_indexed_publication_at, MachineSnapshot,
    };

    let seed = || initialized("var m = new Map([[1, 11]]);");
    assert_eq!(
        bootstrap_mutable_publication(seed(), wrong, &mut store, PROFILE, b""),
        Err(StoreError::Unsupported("mutable publication mode mismatch"))
    );
    assert_eq!(store.manifest(), Err(StoreError::Empty));
    assert_eq!(
        bootstrap_mutable_publication(
            initialized("var m = new Map([[1, 11]]); var i = m.entries();"),
            correct,
            &mut store,
            PROFILE,
            b"",
        ),
        Err(StoreError::Unsupported(
            "mutable publication Map seed shape"
        ))
    );
    assert_eq!(store.manifest(), Err(StoreError::Empty));
    bootstrap_mutable_publication(seed(), correct, &mut store, PROFILE, b"").unwrap();
    let metadata = store.read_publication_metadata(PROFILE).unwrap();
    assert!(resume_from_store(&store, correct).is_err());
    assert!(export_to_container(&store).is_err());
    let store = Rc::new(RefCell::new(store));
    assert!(matches!(
        resume_indexed_publication_at(store.clone(), wrong, &metadata),
        Err(StoreError::Unsupported("mutable publication mode mismatch"))
    ));
    let session = resume_indexed_publication_at(store, correct, &metadata).unwrap();
    assert!(session.machine().write_snapshot(correct).is_err());
}
