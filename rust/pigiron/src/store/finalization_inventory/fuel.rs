//! CLEANUP69-FUEL-1. All phases of a single exclusive attempt share this
//! logical balance. Physical I/O allowances and the GC ordinal are separate.
use std::sync::{
    atomic::{AtomicBool, AtomicU64, Ordering::Relaxed},
    Arc,
};

use crate::store::{problem, StoreError, StoreErrorKind};

// Retain Send/Sync on otherwise transferable marker workspaces. Handles to
// the balance never escape the private, serial collection driver.
struct Balance {
    remaining: AtomicU64,
    exhausted: AtomicBool,
    #[cfg(test)]
    transcript: Option<std::sync::Mutex<Vec<u64>>>,
}

/// Default is the existing unmetered path for independent host diagnostics.
/// It is distinct from a metered attempt with a zero or maximum budget.
#[derive(Clone, Default)]
pub(crate) struct Fuel(Option<Arc<Balance>>);

/// Read-only qualification result. No state or input position was committed.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CollectionMeasurement {
    Complete {
        fuel: crate::vm::FuelAccounting,
    },
    FuelExhausted {
        fuel: crate::vm::FuelAccounting,
    },
    ResourceExhausted {
        resource: &'static str,
        fuel: crate::vm::FuelAccounting,
    },
}

impl Fuel {
    pub(crate) fn enabled(&self) -> bool {
        self.0.is_some()
    }

    pub(crate) fn new(budget: u64) -> Self {
        Self(Some(Arc::new(Balance {
            remaining: AtomicU64::new(budget),
            exhausted: AtomicBool::new(false),
            #[cfg(test)]
            transcript: None,
        })))
    }

    #[cfg(test)]
    pub(super) fn recording(budget: u64) -> Self {
        let mut fuel = Self::new(budget);
        let balance = Arc::get_mut(fuel.0.as_mut().unwrap()).unwrap();
        balance.transcript = Some(std::sync::Mutex::default());
        fuel
    }

    #[cfg(test)]
    pub(super) fn debits(&self) -> Vec<u64> {
        let balance = self.0.as_ref().unwrap();
        let trace = balance.transcript.as_ref().unwrap();
        trace.lock().unwrap().clone()
    }

    pub(crate) fn remaining(&self) -> u64 {
        self.0
            .as_ref()
            .map_or(0, |state| state.remaining.load(Relaxed))
    }

    pub(crate) fn exhausted(&self) -> bool {
        self.0
            .as_ref()
            .is_some_and(|state| state.exhausted.load(Relaxed))
    }

    pub(crate) fn unit(&self) -> Result<(), StoreError> {
        self.payload(1)
    }

    pub(crate) fn payload(&self, width: u64) -> Result<(), StoreError> {
        let mut probe = self.probe();
        probe.debit(width)?;
        probe.commit();
        Ok(())
    }

    pub(super) fn probe(&self) -> Probe<'_> {
        Probe {
            state: self.0.as_deref(),
            remaining: self.remaining(),
            #[cfg(test)]
            charges: Vec::new(),
        }
    }
}

/// A single serial directory operation may defer after reading its point.
/// Check every debit before doing the work, keeping the debits local until
/// the operation accepts its result or fails. No other handle spends fuel
/// during this operation. A deferred read drops its uncommitted balance.
pub(super) struct Probe<'a> {
    state: Option<&'a Balance>,
    remaining: u64,
    #[cfg(test)]
    charges: Vec<u64>,
}

impl Probe<'_> {
    pub(super) fn debit(&mut self, width: u64) -> Result<(), StoreError> {
        let Some(state) = self.state else {
            return Ok(());
        };
        if state.exhausted.load(Relaxed) || !pigiron_fuel_balance::debit(&mut self.remaining, width)
        {
            state.exhausted.store(true, Relaxed);
            // Only this private flag identifies exhaustion to the driver.
            return Err(problem(
                StoreErrorKind::Conflict,
                "collection fuel exhausted",
            ));
        }
        #[cfg(test)]
        if state.transcript.is_some() {
            self.charges.push(width);
        }
        Ok(())
    }

    pub(super) fn commit(self) {
        if let Some(state) = self.state {
            state.remaining.store(self.remaining, Relaxed);
            #[cfg(test)]
            if let Some(trace) = &state.transcript {
                trace.lock().unwrap().extend(self.charges);
            }
        }
    }
}

#[test]
fn a_refused_width_preserves_balance_and_stops_all_scratch_handles() {
    let fuel = Fuel::new(u64::MAX);
    let other = fuel.clone();
    other.unit().unwrap();
    assert!(fuel.payload(u64::MAX).is_err());
    assert_eq!(other.remaining(), u64::MAX - 1);
    assert!(other.exhausted());
    assert!(other.unit().is_err());
    assert_eq!(fuel.remaining(), u64::MAX - 1);
    let exact = Fuel::new(u64::MAX);
    exact.payload(u64::MAX).unwrap();
    assert!(!exact.exhausted());
    assert_eq!(exact.remaining(), 0);
    assert!(exact.unit().is_err());
}
