use super::*;
use crate::heap::{DynamicSymbolId, ObjectId};
use pigiron_ephemeron_mark::{Progress, ADVANCING_BUDGET};

fn object(id: u64) -> LocalNode {
    LocalNode::Object(ObjectId::read(&id.to_be_bytes()).unwrap())
}

fn close(workspace: &mut MarkWorkspace<'_>, max_steps: usize) -> usize {
    for step in 1..=max_steps {
        let attempt = workspace.step(ADVANCING_BUDGET);
        assert!(attempt.work.record_operations <= ADVANCING_BUDGET.record_operations);
        assert!(attempt.work.logical_bytes <= ADVANCING_BUDGET.logical_bytes);
        match attempt.progress.unwrap() {
            Progress::More => (),
            Progress::Complete => return step,
            Progress::Deferred => panic!("advancing budget deferred"),
        }
    }
    panic!("marker did not reach a fixed point");
}

fn fixed_point(
    roots: &[LocalNode],
    strong: &[(LocalNode, LocalNode)],
    ephemerons: &[(LocalNode, LocalNode, LocalNode)],
) -> BTreeSet<LocalNode> {
    let mut live: BTreeSet<_> = roots.iter().copied().collect();
    loop {
        let next: BTreeSet<_> = live
            .iter()
            .copied()
            .chain(
                strong
                    .iter()
                    .filter_map(|(source, target)| live.contains(source).then_some(*target)),
            )
            .chain(ephemerons.iter().filter_map(|(owner, key, value)| {
                (live.contains(owner) && live.contains(key)).then_some(*value)
            }))
            .collect();
        if next == live {
            return live;
        }
        live = next;
    }
}

fn build(
    nodes: &[LocalNode],
    roots: &[LocalNode],
    strong: &[(LocalNode, LocalNode)],
    ephemerons: &[(LocalNode, LocalNode, LocalNode)],
) -> FrozenGraph {
    let mut builder = GraphBuilder::default();
    for node in nodes {
        builder.add_node(*node).unwrap();
    }
    for root in roots {
        builder.add_root(*root).unwrap();
    }
    for &(source, target) in strong {
        builder.add_strong(source, target).unwrap();
    }
    for &(owner, key, value) in ephemerons {
        builder.add_ephemeron(owner, key, value).unwrap();
    }
    builder.freeze()
}

#[test]
fn matches_independent_fixed_point_with_inactive_cycles_and_typed_aliases() {
    let one = object(1);
    let symbol = LocalNode::DynamicSymbol(DynamicSymbolId::new(1).unwrap());
    let authority = ObjectId::read(&1u64.to_be_bytes()).unwrap();
    let out = LocalNode::ByteOut {
        authority,
        operation: 1,
    };
    let other_out = LocalNode::ByteOut {
        authority,
        operation: 2,
    };
    let realm = LocalNode::Compartment(1);
    let artifact = LocalNode::Artifact([0; 32]);
    let mut other_digest = [0; 32];
    other_digest[31] = 1;
    let other_artifact = LocalNode::Artifact(other_digest);
    let intrinsic = LocalNode::Intrinsic("Map");
    let well_known = LocalNode::WellKnownSymbol("iterator");
    let continuation = LocalNode::Continuation(1);
    let nodes = [
        one,
        symbol,
        out,
        other_out,
        realm,
        artifact,
        other_artifact,
        intrinsic,
        well_known,
        continuation,
        LocalNode::PromiseValue(1),
        LocalNode::PromiseCapability(1),
        LocalNode::PromiseScript(1),
        LocalNode::ResolverGate(1),
        object(2),
        object(3),
        object(4),
        object(5),
        object(6),
        object(7),
        object(8),
        object(9),
    ];
    let roots = [one, one, well_known, intrinsic, artifact, continuation];
    let strong = [
        (object(2), object(3)),
        (object(3), object(2)),
        (intrinsic, realm),
        (object(5), object(6)),
        (object(7), object(8)),
    ];
    let ephemerons = [
        (one, object(2), object(3)),
        (object(2), well_known, out),
        (one, object(3), object(2)),
        (one, one, object(5)),
        (one, one, object(5)),
        (object(6), well_known, object(7)),
        (well_known, object(8), object(9)),
        (one, symbol, other_artifact),
    ];

    let graph = build(&nodes, &roots, &strong, &ephemerons);
    let expected = fixed_point(&roots, &strong, &ephemerons);
    assert!(expected.contains(&object(9)));
    assert!(!expected.contains(&object(2)));
    assert!(!expected.contains(&object(3)));
    assert!(!expected.contains(&symbol));
    assert!(!expected.contains(&other_artifact));

    let mut workspace = graph.start();
    let root_count = roots.into_iter().collect::<BTreeSet<_>>().len();
    let live_edges = strong
        .into_iter()
        .filter(|(source, _)| expected.contains(source))
        .collect::<BTreeSet<_>>()
        .len();
    let live_incidence: usize = ephemerons
        .into_iter()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .map(|(owner, key, _)| {
            usize::from(expected.contains(&owner))
                + usize::from(owner != key && expected.contains(&key))
        })
        .sum();
    assert_eq!(
        close(&mut workspace, 256),
        root_count + live_edges + live_incidence + 3 * expected.len() + 2
    );
    for node in nodes {
        let hit = workspace.probe(node, ADVANCING_BUDGET);
        assert_eq!(
            hit.outcome,
            if expected.contains(&node) {
                Probe::Marked
            } else {
                Probe::Unmarked
            },
            "{node:?}"
        );
        assert_eq!(
            graph.nodes[graph.index_of_id(graph.identifiers[&node]).unwrap()],
            node
        );
    }
    assert_eq!(graph.identifiers.len(), nodes.len());
    assert_eq!(
        workspace.probe(object(20), ADVANCING_BUDGET).outcome,
        Probe::Unknown
    );
    assert_eq!(
        graph.start().probe(one, ADVANCING_BUDGET).outcome,
        Probe::Incomplete
    );
}

#[test]
fn reverse_incidence_seeks_each_guard_and_deduplicates_coincidence() {
    let guard = object(1);
    let other = object(2);
    let value = object(3);
    let graph = build(
        &[guard, other, value],
        &[],
        &[],
        &[
            (guard, guard, value),
            (guard, other, value),
            (guard, other, value),
        ],
    );
    let owner = graph.identifiers[&guard];
    let key = graph.identifiers[&other];
    assert_eq!(graph.incidence.len(), 3);
    let mut workspace = graph.start();
    let mut view = Adapter {
        observed_cursor: None,
        workspace: &mut workspace,
    };
    let first = view.next_ephemeron(owner, None).unwrap().unwrap();
    assert_eq!((first.owner, first.key), (owner, owner));
    let second = view.next_ephemeron(owner, Some(first.id)).unwrap().unwrap();
    assert_eq!((second.owner, second.key), (owner, key));
    assert_eq!(view.next_ephemeron(owner, Some(second.id)).unwrap(), None);
    assert_eq!(view.next_ephemeron(key, None).unwrap(), Some(second));
    assert_eq!(view.next_ephemeron(key, Some(second.id)).unwrap(), None);
    assert_eq!(
        view.next_ephemeron(key, Some(EPHEMERON_LAST)).unwrap(),
        None
    );
}

#[test]
fn short_grants_and_failed_installs_leave_workspace_unchanged() {
    let root = object(1);
    let graph = build(&[root], &[root], &[], &[]);
    let id = graph.identifiers[&root];
    let mut workspace = graph.start();
    for budget in [
        Budget {
            record_operations: ADVANCING_BUDGET.record_operations - 1,
            ..ADVANCING_BUDGET
        },
        Budget {
            logical_bytes: ADVANCING_BUDGET.logical_bytes - 1,
            ..ADVANCING_BUDGET
        },
    ] {
        let attempt = workspace.step(budget);
        assert_eq!(attempt.progress, Ok(Progress::Deferred));
        assert_eq!(attempt.work, Work::default());
    }
    let probe = workspace.probe(root, Budget::default());
    assert_eq!(probe.outcome, Probe::Deferred);
    assert_eq!(probe.work, Work::default());

    let update = Update {
        cursor: Cursor::Select,
        edit: Edit::Discover(id),
    };
    let mut view = Adapter {
        observed_cursor: None,
        workspace: &mut workspace,
    };
    assert_eq!(view.cursor().unwrap(), None);
    assert_eq!(
        view.install(SnapshotId([1; 32]), update),
        Ok(Install::Stale)
    );
    view.observed_cursor = Some(Some(Cursor::Complete));
    assert_eq!(view.install(KERNEL_BINDING, update), Ok(Install::Stale));
    assert_eq!(view.cursor().unwrap(), None);
    let failed = Update {
        cursor: Cursor::Complete,
        edit: Edit::RemovePending(id),
    };
    assert_eq!(
        view.install(KERNEL_BINDING, failed).unwrap_err().kind,
        StoreErrorKind::Corrupt
    );
    assert_eq!(workspace.cursor, None);
    assert!(workspace.marked.is_empty());
    assert!(workspace.pending.is_empty());

    let attempt = workspace.step(ADVANCING_BUDGET);
    assert_eq!(attempt.progress, Ok(Progress::More));
    assert_eq!(workspace.cursor, Some(Cursor::Roots { after: Some(id) }));
    assert_eq!(workspace.marked, BTreeSet::from([id]));
    assert_eq!(workspace.pending, BTreeSet::from([id]));
    assert_eq!(
        workspace.probe(root, ADVANCING_BUDGET).outcome,
        Probe::Incomplete
    );
    close(&mut workspace, 20);
    let probe = workspace.probe(root, ADVANCING_BUDGET);
    assert_eq!(probe.outcome, Probe::Marked);
    assert_eq!(workspace.probe(root, probe.work), probe);
    let short = Budget {
        logical_bytes: probe.work.logical_bytes - 1,
        ..probe.work
    };
    assert_eq!(workspace.probe(root, short).outcome, Probe::Deferred);
}

#[test]
fn private_handlers_cannot_alias_ordinary_guest_objects_in_either_order() {
    let id = ObjectId::read(&5u64.to_be_bytes()).unwrap();
    let private = LocalNode::InternalHandler(id);
    for (one, other) in [(private, object(5)), (object(5), private)] {
        let mut graph = GraphBuilder::default();
        graph.add_node(one).unwrap();
        assert_eq!(
            graph.add_node(other).unwrap_err().kind,
            StoreErrorKind::Corrupt
        );
    }
}
