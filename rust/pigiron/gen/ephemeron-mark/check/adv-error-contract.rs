#![forbid(unsafe_code)]

use pigiron_ephemeron_mark::{
    ADVANCING_BUDGET, Binding, Cursor, Ephemeron, EphemeronId, EphemeronStore, Install, MarkError,
    NodeId, SnapshotId, Update, Work, mark_step,
};

struct BorrowedError<'a>(&'a str);

struct FailingBinding<E>(Option<E>);

impl<E> EphemeronStore for FailingBinding<E> {
    type Error = E;

    fn binding(&mut self) -> Result<Binding, Self::Error> {
        Err(self.0.take().expect("binding attempted only once"))
    }

    fn cursor(&mut self) -> Result<Option<Cursor>, Self::Error> {
        unreachable!()
    }

    fn next_root(&mut self, _: Option<NodeId>) -> Result<Option<NodeId>, Self::Error> {
        unreachable!()
    }

    fn next_edge(&mut self, _: NodeId, _: Option<NodeId>) -> Result<Option<NodeId>, Self::Error> {
        unreachable!()
    }

    fn next_ephemeron(
        &mut self,
        _: NodeId,
        _: Option<EphemeronId>,
    ) -> Result<Option<Ephemeron>, Self::Error> {
        unreachable!()
    }

    fn is_marked(&mut self, _: NodeId) -> Result<bool, Self::Error> {
        unreachable!()
    }

    fn first_pending(&mut self) -> Result<Option<NodeId>, Self::Error> {
        unreachable!()
    }

    fn install(&mut self, _: SnapshotId, _: Update) -> Result<Install, Self::Error> {
        unreachable!()
    }
}

// check: EPHMARK-RETRY-1, EPHMARK-BUDGET-1
#[test]
fn source_error_can_borrow_and_need_not_implement_debug() -> Result<(), &'static str> {
    let diagnostic = "binding interrupted".to_owned();
    let mut store = FailingBinding(Some(BorrowedError(&diagnostic)));
    let step = mark_step(SnapshotId([7; 32]), &mut store, ADVANCING_BUDGET);
    if !matches!(step.progress, Err(MarkError::Source(BorrowedError(source))) if std::ptr::eq(source, diagnostic.as_str()))
        || step.work
            != (Work {
                record_operations: 1,
                logical_bytes: 64,
            })
    {
        return Err("specgraph assertion");
    }
    Ok(())
}

struct OwnedError(String);

// check: EPHMARK-RETRY-1, EPHMARK-BUDGET-1
#[test]
fn source_error_preserves_the_original_non_clone_value() -> Result<(), &'static str> {
    let diagnostic = "another binding interruption".to_owned();
    let address = diagnostic.as_ptr();
    let mut store = FailingBinding(Some(OwnedError(diagnostic)));
    let step = mark_step(SnapshotId([7; 32]), &mut store, ADVANCING_BUDGET);
    if !matches!(step.progress, Err(MarkError::Source(OwnedError(source))) if source.as_ptr() == address && source == "another binding interruption")
        || step.work
            != (Work {
                record_operations: 1,
                logical_bytes: 64,
            })
    {
        return Err("specgraph assertion");
    }
    Ok(())
}
