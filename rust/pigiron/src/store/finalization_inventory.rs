//! FINREACH-INVENTORY-1: logical points of one quiescent format-68 writer.
//!
//! This host diagnostic exposes no liveness or cleanup authority. A complete
//! walk starts at None and uses only the cursor returned with each point.
//! Retain the previous cursor on deferral. Dropping the borrow to edit the
//! group requires starting a new walk, even if no logical bytes changed.

use std::rc::Rc;

mod directory;
pub(crate) mod fuel;
pub use directory::{
    directory_budget, DirectoryProgress, DirectoryStep, InventoryDirectory, LookupProgress,
};
pub use fuel::CollectionMeasurement;

pub mod marker;
pub(crate) mod trace;
pub use trace::{PathCounts, PathEvidence, Projection, ProjectionProgress, WeakReferenceCounts};

pub use super::gc_queries::{Budget, Work};
use super::{problem, PointKey, StoreError, StoreErrorKind};
pub use crate::heap::finalization_reachability::references::{
    local_references, Allocator, AsyncCompletion, AsyncSlotKind, AsyncValueEncoding,
    EnumerationName, LocalFact, LocalNode, SpreadPart,
};

fn corrupt(reason: &'static str) -> StoreError {
    problem(StoreErrorKind::Corrupt, reason)
}

/// Conservative advancing grant for one inventory step in either native
/// adapter. Supply bounds covering every key in the view (including the
/// resume key and other partitions' heads) and the selected body. This
/// computes a grant, without asserting that an image obeys those bounds.
pub fn advancing_budget(max_key_bytes: u64, max_body_bytes: u64) -> Option<Budget> {
    // SQLite is the larger bound. Include physical Set representatives
    // even in views with shorter keys. Eight ordered probes (six tables
    // and two packs) carry input and output keys. Five exact pack probes
    // each reserve a key and 36 bytes. One gap check uses two bounds.
    // The final exact read covers the selected key and value. Include the
    // public source check. The inline mask case fits the same allowance.
    let key = max_key_bytes.max(26);
    let framing = 1 + 8 * 17 + 5 * (9 + 26 + 36) + 10 + 9;
    let logical_bytes = key
        .checked_mul(8 * 2 + 2 + 1)?
        .checked_add(framing)?
        .checked_add(max_body_bytes)?;
    Some(Budget {
        record_operations: 1 + 8 + 5 + 1 + 1,
        logical_bytes,
    })
}

#[derive(Debug)]
pub struct InventoryCursor {
    source: Rc<()>,
    key: PointKey,
}

impl InventoryCursor {
    pub fn key(&self) -> &PointKey {
        &self.key
    }
}

#[derive(Debug)]
pub enum InventoryResult {
    Deferred,
    Point {
        cursor: InventoryCursor,
        value: Vec<u8>,
    },
    Exhausted,
}

#[derive(Debug)]
pub struct InventoryAttempt {
    pub outcome: Result<InventoryResult, StoreError>,
    pub work: Work,
}

pub trait FinalizationInventorySource {
    /// Seek one visible point in namespace and unsigned key order. The
    /// allowance covers this attempt, including unsuccessful probes.
    fn next_point(&self, after: Option<&InventoryCursor>, budget: Budget) -> InventoryAttempt;
}

pub(crate) enum InventoryProgress {
    Deferred,
    Point { key: PointKey, value: Vec<u8> },
    Exhausted,
}

pub(crate) struct InventoryStep {
    pub outcome: Result<InventoryProgress, StoreError>,
    pub work: Work,
}

pub(crate) trait InventoryReader {
    fn registration_profile(&self) -> crate::heap::finalization_reachability::RegistrationProfile;
    fn identity(&self) -> &Rc<()>;
    fn check_current(&self) -> Result<(), StoreError>;
    fn open_directory(&self) -> Result<InventoryDirectory<'_>, StoreError>;
    fn read_after_with(
        &self,
        after: Option<&PointKey>,
        budget: Budget,
        before_copy: &mut dyn FnMut(&PointKey, u64) -> Result<(), StoreError>,
    ) -> InventoryStep;

    #[cfg(all(test, feature = "native-sqlite"))]
    fn read_after(&self, after: Option<&PointKey>, budget: Budget) -> InventoryStep {
        self.read_after_with(after, budget, &mut |_, _| Ok(()))
    }
}

impl<T: InventoryReader + ?Sized> FinalizationInventorySource for T {
    fn next_point(&self, after: Option<&InventoryCursor>, budget: Budget) -> InventoryAttempt {
        next_point_with(self, after, budget, &mut |_, _| Ok(()))
    }
}

fn next_point_with(
    source: &(impl InventoryReader + ?Sized),
    after: Option<&InventoryCursor>,
    budget: Budget,
    before_copy: &mut dyn FnMut(&PointKey, u64) -> Result<(), StoreError>,
) -> InventoryAttempt {
    if budget.record_operations == 0 || budget.logical_bytes == 0 {
        return InventoryAttempt {
            outcome: Ok(InventoryResult::Deferred),
            work: Work::default(),
        };
    }
    // Reserve the live source/cursor check, including a failed binding.
    let mut work = Work {
        record_operations: 1,
        logical_bytes: 1,
    };
    if after.is_some_and(|cursor| !Rc::ptr_eq(&cursor.source, source.identity())) {
        return InventoryAttempt {
            outcome: Err(problem(
                StoreErrorKind::Stale,
                "different finalization inventory view",
            )),
            work,
        };
    }
    let after = after.map(InventoryCursor::key);
    let step = source.read_after_with(
        after,
        Budget {
            record_operations: budget.record_operations - 1,
            logical_bytes: budget.logical_bytes - 1,
        },
        before_copy,
    );
    work.record_operations += step.work.record_operations;
    work.logical_bytes += step.work.logical_bytes;
    let outcome = step.outcome.and_then(|progress| {
        Ok(match progress {
            InventoryProgress::Deferred => InventoryResult::Deferred,
            InventoryProgress::Exhausted => InventoryResult::Exhausted,
            InventoryProgress::Point { key, value } => {
                if after.is_some_and(|previous| previous >= &key) {
                    return Err(problem(
                        StoreErrorKind::Corrupt,
                        "unordered finalization inventory",
                    ));
                }
                InventoryResult::Point {
                    cursor: InventoryCursor {
                        source: source.identity().clone(),
                        key,
                    },
                    value,
                }
            }
        })
    });
    InventoryAttempt { outcome, work }
}
