//! Verify the reverse index against the same borrowed source after marking.
//! No target can be supplied by a caller. These observations cannot authorize
//! a negative membership decision or an edit to the writer.

use super::{corrupt, Image, Joined, LocalNode, StoreError};
use crate::{
    heap::finalization_reachability::relationships::Key,
    store::{
        ephemeron::Workspace,
        finalization_inventory::{
            fuel::Fuel,
            marker::{is_weak_endpoint, FrozenGraph, WeakLocator},
            Budget,
        },
    },
};

/// Reference counts in one role, relative to the paths found in this graph.
/// An unwitnessed endpoint can still be reachable in the guest heap.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct PathCounts {
    pub total: u64,
    pub observed_owners: u64,
    pub observed_targets: u64,
    pub observed_both: u64,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct WeakReferenceCounts {
    pub maps: PathCounts,
    pub sets: PathCounts,
    pub targets: PathCounts,
    pub tokens: PathCounts,
}

fn increment(count: &mut u64) -> Result<(), StoreError> {
    *count = count
        .checked_add(1)
        .ok_or_else(|| corrupt("weak locator count overflow"))?;
    Ok(())
}

#[derive(Clone, Copy)]
struct Range {
    target: LocalNode,
    observed: bool,
    after: Option<WeakLocator>,
}

#[derive(Default)]
pub(super) struct Audit {
    after: Option<LocalNode>,
    range: Option<Range>,
    visited: u64,
    pub(super) counts: WeakReferenceCounts,
}

pub(super) fn observed(
    fuel: &Fuel,
    graph: &FrozenGraph,
    marks: &Workspace,
    name: LocalNode,
) -> Result<bool, StoreError> {
    fuel.unit()?;
    let id = graph
        .resolve(name)
        .ok_or_else(|| corrupt("unknown weak reference node"))?;
    Ok(marks.contains(id))
}

impl Audit {
    pub(super) fn charge(&self, width: u64) -> Budget {
        // W is the largest *verified* node name (a fixed-size typed
        // coordinate or a static manifest spelling) in this projection.
        if self.range.is_some() {
            Budget {
                record_operations: 4,
                logical_bytes: (32 + 17 * 2) + (17 + 2 * width) + (9 + 32 * 2),
            }
        } else {
            Budget {
                record_operations: 3,
                logical_bytes: 2 * width + 64,
            }
        }
    }

    pub(super) fn step(
        &mut self,
        graph: &FrozenGraph,
        marks: &Workspace,
        source: &Image,
        expected: u64,
    ) -> Result<bool, StoreError> {
        self.visit(
            &Fuel::default(),
            graph,
            marks,
            source,
            expected,
            |_, _, _, _| Ok(()),
        )
    }

    pub(super) fn visit(
        &mut self,
        fuel: &Fuel,
        graph: &FrozenGraph,
        marks: &Workspace,
        source: &Image,
        expected: u64,
        visit: impl FnOnce(WeakLocator, LocalNode, bool, bool) -> Result<(), StoreError>,
    ) -> Result<bool, StoreError> {
        if !marks.complete() {
            return Err(corrupt("weak reference check before completed marking"));
        }
        let Some(range) = self.range else {
            fuel.unit()?;
            let Some(node) = graph.next_node(self.after) else {
                if self.visited != expected {
                    return Err(corrupt("incomplete weak target index"));
                }
                return Ok(true);
            };
            if self.after.is_some_and(|prior| prior >= node) {
                return Err(corrupt("unordered weak target inventory"));
            }
            if is_weak_endpoint(node) {
                self.range = Some(Range {
                    target: node,
                    observed: observed(fuel, graph, marks, node)?,
                    after: None,
                });
            }
            self.after = Some(node);
            return Ok(false);
        };
        fuel.unit()?;
        let Some(locator) = graph.next_weak_locator(range.target, range.after)? else {
            self.range = None;
            return Ok(false);
        };
        if range.after.is_some_and(|prior| prior >= locator) {
            return Err(corrupt("weak locator did not advance"));
        }
        fuel.unit()?;
        let (owner, counts) = match locator {
            WeakLocator::Map(id) => {
                source.verify(Key::WeakMap(id, range.target))?;
                (id, &mut self.counts.maps)
            }
            WeakLocator::Set(id) => {
                source.verify(Key::WeakSet(id, range.target))?;
                (id, &mut self.counts.sets)
            }
            WeakLocator::Target(id, cell) | WeakLocator::Token(id, cell) => {
                let (owner, target, token) = match source.verify(Key::Cell(cell))? {
                    Joined::Cell {
                        owner,
                        target,
                        token,
                        ..
                    } => (owner, Some(target), token),
                    Joined::Cleared { owner, token, .. } => (owner, None, token),
                    _ => return Err(corrupt("wrong weak registration source role")),
                };
                if id != owner {
                    return Err(corrupt("wrong weak registration owner"));
                }
                match locator {
                    WeakLocator::Target(..) if target == Some(range.target) => {
                        (id, &mut self.counts.targets)
                    }
                    WeakLocator::Token(..) if token == Some(range.target) => {
                        (id, &mut self.counts.tokens)
                    }
                    _ => return Err(corrupt("wrong weak registration endpoint")),
                }
            }
        };
        let owner_seen = observed(fuel, graph, marks, LocalNode::Object(owner))?;
        increment(&mut self.visited)?;
        if self.visited > expected {
            return Err(corrupt("surplus weak locators"));
        }
        visit(locator, range.target, owner_seen, range.observed)?;
        increment(&mut counts.total)?;
        // These subsets cannot overflow before their checked total.
        counts.observed_owners += u64::from(owner_seen);
        counts.observed_targets += u64::from(range.observed);
        counts.observed_both += u64::from(owner_seen && range.observed);
        self.range = Some(Range {
            after: Some(locator),
            ..range
        });
        Ok(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        heap::{
            finalization_reachability::{Identity, OwnerKind, PointRole},
            ObjectId,
        },
        store::{
            ephemeron::{Progress, SnapshotId, ADVANCING_BUDGET},
            finalization_inventory::marker::GraphBuilder,
            StoreErrorKind,
        },
    };
    use std::num::NonZeroU64;

    fn object(n: u64) -> ObjectId {
        ObjectId::from_bytes(n.to_be_bytes())
    }

    #[test]
    fn locator_coverage_requires_exact_owner_role_and_endpoint_in_both_directions() {
        let owner = object(1);
        let cell = NonZeroU64::MIN;
        let target = Identity::Object(object(2));
        let token = Identity::Object(object(3));
        let mut source = Image::default();
        for fact in [
            PointRole::OwnerHeader {
                owner,
                kind: OwnerKind::FinalizationRegistry,
            },
            PointRole::RegistryState {
                owner,
                realm: 1,
                callback: Identity::Object(object(4)),
            },
            PointRole::CellAllocationFloor(cell),
            PointRole::Registration {
                owner,
                cell,
                target,
                token: Some(token),
                held_width: 1,
            },
            PointRole::Held {
                owner,
                cell,
                value: None,
                width: 1,
            },
            PointRole::TokenIndex { owner, cell, token },
        ] {
            source.insert(fact).unwrap();
        }

        let by_target = (LocalNode::from(target), WeakLocator::Target(owner, cell));
        let by_token = (LocalNode::from(token), WeakLocator::Token(owner, cell));
        let run = |builder: fn() -> GraphBuilder,
                   rows: &[(LocalNode, WeakLocator)]|
         -> Result<WeakReferenceCounts, StoreError> {
            let mut graph = builder();
            for n in 1..=4 {
                graph.add_node(LocalNode::Object(object(n)))?;
            }
            graph.add_root(LocalNode::Object(owner))?;
            graph.add_root(LocalNode::from(token))?;
            for &(name, locator) in rows {
                graph.add_weak_locator(name, locator)?;
            }
            let graph = graph.freeze()?;
            let mut marks = Workspace::new(SNAPSHOT);
            let mut audit = Audit::default();
            assert!(audit.step(&graph, &marks, &source, 2).is_err());
            let mut view = &graph;
            while marks
                .step(SNAPSHOT, &mut view, ADVANCING_BUDGET)
                .progress
                .unwrap()
                != Progress::Complete
            {}
            if rows == [by_target, by_token] {
                // Four typed names each need a seek, membership and range
                // exhaustion. Two rows each need a seek, validation and
                // owner membership. The final absent name costs one more.
                for budget in [18, 19] {
                    let fuel = Fuel::new(budget);
                    let mut metered = Audit::default();
                    let result = loop {
                        match metered.visit(&fuel, &graph, &marks, &source, 2, |_, _, _, _| Ok(()))
                        {
                            Ok(false) => (),
                            result => break result,
                        }
                    };
                    assert_eq!(fuel.remaining(), 0);
                    assert_eq!(fuel.exhausted(), budget == 18);
                    assert_eq!(result.is_ok(), budget == 19);
                }
            }
            for _ in 0..16 {
                if audit.step(&graph, &marks, &source, 2)? {
                    return Ok(audit.counts);
                }
            }
            panic!("four names and two locators did not terminate")
        };
        const SNAPSHOT: SnapshotId = SnapshotId([1; 32]);
        let backends: &[fn() -> GraphBuilder] = &[
            || GraphBuilder::new(SNAPSHOT),
            #[cfg(feature = "native-sqlite")]
            || GraphBuilder::sqlite(SNAPSHOT).unwrap(),
        ];
        for &builder in backends {
            let counts = run(builder, &[by_target, by_token]).unwrap();
            assert_eq!(counts.targets.observed_owners, 1);
            assert_eq!(counts.targets.observed_targets, 0);
            assert_eq!(counts.tokens.observed_both, 1);
            for broken in [
                vec![by_target],
                vec![by_target, (by_token.0, by_target.1)],
                vec![(by_target.0, by_token.1), (by_token.0, by_target.1)],
                vec![
                    by_token,
                    (by_target.0, WeakLocator::Target(object(4), cell)),
                ],
            ] {
                let error: StoreError = run(builder, &broken).unwrap_err();
                assert_eq!(error.kind, StoreErrorKind::Corrupt);
            }
        }
    }
}
