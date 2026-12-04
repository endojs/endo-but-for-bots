#![forbid(unsafe_code)]

use pigiron_ephemeron_mark::{
    ADVANCING_BUDGET, Binding, Budget, Cursor, Edit, Ephemeron, EphemeronId, EphemeronStore,
    Install, MarkError, NodeId, Progress, SnapshotId, Update, Work, mark_step,
};
use std::collections::{BTreeMap, BTreeSet};

const EXPECTED: SnapshotId = SnapshotId([0x81; 32]);
const OTHER: SnapshotId = SnapshotId([0x19; 32]);
const GRANT: Budget = allowance(9, 581);
type Verdict = Result<(), &'static str>;
type Outcome = Result<Progress, MarkError<usize>>;

fn verify(condition: bool) -> Verdict {
    condition.then_some(()).ok_or("specgraph assertion")
}

const fn allowance(record_operations: u64, logical_bytes: u64) -> Budget {
    Budget {
        record_operations,
        logical_bytes,
    }
}

fn node(number: u8) -> NodeId {
    let mut bytes = [0; 32];
    bytes[31] = number;
    NodeId(bytes)
}

fn row(i: u8, owner: u8, key: u8, value: u8) -> Ephemeron {
    Ephemeron {
        id: EphemeronId(node(i).0),
        owner: node(owner),
        key: node(key),
        value: node(value),
    }
}

#[derive(Default)]
struct Graph {
    roots: BTreeSet<NodeId>,
    edges: BTreeMap<NodeId, BTreeSet<NodeId>>,
    rows: Vec<Ephemeron>,
}

impl Graph {
    fn from_numbers(roots: &[u8], edges: &[(u8, u8)], rows: Vec<Ephemeron>) -> Self {
        let mut graph = Self {
            roots: roots.iter().copied().map(node).collect(),
            rows,
            ..Self::default()
        };
        for &(source, target) in edges {
            graph
                .edges
                .entry(node(source))
                .or_default()
                .insert(node(target));
        }
        graph
    }

    // Iterate whole-graph closure rounds, independently of the marker's cursor and
    // of the incidence index built for the adapter.
    fn closure(&self) -> BTreeSet<NodeId> {
        let mut known = self.roots.clone();
        loop {
            let mut next = known.clone();
            for (source, successors) in &self.edges {
                if known.contains(source) {
                    next.extend(successors);
                }
            }
            for row in &self.rows {
                if known.contains(&row.owner) && known.contains(&row.key) {
                    next.insert(row.value);
                }
            }
            if known == next {
                return known;
            }
            known = next;
        }
    }
}

#[derive(Clone, Default, Debug, PartialEq, Eq)]
struct Workspace {
    cursor: Option<Cursor>,
    marked: BTreeSet<NodeId>,
    pending: BTreeSet<NodeId>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Call {
    Binding,
    Cursor,
    Root(Option<NodeId>),
    Edge(NodeId, Option<NodeId>),
    Row(NodeId, Option<EphemeronId>),
    Mark(NodeId),
    Pending,
    Install(SnapshotId, Update),
}

impl Call {
    fn cost(self) -> Work {
        match self {
            Self::Binding => allowance(1, 64),
            Self::Cursor => allowance(1, 66),
            Self::Root(_) => allowance(1, 65),
            Self::Edge(..) => allowance(1, 97),
            Self::Row(..) => allowance(1, 193),
            Self::Mark(_) | Self::Pending => allowance(1, 32),
            Self::Install(_, update) => match update.edit {
                Edit::None => allowance(2, 130),
                Edit::Discover(_) => allowance(4, 194),
                Edit::RemovePending(_) => allowance(3, 162),
            },
        }
    }
}

struct View<'a> {
    graph: &'a Graph,
    incidences: BTreeMap<NodeId, BTreeMap<EphemeronId, Ephemeron>>,
    workspace: &'a mut Workspace,
    binding: Binding,
    calls: Vec<Call>,
    fail_at: Option<usize>,
    stale_install: bool,
    root_override: Option<NodeId>,
    edge_override: Option<NodeId>,
    row_override: Option<Ephemeron>,
}

fn successor<T: Ord + Copy>(set: &BTreeSet<T>, after: Option<T>) -> Option<T> {
    use std::ops::Bound::{Excluded, Unbounded};
    set.range((after.map_or(Unbounded, Excluded), Unbounded))
        .next()
        .copied()
}

impl<'a> View<'a> {
    fn open(graph: &'a Graph, workspace: &'a mut Workspace) -> Self {
        let mut incidences: BTreeMap<NodeId, BTreeMap<EphemeronId, Ephemeron>> = BTreeMap::new();
        for row in &graph.rows {
            incidences
                .entry(row.owner)
                .or_default()
                .insert(row.id, *row);
            incidences.entry(row.key).or_default().insert(row.id, *row);
        }
        Self {
            graph,
            incidences,
            workspace,
            binding: Binding {
                source: EXPECTED,
                scratch: EXPECTED,
            },
            calls: Vec::new(),
            fail_at: None,
            stale_install: false,
            root_override: None,
            edge_override: None,
            row_override: None,
        }
    }

    fn record(&mut self, call: Call) -> Result<(), usize> {
        self.calls.push(call);
        let attempt = self.calls.len();
        if self.fail_at == Some(attempt) {
            return Err(attempt);
        }
        Ok(())
    }

    fn run(&mut self, grant: Budget, outcome: Outcome, work: Work, calls: &[Call]) -> Verdict {
        let step = mark_step(EXPECTED, self, grant);
        verify(step.progress == outcome && step.work == work && self.calls == calls)
    }
}

impl EphemeronStore for View<'_> {
    type Error = usize;

    fn binding(&mut self) -> Result<Binding, Self::Error> {
        self.record(Call::Binding)?;
        Ok(self.binding)
    }

    fn cursor(&mut self) -> Result<Option<Cursor>, Self::Error> {
        self.record(Call::Cursor)?;
        Ok(self.workspace.cursor)
    }

    fn next_root(&mut self, after: Option<NodeId>) -> Result<Option<NodeId>, Self::Error> {
        self.record(Call::Root(after))?;
        Ok(self
            .root_override
            .or_else(|| successor(&self.graph.roots, after)))
    }

    fn next_edge(
        &mut self,
        source: NodeId,
        after: Option<NodeId>,
    ) -> Result<Option<NodeId>, Self::Error> {
        self.record(Call::Edge(source, after))?;
        Ok(self.edge_override.or_else(|| {
            self.graph
                .edges
                .get(&source)
                .and_then(|edges| successor(edges, after))
        }))
    }

    fn next_ephemeron(
        &mut self,
        guard: NodeId,
        after: Option<EphemeronId>,
    ) -> Result<Option<Ephemeron>, Self::Error> {
        use std::ops::Bound::{Excluded, Unbounded};

        self.record(Call::Row(guard, after))?;
        Ok(self.row_override.or_else(|| {
            self.incidences
                .get(&guard)?
                .range((after.map_or(Unbounded, Excluded), Unbounded))
                .next()
                .map(|(_, row)| *row)
        }))
    }

    fn is_marked(&mut self, node: NodeId) -> Result<bool, Self::Error> {
        self.record(Call::Mark(node))?;
        Ok(self.workspace.marked.contains(&node))
    }

    fn first_pending(&mut self) -> Result<Option<NodeId>, Self::Error> {
        self.record(Call::Pending)?;
        Ok(self.workspace.pending.first().copied())
    }

    fn install(&mut self, expected: SnapshotId, update: Update) -> Result<Install, Self::Error> {
        self.record(Call::Install(expected, update))?;
        if self.stale_install || expected != self.binding.source || expected != self.binding.scratch
        {
            return Ok(Install::Stale);
        }
        self.workspace.cursor = Some(update.cursor);
        match update.edit {
            Edit::None => {}
            Edit::Discover(new) => {
                self.workspace.marked.insert(new);
                self.workspace.pending.insert(new);
            }
            Edit::RemovePending(old) => {
                self.workspace.pending.remove(&old);
            }
        }
        Ok(Install::Applied)
    }
}

fn install(cursor: Cursor, edit: Edit) -> Call {
    Call::Install(EXPECTED, Update { cursor, edit })
}

fn work_for(calls: &[Call]) -> Work {
    calls.iter().fold(Work::default(), |total, call| {
        let cost = call.cost();
        allowance(
            total.record_operations + cost.record_operations,
            total.logical_bytes + cost.logical_bytes,
        )
    })
}

fn workspace(cursor: Cursor, marked: &[u8], pending: &[u8]) -> Workspace {
    Workspace {
        cursor: Some(cursor),
        marked: marked.iter().copied().map(node).collect(),
        pending: pending.iter().copied().map(node).collect(),
    }
}

// check: EPHMARK-BUDGET-1, EPHMARK-EPOCH-1
#[test]
fn grants_and_binding_precedence() -> Result<(), &'static str> {
    verify(ADVANCING_BUDGET == GRANT)?;
    let graph = Graph::default();
    let mut empty = Workspace::default();
    for grant in [
        allowance(8, 581),
        allowance(9, 580),
        allowance(0, 0),
        allowance(99, 580),
        allowance(8, 999),
    ] {
        let mut view = View::open(&graph, &mut empty);
        view.fail_at = Some(1);
        view.run(grant, Ok(Progress::Deferred), allowance(0, 0), &[])?;
        verify(empty == Workspace::default())?;
    }
    for binding in [
        Binding {
            source: OTHER,
            scratch: EXPECTED,
        },
        Binding {
            source: EXPECTED,
            scratch: OTHER,
        },
    ] {
        let mut view = View::open(&graph, &mut empty);
        view.binding = binding;
        view.fail_at = Some(2);
        view.run(
            GRANT,
            Err(MarkError::Stale),
            allowance(1, 64),
            &[Call::Binding],
        )?;
        verify(empty == Workspace::default())?;
    }
    Ok(())
}

// check: EPHMARK-ROOTS-1, EPHMARK-BUDGET-1
#[test]
fn roots_start_seek_skip_and_exhaust() -> Result<(), &'static str> {
    let graph = Graph::from_numbers(&[2, 7], &[], vec![]);
    let mut state = Workspace::default();
    let after_two = Cursor::Roots {
        after: Some(node(2)),
    };
    View::open(&graph, &mut state).run(
        GRANT,
        Ok(Progress::More),
        allowance(8, 421),
        &[
            Call::Binding,
            Call::Cursor,
            Call::Root(None),
            Call::Mark(node(2)),
            install(after_two, Edit::Discover(node(2))),
        ],
    )?;
    verify(state == workspace(after_two, &[2], &[2]))?;

    // Resume a workspace whose next root already has an indexed mark.
    state.marked.insert(node(7));
    let after_seven = Cursor::Roots {
        after: Some(node(7)),
    };
    View::open(&graph, &mut state).run(
        GRANT,
        Ok(Progress::More),
        allowance(6, 357),
        &[
            Call::Binding,
            Call::Cursor,
            Call::Root(Some(node(2))),
            Call::Mark(node(7)),
            install(after_seven, Edit::None),
        ],
    )?;
    verify(state == workspace(after_seven, &[2, 7], &[2]))?;
    View::open(&graph, &mut state).run(
        allowance(10, 582),
        Ok(Progress::More),
        allowance(5, 325),
        &[
            Call::Binding,
            Call::Cursor,
            Call::Root(Some(node(7))),
            install(Cursor::Select, Edit::None),
        ],
    )?;
    verify(state == workspace(Cursor::Select, &[2, 7], &[2]))
}

// check: EPHMARK-STRONG-1, EPHMARK-BUDGET-1
#[test]
fn strong_selection_discovery_and_exhaustion() -> Result<(), &'static str> {
    let graph = Graph::from_numbers(&[], &[(3, 6)], vec![]);
    let mut state = workspace(Cursor::Select, &[3, 4], &[3, 4]);
    let edges = Cursor::Edges {
        source: node(3),
        after: None,
    };
    View::open(&graph, &mut state).run(
        GRANT,
        Ok(Progress::More),
        allowance(6, 324),
        &[
            Call::Binding,
            Call::Cursor,
            Call::Pending,
            install(edges, Edit::RemovePending(node(3))),
        ],
    )?;
    verify(state == workspace(edges, &[3, 4], &[4]))?;
    let after_six = Cursor::Edges {
        source: node(3),
        after: Some(node(6)),
    };
    View::open(&graph, &mut state).run(
        GRANT,
        Ok(Progress::More),
        allowance(8, 453),
        &[
            Call::Binding,
            Call::Cursor,
            Call::Edge(node(3), None),
            Call::Mark(node(6)),
            install(after_six, Edit::Discover(node(6))),
        ],
    )?;
    verify(state == workspace(after_six, &[3, 4, 6], &[4, 6]))?;
    let incident = Cursor::Ephemerons {
        guard: node(3),
        after: None,
    };
    View::open(&graph, &mut state).run(
        GRANT,
        Ok(Progress::More),
        allowance(5, 357),
        &[
            Call::Binding,
            Call::Cursor,
            Call::Edge(node(3), Some(node(6))),
            install(incident, Edit::None),
        ],
    )?;
    verify(state == workspace(incident, &[3, 4, 6], &[4, 6]))?;

    let cycle = Graph::from_numbers(&[], &[(3, 3), (3, 4)], vec![]);
    let mut state = workspace(edges, &[3, 4], &[4]);
    let self_edge = Cursor::Edges {
        source: node(3),
        after: Some(node(3)),
    };
    View::open(&cycle, &mut state).run(
        GRANT,
        Ok(Progress::More),
        allowance(6, 389),
        &[
            Call::Binding,
            Call::Cursor,
            Call::Edge(node(3), None),
            Call::Mark(node(3)),
            install(self_edge, Edit::None),
        ],
    )?;
    verify(state == workspace(self_edge, &[3, 4], &[4]))
}

// check: EPHMARK-ACTIVATE-1, EPHMARK-BUDGET-1
#[test]
fn ephemeron_activation_vectors() -> Result<(), &'static str> {
    let cases: &[(_, _, &[_], &[_], _, _)] = &[
        (
            row(3, 1, 2, 4),
            2,
            &[1, 2],
            &[1, 4],
            Edit::Discover(node(4)),
            allowance(9, 581),
        ),
        (
            row(3, 1, 2, 4),
            1,
            &[1, 2, 4],
            &[2, 4],
            Edit::None,
            allowance(7, 517),
        ),
        (
            row(3, 1, 2, 4),
            1,
            &[1],
            &[2],
            Edit::None,
            allowance(6, 485),
        ),
        (
            row(3, 2, 2, 4),
            2,
            &[2],
            &[4],
            Edit::Discover(node(4)),
            allowance(8, 549),
        ),
        (
            row(3, 1, 2, 4),
            2,
            &[2],
            &[1],
            Edit::None,
            allowance(6, 485),
        ),
        (
            row(3, 2, 2, 2),
            2,
            &[2],
            &[2],
            Edit::None,
            allowance(6, 485),
        ),
    ];
    for &(row, guard, initial_marks, probes, edit, cost) in cases {
        let graph = Graph::from_numbers(&[], &[], vec![row]);
        let guard = node(guard);
        let initial = Cursor::Ephemerons { guard, after: None };
        let advanced = Cursor::Ephemerons {
            guard,
            after: Some(row.id),
        };
        let mut state = workspace(initial, initial_marks, &[]);
        let mut expected = workspace(advanced, initial_marks, &[]);
        if let Edit::Discover(value) = edit {
            expected.marked.insert(value);
            expected.pending.insert(value);
        }
        let mut calls = vec![Call::Binding, Call::Cursor, Call::Row(guard, None)];
        calls.extend(probes.iter().copied().map(|id| Call::Mark(node(id))));
        calls.push(install(advanced, edit));
        View::open(&graph, &mut state).run(GRANT, Ok(Progress::More), cost, &calls)?;
        verify(state == expected)?;
        View::open(&graph, &mut state).run(
            GRANT,
            Ok(Progress::More),
            allowance(5, 453),
            &[
                Call::Binding,
                Call::Cursor,
                Call::Row(guard, Some(row.id)),
                install(Cursor::Select, Edit::None),
            ],
        )?;
        expected.cursor = Some(Cursor::Select);
        verify(state == expected)?;
    }
    Ok(())
}

// check: EPHMARK-RETRY-1, EPHMARK-BUDGET-1
#[test]
fn rejects_nonadvancing_and_nonincident_successors() -> Result<(), &'static str> {
    let graph = Graph::default();
    let guard = node(2);
    let bound = row(3, 1, 2, 4).id;
    let initial = workspace(
        Cursor::Ephemerons {
            guard,
            after: Some(bound),
        },
        &[2],
        &[],
    );
    let mut state = initial.clone();
    for (row, outcome) in [
        (row(3, 9, 9, 4), MarkError::InvalidSuccessor),
        (row(4, 9, 9, 4), MarkError::InvalidIncidence),
        (row(2, 1, 2, 4), MarkError::InvalidSuccessor),
        (row(3, 1, 2, 4), MarkError::InvalidSuccessor),
    ] {
        let mut view = View::open(&graph, &mut state);
        view.row_override = Some(row);
        view.run(
            GRANT,
            Err(outcome),
            allowance(3, 323),
            &[Call::Binding, Call::Cursor, Call::Row(guard, Some(bound))],
        )?;
        verify(state == initial)?;
    }
    let initial = workspace(Cursor::Ephemerons { guard, after: None }, &[2], &[]);
    let mut state = initial.clone();
    let mut view = View::open(&graph, &mut state);
    view.row_override = Some(row(0, 1, 9, 4));
    view.run(
        GRANT,
        Err(MarkError::InvalidIncidence),
        allowance(3, 323),
        &[Call::Binding, Call::Cursor, Call::Row(guard, None)],
    )?;
    verify(state == initial)?;

    for candidate in [node(3), node(2)] {
        let after = Some(node(3));
        let initial = workspace(Cursor::Roots { after }, &[3], &[3]);
        let mut state = initial.clone();
        let mut view = View::open(&graph, &mut state);
        view.root_override = Some(candidate);
        view.run(
            GRANT,
            Err(MarkError::InvalidSuccessor),
            allowance(3, 195),
            &[Call::Binding, Call::Cursor, Call::Root(after)],
        )?;
        verify(state == initial)?;
        let initial = workspace(
            Cursor::Edges {
                source: guard,
                after,
            },
            &[2, 3],
            &[],
        );
        let mut state = initial.clone();
        let mut view = View::open(&graph, &mut state);
        view.edge_override = Some(candidate);
        view.run(
            GRANT,
            Err(MarkError::InvalidSuccessor),
            allowance(3, 227),
            &[Call::Binding, Call::Cursor, Call::Edge(guard, after)],
        )?;
        verify(state == initial)?;
    }
    Ok(())
}

// check: EPHMARK-EPOCH-1, EPHMARK-RETRY-1, EPHMARK-BUDGET-1
#[test]
fn value_probe_error_and_stale_discovery_retry() -> Result<(), &'static str> {
    let conditional = row(3, 1, 2, 4);
    let graph = Graph::from_numbers(&[], &[], vec![conditional]);
    let guard = node(2);
    let initial = workspace(Cursor::Ephemerons { guard, after: None }, &[1, 2], &[]);
    let mut state = initial.clone();
    let advanced = Cursor::Ephemerons {
        guard,
        after: Some(conditional.id),
    };
    let calls = [
        Call::Binding,
        Call::Cursor,
        Call::Row(guard, None),
        Call::Mark(node(1)),
        Call::Mark(node(4)),
        install(advanced, Edit::Discover(node(4))),
    ];
    let mut view = View::open(&graph, &mut state);
    view.fail_at = Some(5);
    view.run(
        GRANT,
        Err(MarkError::Source(5)),
        allowance(5, 387),
        &calls[..5],
    )?;
    verify(state == initial)?;
    let mut view = View::open(&graph, &mut state);
    view.stale_install = true;
    view.run(GRANT, Err(MarkError::Stale), GRANT, &calls)?;
    verify(state == initial)?;
    View::open(&graph, &mut state).run(GRANT, Ok(Progress::More), GRANT, &calls)?;
    verify(state == workspace(advanced, &[1, 2, 4], &[4]))
}

fn check_complete(
    graph: &Graph,
    expected_marks: &BTreeSet<NodeId>,
    calls: usize,
    interrupt: bool,
) -> Verdict {
    let mut state = Workspace::default();
    let mut row_visits = BTreeSet::new();
    let mut discovered = BTreeSet::new();
    for index in 0..calls {
        let initial = state.clone();
        let mut view = View::open(graph, &mut state);
        let step = mark_step(EXPECTED, &mut view, GRANT);
        let expected_progress = if index + 1 == calls {
            Progress::Complete
        } else {
            Progress::More
        };
        verify(step.progress == Ok(expected_progress) && step.work == work_for(&view.calls))?;
        verify(
            step.work.record_operations <= GRANT.record_operations
                && step.work.logical_bytes <= GRANT.logical_bytes,
        )?;
        let [.., Call::Install(snapshot, update)] = view.calls.as_slice() else {
            return Err("specgraph assertion");
        };
        verify(
            *snapshot == EXPECTED
                && !view.calls[..view.calls.len() - 1]
                    .iter()
                    .any(|call| matches!(call, Call::Install(..))),
        )?;
        if let (Edit::Discover(value), _) = (update.edit, update.cursor) {
            verify(discovered.insert(value))?;
        }
        if let Some(Cursor::Ephemerons { guard, after }) = initial.cursor {
            if let Cursor::Ephemerons {
                guard: advanced_guard,
                after: Some(row),
            } = update.cursor
            {
                verify(
                    guard == advanced_guard
                        && after.is_none_or(|previous| previous < row)
                        && row_visits.insert((guard, row)),
                )?;
            }
        }

        if interrupt {
            // For each split, fail every attempted operation in the original
            // transition, then retry through a fresh handle and old workspace.
            for end in 1..=view.calls.len() {
                let prefix = &view.calls[..end];
                let mut remounted = initial.clone();
                let mut injected = View::open(graph, &mut remounted);
                injected.fail_at = Some(end);
                injected.run(GRANT, Err(MarkError::Source(end)), work_for(prefix), prefix)?;
                verify(remounted == initial)?;
                View::open(graph, &mut remounted).run(
                    GRANT,
                    Ok(expected_progress),
                    step.work,
                    &view.calls,
                )?;
                verify(&remounted == view.workspace)?;
            }
            let mut remounted = initial.clone();
            let mut stale = View::open(graph, &mut remounted);
            stale.stale_install = true;
            stale.run(GRANT, Err(MarkError::Stale), step.work, &view.calls)?;
            verify(remounted == initial)?;
        }
    }

    let expected_visits: BTreeSet<_> = graph
        .rows
        .iter()
        .flat_map(|row| [(row.owner, row.id), (row.key, row.id)])
        .filter(|(guard, _)| expected_marks.contains(guard))
        .collect();
    verify(row_visits == expected_visits && discovered == *expected_marks)?;
    verify(
        state.cursor == Some(Cursor::Complete)
            && state.marked == *expected_marks
            && state.pending.is_empty(),
    )?;
    let completed = state.clone();
    View::open(graph, &mut state).run(
        GRANT,
        Ok(Progress::Complete),
        allowance(2, 130),
        &[Call::Binding, Call::Cursor],
    )?;
    verify(state == completed)?;
    let mut stale_complete = View::open(graph, &mut state);
    stale_complete.binding.scratch = OTHER;
    stale_complete.run(
        GRANT,
        Err(MarkError::Stale),
        allowance(1, 64),
        &[Call::Binding],
    )?;
    verify(state == completed)
}

// check: EPHMARK-COMPLETE-1, EPHMARK-ACTIVATE-1, EPHMARK-RETRY-1, EPHMARK-BUDGET-1, EPHMARK-EPOCH-1
#[test]
fn remounts_and_interruptions_at_every_vector_transition() -> Result<(), &'static str> {
    let mixed = Graph::from_numbers(
        &[1, 2],
        &[(3, 4), (7, 6)],
        vec![
            row(10, 1, 2, 3),
            row(11, 4, 2, 5),
            row(12, 1, 6, 7),
            row(13, 8, 2, 9),
            row(14, 5, 5, 10),
            row(15, 1, 99, 99),
        ],
    );
    check_complete(
        &mixed,
        &[1, 2, 3, 4, 5, 10].into_iter().map(node).collect(),
        31,
        true,
    )?;
    for (owner, key) in [(1, 2), (2, 1)] {
        let graph = Graph::from_numbers(&[1, 2], &[], vec![row(3, owner, key, 4)]);
        check_complete(&graph, &[1, 2, 4].into_iter().map(node).collect(), 15, true)?;
    }
    check_complete(&Graph::default(), &BTreeSet::new(), 2, true)
}

fn verify_closure(graph: &Graph, interrupt: bool) -> Verdict {
    let closure = graph.closure();
    let edge_count: usize = graph
        .edges
        .iter()
        .filter(|(source, _)| closure.contains(source))
        .map(|(_, edges)| edges.len())
        .sum();
    let incidence_count: usize = graph
        .rows
        .iter()
        .map(|row| {
            usize::from(closure.contains(&row.owner))
                + usize::from(row.owner != row.key && closure.contains(&row.key))
        })
        .sum();
    let total = graph.roots.len() + edge_count + incidence_count + 3 * closure.len() + 2;
    check_complete(graph, &closure, total, interrupt)
}

// check: EPHMARK-COMPLETE-1, EPHMARK-ACTIVATE-1, EPHMARK-STRONG-1
#[test]
fn closed_cycles_duplicate_endpoints_and_full_width_ids() -> Result<(), &'static str> {
    let graph = Graph::from_numbers(
        &[0, 255],
        &[(255, 0), (1, 2), (2, 1)],
        vec![
            row(255, 0, 255, 1),
            row(0, 0, 255, 1),
            row(128, 255, 0, 2),
            row(127, 1, 1, 3),
            row(4, 3, 4, 5),
            row(3, 3, 5, 4),
            row(2, 4, 4, 4),
            row(1, 6, 7, 8),
            row(7, 6, 8, 7),
        ],
    );
    verify(graph.closure() == [0, 1, 2, 3, 255].into_iter().map(node).collect())?;
    verify_closure(&graph, true)?;

    let low = node(255);
    let mut wide = [0; 32];
    wide[0] = 0x80;
    let high = NodeId(wide);
    wide[0] = 0x7f;
    let middle = NodeId(wide);
    let wide = Graph {
        roots: BTreeSet::from([low]),
        edges: BTreeMap::from([(low, BTreeSet::from([high, middle, low]))]),
        rows: vec![
            Ephemeron {
                id: EphemeronId(high.0),
                owner: high,
                key: middle,
                value: low,
            },
            Ephemeron {
                id: EphemeronId(low.0),
                owner: high,
                key: middle,
                value: low,
            },
            Ephemeron {
                id: EphemeronId(middle.0),
                owner: middle,
                key: low,
                value: high,
            },
        ],
    };
    verify_closure(&wide, true)
}

fn next_sample(state: &mut u64, limit: u64) -> u8 {
    *state ^= *state << 13;
    *state ^= *state >> 7;
    *state ^= *state << 17;
    (*state % limit) as u8
}

// check: EPHMARK-COMPLETE-1, EPHMARK-ACTIVATE-1, EPHMARK-STRONG-1, EPHMARK-BUDGET-1
#[test]
fn seeded_graphs_match_whole_graph_closure_and_exact_work() -> Result<(), &'static str> {
    let mut seed = 0x7317_a93d_b4e1_d509;
    for _ in 0..200 {
        let size = 1 + next_sample(&mut seed, 13);
        let limit = u64::from(size);
        let roots: Vec<_> = (0..next_sample(&mut seed, limit))
            .map(|_| next_sample(&mut seed, limit))
            .collect();
        let edges: Vec<_> = (0..next_sample(&mut seed, 24))
            .map(|_| (next_sample(&mut seed, limit), next_sample(&mut seed, limit)))
            .collect();
        let rows = (0..next_sample(&mut seed, 28))
            .rev()
            .map(|id| {
                row(
                    id,
                    next_sample(&mut seed, limit),
                    next_sample(&mut seed, limit),
                    next_sample(&mut seed, limit),
                )
            })
            .collect();
        verify_closure(&Graph::from_numbers(&roots, &edges, rows), false)?;
    }
    Ok(())
}
