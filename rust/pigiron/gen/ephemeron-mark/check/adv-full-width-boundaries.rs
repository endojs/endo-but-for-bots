#![forbid(unsafe_code)]

use pigiron_ephemeron_mark::{
    ADVANCING_BUDGET, Binding, Budget, Cursor, Edit, Ephemeron, EphemeronId, EphemeronStore,
    Install, MarkError, NodeId, Progress, SnapshotId, Update, Work, mark_step,
};

const SNAPSHOT: SnapshotId = SnapshotId([7; 32]);
const GUARD: NodeId = NodeId([1; 32]);

#[derive(Debug, Eq, PartialEq)]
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

struct Store {
    binding: Binding,
    cursor: Cursor,
    candidate: [u8; 32],
    calls: Vec<Call>,
}

impl Store {
    fn new(cursor: Cursor, candidate: [u8; 32]) -> Self {
        Self {
            binding: Binding {
                source: SNAPSHOT,
                scratch: SNAPSHOT,
            },
            cursor,
            candidate,
            calls: Vec::new(),
        }
    }
}

impl EphemeronStore for Store {
    type Error = ();

    fn binding(&mut self) -> Result<Binding, ()> {
        self.calls.push(Call::Binding);
        Ok(self.binding)
    }

    fn cursor(&mut self) -> Result<Option<Cursor>, ()> {
        self.calls.push(Call::Cursor);
        Ok(Some(self.cursor))
    }

    fn next_root(&mut self, after: Option<NodeId>) -> Result<Option<NodeId>, ()> {
        self.calls.push(Call::Root(after));
        Ok(Some(NodeId(self.candidate)))
    }

    fn next_edge(&mut self, source: NodeId, after: Option<NodeId>) -> Result<Option<NodeId>, ()> {
        self.calls.push(Call::Edge(source, after));
        Ok(Some(NodeId(self.candidate)))
    }

    fn next_ephemeron(
        &mut self,
        guard: NodeId,
        after: Option<EphemeronId>,
    ) -> Result<Option<Ephemeron>, ()> {
        self.calls.push(Call::Row(guard, after));
        Ok(Some(Ephemeron {
            id: EphemeronId(self.candidate),
            owner: GUARD,
            key: GUARD,
            value: GUARD,
        }))
    }

    fn is_marked(&mut self, node: NodeId) -> Result<bool, ()> {
        self.calls.push(Call::Mark(node));
        Ok(true)
    }

    fn first_pending(&mut self) -> Result<Option<NodeId>, ()> {
        self.calls.push(Call::Pending);
        Ok(None)
    }

    fn install(&mut self, expected: SnapshotId, update: Update) -> Result<Install, ()> {
        self.calls.push(Call::Install(expected, update));
        Ok(Install::Applied)
    }
}

fn verify(satisfied: bool) -> Result<(), &'static str> {
    satisfied.then_some(()).ok_or("specgraph assertion")
}

// check: EPHMARK-ROOTS-1, EPHMARK-STRONG-1, EPHMARK-ACTIVATE-1, EPHMARK-RETRY-1, EPHMARK-BUDGET-1
#[test]
fn successor_order_compares_every_unsigned_octet() -> Result<(), &'static str> {
    for position in 0..32 {
        let mut lower = [0; 32];
        let mut higher = [0; 32];
        lower[position] = 0x7f;
        higher[position] = 0x80;
        // The first differing byte wins even when later bytes compare oppositely.
        for byte in &mut lower[position + 1..] {
            *byte = 0xff;
        }

        // Also compare IDs that differ at one byte only, detecting truncated keys.
        let mut single_difference = higher;
        single_difference[position] = 0x7f;
        for (lower, higher) in [(lower, higher), (single_difference, higher)] {
            let low_id = EphemeronId(lower);
            let high_id = EphemeronId(higher);
            verify(low_id < high_id && low_id.cmp(&high_id).is_lt())?;

            for (bound, candidate, valid) in [(lower, higher, true), (higher, lower, false)] {
                let after = Some(NodeId(bound));
                let root = Cursor::Roots { after };
                let edges = Cursor::Edges {
                    source: GUARD,
                    after,
                };
                let row_after = Some(EphemeronId(bound));
                let rows = Cursor::Ephemerons {
                    guard: GUARD,
                    after: row_after,
                };
                let node = NodeId(candidate);
                let next = Some(node);
                for (cursor, seek, mark, advanced, seek_bytes) in [
                    (
                        root,
                        Call::Root(after),
                        node,
                        Cursor::Roots { after: next },
                        65,
                    ),
                    (
                        edges,
                        Call::Edge(GUARD, after),
                        node,
                        Cursor::Edges {
                            source: GUARD,
                            after: next,
                        },
                        97,
                    ),
                    (
                        rows,
                        Call::Row(GUARD, row_after),
                        GUARD,
                        Cursor::Ephemerons {
                            guard: GUARD,
                            after: Some(EphemeronId(candidate)),
                        },
                        193,
                    ),
                ] {
                    let mut store = Store::new(cursor, candidate);
                    let step = mark_step(SNAPSHOT, &mut store, ADVANCING_BUDGET);
                    let mut calls = vec![Call::Binding, Call::Cursor, seek];
                    let (progress, work) = if valid {
                        calls.push(Call::Mark(mark));
                        calls.push(Call::Install(
                            SNAPSHOT,
                            Update {
                                cursor: advanced,
                                edit: Edit::None,
                            },
                        ));
                        (
                            Ok(Progress::More),
                            Work {
                                record_operations: 6,
                                logical_bytes: 292 + seek_bytes,
                            },
                        )
                    } else {
                        (
                            Err(MarkError::InvalidSuccessor),
                            Work {
                                record_operations: 3,
                                logical_bytes: 130 + seek_bytes,
                            },
                        )
                    };
                    verify(step.progress == progress && step.work == work && store.calls == calls)?;
                }
            }
        }
    }
    Ok(())
}

// check: EPHMARK-BUDGET-1, EPHMARK-COMPLETE-1, EPHMARK-EPOCH-1
#[test]
fn large_grants_are_compared_at_their_declared_width() -> Result<(), &'static str> {
    for large in [1 << 16, 1 << 32, u64::MAX] {
        for budget in [
            Budget {
                record_operations: large,
                ..ADVANCING_BUDGET
            },
            Budget {
                logical_bytes: large,
                ..ADVANCING_BUDGET
            },
        ] {
            let mut store = Store::new(Cursor::Complete, [0; 32]);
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
    }
    Ok(())
}

// check: EPHMARK-EPOCH-1, EPHMARK-BUDGET-1
#[test]
fn each_binding_compares_all_snapshot_octets() -> Result<(), &'static str> {
    for octet in 0..32 {
        let mut foreign = SNAPSHOT.0;
        foreign[octet] ^= 0xff;
        let foreign = SnapshotId(foreign);
        for binding in [
            Binding {
                source: foreign,
                scratch: SNAPSHOT,
            },
            Binding {
                source: SNAPSHOT,
                scratch: foreign,
            },
        ] {
            let mut store = Store::new(Cursor::Complete, [0; 32]);
            store.binding = binding;
            let step = mark_step(SNAPSHOT, &mut store, ADVANCING_BUDGET);
            verify(
                step.progress == Err(MarkError::Stale)
                    && step.work
                        == Work {
                            record_operations: 1,
                            logical_bytes: 64,
                        }
                    && store.calls == [Call::Binding],
            )?;
        }
    }
    Ok(())
}

// check: EPHMARK-EPOCH-1, EPHMARK-BUDGET-1
#[test]
fn boundary_bindings_are_never_wildcards() -> Result<(), &'static str> {
    let identities = [SnapshotId([0; 32]), SNAPSHOT, SnapshotId([u8::MAX; 32])];
    for expected in identities {
        for source in identities {
            for scratch in identities {
                let mut store = Store::new(Cursor::Complete, [0; 32]);
                store.binding = Binding { source, scratch };
                let step = mark_step(expected, &mut store, ADVANCING_BUDGET);
                if source == expected && scratch == expected {
                    verify(
                        step.progress == Ok(Progress::Complete)
                            && step.work
                                == Work {
                                    record_operations: 2,
                                    logical_bytes: 130,
                                }
                            && store.calls == [Call::Binding, Call::Cursor],
                    )?;
                } else {
                    verify(
                        step.progress == Err(MarkError::Stale)
                            && step.work
                                == Work {
                                    record_operations: 1,
                                    logical_bytes: 64,
                                }
                            && store.calls == [Call::Binding],
                    )?;
                }
            }
        }
    }
    Ok(())
}
