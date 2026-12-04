#![forbid(unsafe_code)]

use pigiron_ephemeron_mark::{
    Binding, Budget, Cursor, Edit, Ephemeron, EphemeronId, EphemeronStore, Install, MarkError,
    NodeId, Progress, SnapshotId, Update, Work, mark_step,
};

const SOURCE: NodeId = NodeId([1; 32]);
const GRANT: Budget = Budget {
    record_operations: 9,
    logical_bytes: 581,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Call {
    Root(Option<NodeId>),
    Edge(NodeId, Option<NodeId>),
    Incident(NodeId, Option<EphemeronId>),
    Pending,
    Mark(NodeId),
    Install(SnapshotId, Update),
}

struct Store {
    cursor: Cursor,
    boundary: NodeId,
    row: Ephemeron,
    marked: [NodeId; 2],
    calls: Vec<Call>,
}

impl EphemeronStore for Store {
    type Error = &'static str;

    fn binding(&mut self) -> Result<Binding, Self::Error> {
        Ok(Binding {
            source: SnapshotId(self.boundary.0),
            scratch: SnapshotId(self.boundary.0),
        })
    }

    fn cursor(&mut self) -> Result<Option<Cursor>, Self::Error> {
        Ok(Some(self.cursor))
    }

    fn next_root(&mut self, after: Option<NodeId>) -> Result<Option<NodeId>, Self::Error> {
        self.calls.push(Call::Root(after));
        Ok(Some(self.boundary))
    }

    fn next_edge(
        &mut self,
        source: NodeId,
        after: Option<NodeId>,
    ) -> Result<Option<NodeId>, Self::Error> {
        self.calls.push(Call::Edge(source, after));
        Ok(Some(self.boundary))
    }

    fn next_ephemeron(
        &mut self,
        guard: NodeId,
        after: Option<EphemeronId>,
    ) -> Result<Option<Ephemeron>, Self::Error> {
        self.calls.push(Call::Incident(guard, after));
        Ok(Some(self.row))
    }

    fn is_marked(&mut self, node: NodeId) -> Result<bool, Self::Error> {
        self.calls.push(Call::Mark(node));
        Ok(self.marked.contains(&node))
    }

    fn first_pending(&mut self) -> Result<Option<NodeId>, Self::Error> {
        self.calls.push(Call::Pending);
        Ok(Some(self.boundary))
    }

    fn install(&mut self, snapshot: SnapshotId, update: Update) -> Result<Install, Self::Error> {
        self.calls.push(Call::Install(snapshot, update));
        Ok(Install::Applied)
    }
}

// check: EPHMARK-ROOTS-1, EPHMARK-STRONG-1, EPHMARK-ACTIVATE-1, EPHMARK-EPOCH-1, EPHMARK-RETRY-1, EPHMARK-BUDGET-1
#[test]
fn boundary_identifiers_are_records_and_exclusive_bounds() -> Result<(), &'static str> {
    for byte in [0x00, 0xff] {
        check_boundary(NodeId([byte; 32]))?;
    }
    Ok(())
}

fn check_boundary(node: NodeId) -> Result<(), &'static str> {
    let row_id = EphemeronId(node.0);
    let snapshot = SnapshotId(node.0);
    let row = Ephemeron {
        id: row_id,
        owner: SOURCE,
        key: SOURCE,
        value: node,
    };
    let discovery = Edit::Discover(node);
    let cases = [
        (
            Cursor::Roots { after: None },
            Cursor::Roots { after: Some(node) },
            Call::Root(None),
            Some(Call::Root(Some(node))),
            discovery,
            Budget {
                record_operations: 8,
                logical_bytes: 421,
            },
            195,
        ),
        (
            Cursor::Edges {
                source: SOURCE,
                after: None,
            },
            Cursor::Edges {
                source: SOURCE,
                after: Some(node),
            },
            Call::Edge(SOURCE, None),
            Some(Call::Edge(SOURCE, Some(node))),
            discovery,
            Budget {
                record_operations: 8,
                logical_bytes: 453,
            },
            227,
        ),
        (
            Cursor::Ephemerons {
                guard: SOURCE,
                after: None,
            },
            Cursor::Ephemerons {
                guard: SOURCE,
                after: Some(row_id),
            },
            Call::Incident(SOURCE, None),
            Some(Call::Incident(SOURCE, Some(row_id))),
            discovery,
            Budget {
                record_operations: 8,
                logical_bytes: 549,
            },
            323,
        ),
        (
            Cursor::Select,
            Cursor::Edges {
                source: node,
                after: None,
            },
            Call::Pending,
            None,
            Edit::RemovePending(node),
            Budget {
                record_operations: 6,
                logical_bytes: 324,
            },
            0,
        ),
    ];
    for (cursor, advanced, seek, invalid_seek, edit, work, rejection_bytes) in cases {
        let mut store = Store {
            cursor,
            boundary: node,
            row,
            marked: [SOURCE; 2],
            calls: Vec::new(),
        };
        let step = mark_step(snapshot, &mut store, GRANT);
        let mut calls = vec![seek];
        if edit == discovery {
            calls.push(Call::Mark(node));
        }
        calls.push(Call::Install(
            snapshot,
            Update {
                cursor: advanced,
                edit,
            },
        ));
        if step.progress != Ok(Progress::More) || step.work != work || store.calls != calls {
            return Err("specgraph assertion");
        }

        if let Some(invalid_seek) = invalid_seek {
            // The instrument deliberately returns the bound itself as a faulty successor.
            let mut store = Store {
                cursor: advanced,
                boundary: node,
                row,
                marked: [SOURCE; 2],
                calls: Vec::new(),
            };
            let step = mark_step(snapshot, &mut store, GRANT);
            if step.progress != Err(MarkError::InvalidSuccessor)
                || step.work
                    != (Work {
                        record_operations: 3,
                        logical_bytes: rejection_bytes,
                    })
                || store.calls != [invalid_seek]
            {
                return Err("specgraph assertion");
            }
        }
    }
    let edge_start = Cursor::Edges {
        source: node,
        after: None,
    };
    let mut store = Store {
        cursor: edge_start,
        boundary: node,
        row,
        marked: [SOURCE, node],
        calls: Vec::new(),
    };
    let step = mark_step(snapshot, &mut store, GRANT);
    if step.progress != Ok(Progress::More)
        || step.work
            != (Work {
                record_operations: 6,
                logical_bytes: 389,
            })
        || store.calls
            != [
                Call::Edge(node, None),
                Call::Mark(node),
                Call::Install(
                    snapshot,
                    Update {
                        cursor: Cursor::Edges {
                            source: node,
                            after: Some(node),
                        },
                        edit: Edit::None,
                    },
                ),
            ]
    {
        return Err("specgraph assertion");
    }

    for (guard, owner, key, probes, bytes) in [
        (node, node, node, vec![Call::Mark(node)], 485),
        (
            node,
            node,
            SOURCE,
            vec![Call::Mark(SOURCE), Call::Mark(node)],
            517,
        ),
        (
            node,
            SOURCE,
            node,
            vec![Call::Mark(SOURCE), Call::Mark(node)],
            517,
        ),
        (
            SOURCE,
            node,
            SOURCE,
            vec![Call::Mark(node), Call::Mark(node)],
            517,
        ),
        (
            SOURCE,
            SOURCE,
            node,
            vec![Call::Mark(node), Call::Mark(node)],
            517,
        ),
    ] {
        let mut store = Store {
            cursor: Cursor::Ephemerons { guard, after: None },
            boundary: node,
            row: Ephemeron {
                id: row_id,
                owner,
                key,
                value: node,
            },
            marked: [SOURCE, node],
            calls: Vec::new(),
        };
        let step = mark_step(snapshot, &mut store, GRANT);
        let mut calls = vec![Call::Incident(guard, None)];
        calls.extend_from_slice(&probes);
        calls.push(Call::Install(
            snapshot,
            Update {
                cursor: Cursor::Ephemerons {
                    guard,
                    after: Some(row_id),
                },
                edit: Edit::None,
            },
        ));
        if step.progress != Ok(Progress::More)
            || step.work
                != (Work {
                    record_operations: 5 + probes.len() as u64,
                    logical_bytes: bytes,
                })
            || store.calls != calls
        {
            return Err("specgraph assertion");
        }
    }
    Ok(())
}
