//! Bounded verification of one authoritative format 16 point.

use super::Meter;
use crate::{
    heap::projection::{
        classify_projection_point,
        targets::{
            check_projection_obligation, projection_obligations, ProjectionObligation,
            ProjectionObligationStatus, MAX_TARGET_HEADER_BYTES,
        },
        ProjectionClassification, ProjectionFact,
    },
    sqlite::{Head, InventoryBudget, InventoryPointProgress, InventoryWork, PointKey, SqliteStore},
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

    let step = source.inventory_read_point(expected, key, meter.remaining());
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
    let mut outcomes = Vec::new();
    for obligation in projection_obligations(&fact)? {
        let header = if let Some(target) = obligation.header_key() {
            let step = source.inventory_read_point_bounded(
                expected,
                &target,
                meter.remaining(),
                Some(MAX_TARGET_HEADER_BYTES),
            );
            meter.observe_source(step.work);
            match step.progress? {
                InventoryPointProgress::Deferred => return Ok(Deferred),
                InventoryPointProgress::Missing => None,
                InventoryPointProgress::Point(header) => {
                    if !meter.reserve(1, 1 + target.key.len() + header.len()) {
                        return Ok(Deferred);
                    }
                    Some(header)
                }
            }
        } else {
            None
        };
        let status = check_projection_obligation(&obligation, header.as_deref())?;
        outcomes.push((obligation, status));
    }
    let coverage_gaps = match &fact {
        ProjectionFact::CoverageBlocker => vec![ProjectionCoverageGap::SourceFamily],
        ProjectionFact::Property { .. } => vec![ProjectionCoverageGap::OwnKeyIndex],
        ProjectionFact::Prototype { edges, .. } if !edges.is_empty() => {
            vec![ProjectionCoverageGap::PrototypeChain]
        }
        ProjectionFact::AsyncFrameSlot { .. } => vec![ProjectionCoverageGap::AsyncFrameSlot],
        ProjectionFact::NamedRoot { .. }
        | ProjectionFact::OrdinaryObject { .. }
        | ProjectionFact::Prototype { .. } => Vec::new(),
    };
    Ok(Point {
        fact,
        outcomes,
        coverage_gaps,
    })
}
