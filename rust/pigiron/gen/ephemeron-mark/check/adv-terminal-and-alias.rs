#![forbid(unsafe_code)]

use pigiron_ephemeron_mark::{
    ADVANCING_BUDGET, Binding, Cursor, Edit, Ephemeron, EphemeronId, EphemeronStore, Install,
    MarkError, NodeId, Progress, SnapshotId, Update, Work, mark_step,
};

const BINDING: SnapshotId = SnapshotId([3; 32]);
const OWNER: NodeId = NodeId([1; 32]);
const KEY: NodeId = NodeId([2; 32]);
const ID: EphemeronId = EphemeronId([4; 32]);

struct Probe {
    cursor: Cursor,
    fail_key_probe: bool,
    marks_read: Vec<NodeId>,
    installed: Vec<(SnapshotId, Update)>,
}

impl Probe {
    fn new(cursor: Cursor) -> Self {
        Self {
            cursor,
            fail_key_probe: false,
            marks_read: Vec::new(),
            installed: Vec::new(),
        }
    }
}

impl EphemeronStore for Probe {
    type Error = &'static str;

    fn binding(&mut self) -> Result<Binding, Self::Error> {
        Ok(Binding {
            source: BINDING,
            scratch: BINDING,
        })
    }

    fn cursor(&mut self) -> Result<Option<Cursor>, Self::Error> {
        Ok(Some(self.cursor))
    }

    fn next_root(&mut self, _after: Option<NodeId>) -> Result<Option<NodeId>, Self::Error> {
        Err("unexpected root seek")
    }

    fn next_edge(
        &mut self,
        _source: NodeId,
        _after: Option<NodeId>,
    ) -> Result<Option<NodeId>, Self::Error> {
        Err("unexpected edge seek")
    }

    fn next_ephemeron(
        &mut self,
        guard: NodeId,
        after: Option<EphemeronId>,
    ) -> Result<Option<Ephemeron>, Self::Error> {
        if guard != OWNER || after.is_some() {
            return Err("unexpected incidence seek");
        }
        Ok(Some(Ephemeron {
            id: ID,
            owner: OWNER,
            key: KEY,
            value: OWNER,
        }))
    }

    fn is_marked(&mut self, node: NodeId) -> Result<bool, Self::Error> {
        self.marks_read.push(node);
        if node == KEY && self.fail_key_probe {
            return Err("key probe failed");
        }
        Ok(node == OWNER)
    }

    fn first_pending(&mut self) -> Result<Option<NodeId>, Self::Error> {
        Ok(None)
    }

    fn install(&mut self, expected: SnapshotId, update: Update) -> Result<Install, Self::Error> {
        self.installed.push((expected, update));
        self.cursor = update.cursor;
        Ok(Install::Applied)
    }
}

// check: EPHMARK-COMPLETE-1, EPHMARK-BUDGET-1
#[test]
fn empty_selection_installs_completion_without_index_edit() -> Result<(), &'static str> {
    let mut store = Probe::new(Cursor::Select);
    let step = mark_step(BINDING, &mut store, ADVANCING_BUDGET);
    let expected = Update {
        cursor: Cursor::Complete,
        edit: Edit::None,
    };
    (step.progress == Ok(Progress::Complete)
        && step.work
            == Work {
                record_operations: 5,
                logical_bytes: 292,
            }
        && store.installed == [(BINDING, expected)])
    .then_some(())
    .ok_or("specgraph assertion")
}

// check: EPHMARK-ACTIVATE-1, EPHMARK-RETRY-1, EPHMARK-BUDGET-1
#[test]
fn selected_guard_as_value_does_not_shortcut_other_guard() -> Result<(), &'static str> {
    let cursor = Cursor::Ephemerons {
        guard: OWNER,
        after: None,
    };
    let mut store = Probe::new(cursor);
    store.fail_key_probe = true;
    let failed = mark_step(BINDING, &mut store, ADVANCING_BUDGET);
    if failed.progress != Err(MarkError::Source("key probe failed"))
        || failed.work
            != (Work {
                record_operations: 4,
                logical_bytes: 355,
            })
        || store.marks_read != [KEY]
        || !store.installed.is_empty()
        || store.cursor != cursor
    {
        return Err("specgraph assertion");
    }

    let mut remounted = Probe::new(store.cursor);
    let retried = mark_step(BINDING, &mut remounted, ADVANCING_BUDGET);
    let expected = Update {
        cursor: Cursor::Ephemerons {
            guard: OWNER,
            after: Some(ID),
        },
        edit: Edit::None,
    };
    (retried.progress == Ok(Progress::More)
        && retried.work
            == Work {
                record_operations: 6,
                logical_bytes: 485,
            }
        && remounted.marks_read == [KEY]
        && remounted.installed == [(BINDING, expected)])
    .then_some(())
    .ok_or("specgraph assertion")
}
