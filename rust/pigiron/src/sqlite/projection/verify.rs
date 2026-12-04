//! Bounded verification of one authoritative projection point.

use super::{
    receipt::{encode_receipt, receipt_bytes},
    store::{verification_install_bytes, PendingKeySize},
    validate_binding, Meter, ProjectionError, ProjectionWorkspace,
};
use crate::{
    compiler::ScriptProfile,
    heap::projection::{
        classify_projection_point, projection_profile, projection_source_cap,
        targets::{
            check_projection_obligation_for_profile, projection_obligations_for_format,
            ProjectionObligation, ProjectionObligationStatus, MAX_TARGET_HEADER_BYTES,
        },
        ProjectionClassification, ProjectionFact,
    },
    heap::symbol::SYMBOL_META_BYTES,
    sqlite::{
        inventory::CommittedRead, Head, InventoryBudget, InventoryPointProgress, InventorySourceId,
        InventoryWork, Layout, PointKey, SqliteStore, PACKED_SET_LAYOUT,
    },
    store::{
        incompatible_format, problem, StoreError, StoreErrorKind,
        BIGINT_COMPARISONS_CONSUMER_MESSAGE_DELIVERY_FORMAT,
    },
};

/// Evidence outside the local role checks made by one verification call.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProjectionCoverageGap {
    /// The source point's family has no supported local decoder.
    SourceFamily,
    /// Descriptor agreement with own-key index records remains unexamined.
    OwnKeyIndex,
    /// The prototype chain remains unexamined.
    PrototypeChain,
    /// The slot's continuation, frame layout, and committed membership are unverified.
    AsyncFrameSlot,
}

/// Outcome of verification at the supplied source key and head.
#[derive(Debug, Eq, PartialEq)]
pub enum ProjectionVerificationProgress {
    /// Retry the same key with a larger grant.
    Deferred,
    /// No point exists at the source key.
    Missing,
    /// The local fact was decoded and its role obligations checked in order.
    Point {
        fact: ProjectionFact,
        outcomes: Vec<(ProjectionObligation, ProjectionObligationStatus)>,
        coverage_gaps: Vec<ProjectionCoverageGap>,
    },
}

/// Verification outcome and all work charged before return.
#[derive(Debug)]
pub struct ProjectionVerificationStep {
    pub progress: Result<ProjectionVerificationProgress, StoreError>,
    pub work: InventoryWork,
}

/// Durable progress of the workspace verification pass.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProjectionVerificationBatchProgress {
    /// The next key can be retried with a larger grant.
    Deferred,
    /// Ingestion must finish before verification can select a key.
    IngestIncomplete,
    /// One point's receipt committed.
    Point,
    /// No staged key remains pending. Receipts may still contain gaps or failures.
    ScanExhausted,
}

/// Verification pass outcome and all work charged before return.
#[derive(Debug)]
pub struct ProjectionVerificationBatchStep {
    pub progress: Result<ProjectionVerificationBatchProgress, ProjectionError>,
    pub work: InventoryWork,
}

/// Verify at most one staged source key and atomically record its receipt.
///
/// The workspace must belong to the exact head and lineage, and only completed
/// ingestion can supply a pending key. The source path and lineage stay bound
/// throughout the call. A later publication can supersede the verified head.
/// Deferral leaves the selected key pending and reopening preserves receipts.
pub fn verify_next(
    source: &SqliteStore,
    workspace: &mut ProjectionWorkspace,
    expected: &Head,
    source_id: InventorySourceId,
    budget: InventoryBudget,
) -> ProjectionVerificationBatchStep {
    let mut meter = Meter {
        budget,
        work: InventoryWork::default(),
    };
    let progress = verify_pending(source, workspace, expected, source_id, &mut meter);
    ProjectionVerificationBatchStep {
        progress,
        work: meter.work,
    }
}

fn verify_pending(
    source: &SqliteStore,
    workspace: &mut ProjectionWorkspace,
    expected: &Head,
    source_id: InventorySourceId,
    meter: &mut Meter,
) -> Result<ProjectionVerificationBatchProgress, ProjectionError> {
    use ProjectionVerificationBatchProgress::{Deferred, IngestIncomplete, Point, ScanExhausted};

    if !validate_binding(source, workspace, expected, source_id, meter)? {
        return Ok(Deferred);
    }
    // The phase tag and the indexed key-length probe.
    if !meter.reserve(2, 1 + 8) {
        return Ok(Deferred);
    }
    let width = match workspace.pending_key_size()? {
        PendingKeySize::IngestIncomplete => return Ok(IngestIncomplete),
        PendingKeySize::Complete => return Ok(ScanExhausted),
        PendingKeySize::Bytes(width) => width,
    };
    if !meter.reserve(2, 1 + width) {
        return Ok(Deferred);
    }
    let Some(key) = workspace.pending_key(width)? else {
        return Ok(Deferred);
    };
    let (fact, outcomes, coverage_gaps) = match verify_legacy(source, expected, &key, meter)? {
        ProjectionVerificationProgress::Deferred => return Ok(Deferred),
        ProjectionVerificationProgress::Missing => {
            return Err(problem(StoreErrorKind::Corrupt, "missing staged source point").into());
        }
        ProjectionVerificationProgress::Point {
            fact,
            outcomes,
            coverage_gaps,
        } => (fact, outcomes, coverage_gaps),
    };
    let receipt_width = receipt_bytes(outcomes.len())?;
    if !meter.reserve(1, receipt_width) {
        return Ok(Deferred);
    }
    let receipt = encode_receipt(&fact, &outcomes, &coverage_gaps)?;
    // Validate the encoding, compare phase, earliest key and target row, then write.
    if !meter.reserve(5, verification_install_bytes(&key, receipt_width)) {
        return Ok(Deferred);
    }
    workspace.record_verification(&key, &receipt)?;
    Ok(Point)
}

/// Verify local obligations of one source point in an exact committed head.
///
/// Current profiles check the expected head and native proofs once in the read
/// transaction that supplies every point. Format 16 retains its historical
/// per-lookup validation. The embedding must keep the path bound to its
/// original lineage and use distinct revisions for distinct heads.
///
/// The grant covers all probes and bytes examined. Deferral returns no partial
/// evidence and can be retried at the same key. This operation is read-only.
pub fn verify_point(
    source: &SqliteStore,
    expected: &Head,
    key: &PointKey,
    budget: InventoryBudget,
) -> ProjectionVerificationStep {
    if matches!(source.layout, Layout::WeakCollections) {
        return ProjectionVerificationStep {
            progress: Err(incompatible_format()),
            work: InventoryWork::default(),
        };
    }
    if projection_profile(&expected.format_version)
        .is_ok_and(|profile| profile != ScriptProfile::ObjectMethods)
    {
        let (progress, work) = source.with_committed_read(expected, budget, |read| {
            if expected.format_version == BIGINT_COMPARISONS_CONSUMER_MESSAGE_DELIVERY_FORMAT {
                if !matches!(source.layout, Layout::PackedSet) {
                    return Err(incompatible_format());
                }
                if !read.reserve(1, 8) {
                    return Ok(ProjectionVerificationProgress::Deferred);
                }
                let layout: i64 =
                    read.meter
                        .query(read.connection, "PRAGMA user_version", |statement| {
                            statement.query_row([], |row| row.get(0))
                        })?;
                if layout != PACKED_SET_LAYOUT {
                    return Err(problem(StoreErrorKind::Stale, "projection layout changed"));
                }
            }
            verify(read, &expected.format_version, key)
        });
        return ProjectionVerificationStep {
            progress: progress
                .map(|progress| progress.unwrap_or(ProjectionVerificationProgress::Deferred)),
            work,
        };
    }
    let mut meter = Meter {
        budget,
        work: InventoryWork::default(),
    };
    let progress = verify_legacy(source, expected, key, &mut meter);
    ProjectionVerificationStep {
        progress,
        work: meter.work,
    }
}

fn verify_legacy(
    source: &SqliteStore,
    expected: &Head,
    key: &PointKey,
    meter: &mut Meter,
) -> Result<ProjectionVerificationProgress, StoreError> {
    let mut read = LegacyRead {
        source,
        expected,
        meter,
    };
    verify(&mut read, &expected.format_version, key)
}

trait VerificationRead {
    fn read_point(
        &mut self,
        key: &PointKey,
        cap: Option<usize>,
    ) -> Result<InventoryPointProgress, StoreError>;
    fn reserve_decode(&mut self, width: usize) -> bool;
}

struct LegacyRead<'a> {
    source: &'a SqliteStore,
    expected: &'a Head,
    meter: &'a mut Meter,
}

impl VerificationRead for LegacyRead<'_> {
    fn read_point(
        &mut self,
        key: &PointKey,
        cap: Option<usize>,
    ) -> Result<InventoryPointProgress, StoreError> {
        let step = self.source.inventory_read_point_bounded(
            self.expected,
            key,
            self.meter.remaining(),
            cap,
        );
        self.meter.observe_source(step.work);
        step.progress
    }

    fn reserve_decode(&mut self, width: usize) -> bool {
        self.meter.reserve(1, width)
    }
}

impl VerificationRead for CommittedRead<'_> {
    fn read_point(
        &mut self,
        key: &PointKey,
        cap: Option<usize>,
    ) -> Result<InventoryPointProgress, StoreError> {
        CommittedRead::read_point(self, key, cap)
    }

    fn reserve_decode(&mut self, width: usize) -> bool {
        self.reserve(1, width as u64)
    }
}

fn verify(
    read: &mut impl VerificationRead,
    format: &str,
    key: &PointKey,
) -> Result<ProjectionVerificationProgress, StoreError> {
    use ProjectionVerificationProgress::{Deferred, Missing, Point};

    let cap = projection_profile(format)
        .ok()
        .and_then(|profile| projection_source_cap(profile, key));
    let record = match read.read_point(key, cap)? {
        InventoryPointProgress::Deferred => return Ok(Deferred),
        InventoryPointProgress::Missing => return Ok(Missing),
        InventoryPointProgress::Point(record) => record,
    };
    let width = 1usize
        .checked_add(key.key.len())
        .and_then(|width| width.checked_add(record.len()))
        .ok_or_else(|| {
            problem(
                StoreErrorKind::Corrupt,
                "projection point exceeds address space",
            )
        })?;
    if !read.reserve_decode(width) {
        return Ok(Deferred);
    }
    let fact = match classify_projection_point(format, key, &record, width)? {
        ProjectionClassification::Insufficient { .. } => return Ok(Deferred),
        ProjectionClassification::Fact(fact) => fact,
    };
    let profile = projection_profile(format)?;
    let mut outcomes = Vec::new();
    for obligation in projection_obligations_for_format(format, &fact)? {
        let target = obligation
            .header_key()
            .map(|key| (key, MAX_TARGET_HEADER_BYTES))
            .or_else(|| {
                obligation
                    .guest_symbol_metadata_key()
                    .map(|key| (key, SYMBOL_META_BYTES))
            })
            .or_else(|| obligation.bigint_data_key())
            .or_else(|| obligation.allocation_key().map(|key| (key, 8)));
        let target_record = if let Some((target, cap)) = target {
            match read.read_point(&target, Some(cap))? {
                InventoryPointProgress::Deferred => return Ok(Deferred),
                InventoryPointProgress::Missing => None,
                InventoryPointProgress::Point(record) => {
                    if !read.reserve_decode(1 + target.key.len() + record.len()) {
                        return Ok(Deferred);
                    }
                    Some(record)
                }
            }
        } else {
            None
        };
        let status = check_projection_obligation_for_profile(
            profile,
            &obligation,
            target_record.as_deref(),
        )?;
        outcomes.push((obligation, status));
    }
    let coverage_gaps = projection_coverage_gaps(&fact);
    Ok(Point {
        fact,
        outcomes,
        coverage_gaps,
    })
}

pub(super) fn projection_coverage_gaps(fact: &ProjectionFact) -> Vec<ProjectionCoverageGap> {
    match fact {
        ProjectionFact::CoverageBlocker => vec![ProjectionCoverageGap::SourceFamily],
        ProjectionFact::Property { .. } => vec![ProjectionCoverageGap::OwnKeyIndex],
        ProjectionFact::Prototype { edges, .. } if !edges.is_empty() => {
            vec![ProjectionCoverageGap::PrototypeChain]
        }
        ProjectionFact::AsyncFrameSlot { .. } => vec![ProjectionCoverageGap::AsyncFrameSlot],
        ProjectionFact::NamedRoot { .. }
        | ProjectionFact::BigIntWrapper { .. }
        | ProjectionFact::BigIntData { .. }
        | ProjectionFact::OrdinaryObject { .. }
        | ProjectionFact::Prototype { .. } => Vec::new(),
    }
}
