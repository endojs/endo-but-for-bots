//! FINREACH-INVENTORY-1: direct successors over the sealed writer overlay.

use std::{
    collections::{BTreeMap, BTreeSet},
    ops::Bound::{Excluded, Unbounded},
    rc::Rc,
};

use super::MemoryGroup;
use crate::heap::finalization_reachability::RegistrationProfile;
use crate::store::{
    finalization_inventory::{
        Budget, InventoryDirectory, InventoryProgress, InventoryReader, InventoryStep, Work,
    },
    incompatible_format, problem, PointKey, StoreError, StoreErrorKind, FINALIZATION_CELLS_FORMAT,
};

type Records = BTreeMap<PointKey, Vec<u8>>;

/// Maintain only edits, without copying the committed image or its bodies.
/// A base key remains covered even if a later put restores it. Its latest
/// version is then reached through puts. Runs are adjacent in base order,
/// so newly inserted keys inside a run remain independently visible.
#[derive(Default)]
pub(super) struct Overlay {
    puts: BTreeSet<PointKey>,
    covered: BTreeMap<PointKey, PointKey>,
}

impl Overlay {
    pub(super) fn edit(&mut self, base: &Records, key: &PointKey, present: bool) {
        if present {
            self.puts.insert(key.clone());
        } else {
            self.puts.remove(key);
        }
        if !base.contains_key(key) || self.covering_end(key).is_some() {
            return;
        }
        let previous = base.range(..key).next_back().map(|(k, _)| k);
        let next = base
            .range((Excluded(key), Unbounded))
            .next()
            .map(|(k, _)| k);
        let end = next
            .and_then(|k| self.covered.remove(k))
            .unwrap_or_else(|| key.clone());
        if let Some((_, left)) = self.covered.range_mut(..key).next_back() {
            if Some(&*left) == previous {
                *left = end;
                return;
            }
        }
        self.covered.insert(key.clone(), end);
    }

    fn covering_end(&self, key: &PointKey) -> Option<&PointKey> {
        self.covered
            .range(..=key)
            .next_back()
            .map(|(_, end)| end)
            .filter(|end| *end >= key)
    }

    fn next<'a>(
        &'a self,
        base: &'a Records,
        after: Option<&PointKey>,
    ) -> Option<(&'a PointKey, bool)> {
        let from = after.map_or(Unbounded, Excluded);
        let mut committed = base.range((from, Unbounded)).next().map(|(key, _)| key);
        if let Some(end) = committed.and_then(|key| self.covering_end(key)) {
            committed = base
                .range((Excluded(end), Unbounded))
                .next()
                .map(|(key, _)| key);
        }
        let staged = self.puts.range((from, Unbounded)).next();
        match (committed, staged) {
            (Some(base), Some(edit)) if base < edit => Some((base, false)),
            (_, Some(edit)) => Some((edit, true)),
            (Some(base), None) => Some((base, false)),
            (None, None) => None,
        }
    }
}

/// A read-only view of a writer between deliveries. No image walk is
/// performed when acquiring the view.
pub struct MemoryFinalizationInventory<'a> {
    group: &'a MemoryGroup<'a>,
    identity: Rc<()>,
}

fn stale() -> StoreError {
    problem(
        StoreErrorKind::Stale,
        "finalization inventory requires a quiescent writer",
    )
}

impl MemoryGroup<'_> {
    pub fn finalization_inventory(&self) -> Result<MemoryFinalizationInventory<'_>, StoreError> {
        if self.format != FINALIZATION_CELLS_FORMAT {
            return Err(incompatible_format());
        }
        self.registration_inventory()
    }

    pub(crate) fn registration_inventory(
        &self,
    ) -> Result<MemoryFinalizationInventory<'_>, StoreError> {
        if !super::registration_format(self.format) {
            return Err(incompatible_format());
        }
        if !self.live || self.delivery.is_some() {
            return Err(stale());
        }
        Ok(MemoryFinalizationInventory {
            group: self,
            identity: Rc::new(()),
        })
    }
}

impl MemoryFinalizationInventory<'_> {
    /// Start a private format-68 projection on this exact immutable writer
    /// view. A path report cannot authorize clearing or reclamation.
    pub fn projection(
        &self,
    ) -> Result<crate::store::finalization_inventory::Projection<'_>, StoreError> {
        crate::store::finalization_inventory::Projection::new(self)
    }

    /// Create a fresh lookup directory bound to this exact writer view.
    /// The caller advances it explicitly, one logical address at a time.
    pub fn directory(&self) -> Result<InventoryDirectory<'_>, StoreError> {
        self.open_directory()
    }
}

impl InventoryReader for MemoryFinalizationInventory<'_> {
    fn registration_profile(&self) -> RegistrationProfile {
        match self.group.format {
            FINALIZATION_CELLS_FORMAT => RegistrationProfile::Active,
            crate::store::FINALIZATION_CLEANUP_FORMAT => RegistrationProfile::Cleanup,
            _ => unreachable!("checked memory registration format"),
        }
    }

    fn identity(&self) -> &Rc<()> {
        &self.identity
    }

    fn check_current(&self) -> Result<(), StoreError> {
        let image = self.group.store.image.try_borrow().map_err(|_| {
            problem(
                StoreErrorKind::Contention,
                "finalization inventory image is borrowed",
            )
        })?;
        if !image.writer || !self.group.live || self.group.delivery.is_some() {
            return Err(stale());
        }
        Ok(())
    }

    fn open_directory(&self) -> Result<InventoryDirectory<'_>, StoreError> {
        self.check_current()?;
        Ok(InventoryDirectory::memory(self))
    }

    fn read_after_with(
        &self,
        after: Option<&PointKey>,
        budget: Budget,
        before_copy: &mut dyn FnMut(&PointKey, u64) -> Result<(), StoreError>,
    ) -> InventoryStep {
        // Reserve a base successor, run lookup, post-run successor, staged
        // successor and one selected point probe. The two input seeks use
        // the same bound. Reserve each result's namespace and width framing
        // before observing borrowed entries. No key or payload is copied until
        // the entire returned point fits.
        let mut work = Work {
            record_operations: 5,
            logical_bytes: 5 * 9 + 2 * after.map_or(0, |key| key.key.len() as u64),
        };
        if work.record_operations > budget.record_operations
            || work.logical_bytes > budget.logical_bytes
        {
            return InventoryStep {
                outcome: Ok(InventoryProgress::Deferred),
                work: Work::default(),
            };
        }
        let outcome = (|| {
            let group = self.group;
            let image = group.store.image.try_borrow().map_err(|_| {
                problem(
                    StoreErrorKind::Contention,
                    "finalization inventory image is borrowed",
                )
            })?;
            if !image.writer {
                return Err(stale());
            }
            let Some((key, staged)) = group.inventory.next(&image.records, after) else {
                return Ok(InventoryProgress::Exhausted);
            };
            let width = key.key.len() as u64;
            if width > budget.logical_bytes - work.logical_bytes {
                return Ok(InventoryProgress::Deferred);
            }
            work.logical_bytes += width;
            let value = if staged {
                group.sealed.get(key).and_then(Option::as_ref)
            } else {
                image.records.get(key)
            }
            .ok_or_else(|| problem(StoreErrorKind::Corrupt, "missing visible inventory point"))?;
            if value.len() as u64 > budget.logical_bytes - work.logical_bytes {
                return Ok(InventoryProgress::Deferred);
            }
            before_copy(key, value.len() as u64)?;
            work.logical_bytes += value.len() as u64;
            Ok(InventoryProgress::Point {
                key: key.clone(),
                value: value.clone(),
            })
        })();
        InventoryStep { outcome, work }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::{
        finalization_inventory::{FinalizationInventorySource, InventoryResult},
        Change, MemoryStore, Space, Store, StoreGroup,
    };

    fn key(index: u32) -> PointKey {
        PointKey {
            space: Space::Root,
            key: index.to_be_bytes().to_vec(),
        }
    }

    #[test]
    fn covered_runs_bridge_in_base_order_without_hiding_later_inserts() {
        let base: Records = (0..=8192)
            .step_by(2)
            .map(|id| (key(id), Vec::new()))
            .collect();
        let mut overlay = Overlay::default();
        for id in (2..8192).step_by(4).chain((4..8192).step_by(4).rev()) {
            overlay.edit(&base, &key(id), false);
        }
        assert_eq!(overlay.covered.len(), 1);
        assert_eq!(
            overlay.next(&base, Some(&key(0))),
            Some((&key(8192), false))
        );
        for id in [3, 4096, 8191] {
            overlay.edit(&base, &key(id), true);
        }
        for (bound, expected) in [(0, 3), (3, 4096), (4096, 8191)] {
            assert_eq!(
                overlay.next(&base, Some(&key(bound))),
                Some((&key(expected), true))
            );
        }
        overlay.edit(&base, &key(4096), false);
        assert_eq!(overlay.next(&base, Some(&key(3))), Some((&key(8191), true)));
        assert_eq!(
            overlay.next(&base, Some(&key(8191))),
            Some((&key(8192), false))
        );
        assert_eq!(overlay.next(&base, Some(&key(8192))), None);
    }

    #[test]
    fn arbitrary_sealed_writes_match_an_independent_materialized_view() {
        let base: Records = (0..64).step_by(3).map(|k| (key(k), vec![1])).collect();
        let mut expected: BTreeSet<_> = base.keys().cloned().collect();
        let mut overlay = Overlay::default();
        let mut seed = 42u32;
        for _ in 0..512 {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            let point = key((seed >> 12) % 64);
            let put = seed & 1 == 1;
            overlay.edit(&base, &point, put);
            if put {
                expected.insert(point);
            } else {
                expected.remove(&point);
            }
            for bound in std::iter::once(None).chain((0..64).map(|id| Some(key(id)))) {
                let actual = overlay.next(&base, bound.as_ref()).map(|(k, _)| k);
                let want = expected
                    .range((bound.as_ref().map_or(Unbounded, Excluded), Unbounded))
                    .next();
                assert_eq!(actual, want);
            }
        }
    }

    #[test]
    fn sealed_group_edits_and_framing_respect_exact_allowances() {
        let store = MemoryStore::new();
        let mut group = store.begin(None).unwrap();
        assert_eq!(
            group.finalization_inventory().err().unwrap().kind,
            StoreErrorKind::UnsupportedFormat
        );
        group.select_finalization_cells_format().unwrap();
        group
            .stage_group(&[
                Change::Put(key(1), vec![3; 4096]),
                Change::Put(key(0), vec![2]),
                Change::Delete(key(0)),
            ])
            .unwrap();
        group.begin_delivery().unwrap();
        assert_eq!(
            group.finalization_inventory().err().unwrap().kind,
            StoreErrorKind::Stale
        );
        group.stage(&[Change::Delete(key(1))], &[]).unwrap();
        group.discard_delivery().unwrap();
        let source = group.finalization_inventory().unwrap();
        let exact = Budget {
            record_operations: 6,
            logical_bytes: 1 + 5 * 9 + 4 + 4096,
        };
        for budget in [
            Budget {
                record_operations: exact.record_operations - 1,
                ..exact
            },
            Budget {
                logical_bytes: exact.logical_bytes - 1,
                ..exact
            },
        ] {
            let step = source.next_point(None, budget);
            assert!(matches!(step.outcome.unwrap(), InventoryResult::Deferred));
            assert!(step.work.record_operations <= budget.record_operations);
            assert!(step.work.logical_bytes <= budget.logical_bytes);
        }
        let step = source.next_point(None, exact);
        assert_eq!(step.work, exact);
        let InventoryResult::Point { cursor, value } = step.outcome.unwrap() else {
            panic!()
        };
        assert_eq!(cursor.key(), &key(1));
        assert_eq!(value, vec![3; 4096]);
        assert!(matches!(
            source.next_point(Some(&cursor), exact).outcome.unwrap(),
            InventoryResult::Exhausted
        ));
    }
}
