#![forbid(unsafe_code)]
use pigiron_strong_mark::*;
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Bound::{Excluded, Unbounded};

macro_rules! verdict {
    ($condition:expr) => {
        if !$condition {
            return Err("specgraph assertion");
        }
    };
}

macro_rules! verdict_eq {
    ($actual:expr, $expected:expr $(,)?) => {
        verdict!(&$actual == &$expected)
    };
}
const HEAD: SnapshotId = SnapshotId([7; 32]);
const OTHER: SnapshotId = SnapshotId([8; 32]);

fn node(n: u32) -> NodeId {
    let mut key = [0; 32];
    key[28..].copy_from_slice(&n.to_be_bytes());
    NodeId(key)
}
fn budget(operations: u64, bytes: u64) -> Budget {
    Budget {
        record_operations: operations,
        logical_bytes: bytes,
    }
}

#[derive(Default)]
struct Graph {
    roots: BTreeSet<NodeId>,
    edges: BTreeMap<NodeId, BTreeSet<NodeId>>,
}
#[derive(Clone, Default, Debug, Eq, PartialEq)]
struct Scratch {
    cursor: Option<Cursor>,
    marked: BTreeSet<NodeId>,
    pending: BTreeSet<NodeId>,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Call {
    Binding,
    Cursor,
    Root(Option<NodeId>),
    Edge(NodeId, Option<NodeId>),
    Mark(NodeId),
    First,
    Apply(SnapshotId, Update),
}

struct Handle<'a> {
    graph: &'a Graph,
    scratch: &'a mut Scratch,
    binding: Binding,
    calls: Vec<Call>,
    fail: Option<usize>,
    corrupt_next: Option<NodeId>,
    stale_write: bool,
}

impl<'a> Handle<'a> {
    fn open(graph: &'a Graph, scratch: &'a mut Scratch) -> Self {
        Self {
            graph,
            scratch,
            binding: Binding {
                source: HEAD,
                scratch: HEAD,
            },
            calls: Vec::new(),
            fail: None,
            corrupt_next: None,
            stale_write: false,
        }
    }
    fn record(&mut self, call: Call) -> Result<(), usize> {
        self.calls.push(call);
        let n = self.calls.len();
        if self.fail == Some(n) { Err(n) } else { Ok(()) }
    }
}

fn next(set: &BTreeSet<NodeId>, after: Option<NodeId>) -> Option<NodeId> {
    set.range((after.map_or(Unbounded, Excluded), Unbounded))
        .next()
        .copied()
}

impl MarkStore for Handle<'_> {
    type Error = usize;
    fn binding(&mut self) -> Result<Binding, usize> {
        self.record(Call::Binding)?;
        Ok(self.binding)
    }
    fn cursor(&mut self) -> Result<Option<Cursor>, usize> {
        self.record(Call::Cursor)?;
        Ok(self.scratch.cursor)
    }
    fn next_root(&mut self, after: Option<NodeId>) -> Result<Option<NodeId>, usize> {
        self.record(Call::Root(after))?;
        Ok(self.corrupt_next.or_else(|| next(&self.graph.roots, after)))
    }
    fn next_edge(
        &mut self,
        source: NodeId,
        after: Option<NodeId>,
    ) -> Result<Option<NodeId>, usize> {
        self.record(Call::Edge(source, after))?;
        Ok(self
            .corrupt_next
            .or_else(|| self.graph.edges.get(&source).and_then(|es| next(es, after))))
    }
    fn is_marked(&mut self, node: NodeId) -> Result<bool, usize> {
        self.record(Call::Mark(node))?;
        Ok(self.scratch.marked.contains(&node))
    }
    fn first_pending(&mut self) -> Result<Option<NodeId>, usize> {
        self.record(Call::First)?;
        Ok(self.scratch.pending.first().copied())
    }
    fn install(&mut self, expected: SnapshotId, update: Update) -> Result<Install, usize> {
        self.record(Call::Apply(expected, update))?;
        if self.stale_write || expected != self.binding.source || expected != self.binding.scratch {
            return Ok(Install::Stale);
        }
        match update.edit {
            Edit::None => (),
            Edit::Discover(id) => {
                if self.scratch.marked.contains(&id) || self.scratch.pending.contains(&id) {
                    return Err(usize::MAX);
                }
                self.scratch.marked.insert(id);
                self.scratch.pending.insert(id);
            }
            Edit::RemovePending(id) => {
                if !self.scratch.pending.remove(&id) {
                    return Err(usize::MAX);
                }
            }
        }
        self.scratch.cursor = Some(update.cursor);
        Ok(Install::Applied)
    }
}

fn cost(calls: &[Call]) -> Work {
    let mut total = budget(0, 0);
    for c in calls {
        let (ops, bytes) = match c {
            Call::Binding => (1, 64),
            Call::Cursor => (1, 66),
            Call::Root(_) => (1, 65),
            Call::Edge(_, _) => (1, 97),
            Call::Mark(_) | Call::First => (1, 32),
            Call::Apply(_, u) => match u.edit {
                Edit::None => (2, 130),
                Edit::Discover(_) => (4, 194),
                Edit::RemovePending(_) => (3, 162),
            },
        };
        total.record_operations += ops;
        total.logical_bytes += bytes;
    }
    total
}

// check: MARK-EPOCH-1, MARK-RETRY-1, MARK-BUDGET-1
#[test]
fn insufficient_grant_and_changed_epoch_have_no_effects() -> Result<(), &'static str> {
    verdict_eq!(ADVANCING_BUDGET, budget(8, 453));
    let graph = Graph::default();
    let mut scratch = Scratch::default();
    let mut h = Handle::open(&graph, &mut scratch);
    h.fail = Some(1);
    for b in [budget(0, 0), budget(7, u64::MAX), budget(u64::MAX, 452)] {
        let result = mark_step(HEAD, &mut h, b);
        verdict_eq!(
            (result.progress, result.work),
            (Ok(Progress::Deferred), budget(0, 0))
        );
        verdict!(h.calls.is_empty());
    }
    h.fail = None;
    for (source, scratch) in [(OTHER, HEAD), (HEAD, OTHER), (OTHER, OTHER)] {
        h.binding = Binding { source, scratch };
        h.calls.clear();
        let result = mark_step(HEAD, &mut h, ADVANCING_BUDGET);
        verdict_eq!(
            (result.progress, result.work),
            (Err(MarkError::Stale), budget(1, 64))
        );
        verdict_eq!(h.calls, [Call::Binding]);
    }
    verdict_eq!(*h.scratch, Scratch::default());
    Ok(())
}

fn fixture() -> Graph {
    Graph {
        roots: [node(2), node(4)].into(),
        edges: [(2, 3), (3, 2), (4, 3), (5, 6), (6, 5)]
            .into_iter()
            .map(|(a, b)| (node(a), [node(b)].into()))
            .collect(),
    }
}

fn sequence() -> Vec<(Call, Option<NodeId>, Cursor, Edit)> {
    use Call::{Edge, First, Root};
    use Cursor::{Complete, Edges, Roots, Select};
    use Edit::{Discover, RemovePending};
    let (a, b, c) = (node(2), node(3), node(4));
    vec![
        (Root(None), Some(a), Roots { after: Some(a) }, Discover(a)),
        (
            Root(Some(a)),
            Some(c),
            Roots { after: Some(c) },
            Discover(c),
        ),
        (Root(Some(c)), None, Select, Edit::None),
        (
            First,
            None,
            Edges {
                source: a,
                after: None,
            },
            RemovePending(a),
        ),
        (
            Edge(a, None),
            Some(b),
            Edges {
                source: a,
                after: Some(b),
            },
            Discover(b),
        ),
        (Edge(a, Some(b)), None, Select, Edit::None),
        (
            First,
            None,
            Edges {
                source: b,
                after: None,
            },
            RemovePending(b),
        ),
        (
            Edge(b, None),
            Some(a),
            Edges {
                source: b,
                after: Some(a),
            },
            Edit::None,
        ),
        (Edge(b, Some(a)), None, Select, Edit::None),
        (
            First,
            None,
            Edges {
                source: c,
                after: None,
            },
            RemovePending(c),
        ),
        (
            Edge(c, None),
            Some(b),
            Edges {
                source: c,
                after: Some(b),
            },
            Edit::None,
        ),
        (Edge(c, Some(b)), None, Select, Edit::None),
        (First, None, Complete, Edit::None),
    ]
}

// check: MARK-ROOTS-1, MARK-EDGES-1, MARK-COMPLETE-1, MARK-EPOCH-1, MARK-BUDGET-1, MARK-RETRY-1
#[test]
fn restart_at_every_transition_and_retry_every_adapter_failure() -> Result<(), &'static str> {
    let g = fixture();
    let mut s = Scratch::default();
    for (probe, mark, cursor, edit) in sequence() {
        let mut script = vec![Call::Binding, Call::Cursor, probe];
        if let Some(id) = mark {
            script.push(Call::Mark(id))
        }
        script.push(Call::Apply(HEAD, Update { cursor, edit }));
        let before = s.clone();
        for fault in 1..=script.len() {
            let mut h = Handle::open(&g, &mut s);
            h.fail = Some(fault);
            let result = mark_step(HEAD, &mut h, ADVANCING_BUDGET);
            verdict_eq!(h.calls, script[..fault]);
            verdict_eq!(
                (result.progress, result.work),
                (Err(MarkError::Source(fault)), cost(&script[..fault]))
            );
            verdict_eq!(*h.scratch, before);
        }
        let mut h = Handle::open(&g, &mut s);
        h.stale_write = true;
        let stale = mark_step(HEAD, &mut h, ADVANCING_BUDGET);
        verdict_eq!(h.calls, script);
        verdict_eq!(*h.scratch, before);
        verdict_eq!(
            (stale.progress, stale.work),
            (Err(MarkError::Stale), cost(&script))
        );
        let mut h = Handle::open(&g, &mut s);
        let result = mark_step(HEAD, &mut h, ADVANCING_BUDGET);
        verdict_eq!(h.calls, script);
        verdict_eq!(result.work, cost(&script));
        verdict_eq!(
            result.progress,
            Ok(if cursor == Cursor::Complete {
                Progress::Complete
            } else {
                Progress::More
            })
        );
    }
    verdict_eq!(s.marked, [node(2), node(3), node(4)].into());
    verdict!(s.pending.is_empty());
    let mut h = Handle::open(&g, &mut s);
    let done = mark_step(HEAD, &mut h, ADVANCING_BUDGET);
    verdict_eq!(h.calls, [Call::Binding, Call::Cursor]);
    verdict_eq!(
        (done.progress, done.work),
        (Ok(Progress::Complete), budget(2, 130))
    );
    Ok(())
}

// check: MARK-RETRY-1, MARK-EDGES-1, MARK-ROOTS-1, MARK-BUDGET-1
#[test]
fn invalid_successor_is_rejected_before_a_mark_probe() -> Result<(), &'static str> {
    let graph = fixture();
    let after = Some(node(4));
    for cursor in [
        Cursor::Roots { after },
        Cursor::Edges {
            source: node(2),
            after,
        },
    ] {
        for invalid in [node(4), node(3)] {
            let mut s = Scratch {
                cursor: Some(cursor),
                ..Scratch::default()
            };
            let before = s.clone();
            let mut h = Handle::open(&graph, &mut s);
            h.corrupt_next = Some(invalid);
            let step = mark_step(HEAD, &mut h, ADVANCING_BUDGET);
            verdict_eq!(step.progress, Err(MarkError::InvalidSuccessor));
            verdict_eq!(h.calls.len(), 3);
            verdict_eq!(step.work, cost(&h.calls));
            verdict_eq!(*h.scratch, before);
        }
    }
    Ok(())
}

// check: MARK-ROOTS-1, MARK-EDGES-1, MARK-COMPLETE-1, MARK-BUDGET-1
#[test]
fn exact_closure_for_every_three_vertex_graph_and_root_subset() -> Result<(), &'static str> {
    for edges in 0u16..512 {
        for roots in 0u8..8 {
            let mut g = Graph::default();
            let mut reachable = roots;
            for a in 0..3 {
                if roots & (1 << a) != 0 {
                    g.roots.insert(node(a));
                }
                for b in 0..3 {
                    if edges & (1 << (3 * a + b)) != 0 {
                        g.edges.entry(node(a)).or_default().insert(node(b));
                    }
                }
            }
            for _ in 0..3 {
                for a in 0..3 {
                    if reachable & (1 << a) != 0 {
                        reachable |= ((edges >> (3 * a)) & 7) as u8;
                    }
                }
            }
            let mut scratch = Scratch::default();
            for _ in 0..32 {
                let mut handle = Handle::open(&g, &mut scratch);
                let step = mark_step(HEAD, &mut handle, budget(u64::MAX, u64::MAX));
                verdict_eq!(step.work, cost(&handle.calls));
                verdict!(step.work.record_operations <= 8 && step.work.logical_bytes <= 453);
                if step.progress == Ok(Progress::Complete) {
                    break;
                }
                verdict_eq!(step.progress, Ok(Progress::More));
            }
            verdict_eq!(scratch.cursor, Some(Cursor::Complete));
            let expected = (0..3)
                .filter(|a| reachable & (1 << a) != 0)
                .map(node)
                .collect();
            verdict_eq!(scratch.marked, expected);
        }
    }
    Ok(())
}
