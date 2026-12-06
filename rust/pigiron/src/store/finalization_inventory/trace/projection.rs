//! One exclusively borrowed projection. A staging failure invalidates the
//! entire private image, so partial facts and cursors cannot be reused.
mod collection;
mod measurement;
use crate::store::finalization_inventory::fuel::Fuel;
#[cfg(all(test, feature = "native-sqlite"))]
pub(crate) use collection::{projected_edits, subsequent_edits};
#[cfg(all(test, feature = "native-sqlite"))]
pub(crate) use measurement::measure;
#[cfg(any(test, feature = "native-finalization"))]
pub(crate) use measurement::prepare_collection;
use std::cell::Cell;

use super::{
    corrupt, weak_paths::Audit, Phase, ProjectionImage, Verification, WeakReferenceCounts,
};
use crate::store::{
    ephemeron::{MarkError, Progress, SnapshotId, Workspace, ADVANCING_BUDGET},
    finalization_inventory::{
        directory_budget,
        marker::{FrozenGraph, GraphBuilder},
        Budget, DirectoryProgress, DirectoryStep, InventoryDirectory, InventoryReader, LocalNode,
        LookupProgress, Work,
    },
    PointKey, StoreError,
};

// This token never leaves the projection. The lifetime of the writer borrow
// and exclusive ownership of its scratch bind this graph to its workspace.
// No constructor accepts external state or allows reattaching an old cursor.
const PRIVATE: SnapshotId = SnapshotId([0; 32]);

// Cold template header: Code, raw link, two array shapes (four probes
// each), and four descriptor/index points. See native-ephemeron-workspace.
const MAX_LOOKUPS: u64 = 14;

#[derive(Default)]
pub(super) struct Reads {
    pub(super) fuel: Fuel,
    max_key: u64,
    max_value: u64,
    remaining: Cell<u64>,
    work: Cell<Work>,
}

impl Reads {
    fn per_lookup(&self) -> Result<Budget, StoreError> {
        let mut limit = directory_budget(self.max_key, self.max_value)
            .ok_or_else(|| corrupt("projection directory bound overflow"))?;
        // Even when a required point is absent, its synthesized address
        // may exceed the longest stored key (notably a Symbol spelling).
        // Allow a full UTF-16 string plus the larger of its framing or a
        // fixed Code, array or regular-expression lookup address.
        limit.logical_bytes = limit
            .logical_bytes
            .checked_add(2 * crate::heap::MAX_STRING_UNITS as u64 + 64)
            .ok_or_else(|| corrupt("projection key bound overflow"))?;
        Ok(limit)
    }

    fn reserve(&self, count: u64) -> Result<Budget, StoreError> {
        let per = self.per_lookup()?;
        let total = |n: u64| {
            n.checked_mul(count)
                .ok_or_else(|| corrupt("projection read allowance overflow"))
        };
        Ok(Budget {
            record_operations: total(per.record_operations)?,
            logical_bytes: total(per.logical_bytes)?,
        })
    }

    pub(super) fn lookup(
        &self,
        directory: &InventoryDirectory<'_>,
        key: &PointKey,
        max: u64,
    ) -> Result<DirectoryStep<LookupProgress>, StoreError> {
        if self.remaining.get() == 0 {
            return Err(corrupt("too many point reads in one projection obligation"));
        }
        let grant = self.per_lookup()?;
        let step = directory.lookup(key, max, grant);
        self.remaining.set(self.remaining.get() - 1);
        if !fits(step.work, grant) {
            return Err(corrupt("point reader exceeded projection allowance"));
        }
        let mut used = self.work.get();
        add(&mut used, step.work);
        self.work.set(used);
        Ok(step)
    }
}

/// Progress in a private read-only trial. Complete means the marker has
/// finished the supplied graph. It never establishes source completeness.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProjectionProgress {
    Deferred,
    Inventory,
    Checking,
    Marking,
    CheckingReferences,
    Complete,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PathEvidence {
    Deferred,
    Incomplete,
    Observed,
    /// No path proved. An absent name and an unmarked name both report
    /// this outcome. It carries no authority to infer death or clear a cell.
    Unproven,
}

/// Read-only reference-path inspection for one exact format-68 inventory.
/// All relationship summaries are private to this handle. Their in-memory
/// footprint grows with the number of facts. No scratch state is published.
pub struct Projection<'a> {
    fuel: Fuel,
    verification: Box<Verification<'a>>,
    phase: ProjectionProgress,
    graph: Option<FrozenGraph>,
    marks: Workspace,
    audit: Audit,
    failed: Option<StoreError>,
}

fn fits(cost: Budget, grant: Budget) -> bool {
    cost.record_operations <= grant.record_operations && cost.logical_bytes <= grant.logical_bytes
}

fn add(total: &mut Work, charge: Work) {
    // Every caller admits the complete bound before allowing any work.
    total.record_operations += charge.record_operations;
    total.logical_bytes += charge.logical_bytes;
}

fn control(grant: Budget, work: &mut Work) -> Option<Budget> {
    let rest = Budget {
        record_operations: grant.record_operations.checked_sub(1)?,
        logical_bytes: grant.logical_bytes.checked_sub(1)?,
    };
    *work = Work {
        record_operations: 1,
        logical_bytes: 1,
    };
    Some(rest)
}

impl<'a> Projection<'a> {
    pub(crate) fn new(source: &'a impl InventoryReader) -> Result<Self, StoreError> {
        Self::with_fuel(source, Fuel::default(), None)
    }

    fn with_fuel(
        source: &'a impl InventoryReader,
        fuel: Fuel,
        history: Option<&'a dyn crate::store::finalization_eligibility::history::HistoryView>,
    ) -> Result<Self, StoreError> {
        let profile = source.registration_profile();
        if profile == super::RegistrationProfile::Cleanup && history.is_none() {
            return Err(corrupt("missing independent cleanup history"));
        }
        let mut directory = source.open_directory()?;
        if directory.registration_profile() != profile {
            return Err(corrupt("registration directory changed Script profile"));
        }
        directory.set_fuel(fuel.clone());
        let mut graph = directory.projection_builder(PRIVATE)?;
        graph.set_fuel(fuel.clone());
        let mut marks = Workspace::new(PRIVATE);
        marks.set_fuel(fuel.clone());
        Ok(Self {
            verification: Box::new(Verification {
                directory,
                history,
                image: ProjectionImage::new(graph, profile),
                current_code: None,
                phase: Phase::Authority(None),
                grant: Reads {
                    fuel: fuel.clone(),
                    ..Reads::default()
                },
            }),
            phase: ProjectionProgress::Inventory,
            graph: None,
            marks,
            fuel,
            audit: Audit::default(),
            failed: None,
        })
    }

    /// An advancing grant given bounds on all visible key and value widths.
    /// Includes the phase/source check and the largest indivisible read set.
    /// Local CPU and auxiliary index maintenance are outside this I/O meter.
    pub fn advancing_budget(max_key: u64, max_value: u64) -> Option<Budget> {
        let reads = Reads {
            max_key,
            max_value,
            ..Reads::default()
        };
        let bound = reads.reserve(MAX_LOOKUPS).ok()?;
        Some(Budget {
            record_operations: bound.record_operations.checked_add(1)?,
            logical_bytes: bound.logical_bytes.checked_add(1)?,
        })
    }

    /// Advance a single private step. Only source, directory, phase and
    /// kernel operations are counted here. These are not guest fuel units.
    pub fn advance(&mut self, budget: Budget) -> DirectoryStep<ProjectionProgress> {
        let mut work = Work::default();
        let outcome = self.step(budget, &mut work);
        if let Err(error) = &outcome {
            self.failed = Some(error.clone());
        }
        DirectoryStep { outcome, work }
    }

    fn ready(&self) -> Result<(), StoreError> {
        if let Some(error) = &self.failed {
            return Err(error.clone());
        }
        self.verification.directory.ready()
    }

    fn step(&mut self, budget: Budget, work: &mut Work) -> Result<ProjectionProgress, StoreError> {
        use ProjectionProgress::*;
        let Some(remaining) = control(budget, work) else {
            return Ok(Deferred);
        };
        self.ready()?;
        let current = &mut self.verification;
        match self.phase {
            Inventory => {
                let read = current.directory.advance(remaining);
                add(work, read.work);
                match read.outcome? {
                    DirectoryProgress::Deferred => return Ok(Deferred),
                    DirectoryProgress::Exhausted => self.phase = Checking,
                    DirectoryProgress::Point { key, value } => {
                        current.grant.max_key = current.grant.max_key.max(key.key.len() as u64);
                        current.grant.max_value = current.grant.max_value.max(value.len() as u64);
                        if current.history.is_none()
                            || !current.image.weak.insert_successor(&key, &value)?
                        {
                            current.image.observe(&key, &value)?;
                        }
                    }
                }
            }
            Checking => {
                let count = match &current.phase {
                    Phase::Templates(_) => MAX_LOOKUPS,
                    Phase::Iterators(_) => 7,
                    Phase::Scalars(_) => 2,
                    Phase::Frames(_)
                    | Phase::Classes(_)
                    | Phase::ClassPlan(_, _)
                    | Phase::Closures(_)
                    | Phase::Generators(_) => 1,
                    _ => 0,
                };
                if !fits(current.grant.reserve(count)?, remaining) {
                    return Ok(Deferred);
                }
                current.grant.remaining.set(count);
                current.grant.work.set(Work::default());
                let prior = current.phase.clone();
                let result = current.advance();
                add(work, current.grant.work.get());
                result?;
                if prior == current.phase {
                    return Err(corrupt("projection failed to advance"));
                }
                if current.phase == Phase::Complete {
                    let builder =
                        std::mem::replace(&mut current.image.graph, GraphBuilder::new(PRIVATE));
                    self.graph = Some(builder.freeze()?);
                    self.phase = Marking;
                }
            }
            Marking => {
                if !fits(ADVANCING_BUDGET, remaining) {
                    return Ok(Deferred);
                }
                let mut graph = self
                    .graph
                    .as_ref()
                    .ok_or_else(|| corrupt("unfrozen projection"))?;
                let step = self.marks.step(PRIVATE, &mut graph, remaining);
                add(work, step.work);
                match step.progress.map_err(|error| match error {
                    MarkError::Source(source) => source,
                    MarkError::Stale => crate::store::problem(
                        crate::store::StoreErrorKind::Stale,
                        "stale projection",
                    ),
                    _ => corrupt("inconsistent frozen projection"),
                })? {
                    Progress::Deferred => return Ok(Deferred),
                    Progress::More => {}
                    // Rehearsal performs discovery and checks every incidence as
                    // it prepares edits. Only standalone path diagnostics need
                    // the separate pass that counts without preparing edits.
                    Progress::Complete if self.fuel.enabled() => self.phase = Complete,
                    Progress::Complete => self.phase = CheckingReferences,
                }
            }
            CheckingReferences => {
                let charge = self.audit.charge(current.image.max_name_width);
                if !fits(charge, remaining) {
                    return Ok(Deferred);
                }
                add(work, charge);
                let graph = self
                    .graph
                    .as_ref()
                    .ok_or_else(|| corrupt("missing weak index"))?;
                if self.audit.step(
                    graph,
                    &self.marks,
                    &current.image.weak,
                    current.image.locator_count,
                )? {
                    self.phase = Complete;
                }
            }
            Complete => {}
            Deferred => return Err(corrupt("invalid stored projection phase")),
        }
        Ok(self.phase)
    }

    /// Aggregate observations only, available after the complete reference
    /// check on this writer view. Missing paths cannot establish death.
    /// An incomplete projection or an insufficient grant returns None.
    pub fn weak_reference_counts(
        &self,
        budget: Budget,
    ) -> DirectoryStep<Option<WeakReferenceCounts>> {
        let mut work = Work::default();
        let outcome = (|| {
            let Some(remaining) = control(budget, &mut work) else {
                return Ok(None);
            };
            self.ready()?;
            let charge = Work {
                record_operations: 1,
                logical_bytes: 4 * 4 * 8,
            };
            if self.phase != ProjectionProgress::Complete || !fits(charge, remaining) {
                return Ok(None);
            }
            add(&mut work, charge);
            Ok(Some(self.audit.counts))
        })();
        DirectoryStep { outcome, work }
    }

    /// Report a possible strong or conditional path only after all phases
    /// completed on this writer. A failed build cannot expose a partial path.
    pub fn witness(&self, node: LocalNode, budget: Budget) -> DirectoryStep<PathEvidence> {
        let mut work = Work::default();
        let outcome = (|| {
            let Some(remaining) = control(budget, &mut work) else {
                return Ok(PathEvidence::Deferred);
            };
            self.ready()?;
            if self.phase != ProjectionProgress::Complete {
                return Ok(PathEvidence::Incomplete);
            }
            let charge = Work {
                record_operations: 2,
                logical_bytes: super::super::marker::node_width(node) + 64,
            };
            if !fits(charge, remaining) {
                return Ok(PathEvidence::Deferred);
            }
            add(&mut work, charge);
            let graph = self
                .graph
                .as_ref()
                .ok_or_else(|| corrupt("missing completed projection"))?;
            Ok(
                if graph
                    .resolve(node)
                    .is_some_and(|id| self.marks.contains(id))
                {
                    PathEvidence::Observed
                } else {
                    PathEvidence::Unproven
                },
            )
        })();
        DirectoryStep { outcome, work }
    }
}

#[cfg(all(test, feature = "native-sqlite"))]
pub(crate) fn witnesses(
    source: &impl InventoryReader,
    grant: Budget,
) -> Result<Vec<(bool, bool)>, StoreError> {
    let scan = finish_fixture(source, grant)?;
    fixture_witnesses(&scan)
}

#[cfg(all(test, feature = "native-sqlite"))]
fn finish_fixture(
    source: &impl InventoryReader,
    grant: Budget,
) -> Result<Projection<'_>, StoreError> {
    finish_scan(Projection::new(source)?, grant)
}

#[cfg(test)]
fn finish_scan(mut scan: Projection<'_>, grant: Budget) -> Result<Projection<'_>, StoreError> {
    use ProjectionProgress::*;
    let with_control = |amount: Budget| Budget {
        record_operations: amount.record_operations + 1,
        logical_bytes: amount.logical_bytes + 1,
    };
    assert_eq!(scan.advance(Budget::default()).outcome?, Deferred);
    while scan.phase != Complete {
        let budget = match scan.phase {
            Inventory => with_control(grant),
            Checking => {
                let bounds = &scan.verification.grant;
                Projection::advancing_budget(bounds.max_key, bounds.max_value).unwrap()
            }
            Marking => with_control(ADVANCING_BUDGET),
            CheckingReferences => {
                with_control(scan.audit.charge(scan.verification.image.max_name_width))
            }
            _ => unreachable!(),
        };
        let previous = scan.phase;
        let step = scan.advance(budget);
        assert!(fits(step.work, budget));
        let state = step.outcome?;
        assert_ne!(state, Deferred, "advancing grant deferred in {previous:?}");
        if previous == Checking && state == Marking {
            assert_eq!(scan.advance(Budget::default()).outcome?, Deferred);
            #[cfg(feature = "native-sqlite")]
            for &(owner, target) in scan.verification.image.cells.values() {
                for node in [owner, target] {
                    assert_eq!(
                        scan.witness(node, ADVANCING_BUDGET).outcome?,
                        PathEvidence::Incomplete
                    );
                }
            }
        }
    }
    Ok(scan)
}

#[cfg(all(test, feature = "native-sqlite"))]
fn fixture_witnesses(scan: &Projection<'_>) -> Result<Vec<(bool, bool)>, StoreError> {
    let probe = |node| -> Result<bool, StoreError> {
        scan.graph
            .as_ref()
            .unwrap()
            .resolve(node)
            .expect("known cell endpoint");
        let step = scan.witness(node, ADVANCING_BUDGET);
        assert!(fits(step.work, ADVANCING_BUDGET));
        Ok(match step.outcome? {
            PathEvidence::Observed => true,
            PathEvidence::Unproven => false,
            other => panic!("no diagnostic membership for {node:?}: {other:?}"),
        })
    };
    scan.verification
        .image
        .cells
        .values()
        .map(|&(owner, target)| Ok((probe(owner)?, probe(target)?)))
        .collect()
}
