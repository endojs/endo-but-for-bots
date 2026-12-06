use super::*;
use crate::store::finalization_inventory::{marker::GraphBuilder, LocalNode};

#[test]
fn crossed_identities_cursor_mismatch_and_missing_pending_leave_no_edits() {
    let binding = SnapshotId([4; 32]);
    let mut builder = GraphBuilder::new(binding);
    let root = LocalNode::Compartment(1);
    builder.add_root(root).unwrap();
    let graph = builder.freeze().unwrap();
    let mut source = &graph;
    let id = graph.resolve(root).unwrap();
    let mut workspace = Workspace::new(binding);
    let update = Update {
        cursor: Cursor::Select,
        edit: Edit::Discover(id),
    };
    let mut view = Adapter {
        observed: None,
        workspace: &mut workspace,
        source: &mut source,
    };
    assert_eq!(view.cursor().unwrap(), None);
    assert_eq!(
        view.install(SnapshotId([1; 32]), update),
        Ok(Install::Stale)
    );
    view.observed = Some(Some(Cursor::Complete));
    assert_eq!(view.install(binding, update), Ok(Install::Stale));
    assert_eq!(view.cursor().unwrap(), None);
    let failed = Update {
        cursor: Cursor::Complete,
        edit: Edit::RemovePending(id),
    };
    assert_eq!(
        view.install(binding, failed).unwrap_err().kind,
        StoreErrorKind::Corrupt
    );
    assert_eq!(workspace.cursor, None);
    assert!(workspace.marked.is_empty());
    assert!(workspace.pending.is_empty());

    let attempt = workspace.step(binding, &mut source, ADVANCING_BUDGET);
    assert_eq!(attempt.progress, Ok(Progress::More));
    assert_eq!(workspace.cursor, Some(Cursor::Roots { after: Some(id) }));
    assert_eq!(workspace.marked, BTreeSet::from([id]));
    assert_eq!(workspace.pending, BTreeSet::from([id]));

    assert_eq!(workspace.membership(binding, id).unwrap(), None);
    assert_eq!(
        workspace
            .membership(SnapshotId([9; 32]), id)
            .unwrap_err()
            .kind,
        StoreErrorKind::Stale
    );
}

struct SingleRoot {
    snapshot: SnapshotId,
    root: NodeId,
    root_seeks: u64,
}

impl MarkSource for SingleRoot {
    fn snapshot(&self) -> SnapshotId {
        self.snapshot
    }

    fn next_root(&mut self, after: Option<NodeId>) -> Result<Option<NodeId>, StoreError> {
        self.root_seeks += 1;
        Ok(after.is_none().then_some(self.root))
    }

    fn next_edge(&mut self, _: NodeId, _: Option<NodeId>) -> Result<Option<NodeId>, StoreError> {
        Ok(None)
    }
}

impl EphemeronSource for SingleRoot {
    fn next_ephemeron(
        &mut self,
        _: NodeId,
        _: Option<EphemeronId>,
    ) -> Result<Option<Ephemeron>, StoreError> {
        Ok(None)
    }
}

#[test]
fn logical_fuel_refuses_before_the_seek_or_either_discovery_edit() {
    let snapshot = SnapshotId([5; 32]);
    let root = NodeId([1; 32]);
    for budget in 0..4 {
        let fuel = Fuel::new(budget);
        let mut workspace = Workspace::new(snapshot);
        workspace.set_fuel(fuel.clone());
        let mut source = SingleRoot {
            snapshot,
            root,
            root_seeks: 0,
        };

        let step = workspace.step(snapshot, &mut source, Budget::default());
        assert_eq!(step.progress, Ok(Progress::Deferred));
        assert_eq!(source.root_seeks, 0);
        assert_eq!(fuel.remaining(), budget);

        let step = workspace.step(snapshot, &mut source, ADVANCING_BUDGET);
        assert!(matches!(step.progress, Err(MarkError::Source(_))));
        assert_eq!(source.root_seeks, u64::from(budget != 0));
        assert!(workspace.marked.is_empty());
        assert!(workspace.pending.is_empty());
        assert_eq!(workspace.cursor, None);
        assert_eq!(fuel.remaining(), 0);
        assert!(fuel.exhausted());
    }
}

#[test]
fn pending_removal_and_terminating_misses_each_pay_logical_fuel() {
    let snapshot = SnapshotId([6; 32]);
    let root = NodeId([2; 32]);
    for budget in [6, 9, 10] {
        let fuel = Fuel::new(budget);
        let mut workspace = Workspace::new(snapshot);
        workspace.set_fuel(fuel.clone());
        let mut source = SingleRoot {
            snapshot,
            root,
            root_seeks: 0,
        };
        let steps: &[Progress] = match budget {
            // Root hit, membership, both inserts, then the root miss are paid.
            6 => &[Progress::More, Progress::More],
            // The final pending successor must still pay, even on a miss.
            9 => &[Progress::More; 5],
            _ => &[
                Progress::More,
                Progress::More,
                Progress::More,
                Progress::More,
                Progress::More,
                Progress::Complete,
            ],
        };
        for progress in steps {
            assert_eq!(
                workspace
                    .step(snapshot, &mut source, ADVANCING_BUDGET)
                    .progress,
                Ok(*progress)
            );
        }
        assert_eq!(source.root_seeks, 2);
        if budget == 10 {
            assert!(workspace.complete());
            assert!(!fuel.exhausted());
            assert!(workspace.membership(snapshot, root).is_err());
        } else {
            let step = workspace.step(snapshot, &mut source, ADVANCING_BUDGET);
            assert!(matches!(step.progress, Err(MarkError::Source(_))));
            assert_eq!(workspace.cursor, Some(Cursor::Select));
            assert_eq!(workspace.pending.contains(&root), budget == 6);
            assert!(workspace.marked.contains(&root));
        }
        assert_eq!(fuel.remaining(), 0);
        assert!(fuel.exhausted());
    }
}

#[test]
fn strong_and_ephemeron_hits_pay_only_reached_membership_checks() {
    let snapshot = SnapshotId([7; 32]);
    let mut builder = GraphBuilder::new(snapshot);
    let root = LocalNode::Compartment(1);
    let guard = LocalNode::Compartment(2);
    let value = LocalNode::Compartment(3);
    builder.add_root(root).unwrap();
    builder.add_strong(root, guard).unwrap();
    builder.add_ephemeron(root, guard, value).unwrap();
    let graph = builder.freeze().unwrap();
    let fuel = Fuel::new(31);
    let mut workspace = Workspace::new(snapshot);
    workspace.set_fuel(fuel.clone());

    for debit in [4, 1, 2, 4, 1, 5, 1, 2, 1, 3, 1, 2, 1, 1, 1] {
        let before = fuel.remaining();
        let step = workspace.step(snapshot, &mut &graph, ADVANCING_BUDGET);
        assert!(matches!(
            step.progress,
            Ok(Progress::More | Progress::Complete)
        ));
        assert_eq!(fuel.remaining(), before - debit);
    }
    assert!(workspace.complete());
    assert_eq!(
        workspace
            .membership(snapshot, graph.resolve(value).unwrap())
            .unwrap(),
        Some(true)
    );
    assert_eq!(fuel.remaining(), 0);
    assert!(!fuel.exhausted());
}
