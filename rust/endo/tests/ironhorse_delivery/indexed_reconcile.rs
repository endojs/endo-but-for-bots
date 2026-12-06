//! Controls for verifying the selected batch during successor reconciliation.

use super::{DeliveryMachine, Error, HeapStore, Limits, MemoryStore, Program};
use ironhorse_snapshot::publication::{
    Effect, PendingBatch, PublicationCommit, PublicationHead, PublicationMetadata,
    PublicationProfile, PublicationSnapshot, Reconciliation,
};
use ironhorse_snapshot::store::{CommitVerifier, StoreError, StoreManifest};
use std::cell::Cell;
use std::rc::Rc;

#[derive(Clone, Copy, Debug)]
enum BatchFault {
    None,
    Missing,
    Extra,
    MutatedEffect,
    MutatedProof,
}

struct FaultStore {
    inner: MemoryStore,
    batch_fault: Rc<Cell<BatchFault>>,
    lose_ack: bool,
}

impl HeapStore for FaultStore {
    fn supports_resident_publication_oracle(&self) -> bool {
        true
    }

    fn is_publication_store(&self) -> Result<bool, StoreError> {
        self.inner.is_publication_store()
    }

    fn manifest(&self) -> Result<StoreManifest, StoreError> {
        self.inner.manifest()
    }

    fn read_small_state(&self) -> Result<Vec<u8>, StoreError> {
        self.inner.read_small_state()
    }

    fn read_slot_page(&self, page: u32) -> Result<Vec<u8>, StoreError> {
        self.inner.read_slot_page(page)
    }

    fn read_chunk_extent(&self, ext: u32) -> Result<Vec<u8>, StoreError> {
        self.inner.read_chunk_extent(ext)
    }

    fn inventory(&self) -> Result<(Vec<usize>, Vec<usize>), StoreError> {
        self.inner.inventory()
    }

    fn read_free_seg(&self, seg: u32) -> Result<Vec<u8>, StoreError> {
        self.inner.read_free_seg(seg)
    }

    fn page_edges(&self) -> Result<Vec<Vec<u32>>, StoreError> {
        self.inner.page_edges()
    }

    fn commit_verified(&mut self, verify: &mut CommitVerifier<'_>) -> Result<(), StoreError> {
        self.inner.commit_verified(verify)
    }

    fn commit_publication_verified(
        &mut self,
        op: &PublicationCommit<'_>,
        verify: &mut CommitVerifier<'_>,
    ) -> Result<(), StoreError> {
        self.inner.commit_publication_verified(op, verify)?;
        if self.lose_ack && matches!(op, PublicationCommit::Publish(_)) {
            return Err(StoreError::PublicationUncertain(
                "lost publish reply".into(),
            ));
        }
        Ok(())
    }

    fn read_publication(
        &self,
        profile: PublicationProfile,
    ) -> Result<PublicationSnapshot, StoreError> {
        self.inner.read_publication(profile)
    }

    fn read_publication_metadata(
        &self,
        profile: PublicationProfile,
    ) -> Result<PublicationMetadata, StoreError> {
        self.inner.read_publication_metadata(profile)
    }

    fn read_publication_batch(
        &self,
        profile: PublicationProfile,
        head: PublicationHead,
    ) -> Result<Option<PendingBatch>, StoreError> {
        let batch = self.inner.read_publication_batch(profile, head)?;
        match self.batch_fault.get() {
            BatchFault::None => Ok(batch),
            BatchFault::Missing => {
                assert!(batch.is_some());
                Ok(None)
            }
            BatchFault::Extra => {
                assert!(batch.is_none());
                let proof = self
                    .inner
                    .read_publication_metadata(profile)?
                    .last_proof
                    .unwrap();
                Ok(Some(PendingBatch {
                    proof,
                    effects: vec![Effect {
                        tag: 7,
                        bytes: vec![41],
                    }],
                }))
            }
            BatchFault::MutatedEffect => {
                let mut batch = batch.unwrap();
                batch.effects[0].bytes[0] ^= 1;
                Ok(Some(batch))
            }
            BatchFault::MutatedProof => {
                let mut batch = batch.unwrap();
                batch.proof.transition_digest[0] ^= 1;
                Ok(Some(batch))
            }
        }
    }
}

#[test]
fn indexed_reconciliation_freezes_on_inconsistent_selected_batch() {
    for lose_ack in [false, true] {
        for (fault, entry) in [
            (BatchFault::Missing, "emit"),
            (BatchFault::Extra, "quiet"),
            (BatchFault::MutatedEffect, "emit"),
            (BatchFault::MutatedProof, "emit"),
        ] {
            let control = Rc::new(Cell::new(BatchFault::None));
            let store = FaultStore {
                inner: MemoryStore::new(),
                batch_fault: control.clone(),
                lose_ack,
            };
            let program = Program::compile_indexed(
                &[("emit", "emit(new Uint8Array([41]));"), ("quiet", "0;")],
                7,
                "0;",
            )
            .unwrap();
            let mut machine =
                DeliveryMachine::create_indexed(store, program, Limits::default(), b"").unwrap();
            let previous = machine.committed_metadata().unwrap().head;
            machine.deliver(1, entry, 1_000_000).unwrap();
            control.set(fault);
            assert!(
                matches!(
                    machine.publish([1; 16], b"published"),
                    Err(Error::Unresolved)
                ),
                "{fault:?}, acknowledgement lost: {lose_ack}",
            );
            for writer_settled in [false, true] {
                assert_eq!(
                    machine.reconcile(writer_settled).unwrap(),
                    Reconciliation::Unresolved,
                    "{fault:?}, acknowledgement lost: {lose_ack}",
                );
            }
            assert!(matches!(
                machine.committed_metadata(),
                Err(Error::Unresolved)
            ));
            assert!(matches!(machine.committed(), Err(Error::Unresolved)));
            assert!(matches!(
                machine.deliver(2, entry, 1_000_000),
                Err(Error::Unresolved)
            ));
            assert!(matches!(
                machine.publish([2; 16], b"another"),
                Err(Error::Unresolved)
            ));
            assert!(matches!(
                machine.dispose(previous, b"sent"),
                Err(Error::Unresolved)
            ));
            assert!(matches!(machine.abort(), Err(Error::Unresolved)));

            control.set(BatchFault::None);
            assert_eq!(machine.reconcile(true).unwrap(), Reconciliation::Committed);
            let recovered = machine.committed().unwrap();
            assert_eq!(recovered.frontier, 1);
            assert_eq!(recovered.transaction, b"published");
            let proof = recovered.last_proof.unwrap();
            assert_eq!(proof.expected, previous);
            if entry == "emit" {
                assert_eq!(recovered.pending.len(), 1);
                let batch = &recovered.pending[0];
                assert_eq!(batch.proof, proof);
                assert_eq!(batch.occurrence_id(0), Some((recovered.head.heap, 0)));
                assert_eq!(
                    batch.effects,
                    [Effect {
                        tag: 7,
                        bytes: vec![41]
                    }]
                );
            } else {
                assert!(recovered.pending.is_empty());
            }
        }
    }
}
