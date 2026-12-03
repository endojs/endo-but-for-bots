//! Incremental, source-bound format 16 projection into private SQLite scratch storage.

use super::{
    Head, InventoryBookmarkProgress, InventoryBudget, InventoryProgress, InventorySourceId,
    InventoryWork, SqliteStore, StoreError,
};
use crate::heap::projection::{classify_projection_point, ProjectionClassification};

mod receipt;
mod store;
mod verify;

pub use receipt::ProjectionReceipt;
pub use store::ProjectionWorkspace;
use store::{install_bytes, ProjectionPosition};
pub use verify::{
    verify_next, verify_point, ProjectionCoverageGap, ProjectionVerificationBatchProgress,
    ProjectionVerificationBatchStep, ProjectionVerificationProgress, ProjectionVerificationStep,
};

/// Progress made by one ingestion call. Only durable transitions are returned.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProjectionProgress {
    /// The existing position can be retried with a larger grant.
    Deferred,
    /// One point's classified evidence and its exclusive position committed.
    Point,
    /// An empty range's successor position committed.
    RangeBoundary,
    /// The source was validated and the durable position records scan exhaustion.
    /// Coverage blockers may still be present.
    ScanExhausted,
}

/// Failure of a projection ingestion attempt.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ProjectionError {
    /// Source, classification, or scratch failure with a known transaction outcome.
    Store(StoreError),
    /// Reopen the scratch workspace to establish what committed before retrying.
    OutcomeUnknown(StoreError),
}

impl From<StoreError> for ProjectionError {
    fn from(cause: StoreError) -> Self {
        Self::Store(cause)
    }
}

impl std::fmt::Display for ProjectionError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Store(cause) => cause.fmt(formatter),
            Self::OutcomeUnknown(cause) => {
                write!(
                    formatter,
                    "projection outcome is uncertain, reopen the workspace ({cause})"
                )
            }
        }
    }
}

impl std::error::Error for ProjectionError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Store(cause) | Self::OutcomeUnknown(cause) => Some(cause),
        }
    }
}

/// Work charged for the attempt, including work before deferral or error.
#[derive(Debug)]
pub struct ProjectionStep {
    pub progress: Result<ProjectionProgress, ProjectionError>,
    pub work: InventoryWork,
}

/// Attempt at most one native inventory step and atomically install any progress.
///
/// The embedding must keep the source path and lineage token bound to the same
/// physical database, issuing a fresh token on replacement. The workspace stores
/// evidence for the supplied exact head. Each admitted call revalidates that head
/// even at the terminal position. The source may advance after validation.
///
/// The grant covers logical access to source and scratch records, plus the point
/// bytes examined by classification. Increasing the grant on deferral leaves
/// resumption at the same durable position. The returned SQLite statement counters
/// describe the native inventory and bookmark probes.
pub fn ingest_next(
    source: &SqliteStore,
    workspace: &mut ProjectionWorkspace,
    expected: &Head,
    source_id: InventorySourceId,
    budget: InventoryBudget,
) -> ProjectionStep {
    let mut meter = Meter {
        budget,
        work: InventoryWork::default(),
    };
    let progress = ingest(source, workspace, expected, source_id, &mut meter);
    ProjectionStep {
        progress,
        work: meter.work,
    }
}

struct Meter {
    budget: InventoryBudget,
    work: InventoryWork,
}

impl Meter {
    fn remaining(&self) -> InventoryBudget {
        InventoryBudget {
            record_operations: self.budget.record_operations - self.work.record_operations,
            logical_bytes: self.budget.logical_bytes - self.work.logical_bytes,
        }
    }

    fn reserve(&mut self, operations: u64, width: usize) -> bool {
        let remaining = self.remaining();
        if operations > remaining.record_operations || width as u64 > remaining.logical_bytes {
            return false;
        }
        self.work.record_operations += operations;
        self.work.logical_bytes += width as u64;
        true
    }

    fn observe_source(&mut self, work: InventoryWork) {
        self.work.record_operations += work.record_operations;
        self.work.logical_bytes += work.logical_bytes;
        self.work.vm_steps += work.vm_steps;
        self.work.fullscan_steps += work.fullscan_steps;
        self.work.schema_fullscan_steps += work.schema_fullscan_steps;
        self.work.sorts += work.sorts;
        self.work.autoindex_rows += work.autoindex_rows;
    }
}

fn validate_binding(
    source: &SqliteStore,
    workspace: &ProjectionWorkspace,
    expected: &Head,
    source_id: InventorySourceId,
    meter: &mut Meter,
) -> Result<bool, ProjectionError> {
    let validated = source.validate_projection_source(expected, meter.remaining());
    meter.observe_source(validated.work);
    if matches!(validated.progress?, InventoryBookmarkProgress::Deferred) {
        return Ok(false);
    }

    let binding_bytes = source_id.0.len()
        + source.path.as_os_str().as_encoded_bytes().len()
        + expected.format_version.len()
        + expected.revision.len()
        + expected.frontier.len()
        + expected.consumer.len();
    if !meter.reserve(1, binding_bytes) {
        return Ok(false);
    }
    workspace.check_binding(&source.path, source_id, expected)?;
    Ok(true)
}

fn ingest(
    source: &SqliteStore,
    workspace: &mut ProjectionWorkspace,
    expected: &Head,
    source_id: InventorySourceId,
    meter: &mut Meter,
) -> Result<ProjectionProgress, ProjectionError> {
    use ProjectionProgress::{Deferred, Point, RangeBoundary, ScanExhausted};

    if !validate_binding(source, workspace, expected, source_id, meter)? {
        return Ok(Deferred);
    }
    if !meter.reserve(1, 8) {
        return Ok(Deferred);
    }
    let position_bytes = workspace.position_size()?;
    if !meter.reserve(1, position_bytes) {
        return Ok(Deferred);
    }
    let Some(old) = workspace.position(position_bytes)? else {
        return Ok(Deferred);
    };
    let cursor = match &old {
        ProjectionPosition::Start => None,
        ProjectionPosition::Bookmark(bookmark) => {
            let step =
                source.restore_inventory_bookmark(expected, source_id, bookmark, meter.remaining());
            meter.observe_source(step.work);
            match step.progress? {
                InventoryBookmarkProgress::Deferred => return Ok(Deferred),
                InventoryBookmarkProgress::Ready(cursor) => Some(cursor),
            }
        }
        ProjectionPosition::Complete => return Ok(ScanExhausted),
    };

    let step = source.inventory_next(expected, cursor.as_ref(), meter.remaining());
    meter.observe_source(step.work);
    let (cursor, fact, progress) = match step.progress? {
        InventoryProgress::Deferred => return Ok(Deferred),
        InventoryProgress::Point { cursor, value } => {
            let key = cursor.key().ok_or_else(|| {
                super::problem(super::StoreErrorKind::Corrupt, "point cursor has no key")
            })?;
            let width = 1 + key.key.len() + value.len();
            if !meter.reserve(1, width) {
                return Ok(Deferred);
            }
            let fact =
                match classify_projection_point(&expected.format_version, key, &value, width)? {
                    ProjectionClassification::Insufficient { .. } => return Ok(Deferred),
                    ProjectionClassification::Fact(fact) => fact,
                };
            (Some(cursor), Some(fact), Point)
        }
        InventoryProgress::RangeBoundary(cursor) => (Some(cursor), None, RangeBoundary),
        InventoryProgress::Exhausted => (None, None, ScanExhausted),
    };

    let next = match &cursor {
        Some(cursor) => {
            let step = source.inventory_bookmark(expected, source_id, cursor, meter.remaining());
            meter.observe_source(step.work);
            match step.progress? {
                InventoryBookmarkProgress::Deferred => return Ok(Deferred),
                InventoryBookmarkProgress::Ready(bytes) => ProjectionPosition::Bookmark(bytes),
            }
        }
        None => ProjectionPosition::Complete,
    };
    let evidence = cursor
        .as_ref()
        .and_then(|cursor| cursor.key())
        .zip(fact.as_ref());
    // Compare and write the position. A point also needs a fact key check and write.
    let install_operations = if evidence.is_some() { 4 } else { 2 };
    if !meter.reserve(install_operations, install_bytes(&old, &next, evidence)) {
        return Ok(Deferred);
    }
    workspace.install(&old, &next, evidence)?;
    Ok(progress)
}
