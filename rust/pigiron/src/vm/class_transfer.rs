//! Reuse bounded VM authority checks without invoking guest code.

use super::{
    corrupt, promises, Frame, FuelAccounting, Heap, ObjectId, ScriptProfile, ScriptProgram, Stop,
    StoreGroup, Value, Vm, VmResult,
};
#[cfg(feature = "checkpoint-transfer")]
use crate::compiler::ClassRole;
use crate::{
    compiler::AwaitSite,
    heap::continuation::{ResumeOwner, SuspendedHeader},
    store::StoreError,
};
use pigiron_promise_jobs::{
    Completion, ContinuationId, JobKind, PromiseState, ReactionAction, ReactionBranch,
};
use std::{collections::BTreeMap, rc::Rc};

fn with_transfer_vm<G: StoreGroup, T>(
    group: &mut G,
    profile: ScriptProfile,
    id: ObjectId,
    code_cache: &mut BTreeMap<[u8; 32], Rc<ScriptProgram>>,
    validate: impl FnOnce(&mut Vm<'_, G>) -> VmResult<T>,
) -> Result<T, StoreError> {
    let mut vm = Vm {
        heap: Heap::new(group),
        frame: Frame::new(0, id, Value::Undefined, None, Vec::new()),
        call_depth: 0,
        private_live_owners: Default::default(),
        executing_generators: Vec::new(),
        active_array_iterators: Vec::new(),
        aggregate_error_list: Default::default(),
        reflect_list: Default::default(),
        descriptor_keys: Default::default(),
        json_usage: Default::default(),
        code_cache: std::mem::take(code_cache),
        meter_artifact_loads: false,
        fuel: FuelAccounting {
            schedule: profile.schedule(),
            initial: u64::MAX,
            consumed: 0,
            remaining: u64::MAX,
        },
        profile,
        script_association: promises::ActiveScript::Bound(None),
        output_records: 0,
        output_bytes: 0,
    };
    let result = validate(&mut vm);
    *code_cache = vm.code_cache;
    match result {
        Ok(result) => Ok(result),
        Err(Stop::Store(error)) => Err(error),
        Err(_) => Err(corrupt("invalid transferred class authority or frame")),
    }
}

#[cfg(feature = "checkpoint-transfer")]
pub(crate) fn validate_class_closure(
    group: &mut impl StoreGroup,
    profile: ScriptProfile,
    id: ObjectId,
    role: ClassRole,
    frontier: u64,
    code_cache: &mut BTreeMap<[u8; 32], Rc<ScriptProgram>>,
) -> Result<(), StoreError> {
    with_transfer_vm(group, profile, id, code_cache, |vm| {
        let closure = vm.read_closure(id)?;
        if u64::from_be_bytes(closure.global.to_bytes()) > frontier {
            return Err(Stop::Store(corrupt(
                "class global exceeds object allocation frontier",
            )));
        }
        let program = vm.load_closure_program(closure.code)?;
        match role {
            ClassRole::ExplicitConstructor
            | ClassRole::DefaultConstructor
            | ClassRole::ExplicitDerivedConstructor
            | ClassRole::DefaultDerivedConstructor => {
                vm.validate_class_constructor(id, &closure, &program, None)?;
            }
            ClassRole::FieldInitializer | ClassRole::StaticBlock => {
                return Err(super::invalid_code(
                    "transferred Closure selects a private class entry",
                ));
            }
            ClassRole::Member => {
                vm.validate_class_member(id, &closure, &program, None)?;
            }
        }
        Ok(())
    })
}

pub(crate) fn validate_class_async_frame(
    group: &mut impl StoreGroup,
    profile: ScriptProfile,
    id: ContinuationId,
    header: SuspendedHeader,
    verified_site: Option<&AwaitSite>,
    code_cache: &mut BTreeMap<[u8; 32], Rc<ScriptProgram>>,
) -> Result<(), StoreError> {
    with_transfer_vm(group, profile, header.callee, code_cache, |vm| {
        let program = vm.load_closure_program(header.artifact)?;
        if profile.supports_async_iteration() {
            if vm.heap.continuation_header(id)? != header {
                return Err(invalid_async_owner());
            }
            match header.owner {
                ResumeOwner::PendingReaction(index) => {
                    let PromiseState::Pending { count } = vm.heap.promise_state(header.awaited)?
                    else {
                        return Err(invalid_async_owner());
                    };
                    if index >= count {
                        return Err(invalid_async_owner());
                    }
                    let branch = ReactionBranch {
                        compartment: header.home,
                        action: ReactionAction::Resume(id),
                    };
                    let reaction = vm.heap.promise_reaction(header.awaited, index)?;
                    if reaction.on_fulfilled != branch || reaction.on_rejected != branch {
                        return Err(invalid_async_owner());
                    }
                }
                ResumeOwner::RunnableJob(index) => {
                    let queue = vm.heap.promise_queue()?;
                    if index.wrapping_sub(queue.head) >= queue.count {
                        return Err(invalid_async_owner());
                    }
                    let job = vm.heap.peek_promise_job(index)?;
                    let JobKind::Reaction {
                        action: ReactionAction::Resume(owner),
                        completion,
                    } = job.kind
                    else {
                        return Err(invalid_async_owner());
                    };
                    if owner != id {
                        return Err(invalid_async_owner());
                    }
                    vm.heap.validate_continuation_job(
                        id,
                        header,
                        index,
                        job.compartment,
                        completion,
                    )?;
                    let (Completion::Fulfill(value) | Completion::Reject(value)) = completion;
                    let value = vm.heap.promise_value(value)?;
                    vm.check_frame_value(Some(&value), false)?;
                    vm.bind_job_script(job.active_script)?;
                }
            }
        }
        let selected_site;
        let (site, close) = if let Some(site) = verified_site {
            (site, None)
        } else {
            let (site, _, close) = vm.read_async_frame_site(id, header, &program)?;
            selected_site = site;
            (&selected_site, close)
        };
        vm.restore_activation(id.into(), header.into(), &program, site, |vm| {
            vm.heap
                .open_promise_capability(header.result, header.home)?;
            Ok(())
        })?;
        if let Some(close) = close {
            let value = vm.heap.continuation_close_value(&close)?;
            vm.check_frame_value(Some(&value), false)?;
        }
        Ok(())
    })
}

fn invalid_async_owner() -> Stop {
    Stop::Store(corrupt("invalid transferred async continuation owner"))
}

#[cfg(feature = "checkpoint-transfer")]
pub(crate) fn validate_new_target_transfer(
    group: &mut impl StoreGroup,
    id: ObjectId,
    profile: ScriptProfile,
    code_cache: &mut BTreeMap<[u8; 32], Rc<ScriptProgram>>,
) -> Result<(), StoreError> {
    with_transfer_vm(group, profile, id, code_cache, |vm| {
        let closure = vm.read_closure(id)?;
        let program = vm.load_closure_program(closure.code)?;
        let function = program
            .functions()
            .get((closure.function - 1) as usize)
            .ok_or_else(|| Stop::Store(corrupt("missing transferred new.target owner entry")))?;
        if !profile.supports_new_target() || !function.is_arrow || !function.captures_new_target {
            return Err(Stop::Store(corrupt("invalid transferred new.target owner")));
        }
        vm.check_guest_function_kind(id, function)?;
        vm.validate_ordinary_closure_realm(&closure)?;
        vm.validate_closure_scopes(id, &closure, function)?;
        vm.read_new_target(id, function, &program, &closure)?;
        Ok(())
    })
}

#[cfg(feature = "checkpoint-transfer")]
pub(crate) fn validate_derived_binding_transfer(
    group: &mut impl StoreGroup,
    id: ObjectId,
    profile: ScriptProfile,
    code_cache: &mut BTreeMap<[u8; 32], Rc<ScriptProgram>>,
) -> Result<(), StoreError> {
    with_transfer_vm(group, profile, id, code_cache, |vm| {
        let binding = vm.read_derived_binding(id)?;
        vm.validate_derived_binding_authority(id, &binding, None)?;
        Ok(())
    })
}

#[cfg(feature = "checkpoint-transfer")]
pub(crate) fn validate_derived_arrow_transfer(
    group: &mut impl StoreGroup,
    id: ObjectId,
    profile: ScriptProfile,
    code_cache: &mut BTreeMap<[u8; 32], Rc<ScriptProgram>>,
) -> Result<(), StoreError> {
    with_transfer_vm(group, profile, id, code_cache, |vm| {
        let closure = vm.read_closure(id)?;
        let program = vm.load_closure_program(closure.code)?;
        let function = program
            .functions()
            .get((closure.function - 1) as usize)
            .ok_or_else(|| super::invalid_code("missing transferred derived arrow entry"))?;
        if !profile.supports_derived_classes()
            || !function.is_arrow
            || !function.captures_derived_receiver
        {
            return Err(super::invalid_code(
                "invalid transferred derived arrow owner",
            ));
        }
        vm.check_guest_function_kind(id, function)?;
        vm.validate_ordinary_closure_realm(&closure)?;
        vm.validate_closure_scopes(id, &closure, function)?;
        let target = vm.read_new_target(id, function, &program, &closure)?;
        vm.restore_derived_arrow(id, &closure, &program, target.as_ref())?;
        Ok(())
    })
}

#[cfg(feature = "checkpoint-transfer")]
pub(crate) fn validate_class_element_arrow_transfer(
    group: &mut impl StoreGroup,
    id: ObjectId,
    profile: ScriptProfile,
    code_cache: &mut BTreeMap<[u8; 32], Rc<ScriptProgram>>,
) -> Result<(), StoreError> {
    with_transfer_vm(group, profile, id, code_cache, |vm| {
        let closure = vm.read_closure(id)?;
        let program = vm.load_closure_program(closure.code)?;
        let function = program
            .functions()
            .get((closure.function - 1) as usize)
            .ok_or_else(|| super::invalid_code("missing transferred class arrow entry"))?;
        if !profile.supports_public_class_elements()
            || !function.is_arrow
            || !function.inherits_home
            || program.class_arrow_home(closure.function).is_none()
        {
            return Err(super::invalid_code(
                "invalid transferred class element arrow",
            ));
        }
        vm.check_guest_function_kind(id, function)?;
        vm.validate_ordinary_closure_realm(&closure)?;
        vm.validate_closure_scopes(id, &closure, function)?;
        let home = vm.restore_method_home(id, function, true)?;
        let receiver = vm.read_arrow_this(id)?;
        vm.restore_class_element_origin(id, &closure, &program, home, Some(&receiver))?;
        Ok(())
    })
}

#[cfg(feature = "checkpoint-transfer")]
pub(crate) fn class_element_program_for_transfer(
    group: &mut impl StoreGroup,
    id: ObjectId,
    profile: ScriptProfile,
    code_cache: &mut BTreeMap<[u8; 32], Rc<ScriptProgram>>,
) -> Result<Rc<ScriptProgram>, StoreError> {
    with_transfer_vm(group, profile, id, code_cache, |vm| {
        let closure = vm.read_closure(id)?;
        let program = vm.load_closure_program(closure.code)?;
        let (companion, _) = vm.validate_class_constructor(id, &closure, &program, None)?;
        if matches!(
            program.class_site_at_offset(companion.function, companion.opener),
            Some((_, crate::compiler::Op::ClassBegin { .. }))
        ) {
            vm.validate_derived_closure_grant(closure.compartment, &program)?;
        }
        Ok(program)
    })
}

#[cfg(feature = "checkpoint-transfer")]
pub(crate) fn validate_private_closure_transfer(
    group: &mut impl StoreGroup,
    profile: ScriptProfile,
    id: ObjectId,
    code_cache: &mut BTreeMap<[u8; 32], Rc<ScriptProgram>>,
) -> Result<(), StoreError> {
    with_transfer_vm(group, profile, id, code_cache, |vm| {
        let closure = vm.read_closure(id)?;
        let program = vm.load_closure_program(closure.code)?;
        vm.validate_private_captures(&closure, &program)
    })
}
