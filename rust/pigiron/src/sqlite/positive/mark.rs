//! Bounded immutable projection queries and a metered adapter to the strong marker.

use std::path::Path;

use crate::{
    heap::ObjectId,
    sqlite::mark::{
        Budget, MarkError, MarkSource, MarkWorkspace, NodeId, Progress, SnapshotId, Work,
        ADVANCING_BUDGET,
    },
    store::{problem, PointKey, StoreError, StoreErrorKind},
};

use super::{
    corrupt, object_node, Binding, Meter, Phase, PositiveProjection, StepError, StepResult,
};

// Setup includes file/header admission, writer configuration, the fixed catalog,
// snapshot/cursor validation and transaction boundaries. Creation also builds
// and publishes the separate no-clobber workspace before opening it.
const OPEN_OPERATIONS: u64 = 16;
const CREATE_OPERATIONS: u64 = OPEN_OPERATIONS + 20;
const SETUP_BYTES: u64 = 1024;

/// A handle to a verified immutable generation of the selected positive graph.
pub struct Frozen<'a> {
    projection: &'a PositiveProjection,
    binding: &'a Binding,
}

/// The marker is scoped to the frozen graph on which it was opened.
pub struct PositiveMark {
    workspace: MarkWorkspace,
    snapshot: SnapshotId,
    uncertain: Option<StoreError>,
}

/// Mark-interface work is separate from the caller's projection meter.
/// Unsettled marker transactions do not expose their final interface work.
#[derive(Debug, Eq, PartialEq)]
pub struct PositiveMarkStep {
    pub progress: StepResult<Progress>,
    pub work: Option<Work>,
}

/// Absence of a witness does not determine reachability outside this graph.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Witness {
    Witnessed,
    NoWitness,
}

impl PositiveProjection {
    /// Obtain a read-only view only after the exact scratch generation freezes.
    pub fn frozen<'a>(&'a self, binding: &'a Binding, meter: &mut Meter) -> StepResult<Frozen<'a>> {
        require_frozen(self, binding, meter)?;
        Ok(Frozen {
            projection: self,
            binding,
        })
    }
}

impl Frozen<'_> {
    fn snapshot(&self) -> SnapshotId {
        SnapshotId(self.binding.generation)
    }

    pub fn next_root(
        &self,
        after: Option<NodeId>,
        meter: &mut Meter,
    ) -> StepResult<Option<NodeId>> {
        self.projection
            .scratch
            .next_root(self.binding, after, meter)
    }

    pub fn next_edge(
        &self,
        source: NodeId,
        after: Option<NodeId>,
        meter: &mut Meter,
    ) -> StepResult<Option<NodeId>> {
        self.projection
            .scratch
            .next_edge(self.binding, source, after, meter)
    }

    pub fn next_issue(
        &self,
        after: Option<&PointKey>,
        meter: &mut Meter,
    ) -> StepResult<Option<PointKey>> {
        require_frozen(self.projection, self.binding, meter)?;
        self.projection
            .scratch
            .next_issue(self.binding, after, meter)
    }

    /// Return redacted historical evidence for one selected resolver pin.
    pub fn pin_witness(
        &self,
        serial: std::num::NonZeroU128,
        meter: &mut Meter,
    ) -> StepResult<Option<super::PinWitness>> {
        require_frozen(self.projection, self.binding, meter)?;
        self.projection
            .scratch
            .pin_witness(self.binding, serial, meter)
    }

    /// Prepay the fixed native marker setup separately from marker transition work.
    pub fn initialize_mark(&self, path: &Path, meter: &mut Meter) -> StepResult<PositiveMark> {
        self.prepare_workspace(path, CREATE_OPERATIONS, meter)?;
        let snapshot = self.snapshot();
        Ok(PositiveMark {
            workspace: MarkWorkspace::initialize(path, snapshot)?,
            snapshot,
            uncertain: None,
        })
    }

    pub fn open_mark(&self, path: &Path, meter: &mut Meter) -> StepResult<PositiveMark> {
        self.prepare_workspace(path, OPEN_OPERATIONS, meter)?;
        let snapshot = self.snapshot();
        Ok(PositiveMark {
            workspace: MarkWorkspace::open(path, snapshot)?,
            snapshot,
            uncertain: None,
        })
    }

    fn prepare_workspace(&self, path: &Path, operations: u64, meter: &mut Meter) -> StepResult<()> {
        require_frozen(self.projection, self.binding, meter)?;
        let bytes = SETUP_BYTES
            .checked_add(path.as_os_str().as_encoded_bytes().len() as u64)
            .ok_or_else(|| corrupt("positive marker path width overflow"))?;
        meter.debit(operations, bytes)
    }

    /// Advance at most one strong mark transition.
    ///
    /// The marker budget covers interface operations. The separate meter covers
    /// frozen graph validation, selected indexed probes and the native marker
    /// transaction envelope, including possible cursor reconciliation. The setup
    /// and transaction envelopes are logical allowances for fixed operations.
    /// SQLite's internal file I/O and parsing are outside these allowances.
    pub fn mark_step(
        &self,
        marker: &mut PositiveMark,
        budget: Budget,
        meter: &mut Meter,
    ) -> PositiveMarkStep {
        if budget.record_operations < ADVANCING_BUDGET.record_operations
            || budget.logical_bytes < ADVANCING_BUDGET.logical_bytes
        {
            return PositiveMarkStep {
                progress: Ok(Progress::Deferred),
                work: Some(Work::default()),
            };
        }

        let admitted = marker
            .check_snapshot(self.snapshot(), meter)
            .and_then(|()| require_frozen(self.projection, self.binding, meter))
            .and_then(|()| meter.debit(4, 66));
        if let Err(error) = admitted {
            return PositiveMarkStep {
                progress: Err(error),
                work: Some(Work::default()),
            };
        }

        let mut source = FrozenSource {
            graph: self,
            meter,
            error: None,
        };
        match marker.workspace.step(self.snapshot(), &mut source, budget) {
            Ok(step) => {
                let progress = match step.progress {
                    Ok(progress) => Ok(progress),
                    Err(MarkError::Stale) => Err(stale("positive marker snapshot changed")),
                    Err(MarkError::InvalidSuccessor) => {
                        Err(corrupt("invalid frozen graph successor"))
                    }
                    Err(MarkError::Source(error)) => {
                        Err(source.error.unwrap_or_else(|| error.into()))
                    }
                };
                PositiveMarkStep {
                    progress,
                    work: Some(step.work),
                }
            }
            Err(error) => {
                marker.uncertain = Some(error.cause.clone());
                PositiveMarkStep {
                    progress: Err(StepError::Uncertain(error.cause)),
                    work: None,
                }
            }
        }
    }

    pub fn object_witness(
        &self,
        marker: &PositiveMark,
        object: ObjectId,
        meter: &mut Meter,
    ) -> StepResult<Witness> {
        marker.check_snapshot(self.snapshot(), meter)?;
        require_frozen(self.projection, self.binding, meter)?;
        witness(marker, object_node(object)?, meter)
    }

    /// Return evidence only for an exact verified companion with a marked owner.
    pub fn wrapper_witness(
        &self,
        marker: &PositiveMark,
        companion: &PointKey,
        meter: &mut Meter,
    ) -> StepResult<Witness> {
        marker.check_snapshot(self.snapshot(), meter)?;
        let owner = self
            .projection
            .scratch
            .wrapper_owner(self.binding, companion, meter)?;
        match owner {
            Some(owner) => witness(marker, owner, meter),
            None => Ok(Witness::NoWitness),
        }
    }
}

impl PositiveMark {
    fn check_snapshot(&self, expected: SnapshotId, meter: &mut Meter) -> StepResult<()> {
        meter.debit(1, 64)?;
        if let Some(error) = &self.uncertain {
            return Err(StepError::Uncertain(error.clone()));
        }
        if self.snapshot != expected {
            return Err(stale(
                "positive marker snapshot differs from the frozen generation",
            ));
        }
        Ok(())
    }
}

fn require_frozen(
    projection: &PositiveProjection,
    binding: &Binding,
    meter: &mut Meter,
) -> StepResult<()> {
    let position = projection.position(binding, meter)?;
    if position.phase != Phase::Frozen {
        return Err(stale("positive projection is not frozen"));
    }
    Ok(())
}

fn stale(message: &str) -> StepError {
    problem(StoreErrorKind::Stale, message).into()
}

fn witness(marker: &PositiveMark, node: NodeId, meter: &mut Meter) -> StepResult<Witness> {
    // This exact membership check is outside a mark step and its interface budget.
    meter.debit(4, 65)?;
    Ok(if marker.workspace.is_marked(marker.snapshot, node)? {
        Witness::Witnessed
    } else {
        Witness::NoWitness
    })
}

struct FrozenSource<'a, 'b, 'c> {
    graph: &'a Frozen<'b>,
    meter: &'c mut Meter,
    error: Option<StepError>,
}

impl FrozenSource<'_, '_, '_> {
    fn record<T>(&mut self, result: StepResult<T>) -> Result<T, StoreError> {
        result.map_err(|error| {
            let transport = match &error {
                StepError::Store(error) | StepError::Uncertain(error) => error.clone(),
                StepError::Deferred => {
                    problem(StoreErrorKind::Storage, "frozen graph probe deferred")
                }
            };
            // The marker sees a source error, so it does not install an update.
            // Recover the original typed result after the marker rolls back.
            self.error = Some(error);
            transport
        })
    }
}

impl MarkSource for FrozenSource<'_, '_, '_> {
    fn snapshot(&self) -> SnapshotId {
        self.graph.snapshot()
    }

    fn next_root(&mut self, after: Option<NodeId>) -> Result<Option<NodeId>, StoreError> {
        let result = self.graph.next_root(after, self.meter);
        self.record(result)
    }

    fn next_edge(
        &mut self,
        source: NodeId,
        after: Option<NodeId>,
    ) -> Result<Option<NodeId>, StoreError> {
        let result = self.graph.next_edge(source, after, self.meter);
        self.record(result)
    }
}
