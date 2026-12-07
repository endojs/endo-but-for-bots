//! Opt-in native delivery transaction data. Its encoding is private to the
//! experiment; the heap schema and ordinary checkpoint format are unchanged.

use crate::sha256::Sha256;
use crate::store::{CommitToken, StoreError, StoreManifest};
use crate::SnapshotError;

pub type PublicationProfile = [u8; 32];
pub type PublicationId = [u8; 16];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PublicationHead {
    pub heap: CommitToken,
    pub revision: u64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Effect {
    pub tag: u32,
    pub bytes: Vec<u8>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PublicationRequest {
    pub expected: PublicationHead,
    pub profile: PublicationProfile,
    pub id: PublicationId,
    pub input_count: u64,
    pub input_digest: [u8; 32],
    pub effects: Vec<Effect>,
    pub transaction: Vec<u8>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PublicationProof {
    pub id: PublicationId,
    pub expected: PublicationHead,
    pub committed: PublicationHead,
    pub transition_digest: [u8; 32],
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PendingBatch {
    pub proof: PublicationProof,
    pub effects: Vec<Effect>,
}

impl PendingBatch {
    /// Stable within this history, even if the consumer retransmits or
    /// earlier batches have been disposed.
    pub fn occurrence_id(&self, index: usize) -> Option<(CommitToken, usize)> {
        self.effects
            .get(index)
            .map(|_| (self.proof.committed.heap, index))
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DispositionProof {
    pub expected: PublicationHead,
    pub committed: PublicationHead,
    pub batch: PublicationHead,
    pub transaction_digest: [u8; 32],
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PublicationMetadata {
    pub head: PublicationHead,
    pub profile: PublicationProfile,
    pub frontier: u64,
    pub transaction: Vec<u8>,
    pub last_proof: Option<PublicationProof>,
    pub last_disposition: Option<DispositionProof>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PublicationSnapshot {
    pub metadata: PublicationMetadata,
    pub pending: Vec<PendingBatch>,
}

impl std::ops::Deref for PublicationSnapshot {
    type Target = PublicationMetadata;

    fn deref(&self) -> &Self::Target {
        &self.metadata
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Reconciliation {
    Committed,
    Absent,
    Unresolved,
}

impl PublicationSnapshot {
    /// Set `writer_settled` only once the original writer can no longer
    /// commit. A later head can be missing proof owing to retirement.
    pub fn reconcile(&self, request: &PublicationRequest, writer_settled: bool) -> Reconciliation {
        if self.profile != request.profile {
            return Reconciliation::Unresolved;
        }
        let digest = request.digest();
        let matches = |proof: &PublicationProof| {
            proof.id == request.id
                && proof.expected == request.expected
                && proof.transition_digest == digest
        };
        let Some(revision) = request.expected.revision.checked_add(1) else {
            return Reconciliation::Unresolved;
        };
        if self.head == request.expected && writer_settled {
            return Reconciliation::Absent;
        }
        if self.head.revision < revision {
            return Reconciliation::Unresolved;
        }
        let mut rows = self
            .pending
            .iter()
            .filter(|row| row.proof.committed.revision == revision);
        let row = rows.next();
        if rows.next().is_some()
            || row.is_some_and(|batch| {
                request.effects.is_empty()
                    || !matches(&batch.proof)
                    || batch.effects != request.effects
            })
        {
            return Reconciliation::Unresolved;
        }
        let proof = self.last_proof.as_ref().filter(|proof| matches(proof));
        if self.head.revision == revision {
            // No later disposition can have retired this output. The proof,
            // selected row and durable cursor must identify one transition.
            if proof.is_none_or(|p| p.committed != self.head)
                || self.head.heap == request.expected.heap
                || self.transaction != request.transaction
                || row.is_some() == request.effects.is_empty()
                || row.is_some_and(|batch| Some(&batch.proof) != proof)
            {
                return Reconciliation::Unresolved;
            }
        } else if proof.is_none() && row.is_none()
            || proof.is_some_and(|p| p.committed.revision != revision)
            || matches!((proof, row), (Some(p), Some(batch)) if *p != batch.proof)
        {
            return Reconciliation::Unresolved;
        }
        Reconciliation::Committed
    }

    pub fn reconcile_disposition(
        &self,
        expected: PublicationHead,
        batch: PublicationHead,
        transaction: &[u8],
        writer_settled: bool,
    ) -> Reconciliation {
        if self.last_disposition.is_some_and(|proof| {
            proof.expected == expected
                && proof.batch == batch
                && proof.transaction_digest == digest_bytes(transaction)
                && expected.revision.checked_add(1) == Some(proof.committed.revision)
                && proof.committed.heap == expected.heap
                && (proof.committed == self.head && self.transaction == transaction
                    || self.head.revision > proof.committed.revision)
                && !self
                    .pending
                    .iter()
                    .any(|row| row.proof.committed.revision == batch.revision)
        }) {
            Reconciliation::Committed
        } else if writer_settled && self.head == expected {
            Reconciliation::Absent
        } else {
            Reconciliation::Unresolved
        }
    }
}

impl PublicationRequest {
    fn digest(&self) -> [u8; 32] {
        let mut hash = Sha256::new();
        hash.update(b"ironhorse-native-publication-fixture-v1");
        hash.update(&self.profile);
        hash.update(&self.expected.heap.0);
        hash.update(&self.expected.revision.to_be_bytes());
        hash.update(&self.id);
        hash.update(&self.input_count.to_be_bytes());
        hash.update(&self.input_digest);
        hash.update(&(self.effects.len() as u64).to_be_bytes());
        for effect in &self.effects {
            hash.update(&effect.tag.to_be_bytes());
            hash_field(&mut hash, &effect.bytes);
        }
        hash_field(&mut hash, &self.transaction);
        hash.finalize()
    }
}

fn hash_field(hash: &mut Sha256, bytes: &[u8]) {
    hash.update(&(bytes.len() as u64).to_be_bytes());
    hash.update(bytes);
}

fn digest_bytes(bytes: &[u8]) -> [u8; 32] {
    let mut hash = Sha256::new();
    hash.update(bytes);
    hash.finalize()
}

/// Carries opt-in data through the backend's existing verified heap commit.
pub enum PublicationCommit<'a> {
    Bootstrap {
        profile: PublicationProfile,
        transaction: &'a [u8],
    },
    Publish(&'a PublicationRequest),
}

impl PublicationCommit<'_> {
    /// Compute the side rows before mutating memory or writing to SQLite.
    pub fn plan(
        &self,
        metadata: Option<&PublicationMetadata>,
        checkpoint: &StoreManifest,
    ) -> Result<(PublicationMetadata, Option<PendingBatch>), StoreError> {
        match self {
            Self::Bootstrap {
                profile,
                transaction,
            } => {
                if metadata.is_some() {
                    return Err(StoreError::Unsupported(
                        "bootstrap over a publication history",
                    ));
                }
                check_checkpoint_frontier(checkpoint, 0)?;
                Ok((
                    PublicationMetadata {
                        head: PublicationHead {
                            heap: checkpoint.token,
                            revision: 0,
                        },
                        profile: *profile,
                        frontier: 0,
                        transaction: transaction.to_vec(),
                        last_proof: None,
                        last_disposition: None,
                    },
                    None,
                ))
            }
            Self::Publish(request) => {
                let old = metadata.ok_or(StoreError::Unsupported("publish to a legacy store"))?;
                old.check_profile(request.profile)?;
                old.check_head(request.expected)?;
                if request.input_count == 0 || request.id == [0; 16] {
                    return Err(StoreError::Unsupported(
                        "empty native publication or zero marker",
                    ));
                }
                if old.last_proof.is_some_and(|proof| proof.id == request.id) {
                    return Err(StoreError::Unsupported(
                        "reuse of a native publication marker",
                    ));
                }
                let frontier = old.frontier.checked_add(request.input_count).ok_or(
                    StoreError::Unsupported("native publication frontier exhausted"),
                )?;
                check_checkpoint_frontier(checkpoint, frontier)?;
                let head = old.next_head(checkpoint.token)?;
                let proof = PublicationProof {
                    id: request.id,
                    expected: request.expected,
                    committed: head,
                    transition_digest: request.digest(),
                };
                let pending = (!request.effects.is_empty()).then(|| PendingBatch {
                    proof,
                    effects: request.effects.clone(),
                });
                Ok((
                    PublicationMetadata {
                        head,
                        profile: old.profile,
                        frontier,
                        transaction: request.transaction.clone(),
                        last_proof: Some(proof),
                        last_disposition: old.last_disposition,
                    },
                    pending,
                ))
            }
        }
    }
}

impl PublicationMetadata {
    pub fn check_profile(&self, profile: PublicationProfile) -> Result<(), StoreError> {
        if self.profile != profile {
            return Err(StoreError::Unsupported(
                "incompatible native publication profile",
            ));
        }
        Ok(())
    }

    pub fn check_heap(&self, heap: CommitToken) -> Result<(), StoreError> {
        if self.head.heap != heap {
            return Err(corrupt("native publication head differs from heap"));
        }
        Ok(())
    }

    pub fn check_checkpoint(&self, heap: CommitToken, cranks: u64) -> Result<(), StoreError> {
        self.check_heap(heap)?;
        if self.frontier != cranks {
            return Err(corrupt(
                "native publication frontier differs from heap crank count",
            ));
        }
        Ok(())
    }

    pub fn check_head(&self, expected: PublicationHead) -> Result<(), StoreError> {
        if expected != self.head {
            return Err(StoreError::BaselineMismatch {
                expected: format!("{expected:?}"),
                found: format!("{:?}", self.head),
            });
        }
        Ok(())
    }

    fn next_head(&self, heap: CommitToken) -> Result<PublicationHead, StoreError> {
        let revision = self
            .head
            .revision
            .checked_add(1)
            .ok_or(StoreError::Unsupported(
                "native publication revision exhausted",
            ))?;
        Ok(PublicationHead { heap, revision })
    }

    pub fn dispose(
        &self,
        profile: PublicationProfile,
        expected: PublicationHead,
        batch: PublicationHead,
        transaction: &[u8],
    ) -> Result<Self, StoreError> {
        self.check_profile(profile)?;
        self.check_head(expected)?;
        let mut next = self.clone();
        next.head = self.next_head(self.head.heap)?;
        next.transaction = transaction.to_vec();
        next.last_disposition = Some(DispositionProof {
            expected,
            committed: next.head,
            batch,
            transaction_digest: digest_bytes(transaction),
        });
        Ok(next)
    }
}

fn check_checkpoint_frontier(checkpoint: &StoreManifest, frontier: u64) -> Result<(), StoreError> {
    if checkpoint.cranks != frontier {
        return Err(StoreError::BatchRejected(Box::new(corrupt(
            "native publication frontier differs from checkpoint crank count",
        ))));
    }
    Ok(())
}

fn corrupt(message: &'static str) -> StoreError {
    StoreError::Snapshot(SnapshotError::Corrupt(message))
}
