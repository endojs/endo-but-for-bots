//! Opt-in delivery over trusted, already-linked strict code.
use super::host::{HostCallableId, HostFunctionData};
use super::*;
use crate::aot::{ChildCatalogVersion, NativeChildCatalog};
use std::{
    rc::Rc,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::Instant,
};

const EMIT_SERVICE: &str = "ironhorse.native-delivery.emit.v1";
const EMIT_NAME: &str = "emit";
const MAX_FUEL: u64 = u64::MAX >> 16;

type StoreFaultCheck = fn(&(dyn std::any::Any + Send)) -> bool;

#[cfg(all(test, feature = "deterministic-math"))]
thread_local! {
    static DELIVERY_HOST_OWNER_VISITS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(all(test, feature = "deterministic-math"))]
pub(super) fn take_delivery_host_owner_visits() -> usize {
    DELIVERY_HOST_OWNER_VISITS.with(|visits| visits.replace(0))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeliveryLimits {
    pub fuel: u64,
    pub max_output_records: usize,
    pub max_output_bytes: usize,
}

/// Operational interruption is polled at delivery check points. The signal
/// is a read-only atomic flag, so guest code cannot call a host closure.
#[derive(Clone, Debug, Default)]
pub struct DeliveryControl {
    pub cancellation: Option<Arc<AtomicBool>>,
    pub deadline: Option<Instant>,
    pub max_dispatches: Option<u64>,
}

impl DeliveryControl {
    fn interruption(&self) -> Option<DeliveryError> {
        if self
            .cancellation
            .as_ref()
            .is_some_and(|flag| flag.load(Ordering::Relaxed))
        {
            Some(DeliveryError::Cancelled)
        } else if self
            .deadline
            .is_some_and(|deadline| Instant::now() >= deadline)
        {
            Some(DeliveryError::TimedOut)
        } else {
            None
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeliveryCompletion {
    Return,
    Throw,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeliveryReceipt {
    pub raw: u64,
    pub whole: u64,
    pub remaining: u64,
}

/// These bytes are private until the consumer publishes its group.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeliveryOutput {
    pub tag: u32,
    pub bytes: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeliveryOutcome {
    pub completion: DeliveryCompletion,
    pub receipt: DeliveryReceipt,
    pub outputs: Vec<DeliveryOutput>,
    pub dispatched: u64,
    pub gross_raw: u128,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeliveryQuota {
    OutputRecords,
    OutputBytes,
    Heap,
    HeapSlots,
    Stack,
    Reentry,
    PropertyKeys,
    MutableMapCalls,
    MutableMapEntries,
    MutableMapPrivateBytes,
    MutableMapDeltaRows,
    MutableMapDeltaBytes,
    MutableMapHistoryRows,
    MutableMapHistoryBytes,
}

#[derive(Clone, Debug, PartialEq)]
pub enum DeliveryError {
    /// Admission refused before changing the VM or dispatching guest code.
    UnchangedAdmission(Halt),
    Admission(Halt),
    Fuel {
        attempted_raw: Option<u64>,
        attempted_whole: Option<u64>,
        last_settled_raw: u64,
    },
    Quota {
        resource: DeliveryQuota,
        limit: u64,
        receipt: DeliveryReceipt,
    },
    Operational(Halt),
    Cancelled,
    TimedOut,
    DispatchLimit {
        dispatched: u64,
    },
}

/// Incremental raw work for one copy and allocation of a validated view.
pub fn delivery_copy_debit(length: u64) -> Option<u64> {
    16_384_u64
        .checked_mul(length)?
        .checked_add(16)?
        .checked_add(8_u64.checked_mul(length.div_ceil(8))?)
}

enum DeliveryEntry {
    Script(Rc<[u8]>),
    ChildScript(Rc<[u8]>, Rc<NativeChildCatalog>),
    Notify(Option<Rc<NativeChildCatalog>>),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum DeliverySchedule {
    Baseline,
    SortS1,
    TypedSortT1,
    CombinedDiscovery,
    CombinedLookup,
    NativeChild,
}

#[derive(Clone, Debug)]
pub(crate) struct DeliveryRuntime {
    limits: DeliveryLimits,
    control: DeliveryControl,
    schedule: DeliverySchedule,
    child_catalog: Option<Rc<NativeChildCatalog>>,
    pub(crate) sort_scratch: usize,
    pub(super) dispatch_start: u64,
    pub(crate) raw: u128,
    gross_raw: u128,
    last_settled_raw: u64,
    // Only provisional amounts with an audited scheduled credit are deferred.
    reserved_credit: u64,
    error: Option<DeliveryError>,
    outputs: Vec<DeliveryOutput>,
    output_bytes: usize,
}

impl DeliveryRuntime {
    pub(super) fn new(
        limits: DeliveryLimits,
        control: DeliveryControl,
        dispatch_start: u64,
        schedule: DeliverySchedule,
    ) -> Self {
        Self {
            limits,
            control,
            schedule,
            child_catalog: None,
            sort_scratch: 0,
            dispatch_start,
            raw: 0,
            gross_raw: 0,
            last_settled_raw: 0,
            reserved_credit: 0,
            error: None,
            outputs: Vec::new(),
            output_bytes: 0,
        }
    }

    pub(crate) fn sort_s1(&self) -> bool {
        matches!(
            self.schedule,
            DeliverySchedule::SortS1
                | DeliverySchedule::CombinedDiscovery
                | DeliverySchedule::CombinedLookup
        )
    }

    pub(crate) fn typed_sort_t1(&self) -> bool {
        matches!(
            self.schedule,
            DeliverySchedule::TypedSortT1
                | DeliverySchedule::CombinedDiscovery
                | DeliverySchedule::CombinedLookup
        )
    }

    pub(crate) fn combined_discovery(&self) -> bool {
        matches!(
            self.schedule,
            DeliverySchedule::CombinedDiscovery | DeliverySchedule::CombinedLookup
        )
    }

    pub(crate) fn combined_lookup(&self) -> bool {
        self.schedule == DeliverySchedule::CombinedLookup
    }

    pub(super) fn registered_weak_constructor_throws(&self) -> bool {
        self.schedule != DeliverySchedule::NativeChild
            || self
                .child_catalog
                .as_ref()
                .is_some_and(|catalog| catalog.version() == ChildCatalogVersion::V2)
    }

    pub(crate) fn charge(&mut self, raw: u128) {
        self.raw += raw;
        self.gross_raw += raw;
    }

    pub(super) fn check_dispatch_limit(&mut self, dispatched: u64) -> bool {
        if self
            .control
            .max_dispatches
            .is_some_and(|limit| dispatched >= limit)
        {
            if self.check() == MeterCheck::Continue {
                self.error = Some(DeliveryError::DispatchLimit { dispatched });
            }
            return false;
        }
        true
    }

    pub(crate) fn defer_credit(&mut self, amount: u64) {
        self.reserved_credit += amount;
    }

    pub(crate) fn settle_credit(&mut self, amount: u64, refund: bool) {
        self.reserved_credit -= amount;
        if refund {
            self.raw -= u128::from(amount);
        }
    }

    pub(crate) fn check(&mut self) -> MeterCheck {
        if self.error.is_some() {
            return MeterCheck::Abort;
        }
        let raw = self.raw.saturating_sub(u128::from(self.reserved_credit));
        let prior = self.last_settled_raw;
        let attempted_raw = u64::try_from(raw).ok();
        let attempted_whole = attempted_raw.map(|value| value >> 16);
        if let Some(current) = attempted_raw {
            debug_assert!(
                current >= prior,
                "settled delivery work fell from {prior} to {current}"
            );
            self.last_settled_raw = current;
        }
        if attempted_whole.is_none_or(|whole| whole > self.limits.fuel) {
            self.error = Some(DeliveryError::Fuel {
                attempted_raw,
                attempted_whole,
                last_settled_raw: prior,
            });
            return MeterCheck::Abort;
        }
        if let Some(error) = self.control.interruption() {
            self.error = Some(error);
            return MeterCheck::Abort;
        }
        MeterCheck::Continue
    }

    pub(super) fn receipt(&self) -> DeliveryReceipt {
        let raw = self.last_settled_raw;
        let whole = raw >> 16;
        DeliveryReceipt {
            raw,
            whole,
            remaining: self.limits.fuel.saturating_sub(whole),
        }
    }

    pub(super) fn quota(&mut self, resource: DeliveryQuota, limit: u64) {
        self.error = Some(DeliveryError::Quota {
            resource,
            limit,
            receipt: self.receipt(),
        });
    }
}

impl Interp {
    pub(super) fn is_delivery_emit_function(info: &FuncInfo) -> bool {
        info.native == Some(Native::Host)
            && info.method.is_none()
            && info.name == EMIT_NAME
            && info.arity == 1
            && info
                .host
                .as_ref()
                .is_some_and(|host| host.id.name == EMIT_SERVICE && host.captures.is_empty())
    }

    pub(super) fn is_delivery_emit_row(row: &HostFunctionRow) -> bool {
        row.service == EMIT_SERVICE
            && row.name == EMIT_NAME
            && row.arity == 1
            && row.captures.is_empty()
    }

    /// Boot the locked-down shared root used by the native child-delivery trial.
    pub fn new_native_child_delivery() -> Self {
        Self::new_shared_realm_machine()
    }

    /// Bind a fresh shared root to the immutable child-delivery catalog.
    pub fn initialize_native_child_history(
        &mut self,
        catalog: &NativeChildCatalog,
    ) -> Result<(), Halt> {
        if !self.is_quiescent()
            || !self.shared_compartments
            || !self.realm.intrinsics().is_locked_down()
            || self.native_child_history.is_some()
            || self.current_environment_id() != self.realm.global_object()
            || !self.inactive_environments.is_empty()
            || !self.guest_compartments.is_empty()
        {
            return Err(Halt::Refused("delivery:child-history"));
        }
        self.native_child_history = Some((0, catalog.digest(), 1));
        Ok(())
    }

    /// Check the root and catalog identity before admitting a trusted input.
    pub fn validate_native_child_history(&self, catalog: &NativeChildCatalog) -> Result<(), Halt> {
        if !self.shared_compartments
            || !self.realm.intrinsics().is_locked_down()
            || self.current_environment_id() != self.realm.global_object()
            || self
                .native_child_history
                .is_none_or(|(root, digest, _)| root != 0 || digest != catalog.digest())
        {
            return Err(Halt::Refused("delivery:child-history"));
        }
        Ok(())
    }

    pub(super) fn native_child_catalog(&self) -> Option<Rc<NativeChildCatalog>> {
        self.meter.delivery.as_ref()?.child_catalog.clone()
    }

    pub(super) fn native_child_source_refusal(&mut self) -> Step {
        let error = self.internal_error("EvalError", "source not admitted".into());
        self.raise_js(error)
    }

    /// Install native delivery's fixed-tag, call-only endowment during trusted
    /// boot. The function and tag travel in the existing host-function rows.
    pub fn install_native_delivery_emit(&mut self, tag: u32) -> Result<(), Halt> {
        self.install_delivery_emit(tag, false)
    }

    /// Install the same fixed-tag endowment on the shared child-delivery root.
    pub fn install_native_child_delivery_emit(&mut self, tag: u32) -> Result<(), Halt> {
        if !self.realm.intrinsics().is_locked_down() || !self.inactive_environments.is_empty() {
            return Err(Halt::Refused("delivery:emit-installation"));
        }
        self.install_delivery_emit(tag, true)
    }

    fn install_delivery_emit(&mut self, tag: u32, shared: bool) -> Result<(), Halt> {
        if !self.is_quiescent()
            || self.shared_compartments != shared
            || self.host_function_owners.iter().any(|owner| {
                self.functions
                    .get(owner)
                    .and_then(|info| info.host.as_ref())
                    .is_some_and(|data| data.id.name == EMIT_SERVICE)
            })
        {
            return Err(Halt::Refused("delivery:emit-installation"));
        }
        let name = SymbolName::from(EMIT_NAME);
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let key = self.environment_symbol(name)?;
            if self
                .find_property(self.environment.global_obj, key)
                .is_some()
            {
                return Err(Halt::Refused("delivery:emit-binding-occupied"));
            }
            let value = self.create_host_function_value(
                HostCallableId {
                    name: EMIT_SERVICE.to_owned(),
                    abi: tag,
                },
                EMIT_NAME,
                1,
                Vec::new(),
            );
            if !self.define_global_id(key, value) {
                return Err(Halt::Refused("delivery:emit-binding-rejected"));
            }
            let property = self.environment.global_props[&key];
            self.slots.get_mut(property).flag |= XS_DONT_DELETE_FLAG | XS_DONT_SET_FLAG;
            Ok(())
        }));
        match result {
            Ok(result) => result,
            Err(payload) => Err(resource_halt(&*payload)
                .unwrap_or(Halt::EngineInvariant("delivery:emit-installation-panicked"))),
        }
    }

    pub(super) fn delivery_emit_binding_owner(&self) -> Option<crate::SlotIndex> {
        let key = *self.symbol_ids.get(EMIT_NAME)?;
        let property = self.find_property(self.environment.global_obj, key)?;
        let slot = self.slots.get(property);
        let flags = XS_DONT_DELETE_FLAG | XS_DONT_SET_FLAG;
        match slot.value {
            Payload::Reference(owner)
                if slot.kind == Kind::Reference && slot.flag & flags == flags =>
            {
                Some(owner)
            }
            _ => None,
        }
    }

    /// Inspect the sealed standalone endowment without invoking guest code.
    pub fn native_delivery_emit_tag(&self) -> Option<u32> {
        let owner = self.delivery_emit_binding_owner()?;
        let function = self.functions.get(&owner)?;
        let host = function.host.as_ref()?;
        Self::is_delivery_emit_function(function).then_some(host.id.abi)
    }

    /// Relocate a trusted delivery entry before guest execution. A failed
    /// relocation can leave partial link changes in this provisional machine,
    /// so the consumer must restore its prior state before another attempt.
    pub fn relink_native_delivery(
        &mut self,
        bytecode: &[u8],
        names: &[SymbolName],
    ) -> Result<Vec<u8>, DeliveryError> {
        self.relink_native_delivery_core(bytecode, names, None)
    }

    fn relink_native_delivery_core(
        &mut self,
        bytecode: &[u8],
        names: &[SymbolName],
        store_fault: Option<StoreFaultCheck>,
    ) -> Result<Vec<u8>, DeliveryError> {
        let mut may_have_changed = false;
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            self.relink_crank_tracking_changes(bytecode, names, &mut may_have_changed)
        }));
        let refusal = if may_have_changed {
            DeliveryError::Admission
        } else {
            DeliveryError::UnchangedAdmission
        };
        match result {
            Ok(Ok(code)) => Ok(code),
            Ok(Err(RelinkError::MalformedBytecode)) => {
                Err(refusal(Halt::Decode(DecodeError::InvalidSymbols)))
            }
            Ok(Err(RelinkError::TableFull)) => {
                Err(refusal(Halt::Refused("property-key:id-space-exhausted")))
            }
            Err(payload) if store_fault.is_some_and(|check| check(&*payload)) => {
                std::panic::resume_unwind(payload)
            }
            Err(payload) => match resource_halt(&*payload) {
                Some(Halt::HeapExhausted) => Err(DeliveryError::Admission(Halt::HeapExhausted)),
                Some(halt) => Err(DeliveryError::Operational(halt)),
                None => Err(DeliveryError::Operational(Halt::EngineInvariant(
                    "delivery:relink-panicked",
                ))),
            },
        }
    }

    /// Execute one trusted script and its runnable jobs under one fuel budget.
    /// The caller must restore its previous checkpoint after execution failure.
    pub fn run_native_delivery(
        &mut self,
        code: Rc<[u8]>,
        limits: DeliveryLimits,
    ) -> Result<DeliveryOutcome, DeliveryError> {
        self.run_native_delivery_controlled(code, limits, DeliveryControl::default())
    }

    /// The controlled variant separates operational interruption from
    /// deterministic work and quota exhaustion.
    pub fn run_native_delivery_controlled(
        &mut self,
        code: Rc<[u8]>,
        limits: DeliveryLimits,
        control: DeliveryControl,
    ) -> Result<DeliveryOutcome, DeliveryError> {
        self.run_native_delivery_core(
            DeliveryEntry::Script(code),
            limits,
            control,
            None,
            DeliverySchedule::Baseline,
        )
    }

    /// Execute an already linked trusted root Script in the child-delivery trial.
    /// The caller is responsible for root bytecode admission. This entry uses
    /// the verified catalog for all guest-origin mapped Scripts and never
    /// presents the root bytecode as a mapped artifact.
    pub fn run_native_child_delivery_controlled(
        &mut self,
        code: Rc<[u8]>,
        limits: DeliveryLimits,
        control: DeliveryControl,
        catalog: Rc<NativeChildCatalog>,
    ) -> Result<DeliveryOutcome, DeliveryError> {
        self.run_native_delivery_core(
            DeliveryEntry::ChildScript(code, catalog),
            limits,
            control,
            None,
            DeliverySchedule::NativeChild,
        )
    }

    /// Run a standalone delivery under the experimental S1 sort schedule.
    /// The trusted catalog must bind this schedule to publication and replay.
    pub fn run_sort_delivery_controlled(
        &mut self,
        code: Rc<[u8]>,
        limits: DeliveryLimits,
        control: DeliveryControl,
    ) -> Result<DeliveryOutcome, DeliveryError> {
        self.run_native_delivery_core(
            DeliveryEntry::Script(code),
            limits,
            control,
            None,
            DeliverySchedule::SortS1,
        )
    }

    /// Run a standalone delivery under the experimental T1 TypedArray sort schedule.
    /// The trusted catalog must bind this schedule to publication and replay.
    pub fn run_typed_sort_delivery_controlled(
        &mut self,
        code: Rc<[u8]>,
        limits: DeliveryLimits,
        control: DeliveryControl,
    ) -> Result<DeliveryOutcome, DeliveryError> {
        self.run_native_delivery_core(
            DeliveryEntry::Script(code),
            limits,
            control,
            None,
            DeliverySchedule::TypedSortT1,
        )
    }

    /// Run a standalone delivery under S1, T1 and D1 using a single catalog.
    pub fn run_combined_delivery_controlled(
        &mut self,
        code: Rc<[u8]>,
        limits: DeliveryLimits,
        control: DeliveryControl,
    ) -> Result<DeliveryOutcome, DeliveryError> {
        self.run_native_delivery_core(
            DeliveryEntry::Script(code),
            limits,
            control,
            None,
            DeliverySchedule::CombinedDiscovery,
        )
    }

    /// Run a standalone delivery under S1, T1, D1 and D2 using a single catalog.
    pub fn run_combined_lookup_delivery_controlled(
        &mut self,
        code: Rc<[u8]>,
        limits: DeliveryLimits,
        control: DeliveryControl,
    ) -> Result<DeliveryOutcome, DeliveryError> {
        self.run_native_delivery_core(
            DeliveryEntry::Script(code),
            limits,
            control,
            None,
            DeliverySchedule::CombinedLookup,
        )
    }

    /// Link and run a delivery for the trusted owner of these indexed arenas.
    /// Its typed storage fault must cross the VM panic boundary intact so
    /// the store session can recover it and discard the provisional machine.
    pub fn run_indexed_native_delivery(
        &mut self,
        authority: &crate::BackingCommitAuthority,
        bytecode: &[u8],
        names: &[SymbolName],
        limits: DeliveryLimits,
        control: DeliveryControl,
        store_fault: StoreFaultCheck,
    ) -> Result<DeliveryOutcome, DeliveryError> {
        if self.slots.slot_record_residency().is_none()
            || self.check_backing_authority(authority).is_err()
        {
            return Err(DeliveryError::Admission(Halt::Refused(
                "delivery:attached-backing",
            )));
        }
        let code = self.relink_native_delivery_core(bytecode, names, Some(store_fault))?;
        self.run_native_delivery_core(
            DeliveryEntry::Script(Rc::from(code)),
            limits,
            control,
            Some(store_fault),
            DeliverySchedule::Baseline,
        )
    }

    /// Link and run an authorized root Script under the indexed child schedule.
    pub(crate) fn run_indexed_native_child_delivery(
        &mut self,
        authority: &crate::BackingCommitAuthority,
        (bytecode, names): (&[u8], &[SymbolName]),
        limits: DeliveryLimits,
        control: DeliveryControl,
        catalog: Rc<NativeChildCatalog>,
        store_fault: StoreFaultCheck,
    ) -> Result<DeliveryOutcome, DeliveryError> {
        if self.slots.slot_record_residency().is_none()
            || self.check_backing_authority(authority).is_err()
        {
            return Err(DeliveryError::UnchangedAdmission(Halt::Refused(
                "delivery:attached-backing",
            )));
        }
        self.validate_native_child_history(&catalog)
            .map_err(DeliveryError::UnchangedAdmission)?;
        let code = self.relink_native_delivery_core(bytecode, names, Some(store_fault))?;
        self.run_native_delivery_core(
            DeliveryEntry::ChildScript(code.into(), catalog),
            limits,
            control,
            Some(store_fault),
            DeliverySchedule::NativeChild,
        )
    }

    /// Invoke pending finalization callbacks and their jobs under the native
    /// delivery meter. The consumer owns the provisional outcome and rollback.
    pub fn run_indexed_native_notification(
        &mut self,
        authority: &crate::BackingCommitAuthority,
        limits: DeliveryLimits,
        control: DeliveryControl,
        store_fault: StoreFaultCheck,
    ) -> Result<DeliveryOutcome, DeliveryError> {
        self.run_indexed_notification_core(authority, limits, control, None, store_fault)
    }

    /// Invoke pending callbacks in a catalog-validated shared child history.
    pub fn run_indexed_native_child_notification(
        &mut self,
        authority: &crate::BackingCommitAuthority,
        limits: DeliveryLimits,
        control: DeliveryControl,
        catalog: Rc<NativeChildCatalog>,
        store_fault: StoreFaultCheck,
    ) -> Result<DeliveryOutcome, DeliveryError> {
        self.run_indexed_notification_core(authority, limits, control, Some(catalog), store_fault)
    }

    fn run_indexed_notification_core(
        &mut self,
        authority: &crate::BackingCommitAuthority,
        limits: DeliveryLimits,
        control: DeliveryControl,
        catalog: Option<Rc<NativeChildCatalog>>,
        store_fault: StoreFaultCheck,
    ) -> Result<DeliveryOutcome, DeliveryError> {
        if self.slots.slot_record_residency().is_none()
            || self.check_backing_authority(authority).is_err()
            || !self.is_native_collection_profile()
        {
            return Err(DeliveryError::UnchangedAdmission(Halt::Refused(
                "delivery:collection-attachment",
            )));
        }
        let schedule = if catalog.is_some() {
            DeliverySchedule::NativeChild
        } else {
            DeliverySchedule::Baseline
        };
        self.run_native_delivery_core(
            DeliveryEntry::Notify(catalog),
            limits,
            control,
            Some(store_fault),
            schedule,
        )
    }

    fn run_native_delivery_core(
        &mut self,
        entry: DeliveryEntry,
        limits: DeliveryLimits,
        control: DeliveryControl,
        store_fault: Option<StoreFaultCheck>,
        schedule: DeliverySchedule,
    ) -> Result<DeliveryOutcome, DeliveryError> {
        let refuse = |halt| Err(DeliveryError::Admission(halt));
        if limits.fuel > MAX_FUEL {
            return refuse(Halt::Refused("delivery:fuel-out-of-range"));
        }
        if !cfg!(feature = "deterministic-math") {
            return refuse(Halt::Refused("delivery:requires-consensus-math"));
        }
        if !self.is_quiescent() || self.has_pending_jobs() {
            return refuse(Halt::Refused("delivery:not-quiescent-standalone"));
        }
        let child_catalog = match &entry {
            DeliveryEntry::ChildScript(_, catalog) | DeliveryEntry::Notify(Some(catalog)) => {
                self.validate_native_child_history(catalog)
                    .map_err(DeliveryError::UnchangedAdmission)?;
                Some(catalog.clone())
            }
            _ if self.shared_compartments => {
                return refuse(Halt::Refused("delivery:not-quiescent-standalone"));
            }
            _ => None,
        };
        if store_fault.is_none()
            && (self.slots.has_external_backing() || self.chunks.has_external_backing())
        {
            return refuse(Halt::Refused("delivery:attached-backing"));
        }
        if self.environment.source_compiler.is_some() || self.environment.shared_compiler.is_some()
        {
            return refuse(Halt::Refused("delivery:runtime-compiler"));
        }
        if self.host_function_owners.iter().any(|owner| {
            #[cfg(all(test, feature = "deterministic-math"))]
            DELIVERY_HOST_OWNER_VISITS.with(|visits| visits.set(visits.get() + 1));
            self.functions.get(owner).is_some_and(|function| {
                function.host.is_some() && !Self::is_delivery_emit_function(function)
            })
        }) {
            return refuse(Halt::Refused("delivery:external-host-function"));
        }
        if matches!(&entry, DeliveryEntry::Script(code) | DeliveryEntry::ChildScript(code, _) if code.first().copied() != Some(Opcode::XS_CODE_BEGIN_STRICT as u8))
        {
            return refuse(Halt::Refused("delivery:strict-entry"));
        }
        if let Some(error) = control.interruption() {
            return Err(error);
        }
        let mut runtime = DeliveryRuntime::new(limits, control, self.n_dispatched, schedule);
        runtime.child_catalog = child_catalog;
        self.meter.delivery = Some(Box::new(runtime));
        self.last_crank_completed = false;
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            self.execute_native_delivery(entry)
        }));
        let mut runtime = self.meter.delivery.take().expect("active delivery");
        let result = match result {
            Ok(result) => result,
            Err(payload) if store_fault.is_some_and(|check| check(&*payload)) => {
                std::panic::resume_unwind(payload)
            }
            Err(payload) => {
                self.native_depth = 0;
                self.clear_held();
                if payload.is::<crate::value::SlotHeapExhausted>() {
                    if runtime.check() == MeterCheck::Continue {
                        runtime.quota(DeliveryQuota::HeapSlots, u64::from(self.slots.ceiling()));
                    }
                }
                Err(resource_halt(&*payload)
                    .unwrap_or(Halt::EngineInvariant("delivery:execution-panicked")))
            }
        };
        if let Some(error) = runtime.error.take() {
            return Err(error);
        }
        let completion = match result {
            Ok(completion) => completion,
            Err(halt) => {
                use crate::trial_map::successor;
                use DeliveryQuota::*;
                let quota = match halt {
                    Halt::HeapExhausted => {
                        Some((DeliveryQuota::Heap, self.chunks.ceiling() as u64))
                    }
                    Halt::StackOverflow(_) => Some((DeliveryQuota::Stack, STACK_SLOT_COUNT as u64)),
                    Halt::ReentryLimit { limit, .. } => {
                        Some((DeliveryQuota::Reentry, limit as u64))
                    }
                    Halt::Refused("property-key:id-space-exhausted") => {
                        Some((DeliveryQuota::PropertyKeys, u64::from(u16::MAX)))
                    }
                    Halt::Refused("mutable-map:mutator-calls") => {
                        Some((MutableMapCalls, u64::from(successor::CALL_CAP)))
                    }
                    Halt::Refused("mutable-map:live-entries") => {
                        Some((MutableMapEntries, u64::from(successor::LIVE_CAP)))
                    }
                    Halt::Refused("mutable-map:private-bytes") => {
                        Some((MutableMapPrivateBytes, successor::PRIVATE_CAP))
                    }
                    Halt::Refused("mutable-map:delta-rows") => {
                        Some((MutableMapDeltaRows, successor::DELTA_ROW_CAP))
                    }
                    Halt::Refused("mutable-map:delta-bytes") => {
                        Some((MutableMapDeltaBytes, successor::DELTA_BYTE_CAP))
                    }
                    Halt::Refused("mutable-map:history-rows") => {
                        Some((MutableMapHistoryRows, successor::HISTORY_ROW_CAP))
                    }
                    Halt::Refused("mutable-map:history-bytes") => {
                        Some((MutableMapHistoryBytes, successor::HISTORY_BYTE_CAP))
                    }
                    Halt::Refused(
                        "mutable-map:unsupported-key"
                        | "mutable-map:unsupported-value"
                        | "mutable-map:unsupported-operation"
                        | "mutable-map:counter-exhausted",
                    ) => return Err(DeliveryError::Admission(halt)),
                    _ => None,
                };
                if let Some((resource, limit)) = quota {
                    if runtime.check() == MeterCheck::Continue {
                        runtime.quota(resource, limit);
                    }
                    return Err(runtime.error.expect("classified logical refusal"));
                }
                return Err(DeliveryError::Operational(halt));
            }
        };
        let receipt = runtime.receipt();
        self.meter.commit_delivery_raw(receipt.raw);
        self.last_crank_completed = true;
        if !self.is_quiescent() {
            self.last_crank_completed = false;
            return Err(DeliveryError::Operational(Halt::EngineInvariant(
                "delivery:incomplete-boundary",
            )));
        }
        Ok(DeliveryOutcome {
            completion,
            receipt,
            outputs: runtime.outputs,
            dispatched: self.n_dispatched - runtime.dispatch_start,
            gross_raw: runtime.gross_raw,
        })
    }

    fn execute_native_delivery(
        &mut self,
        entry: DeliveryEntry,
    ) -> Result<DeliveryCompletion, Halt> {
        if self.slots.capacity() > self.slots.ceiling() {
            crate::value::slot_heap_exhausted();
        }
        if !self.chunks.within_ceiling() {
            return Err(Halt::HeapExhausted);
        }
        self.reset_activation();
        let (step, code) = match entry {
            DeliveryEntry::Script(code) | DeliveryEntry::ChildScript(code, _) => {
                self.top_level_code = Some(code.clone());
                (self.dispatch(&code), code)
            }
            DeliveryEntry::Notify(_) => {
                let code = Rc::from([]);
                let step = match self.cleanup_finalization_registries(&code) {
                    Ok(()) => Step::Returned,
                    Err(step) => step,
                };
                (step, code)
            }
        };
        let completion = match step {
            Step::Returned => DeliveryCompletion::Return,
            Step::Threw { .. } => {
                self.reset_activation();
                self.top_level_code = Some(code.clone());
                DeliveryCompletion::Throw
            }
            step => return Err(Self::native_delivery_halt(step)),
        };
        self.drain_promise_jobs(&code)
            .map_err(Self::native_delivery_halt)?;
        if self.check_meter() == MeterCheck::Abort {
            return Err(Halt::MeterAbort);
        }
        self.publish_unhandled_rejection();
        self.reset_activation();
        Ok(completion)
    }

    fn native_delivery_halt(step: Step) -> Halt {
        match step {
            Step::Host(halt) => halt,
            _ => Halt::EngineInvariant("delivery:unexpected-control-transfer"),
        }
    }

    pub(super) fn call_native_delivery_emit(
        &mut self,
        data: &HostFunctionData,
        base: usize,
        argc: usize,
    ) -> Result<Slot, Step> {
        if data.id.name != EMIT_SERVICE || !data.captures.is_empty() {
            return Err(Step::Host(Halt::Refused("delivery:external-host-function")));
        }
        let (ta, length) = {
            let view = if argc == 1 {
                match self.stack.get(base + 4) {
                    Some(Slot {
                        kind: Kind::Reference,
                        value: Payload::Reference(owner),
                        ..
                    }) => self.typed_arrays.get(owner).copied(),
                    _ => None,
                }
            } else {
                None
            };
            let Some(ta) = view.filter(|ta| {
                TYPED_ARRAY_TYPES[ta.kind as usize].name == "Uint8Array"
                    && !self.shared_buffers.contains(&ta.buffer)
            }) else {
                return Err(
                    self.catchable_type_error_msg("emit needs one non-shared Uint8Array".into())
                );
            };
            (ta, self.checked_ta_length(ta)? as usize)
        };
        let raw = delivery_copy_debit(length as u64)
            .expect("a u32 byte range has a representable copy debit");
        self.charge_and_check(raw)?;
        let runtime = self.meter.delivery.as_mut().expect("active delivery");
        let limits = runtime.limits;
        if runtime.outputs.len() >= limits.max_output_records {
            runtime.quota(
                DeliveryQuota::OutputRecords,
                limits.max_output_records as u64,
            );
            return Err(Step::Host(Halt::MeterAbort));
        }
        if length > limits.max_output_bytes - runtime.output_bytes {
            runtime.quota(DeliveryQuota::OutputBytes, limits.max_output_bytes as u64);
            return Err(Step::Host(Halt::MeterAbort));
        }
        let start = ta.offset as usize;
        let buffer = self.array_buffers[&ta.buffer].data;
        // The visitor faults all selected bytes before the first callback.
        // Reserve the output at that point and fill it directly by extent.
        let mut copy = None;
        self.chunks
            .visit_payload_range(buffer, start..start + length, |range| {
                if let Ok(copy) = copy.get_or_insert_with(|| Self::reserved_vec(length)) {
                    copy.extend_from_slice(range);
                }
            })
            .ok_or(Step::Host(Halt::EngineInvariant("delivery:emit-span")))?;
        let copy = copy.transpose()?.unwrap_or_default();
        runtime
            .outputs
            .try_reserve(1)
            .map_err(|_| Step::Host(Halt::HostAllocationFailed))?;
        runtime.outputs.push(DeliveryOutput {
            tag: data.id.abi,
            bytes: copy,
        });
        runtime.output_bytes += length;
        Ok(Slot::undefined())
    }
}

#[cfg(all(test, feature = "deterministic-math"))]
#[path = "../../tests/fixtures/q1_publication.rs"]
pub(super) mod q1;

#[cfg(all(test, feature = "deterministic-math"))]
#[path = "../../tests/fixtures/delivery_host_admission.rs"]
mod host_admission_tests;

#[cfg(all(test, feature = "deterministic-math"))]
#[path = "../../tests/fixtures/delivery_buffer_ranges.rs"]
mod buffer_range_tests;

#[cfg(test)]
mod tests {
    use super::*;

    fn zero_budget() -> DeliveryRuntime {
        DeliveryRuntime::new(
            DeliveryLimits {
                fuel: 0,
                max_output_records: 0,
                max_output_bytes: 0,
            },
            DeliveryControl::default(),
            0,
            DeliverySchedule::Baseline,
        )
    }

    #[test]
    fn map_cursor_native_debits_are_checked_before_effects() {
        use crate::trial_map::{
            successor::{Base, Group, Header, Inventory, Order, Row, Scope, Source, SourceFault},
            TrialMapKey,
        };
        use std::cell::Cell;

        struct CursorSource {
            fault: Cell<bool>,
            seeks: Cell<u32>,
            row: Row,
        }

        impl Source for CursorSource {
            fn by_key(&self, _: Base, _: TrialMapKey) -> Result<Option<Row>, SourceFault> {
                unreachable!()
            }

            fn at_or_after(&self, _: Base, q: u64) -> Result<Option<Row>, SourceFault> {
                self.seeks.set(self.seeks.get() + 1);
                if self.fault.get() {
                    return Err(SourceFault::Unavailable);
                }
                Ok((self.row.order.ordinal >= q).then_some(self.row))
            }

            fn predecessor(&self, _: Base, _: u64) -> Result<Option<Order>, SourceFault> {
                unreachable!()
            }

            fn successor(&self, _: Base, _: u64) -> Result<Option<Order>, SourceFault> {
                unreachable!()
            }
        }

        fn attempt<T>(
            vm: &mut Interp,
            charge: u64,
            fuel: u64,
            act: impl FnOnce(&mut Interp) -> Result<T, Step>,
        ) -> Result<T, Step> {
            let prefix = (1 << 16) - charge;
            let mut runtime = zero_budget();
            runtime.limits.fuel = fuel;
            runtime.charge(prefix.into());
            vm.meter.delivery = Some(Box::new(runtime));
            let result = act(vm);
            let mut runtime = vm.meter.delivery.take().unwrap();
            assert_eq!(runtime.raw, 1 << 16);
            assert_eq!(runtime.gross_raw, runtime.raw);
            if fuel == 0 {
                assert!(matches!(runtime.error, Some(DeliveryError::Fuel { .. })));
            } else {
                assert_eq!(runtime.check(), MeterCheck::Continue);
            }
            result
        }

        let mut vm = Interp::new();
        let owner = vm.slots.alloc(Slot::instance(vm.map_proto));
        let scope = Scope {
            namespace: 1,
            generation: 0,
        };
        let ordinal = u64::from(u32::MAX) + 42;
        let header = Header {
            owner: owner.0,
            scope,
            count: 1,
            next_ordinal: ordinal + 2,
        };
        let mut canonical_key = [0; 9];
        canonical_key[1..].copy_from_slice(&1.0_f64.to_bits().to_be_bytes());
        let source = Rc::new(CursorSource {
            fault: Cell::new(false),
            seeks: Cell::new(0),
            row: Row {
                order: Order { scope, ordinal },
                canonical_key,
                key: Slot::integer(1),
                value: Slot::integer(11),
            },
        });
        vm.mutable_maps = Some(
            Group::new_cursor(
                source.clone(),
                0,
                &[header],
                Inventory { rows: 1, bytes: 65 },
            )
            .unwrap(),
        );

        let slots = vm.slots.live_count();
        assert!(matches!(
            attempt(&mut vm, 16_384, 0, |vm| vm
                .make_collection_iterator(owner, 7)),
            Err(Step::Host(Halt::MeterAbort))
        ));
        assert_eq!(vm.slots.live_count(), slots);
        assert!(vm.iterators_snapshot().is_empty());

        let new_cursor = |vm: &mut Interp| {
            let cursor = attempt(vm, 16_384, 1, |vm| vm.make_collection_iterator(owner, 7))
                .unwrap_or_else(|_| panic!("exact cursor creation was refused"));
            let Payload::Reference(iter) = cursor.value else {
                panic!("expected iterator reference")
            };
            iter
        };
        let iter = new_cursor(&mut vm);
        let other = new_cursor(&mut vm);
        assert_eq!(source.seeks.get(), 0);

        let next = |vm: &mut Interp| vm.collection_iterator_next(iter);
        let slots = vm.slots.live_count();
        let before = vm.iterators_snapshot();
        assert!(matches!(
            attempt(&mut vm, 16_496, 0, next),
            Err(Step::Host(Halt::MeterAbort))
        ));
        assert_eq!(source.seeks.get(), 1);
        assert_eq!(vm.slots.live_count(), slots);
        assert_eq!(vm.iterators_snapshot(), before);

        let first = attempt(&mut vm, 16_496, 1, next)
            .unwrap_or_else(|_| panic!("exact entries yield was refused"));
        let second = attempt(&mut vm, 16_496, 1, |vm| vm.collection_iterator_next(other))
            .unwrap_or_else(|_| panic!("exact entries yield was refused"));
        assert_ne!(first.value, second.value);
        let value_id = vm.intern_static_key("value");
        let pair = |vm: &Interp, result: Slot| {
            let Payload::Reference(result) = result.value else {
                panic!("expected result reference")
            };
            vm.slots
                .get(vm.find_property(result, value_id).unwrap())
                .value
        };
        assert_ne!(pair(&vm, first), pair(&vm, second));
        let active = vm.iterators_snapshot();
        assert_eq!(active[0].map_cursor(), Some(ordinal + 1));
        assert!(!active[0].done);

        source.fault.set(true);
        let slots = vm.slots.live_count();
        assert!(matches!(
            attempt(&mut vm, 16_440, 1, next),
            Err(Step::Host(Halt::EngineInvariant(
                "mutable-map:invalid-source"
            )))
        ));
        assert_eq!(vm.slots.live_count(), slots);
        assert_eq!(vm.iterators_snapshot(), active);

        source.fault.set(false);
        assert!(matches!(
            attempt(&mut vm, 16_440, 0, next),
            Err(Step::Host(Halt::MeterAbort))
        ));
        assert_eq!(vm.slots.live_count(), slots);
        assert_eq!(vm.iterators_snapshot(), active);

        let done = attempt(&mut vm, 16_440, 1, next)
            .unwrap_or_else(|_| panic!("exact exhaustion was refused"));
        let seeks = source.seeks.get();
        let repeated = attempt(&mut vm, 16_440, 1, next)
            .unwrap_or_else(|_| panic!("exact repeated done was refused"));
        assert_eq!(source.seeks.get(), seeks);
        assert_ne!(done.value, repeated.value);
        let exhausted = &vm.iterators_snapshot()[0];
        assert!(exhausted.done);
        assert_eq!(exhausted.iterable, crate::SlotIndex::NULL.0);
        assert_eq!(exhausted.result, crate::SlotIndex::NULL.0);
        assert_eq!(exhausted.map_cursor(), Some(0));
    }

    #[test]
    fn delivery_error_in_meter_is_outside_collection_and_snapshot() {
        use crate::gc::GcAdmissionError::NotQuiescent;

        let mut vm = Interp::new();
        let counters = vm.meter_state();
        let value = Slot::of(Kind::Reference, Payload::Reference(vm.object_proto));
        let failure = DeliveryError::Operational(Halt::Throw {
            value,
            rendered: "test delivery error".to_string(),
        });
        let mut runtime = zero_budget();
        runtime.error = Some(failure.clone());
        vm.meter.delivery = Some(Box::new(runtime));
        vm.last_crank_completed = false;

        assert!(!vm.is_quiescent());
        assert_eq!(vm.collect_garbage(), Err(NotQuiescent));
        assert_eq!(vm.free_pages(&[]), Err(NotQuiescent));
        assert_eq!(vm.meter_state(), counters);
        assert_eq!(vm.meter.delivery.take().unwrap().error, Some(failure));

        vm.last_crank_completed = true;
        assert!(vm.collect_garbage().is_ok());
    }

    #[test]
    fn provisional_credit_settles_once_before_comparing_whole_fuel() {
        for refund in [true, false] {
            let mut runtime = zero_budget();
            runtime.charge(65_535);
            assert_eq!(runtime.check(), MeterCheck::Continue);
            let provisional = 32_768;
            runtime.charge(provisional.into());
            runtime.defer_credit(provisional);
            assert_eq!(runtime.check(), MeterCheck::Continue);
            runtime.settle_credit(provisional, refund);
            if refund {
                assert_eq!(runtime.check(), MeterCheck::Continue);
                assert_eq!(runtime.receipt().raw, 65_535);
            } else {
                assert_eq!(runtime.check(), MeterCheck::Abort);
                assert_eq!(
                    runtime.error,
                    Some(DeliveryError::Fuel {
                        attempted_raw: Some(98_303),
                        attempted_whole: Some(1),
                        last_settled_raw: 65_535,
                    })
                );
            }
            assert_eq!(runtime.gross_raw, 98_303);
        }
    }

    #[test]
    fn unrepresentable_delivery_debit_keeps_the_last_settled_total() {
        let mut runtime = zero_budget();
        runtime.limits.fuel = MAX_FUEL;
        runtime.charge(u128::from(u64::MAX));
        assert_eq!(runtime.check(), MeterCheck::Continue);
        runtime.charge(1);
        assert_eq!(runtime.check(), MeterCheck::Abort);
        assert_eq!(
            runtime.error,
            Some(DeliveryError::Fuel {
                attempted_raw: None,
                attempted_whole: None,
                last_settled_raw: u64::MAX,
            })
        );
    }
}
