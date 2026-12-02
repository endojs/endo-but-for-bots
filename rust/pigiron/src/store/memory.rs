//! In-memory checkpoint adapter for native and WebAssembly embeddings.
//!
//! Cloning a handle shares the committed lineage without copying records.
//! Keeping a handle and dropping open groups models reopening after a crash;
//! this adapter derives durability from the lifetime of its in-memory image.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use super::{
    add_frontier, problem, Change, Checkpoint, Head, NextHead, OutboundRecord, Output, PointKey,
    Publication, Reconciliation, Store, StoreError, StoreErrorKind, StoreGroup, FORMAT,
};

type Delta = BTreeMap<PointKey, Option<Vec<u8>>>;

/// The next operation at the selected fault boundary consumes this fault.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MemoryFault {
    StageWrite,
    Contention,
    BeforePublication,
    LostAcknowledgement,
    PendingPublication,
    SnapshotRead,
}

#[derive(Clone, Default)]
pub struct MemoryStore {
    image: Rc<RefCell<Image>>,
}

#[derive(Default)]
struct Image {
    head: Option<Head>,
    records: BTreeMap<PointKey, Vec<u8>>,
    batches: BTreeMap<String, Vec<OutboundRecord>>,
    revisions: BTreeSet<String>,
    writer: bool,
    fault: Option<MemoryFault>,
    pending: Option<Prepared>,
}

struct Prepared {
    head: Head,
    records: Delta,
    outputs: Vec<Output>,
    retire: Vec<String>,
}

pub struct MemoryGroup<'a> {
    store: &'a MemoryStore,
    expected: Option<Head>,
    sealed: Delta,
    delivery: Option<Delivery>,
    outputs: Vec<Output>,
    completed: u64,
    live: bool,
}

struct Delivery {
    records: Delta,
    first_output: usize,
}

impl MemoryStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn inject_fault(&self, fault: MemoryFault) {
        self.image.borrow_mut().fault = Some(fault);
    }

    /// Settle a simulated timeout by either publishing or dropping its prepared writes.
    /// Returns whether an attempt was pending.
    pub fn settle_pending(&self, publish: bool) -> bool {
        let mut image = self.image.borrow_mut();
        let Some(prepared) = image.pending.take() else {
            return false;
        };
        if publish {
            image.publish(prepared);
        }
        image.writer = false;
        true
    }

    fn fail_stage_write(&self) -> Result<(), StoreError> {
        if self.image.borrow_mut().take_fault(MemoryFault::StageWrite) {
            return Err(problem(StoreErrorKind::Storage, "injected staging failure"));
        }
        Ok(())
    }

    fn in_snapshot<T>(
        &self,
        snapshot: &Head,
        read: impl FnOnce(&Image) -> T,
    ) -> Result<T, StoreError> {
        let image = self.image.borrow();
        if image.head.as_ref() != Some(snapshot) {
            return Err(problem(
                StoreErrorKind::Stale,
                "snapshot revision is no longer current",
            ));
        }
        Ok(read(&image))
    }
}

impl Image {
    fn take_fault(&mut self, fault: MemoryFault) -> bool {
        if self.fault == Some(fault) {
            self.fault = None;
            return true;
        }
        false
    }

    fn publish(&mut self, prepared: Prepared) {
        let Prepared {
            head,
            records,
            outputs,
            retire,
        } = prepared;
        for (key, value) in records {
            match value {
                Some(value) => self.records.insert(key, value),
                None => self.records.remove(&key),
            };
        }
        for revision in retire {
            self.batches.remove(&revision);
        }
        if !outputs.is_empty() {
            let records = outputs
                .into_iter()
                .enumerate()
                .map(|(ordinal, output)| OutboundRecord {
                    revision: head.revision.clone(),
                    ordinal: ordinal as u64,
                    tag: output.tag,
                    payload: output.payload,
                })
                .collect();
            self.batches.insert(head.revision.clone(), records);
        }
        self.revisions.insert(head.revision.clone());
        self.head = Some(head);
    }
}

impl Store for MemoryStore {
    type Group<'a> = MemoryGroup<'a>;

    fn snapshot(&self) -> Result<Option<Head>, StoreError> {
        let mut image = self.image.borrow_mut();
        if image.take_fault(MemoryFault::SnapshotRead) {
            return Err(problem(
                StoreErrorKind::Storage,
                "injected snapshot failure",
            ));
        }
        Ok(image.head.clone())
    }

    fn read(&self, snapshot: &Head, keys: &[PointKey]) -> Result<Vec<Option<Vec<u8>>>, StoreError> {
        self.in_snapshot(snapshot, |image| {
            keys.iter()
                .map(|key| image.records.get(key).cloned())
                .collect()
        })
    }

    fn batch(
        &self,
        snapshot: &Head,
        revision: &str,
    ) -> Result<Option<Vec<OutboundRecord>>, StoreError> {
        self.in_snapshot(snapshot, |image| image.batches.get(revision).cloned())
    }

    fn begin(&self, expected: Option<&str>) -> Result<Self::Group<'_>, StoreError> {
        let mut image = self.image.borrow_mut();
        if image.writer {
            return Err(problem(
                StoreErrorKind::Contention,
                "checkpoint writer is active",
            ));
        }
        if image.head.as_ref().map(|head| head.revision.as_str()) != expected {
            return Err(problem(
                StoreErrorKind::Conflict,
                "begin expected a different checkpoint",
            ));
        }
        image.writer = true;
        Ok(MemoryGroup {
            store: self,
            expected: image.head.clone(),
            sealed: Delta::new(),
            delivery: None,
            outputs: Vec::new(),
            completed: 0,
            live: true,
        })
    }

    fn reconcile(&self, expected: Option<&str>, attempt: &str, settled: bool) -> Reconciliation {
        if !settled || self.image.borrow().pending.is_some() {
            return Reconciliation::Unresolved;
        }
        super::reconcile_head(self, expected, attempt)
    }
}

impl MemoryGroup<'_> {
    fn assert_open(&self) {
        assert!(self.live, "group is closed");
    }

    fn abort(&mut self) {
        if self.live {
            self.store.image.borrow_mut().writer = false;
            self.live = false;
        }
    }

    fn stage_records(
        store: &MemoryStore,
        delta: &mut Delta,
        changes: &[Change],
    ) -> Result<(), StoreError> {
        for change in changes {
            let (key, value) = match change {
                Change::Put(key, value) => (key, Some(value.clone())),
                Change::Delete(key) => (key, None),
            };
            delta.insert(key.clone(), value);
            store.fail_stage_write()?;
        }
        Ok(())
    }
}

impl Drop for MemoryGroup<'_> {
    fn drop(&mut self) {
        self.abort();
    }
}

impl StoreGroup for MemoryGroup<'_> {
    fn stage_group(&mut self, changes: &[Change]) -> Result<(), StoreError> {
        self.assert_open();
        assert!(self.delivery.is_none(), "delivery is active");
        let result = Self::stage_records(self.store, &mut self.sealed, changes);
        if result.is_err() {
            self.abort();
        }
        result
    }

    fn begin_delivery(&mut self) -> Result<(), StoreError> {
        self.assert_open();
        assert!(self.delivery.is_none(), "delivery is active");
        self.delivery = Some(Delivery {
            records: Delta::new(),
            first_output: self.outputs.len(),
        });
        Ok(())
    }

    fn stage(&mut self, changes: &[Change], outputs: &[Output]) -> Result<(), StoreError> {
        self.assert_open();
        let delivery = self.delivery.as_mut().expect("no active delivery");
        let result = Self::stage_records(self.store, &mut delivery.records, changes);
        if result.is_err() {
            self.abort();
            return result;
        }
        for output in outputs {
            self.outputs.push(output.clone());
            if let Err(error) = self.store.fail_stage_write() {
                self.abort();
                return Err(error);
            }
        }
        Ok(())
    }

    fn read(&mut self, keys: &[PointKey]) -> Result<Vec<Option<Vec<u8>>>, StoreError> {
        self.assert_open();
        let image = self.store.image.borrow();
        Ok(keys
            .iter()
            .map(|key| {
                match self
                    .delivery
                    .as_ref()
                    .and_then(|delivery| delivery.records.get(key))
                    .or_else(|| self.sealed.get(key))
                {
                    Some(value) => value.clone(),
                    None => image.records.get(key).cloned(),
                }
            })
            .collect())
    }

    fn finish_delivery(&mut self) -> Result<(), StoreError> {
        self.assert_open();
        let delivery = self.delivery.take().expect("no active delivery");
        let Some(completed) = self.completed.checked_add(1) else {
            self.abort();
            return Err(problem(
                StoreErrorKind::Storage,
                "group has too many deliveries",
            ));
        };
        self.completed = completed;
        self.sealed.extend(delivery.records);
        Ok(())
    }

    fn discard_delivery(&mut self) -> Result<(), StoreError> {
        self.assert_open();
        let delivery = self.delivery.take().expect("no active delivery");
        self.outputs.truncate(delivery.first_output);
        Ok(())
    }

    fn discard(self) -> Result<(), StoreError> {
        self.assert_open();
        Ok(())
    }

    fn commit(mut self, next: NextHead, retire: &[String]) -> Publication {
        self.assert_open();
        assert!(self.delivery.is_none(), "delivery is active");
        let mut image = self.store.image.borrow_mut();
        if image.head != self.expected {
            return Publication::Conflict;
        }
        if next.format_version != FORMAT
            || next.revision.is_empty()
            || image.revisions.contains(&next.revision)
            || retire.contains(&next.revision)
        {
            return Publication::Failed(problem(
                StoreErrorKind::Storage,
                "invalid publication metadata",
            ));
        }
        if image.take_fault(MemoryFault::Contention) {
            return Publication::Contention(problem(
                StoreErrorKind::Contention,
                "injected publication contention",
            ));
        }
        if image.take_fault(MemoryFault::BeforePublication) {
            return Publication::Failed(problem(
                StoreErrorKind::Storage,
                "injected failure before publication",
            ));
        }
        let checkpoint = Checkpoint {
            revision: next.revision.clone(),
            format_version: next.format_version.clone(),
        };
        let initial = self
            .expected
            .as_ref()
            .map_or("0", |head| head.frontier.as_str());
        let prepared = Prepared {
            head: Head {
                revision: next.revision,
                format_version: next.format_version,
                frontier: add_frontier(initial, self.completed),
                consumer: next.consumer,
            },
            records: std::mem::take(&mut self.sealed),
            outputs: std::mem::take(&mut self.outputs),
            retire: retire.to_vec(),
        };
        if image.take_fault(MemoryFault::PendingPublication) {
            image.pending = Some(prepared);
            self.live = false;
            return Publication::Indeterminate(problem(
                StoreErrorKind::Storage,
                "publication is still pending",
            ));
        }
        image.publish(prepared);
        if image.take_fault(MemoryFault::LostAcknowledgement) {
            return Publication::Indeterminate(problem(
                StoreErrorKind::Storage,
                "publication acknowledgement was lost",
            ));
        }
        Publication::Committed(checkpoint)
    }
}
