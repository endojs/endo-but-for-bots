#![forbid(unsafe_code)]

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SnapshotId(pub [u8; 32]);

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct NodeId(pub [u8; 32]);

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Budget {
    pub record_operations: u64,
    pub logical_bytes: u64,
}

pub type Work = Budget;

// req: MARK-BUDGET-1
pub const ADVANCING_BUDGET: Budget = Budget {
    record_operations: 8,
    logical_bytes: 453,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Binding {
    pub source: SnapshotId,
    pub scratch: SnapshotId,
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
    Complete,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Edit {
    None,
    Discover(NodeId),
    RemovePending(NodeId),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Update {
    pub cursor: Cursor,
    pub edit: Edit,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Install {
    Applied,
    Stale,
}

pub trait MarkStore {
    type Error;

    fn binding(&mut self) -> Result<Binding, Self::Error>;
    fn cursor(&mut self) -> Result<Option<Cursor>, Self::Error>;
    fn next_root(&mut self, after: Option<NodeId>) -> Result<Option<NodeId>, Self::Error>;
    fn next_edge(
        &mut self,
        source: NodeId,
        after: Option<NodeId>,
    ) -> Result<Option<NodeId>, Self::Error>;
    fn is_marked(&mut self, node: NodeId) -> Result<bool, Self::Error>;
    fn first_pending(&mut self) -> Result<Option<NodeId>, Self::Error>;
    fn install(&mut self, expected: SnapshotId, update: Update) -> Result<Install, Self::Error>;
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Progress {
    Deferred,
    More,
    Complete,
}

#[derive(Debug, Eq, PartialEq)]
pub enum MarkError<E> {
    Stale,
    Source(E),
    InvalidSuccessor,
}

#[derive(Debug, Eq, PartialEq)]
pub struct Step<E> {
    pub progress: Result<Progress, MarkError<E>>,
    pub work: Work,
}

// req: MARK-BUDGET-1
pub fn mark_step<S: MarkStore>(
    expected: SnapshotId,
    store: &mut S,
    budget: Budget,
) -> Step<S::Error> {
    let mut work = Work::default();
    let progress = if budget.record_operations < ADVANCING_BUDGET.record_operations
        || budget.logical_bytes < ADVANCING_BUDGET.logical_bytes
    {
        Ok(Progress::Deferred)
    } else {
        transition(expected, store, &mut work)
    };
    Step { progress, work }
}

// req: MARK-BUDGET-1
fn charge(work: &mut Work, operations: u64, bytes: u64) {
    work.record_operations += operations;
    work.logical_bytes += bytes;
}

// req: MARK-EPOCH-1, MARK-ROOTS-1, MARK-EDGES-1, MARK-COMPLETE-1, MARK-RETRY-1, MARK-BUDGET-1
fn transition<S: MarkStore>(
    expected: SnapshotId,
    store: &mut S,
    work: &mut Work,
) -> Result<Progress, MarkError<S::Error>> {
    charge(work, 1, 64);
    let binding = store.binding().map_err(MarkError::Source)?;
    if binding.source != expected || binding.scratch != expected {
        return Err(MarkError::Stale);
    }
    charge(work, 1, 66);
    let cursor = store
        .cursor()
        .map_err(MarkError::Source)?
        .unwrap_or(Cursor::Roots { after: None });
    let (cursor, edit) = match cursor {
        Cursor::Roots { after } => {
            charge(work, 1, 65);
            match store.next_root(after).map_err(MarkError::Source)? {
                Some(root) => (
                    Cursor::Roots { after: Some(root) },
                    visit(store, work, after, root)?,
                ),
                None => (Cursor::Select, Edit::None),
            }
        }
        Cursor::Select => {
            charge(work, 1, 32);
            match store.first_pending().map_err(MarkError::Source)? {
                Some(source) => (
                    Cursor::Edges {
                        source,
                        after: None,
                    },
                    Edit::RemovePending(source),
                ),
                None => (Cursor::Complete, Edit::None),
            }
        }
        Cursor::Edges { source, after } => {
            charge(work, 1, 97);
            match store.next_edge(source, after).map_err(MarkError::Source)? {
                Some(target) => (
                    Cursor::Edges {
                        source,
                        after: Some(target),
                    },
                    visit(store, work, after, target)?,
                ),
                None => (Cursor::Select, Edit::None),
            }
        }
        Cursor::Complete => return Ok(Progress::Complete),
    };
    charge(work, 2, 130);
    match edit {
        Edit::None => {}
        Edit::Discover(_) => charge(work, 2, 64),
        Edit::RemovePending(_) => charge(work, 1, 32),
    }
    match store
        .install(expected, Update { cursor, edit })
        .map_err(MarkError::Source)?
    {
        Install::Stale => Err(MarkError::Stale),
        Install::Applied if cursor == Cursor::Complete => Ok(Progress::Complete),
        Install::Applied => Ok(Progress::More),
    }
}

// req: MARK-ROOTS-1, MARK-EDGES-1, MARK-RETRY-1, MARK-BUDGET-1
fn visit<S: MarkStore>(
    store: &mut S,
    work: &mut Work,
    after: Option<NodeId>,
    node: NodeId,
) -> Result<Edit, MarkError<S::Error>> {
    if after.is_some_and(|after| node <= after) {
        return Err(MarkError::InvalidSuccessor);
    }
    charge(work, 1, 32);
    if store.is_marked(node).map_err(MarkError::Source)? {
        Ok(Edit::None)
    } else {
        Ok(Edit::Discover(node))
    }
}
