#![forbid(unsafe_code)]

use pigiron_ephemeron_mark::{
    ADVANCING_BUDGET, Binding, Cursor, Edit, Ephemeron, EphemeronId, EphemeronStore, Install,
    MarkError, NodeId, Progress, SnapshotId, Update, Work, mark_step,
};

const VALUE: NodeId = NodeId([3; 32]);
const ROW: EphemeronId = EphemeronId([0; 32]);

struct Store {
    snapshot: SnapshotId,
    cursor: Cursor,
    row: Option<Ephemeron>,
    marks: Vec<NodeId>,
    installed: Option<(SnapshotId, Update)>,
}

impl Store {
    fn new(cursor: Cursor) -> Self {
        Self {
            snapshot: SnapshotId([1; 32]),
            cursor,
            row: None,
            marks: Vec::new(),
            installed: None,
        }
    }
}

impl EphemeronStore for Store {
    type Error = ();

    fn binding(&mut self) -> Result<Binding, ()> {
        Ok(Binding {
            source: self.snapshot,
            scratch: self.snapshot,
        })
    }

    fn cursor(&mut self) -> Result<Option<Cursor>, ()> {
        Ok(Some(self.cursor))
    }

    fn next_root(&mut self, _: Option<NodeId>) -> Result<Option<NodeId>, ()> {
        Ok(None)
    }

    fn next_edge(&mut self, _: NodeId, _: Option<NodeId>) -> Result<Option<NodeId>, ()> {
        Ok(None)
    }

    fn next_ephemeron(
        &mut self,
        _: NodeId,
        _: Option<EphemeronId>,
    ) -> Result<Option<Ephemeron>, ()> {
        Ok(self.row)
    }

    fn is_marked(&mut self, node: NodeId) -> Result<bool, ()> {
        self.marks.push(node);
        Ok(false)
    }

    fn first_pending(&mut self) -> Result<Option<NodeId>, ()> {
        Ok(None)
    }

    fn install(&mut self, expected: SnapshotId, update: Update) -> Result<Install, ()> {
        self.installed = Some((expected, update));
        Ok(if expected == self.snapshot {
            Install::Applied
        } else {
            Install::Stale
        })
    }
}

fn verify(satisfied: bool) -> Result<(), &'static str> {
    satisfied.then_some(()).ok_or("specgraph assertion")
}

// check: EPHMARK-ACTIVATE-1, EPHMARK-RETRY-1, EPHMARK-BUDGET-1
#[test]
fn incidence_and_guard_deduplication_compare_all_node_octets() -> Result<(), &'static str> {
    let guard = NodeId([1; 32]);
    let start = Cursor::Ephemerons { guard, after: None };
    let advance = Cursor::Ephemerons {
        guard,
        after: Some(ROW),
    };
    for octet in 0..32 {
        let mut neighbor = guard.0;
        neighbor[octet] ^= 1;
        let neighbor = NodeId(neighbor);
        for (owner, key, incident) in [
            (neighbor, neighbor, false),
            (neighbor, guard, true),
            (guard, neighbor, true),
        ] {
            let mut store = Store::new(start);
            store.row = Some(Ephemeron {
                id: ROW,
                owner,
                key,
                value: VALUE,
            });
            let step = mark_step(store.snapshot, &mut store, ADVANCING_BUDGET);
            if incident {
                verify(
                    step.progress == Ok(Progress::More)
                        && step.work
                            == Work {
                                record_operations: 6,
                                logical_bytes: 485,
                            }
                        && store.marks == [neighbor]
                        && store.installed
                            == Some((
                                store.snapshot,
                                Update {
                                    cursor: advance,
                                    edit: Edit::None,
                                },
                            )),
                )?;
            } else {
                verify(
                    step.progress == Err(MarkError::InvalidIncidence)
                        && step.work
                            == Work {
                                record_operations: 3,
                                logical_bytes: 323,
                            }
                        && store.marks.is_empty()
                        && store.installed.is_none(),
                )?;
            }
        }
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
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

struct IndexedStore {
    snapshot: SnapshotId,
    cursor: Option<Cursor>,
    root: NodeId,
    edge: NodeId,
    rows: [Ephemeron; 2],
    marked: std::collections::BTreeSet<NodeId>,
    pending: std::collections::BTreeSet<NodeId>,
    calls: Vec<Call>,
}

impl EphemeronStore for IndexedStore {
    type Error = ();

    fn binding(&mut self) -> Result<Binding, ()> {
        self.calls.push(Call::Binding);
        Ok(Binding {
            source: self.snapshot,
            scratch: self.snapshot,
        })
    }

    fn cursor(&mut self) -> Result<Option<Cursor>, ()> {
        self.calls.push(Call::Cursor);
        Ok(self.cursor)
    }

    fn next_root(&mut self, after: Option<NodeId>) -> Result<Option<NodeId>, ()> {
        self.calls.push(Call::Root(after));
        Ok(after
            .is_none_or(|bound| self.root.0 > bound.0)
            .then_some(self.root))
    }

    fn next_edge(&mut self, source: NodeId, after: Option<NodeId>) -> Result<Option<NodeId>, ()> {
        self.calls.push(Call::Edge(source, after));
        Ok(
            (source == self.root && after.is_none_or(|bound| self.edge.0 > bound.0))
                .then_some(self.edge),
        )
    }

    fn next_ephemeron(
        &mut self,
        guard: NodeId,
        after: Option<EphemeronId>,
    ) -> Result<Option<Ephemeron>, ()> {
        self.calls.push(Call::Row(guard, after));
        Ok(self
            .rows
            .iter()
            .copied()
            .filter(|row| row.owner == guard || row.key == guard)
            .filter(|row| after.is_none_or(|bound| row.id.0 > bound.0))
            .min_by_key(|row| row.id.0))
    }

    fn is_marked(&mut self, node: NodeId) -> Result<bool, ()> {
        self.calls.push(Call::Mark(node));
        Ok(self.marked.contains(&node))
    }

    fn first_pending(&mut self) -> Result<Option<NodeId>, ()> {
        self.calls.push(Call::Pending);
        Ok(self.pending.iter().copied().min_by_key(|node| node.0))
    }

    fn install(&mut self, expected: SnapshotId, update: Update) -> Result<Install, ()> {
        self.calls.push(Call::Install(expected, update));
        if expected != self.snapshot {
            return Ok(Install::Stale);
        }
        match update.edit {
            Edit::None => (),
            Edit::Discover(node) => {
                self.marked.insert(node);
                self.pending.insert(node);
            }
            Edit::RemovePending(node) => {
                self.pending.remove(&node);
            }
        }
        self.cursor = Some(update.cursor);
        Ok(Install::Applied)
    }
}

// check: EPHMARK-EPOCH-1, EPHMARK-ROOTS-1, EPHMARK-STRONG-1, EPHMARK-ACTIVATE-1, EPHMARK-COMPLETE-1, EPHMARK-BUDGET-1
#[test]
fn full_width_identities_survive_every_transition() -> Result<(), &'static str> {
    for octet in 0..32 {
        let varying = std::array::from_fn(|i| i as u8 + 1);
        let mut low = varying;
        let mut high = varying;
        low[octet] = 0x7f;
        high[octet] = 0x80;
        let guard = NodeId(low);
        let key = NodeId(high);
        let value = NodeId([0xff; 32]);
        let low_id = EphemeronId(low);
        let high_id = EphemeronId(high);
        for snapshot in [SnapshotId(varying), SnapshotId([0; 32])] {
            for (owner, other) in [(guard, key), (key, guard)] {
                let mut store = IndexedStore {
                    snapshot,
                    cursor: None,
                    root: guard,
                    edge: key,
                    // Deliberately supply reverse data order to the byte-based seek oracle.
                    rows: [
                        Ephemeron {
                            id: high_id,
                            owner,
                            key: other,
                            value,
                        },
                        Ephemeron {
                            id: low_id,
                            owner: guard,
                            key: guard,
                            value: key,
                        },
                    ],
                    marked: Default::default(),
                    pending: Default::default(),
                    calls: Vec::new(),
                };
                let edges = |source, after| Cursor::Edges { source, after };
                let incident = |guard, after| Cursor::Ephemerons { guard, after };
                let expected = [
                    (
                        vec![Call::Root(None), Call::Mark(guard)],
                        Cursor::Roots { after: Some(guard) },
                        Edit::Discover(guard),
                        8,
                        421,
                    ),
                    (
                        vec![Call::Root(Some(guard))],
                        Cursor::Select,
                        Edit::None,
                        5,
                        325,
                    ),
                    (
                        vec![Call::Pending],
                        edges(guard, None),
                        Edit::RemovePending(guard),
                        6,
                        324,
                    ),
                    (
                        vec![Call::Edge(guard, None), Call::Mark(key)],
                        edges(guard, Some(key)),
                        Edit::Discover(key),
                        8,
                        453,
                    ),
                    (
                        vec![Call::Edge(guard, Some(key))],
                        incident(guard, None),
                        Edit::None,
                        5,
                        357,
                    ),
                    (
                        vec![Call::Row(guard, None), Call::Mark(key)],
                        incident(guard, Some(low_id)),
                        Edit::None,
                        6,
                        485,
                    ),
                    (
                        vec![
                            Call::Row(guard, Some(low_id)),
                            Call::Mark(key),
                            Call::Mark(value),
                        ],
                        incident(guard, Some(high_id)),
                        Edit::Discover(value),
                        9,
                        581,
                    ),
                    (
                        vec![Call::Row(guard, Some(high_id))],
                        Cursor::Select,
                        Edit::None,
                        5,
                        453,
                    ),
                    (
                        vec![Call::Pending],
                        edges(key, None),
                        Edit::RemovePending(key),
                        6,
                        324,
                    ),
                    (
                        vec![Call::Edge(key, None)],
                        incident(key, None),
                        Edit::None,
                        5,
                        357,
                    ),
                    (
                        vec![Call::Row(key, None), Call::Mark(guard), Call::Mark(value)],
                        incident(key, Some(high_id)),
                        Edit::None,
                        7,
                        517,
                    ),
                    (
                        vec![Call::Row(key, Some(high_id))],
                        Cursor::Select,
                        Edit::None,
                        5,
                        453,
                    ),
                    (
                        vec![Call::Pending],
                        edges(value, None),
                        Edit::RemovePending(value),
                        6,
                        324,
                    ),
                    (
                        vec![Call::Edge(value, None)],
                        incident(value, None),
                        Edit::None,
                        5,
                        357,
                    ),
                    (
                        vec![Call::Row(value, None)],
                        Cursor::Select,
                        Edit::None,
                        5,
                        453,
                    ),
                    (vec![Call::Pending], Cursor::Complete, Edit::None, 5, 292),
                ];
                for (calls, cursor, edit, record_operations, logical_bytes) in expected {
                    let mut expected_calls = vec![Call::Binding, Call::Cursor];
                    expected_calls.extend(calls);
                    expected_calls.push(Call::Install(snapshot, Update { cursor, edit }));
                    let step = mark_step(snapshot, &mut store, ADVANCING_BUDGET);
                    let progress = if cursor == Cursor::Complete {
                        Progress::Complete
                    } else {
                        Progress::More
                    };
                    verify(
                        step.progress == Ok(progress)
                            && step.work
                                == Work {
                                    record_operations,
                                    logical_bytes,
                                }
                            && store.cursor == Some(cursor)
                            && std::mem::take(&mut store.calls) == expected_calls,
                    )?;
                }
                let terminal = mark_step(snapshot, &mut store, ADVANCING_BUDGET);
                verify(
                    terminal.progress == Ok(Progress::Complete)
                        && terminal.work
                            == Work {
                                record_operations: 2,
                                logical_bytes: 130,
                            }
                        && store.calls == [Call::Binding, Call::Cursor]
                        && store.marked == [guard, key, value].into_iter().collect()
                        && store.pending.is_empty(),
                )?;
            }
        }
    }
    Ok(())
}
