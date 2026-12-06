//! Isolate the memory writer’s eligibility history for each attempt. A failed
//! guest call cannot consume a cell in a later delivery.
use super::*;
use crate::store::{
    finalization_eligibility::{history::Removals, Cell, OwnerRange},
    finalization_inventory::trace::prepare_collection,
    memory::{EligibilityBinding, GroupEligibility, MemoryGroup},
    StoreErrorKind,
};

pub(super) struct Index {
    pub(super) owner_seeks: u64,
    binding: EligibilityBinding,
}

impl Index {
    pub(super) fn current(group: &mut MemoryGroup<'_>) -> Result<Self, StoreError> {
        Ok(Self {
            binding: group.current_trial_eligibility()?,
            owner_seeks: 0,
        })
    }

    pub(super) fn bind(group: &mut MemoryGroup<'_>) -> Result<Self, StoreError> {
        Ok(Self {
            binding: group.bind_trial_eligibility()?,
            owner_seeks: 0,
        })
    }

    pub(super) fn check_group(&self, group: &MemoryGroup<'_>) -> Result<(), StoreError> {
        group.check_trial_eligibility(&self.binding)
    }

    pub(super) fn script(
        &mut self,
        group: &mut MemoryGroup<'_>,
        compartment: u64,
        source: &str,
        budget: u64,
    ) -> Result<DeliveryProgress, StoreError> {
        self.attempt(|private| run_script(group, private, compartment, source, budget))
    }

    pub(super) fn collect(
        &mut self,
        group: &mut MemoryGroup<'_>,
        _input: crate::vm::CollectionInput,
        budget: u64,
    ) -> Result<DeliveryProgress, StoreError> {
        self.check_group(group)?;
        let mut state = self.binding.borrow_mut();
        let GroupEligibility { history, undo } = &mut *state;
        let (progress, prepared) = {
            let inventory = group.registration_inventory()?;
            prepare_collection(&inventory, history, budget)?
        };
        let Some(prepared) = prepared else {
            return Ok(progress);
        };
        group.begin_trial_collection(&self.binding)?;
        let result = history.apply_collection_recording(
            prepared.iter().map(|edit| {
                let edit = edit?;
                group.stage_trial_collection(&edit)?;
                Ok(edit)
            }),
            undo,
        );
        if let Err(error) = result {
            if let Err(rollback) = group.discard_delivery() {
                group.fail_group();
                return Err(rollback);
            }
            return Err(error);
        }
        // The completion count was checked before entering the delivery.
        group.finish_delivery()?;
        Ok(progress)
    }
}

pub(super) struct Attempt<'a> {
    binding: &'a EligibilityBinding,
    removals: Removals<'a>,
    owner_seeks: u64,
}

impl Index {
    pub(super) fn attempt(
        &mut self,
        call: impl FnOnce(&mut Attempt<'_>) -> Result<DeliveryProgress, StoreError>,
    ) -> Result<DeliveryProgress, StoreError> {
        let mut state = self.binding.borrow_mut();
        let GroupEligibility { history, undo } = &mut *state;
        let mut attempt = Attempt {
            binding: &self.binding,
            removals: Removals::begin(history),
            owner_seeks: self.owner_seeks,
        };
        let progress = call(&mut attempt)?;
        if matches!(progress, DeliveryProgress::Quiescent { .. }) {
            attempt.removals.seal_into(undo);
            self.owner_seeks = attempt.owner_seeks;
        }
        Ok(progress)
    }
}

impl CurrentIndex<MemoryGroup<'_>> for Attempt<'_> {
    fn check_entry(&self, group: &MemoryGroup<'_>) -> Result<(), StoreError> {
        group.check_trial_eligibility(self.binding)
    }

    fn collection(&mut self, _: &mut MemoryGroup<'_>) -> Result<Option<NonZeroU64>, StoreError> {
        Ok(self.removals.current().collection())
    }

    fn first(
        &mut self,
        _: &mut MemoryGroup<'_>,
        through: Order,
    ) -> Result<Option<Cell>, StoreError> {
        Ok(self
            .removals
            .current()
            .next(None)
            .filter(|cell| cell.order <= through))
    }

    fn next(
        &mut self,
        _: &mut MemoryGroup<'_>,
        range: OwnerRange,
    ) -> Result<Option<Cell>, StoreError> {
        self.owner_seeks += 1;
        Ok(self.removals.current().next_owner(range))
    }

    fn consumed(&mut self, _: &mut MemoryGroup<'_>, cell: Cell) -> Result<(), StoreError> {
        self.removals.remove(cell)
    }
}

#[test]
fn a_disposable_history_cannot_cross_writers_or_be_published() {
    use crate::{
        store::{MemoryStore, NextHead, Publication, Store, FINALIZATION_CELLS_FORMAT},
        vm::create_finalization_cells_compartment,
    };

    let first = MemoryStore::new();
    let second = MemoryStore::new();
    let mut a = first.begin(None).unwrap();
    let mut b = second.begin(None).unwrap();
    create_finalization_cells_compartment(&mut a, 1, &[]).unwrap();
    create_finalization_cells_compartment(&mut b, 1, &[]).unwrap();
    let mut index = Index::bind(&mut a).unwrap();
    assert!(Index::bind(&mut a).is_err());
    assert_eq!(
        index
            .collect(&mut b, crate::vm::CollectionInput, 0)
            .unwrap_err()
            .kind,
        StoreErrorKind::Conflict,
    );
    assert_eq!(
        run(&mut b, &mut index, NonZeroU64::MIN, 2)
            .unwrap_err()
            .kind,
        StoreErrorKind::Conflict,
    );
    assert_eq!(b.completed_inputs(), 0);
    a.begin_delivery().unwrap();
    assert_eq!(
        index
            .collect(&mut a, crate::vm::CollectionInput, 0)
            .unwrap_err()
            .kind,
        StoreErrorKind::Conflict,
    );
    a.discard_delivery().unwrap();

    let publication = a.commit(
        NextHead {
            revision: "private".into(),
            format_version: FINALIZATION_CELLS_FORMAT.into(),
            consumer: Vec::new(),
        },
        &[],
    );
    assert!(
        matches!(publication, Publication::Failed(error) if error.kind == StoreErrorKind::UnsupportedFormat)
    );
    assert!(first.snapshot().unwrap().is_none());
}

#[test]
fn a_failed_collection_install_keeps_the_earlier_clock_and_can_retry() {
    use crate::{
        store::{
            finalization_eligibility::collection_key, memory::MemoryFault, MemoryStore, Store,
        },
        vm::{create_finalization_cells_compartment, CollectionInput},
    };

    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_finalization_cells_compartment(&mut group, 1, &[]).unwrap();
    let mut index = Index::bind(&mut group).unwrap();
    assert!(matches!(
        index
            .collect(&mut group, CollectionInput, u64::MAX)
            .unwrap(),
        DeliveryProgress::Quiescent { .. }
    ));
    let key = collection_key();
    assert_eq!(group.completed_inputs(), 1);
    assert_eq!(
        group.read(std::slice::from_ref(&key)).unwrap(),
        [Some(1_u64.to_be_bytes().to_vec())]
    );

    store.inject_fault(MemoryFault::StageWrite);
    assert!(index
        .collect(&mut group, CollectionInput, u64::MAX)
        .is_err());
    assert_eq!(group.completed_inputs(), 1);
    assert_eq!(
        group.read(std::slice::from_ref(&key)).unwrap(),
        [Some(1_u64.to_be_bytes().to_vec())]
    );

    assert!(matches!(
        index
            .collect(&mut group, CollectionInput, u64::MAX)
            .unwrap(),
        DeliveryProgress::Quiescent { .. }
    ));
    assert_eq!(group.completed_inputs(), 2);
    assert_eq!(
        group.read(&[key]).unwrap(),
        [Some(2_u64.to_be_bytes().to_vec())]
    );
}

#[test]
fn dropping_a_writer_rewinds_sealed_collections_and_consumption() {
    use crate::{
        store::{MemoryStore, Store},
        vm::{CollectionInput, DeliveryProgress},
    };
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    let mut index = super::tests::seed(&mut group);
    let limit = NonZeroU64::MIN;
    assert!(matches!(
        run(&mut group, &mut index, limit, 1_000_000).unwrap(),
        DeliveryProgress::Quiescent { .. }
    ));
    assert!(matches!(
        index
            .collect(&mut group, CollectionInput, 1_000_000)
            .unwrap(),
        DeliveryProgress::Quiescent { .. }
    ));
    {
        let state = index.binding.borrow();
        assert_eq!(state.history.collection(), NonZeroU64::new(2));
        assert!(state.history.next(None).is_some());
    }
    drop(group);
    let state = index.binding.borrow();
    assert_eq!(state.history.collection(), None);
    assert_eq!(state.history.next(None), None);
    assert!(store.snapshot().unwrap().is_none());
}
