#![forbid(unsafe_code)]

use pigiron_ephemeron_mark::{
    ADVANCING_BUDGET, Binding, Budget, Cursor, Edit, Ephemeron, EphemeronId, EphemeronStore,
    Install, MarkError, NodeId, Progress, SnapshotId, Update, Work, mark_step,
};

const SNAPSHOT: SnapshotId = SnapshotId([7; 32]);
const FOREIGN: SnapshotId = SnapshotId([8; 32]);
const GUARD: NodeId = NodeId([1; 32]);
const OTHER: NodeId = NodeId([2; 32]);
const VALUE: NodeId = NodeId([3; 32]);
const BOUND: EphemeronId = EphemeronId([4; 32]);
const NEXT: EphemeronId = EphemeronId([5; 32]);

#[derive(Debug, Eq, PartialEq)]
enum Call {
    Binding,
    Cursor,
    Root(Option<NodeId>),
    Row(NodeId, Option<EphemeronId>),
    Mark(NodeId),
    Pending,
    Install(SnapshotId, Update),
}

struct Store {
    binding: SnapshotId,
    cursor: Cursor,
    root: Option<NodeId>,
    row: Option<Ephemeron>,
    calls: Vec<Call>,
}

impl Store {
    fn new(cursor: Cursor) -> Self {
        Self {
            binding: SNAPSHOT,
            cursor,
            root: None,
            row: None,
            calls: Vec::new(),
        }
    }
}

impl EphemeronStore for Store {
    type Error = ();

    fn binding(&mut self) -> Result<Binding, Self::Error> {
        self.calls.push(Call::Binding);
        Ok(Binding {
            source: self.binding,
            scratch: self.binding,
        })
    }

    fn cursor(&mut self) -> Result<Option<Cursor>, Self::Error> {
        self.calls.push(Call::Cursor);
        Ok(Some(self.cursor))
    }

    fn next_root(&mut self, after: Option<NodeId>) -> Result<Option<NodeId>, Self::Error> {
        self.calls.push(Call::Root(after));
        Ok(self.root)
    }

    fn next_edge(
        &mut self,
        _source: NodeId,
        _after: Option<NodeId>,
    ) -> Result<Option<NodeId>, Self::Error> {
        Ok(None)
    }

    fn next_ephemeron(
        &mut self,
        guard: NodeId,
        after: Option<EphemeronId>,
    ) -> Result<Option<Ephemeron>, Self::Error> {
        self.calls.push(Call::Row(guard, after));
        Ok(self.row)
    }

    fn is_marked(&mut self, node: NodeId) -> Result<bool, Self::Error> {
        self.calls.push(Call::Mark(node));
        Ok(node != VALUE)
    }

    fn first_pending(&mut self) -> Result<Option<NodeId>, Self::Error> {
        self.calls.push(Call::Pending);
        Ok(None)
    }

    fn install(&mut self, expected: SnapshotId, update: Update) -> Result<Install, Self::Error> {
        self.calls.push(Call::Install(expected, update));
        Ok(Install::Applied)
    }
}

fn verify(satisfied: bool) -> Result<(), &'static str> {
    if satisfied {
        Ok(())
    } else {
        Err("specgraph assertion")
    }
}

fn continued_row(guard: NodeId) -> Cursor {
    Cursor::Ephemerons {
        guard,
        after: Some(BOUND),
    }
}

fn advance_row(edit: Edit) -> Call {
    Call::Install(
        SNAPSHOT,
        Update {
            cursor: Cursor::Ephemerons {
                guard: GUARD,
                after: Some(NEXT),
            },
            edit,
        },
    )
}

// check: EPHMARK-BUDGET-1, EPHMARK-COMPLETE-1
#[test]
fn either_sufficient_grant_can_independently_exceed_its_minimum() -> Result<(), &'static str> {
    for budget in [
        Budget {
            record_operations: 10,
            logical_bytes: 581,
        },
        Budget {
            record_operations: 9,
            logical_bytes: 582,
        },
    ] {
        let mut store = Store::new(Cursor::Complete);
        let step = mark_step(SNAPSHOT, &mut store, budget);
        verify(
            step.progress == Ok(Progress::Complete)
                && step.work
                    == Work {
                        record_operations: 2,
                        logical_bytes: 130,
                    }
                && store.calls == [Call::Binding, Call::Cursor],
        )?;
    }
    Ok(())
}

// check: EPHMARK-EPOCH-1, EPHMARK-BUDGET-1
#[test]
fn matching_foreign_bindings_still_refuse_the_call() -> Result<(), &'static str> {
    let mut store = Store::new(Cursor::Complete);
    store.binding = FOREIGN;
    let step = mark_step(SNAPSHOT, &mut store, ADVANCING_BUDGET);
    verify(
        step.progress == Err(MarkError::Stale)
            && step.work
                == Work {
                    record_operations: 1,
                    logical_bytes: 64,
                }
            && store.calls == [Call::Binding],
    )
}

// check: EPHMARK-ACTIVATE-1, EPHMARK-BUDGET-1
#[test]
fn resumed_incidence_probes_exact_roles_with_aliases() -> Result<(), &'static str> {
    for (row, probes, edit, work) in [
        (
            Ephemeron {
                id: NEXT,
                owner: GUARD,
                key: OTHER,
                value: OTHER,
            },
            vec![Call::Mark(OTHER), Call::Mark(OTHER)],
            Edit::None,
            Work {
                record_operations: 7,
                logical_bytes: 517,
            },
        ),
        (
            Ephemeron {
                id: NEXT,
                owner: GUARD,
                key: GUARD,
                value: VALUE,
            },
            vec![Call::Mark(VALUE)],
            Edit::Discover(VALUE),
            Work {
                record_operations: 8,
                logical_bytes: 549,
            },
        ),
        (
            Ephemeron {
                id: NEXT,
                owner: GUARD,
                key: OTHER,
                value: GUARD,
            },
            vec![Call::Mark(OTHER), Call::Mark(GUARD)],
            Edit::None,
            Work {
                record_operations: 7,
                logical_bytes: 517,
            },
        ),
    ] {
        let mut store = Store::new(continued_row(GUARD));
        store.row = Some(row);
        let mut expected = vec![Call::Binding, Call::Cursor, Call::Row(GUARD, Some(BOUND))];
        expected.extend(probes);
        expected.push(advance_row(edit));
        let step = mark_step(SNAPSHOT, &mut store, ADVANCING_BUDGET);
        verify(
            step.progress == Ok(Progress::More) && step.work == work && store.calls == expected,
        )?;
    }
    Ok(())
}

// check: EPHMARK-ROOTS-1, EPHMARK-RETRY-1
#[test]
fn root_successor_order_includes_bytes_before_the_low_byte() -> Result<(), &'static str> {
    let mut bytes = GUARD.0;
    bytes[0] = 2;
    let root = NodeId(bytes);
    let mut store = Store::new(Cursor::Roots { after: Some(GUARD) });
    store.root = Some(root);
    let step = mark_step(SNAPSHOT, &mut store, ADVANCING_BUDGET);
    verify(
        step.progress == Ok(Progress::More)
            && store.calls
                == [
                    Call::Binding,
                    Call::Cursor,
                    Call::Root(Some(GUARD)),
                    Call::Mark(root),
                    Call::Install(
                        SNAPSHOT,
                        Update {
                            cursor: Cursor::Roots { after: Some(root) },
                            edit: Edit::None,
                        },
                    ),
                ],
    )
}

// check: EPHMARK-ACTIVATE-1, EPHMARK-RETRY-1, EPHMARK-BUDGET-1
#[test]
fn incident_successor_uses_unsigned_lexicographic_order() -> Result<(), &'static str> {
    let mut lower = [0; 32];
    lower[0] = 0x7f;
    lower[31] = 0xff;
    let mut higher = [0; 32];
    higher[0] = 0x80;
    let lower = EphemeronId(lower);
    let higher = EphemeronId(higher);

    for (bound, candidate, valid) in [(lower, higher, true), (higher, lower, false)] {
        let mut store = Store::new(Cursor::Ephemerons {
            guard: GUARD,
            after: Some(bound),
        });
        store.row = Some(Ephemeron {
            id: candidate,
            owner: GUARD,
            key: GUARD,
            value: VALUE,
        });
        let step = mark_step(SNAPSHOT, &mut store, ADVANCING_BUDGET);
        let mut calls = vec![Call::Binding, Call::Cursor, Call::Row(GUARD, Some(bound))];
        let (progress, work) = if valid {
            calls.push(Call::Mark(VALUE));
            calls.push(Call::Install(
                SNAPSHOT,
                Update {
                    cursor: Cursor::Ephemerons {
                        guard: GUARD,
                        after: Some(candidate),
                    },
                    edit: Edit::Discover(VALUE),
                },
            ));
            (
                Ok(Progress::More),
                Work {
                    record_operations: 8,
                    logical_bytes: 549,
                },
            )
        } else {
            (
                Err(MarkError::InvalidSuccessor),
                Work {
                    record_operations: 3,
                    logical_bytes: 323,
                },
            )
        };
        verify(step.progress == progress && step.work == work && store.calls == calls)?;
    }
    verify(lower < higher && lower.cmp(&higher).is_lt())
}
