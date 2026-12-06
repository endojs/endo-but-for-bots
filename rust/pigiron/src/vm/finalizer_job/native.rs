//! CLEANUP69-INPUT-1 and CLEANUP69-ATTEMPT-1. The native entry points
//! acquire the writer's history internally. A caller cannot submit a
//! locator, lend a different writer's index or request a diagnostic tuple.
use super::{fixture::Index, run_attempt, DeliveryProgress, ScriptProfile, StoreError, StoreGroup};
use crate::{
    store::{incompatible_format, memory::MemoryGroup},
    vm::{CleanupDeliveryInput, CollectionInput},
};

type Outcome = Result<DeliveryProgress, StoreError>;

/// Internal StoreGroup dispatch for an admitted native writer.
pub enum Input<'a> {
    Script {
        compartment: u64,
        source: &'a str,
    },
    #[cfg(all(feature = "native-finalization", feature = "conformance-cli"))]
    Evaluate {
        compartment: u64,
        source: &'a str,
        completion: &'a mut Option<crate::vm::Evaluation>,
    },
    Collect(CollectionInput),
    Cleanup(CleanupDeliveryInput),
}

pub(crate) trait NativeWriter: StoreGroup {
    fn execute_input(&mut self, input: Input<'_>, budget: u64) -> Outcome;
}

impl NativeWriter for MemoryGroup<'_> {
    fn execute_input(&mut self, input: Input<'_>, budget: u64) -> Outcome {
        let mut index = Index::current(self)?;
        match input {
            Input::Script {
                compartment,
                source,
            } => index.script(self, compartment, source, budget),
            #[cfg(all(feature = "native-finalization", feature = "conformance-cli"))]
            Input::Evaluate {
                compartment,
                source,
                completion,
            } => index.attempt(|view| {
                super::run_script_observed(self, view, compartment, source, budget, |result| {
                    *completion = result.map(crate::vm::evaluation);
                })
            }),
            Input::Collect(request) => index.collect(self, request, budget),
            Input::Cleanup(request) => {
                index.attempt(|view| run_attempt(self, view, request, budget))
            }
        }
    }
}

#[cfg(feature = "native-sqlite")]
impl NativeWriter for crate::sqlite::SqliteGroup<'_> {
    fn execute_input(&mut self, input: Input<'_>, budget: u64) -> Outcome {
        let mut index = crate::sqlite::CleanupIndex::current(self)?;
        match input {
            Input::Script {
                compartment,
                source,
            } => super::run_script(self, &mut index, compartment, source, budget),
            #[cfg(all(feature = "native-finalization", feature = "conformance-cli"))]
            Input::Evaluate {
                compartment,
                source,
                completion,
            } => super::run_script_observed(
                self,
                &mut index,
                compartment,
                source,
                budget,
                |result| {
                    *completion = result.map(crate::vm::evaluation);
                },
            ),
            Input::Collect(request) => index.collect(self, request, budget),
            Input::Cleanup(request) => run_attempt(self, &mut index, request, budget),
        }
    }
}

pub(crate) fn dispatch(group: &mut impl NativeWriter, input: Input<'_>, budget: u64) -> Outcome {
    // Binding a historical writer for a disposable diagnostic changes its
    // publication rights. Reject it before even looking up a binding.
    if crate::program_wire::execution_profile(group)? != ScriptProfile::FinalizationRegistry69 {
        return Err(incompatible_format());
    }
    group.execute_input(input, budget).inspect_err(|error| {
        // A failed source proof cannot authorize later inputs or publication.
        // An entry conflict, by contrast, preserves the active delivery.
        if error.kind == crate::store::StoreErrorKind::Corrupt {
            group.fail_group();
        }
    })
}

#[cfg(test)]
pub(super) fn run_collection(
    group: &mut impl NativeWriter,
    input: CollectionInput,
    budget: u64,
) -> Outcome {
    dispatch(group, Input::Collect(input), budget)
}

#[cfg(test)]
pub(super) fn run_cleanup_delivery(
    group: &mut impl NativeWriter,
    input: CleanupDeliveryInput,
    budget: u64,
) -> Outcome {
    dispatch(group, Input::Cleanup(input), budget)
}

#[cfg(test)]
pub(super) fn run_script_delivery(
    group: &mut impl NativeWriter,
    compartment: u64,
    source: &str,
    budget: u64,
) -> Outcome {
    dispatch(
        group,
        Input::Script {
            compartment,
            source,
        },
        budget,
    )
}
