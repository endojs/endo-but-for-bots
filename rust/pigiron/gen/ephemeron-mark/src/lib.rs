#![forbid(unsafe_code)]

pub use pigiron_strong_mark::{Binding, Budget, Edit, Install, NodeId, Progress, SnapshotId, Work};

// req: EPHMARK-BUDGET-1
pub const ADVANCING_BUDGET: Budget = Budget {
    record_operations: 9,
    logical_bytes: 581,
};

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct EphemeronId(pub [u8; 32]);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Ephemeron {
    pub id: EphemeronId,
    pub owner: NodeId,
    pub key: NodeId,
    pub value: NodeId,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Cursor {
    Roots {
        after: Option<NodeId>,
    },
    Select,
    Edges {
        source: NodeId,
        after: Option<NodeId>,
    },
    Ephemerons {
        guard: NodeId,
        after: Option<EphemeronId>,
    },
    Complete,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Update {
    pub cursor: Cursor,
    pub edit: Edit,
}

pub trait EphemeronStore {
    type Error;

    fn binding(&mut self) -> Result<Binding, Self::Error>;
    fn cursor(&mut self) -> Result<Option<Cursor>, Self::Error>;
    fn next_root(&mut self, after: Option<NodeId>) -> Result<Option<NodeId>, Self::Error>;
    fn next_edge(
        &mut self,
        source: NodeId,
        after: Option<NodeId>,
    ) -> Result<Option<NodeId>, Self::Error>;
    fn next_ephemeron(
        &mut self,
        guard: NodeId,
        after: Option<EphemeronId>,
    ) -> Result<Option<Ephemeron>, Self::Error>;
    fn is_marked(&mut self, node: NodeId) -> Result<bool, Self::Error>;
    fn first_pending(&mut self) -> Result<Option<NodeId>, Self::Error>;
    fn install(&mut self, expected: SnapshotId, update: Update) -> Result<Install, Self::Error>;
}

#[derive(Debug, Eq, PartialEq)]
pub enum MarkError<E> {
    Stale,
    Source(E),
    InvalidSuccessor,
    InvalidIncidence,
}

#[derive(Debug, Eq, PartialEq)]
pub struct Step<E> {
    pub progress: Result<Progress, MarkError<E>>,
    pub work: Work,
}

pub fn mark_step<S: EphemeronStore>(
    expected: SnapshotId,
    store: &mut S,
    budget: Budget,
) -> Step<S::Error> {
    let mut work = Work::default();
    // req: EPHMARK-BUDGET-1
    let progress = if budget.record_operations < ADVANCING_BUDGET.record_operations
        || budget.logical_bytes < ADVANCING_BUDGET.logical_bytes
    {
        Ok(Progress::Deferred)
    } else {
        advance(expected, store, &mut work)
    };
    Step { progress, work }
}

// req: EPHMARK-BUDGET-1, EPHMARK-RETRY-1
fn attempt<T, E>(
    work: &mut Work,
    operations: u64,
    bytes: u64,
    action: impl FnOnce() -> Result<T, E>,
) -> Result<T, MarkError<E>> {
    work.record_operations += operations;
    work.logical_bytes += bytes;
    action().map_err(MarkError::Source)
}

// req: EPHMARK-RETRY-1
fn check_successor<T: Ord, E>(after: Option<T>, id: T) -> Result<(), MarkError<E>> {
    if after.is_some_and(|bound| id <= bound) {
        return Err(MarkError::InvalidSuccessor);
    }
    Ok(())
}

// req: EPHMARK-ROOTS-1, EPHMARK-STRONG-1, EPHMARK-ACTIVATE-1
fn discover_if_unmarked<S: EphemeronStore>(
    store: &mut S,
    work: &mut Work,
    node: NodeId,
) -> Result<Edit, MarkError<S::Error>> {
    Ok(if attempt(work, 1, 32, || store.is_marked(node))? {
        Edit::None
    } else {
        Edit::Discover(node)
    })
}

fn advance<S: EphemeronStore>(
    expected: SnapshotId,
    store: &mut S,
    work: &mut Work,
) -> Result<Progress, MarkError<S::Error>> {
    // req: EPHMARK-EPOCH-1
    let binding = attempt(work, 1, 64, || store.binding())?;
    if binding.source != expected || binding.scratch != expected {
        return Err(MarkError::Stale);
    }

    // req: EPHMARK-ROOTS-1, EPHMARK-RETRY-1
    let cursor = attempt(work, 1, 66, || store.cursor())?.unwrap_or(Cursor::Roots { after: None });
    let (cursor, edit) = match cursor {
        // req: EPHMARK-ROOTS-1
        Cursor::Roots { after } => match attempt(work, 1, 65, || store.next_root(after))? {
            Some(root) => {
                check_successor(after, root)?;
                (
                    Cursor::Roots { after: Some(root) },
                    discover_if_unmarked(store, work, root)?,
                )
            }
            None => (Cursor::Select, Edit::None),
        },
        // req: EPHMARK-STRONG-1, EPHMARK-COMPLETE-1
        Cursor::Select => match attempt(work, 1, 32, || store.first_pending())? {
            Some(source) => (
                Cursor::Edges {
                    source,
                    after: None,
                },
                Edit::RemovePending(source),
            ),
            None => (Cursor::Complete, Edit::None),
        },
        // req: EPHMARK-STRONG-1
        Cursor::Edges { source, after } => {
            match attempt(work, 1, 97, || store.next_edge(source, after))? {
                Some(target) => {
                    check_successor(after, target)?;
                    (
                        Cursor::Edges {
                            source,
                            after: Some(target),
                        },
                        discover_if_unmarked(store, work, target)?,
                    )
                }
                None => (
                    Cursor::Ephemerons {
                        guard: source,
                        after: None,
                    },
                    Edit::None,
                ),
            }
        }
        // req: EPHMARK-ACTIVATE-1
        Cursor::Ephemerons { guard, after } => {
            match attempt(work, 1, 193, || store.next_ephemeron(guard, after))? {
                Some(row) => {
                    // req: EPHMARK-RETRY-1
                    check_successor(after, row.id)?;
                    let other = if row.owner == guard {
                        row.key
                    } else if row.key == guard {
                        row.owner
                    } else {
                        return Err(MarkError::InvalidIncidence);
                    };
                    // req: EPHMARK-ACTIVATE-1, EPHMARK-COMPLETE-1
                    let edit = if other == guard || attempt(work, 1, 32, || store.is_marked(other))?
                    {
                        discover_if_unmarked(store, work, row.value)?
                    } else {
                        Edit::None
                    };
                    (
                        Cursor::Ephemerons {
                            guard,
                            after: Some(row.id),
                        },
                        edit,
                    )
                }
                None => (Cursor::Select, Edit::None),
            }
        }
        // req: EPHMARK-COMPLETE-1
        Cursor::Complete => return Ok(Progress::Complete),
    };

    // req: EPHMARK-BUDGET-1
    let (operations, bytes) = match edit {
        Edit::None => (2, 130),
        Edit::Discover(_) => (4, 194),
        Edit::RemovePending(_) => (3, 162),
    };
    // req: EPHMARK-EPOCH-1, EPHMARK-RETRY-1
    match attempt(work, operations, bytes, || {
        store.install(expected, Update { cursor, edit })
    })? {
        Install::Stale => Err(MarkError::Stale),
        // req: EPHMARK-COMPLETE-1
        Install::Applied if cursor == Cursor::Complete => Ok(Progress::Complete),
        Install::Applied => Ok(Progress::More),
    }
}
