//! Native acceptance tests for a private marker over a complete synthetic projection.
#![forbid(unsafe_code)]
#![cfg(all(
    feature = "native-sqlite",
    feature = "gc-queries",
    not(target_arch = "wasm32")
))]

use std::{cell::Cell, collections::BTreeSet};

use pigiron::{
    sqlite::{
        ephemeron::{
            Budget, Ephemeron, EphemeronId, EphemeronSource, MarkError, NodeId, Progress,
            SnapshotId, Workspace, ADVANCING_BUDGET,
        },
        mark::{MarkSource, MarkWorkspace},
    },
    store::{StoreError, StoreErrorKind},
};

#[allow(dead_code)]
#[path = "support/cold.rs"]
mod cold;

const SNAPSHOT: SnapshotId = SnapshotId([0x45; 32]);
const CROSSED: SnapshotId = SnapshotId([0x54; 32]);

fn id(last: u8) -> [u8; 32] {
    let mut bytes = [0; 32];
    bytes[31] = last;
    bytes
}

fn node(last: u8) -> NodeId {
    NodeId(id(last))
}

fn triple(index: u8, owner: u8, key: u8, value: u8) -> Ephemeron {
    Ephemeron {
        id: EphemeronId(id(index)),
        owner: node(owner),
        key: node(key),
        value: node(value),
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Seek {
    Root(Option<NodeId>),
    Edge(NodeId, Option<NodeId>),
    Incidence(NodeId, Option<EphemeronId>),
}

struct Graph {
    binding: SnapshotId,
    binding_reads: Cell<usize>,
    roots: Vec<NodeId>,
    edges: Vec<(NodeId, NodeId)>,
    rows: Vec<Ephemeron>,
    seeks: Vec<Seek>,
    incident_override: Option<Result<Option<Ephemeron>, StoreError>>,
}

impl Graph {
    fn ordinary() -> Self {
        Self {
            binding: SNAPSHOT,
            binding_reads: Cell::new(0),
            roots: vec![node(1), node(2)],
            // 3 models a registry reached only through its ephemeron.
            // 7 would mark 6, its own missing guard, if the cycle could bootstrap.
            edges: vec![(node(3), node(4)), (node(7), node(6))],
            rows: vec![
                triple(10, 1, 2, 3),
                triple(11, 4, 2, 5),
                triple(12, 1, 6, 7),
                triple(13, 8, 2, 9),
                triple(14, 5, 5, 10),
                triple(15, 1, 99, 99),
            ],
            seeks: Vec::new(),
            incident_override: None,
        }
    }

    // Repeated full scans deliberately implement the mathematical fixed point
    // independently of the marker's indexed traversal and persisted state.
    fn closure(&self) -> BTreeSet<NodeId> {
        let mut marks: BTreeSet<_> = self.roots.iter().copied().collect();
        loop {
            let previous = marks.len();
            for &(source, target) in &self.edges {
                if marks.contains(&source) {
                    marks.insert(target);
                }
            }
            for row in &self.rows {
                if marks.contains(&row.owner) && marks.contains(&row.key) {
                    marks.insert(row.value);
                }
            }
            if marks.len() == previous {
                return marks;
            }
        }
    }

    fn expected_calls(&self, marks: &BTreeSet<NodeId>) -> usize {
        let strong = self
            .edges
            .iter()
            .filter(|(from, _)| marks.contains(from))
            .count();
        let incidents: usize = self
            .rows
            .iter()
            .map(|row| {
                usize::from(marks.contains(&row.owner))
                    + usize::from(row.owner != row.key && marks.contains(&row.key))
            })
            .sum();
        self.roots.len() + strong + incidents + 3 * marks.len() + 2
    }
}

impl MarkSource for Graph {
    fn snapshot(&self) -> SnapshotId {
        self.binding_reads.set(self.binding_reads.get() + 1);
        self.binding
    }

    fn next_root(&mut self, after: Option<NodeId>) -> Result<Option<NodeId>, StoreError> {
        self.seeks.push(Seek::Root(after));
        Ok(self
            .roots
            .iter()
            .copied()
            .filter(|id| after.is_none_or(|bound| *id > bound))
            .min())
    }

    fn next_edge(
        &mut self,
        from: NodeId,
        after: Option<NodeId>,
    ) -> Result<Option<NodeId>, StoreError> {
        self.seeks.push(Seek::Edge(from, after));
        Ok(self
            .edges
            .iter()
            .filter_map(|&(source, target)| {
                (source == from && after.is_none_or(|bound| target > bound)).then_some(target)
            })
            .min())
    }
}

impl EphemeronSource for Graph {
    fn next_ephemeron(
        &mut self,
        guard: NodeId,
        after: Option<EphemeronId>,
    ) -> Result<Option<Ephemeron>, StoreError> {
        self.seeks.push(Seek::Incidence(guard, after));
        if let Some(result) = self.incident_override.take() {
            return result;
        }
        Ok(self
            .rows
            .iter()
            .copied()
            .filter(|row| {
                (row.owner == guard || row.key == guard) && after.is_none_or(|bound| row.id > bound)
            })
            .min_by_key(|row| row.id))
    }
}

#[test]
fn reopened_workspace_matches_fixed_point_and_exact_logical_work() {
    let file = cold::Fixture::new();
    let path = file.path();
    drop(Workspace::initialize(&path, SNAPSHOT).unwrap());
    let mut graph = Graph::ordinary();
    let expected = graph.closure();
    assert_eq!(
        expected,
        [1, 2, 3, 4, 5, 10].into_iter().map(node).collect()
    );

    let work = [
        (8, 421),
        (8, 421),
        (5, 325), // Two roots and root exhaustion.
        (6, 324),
        (5, 357),
        (9, 581),
        (6, 485),
        (6, 485),
        (5, 453), // Node 1.
        (6, 324),
        (5, 357),
        (7, 517),
        (6, 485),
        (6, 485),
        (5, 453), // Node 2.
        (6, 324),
        (8, 453),
        (5, 357),
        (5, 453), // Node 3.
        (6, 324),
        (5, 357),
        (9, 581),
        (5, 453), // Node 4.
        (6, 324),
        (5, 357),
        (8, 549),
        (5, 453), // Node 5, equal guards.
        (6, 324),
        (5, 357),
        (5, 453), // Node 10.
        (5, 292), // Pending exhaustion.
    ];
    assert_eq!(work.len(), graph.expected_calls(&expected));
    for (index, tariff) in work.into_iter().enumerate() {
        let mut workspace = Workspace::open(&path, SNAPSHOT).unwrap();
        assert_eq!(workspace.membership(SNAPSHOT, node(1)).unwrap(), None);
        assert_eq!(workspace.membership(SNAPSHOT, node(99)).unwrap(), None);
        let result = workspace
            .step(SNAPSHOT, &mut graph, ADVANCING_BUDGET)
            .unwrap();
        assert_eq!(
            (result.work.record_operations, result.work.logical_bytes),
            tariff,
            "transition {}",
            index + 1
        );
        assert_eq!(
            result.progress.unwrap(),
            if index + 1 == work.len() {
                Progress::Complete
            } else {
                Progress::More
            },
        );
    }

    let mut workspace = Workspace::open(&path, SNAPSHOT).unwrap();
    assert!(workspace.membership(CROSSED, node(99)).is_err());
    for last in 0..=u8::MAX {
        assert_eq!(
            workspace.membership(SNAPSHOT, node(last)).unwrap(),
            Some(expected.contains(&node(last))),
            "node {last}"
        );
    }
    let called = graph.seeks.len();
    let completed = workspace
        .step(SNAPSHOT, &mut graph, ADVANCING_BUDGET)
        .unwrap();
    assert_eq!(completed.progress.unwrap(), Progress::Complete);
    assert_eq!(
        (
            completed.work.record_operations,
            completed.work.logical_bytes
        ),
        (2, 130)
    );
    assert_eq!(graph.seeks.len(), called);
}

#[test]
fn short_grants_and_crossed_bindings_cannot_observe_or_advance_the_source_cursor() {
    let file = cold::Fixture::new();
    let path = file.path();
    let mut graph = Graph::ordinary();
    let mut workspace = Workspace::initialize(&path, SNAPSHOT).unwrap();

    let first = workspace
        .step(SNAPSHOT, &mut graph, ADVANCING_BUDGET)
        .unwrap();
    assert_eq!(first.progress.unwrap(), Progress::More);
    assert_eq!(graph.seeks, [Seek::Root(None)]);
    drop(workspace);

    assert!(Workspace::open(&path, CROSSED).is_err());
    let mut workspace = Workspace::open(&path, SNAPSHOT).unwrap();
    graph.binding = CROSSED;
    graph.binding_reads.set(0);
    for (record_operations, logical_bytes) in [(0, 0), (8, 581), (9, 580)] {
        let step = workspace
            .step(
                SNAPSHOT,
                &mut graph,
                Budget {
                    record_operations,
                    logical_bytes,
                },
            )
            .unwrap();
        assert_eq!(step.progress.unwrap(), Progress::Deferred);
        assert_eq!(
            (step.work.record_operations, step.work.logical_bytes),
            (0, 0)
        );
    }
    assert_eq!(graph.binding_reads.get(), 0);
    let stale_source = workspace
        .step(SNAPSHOT, &mut graph, ADVANCING_BUDGET)
        .unwrap();
    assert!(matches!(stale_source.progress, Err(MarkError::Stale)));
    assert_eq!(
        (
            stale_source.work.record_operations,
            stale_source.work.logical_bytes
        ),
        (1, 64)
    );
    let stale_workspace = workspace
        .step(CROSSED, &mut graph, ADVANCING_BUDGET)
        .unwrap();
    assert!(matches!(stale_workspace.progress, Err(MarkError::Stale)));
    assert_eq!(
        (
            stale_workspace.work.record_operations,
            stale_workspace.work.logical_bytes
        ),
        (1, 64)
    );
    assert!(workspace.membership(CROSSED, node(1)).is_err());
    assert_eq!(workspace.membership(SNAPSHOT, node(1)).unwrap(), None);
    assert_eq!(graph.seeks, [Seek::Root(None)]);

    graph.binding = SNAPSHOT;
    drop(workspace);
    let mut workspace = Workspace::open(&path, SNAPSHOT).unwrap();
    assert_eq!(
        workspace
            .step(SNAPSHOT, &mut graph, ADVANCING_BUDGET)
            .unwrap()
            .progress
            .unwrap(),
        Progress::More,
    );
    assert_eq!(graph.seeks, [Seek::Root(None), Seek::Root(Some(node(1)))]);
}

#[test]
fn a_strong_only_workspace_cannot_supply_ephemeron_membership() {
    let file = cold::Fixture::new();
    let path = file.path();
    let mut strong = MarkWorkspace::initialize(&path, SNAPSHOT).unwrap();
    let mut graph = Graph::ordinary();
    assert!((0..16).any(|_| {
        strong
            .step(
                SNAPSHOT,
                &mut graph,
                pigiron::sqlite::mark::ADVANCING_BUDGET,
            )
            .unwrap()
            .progress
            .unwrap()
            == Progress::Complete
    }));
    assert!(strong.is_marked(SNAPSHOT, node(1)).unwrap());
    assert!(!strong.is_marked(SNAPSHOT, node(3)).unwrap());
    assert!(graph.closure().contains(&node(3)));
    drop(strong);
    assert!(Workspace::open(&path, SNAPSHOT).is_err());
}

#[test]
fn rejected_incidence_and_source_error_retry_at_the_exact_persisted_bound() {
    let file = cold::Fixture::new();
    let path = file.path();
    let mut workspace = Workspace::initialize(&path, SNAPSHOT).unwrap();
    let mut graph = Graph::ordinary();

    // Through roots, select 1, finish its strong range, and consume its first incident row.
    for _ in 0..6 {
        assert_eq!(
            workspace
                .step(SNAPSHOT, &mut graph, ADVANCING_BUDGET)
                .unwrap()
                .progress
                .unwrap(),
            Progress::More
        );
    }
    assert_eq!(graph.seeks.last(), Some(&Seek::Incidence(node(1), None)));
    drop(workspace);

    let source_error = StoreError {
        kind: StoreErrorKind::Corrupt,
        diagnostic: "fixture source failure".into(),
    };
    for (override_result, error) in [
        (Ok(Some(triple(10, 8, 9, 9))), MarkError::InvalidSuccessor),
        (Ok(Some(triple(11, 8, 9, 9))), MarkError::InvalidIncidence),
        (Err(source_error.clone()), MarkError::Source(source_error)),
    ] {
        graph.incident_override = Some(override_result);
        let mut workspace = Workspace::open(&path, SNAPSHOT).unwrap();
        let rejected = workspace
            .step(SNAPSHOT, &mut graph, ADVANCING_BUDGET)
            .unwrap();
        assert_eq!(rejected.progress, Err(error));
        assert_eq!(
            (rejected.work.record_operations, rejected.work.logical_bytes),
            (3, 323)
        );
        assert_eq!(
            graph.seeks.last(),
            Some(&Seek::Incidence(node(1), Some(EphemeronId(id(10)))))
        );
        assert_eq!(workspace.membership(SNAPSHOT, node(3)).unwrap(), None);
    }
    let mut workspace = Workspace::open(&path, SNAPSHOT).unwrap();
    let retry = workspace
        .step(SNAPSHOT, &mut graph, ADVANCING_BUDGET)
        .unwrap();
    assert_eq!(retry.progress.unwrap(), Progress::More);
    assert_eq!(
        (retry.work.record_operations, retry.work.logical_bytes),
        (6, 485)
    );
    assert_eq!(
        graph.seeks.last(),
        Some(&Seek::Incidence(node(1), Some(EphemeronId(id(10)))))
    );
    workspace
        .step(SNAPSHOT, &mut graph, ADVANCING_BUDGET)
        .unwrap();
    assert_eq!(
        graph.seeks.last(),
        Some(&Seek::Incidence(node(1), Some(EphemeronId(id(12)))))
    );
}
