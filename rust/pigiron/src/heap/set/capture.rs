//! Delivery-local before-images for covered native Set points.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Bound::{Excluded, Included, Unbounded};
use std::sync::{Arc, Mutex};

use crate::store::Space;

use super::super::spread::{MAX_SPREAD_TOTAL_BYTES, MAX_SPREAD_TOTAL_ENTRIES};
use super::*;

#[derive(Debug)]
pub(crate) enum SetHeapError {
    Store(StoreError),
    ScratchLimit,
    Fuel,
}

impl From<MapWorkError> for SetHeapError {
    fn from(error: MapWorkError) -> Self {
        match error {
            MapWorkError::Store(error) => Self::Store(error),
            MapWorkError::Fuel => Self::Fuel,
        }
    }
}

impl From<StoreError> for SetHeapError {
    fn from(error: StoreError) -> Self {
        Self::Store(error)
    }
}

#[derive(Clone, Copy, Default)]
struct Usage {
    entries: usize,
    bytes: usize,
}

#[derive(Default)]
pub(crate) struct SetScratch {
    total: Arc<Mutex<Usage>>,
    held: Usage,
}

impl SetScratch {
    fn lease(&self) -> Self {
        Self {
            total: Arc::clone(&self.total),
            held: Usage::default(),
        }
    }

    pub(crate) fn grow(&mut self, entries: usize, bytes: usize) -> Result<(), SetHeapError> {
        let mut total = self.total.lock().expect("Set scratch accounting lock");
        let next = Usage {
            entries: total.entries.saturating_add(entries),
            bytes: total.bytes.saturating_add(bytes),
        };
        if next.entries > MAX_SPREAD_TOTAL_ENTRIES as usize
            || next.bytes > MAX_SPREAD_TOTAL_BYTES as usize
        {
            return Err(SetHeapError::ScratchLimit);
        }
        *total = next;
        self.held.entries += entries;
        self.held.bytes += bytes;
        Ok(())
    }

    pub(crate) fn shrink(&mut self, entries: usize, bytes: usize) {
        let mut total = self.total.lock().expect("Set scratch accounting lock");
        total.entries -= entries;
        total.bytes -= bytes;
        self.held.entries -= entries;
        self.held.bytes -= bytes;
    }
}

impl Drop for SetScratch {
    fn drop(&mut self) {
        self.shrink(self.held.entries, self.held.bytes);
    }
}

pub(crate) struct SetCapture {
    pub(super) id: ObjectId,
    pub(super) metadata: SetMetadata,
    pub(super) epoch: u64,
}

impl SetCapture {
    pub(crate) fn size(&self) -> u64 {
        self.metadata.size
    }

    pub(crate) fn id(&self) -> ObjectId {
        self.id
    }
}

pub(in crate::heap) type BeforePoints = BTreeMap<PointKey, Option<Vec<u8>>>;
type ScopeKey = (ObjectId, Option<u64>);

#[derive(Default)]
struct Scope {
    captures: BTreeSet<u64>,
    points: BTreeMap<Arc<PointKey>, BTreeMap<u64, Option<Vec<u8>>>>,
    by_epoch: BTreeMap<u64, BTreeSet<Arc<PointKey>>>,
}

impl Scope {
    fn release(&mut self, epoch: u64) -> Usage {
        assert!(self.captures.remove(&epoch));
        let previous = self.captures.range(..epoch).next_back().copied();
        let end = self
            .captures
            .range((Excluded(epoch), Unbounded))
            .next()
            .copied()
            .map_or(Unbounded, Excluded);
        let start = Included(epoch);
        let mut first = start;
        let mut removed = Usage::default();
        // A succeeding capture can use versions from its own epoch onward.
        // Until then, only a preceding capture might still need a version.
        while let Some(saved_epoch) = self
            .by_epoch
            .range((first, end))
            .next()
            .map(|(&epoch, _)| epoch)
        {
            first = Excluded(saved_epoch);
            let mut points = self
                .by_epoch
                .remove(&saved_epoch)
                .expect("indexed Set epoch");
            points.retain(|point| {
                let versions = self.points.get_mut(point).expect("indexed Set point");
                let needed = previous
                    .is_some_and(|previous| versions.range(previous..saved_epoch).next().is_none());
                if !needed {
                    let record = versions.remove(&saved_epoch).expect("indexed Set version");
                    removed.entries += 1;
                    removed.bytes += version_bytes(point, &record);
                    if versions.is_empty() {
                        self.points.remove(point);
                    }
                }
                needed
            });
            if !points.is_empty() {
                self.by_epoch.insert(saved_epoch, points);
            }
        }
        removed
    }

    fn insert(&mut self, point: &PointKey, epoch: u64, former: Option<Vec<u8>>) {
        let key = self
            .points
            .get_key_value(point)
            .map_or_else(|| Arc::new(point.clone()), |(key, _)| Arc::clone(key));
        self.points
            .entry(Arc::clone(&key))
            .or_default()
            .insert(epoch, former);
        self.by_epoch.entry(epoch).or_default().insert(key);
    }
}

#[derive(Default)]
pub(in crate::heap) struct CaptureJournal {
    epoch: u64,
    scopes: BTreeMap<ScopeKey, Scope>,
    // Allocated lazily so earlier profiles and uncaptured operations need no lease.
    scratch: Option<SetScratch>,
}

fn scope_key(point: &PointKey) -> Option<(ScopeKey, usize)> {
    if point.space != Space::Heap {
        return None;
    }
    let (kind, rest) = point.key.split_first()?;
    let id = ObjectId::from_bytes(rest.get(..8)?.try_into().ok()?);
    if *kind == 1 && rest.len() == 8 {
        return Some(((id, None), 25));
    }
    let limit = match *kind {
        MEMBER => 8,
        ORDER => MAX_VALUE_BYTES,
        MASK => 2,
        _ => return None,
    };
    let first = u64::from_be_bytes(rest.get(8..16)?.try_into().ok()?);
    Some(((id, Some(first)), limit))
}

fn version_bytes(point: &PointKey, record: &Option<Vec<u8>>) -> usize {
    // Epoch, presence, and namespace, plus the bounded key and payload.
    10 + point.key.len() + record.as_ref().map_or(0, Vec::len)
}

impl CaptureJournal {
    pub(in crate::heap) fn is_active(&self) -> bool {
        !self.scopes.is_empty()
    }

    pub(in crate::heap) fn has_covered_change(&self, changes: &[Change]) -> bool {
        self.is_active()
            && changes.iter().any(|change| {
                let (Change::Put(point, _) | Change::Delete(point)) = change;
                scope_key(point).is_some_and(|(scope, _)| self.scopes.contains_key(&scope))
            })
    }

    pub(super) fn covers(&self, id: ObjectId) -> bool {
        self.scopes.contains_key(&(id, None))
    }

    pub(super) fn scratch(&mut self) -> &mut SetScratch {
        self.scratch.get_or_insert_with(SetScratch::default)
    }

    fn capture(&mut self, SetData { id, metadata }: SetData) -> Result<SetCapture, SetHeapError> {
        let epoch = self
            .epoch
            .checked_add(1)
            .ok_or_else(|| corrupt("Set capture epoch exhausted"))?;
        self.scratch().grow(1, 40)?;
        self.epoch = epoch;
        for scope in [(id, None), (id, Some(metadata.first))] {
            self.scopes.entry(scope).or_default().captures.insert(epoch);
        }
        Ok(SetCapture {
            id,
            metadata,
            epoch,
        })
    }

    fn release(&mut self, capture: SetCapture) {
        let mut entries = 1;
        let mut bytes = 40;
        for key in [
            (capture.id, None),
            (capture.id, Some(capture.metadata.first)),
        ] {
            let scope = self.scopes.get_mut(&key).expect("active Set capture scope");
            let usage = scope.release(capture.epoch);
            entries += usage.entries;
            bytes += usage.bytes;
            if scope.captures.is_empty() {
                self.scopes.remove(&key);
            }
        }
        self.scratch().shrink(entries, bytes);
    }

    pub(in crate::heap) fn retain_before(
        &mut self,
        group: &mut impl StoreGroup,
        changes: &[Change],
        mut before: Option<BeforePoints>,
    ) -> Result<(), SetHeapError> {
        let mut pending = Vec::new();
        let mut seen = BTreeSet::new();
        for change in changes {
            let (Change::Put(point, _) | Change::Delete(point)) = change;
            let Some((scope, limit)) = scope_key(point) else {
                continue;
            };
            let Some(covered) = self.scopes.get(&scope) else {
                continue;
            };
            // An epoch on another Set or a different generation cannot
            // observe this point. A newer retained version can already serve
            // this epoch after a more recent capture was released.
            let epoch = *covered.captures.last().expect("active Set capture epoch");
            if covered
                .points
                .get(point)
                .is_some_and(|versions| versions.range(epoch..).next().is_some())
                || !seen.insert(point)
            {
                continue;
            }
            let former = match before.as_mut().and_then(|points| points.remove(point)) {
                Some(former) => former,
                None => group.read_bounded(point, limit)?,
            };
            if former.as_ref().is_some_and(|record| record.len() > limit) {
                return Err(corrupt("Set before-image exceeds point limit").into());
            }
            let bytes = version_bytes(point, &former);
            pending.push((scope, point, epoch, former, bytes));
        }

        let bytes = pending.iter().map(|(_, _, _, _, bytes)| bytes).sum();
        self.scratch().grow(pending.len(), bytes)?;
        for (scope, point, epoch, former, _) in pending {
            self.scopes
                .get_mut(&scope)
                .expect("active Set capture scope")
                .insert(point, epoch, former);
        }
        Ok(())
    }

    fn read(
        &self,
        group: &mut impl StoreGroup,
        point: &PointKey,
        epoch: u64,
        limit: usize,
    ) -> Result<Option<Vec<u8>>, StoreError> {
        match self.prior(point, epoch)? {
            Some(former) => Ok(former.as_ref().cloned()),
            None => group.read_bounded(point, limit),
        }
    }

    fn prior(&self, point: &PointKey, epoch: u64) -> Result<Option<&Option<Vec<u8>>>, StoreError> {
        let (key, _) = scope_key(point).ok_or_else(|| corrupt("invalid captured Set point"))?;
        let scope = self
            .scopes
            .get(&key)
            .filter(|scope| scope.captures.contains(&epoch))
            .ok_or_else(|| corrupt("inactive Set capture"))?;
        Ok(scope
            .points
            .get(point)
            .and_then(|versions| versions.range(epoch..).next())
            .map(|(_, former)| former))
    }
}

impl<G: StoreGroup> Heap<'_, G> {
    pub(crate) fn set_scratch(&mut self) -> SetScratch {
        self.set_captures.scratch().lease()
    }

    pub(crate) fn capture_set(&mut self, data: SetData) -> Result<SetCapture, SetHeapError> {
        check_composition_profile(self.script_profile())?;
        self.set_captures.capture(data)
    }

    pub(crate) fn release_set_capture(&mut self, capture: SetCapture) {
        self.set_captures.release(capture);
    }

    pub(crate) fn metered_captured_set_has(
        &mut self,
        capture: &SetCapture,
        canonical: &SetValueKey,
        debit: &mut dyn FnMut(u64) -> bool,
    ) -> Result<bool, SetHeapError> {
        let mut meter = CollectionMeter { debit };
        let point = metered_member_key(capture.id, capture.metadata.first, canonical, &mut meter)?;
        let record = self.metered_set_read(
            &point,
            Some(capture.epoch),
            8,
            8,
            canonical.bigint_width() != 0,
            &mut meter,
        )?;
        Ok(decode_member(record.as_deref(), capture.metadata)?.is_some())
    }

    #[cfg(test)]
    pub(crate) fn captured_set_has(
        &mut self,
        capture: &SetCapture,
        canonical: &SetValueKey,
    ) -> Result<bool, StoreError> {
        self.metered_captured_set_has(capture, canonical, &mut |_| true)
            .map_err(unmetered_set_error)
    }

    pub(crate) fn captured_set_successor(
        &mut self,
        capture: &SetCapture,
        next: u64,
    ) -> Result<Option<SetPosition>, StoreError> {
        self.set_view_successor(capture.id, capture.metadata, Some(capture.epoch), next)
    }

    pub(super) fn metered_set_read(
        &mut self,
        point: &PointKey,
        epoch: Option<u64>,
        limit: usize,
        value_offset: usize,
        bigint_key: bool,
        meter: &mut CollectionMeter<'_>,
    ) -> Result<Option<Vec<u8>>, SetHeapError> {
        if let Some(epoch) = epoch {
            if let Some(former) = self.set_captures.prior(point, epoch)? {
                if let Some(body) = former {
                    if body.len() > limit {
                        return Err(corrupt("captured Set point exceeds read bound").into());
                    }
                    meter.read(
                        body.len(),
                        body.get(value_offset).copied(),
                        value_offset,
                        bigint_key,
                    )?;
                }
                return Ok(former.as_ref().cloned());
            }
        }
        Ok(self.metered_collection_read(point, limit, value_offset, bigint_key, meter)?)
    }

    pub(super) fn set_point_read(
        &mut self,
        point: &PointKey,
        epoch: Option<u64>,
        limit: usize,
    ) -> Result<Option<Vec<u8>>, StoreError> {
        match epoch {
            Some(epoch) => self.set_captures.read(self.group, point, epoch, limit),
            None => self.group.read_bounded(point, limit),
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::heap::ObjectKind;
    use crate::store::{MemoryStore, Store};

    use super::*;

    #[test]
    fn retains_one_version_per_point_and_releases_only_unreachable_epochs() {
        let store = MemoryStore::new();
        let mut group = store.begin(None).unwrap();
        group.enable_set_composition_format().unwrap();
        group.begin_delivery().unwrap();
        let mut heap = Heap::new(&mut group);
        let id = heap.allocate(ObjectKind::Set).unwrap();
        let member = Value::Number(1.);
        let canonical = SetValueKey::encode(&member);
        let point = member_key(id, 0, &canonical.0);
        heap.set_add(id, &member).unwrap();

        let data = heap.require_set_data(id).unwrap();
        let outer = heap.capture_set(data).unwrap();
        let data = heap.require_set_data(id).unwrap();
        let inner = heap.capture_set(data).unwrap();
        heap.set_delete(id, &member).unwrap();
        heap.set_add(id, &member).unwrap();
        heap.set_delete(id, &member).unwrap();

        let versions = &heap.set_captures.scopes[&(id, Some(0))].points[&point];
        assert_eq!(versions.len(), 1);
        assert_eq!(versions[&inner.epoch], Some(0_u64.to_be_bytes().to_vec()));
        heap.release_set_capture(inner);
        // The outer capture still depends on an image recorded in the later
        // epoch. A subsequent write must not shadow it with a new old epoch.
        heap.set_add(id, &member).unwrap();
        let versions = &heap.set_captures.scopes[&(id, Some(0))].points[&point];
        assert_eq!(versions.len(), 1);
        assert!(!versions.contains_key(&outer.epoch));
        assert!(heap.captured_set_has(&outer, &canonical).unwrap());

        let data = heap.require_set_data(id).unwrap();
        let inner = heap.capture_set(data).unwrap();
        heap.set_delete(id, &member).unwrap();
        let versions = &heap.set_captures.scopes[&(id, Some(0))].points[&point];
        assert_eq!(versions.len(), 2);
        assert_eq!(versions[&inner.epoch], Some(2_u64.to_be_bytes().to_vec()));
        heap.release_set_capture(outer);
        let versions = &heap.set_captures.scopes[&(id, Some(0))].points[&point];
        assert_eq!(versions.len(), 1);
        assert!(versions.contains_key(&inner.epoch));
        heap.release_set_capture(inner);
        let total = *heap.set_captures.scratch().total.lock().unwrap();
        assert_eq!(total.entries, 0);
        assert_eq!(total.bytes, 0);
    }
}
