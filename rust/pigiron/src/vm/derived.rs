//! Live derived receiver bindings and superclass dispatch.

use std::rc::Rc;

use crate::{
    compiler::{ClassRole, ScriptProgram},
    heap::{
        classes::{ClassConstructor, ClassLifecycle},
        derived::{
            derived_arrow_key, derived_binding_key, DerivedBinding, MAX_DERIVED_BINDING_BYTES,
        },
    },
};

use super::{
    closures::{arrow_this_key, Closure},
    invalid_code, read_point, Change, ObjectId, Stop, StoreGroup, Value, Vm, VmResult,
};

#[derive(Clone)]
pub(super) struct DerivedContext {
    pub(super) scope: ObjectId,
    pub(super) constructor: ObjectId,
    pub(super) target: Value,
    pub(super) fields: Option<(ClassConstructor, Rc<Closure>)>,
}

impl<G: StoreGroup> Vm<'_, G> {
    pub(super) fn validate_derived_closure_grant(
        &mut self,
        compartment: u64,
        program: &ScriptProgram,
    ) -> VmResult<()> {
        self.charge(1)?;
        crate::program_wire::validate_closure_grant(self.heap.group(), compartment, program)
            .map_err(|error| match error {
                crate::program_wire::ProgramError::Store(error) => Stop::Store(error),
                _ => invalid_code("invalid derived closure grant"),
            })
    }

    pub(super) fn read_derived_binding(&mut self, scope: ObjectId) -> VmResult<DerivedBinding> {
        self.charge(1)?;
        let bytes = read_point(
            self.heap.group(),
            derived_binding_key(scope),
            MAX_DERIVED_BINDING_BYTES,
        )?
        .ok_or_else(|| invalid_code("missing derived receiver binding"))?;
        self.charge(bytes.len() as u64)?;
        Ok(DerivedBinding::decode(&bytes, self.profile)?)
    }

    fn current_derived_binding(&mut self) -> VmResult<(ObjectId, DerivedBinding)> {
        let context = self
            .frame
            .derived
            .clone()
            .ok_or_else(|| invalid_code("missing active derived receiver binding"))?;
        let binding = self.read_derived_binding(context.scope)?;
        if binding.constructor != context.constructor || binding.target != context.target {
            return Err(invalid_code("changed derived receiver authority"));
        }
        Ok((context.scope, binding))
    }

    pub(super) fn load_derived_receiver(&mut self) -> VmResult<Value> {
        self.charge(1)?;
        let (_, binding) = self.current_derived_binding()?;
        let receiver = binding.receiver.ok_or(Stop::REFERENCE_ERROR)?;
        self.check_derived_object_reference(&receiver)?;
        Ok(receiver)
    }

    pub(super) fn super_class_snapshot(&mut self, constructor: ObjectId) -> VmResult<Value> {
        self.charge(1)?;
        let superclass = self.binding_prototype(&Value::Object(constructor))?;
        self.check_value_reference(&superclass)?;
        Ok(superclass)
    }

    pub(super) fn super_class_construct(
        &mut self,
        superclass: &Value,
        target: &Value,
        args: &[Value],
    ) -> VmResult<Value> {
        self.charge(1)?;
        if !self.is_constructor(superclass)? {
            return Err(Stop::TYPE_ERROR);
        }
        self.construct_with_checked_new_target(superclass, target, args)
    }

    pub(super) fn super_call(&mut self, superclass: Value, args: &[Value]) -> VmResult<Value> {
        let target = self
            .frame
            .derived
            .as_ref()
            .ok_or_else(|| invalid_code("missing active super call target"))?
            .target
            .clone();
        let receiver = self.super_class_construct(&superclass, &target, args)?;
        self.charge(1)?;
        let (scope, mut binding) = self.current_derived_binding()?;
        if binding.receiver.is_some() {
            return Err(Stop::REFERENCE_ERROR);
        }
        if !matches!(receiver, Value::Object(_) | Value::Native(_)) {
            return Err(invalid_code("constructor returned a nonobject receiver"));
        }
        binding.receiver = Some(receiver.clone());
        self.charge(1 + binding.width() as u64)?;
        self.heap.group().stage(
            &[Change::Put(derived_binding_key(scope), binding.encode())],
            &[],
        )?;
        let authority = self
            .frame
            .derived
            .as_ref()
            .and_then(|context| context.fields.clone());
        if let Some((companion, closure)) = authority {
            let program = self.load_closure_program(closure.code)?;
            self.initialize_instance_fields(
                &program,
                binding.constructor,
                companion,
                &closure,
                &receiver,
                true,
            )?;
        }
        Ok(receiver)
    }

    pub(super) fn derived_field_authority(
        &self,
        companion: Option<ClassConstructor>,
        closure: &Closure,
        program: &ScriptProgram,
    ) -> VmResult<Option<(ClassConstructor, Rc<Closure>)>> {
        if !self.profile.supports_public_class_elements() {
            return Ok(None);
        }
        let companion = companion.ok_or_else(|| invalid_code("missing derived field authority"))?;
        let plan = Self::instance_field_plan(program, companion)?;
        Ok((!plan.instance_fields.is_empty()).then(|| (companion, Rc::new(closure.clone()))))
    }

    pub(super) fn check_no_derived_arrow_capture(&mut self, id: ObjectId) -> VmResult<()> {
        self.charge(1)?;
        if read_point(self.heap.group(), derived_arrow_key(id), 0)?.is_some() {
            return Err(invalid_code("unexpected derived arrow companion"));
        }
        Ok(())
    }

    pub(super) fn capture_derived_arrow(&mut self, id: ObjectId) -> VmResult<Change> {
        let scope = self
            .frame
            .derived
            .as_ref()
            .ok_or_else(|| invalid_code("derived arrow lacks a receiver context"))?
            .scope;
        self.charge(9)?;
        Ok(Change::Put(
            derived_arrow_key(id),
            scope.to_bytes().to_vec(),
        ))
    }

    pub(super) fn check_derived_object_reference(&mut self, value: &Value) -> VmResult<()> {
        if let Value::Object(id) = value {
            self.charge(1)?;
            if self.heap.is_derived_scope(*id)? {
                return Err(invalid_code("derived scope used as a guest object"));
            }
            return Ok(());
        }
        self.check_value_reference(value)
    }

    pub(super) fn validate_derived_binding_authority(
        &mut self,
        scope: ObjectId,
        binding: &DerivedBinding,
        arrow: Option<ObjectId>,
    ) -> VmResult<(Closure, ClassConstructor)> {
        self.charge(1)?;
        let frontier = self.heap.derived_object_frontier()?;
        for value in std::iter::once(&binding.target).chain(binding.receiver.iter()) {
            let identity = match value {
                Value::Object(id)
                | Value::Native(crate::heap::Native::ByteOut { identity: id, .. }) => Some(*id),
                _ => None,
            };
            if identity.is_some_and(|id| id > frontier) {
                return Err(invalid_code(
                    "derived receiver reference exceeds allocation frontier",
                ));
            }
        }
        if scope > frontier || arrow.is_some_and(|arrow| arrow > frontier) {
            return Err(invalid_code(
                "derived authority exceeds allocation frontier",
            ));
        }
        self.charge(1)?;
        if scope <= binding.constructor || !self.heap.is_derived_scope(scope)? {
            return Err(invalid_code("invalid derived activation scope"));
        }
        self.charge(1)?;
        let constructor = self.read_closure(binding.constructor)?;
        let program = self.load_closure_program(constructor.code)?;
        let function = &program
            .functions()
            .get((constructor.function - 1) as usize)
            .ok_or_else(|| invalid_code("missing derived binding constructor"))?;
        if function.class_role != Some(ClassRole::ExplicitDerivedConstructor) {
            return Err(invalid_code("invalid derived binding constructor role"));
        }
        let (companion, _) = self.validate_class_constructor(
            binding.constructor,
            &constructor,
            &program,
            Some(ClassLifecycle::Complete),
        )?;
        if !self.authenticate_derived_new_target(&binding.target)? {
            return Err(invalid_code("invalid derived binding effective target"));
        }
        if let Some(receiver) = &binding.receiver {
            self.check_derived_object_reference(receiver)?;
        }
        Ok((constructor, companion))
    }

    pub(super) fn restore_derived_arrow(
        &mut self,
        id: ObjectId,
        closure: &Closure,
        program: &ScriptProgram,
        captured_target: Option<&Value>,
    ) -> VmResult<(DerivedContext, Option<Value>)> {
        self.validate_derived_closure_grant(closure.compartment, program)?;
        let site = program
            .derived_arrow_site(closure.function)
            .ok_or_else(|| invalid_code("missing verified derived arrow site"))?;
        self.charge(1)?;
        let pointer = read_point(self.heap.group(), derived_arrow_key(id), 8)?
            .ok_or_else(|| invalid_code("missing derived arrow binding pointer"))?;
        self.charge(pointer.len() as u64)?;
        let scope = ObjectId::read(&pointer)?;
        if scope >= id {
            return Err(invalid_code("invalid derived arrow scope ordering"));
        }
        self.charge(1)?;
        if read_point(self.heap.group(), arrow_this_key(id), 0)?.is_some() {
            return Err(invalid_code(
                "derived arrow contains scalar receiver metadata",
            ));
        }
        let binding = self.read_derived_binding(scope)?;
        let (constructor, companion) =
            self.validate_derived_binding_authority(scope, &binding, Some(id))?;
        if constructor.code != closure.code
            || constructor.function != site.constructor
            || constructor.compartment != closure.compartment
            || constructor.global != closure.global
            || captured_target.is_some_and(|target| *target != binding.target)
        {
            return Err(invalid_code(
                "derived arrow disagrees with binding authority",
            ));
        }
        for (index, capture) in constructor.scopes.iter().enumerate() {
            self.charge(1)?;
            if closure.scopes.get(index) != Some(capture) {
                return Err(invalid_code("derived arrow capture prefix mismatch"));
            }
        }
        self.charge(1)?;
        if closure.scopes.get(constructor.scopes.len()) != Some(&scope) {
            return Err(invalid_code("derived arrow activation scope mismatch"));
        }
        Ok((
            DerivedContext {
                scope,
                constructor: binding.constructor,
                target: binding.target,
                fields: self.derived_field_authority(Some(companion), &constructor, program)?,
            },
            binding.receiver,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        compiler::ScriptProfile,
        heap::Heap,
        program_wire::{
            compile_artifact_for_profile, install_for_profile, resolve_identity_for_profile,
        },
        store::{MemoryStore, PointKey, Space, Store, StoreErrorKind},
        vm::{
            compartment_global, create_derived_classes_compartment, evaluate_delivery, key_units,
            promises::ActiveScript, Frame, FuelAccounting, GuestError,
        },
    };

    #[test]
    fn selected_arrow_validates_alternate_target_grant_through_bound_layers() {
        let profile = ScriptProfile::DerivedClasses;
        let store = MemoryStore::new();
        let mut group = store.begin(None).unwrap();
        create_derived_classes_compartment(&mut group, 1, &[]).unwrap();
        let target_script = "function Alternate() {} var Bound = Alternate.bind(null).bind(null);";
        let creator_script = "var saved;
            class Creator extends Object { constructor() { return () => this; } }";
        let invocation = "try { saved(); } catch (error) { error instanceof ReferenceError; }";
        let mut target_grant = None;
        for source in [target_script, creator_script, invocation] {
            let artifact = compile_artifact_for_profile(source, profile).unwrap();
            install_for_profile(&mut group, 1, &artifact, profile).unwrap();
            if source == target_script {
                let program =
                    resolve_identity_for_profile(&mut group, &artifact.identity(), profile)
                        .unwrap();
                target_grant = program.source_digest();
            }
            if source != invocation {
                assert!(matches!(
                    evaluate_delivery(&mut group, 1, source, 100_000).unwrap().1,
                    Some(Ok(_))
                ));
            }
        }

        let global = compartment_global(&mut group, 1).unwrap().unwrap();
        group.begin_delivery().unwrap();
        {
            let mut vm = Vm {
                heap: Heap::new(&mut group),
                frame: Frame::new(1, global, Value::Undefined, None, Vec::new()),
                call_depth: 0,
                private_live_owners: Default::default(),
                active_array_iterators: Vec::new(),
                executing_generators: Vec::new(),
                aggregate_error_list: Default::default(),
                reflect_list: Default::default(),
                descriptor_keys: Default::default(),
                json_usage: Default::default(),
                code_cache: Default::default(),
                meter_artifact_loads: true,
                fuel: FuelAccounting {
                    schedule: profile.schedule(),
                    initial: 100_000,
                    consumed: 0,
                    remaining: 100_000,
                },
                profile,
                script_association: ActiveScript::Bound(None),
                output_records: 0,
                output_bytes: 0,
            };
            let global = Value::Object(global);
            let target = vm.get_property(&global, &key_units("Bound")).unwrap();
            let constructor = vm
                .find_binding("Creator")
                .unwrap()
                .unwrap()
                .1
                .value
                .unwrap();
            let saved = vm
                .construct_with_new_target(&constructor, &target, &[])
                .unwrap();
            assert!(matches!(
                vm.call(&Value::Undefined, &saved, &[]),
                Err(Stop::Abrupt(GuestError::ReferenceError))
            ));
            vm.set_property(&global, &key_units("saved"), &saved)
                .unwrap();
        }
        group.finish_delivery().unwrap();
        assert!(matches!(
            evaluate_delivery(&mut group, 1, invocation, 100_000)
                .unwrap()
                .1,
            Some(Ok(Value::Bool(true)))
        ));
        group
            .stage_group(&[Change::Delete(PointKey {
                space: Space::Execution,
                key: [
                    b"admit:".as_slice(),
                    &1u64.to_be_bytes(),
                    &target_grant.unwrap(),
                ]
                .concat(),
            })])
            .unwrap();
        assert_eq!(
            evaluate_delivery(&mut group, 1, invocation, 100_000)
                .err()
                .expect("selected arrow accepted a missing target grant")
                .kind,
            StoreErrorKind::Corrupt,
        );
    }
}
