//! Synchronous generator calls and object-owned suspended activations.

use std::rc::Rc;

use pigiron_promise_jobs::CompartmentId;

use crate::{
    compiler::{AwaitSite, Op, ScriptProgram},
    heap::{
        continuation::{generator_delegate_change, FrameLayout, SuspensionId},
        GeneratorStatus, Heap,
    },
    store::Change,
};

use super::{
    invalid_code,
    iterators::{is_guest_throw, require_object, IteratorRecord},
    realm::PropertyKey,
    values::truthy,
    Frame, Instruction, ObjectId, PendingKind, Stop, StoreGroup, Value, Vm, VmResult,
};

pub(crate) fn verified_generator_site(
    program: &ScriptProgram,
    function: usize,
    offset: u32,
    status: GeneratorStatus,
) -> Option<(AwaitSite, bool)> {
    let site = program.generator_site_at_offset(function, offset)?;
    let op = program
        .functions()
        .get(function.checked_sub(1)?)?
        .ops
        .get(site.op_index)?;
    let delegated = match (status, op) {
        (GeneratorStatus::Start, Op::GeneratorStart) | (GeneratorStatus::Yield, Op::Yield) => false,
        (GeneratorStatus::Yield, Op::YieldDelegate) => true,
        _ => return None,
    };
    Some((site, delegated))
}

#[derive(Clone, Copy)]
pub(super) struct Activation {
    pub(super) callee: ObjectId,
    pub(super) function: u32,
    pub(super) object: Option<ObjectId>,
    pub(super) suspended: bool,
    pub(super) async_head: Option<u64>,
}

impl Activation {
    pub(super) fn new(callee: ObjectId, function: u32) -> Self {
        Self {
            callee,
            function,
            object: None,
            suspended: false,
            async_head: None,
        }
    }
}

#[derive(Clone, Copy)]
pub(super) enum GeneratorMethod {
    Next,
    Return,
    Throw,
}

enum DelegateDispatch {
    Yield(Value),
    Normal(Value),
    Return(Value),
}

struct RestoredGenerator {
    program: Rc<ScriptProgram>,
    function: usize,
    site: usize,
    frame: Frame,
    delegate: Option<IteratorRecord>,
    changes: Vec<Change>,
}

impl<G: StoreGroup> Vm<'_, G> {
    pub(super) fn generator_start(
        &mut self,
        program: &ScriptProgram,
        index: usize,
    ) -> VmResult<Instruction> {
        let activation = self
            .frame
            .generator_activation
            .filter(|active| active.object.is_none())
            .ok_or_else(|| invalid_code("GeneratorStart requires a new activation"))?;
        let function = Value::Object(activation.callee);
        // Prototype lookup is after the complete formal and body declaration prologue.
        let candidate = self.iterator_get(&function, &PropertyKey::from("prototype"))?;
        let prototype = match candidate {
            Value::Object(_) | Value::Native(_) => candidate,
            _ => self.realm_intrinsic("Generator.prototype"),
        };
        self.charge(1)?;
        let object = self.heap.allocate_generator()?;
        self.heap.set_prototype_override(object, &prototype)?;
        self.suspend_generator(program, index, object, GeneratorStatus::Start, None)?;
        Ok(Instruction::Suspend(Value::Object(object)))
    }

    pub(super) fn generator_yield(
        &mut self,
        program: &ScriptProgram,
        index: usize,
        value: Value,
    ) -> VmResult<Instruction> {
        let object = self.active_generator_object()?;
        let result = self.iterator_result(value, false)?;
        self.suspend_generator(program, index, object, GeneratorStatus::Yield, None)?;
        Ok(Instruction::Suspend(result))
    }

    pub(super) fn generator_yield_delegate(
        &mut self,
        program: &ScriptProgram,
        index: usize,
        value: Value,
    ) -> VmResult<Instruction> {
        let mut delegate = self.get_iterator(&value)?;
        let step = self.generator_dispatch_delegate(
            &mut delegate,
            GeneratorMethod::Next,
            Value::Undefined,
        )?;
        self.generator_delegate_instruction(program, index, delegate, step)
    }

    fn generator_delegate_instruction(
        &mut self,
        program: &ScriptProgram,
        index: usize,
        delegate: IteratorRecord,
        dispatch: DelegateDispatch,
    ) -> VmResult<Instruction> {
        match dispatch {
            DelegateDispatch::Yield(result) => {
                let object = self.active_generator_object()?;
                self.suspend_generator(
                    program,
                    index,
                    object,
                    GeneratorStatus::Yield,
                    Some(&delegate),
                )?;
                Ok(Instruction::Suspend(result))
            }
            DelegateDispatch::Normal(value) => {
                self.push(value)?;
                Ok(Instruction::Next)
            }
            DelegateDispatch::Return(value) => Ok(Instruction::Return(value)),
        }
    }

    fn generator_dispatch_delegate(
        &mut self,
        delegate: &mut IteratorRecord,
        received: GeneratorMethod,
        input: Value,
    ) -> VmResult<DelegateDispatch> {
        self.charge(1)?;
        let method = match received {
            GeneratorMethod::Next => delegate.next.clone(),
            GeneratorMethod::Throw => {
                let Some(method) =
                    self.iterator_get_method(&delegate.iterator, &PropertyKey::from("throw"))?
                else {
                    self.iterator_close(delegate, Ok(()))?;
                    return Err(Stop::TYPE_ERROR);
                };
                method
            }
            GeneratorMethod::Return => {
                let Some(method) =
                    self.iterator_get_method(&delegate.iterator, &PropertyKey::from("return"))?
                else {
                    return Ok(DelegateDispatch::Return(input));
                };
                method
            }
        };
        let result = self.call(&delegate.iterator, &method, &[input])?;
        require_object(&result)?;
        let done = self.iterator_get(&result, &PropertyKey::from("done"))?;
        if !truthy(&done) {
            return Ok(DelegateDispatch::Yield(result));
        }
        let value = self.iterator_get(&result, &PropertyKey::from("value"))?;
        match received {
            GeneratorMethod::Return => Ok(DelegateDispatch::Return(value)),
            GeneratorMethod::Next | GeneratorMethod::Throw => Ok(DelegateDispatch::Normal(value)),
        }
    }

    fn active_generator_object(&self) -> VmResult<ObjectId> {
        self.frame
            .generator_activation
            .and_then(|active| active.object)
            .ok_or_else(|| invalid_code("Yield requires an executing generator"))
    }

    fn suspend_generator(
        &mut self,
        program: &ScriptProgram,
        index: usize,
        object: ObjectId,
        status: GeneratorStatus,
        delegate: Option<&IteratorRecord>,
    ) -> VmResult<()> {
        self.charge(1)?;
        let active = self
            .frame
            .generator_activation
            .ok_or_else(|| invalid_code("missing generator activation"))?;
        let artifact = self
            .frame
            .code
            .ok_or_else(|| invalid_code("missing generator artifact"))?;
        let site = program
            .generator_site(active.function as usize, index)
            .ok_or_else(|| invalid_code("unverified generator suspension site"))?;
        let header = FrameLayout {
            artifact,
            function: active.function,
            offset: site.byte_offset,
            callee: active.callee,
            home: CompartmentId(self.frame.compartment),
            global: self.frame.global,
            scope_count: 0,
            operand_count: 0,
            saved_completion_count: 0,
            pending_count: None,
            loop_count: 0,
            for_in_count: 0,
            pattern_count: 0,
            reference_count: 0,
            spread_count: 0,
            literal_count: 0,
            class_count: self.profile.supports_base_classes().then_some(0),
        };
        let id = SuspensionId::Generator(object);
        let (frame, ownership) = self.capture_activation(id, &site, header)?;
        let mut changes = frame.generator_changes(object)?;
        if let Some(delegate) = delegate {
            self.charge(1)?;
            for value in [&delegate.iterator, &delegate.next] {
                if let Value::String(units) = value {
                    self.charge_units(units.len())?;
                }
            }
            let point = crate::heap::continuation::generator_key(b"delegate/", object, None);
            self.meter_bigint_iterator_write(&point, delegate, 4)?;
            changes.push(generator_delegate_change(
                object,
                &delegate.iterator,
                &delegate.next,
            )?);
        }
        changes.extend(ownership);
        changes.push(Heap::<G>::generator_status_change(object, status));
        self.heap.group().stage(&changes, &[])?;
        self.frame
            .generator_activation
            .as_mut()
            .expect("active generator")
            .suspended = true;
        Ok(())
    }

    pub(super) fn generator_resume(
        &mut self,
        receiver: &Value,
        args: &[Value],
        method: GeneratorMethod,
    ) -> VmResult<Value> {
        self.charge(1)?;
        let Value::Object(object) = receiver else {
            return Err(Stop::TYPE_ERROR);
        };
        let status = self
            .heap
            .generator_status(*object)?
            .ok_or(Stop::TYPE_ERROR)?;
        if self.executing_generators.contains(object) {
            return Err(Stop::TYPE_ERROR);
        }
        let input = args.first().cloned().unwrap_or(Value::Undefined);
        if status == GeneratorStatus::Completed {
            return self.completed_generator_result(method, input);
        }
        self.charge(1)?;
        let RestoredGenerator {
            program,
            function,
            site,
            frame,
            delegate,
            mut changes,
        } = self.read_generator(*object, status)?;

        self.charge_frame_tombstones(SuspensionId::Generator(*object), &frame)?;
        if let Some(delegate) = &delegate {
            let point = crate::heap::continuation::generator_key(b"delegate/", *object, None);
            self.meter_bigint_tombstone(&point, [&delegate.iterator, &delegate.next])?;
        }

        if status == GeneratorStatus::Start && !matches!(method, GeneratorMethod::Next) {
            changes.push(Heap::<G>::generator_status_change(
                *object,
                GeneratorStatus::Completed,
            ));
            self.heap.group().stage(&changes, &[])?;
            return self.completed_generator_result(method, input);
        }

        self.heap.group().stage(&changes, &[])?;
        self.executing_generators.push(*object);
        let caller = std::mem::replace(&mut self.frame, frame);
        let completion = if status == GeneratorStatus::Start {
            self.execute_at(&program, function, site + 1)
        } else {
            self.run_generator(&program, function, site, delegate, method, input)
        };
        let yielded = self
            .frame
            .generator_activation
            .is_some_and(|active| active.suspended);
        self.frame = caller;
        self.executing_generators.pop();

        if yielded {
            return completion;
        }
        if completion.is_ok() || completion.as_ref().is_err_and(is_guest_throw) {
            self.heap.group().stage(
                &[Heap::<G>::generator_status_change(
                    *object,
                    GeneratorStatus::Completed,
                )],
                &[],
            )?;
        }
        self.iterator_result(completion?, true)
    }

    fn read_generator(
        &mut self,
        object: ObjectId,
        status: GeneratorStatus,
    ) -> VmResult<RestoredGenerator> {
        let header = self.heap.generator_header(object)?;
        let program = self.load_verified_program(header.artifact, false)?;
        let function = header.function as usize;
        let (site, delegated) = verified_generator_site(&program, function, header.offset, status)
            .ok_or_else(|| {
                invalid_code("generator status or offset disagrees with its suspension site")
            })?;
        let layout = header.layout(site.operand_count, site.saved_completion_count)?;
        let prototype = self
            .heap
            .prototype_override(object)?
            .ok_or_else(|| invalid_code("generator requires an explicit prototype"))?;
        self.check_value_reference(&prototype)?;
        let id = SuspensionId::Generator(object);
        let index = site.op_index;
        let ((mut frame, ownership), ()) =
            self.restore_activation(id, layout, &program, &site, |_| Ok(()))?;
        let delegate = if delegated {
            self.charge(1)?;
            let (iterator, next) = if self.profile.supports_bigint_primitive() {
                let point = crate::heap::continuation::generator_key(b"delegate/", object, None);
                let max = 4 + 2 * crate::heap::promise::MAX_VALUE_BYTES;
                let record = self
                    .read_bigint_record(&point, max, |bytes| {
                        super::bigint::bigint_iterator_width(bytes, 0)
                    })?
                    .ok_or_else(|| invalid_code("missing generator delegate"))?;
                self.heap.decode_generator_delegate(&record)?
            } else {
                self.heap.generator_delegate(object)?
            };
            self.check_frame_value(Some(&iterator), true)?;
            self.check_frame_value(Some(&next), true)?;
            Some(IteratorRecord {
                iterator,
                next,
                done: false,
            })
        } else {
            None
        };
        frame.generator_activation = Some(Activation {
            callee: header.callee,
            function: header.function,
            object: Some(object),
            suspended: false,
            async_head: None,
        });
        let mut changes = layout.consume_generator(object, delegated);
        changes.extend(ownership);
        Ok(RestoredGenerator {
            program,
            function,
            site: index,
            frame,
            delegate,
            changes,
        })
    }

    fn completed_generator_result(
        &mut self,
        method: GeneratorMethod,
        input: Value,
    ) -> VmResult<Value> {
        match method {
            GeneratorMethod::Next => self.iterator_result(Value::Undefined, true),
            GeneratorMethod::Return => self.iterator_result(input, true),
            GeneratorMethod::Throw => Err(Stop::Throw(input)),
        }
    }

    fn run_generator(
        &mut self,
        program: &ScriptProgram,
        function: usize,
        site: usize,
        delegate: Option<IteratorRecord>,
        method: GeneratorMethod,
        input: Value,
    ) -> VmResult<Value> {
        let mut pc = site + 1;
        let instruction = match delegate {
            Some(mut delegate) => self
                .generator_dispatch_delegate(&mut delegate, method, input)
                .and_then(|step| {
                    self.generator_delegate_instruction(program, site, delegate, step)
                }),
            None => match method {
                GeneratorMethod::Next => self.push(input).map(|()| Instruction::Next),
                GeneratorMethod::Return => Ok(Instruction::Return(input)),
                GeneratorMethod::Throw => Err(Stop::Throw(input)),
            },
        };
        let completion = match instruction {
            Ok(Instruction::Next) => None,
            Ok(Instruction::Suspend(value)) => return Ok(value),
            Ok(Instruction::Return(value)) => self.route_to_pc(
                program,
                function,
                site,
                &mut pc,
                PendingKind::Return,
                Some(value),
            )?,
            Ok(_) => return Err(invalid_code("unexpected delegated instruction")),
            Err(stop) => self.route_guest_throw(program, function, site, &mut pc, stop)?,
        };
        match completion {
            Some(value) => Ok(value),
            None => self.execute_at(program, function, pc),
        }
    }
}

#[cfg(feature = "checkpoint-transfer")]
pub(crate) fn validate_generator_frame<G: StoreGroup>(
    group: &mut G,
    profile: crate::compiler::ScriptProfile,
    id: ObjectId,
    status: GeneratorStatus,
    code_cache: &mut std::collections::BTreeMap<[u8; 32], Rc<ScriptProgram>>,
) -> Result<bool, crate::store::StoreError> {
    use super::{corrupt, promises, FuelAccounting};

    if status == GeneratorStatus::Completed {
        return Ok(false);
    }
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
    let result = vm.read_generator(id, status);
    *code_cache = vm.code_cache;
    match result {
        Ok(restored) => Ok(restored.delegate.is_some()),
        Err(Stop::Store(error)) => Err(error),
        Err(_) => Err(corrupt("invalid persisted generator frame")),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use crate::{
        compiler::ScriptProfile,
        program_wire::{
            compile_artifact_for_profile, install_for_profile, resolve_identity_for_profile,
        },
        store::{MemoryStore, NextHead, Publication, Store},
        vm::{
            compartment_global, create_generators_compartment, key_units, promises, run_delivery,
            DeliveryProgress, FuelAccounting,
        },
    };

    use super::*;

    #[test]
    fn generator_dispatch_cost_is_independent_of_artifact_cache_order() {
        let profile = ScriptProfile::Generators;
        let store = MemoryStore::new();
        let source = "
            function* body() { yield 1; yield 2; }
            var left = body(), right = body();
            left.next(); right.next();
        ";
        let artifact = compile_artifact_for_profile(source, profile).unwrap();
        let code = artifact.identity();
        let mut group = store.begin(None).unwrap();
        create_generators_compartment(&mut group, 1, &[]).unwrap();
        install_for_profile(&mut group, 1, &artifact, profile).unwrap();
        assert!(matches!(
            run_delivery(&mut group, 1, source, 10_000).unwrap(),
            DeliveryProgress::Quiescent { .. }
        ));
        let global = compartment_global(&mut group, 1).unwrap().unwrap();
        let left = Heap::new(&mut group)
            .get_property(global, &key_units("left"))
            .unwrap();
        let right = Heap::new(&mut group)
            .get_property(global, &key_units("right"))
            .unwrap();
        let verified = Rc::new(resolve_identity_for_profile(&mut group, &code, profile).unwrap());
        let format_version = group.checkpoint_format().to_owned();
        assert!(matches!(
            group.commit(
                NextHead {
                    revision: "saved".into(),
                    format_version,
                    consumer: vec![],
                },
                &[]
            ),
            Publication::Committed(_)
        ));

        let run = |receiver: &Value, primed: bool, budget: u64| {
            let mut group = store.begin(Some("saved")).unwrap();
            group.begin_delivery().unwrap();
            let mut vm = Vm {
                heap: Heap::new(&mut group),
                frame: Frame::new(1, global, Value::Undefined, None, Vec::new()),
                call_depth: 1,
                private_live_owners: Default::default(),
                active_array_iterators: Vec::new(),
                executing_generators: Vec::new(),
                aggregate_error_list: Default::default(),
                reflect_list: Default::default(),
                descriptor_keys: Default::default(),
                json_usage: Default::default(),
                code_cache: if primed {
                    BTreeMap::from([(code, Rc::clone(&verified))])
                } else {
                    BTreeMap::new()
                },
                meter_artifact_loads: true,
                fuel: FuelAccounting {
                    schedule: profile.schedule(),
                    initial: budget,
                    consumed: 0,
                    remaining: budget,
                },
                profile,
                script_association: promises::ActiveScript::Bound(None),
                output_records: 0,
                output_bytes: 0,
            };
            let result = vm.generator_resume(receiver, &[], GeneratorMethod::Next);
            if let Ok(Value::Object(result)) = result {
                assert_eq!(
                    vm.heap.get_property(result, &key_units("value")).unwrap(),
                    Value::Number(2.0)
                );
                assert_eq!(
                    vm.heap.get_property(result, &key_units("done")).unwrap(),
                    Value::Bool(false)
                );
            } else {
                assert!(matches!(result, Err(Stop::Fuel)), "{result:?}");
            }
            (result.is_ok(), vm.fuel.consumed)
        };
        let (success, cost) = run(&left, false, 10_000);
        assert!(success);
        for (first, second) in [(&left, &right), (&right, &left)] {
            for (receiver, primed) in [(first, false), (second, true)] {
                assert_eq!(run(receiver, primed, cost), (true, cost));
                assert_eq!(run(receiver, primed, cost - 1), (false, cost - 1));
            }
        }
    }
}
