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
    prepare(source, history, Fuel::new(budget), boundary).map(|(measurement, _)| measurement)
}

#[cfg(any(test, feature = "native-finalization"))]
pub(crate) fn prepare_collection(
    source: &impl InventoryReader,
    history: &dyn HistoryView,
    budget: u64,
) -> Result<(crate::vm::DeliveryProgress, Option<PreparedEdits>), StoreError> {
    use crate::vm::DeliveryProgress;
    let (measurement, edits) = prepare(source, Some(history), Fuel::new(budget), |_, _| {})?;
    let progress = match measurement {
        CollectionMeasurement::Complete { fuel } => DeliveryProgress::Quiescent { fuel },
        CollectionMeasurement::FuelExhausted { fuel } => DeliveryProgress::FuelExhausted { fuel },
        CollectionMeasurement::ResourceExhausted { resource, fuel } => {
            DeliveryProgress::ResourceExhausted { resource, fuel }
        }
    };
    Ok((progress, edits))
}

pub(super) fn prepare(
    source: &impl InventoryReader,
    history: Option<&dyn HistoryView>,
    fuel: Fuel,
    mut boundary: impl FnMut(ProjectionProgress, u64),
) -> Result<(CollectionMeasurement, Option<PreparedEdits>), StoreError> {
    let budget = fuel.remaining();
    let attempt = (|| {
        fuel.unit()?;
        if let Some(view) = history {
            if view.last_collection()? == Some(core::num::NonZeroU64::MAX) {
                return Ok(None);
            }
        }
        let mut scan = Projection::with_fuel(source, fuel.clone(), history)?;
        let mut inventory = initial_inventory_grant()?;
        loop {
            let phase = scan.phase;
            boundary(phase, budget - fuel.remaining());
            if phase == ProjectionProgress::Complete {
                break;
            }
            if phase == ProjectionProgress::Inventory {
                // A wider key in another partition can require a larger seek
                // before we even know which point will win. Keep the cursor,
                // scheduler boundary and fuel unchanged across private retries.
                while scan.advance(inventory).outcome? == ProjectionProgress::Deferred {
                    inventory = wider(inventory)?;
                }
            } else if scan.advance(advancing_grant(&scan)?).outcome? == ProjectionProgress::Deferred
            {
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

// Neither the largest key in the merged partitions nor the next body's
// width is known before inventory. One fixed operation grant covers all
// adapters. The byte grant is a ceiling, never a buffer allocation.
fn initial_inventory_grant() -> Result<Budget, StoreError> {
    let minimum = directory_budget(0, 0).ok_or_else(|| corrupt("missing directory bound"))?;
    Ok(plus_control(minimum))
}

fn wider(grant: Budget) -> Result<Budget, StoreError> {
    let logical_bytes = grant.logical_bytes.saturating_mul(2);
    if logical_bytes <= grant.logical_bytes {
        return Err(corrupt("inventory step exceeds representable I/O grant"));
    }
    Ok(Budget {
        logical_bytes,
        ..grant
    })
}

// Only used with the fixed marker and minimum directory bounds.
fn plus_control(base: Budget) -> Budget {
    Budget {
        record_operations: base.record_operations + 1,
        logical_bytes: base.logical_bytes + 1,
    }
}

fn advancing_grant(scan: &Projection<'_>) -> Result<Budget, StoreError> {
    match scan.phase {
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
