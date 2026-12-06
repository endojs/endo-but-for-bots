//! CLEANUP69-FUEL-1 on a native writer inventory. Public measurement drops
//! the prepared stream. Only an exclusive writer attempt can install it.
use super::collection::PreparedEdits;
use super::{
    corrupt, directory_budget, Budget, Fuel, InventoryReader, Projection, ProjectionProgress,
    StoreError, ADVANCING_BUDGET,
};
use crate::store::finalization_eligibility::history::HistoryView;
use crate::{
    compiler::ScriptProfile,
    store::{finalization_inventory::CollectionMeasurement, memory::MemoryFinalizationInventory},
    vm::FuelAccounting,
};

impl MemoryFinalizationInventory<'_> {
    /// Measure a hypothetical first collection on this exact writer view.
    /// No delivery starts and no GC ordinal, edits or outputs are staged.
    pub fn measure_collection(&self, budget: u64) -> Result<CollectionMeasurement, StoreError> {
        measure(self, None, budget, |_, _| {})
    }
}

#[cfg(feature = "native-sqlite")]
impl crate::sqlite::SqliteFinalizationInventory<'_> {
    /// Measure a hypothetical first collection on this exact writer view.
    /// No delivery starts and no GC ordinal, edits or outputs are staged.
    pub fn measure_collection(&self, budget: u64) -> Result<CollectionMeasurement, StoreError> {
        measure(self, None, budget, |_, _| {})
    }
}

pub(crate) fn measure(
    source: &impl InventoryReader,
    history: Option<&dyn HistoryView>,
    budget: u64,
    boundary: impl FnMut(ProjectionProgress, u64),
) -> Result<CollectionMeasurement, StoreError> {
    prepare(source, history, budget, boundary).map(|(measurement, _)| measurement)
}

#[cfg(test)]
pub(crate) fn prepare_collection(
    source: &impl InventoryReader,
    history: &dyn HistoryView,
    budget: u64,
) -> Result<(crate::vm::DeliveryProgress, Option<PreparedEdits>), StoreError> {
    use crate::vm::DeliveryProgress;
    let (measurement, edits) = prepare(source, Some(history), budget, |_, _| {})?;
    let progress = match measurement {
        CollectionMeasurement::Complete { fuel } => DeliveryProgress::Quiescent { fuel },
        CollectionMeasurement::FuelExhausted { fuel } => DeliveryProgress::FuelExhausted { fuel },
        CollectionMeasurement::ResourceExhausted { resource, fuel } => {
            DeliveryProgress::ResourceExhausted { resource, fuel }
        }
    };
    Ok((progress, edits))
}

fn prepare(
    source: &impl InventoryReader,
    history: Option<&dyn HistoryView>,
    budget: u64,
    mut boundary: impl FnMut(ProjectionProgress, u64),
) -> Result<(CollectionMeasurement, Option<PreparedEdits>), StoreError> {
    let fuel = Fuel::new(budget);
    let attempt = (|| {
        fuel.unit()?;
        if let Some(view) = history {
            if view.last_collection()? == Some(core::num::NonZeroU64::MAX) {
                return Ok(None);
            }
        }
        let mut scan = Projection::with_fuel(source, fuel.clone())?;
        scan.verification.history = history;
        loop {
            let phase = scan.phase;
            boundary(phase, budget - fuel.remaining());
            if phase == ProjectionProgress::Complete {
                break;
            }
            let grant = advancing_grant(&scan)?;
            if scan.advance(grant).outcome? == ProjectionProgress::Deferred {
                return Err(corrupt("insufficient internal collection grant"));
            }
        }
        let edits = scan
            .prepare_edits()?
            .ok_or_else(|| corrupt("collection projection has not completed"))?;
        Ok(Some(edits))
    })();
    let remaining = fuel.remaining();
    let accounting = FuelAccounting {
        schedule: ScriptProfile::FinalizationRegistry69.schedule(),
        initial: budget,
        consumed: budget - remaining,
        remaining,
    };
    match attempt {
        Err(_) if fuel.exhausted() => Ok((
            CollectionMeasurement::FuelExhausted { fuel: accounting },
            None,
        )),
        Err(error) => Err(error),
        Ok(None) => Ok((
            CollectionMeasurement::ResourceExhausted {
                resource: "finalization-collection-ordinal",
                fuel: accounting,
            },
            None,
        )),
        Ok(Some(edits)) => Ok((
            CollectionMeasurement::Complete { fuel: accounting },
            Some(edits),
        )),
    }
}

// Bound each step by one visible point, one verified relationship or one
// marker transition. During inventory the next point's width is unknown.
// Its full logical payload must fit the fuel balance before the adapter
// copies it. A byte grant is an allowance, never a buffer allocation.
fn advancing_grant(scan: &Projection<'_>) -> Result<Budget, StoreError> {
    let plus_control = |base: Budget| Budget {
        record_operations: base.record_operations + 1,
        logical_bytes: base.logical_bytes + 1,
    };
    match scan.phase {
        ProjectionProgress::Inventory => {
            let bound = directory_budget(0, 0).ok_or_else(|| corrupt("missing directory bound"))?;
            Ok(Budget {
                record_operations: bound.record_operations + 1,
                logical_bytes: u64::MAX,
            })
        }
        ProjectionProgress::Checking => {
            let bounds = &scan.verification.grant;
            Projection::advancing_budget(bounds.max_key, bounds.max_value)
                .ok_or_else(|| corrupt("collection verification bound overflow"))
        }
        ProjectionProgress::Marking => Ok(plus_control(ADVANCING_BUDGET)),
        _ => Err(corrupt("unexpected metered projection phase")),
    }
}

#[cfg(test)]
mod tests;
