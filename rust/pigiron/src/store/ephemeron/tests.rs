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
