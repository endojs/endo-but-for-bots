//! Private, source-bound projection of native active registration cells.

#[cfg(feature = "native-sqlite")]
mod sqlite;

use core::{
    num::NonZeroU64,
    ops::Bound::{Excluded, Included},
};
use std::{collections::BTreeSet, rc::Rc};

use crate::{
    compiler::ScriptProfile,
    heap::{
        finalization_cells::{MAX_ACTIVE_CELL_BYTES, MAX_TARGET_BYTES},
        weak, ObjectId,
    },
};

use super::{
    gc_queries::{Budget, Work},
    problem, StoreError, StoreErrorKind,
};

/// Complete canonical profile-68 weak identity, including its namespace.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct FinalizationTarget(Vec<u8>);

impl FinalizationTarget {
    /// Parse a canonical weak identity. Its presence is a separate source fact.
    pub fn from_canonical(bytes: &[u8]) -> Result<Self, StoreError> {
        weak::decode_key(ScriptProfile::FinalizationRegistry68, bytes)?;
        Ok(Self(bytes.to_vec()))
    }
}

/// Address of an active registration. Ordering within a target is owner, then cell.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct ActiveRegistration {
    pub owner: ObjectId,
    pub cell: NonZeroU64,
}

/// Continuation for one exact target and one completed projection.
#[derive(Clone, Debug)]
pub struct TargetCursor {
    workspace: Rc<()>,
    target: FinalizationTarget,
    after: ActiveRegistration,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProjectionProgress {
    Deferred,
    More,
    Complete,
}

#[derive(Debug)]
pub enum TargetProgress {
    Deferred,
    Incomplete,
    Hit(ActiveRegistration, TargetCursor),
    /// Exhaustion in this diagnostic image's active-cell projection.
    Exhausted,
}

#[derive(Debug)]
pub struct ProjectionStep<T> {
    pub outcome: Result<T, StoreError>,
    pub work: Work,
}

// Trusted adapters authenticate a complete registration partition on the same
// view they read here. An implementation must never retarget an identity.
pub(crate) trait VerifiedActiveRegistrations: Sized {
    fn identity(&self) -> &Rc<()>;

    fn allocate_projection(&self) -> Result<FinalizationProjection, StoreError>;

    fn check_current(&self) -> Result<(), StoreError>;

    fn next_registration(
        &self,
        after: Option<ActiveRegistration>,
    ) -> Result<Option<(FinalizationTarget, ActiveRegistration)>, StoreError>;
}

/// Indexed registration queries for a verified committed or quiescent writer view.
/// A successful build certifies only the active cells of this view. Keep using
/// the same source and projection when continuing a target query.
pub trait FinalizationProjectionSource {
    fn start_projection(&self) -> Result<FinalizationProjection, StoreError>;

    fn advance(
        &self,
        projection: &mut FinalizationProjection,
        budget: Budget,
    ) -> ProjectionStep<ProjectionProgress>;

    fn seek(
        &self,
        projection: &FinalizationProjection,
        target: &FinalizationTarget,
        after: Option<&TargetCursor>,
        budget: Budget,
    ) -> ProjectionStep<TargetProgress>;
}

impl<T: VerifiedActiveRegistrations> FinalizationProjectionSource for T {
    fn start_projection(&self) -> Result<FinalizationProjection, StoreError> {
        self.check_current()?;
        self.allocate_projection()
    }

    fn advance(
        &self,
        projection: &mut FinalizationProjection,
        budget: Budget,
    ) -> ProjectionStep<ProjectionProgress> {
        projection.advance(self, budget)
    }

    fn seek(
        &self,
        projection: &FinalizationProjection,
        target: &FinalizationTarget,
        after: Option<&TargetCursor>,
        budget: Budget,
    ) -> ProjectionStep<TargetProgress> {
        projection.seek(self, target, after, budget)
    }
}

enum TargetIndex {
    Memory(BTreeSet<(FinalizationTarget, ActiveRegistration)>),
    #[cfg(feature = "native-sqlite")]
    Sqlite(sqlite::Scratch),
}

/// Resumable private scratch for a verified active-registration image.
/// Each funded advance or seek charges its full fixed allowance.
/// Completion establishes only the diagnostic by-target access path.
pub struct FinalizationProjection {
    source: Rc<()>,
    workspace: Rc<()>,
    after: Option<ActiveRegistration>,
    rows: TargetIndex,
    complete: bool,
}

impl FinalizationProjection {
    /// Budget for one active-cell build or completion transition.
    // Source identity, ordered key seek, two writer-overlay frame probes,
    // scratch index insertion and checked cursor update. Reserve for a full
    // frame from either overlay plus both cursor bounds and the index entry.
    pub const BUILD_ALLOWANCE: Budget = Budget {
        record_operations: 6,
        logical_bytes: (3 * 17 + 2 * MAX_ACTIVE_CELL_BYTES + MAX_TARGET_BYTES + 3 * 16 + 1) as u64,
    };

    /// Budget for one exact target seek.
    // Source check and exact index seek. Includes both bounds and one returned
    // key, including the copy retained by the returned continuation.
    pub const SEEK_ALLOWANCE: Budget = Budget {
        record_operations: 2,
        logical_bytes: (4 * (MAX_TARGET_BYTES + 16)) as u64,
    };

    pub(crate) fn new(source: &impl VerifiedActiveRegistrations) -> Self {
        Self::with_index(source, TargetIndex::Memory(BTreeSet::new()))
    }

    #[cfg(feature = "native-sqlite")]
    pub(crate) fn new_sqlite(
        source: &impl VerifiedActiveRegistrations,
    ) -> Result<Self, StoreError> {
        Ok(Self::with_index(
            source,
            TargetIndex::Sqlite(sqlite::Scratch::new()?),
        ))
    }

    fn with_index(source: &impl VerifiedActiveRegistrations, rows: TargetIndex) -> Self {
        Self {
            source: source.identity().clone(),
            workspace: Rc::new(()),
            after: None,
            rows,
            complete: false,
        }
    }

    fn check_current(&self, source: &impl VerifiedActiveRegistrations) -> Result<(), StoreError> {
        if !Rc::ptr_eq(&self.source, source.identity()) {
            return Err(problem(
                StoreErrorKind::Stale,
                "different finalization projection source",
            ));
        }
        source.check_current()
    }

    pub(crate) fn advance(
        &mut self,
        source: &impl VerifiedActiveRegistrations,
        budget: Budget,
    ) -> ProjectionStep<ProjectionProgress> {
        funded(
            budget,
            Self::BUILD_ALLOWANCE,
            ProjectionProgress::Deferred,
            || {
                self.check_current(source)?;
                #[cfg(feature = "native-sqlite")]
                if let TargetIndex::Sqlite(scratch) = &self.rows {
                    scratch.available()?;
                }
                if self.complete {
                    return Ok(ProjectionProgress::Complete);
                }
                match source.next_registration(self.after)? {
                    Some((target, registration)) => {
                        if self.after.is_some_and(|after| after >= registration) {
                            return Err(problem(
                                StoreErrorKind::Corrupt,
                                "unordered finalization source",
                            ));
                        }
                        match &mut self.rows {
                            TargetIndex::Memory(rows) => {
                                rows.insert((target, registration));
                            }
                            #[cfg(feature = "native-sqlite")]
                            TargetIndex::Sqlite(scratch) => {
                                scratch.advance(self.after, Some((&target, registration)))?;
                            }
                        }
                        self.after = Some(registration);
                        Ok(ProjectionProgress::More)
                    }
                    None => {
                        #[cfg(feature = "native-sqlite")]
                        if let TargetIndex::Sqlite(scratch) = &mut self.rows {
                            scratch.advance(self.after, None)?;
                        }
                        self.complete = true;
                        Ok(ProjectionProgress::Complete)
                    }
                }
            },
        )
    }

    pub(crate) fn seek(
        &self,
        source: &impl VerifiedActiveRegistrations,
        target: &FinalizationTarget,
        after: Option<&TargetCursor>,
        budget: Budget,
    ) -> ProjectionStep<TargetProgress> {
        funded(
            budget,
            Self::SEEK_ALLOWANCE,
            TargetProgress::Deferred,
            || {
                self.check_current(source)?;
                #[cfg(feature = "native-sqlite")]
                if let TargetIndex::Sqlite(scratch) = &self.rows {
                    scratch.available()?;
                }
                if let Some(after) = after {
                    if !Rc::ptr_eq(&self.workspace, &after.workspace) || target != &after.target {
                        return Err(problem(
                            StoreErrorKind::Stale,
                            "different finalization target range",
                        ));
                    }
                }
                if !self.complete {
                    return Ok(TargetProgress::Incomplete);
                }
                if after.is_some_and(|cursor| cursor.after == max_registration()) {
                    // Excluding the upper key leaves an empty range.
                    return Ok(TargetProgress::Exhausted);
                }
                let matched = match &self.rows {
                    TargetIndex::Memory(rows) => {
                        let start = after.map_or_else(
                            || Included((target.clone(), registration_bound(NonZeroU64::MIN))),
                            |cursor| Excluded((target.clone(), cursor.after)),
                        );
                        let end = Included((target.clone(), max_registration()));
                        rows.range((start, end)).next().map(|(_, row)| *row)
                    }
                    #[cfg(feature = "native-sqlite")]
                    TargetIndex::Sqlite(scratch) => {
                        scratch.seek(target, after.map(|cursor| cursor.after))?
                    }
                };
                Ok(match matched {
                    Some(registration) => TargetProgress::Hit(
                        registration,
                        TargetCursor {
                            workspace: self.workspace.clone(),
                            target: target.clone(),
                            after: registration,
                        },
                    ),
                    None => TargetProgress::Exhausted,
                })
            },
        )
    }
}

fn registration_bound(number: NonZeroU64) -> ActiveRegistration {
    ActiveRegistration {
        owner: number.into(),
        cell: number,
    }
}

fn max_registration() -> ActiveRegistration {
    registration_bound(NonZeroU64::MAX)
}

fn funded<T>(
    budget: Budget,
    required: Budget,
    deferred: T,
    run: impl FnOnce() -> Result<T, StoreError>,
) -> ProjectionStep<T> {
    if budget.record_operations < required.record_operations
        || budget.logical_bytes < required.logical_bytes
    {
        return ProjectionStep {
            outcome: Ok(deferred),
            work: Work::default(),
        };
    }
    ProjectionStep {
        outcome: run(),
        work: required,
    }
}
