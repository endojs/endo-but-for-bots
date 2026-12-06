//! Read-only qualification of CLEANUP69-FUEL-1 on a native writer inventory.
//! A measured attempt owns all scratch and never returns edits to the caller.
use super::{
    corrupt, directory_budget, Budget, Fuel, InventoryReader, Projection, ProjectionProgress,
    StoreError, ADVANCING_BUDGET,
};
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
    history: Option<&dyn crate::store::finalization_eligibility::history::HistoryView>,
    budget: u64,
    mut boundary: impl FnMut(ProjectionProgress, u64),
) -> Result<CollectionMeasurement, StoreError> {
    let fuel = Fuel::new(budget);
    let attempt = (|| {
        fuel.unit()?;
        if let Some(view) = history {
            if view.last_collection()? == Some(core::num::NonZeroU64::MAX) {
                return Ok(Some("finalization-collection-ordinal"));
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
        if !scan.rehearse(|_| {})? {
            return Err(corrupt("collection projection has not completed"));
        }
        Ok(None)
    })();
    let remaining = fuel.remaining();
    let accounting = FuelAccounting {
        schedule: ScriptProfile::FinalizationRegistry69.schedule(),
        initial: budget,
        consumed: budget - remaining,
        remaining,
    };
    match attempt {
        Err(_) if fuel.exhausted() => Ok(CollectionMeasurement::FuelExhausted { fuel: accounting }),
        Err(error) => Err(error),
        Ok(Some(resource)) => Ok(CollectionMeasurement::ResourceExhausted {
            resource,
            fuel: accounting,
        }),
        Ok(None) => Ok(CollectionMeasurement::Complete { fuel: accounting }),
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
