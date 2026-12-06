//! Meter checks and fallible admission for temporary allocations.
use super::*;

/// The bytes one scratch element is charged against the chunk ceiling.
///
/// Whether an admission fits decides whether a crank halts `HeapExhausted`,
/// so the charge is consensus state and must not follow the host pointer
/// width as `size_of::<T>()` does (`usize`, tuples holding it). Each element
/// type declares a fixed charge (its audited 64-bit layout), and a 64-bit
/// build asserts the constant still equals that layout.
pub(crate) trait ScratchElement {
    const CHARGE: usize;
}

macro_rules! scratch_element {
    ($($t:ty => $n:expr),* $(,)?) => {$(
        impl crate::interp::admission::ScratchElement for $t {
            const CHARGE: usize = $n;
        }
        #[cfg(target_pointer_width = "64")]
        const _: () = assert!(std::mem::size_of::<$t>() == $n);
    )*};
}
pub(crate) use scratch_element;

scratch_element! {
    u8 => 1,
    u16 => 2,
    u32 => 4,
    i32 => 4,
    f64 => 8,
    usize => 8,
    Slot => 24,
    (i32, i32) => 8,
    (Slot, usize, usize) => 40,
    (char, u8) => 8,
    ReadKey => 8,
    (ReadKey, Slot) => 32,
    (ReadKey, usize) => 16,
    (u16, OrdinaryDescriptor) => 88,
    (ReadKey, OrdinaryDescriptor) => 88,
    (u32, Slot) => 32,
    (Slot, Slot) => 48,
    Option<Slot> => 24,
    Option<crate::value::SlotIndex> => 8,
    Vec<u16> => 24,
    // Side storage (`crate::side_storage`), charged by capacity class while
    // its table holds it.
    crate::bulk::CollEntry => 56,
    Option<CollKey> => 16,
    (CollKey, usize) => 24,
    (usize, usize, bool) => 24,
    (Slot, Vec<Slot>) => 48,
}

impl Interp {
    /// A loop-closing metering check (`mxCheckMeter`). Consults the host
    /// when one is installed; a fresh, never-armed machine (the default
    /// the differential harness uses) keeps running. Adds nothing to
    /// `meterIndex`.
    ///
    /// Fail-closed: a meter that is ARMED
    /// (`interval != 0`, which a snapshot carries) but has no host
    /// attached — a restored machine whose embedder skipped every arm
    /// form — aborts at its first check point instead of running
    /// unbounded while reporting itself metered. The host callback
    /// cannot travel in a snapshot, so the only correct resume of an
    /// armed machine reattaches one; anything else is a configuration
    /// error, and the run halts [`Halt::MeterAbort`] rather than
    /// silently disabling the bound the snapshot says is in force. The
    /// rule fires only where checks fire: a crank with no loop-closing
    /// point (straight-line code) still completes on such a machine,
    /// exactly as an armed crank the host never refuses would.
    #[inline]
    pub(super) fn check_meter(&mut self) -> MeterCheck {
        if let Some(delivery) = &mut self.meter.delivery {
            return delivery.check();
        }
        match self.meter_host.as_mut() {
            Some(host) => self.meter.check(host),
            None if self.meter.is_armed() => MeterCheck::Abort,
            None => MeterCheck::Continue,
        }
    }

    /// Admission inside a built-in, including the restored/armed/no-host
    /// fail-closed case. Call before allocating or doing the charged work.
    pub(super) fn charge_and_check(&mut self, raw: u64) -> Result<(), Step> {
        if self.meter.delivery.is_some() {
            self.meter.tick_raw(raw);
            return match self.check_meter() {
                MeterCheck::Continue => Ok(()),
                MeterCheck::Abort => Err(Step::Host(Halt::MeterAbort)),
            };
        }
        let check = match self.meter_host.as_mut() {
            Some(host) => self.meter.charge_and_check(raw, host),
            None if self.meter.is_armed() => MeterCheck::Abort,
            None => self.meter.charge_and_check(raw, &mut |_| true),
        };
        if check == MeterCheck::Abort {
            return Err(Step::Host(Halt::MeterAbort));
        }
        if self.step_limit != u64::MAX {
            self.charge_bounded_native_work(raw)?;
        }
        Ok(())
    }

    /// A bounded run's built-in work, counted at the check points where a
    /// meter host would see it. A built-in's loop dispatches nothing, so the
    /// dispatch loop's two guards cannot stop it; they are applied here
    /// instead. The work may charge what `step_limit` dispatches would
    /// ([`CODE_METERING`](crate::meter::CODE_METERING) each), and the run
    /// halts with [`Halt::StepLimit`] past that or at the bounded live-slot
    /// ceiling, as the dispatch loop does.
    ///
    /// Each check point counts as at least one built-in step
    /// ([`BUILTIN_METERING`](crate::meter::BUILTIN_METERING)), since some
    /// loops charge a single raw unit per step of work. A built-in that
    /// prepays its work halts here when the prepayment exceeds what remains,
    /// before it validates the request, as an armed host would refuse it.
    pub(super) fn charge_bounded_native_work(&mut self, raw: u64) -> Result<(), Step> {
        self.bounded_native_raw = self
            .bounded_native_raw
            .saturating_add(raw.max(crate::meter::BUILTIN_METERING));
        if self.bounded_native_raw >= self.step_limit.saturating_mul(crate::meter::CODE_METERING)
            || self.slots.live_count() >= BOUNDED_RUN_SLOT_CEILING
        {
            return Err(Step::Host(Halt::StepLimit(self.n_dispatched)));
        }
        Ok(())
    }

    pub(super) fn charge_builtin_work(&mut self, count: u64) -> Result<(), Step> {
        if let Some(delivery) = self.meter.delivery.as_mut() {
            return Self::charge_delivery_builtin_work(delivery, count);
        }
        let raw = count
            .checked_mul(crate::meter::BUILTIN_METERING)
            .ok_or(Step::Host(Halt::MeterAbort))?;
        self.charge_and_check(raw)
    }

    /// Settle work while a native cursor borrows a different interpreter field.
    pub(super) fn charge_delivery_builtin_work(
        delivery: &mut delivery::DeliveryRuntime,
        count: u64,
    ) -> Result<(), Step> {
        let raw = count
            .checked_mul(crate::meter::BUILTIN_METERING)
            .ok_or(Step::Host(Halt::MeterAbort))?;
        delivery.charge(u128::from(raw));
        match delivery.check() {
            MeterCheck::Continue => Ok(()),
            MeterCheck::Abort => Err(Step::Host(Halt::MeterAbort)),
        }
    }

    pub(super) fn charge_chunk_work(&mut self, bytes: u64) -> Result<(), Step> {
        let aligned = bytes
            .checked_add(ironhorse_meter::CHUNK_ALIGNMENT - 1)
            .map(|n| n & !(ironhorse_meter::CHUNK_ALIGNMENT - 1))
            .and_then(|n| n.checked_add(ironhorse_meter::CHUNK_HEADER_BYTES))
            .and_then(|n| n.checked_mul(crate::meter::CHUNK_ALLOCATION_METERING))
            .ok_or(Step::Host(Halt::MeterAbort))?;
        self.charge_and_check(aligned)
    }

    /// Bound and prepay a UTF-16 result before its scratch buffer is created.
    /// The format ceiling is independent of the configurable heap policy.
    /// Finish with `new_reserved_string_units`, so the charge is paid once.
    pub(super) fn reserve_units(&mut self, units: u64) -> Result<usize, Step> {
        self.reserve_units_growth(0, units)
    }

    /// Grow an already prepaid string result, charging only the additional
    /// chunk cost. Every previous unit is still present in the result.
    pub(super) fn reserve_units_growth(
        &mut self,
        previous: u64,
        units: u64,
    ) -> Result<usize, Step> {
        if units > 0x7fff_ffff {
            return Err(self.catchable_range_error_msg("result too large".into()));
        }
        let units = units as usize;
        if !self.chunks.can_allocate(units * 2) {
            return Err(Step::Host(Halt::HeapExhausted));
        }
        let charge = |length: u64| {
            if length == 0 {
                0
            } else {
                string_chunk_cost(length)
            }
        };
        self.charge_and_check(charge(units as u64) - charge(previous))?;
        Ok(units)
    }

    /// Extend a string output only after admitting its complete new size.
    pub(super) fn extend_reserved_units<T: Copy + ScratchElement>(
        &mut self,
        output: &mut Vec<T>,
        addition: &[T],
    ) -> Result<(), Step> {
        let length = output
            .len()
            .checked_add(addition.len())
            .ok_or(Step::Host(Halt::HeapExhausted))?;
        let bytes = length
            .checked_mul(T::CHARGE)
            .ok_or(Step::Host(Halt::HeapExhausted))?;
        if !self.chunks.can_allocate(bytes) {
            return Err(Step::Host(Halt::HeapExhausted));
        }
        self.reserve_units_growth(output.len() as u64, length as u64)?;
        output
            .try_reserve(addition.len())
            .map_err(|_| Step::Host(Halt::HostAllocationFailed))?;
        output.extend_from_slice(addition);
        Ok(())
    }

    /// Bound an unmetered temporary by the heap profile before reserving it.
    /// Its caller prepays the operation's existing work charge first.
    pub(super) fn reserve_scratch<T: ScratchElement>(
        &mut self,
        capacity: usize,
    ) -> Result<Vec<T>, Step> {
        self.admit_scratch::<T>(capacity)?;
        Self::reserved_vec(capacity)
    }

    /// Admit new element-wise scratch work, charged once before collecting it.
    /// Unlike `reserve_scratch`, the caller has no existing prepaid loop cost.
    pub(super) fn reserve_work_scratch<T: ScratchElement>(
        &mut self,
        capacity: usize,
    ) -> Result<Vec<T>, Step> {
        self.admit_scratch::<T>(capacity)?;
        let raw = (capacity as u64)
            .checked_mul(crate::meter::BUILTIN_METERING)
            .ok_or(Step::Host(Halt::MeterAbort))?;
        self.charge_and_check(raw)?;
        Self::reserved_vec(capacity)
    }

    /// Bound each output expansion before copying, including `$` substitutions
    /// whose expansion can be much larger than the replacement template.
    pub(super) fn extend_work_scratch<T: Copy + ScratchElement>(
        &mut self,
        output: &mut Vec<T>,
        addition: &[T],
    ) -> Result<(), Step> {
        let length = output
            .len()
            .checked_add(addition.len())
            .ok_or(Step::Host(Halt::HeapExhausted))?;
        self.admit_scratch::<T>(length)?;
        let charge = (addition.len() as u64)
            .checked_mul(crate::meter::BUILTIN_METERING)
            .ok_or(Step::Host(Halt::MeterAbort))?;
        self.charge_and_check(charge)?;
        output
            .try_reserve(addition.len())
            .map_err(|_| Step::Host(Halt::HostAllocationFailed))?;
        output.extend_from_slice(addition);
        Ok(())
    }

    pub(super) fn extend_prepaid_scratch<T: Copy + ScratchElement>(
        &mut self,
        output: &mut Vec<T>,
        addition: &[T],
    ) -> Result<(), Step> {
        let length = output
            .len()
            .checked_add(addition.len())
            .ok_or(Step::Host(Halt::HeapExhausted))?;
        self.admit_scratch::<T>(length)?;
        output
            .try_reserve(addition.len())
            .map_err(|_| Step::Host(Halt::HostAllocationFailed))?;
        output.extend_from_slice(addition);
        Ok(())
    }

    pub(super) fn push_prepaid_scratch<T: ScratchElement>(
        &mut self,
        output: &mut Vec<T>,
        value: T,
    ) -> Result<(), Step> {
        let length = output
            .len()
            .checked_add(1)
            .ok_or(Step::Host(Halt::HeapExhausted))?;
        self.admit_scratch::<T>(length)?;
        output
            .try_reserve(1)
            .map_err(|_| Step::Host(Halt::HostAllocationFailed))?;
        output.push(value);
        Ok(())
    }

    /// Fill an already admitted buffer without permitting a hidden resize.
    pub(super) fn fill_scratch<T>(
        mut buffer: Vec<T>,
        values: impl IntoIterator<Item = T>,
    ) -> Vec<T> {
        for value in values {
            if buffer.len() == buffer.capacity() {
                crate::value::heap_exhausted();
            }
            buffer.push(value);
        }
        buffer
    }

    pub(super) fn admit_scratch<T: ScratchElement>(&mut self, capacity: usize) -> Result<(), Step> {
        let bytes = capacity
            .checked_mul(T::CHARGE)
            .ok_or(Step::Host(Halt::HeapExhausted))?;
        #[cfg(test)]
        super::view_work::scratch(bytes);
        if !self.chunks.can_allocate(bytes) {
            return Err(Step::Host(Halt::HeapExhausted));
        }
        self.charge_and_check(0)
    }

    /// Reserve a bounded representation copy for immutable host diagnostics.
    /// This helper cannot charge work; guest callers use their normal admission
    /// checkpoints. It is restricted to copies, never guest numeric lengths.
    pub(super) fn reserve_copy_scratch<T: ScratchElement>(&self, capacity: usize) -> Vec<T> {
        let bytes = capacity
            .checked_mul(T::CHARGE)
            .unwrap_or_else(|| crate::value::heap_exhausted());
        if !self.chunks.can_allocate(bytes) {
            crate::value::heap_exhausted();
        }
        Self::reserved_vec(capacity).unwrap_or_else(|_| crate::value::host_allocation_failed())
    }

    /// Outstanding sort scratch is independent of the chunk arena's current
    /// live usage. The caller settles fuel first and releases the reservation
    /// once the vector is dropped, including on a refused work check.
    pub(super) fn reserve_sort_scratch<T>(
        &mut self,
        capacity: usize,
        element_bytes: usize,
        observe: impl FnOnce(usize, usize, bool),
    ) -> Result<Vec<T>, Step> {
        Self::reserve_delivery_sort_scratch(
            self.meter.delivery.as_mut().unwrap(),
            self.chunks.ceiling(),
            capacity,
            element_bytes,
            observe,
        )
    }

    pub(super) fn reserve_delivery_sort_scratch<T>(
        delivery: &mut delivery::DeliveryRuntime,
        ceiling: usize,
        capacity: usize,
        element_bytes: usize,
        observe: impl FnOnce(usize, usize, bool),
    ) -> Result<Vec<T>, Step> {
        let heap_limit = || Step::Host(Halt::HeapExhausted);
        let bytes = capacity.checked_mul(element_bytes).ok_or_else(heap_limit)?;
        let outstanding = delivery.sort_scratch;
        let next = outstanding.checked_add(bytes).ok_or_else(heap_limit)?;
        let admitted = next <= ceiling;
        observe(bytes, outstanding, admitted);
        if !admitted {
            return Err(heap_limit());
        }
        let buffer = Self::reserved_vec(capacity)?;
        delivery.sort_scratch = next;
        Ok(buffer)
    }

    pub(super) fn restore_sort_scratch(&mut self, outstanding: usize) -> bool {
        let scratch = &mut self.meter.delivery.as_mut().unwrap().sort_scratch;
        debug_assert!(outstanding <= *scratch);
        let changed = outstanding != *scratch;
        *scratch = outstanding;
        changed
    }

    /// Materialize a capacity already admitted by `reserve_units` or a chunk
    /// admission check. Host allocator refusal is also an execution halt, but
    /// not the ceiling's: it is `HostAllocationFailed`, never `HeapExhausted`.
    pub(super) fn reserved_vec<T>(capacity: usize) -> Result<Vec<T>, Step> {
        let mut buffer = Vec::new();
        buffer
            .try_reserve_exact(capacity)
            .map_err(|_| Step::Host(Halt::HostAllocationFailed))?;
        Ok(buffer)
    }

    pub(super) fn new_reserved_string_units(&mut self, units: &[u16]) -> Slot {
        let off = self.chunks.alloc(&units_to_be16(units));
        Slot::of(Kind::String, Payload::String(off))
    }

    /// Accrue the program-frame + eval-environment setup overhead, once,
    /// at the `BEGIN_*` program-entry opcode: the invocation baseline
    /// ([`PROGRAM_INVOCATION_COMPUTRONS`] dispatches XS meters in the
    /// caller frame before the captured bytecode) plus the measured
    /// environment-setup aggregate ([`PROGRAM_ENV_SETUP_METERING`]). Both
    /// are raw 16.16 units so they compose with the allocation metering
    /// through the carry into computrons. Synthetic bytecode that never
    /// executes a `BEGIN_*` (the meter unit tests) never accrues it.
    #[inline]
    pub(super) fn tick_program_overhead(&mut self) {
        self.meter
            .tick_raw(PROGRAM_INVOCATION_COMPUTRONS * crate::meter::CODE_METERING);
        self.meter.tick_raw(PROGRAM_ENV_SETUP_METERING);
    }

    /// Adjust the meter for an uncaught throw escaping to the host: the
    /// escaping opcode's dispatch metering (added at the top of the loop)
    /// is removed — XS never meters it, its `mxBreak` bypassed by the
    /// longjmp — and the fixed host-boundary constant
    /// [`THROW_HOST_ESCAPE_METERING`] is accrued instead.
    #[inline]
    pub(super) fn meter_host_escape(&mut self) {
        self.meter.untick_code();
        self.meter.tick_raw(THROW_HOST_ESCAPE_METERING);
    }

    /// Reverse [`Self::meter_host_escape`]: a throw that reached the host
    /// boundary of a re-entrant [`Self::run_callback`] was actually caught by a
    /// native `mxTry` (a promise reaction handler or a thenable `then`), so XS
    /// never left the machine — restore the escaping opcode's dispatch tick and
    /// remove the speculative host-boundary residual, leaving just the plain
    /// `throw` opcode metering XS's `fxJump`-to-`mxCatch` path incurs.
    #[inline]
    pub(super) fn unmeter_host_escape(&mut self) {
        self.meter.tick_code();
        self.meter.untick_raw(THROW_HOST_ESCAPE_METERING);
    }
}
