//! Private post-mark cursor. A step consumes its old phase and returns the
//! sole successor, carrying the same scratch. An error drops both together.
use super::super::{add, control, fits, Budget, DirectoryStep, Work};
use super::{
    bounds, checked_ordinal, collection_key, corrupt, key, weak, Audit, BTreeMap, Change,
    FrozenGraph, NonZeroU64, PointKey, PreparedEdits, Projection, ProjectionProgress, Scratch,
    StoreError, WeakLocator,
};
use crate::store::finalization_eligibility::Order;

pub(super) enum Progress {
    Deferred,
    Advanced,
    Complete,
}

enum Phase {
    Clock,
    Discovery(Scratch),
    Prior(Scratch, Option<Order>),
    Validate(PreparedEdits),
    Done(PreparedEdits),
}

pub(super) struct Preparation<'p, 'a> {
    scan: &'p Projection<'a>,
    graph: &'p FrozenGraph,
    collection: NonZeroU64,
    audit: Audit,
    order: OrderCheck,
    phase: Option<Phase>,
}

pub(super) struct OrderCheck {
    after: Option<PointKey>,
    remaining: u64,
}

impl OrderCheck {
    pub(super) fn new(remaining: u64) -> Self {
        Self {
            after: None,
            remaining,
        }
    }

    pub(super) fn accept(&mut self, edit: &Change) -> Result<(), StoreError> {
        if self.after.as_ref().is_some_and(|prior| prior >= key(edit)) {
            return Err(corrupt("unordered collection edits"));
        }
        self.remaining = self
            .remaining
            .checked_sub(1)
            .ok_or_else(|| corrupt("surplus collection edit"))?;
        self.after = Some(key(edit).clone());
        Ok(())
    }

    pub(super) fn end(&self) -> Result<(), StoreError> {
        if self.remaining != 0 {
            return Err(corrupt("incomplete collection edits"));
        }
        Ok(())
    }
}

impl<'p, 'a> Preparation<'p, 'a> {
    pub(super) fn new(scan: &'p Projection<'a>) -> Result<Self, StoreError> {
        scan.ready()?;
        if scan.phase != ProjectionProgress::Complete {
            return Err(corrupt("collection projection has not completed"));
        }
        Ok(Self {
            scan,
            graph: scan
                .graph
                .as_ref()
                .ok_or_else(|| corrupt("missing collection graph"))?,
            collection: checked_ordinal(scan.verification.image.weak.collection())?,
            audit: Audit::default(),
            order: OrderCheck::new(1), // The input already paid for the clock.
            phase: Some(Phase::Clock),
        })
    }

    fn cost(&self) -> Result<Budget, StoreError> {
        let current = &self.scan.verification;
        let width = current.image.max_name_width;
        let max_key = current.grant.max_key;
        Ok(
            match self
                .phase
                .as_ref()
                .ok_or_else(|| corrupt("failed collection preparation"))?
            {
                Phase::Clock => bounds::clock(),
                Phase::Discovery(_) => bounds::discovery(&self.audit, width, max_key)?,
                Phase::Prior(..) => bounds::pending(width, max_key)?,
                Phase::Validate(_) => bounds::order(),
                Phase::Done(_) => Budget::default(),
            },
        )
    }

    pub(super) fn grant(&self) -> Result<Budget, StoreError> {
        let cost = self.cost()?;
        let control = |n: u64| {
            n.checked_add(1)
                .ok_or_else(|| corrupt("collection grant overflow"))
        };
        Ok(Budget {
            record_operations: control(cost.record_operations)?,
            logical_bytes: control(cost.logical_bytes)?,
        })
    }

    pub(super) fn advance(&mut self, grant: Budget) -> DirectoryStep<Progress> {
        let mut work = Work::default();
        let outcome = self.step(grant, &mut work);
        if outcome.is_err() {
            self.phase = None;
        }
        DirectoryStep { work, outcome }
    }

    fn step(&mut self, grant: Budget, work: &mut Work) -> Result<Progress, StoreError> {
        let Some(rest) = control(grant, work) else {
            return Ok(Progress::Deferred);
        };
        self.scan.ready()?;
        let cost = self.cost()?;
        if !fits(cost, rest) {
            return Ok(Progress::Deferred);
        }
        add(work, cost);
        let phase = self
            .phase
            .take()
            .ok_or_else(|| corrupt("failed collection preparation"))?;
        let next = match phase {
            Phase::Clock => {
                #[cfg(feature = "native-sqlite")]
                let mut scratch = if self.scan.verification.directory.sqlite_scratch() {
                    Scratch::Sqlite(crate::sqlite::collection_edits::Scratch::new()?)
                } else {
                    Scratch::Memory(BTreeMap::new())
                };
                #[cfg(not(feature = "native-sqlite"))]
                let mut scratch = Scratch::Memory(BTreeMap::new());
                scratch.stage(vec![Change::Put(
                    collection_key(),
                    self.collection.get().to_be_bytes().to_vec(),
                )])?;
                Phase::Discovery(scratch)
            }
            Phase::Discovery(mut scratch) => {
                let scan = self.scan;
                let image = &scan.verification.image;
                let mut batch = Vec::new();
                let complete = self.audit.visit(
                    &scan.fuel,
                    self.graph,
                    &scan.marks,
                    &image.weak,
                    image.locator_count,
                    |locator, target, owner_seen, target_seen| {
                        batch = match locator {
                            WeakLocator::Map(owner) if !target_seen => {
                                weak::invalidation(owner, target, true)?
                            }
                            WeakLocator::Set(owner) if !target_seen => {
                                weak::invalidation(owner, target, false)?
                            }
                            WeakLocator::Target(owner, cell) => scan.registration(
                                self.graph,
                                owner,
                                cell,
                                target,
                                owner_seen,
                                self.collection,
                            )?,
                            // Visit active registrations by target, cleared ones by prior order.
                            _ => return Ok(()),
                        };
                        Ok(())
                    },
                )?;
                self.stage(&mut scratch, batch)?;
                if complete {
                    if !scan.fuel.enabled() && self.audit.counts != scan.audit.counts {
                        return Err(corrupt("collection path observations changed"));
                    }
                    Phase::Prior(scratch, None)
                } else {
                    Phase::Discovery(scratch)
                }
            }
            Phase::Prior(mut scratch, after) => {
                self.scan.fuel.unit()?;
                if let Some(cell) = self.scan.verification.image.weak.next_eligible(after) {
                    if after.is_some_and(|previous| previous >= cell.order) {
                        return Err(corrupt("unordered prior eligibility"));
                    }
                    let batch = self.scan.pending(self.graph, cell, self.collection)?;
                    self.stage(&mut scratch, batch)?;
                    Phase::Prior(scratch, Some(cell.order))
                } else {
                    Phase::Validate(scratch.freeze()?)
                }
            }
            Phase::Validate(rows) => {
                if let Some(edit) = rows.next(self.order.after.as_ref())? {
                    self.order.accept(&edit)?;
                    Phase::Validate(rows)
                } else {
                    self.order.end()?;
                    Phase::Done(rows)
                }
            }
            done @ Phase::Done(_) => done,
        };
        let complete = matches!(next, Phase::Done(_));
        self.phase = Some(next);
        Ok(if complete {
            Progress::Complete
        } else {
            Progress::Advanced
        })
    }

    fn stage(&mut self, scratch: &mut Scratch, batch: Vec<Change>) -> Result<(), StoreError> {
        if batch.is_empty() {
            return Ok(());
        }
        for _ in &batch {
            self.scan.fuel.unit()?;
        }
        self.order.remaining = self
            .order
            .remaining
            .checked_add(batch.len() as u64)
            .ok_or_else(|| corrupt("collection edit count overflow"))?;
        scratch.stage(batch)
    }

    pub(super) fn finish(self) -> Result<PreparedEdits, StoreError> {
        self.scan.ready()?;
        match self.phase {
            Some(Phase::Done(rows)) => Ok(rows),
            _ => Err(corrupt("collection edits not fully verified")),
        }
    }
}
