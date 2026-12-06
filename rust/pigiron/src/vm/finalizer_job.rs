//! CLEANUP69-CALL-1 and CLEANUP69-DRAIN-1. Qualify ordinary guest dispatch
//! independently of public admission. Native trials bind the current index
//! to the exclusive writer and its independent eligibility history.
mod fixture;
pub(crate) mod native;
#[cfg(test)]
mod tests;

use super::{
    compartment_global, complete_delivery, invalid_code, DeliveryProgress, FuelAccounting, Heap,
    ScriptProfile, Stop, Value, Vm, VmResult,
};
use crate::{
    heap::{finalization_cells as cells, weak},
    store::{
        finalization_eligibility::{
            collection_key, inspect_admission, inspect_with, Cell, CurrentIndex, GroupReader, Job,
            Order, QueryError,
        },
        StoreError, StoreGroup,
    },
};
use core::num::NonZeroU64;

fn query(error: QueryError<StoreError>) -> Stop {
    match error {
        QueryError::Index(error) => Stop::Store(error),
        QueryError::OutsideScope => invalid_code("cleanup seek returned an out-of-range cell"),
    }
}

fn execute<G: StoreGroup>(
    group: &mut G,
    index: &mut impl CurrentIndex<G>,
    limit: NonZeroU64,
    fuel: &mut FuelAccounting,
    profile: ScriptProfile,
) -> VmResult<()> {
    Vm::<G>::debit(fuel, 1)?;
    if Heap::new(group).promise_queue()?.count != 0 {
        return Err(invalid_code("nonempty Promise queue at cleanup entry"));
    }
    let ordinal = group
        .read_bounded(&collection_key(), 8)?
        .as_deref()
        .map(cells::decode_cell_id)
        .transpose()?;
    if index.collection(group)? != ordinal {
        return Err(invalid_code("wrong cleanup eligibility history position"));
    }
    Vm::<G>::debit(fuel, 1)?;
    let through = Order::end_of(ordinal.unwrap_or(NonZeroU64::MAX));
    let first = index.first(group, through)?;
    let job = Job::admit(through, limit, |_| Ok(first)).map_err(query)?;
    let Some((first, job)) = first.zip(job) else {
        return Ok(());
    };
    // Check reciprocal metadata now. The held probe belongs to the charged
    // owner seek and held framing below.
    inspect_admission(first, &mut GroupReader(group))?;

    Vm::<G>::debit(fuel, 1)?;
    let length = group
        .read_finalization_owner_len(job.owner())?
        .ok_or_else(|| invalid_code("missing cleanup owner state"))?;
    let width = cells::callback_width_from_frame(length)?;
    Vm::<G>::debit(fuel, u64::from(width))?;
    let owner_key = cells::owner_state_key(job.owner().into());
    let bytes = group
        .read_bounded(&owner_key, length)?
        .filter(|bytes| bytes.len() == length)
        .ok_or_else(|| invalid_code("cleanup owner state changed after framing"))?;
    let (realm, callback) = cells::decode_owner_state(&bytes)?;
    let callback = weak::canonical_payload(profile, callback)?;
    let global =
        compartment_global(group, realm)?.ok_or_else(|| invalid_code("missing cleanup realm"))?;
    let mut heap = Heap::new(group);
    // A nested guest call or FIFO reaction can unregister a pending cell.
    // The next selection must observe the same view as those edits.
    heap.cleanup_index = Some(index);
    let mut vm = Vm::without_script(heap, realm, global, profile, *fuel);
    let completion = vm.invoke_finalizers(job, first, &callback);
    let result = vm.drain_promise_delivery(completion);
    *fuel = vm.fuel;
    result.map(|_| ())
}

impl<G: StoreGroup> Vm<'_, G> {
    fn invoke_finalizers(
        &mut self,
        mut job: Job,
        first: Cell,
        callback: &Value,
    ) -> VmResult<Value> {
        if !self.is_callable(callback)? {
            return Err(invalid_code("invalid saved registry callback"));
        }
        let mut first = Some(first);
        while job.remaining() != 0 {
            self.charge(1)?;
            let selection = job
                .next(|range| self.heap.next_eligible(range))
                .map_err(query)?;
            if let Some(expected) = first.take() {
                if selection.map(|(cell, _)| cell) != Some(expected) {
                    return Err(invalid_code("vat and owner cleanup seeks disagree"));
                }
            }
            let Some((cell, next)) = selection else {
                break;
            };
            self.charge(1)?;
            let companions = inspect_with(cell, &mut GroupReader(self.heap.group()))?;
            self.charge(companions.held_width as u64)?;
            let bytes = self
                .heap
                .group()
                .read_bounded(&companions.held, companions.held_width)?
                .ok_or_else(|| invalid_code("missing selected held value"))?;
            let held = weak::canonical_payload(
                self.profile,
                cells::decode_held(&bytes, companions.held_width)?,
            )?;
            self.charge(1)?;
            self.heap.group().stage(&companions.into_deletions(), &[])?;
            self.heap.consume_eligible(cell)?;
            job = next;
            self.charge(1)?;
            self.call(&Value::Undefined, callback, &[held])?;
        }
        Ok(Value::Undefined)
    }
}

#[cfg(test)]
fn run(
    group: &mut crate::store::memory::MemoryGroup<'_>,
    index: &mut fixture::Index,
    limit: NonZeroU64,
    budget: u64,
) -> Result<DeliveryProgress, StoreError> {
    index.attempt(|private| {
        run_attempt(
            group,
            private,
            super::CleanupDeliveryInput {
                callback_limit: limit.get(),
            },
            budget,
        )
    })
}

// Ordinary Script execution uses its normal grant, fuel and FIFO drain.
// Unregister must see the same pending cells as the next cleanup call.
fn run_script<G: StoreGroup>(
    group: &mut G,
    index: &mut impl CurrentIndex<G>,
    compartment: u64,
    source: &str,
    budget: u64,
) -> Result<DeliveryProgress, StoreError> {
    run_script_observed(group, index, compartment, source, budget, |_| {})
}

// The conformance adapter observes the same attempt, including its history
// rollback and FIFO drain. Consumer deliveries discard the Script completion.
fn run_script_observed<G: StoreGroup>(
    group: &mut G,
    index: &mut impl CurrentIndex<G>,
    compartment: u64,
    source: &str,
    budget: u64,
    observe: impl FnOnce(Option<Result<Value, super::GuestAbrupt>>),
) -> Result<DeliveryProgress, StoreError> {
    index.check_entry(group)?;
    let profile = crate::program_wire::execution_profile(group)?;
    if profile != ScriptProfile::FinalizationRegistry69 {
        return Err(crate::store::incompatible_format());
    }
    let result =
        super::execute_granted_delivery(group, compartment, source, budget, profile, |group| {
            let mut heap = Heap::new(group);
            heap.cleanup_index = Some(index);
            heap
        });
    if result.is_err() {
        group.fail_group();
    }
    result.map(|(progress, completion)| {
        observe(completion);
        progress
    })
}

fn run_attempt<G: StoreGroup>(
    group: &mut G,
    index: &mut impl CurrentIndex<G>,
    input: super::CleanupDeliveryInput,
    budget: u64,
) -> Result<DeliveryProgress, StoreError> {
    index.check_entry(group)?;
    let profile = crate::program_wire::execution_profile(group)?;
    if !matches!(
        profile,
        ScriptProfile::FinalizationRegistry68 | ScriptProfile::FinalizationRegistry69
    ) {
        return Err(crate::store::incompatible_format());
    }
    let Some(limit) = input.limit() else {
        return Ok(DeliveryProgress::Rejected);
    };
    let mut fuel = FuelAccounting {
        schedule: ScriptProfile::FinalizationRegistry69.schedule(),
        initial: budget,
        consumed: 0,
        remaining: budget,
    };
    group.begin_delivery()?;
    let result = execute(group, index, limit, &mut fuel, profile);
    // Once execution has begun, a store or VM failure cannot leave a
    // half-consumed delivery available to the next caller. Ordinary fuel
    // and resource refusal already discard only the current input.
    complete_delivery(group, fuel, result.map(|()| None), true)
        .map(|(progress, _)| progress)
        .inspect_err(|_| group.fail_group())
}
