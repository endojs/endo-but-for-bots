//! CLEANUP69-CALL-1 and CLEANUP69-DRAIN-1. Qualify ordinary guest dispatch
//! independently of admission. Only the unpublished test fixture supplies a
//! current index until the successor writer and authenticated history exist.
mod fixture;
mod tests;

use super::{
    compartment_global, complete_delivery, invalid_code, DeliveryProgress, FuelAccounting, Heap,
    ScriptProfile, Stop, Value, Vm, VmResult,
};
use crate::{
    heap::{finalization_cells as cells, weak},
    store::{
        finalization_eligibility::{
            collection_key, inspect_with, CurrentIndex, GroupReader, Job, Order, QueryError,
        },
        PrecopyRead, StoreError, StoreGroup,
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
    let job = Job::admit(through, limit, |bound| {
        let first = index.first(group, bound)?;
        if let Some(cell) = first {
            inspect_with(cell, &mut GroupReader(group))?;
        }
        Ok(first)
    })
    .map_err(query)?;
    let Some(job) = job else {
        return Ok(());
    };

    Vm::<G>::debit(fuel, 1)?;
    let owner_key = cells::owner_state_key(job.owner().into());
    let record =
        group.read_bounded_with_probe(&owner_key, cells::MAX_OWNER_STATE_BYTES, &mut |point| {
            let header = cells::MAX_OWNER_STATE_BYTES - cells::MAX_TARGET_BYTES;
            let width = point
                .len()
                .checked_sub(header)
                .filter(|n| *n > 0)
                .ok_or_else(|| super::corrupt("short cleanup owner state"))?;
            Ok(Vm::<G>::debit(fuel, width as u64).is_ok())
        })?;
    let bytes = match record {
        PrecopyRead::Present(bytes) => bytes,
        PrecopyRead::Missing => return Err(invalid_code("missing cleanup owner state")),
        PrecopyRead::Refused => return Err(Stop::Fuel),
    };
    let (realm, callback) = cells::decode_owner_state(&bytes)?;
    let callback = weak::canonical_payload(profile, callback)?;
    let global =
        compartment_global(group, realm)?.ok_or_else(|| invalid_code("missing cleanup realm"))?;
    let mut heap = Heap::new(group);
    // A nested guest call or FIFO reaction can unregister a pending cell.
    // The next selection must observe the same view as those edits.
    heap.cleanup_index = Some(index);
    let mut vm = Vm::without_script(heap, realm, global, profile, *fuel);
    let completion = vm.invoke_finalizers(job, &callback);
    let result = vm.drain_promise_delivery(completion);
    *fuel = vm.fuel;
    result.map(|_| ())
}

impl<G: StoreGroup> Vm<'_, G> {
    fn invoke_finalizers(&mut self, mut job: Job, callback: &Value) -> VmResult<Value> {
        if !self.is_callable(callback)? {
            return Err(invalid_code("invalid saved registry callback"));
        }
        while job.remaining() != 0 {
            self.charge(1)?;
            let Some((cell, next)) = job
                .next(|range| self.heap.next_eligible(range))
                .map_err(query)?
            else {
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
    result.map(|(progress, _)| progress)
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
    let (progress, _) = complete_delivery(group, fuel, result.map(|()| None), true)?;
    Ok(progress)
}
