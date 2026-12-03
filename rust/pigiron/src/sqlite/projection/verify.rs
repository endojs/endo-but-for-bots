//! Bounded verification of one authoritative projection point.

use super::{
    receipt::{encode_receipt, receipt_bytes},
    store::{verification_install_bytes, PendingKeySize},
    validate_binding, Meter, ProjectionError, ProjectionWorkspace,
};
use crate::{
    compiler::ScriptProfile,
    heap::projection::{
        classify_projection_point, projection_profile,
        targets::{
            check_projection_obligation_for_profile, projection_obligations, ProjectionObligation,
            ProjectionObligationStatus, MAX_TARGET_HEADER_BYTES,
        },
        ProjectionClassification, ProjectionFact,
    },
    heap::symbol::SYMBOL_META_BYTES,
    sqlite::{
        Head, InventoryBudget, InventoryPointProgress, InventorySourceId, InventoryWork, PointKey,
        SqliteStore,
    },
    store::{problem, StoreError, StoreErrorKind},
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
    let (fact, outcomes, coverage_gaps) = match verify(source, expected, &key, meter)? {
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
/// Each exact source or target lookup validates the expected head and layout. The
/// embedding must keep the path bound to its original lineage and use distinct
/// revisions for distinct heads. The source may advance after the final lookup.
///
/// The grant covers all probes and bytes examined. Deferral returns no partial
/// evidence and can be retried at the same key. This operation is read-only.
pub fn verify_point(
    source: &SqliteStore,
    expected: &Head,
    key: &PointKey,
    budget: InventoryBudget,
) -> ProjectionVerificationStep {
    let mut meter = Meter {
        budget,
        work: InventoryWork::default(),
    };
    let progress = verify(source, expected, key, &mut meter);
    ProjectionVerificationStep {
        progress,
        work: meter.work,
    }
}

fn verify(
    source: &SqliteStore,
    expected: &Head,
    key: &PointKey,
    meter: &mut Meter,
) -> Result<ProjectionVerificationProgress, StoreError> {
    use ProjectionVerificationProgress::{Deferred, Missing, Point};

    let profile = projection_profile(&expected.format_version);
    let current = profile
        .as_ref()
        .is_ok_and(|profile| *profile != ScriptProfile::ObjectMethods);
    let step = if current {
        source.read_committed_point(expected, key, meter.remaining())
    } else {
        source.inventory_read_point(expected, key, meter.remaining())
    };
    meter.observe_source(step.work);
    let record = match step.progress? {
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
    if !meter.reserve(1, width) {
        return Ok(Deferred);
    }
    let fact = match classify_projection_point(&expected.format_version, key, &record, width)? {
        ProjectionClassification::Insufficient { .. } => return Ok(Deferred),
        ProjectionClassification::Fact(fact) => fact,
    };
    let profile = profile?;
    let mut outcomes = Vec::new();
    for obligation in projection_obligations(&fact)? {
        let target = obligation
            .header_key()
            .map(|key| (key, MAX_TARGET_HEADER_BYTES))
            .or_else(|| {
                obligation
                    .guest_symbol_metadata_key()
                    .map(|key| (key, SYMBOL_META_BYTES))
            });
        let target_record = if let Some((target, cap)) = target {
            let step = if current {
                source.read_committed_point_bounded(expected, &target, meter.remaining(), Some(cap))
            } else {
                source.inventory_read_point_bounded(expected, &target, meter.remaining(), Some(cap))
            };
            meter.observe_source(step.work);
            match step.progress? {
                InventoryPointProgress::Deferred => return Ok(Deferred),
                InventoryPointProgress::Missing => None,
                InventoryPointProgress::Point(record) => {
                    if !meter.reserve(1, 1 + target.key.len() + record.len()) {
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
        | ProjectionFact::OrdinaryObject { .. }
        | ProjectionFact::Prototype { .. } => Vec::new(),
    }
}
