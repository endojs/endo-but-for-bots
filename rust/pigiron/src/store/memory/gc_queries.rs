//! Indexed weak point reads from the current committed memory image.

use std::cell::Ref;
use std::ops::Bound::{Excluded, Included};
use std::rc::Rc;

use super::{Image, MemoryStore};
use crate::store::{
    gc_queries::{
        check_cursor, check_point, check_widths, zero, Binding, Budget, PinError, PinProgress,
        WeakPointProgress, WeakPointSource, WeakPrefix, Work,
    },
    is_canonical_frontier, problem, Head, PointKey, Space, StoreErrorKind, WEAK_COLLECTIONS_FORMAT,
};

/// A weak point source valid while the same committed memory image is current.
pub struct MemorySourcePin<'a> {
    source: &'a MemoryStore,
    publication: Option<Rc<()>>,
    expected: Head,
    binding: Binding,
    established: bool,
}

impl MemoryStore {
    /// Bind a handle to the current publication without copying its points.
    ///
    /// The embedding supplies a fresh binding for each handle. The first
    /// funded establishment authenticates the supplied head against this
    /// publication. Any later publication makes this handle stale.
    ///
    /// Establishment needs two operations and 32 bytes plus the combined byte
    /// lengths of the committed format, revision, frontier, and consumer.
    pub fn weak_point_source(&self, binding: Binding, expected: Head) -> MemorySourcePin<'_> {
        MemorySourcePin {
            source: self,
            publication: self
                .image
                .try_borrow()
                .ok()
                .map(|image| image.publication.clone()),
            expected,
            binding,
            established: false,
        }
    }
}

impl MemorySourcePin<'_> {
    fn live_image(&self, expected: Binding) -> Result<Ref<'_, Image>, PinError> {
        let publication = self.publication.as_ref().ok_or(PinError::Stale)?;
        if expected != self.binding {
            return Err(PinError::Stale);
        }
        let image = self.source.image.try_borrow().map_err(|_| {
            PinError::Source(problem(
                StoreErrorKind::Contention,
                "memory image is borrowed",
            ))
        })?;
        if !Rc::ptr_eq(&image.publication, publication) {
            return Err(PinError::Stale);
        }
        Ok(image)
    }

    fn establish(&self, expected: Binding, meter: &mut Meter) -> Result<PinProgress, PinError> {
        let image = self.live_image(expected)?;
        if self.established {
            return Ok(PinProgress::Pinned);
        }
        if !meter.probe(32) {
            return Ok(PinProgress::Deferred);
        }
        let Some(head) = image.head.as_ref() else {
            return Err(PinError::Stale);
        };
        let width = (head.format_version.len() as u64)
            .saturating_add(head.revision.len() as u64)
            .saturating_add(head.frontier.len() as u64)
            .saturating_add(head.consumer.len() as u64);
        if !meter.probe(width) {
            return Ok(PinProgress::Deferred);
        }
        if head.format_version != WEAK_COLLECTIONS_FORMAT
            || self.expected.format_version != WEAK_COLLECTIONS_FORMAT
        {
            return Err(PinError::Unsupported);
        }
        if head != &self.expected {
            return Err(PinError::Stale);
        }
        if head.revision.is_empty() || !is_canonical_frontier(&head.frontier) {
            return Err(PinError::Corrupt);
        }
        Ok(PinProgress::Pinned)
    }

    fn seek(
        &self,
        expected: Binding,
        prefix: WeakPrefix,
        after: Option<&[u8]>,
        meter: &mut Meter,
    ) -> Result<WeakPointProgress, PinError> {
        if !self.established {
            return Err(PinError::Stale);
        }
        let image = self.live_image(expected)?;
        check_cursor(prefix, after)?;
        if !meter.probe(16) {
            return Ok(WeakPointProgress::Deferred);
        }
        let point_key = |key| PointKey {
            space: Space::Heap,
            key,
        };
        let start = match after {
            Some(key) => Excluded(point_key(key.to_vec())),
            None => Included(point_key(vec![prefix.byte()])),
        };
        let end = Excluded(point_key(vec![prefix.byte() + 1]));
        // Both bounds share the Heap namespace, so the first entry is the
        // least physical key in this family after the cursor.
        let Some((point, value)) = image.records.range((start, end)).next() else {
            return Ok(WeakPointProgress::End);
        };
        check_widths(prefix, point.key.len(), value.len())?;
        let body = (prefix != WeakPrefix::MapValue).then_some(value.as_slice());
        if !meter.transfer((point.key.len() + body.map_or(0, <[u8]>::len)) as u64) {
            return Ok(WeakPointProgress::Deferred);
        }
        check_point(
            prefix,
            point.key.clone(),
            value.len(),
            body,
            |key, width| {
                if !meter.probe(9 + key.len() as u64) {
                    return Ok(None);
                }
                let companion = image
                    .records
                    .get(&point_key(key.to_vec()))
                    .filter(|body| body.len() == width)
                    .ok_or(PinError::Corrupt)?;
                Ok(meter.transfer(width as u64).then(|| companion.clone()))
            },
        )
    }
}

impl WeakPointSource for MemorySourcePin<'_> {
    fn establish_pin(
        &mut self,
        expected: Binding,
        budget: Budget,
    ) -> (Result<PinProgress, PinError>, Work) {
        if zero(budget) {
            return (Ok(PinProgress::Deferred), Work::default());
        }
        let mut meter = Meter::new(budget);
        let result = self.establish(expected, &mut meter);
        if result == Ok(PinProgress::Pinned) {
            self.established = true;
        }
        (result, meter.work)
    }

    fn next_weak_point(
        &self,
        expected: Binding,
        prefix: WeakPrefix,
        after: Option<&[u8]>,
        budget: Budget,
    ) -> (Result<WeakPointProgress, PinError>, Work) {
        if zero(budget) {
            return (Ok(WeakPointProgress::Deferred), Work::default());
        }
        let mut meter = Meter::new(budget);
        let result = self.seek(expected, prefix, after, &mut meter);
        (result, meter.work)
    }

    fn release(&mut self) {
        self.publication = None;
        self.established = false;
    }
}

struct Meter {
    budget: Budget,
    work: Work,
}

impl Meter {
    fn new(budget: Budget) -> Self {
        Self {
            budget,
            work: Work::default(),
        }
    }

    fn probe(&mut self, bytes: u64) -> bool {
        if self.work.record_operations == self.budget.record_operations || !self.transfer(bytes) {
            return false;
        }
        self.work.record_operations += 1;
        true
    }

    fn transfer(&mut self, bytes: u64) -> bool {
        if bytes > self.budget.logical_bytes - self.work.logical_bytes {
            return false;
        }
        self.work.logical_bytes += bytes;
        true
    }
}
