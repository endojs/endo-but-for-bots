//! Ordinary Array side rows with a local overlay over admitted cold owners.

use std::{
    cell::{Cell, OnceCell},
    collections::{BTreeSet, HashMap},
    ops::Index,
    rc::Rc,
};

use crate::{
    bulk::ArrayData,
    indexed_array::IndexedArraySource,
    snapshot_dirty::{SnapshotDirt, SnapshotSection, Tracked},
    SlotIndex,
};

const NEGATIVE_CACHE_LIMIT: usize = 1024;

struct Entry {
    owner: SlotIndex,
    data: ArrayData,
}

// Stable addresses let ordinary property code continue borrowing ArrayData.
// Prefix cells allocate only when an actual owner is selected.
#[derive(Default)]
struct Cache {
    children: OnceCell<Box<[Cache; 16]>>,
    entry: OnceCell<Box<Entry>>,
}

impl Cache {
    fn get(&self, key: u32, bits: u8) -> Option<&Entry> {
        if bits == 0 {
            self.entry.get().map(Box::as_ref)
        } else {
            let next = bits - 4;
            self.children.get()?[(key >> next & 15) as usize].get(key, next)
        }
    }

    fn insert(&self, key: u32, bits: u8, entry: Entry) -> &Entry {
        if bits == 0 {
            self.entry.get_or_init(|| Box::new(entry))
        } else {
            let next = bits - 4;
            let children = self
                .children
                .get_or_init(|| Box::new(std::array::from_fn(|_| Self::default())));
            children[(key >> next & 15) as usize].insert(key, next, entry)
        }
    }

    fn take(&mut self, key: u32, bits: u8) -> Option<Entry> {
        if bits == 0 {
            self.entry.take().map(|entry| *entry)
        } else {
            let next = bits - 4;
            self.children.get_mut()?[(key >> next & 15) as usize].take(key, next)
        }
    }
}

struct Baseline {
    source: Rc<dyn IndexedArraySource>,
    live: Cache,
    absent: Box<[Cell<Option<SlotIndex>>; NEGATIVE_CACHE_LIMIT]>,
    removed: BTreeSet<SlotIndex>,
    touched: BTreeSet<SlotIndex>,
    charge: u64,
}

pub(crate) struct ArrayTable {
    resident: Tracked<HashMap<SlotIndex, ArrayData>>,
    baseline: Option<Baseline>,
}

impl Baseline {
    // A bounded host cache. A collision replaces the earlier negative
    // lookup, so receivers first encountered after saturation can still hit.
    fn negative_entry(&self, owner: SlotIndex) -> &Cell<Option<SlotIndex>> {
        &self.absent[owner.0 as usize % NEGATIVE_CACHE_LIMIT]
    }

    fn invalidate_negative(&self, owner: SlotIndex) {
        let entry = self.negative_entry(owner);
        if entry.get() == Some(owner) {
            entry.set(None);
        }
    }
}

impl ArrayTable {
    pub(super) fn new(dirt: SnapshotDirt) -> Self {
        Self {
            resident: Tracked::new(HashMap::new(), dirt, SnapshotSection::Arrays.mask()),
            baseline: None,
        }
    }

    pub(super) fn mount(&mut self, source: Rc<dyn IndexedArraySource>, charge: u64) {
        assert!(self.baseline.is_none());
        self.baseline = Some(Baseline {
            source,
            live: Cache::default(),
            absent: Box::new(std::array::from_fn(|_| Cell::new(None))),
            removed: BTreeSet::new(),
            touched: BTreeSet::new(),
            charge,
        });
    }

    fn cold(&self, owner: SlotIndex) -> Option<&Entry> {
        let base = self.baseline.as_ref()?;
        if base.removed.contains(&owner) {
            return None;
        }
        if let Some(found) = base.live.get(owner.0, 32) {
            return Some(found);
        }
        let miss = base.negative_entry(owner);
        if miss.get() == Some(owner) {
            return None;
        }
        match base.source.owner(owner.0) {
            Some(header) => {
                let data = ArrayData::indexed_from_header(header, base.source.clone());
                Some(base.live.insert(owner.0, 32, Entry { owner, data }))
            }
            None => {
                miss.set(Some(owner));
                None
            }
        }
    }

    pub(crate) fn get(&self, owner: &SlotIndex) -> Option<&ArrayData> {
        self.resident
            .get(owner)
            .or_else(|| self.cold(*owner).map(|entry| &entry.data))
    }

    pub(crate) fn contains_key(&self, owner: &SlotIndex) -> bool {
        self.get(owner).is_some()
    }

    fn promote(&mut self, owner: SlotIndex) {
        if self.resident.contains_key(&owner) || self.cold(owner).is_none() {
            return;
        }
        let base = self.baseline.as_mut().expect("cold Array has a baseline");
        let entry = base.live.take(owner.0, 32).expect("cold Array was cached");
        base.removed.insert(owner);
        base.charge = base
            .charge
            .checked_sub(entry.data.side_charge())
            .expect("admitted Array charge");
        self.resident.insert(owner, entry.data);
    }

    pub(crate) fn get_mut(&mut self, owner: &SlotIndex) -> Option<&mut ArrayData> {
        self.promote(*owner);
        if self.resident.contains_key(owner) {
            self.record_touch(*owner);
        }
        self.resident.get_mut(owner)
    }

    pub(crate) fn insert(&mut self, owner: SlotIndex, row: ArrayData) -> Option<ArrayData> {
        self.promote(owner);
        self.record_touch(owner);
        if let Some(base) = &mut self.baseline {
            base.invalidate_negative(owner);
        }
        self.resident.insert(owner, row)
    }

    pub(crate) fn remove(&mut self, owner: &SlotIndex) -> Option<ArrayData> {
        self.promote(*owner);
        if let Some(base) = &mut self.baseline {
            base.invalidate_negative(*owner);
        }
        let old = self.resident.remove(owner);
        if old.is_some() {
            self.record_touch(*owner);
        }
        old
    }

    fn record_touch(&mut self, owner: SlotIndex) {
        if let Some(base) = &mut self.baseline {
            base.touched.insert(owner);
        }
    }

    pub(super) fn clear_touched(&mut self) {
        if let Some(base) = &mut self.baseline {
            base.touched.clear();
        }
    }

    pub(super) fn touched(&self) -> impl Iterator<Item = u32> + '_ {
        self.baseline
            .iter()
            .flat_map(|base| base.touched.iter().map(|owner| owner.0))
    }

    pub(super) fn resident_snapshot_row(
        &self,
        owner: SlotIndex,
        prototype: SlotIndex,
    ) -> Option<crate::snapshot_api::ArraySnapshot> {
        let row = self.resident.get(&owner)?;
        (owner != prototype || row.length != 0 || row.item_count() != 0)
            .then(|| (owner.0, row.length, row.snapshot_items()))
    }

    fn unpromoted(&self) -> Vec<SlotIndex> {
        self.baseline.as_ref().map_or_else(Vec::new, |base| {
            base.source
                .owner_ids()
                .into_iter()
                .map(SlotIndex)
                .filter(|owner| !self.resident.contains_key(owner) && !base.removed.contains(owner))
                .collect()
        })
    }

    pub(crate) fn iter(&self) -> impl Iterator<Item = (&SlotIndex, &ArrayData)> {
        self.resident
            .iter()
            .chain(self.unpromoted().into_iter().map(|owner| {
                let entry = self.cold(owner).expect("admitted Array owner");
                (&entry.owner, &entry.data)
            }))
    }

    /// Complete canonical reconstruction while holding the backing writer.
    /// Copy cold rows from the admitted shadow without promoting their owners.
    pub(super) fn snapshot_rows(
        &self,
        prototype: SlotIndex,
    ) -> Vec<crate::snapshot_api::ArraySnapshot> {
        let mut rows: Vec<_> = self
            .resident
            .iter()
            .filter(|(owner, row)| **owner != prototype || row.length != 0 || row.item_count() != 0)
            .map(|(owner, row)| (owner.0, row.length, row.snapshot_items()))
            .collect();
        if let Some(base) = &self.baseline {
            rows.extend(self.unpromoted().into_iter().filter_map(|owner| {
                let length = base
                    .source
                    .snapshot_length(owner.0)
                    .expect("admitted Array owner length");
                let items = base.source.snapshot_items(owner.0);
                (owner != prototype || length != 0 || !items.is_empty())
                    .then_some((owner.0, length, items))
            }));
        }
        rows
    }

    pub(crate) fn retain(&mut self, mut keep: impl FnMut(&SlotIndex, &mut ArrayData) -> bool) {
        for owner in self.unpromoted() {
            self.promote(owner);
        }
        if let Some(base) = &mut self.baseline {
            base.touched.extend(self.resident.keys().copied());
        }
        self.resident.retain(|owner, row| keep(owner, row));
    }

    #[cfg(test)]
    pub(crate) fn retain_keys(&mut self, mut keep: impl FnMut(&SlotIndex) -> bool) {
        self.retain(|owner, _| keep(owner));
    }

    pub(super) fn resident_iter(&self) -> impl Iterator<Item = (&SlotIndex, &ArrayData)> {
        self.resident.iter()
    }

    #[cfg(test)]
    pub(crate) fn keys(&self) -> impl Iterator<Item = &SlotIndex> {
        self.iter().map(|(owner, _)| owner)
    }

    pub(crate) fn values(&self) -> impl Iterator<Item = &ArrayData> {
        self.iter().map(|(_, row)| row)
    }

    /// A paired checkpoint already admitted the unchanged backing. Mutations to
    /// item slots hydrate their owner first; an indexed row can carry no new values.
    pub(super) fn native_holder_rows(
        &self,
        incremental: bool,
    ) -> Box<dyn Iterator<Item = &ArrayData> + '_> {
        if incremental {
            if let Some(base) = &self.baseline {
                return Box::new(
                    base.touched
                        .iter()
                        .filter_map(|owner| self.resident.get(owner))
                        .filter(|row| !row.is_indexed()),
                );
            }
            return Box::new(self.resident.values().filter(|row| !row.is_indexed()));
        }
        Box::new(self.values())
    }

    pub(crate) fn values_mut(&mut self) -> impl Iterator<Item = &mut ArrayData> {
        for owner in self.unpromoted() {
            self.promote(owner);
        }
        if let Some(base) = &mut self.baseline {
            base.touched.extend(self.resident.keys().copied());
        }
        self.resident.values_mut()
    }

    pub(super) fn side_charge(&self) -> u64 {
        self.baseline.as_ref().map_or(0, |base| base.charge)
            + self
                .resident
                .values()
                .map(ArrayData::side_charge)
                .sum::<u64>()
    }
}

impl Index<&SlotIndex> for ArrayTable {
    type Output = ArrayData;

    fn index(&self, owner: &SlotIndex) -> &Self::Output {
        self.get(owner).expect("Array owner is missing")
    }
}

impl<'a> IntoIterator for &'a ArrayTable {
    type Item = (&'a SlotIndex, &'a ArrayData);
    type IntoIter = Box<dyn Iterator<Item = Self::Item> + 'a>;

    fn into_iter(self) -> Self::IntoIter {
        Box::new(self.iter())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{indexed_array::IndexedArrayHeader, Slot};
    use std::cell::Cell;

    struct Source {
        reads: Cell<u32>,
    }

    impl IndexedArraySource for Source {
        fn owner(&self, owner: u32) -> Option<IndexedArrayHeader> {
            self.reads.set(self.reads.get() + 1);
            (owner == 40).then(|| IndexedArrayHeader {
                owner,
                length: 1,
                item_count: 1,
                attributed_count: 0,
                refs_by_page: Vec::new(),
            })
        }

        fn owner_ids(&self) -> Vec<u32> {
            vec![40]
        }

        fn item(&self, _: u32, index: u32) -> Option<Slot> {
            (index == 0).then_some(Slot::integer(17))
        }

        fn items(&self, _: u32) -> Vec<(u32, Slot)> {
            vec![(0, Slot::integer(17))]
        }

        fn snapshot_items(&self, owner: u32) -> Vec<(u32, Slot)> {
            self.items(owner)
        }

        fn corrupt(&self, _: u32, reason: &'static str) -> ! {
            panic!("{reason}")
        }
    }

    #[test]
    fn hot_negative_lookup_is_cached_after_host_cache_saturation() {
        let dirt = SnapshotDirt::default();
        let mut table = ArrayTable::new(dirt.clone());
        let source = Rc::new(Source {
            reads: Cell::new(0),
        });
        table.mount(source.clone(), 0);
        dirt.clear();
        let first = 1_000;
        let new = first + NEGATIVE_CACHE_LIMIT as u32;
        for owner in first..=new {
            assert!(!table.contains_key(&SlotIndex(owner)));
        }
        for _ in 0..20 {
            assert!(!table.contains_key(&SlotIndex(new)));
        }
        assert_eq!(source.reads.get(), new - first + 1);
        assert!(!dirt.snapshot().contains(SnapshotSection::Arrays));
    }

    #[test]
    fn cold_array_lookup_caches_absence_without_marking_dirt_and_reuse_shadows_the_base() {
        let dirt = SnapshotDirt::default();
        let mut table = ArrayTable::new(dirt.clone());
        let source = Rc::new(Source {
            reads: Cell::new(0),
        });
        let retained = SlotIndex(40);
        let missing = SlotIndex(41);
        let charge = crate::array_publication_item_charge(1);
        table.mount(source.clone(), charge);
        dirt.clear();

        for _ in 0..10 {
            assert!(!table.contains_key(&missing));
            assert_eq!(
                table.get(&retained).unwrap().point_item(0),
                Some(Slot::integer(17))
            );
        }
        assert_eq!(source.reads.get(), 2);
        assert_eq!(table.side_charge(), charge);
        assert!(!dirt.snapshot().contains(SnapshotSection::Arrays));
        assert_eq!(table.remove(&retained).unwrap().length, 1);
        assert!(dirt.snapshot().contains(SnapshotSection::Arrays));
        assert_eq!(table.side_charge(), 0);
        assert!(!table.contains_key(&retained));

        // One freed owner is reused as an ordinary object and then as an Array.
        for owner in [retained, missing] {
            table.insert(owner, ArrayData::default());
            assert_eq!(table.get(&owner).unwrap().length, 0);
            assert_eq!(table.get(&owner).unwrap().point_item(0), None);
        }
        assert_eq!(table.side_charge(), 0);
        assert_eq!(source.reads.get(), 2);
    }
}
