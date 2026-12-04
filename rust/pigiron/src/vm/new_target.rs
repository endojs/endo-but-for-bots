//! Lexical new.target activation and constructor authority.

use crate::{
    compiler::{ClassRole, Function},
    heap::{
        arrow_new_target::{
            arrow_new_target_key, decode_arrow_new_target, is_manifest_constructor,
            MAX_ARROW_NEW_TARGET_BYTES,
        },
        encode_value, encoded_value_width, ObjectId, ObjectKind, Value,
    },
    store::{Change, StoreGroup},
};

use super::{closures::Closure, invalid_code, read_point, Stop, Vm, VmResult, MAX_CALL_DEPTH};

pub(super) fn same_target(left: &Value, right: &Value) -> bool {
    match (left, right) {
        (Value::Native(left), Value::Native(right)) => {
            left == right
                || left
                    .intrinsic_identity()
                    .is_some_and(|id| Some(id) == right.intrinsic_identity())
        }
        (Value::Object(left), Value::Object(right)) => left == right,
        _ => false,
    }
}

impl<G: StoreGroup> Vm<'_, G> {
    pub(super) fn capture_new_target(&mut self, owner: ObjectId) -> VmResult<Change> {
        // The activation slot contains an already authenticated constructor or
        // undefined. It cannot contain a large guest allocation.
        let width = encoded_value_width(&self.frame.new_target);
        if width > MAX_ARROW_NEW_TARGET_BYTES {
            return Err(invalid_code("oversized active new.target"));
        }
        self.charge(1)?;
        self.charge(width as u64)?;
        Ok(Change::Put(
            arrow_new_target_key(owner),
            encode_value(&self.frame.new_target),
        ))
    }

    pub(super) fn read_new_target(
        &mut self,
        owner: ObjectId,
        function: &Function,
        program: &crate::compiler::ScriptProgram,
        closure: &Closure,
    ) -> VmResult<Option<Value>> {
        if !self.profile.supports_new_target() {
            return Ok(None);
        }
        self.charge(1)?;
        let record = read_point(
            self.heap.group(),
            arrow_new_target_key(owner),
            MAX_ARROW_NEW_TARGET_BYTES,
        )?;
        let Some(record) = record else {
            if function.captures_new_target {
                return Err(invalid_code("missing arrow new.target companion"));
            }
            return Ok(None);
        };
        self.charge(record.len() as u64)?;
        if !function.captures_new_target || !function.is_arrow {
            return Err(invalid_code("unexpected arrow new.target companion"));
        }
        let value = decode_arrow_new_target(&record, self.profile)?;
        if program.class_arrow_new_target_is_synthetic(closure.function) {
            if value != Value::Undefined {
                return Err(invalid_code(
                    "synthetic arrow has a defined new.target capture",
                ));
            }
            if program.class_arrow_home(closure.function).is_none() {
                self.validate_derived_closure_grant(closure.compartment, program)?;
            }
        }
        if matches!(value, Value::Object(_)) && !self.authenticate_new_target(&value)? {
            return Err(invalid_code("captured new.target is not a constructor"));
        }
        Ok(Some(value))
    }

    // This is a role proof for a secondary constructor operand, not a call.
    // Walking the bound target identities is bounded by the dispatch depth;
    // it never loads bound arguments or reads the public prototype property.
    pub(super) fn authenticate_new_target(&mut self, target: &Value) -> VmResult<bool> {
        self.authenticate_constructor_target(target, false)
    }

    pub(super) fn authenticate_derived_new_target(&mut self, target: &Value) -> VmResult<bool> {
        self.authenticate_constructor_target(target, true)
    }

    fn authenticate_constructor_target(
        &mut self,
        target: &Value,
        check_grant: bool,
    ) -> VmResult<bool> {
        let mut target = match target {
            Value::Object(id) => Value::Object(*id),
            Value::Native(native) => Value::Native(*native),
            _ => return Ok(false),
        };
        for _ in 0..MAX_CALL_DEPTH {
            self.charge(1)?;
            match target {
                Value::Native(native) => return Ok(is_manifest_constructor(native, self.profile)),
                Value::Object(id) => {
                    if self.profile.has_proxy()
                        && self.heap.proxy_brand(id)? == Some(ObjectKind::Proxy)
                    {
                        return self.is_constructor(&target);
                    }
                    if self.checked_kind(id)? != ObjectKind::Function
                        || self.heap.is_method_function(id)?
                    {
                        return Ok(false);
                    }
                    if let Some(constructible) = self.heap.bound_constructible(id)? {
                        if !constructible {
                            return Ok(false);
                        }
                        target = self.read_bound_target(id, constructible)?;
                        continue;
                    }
                    if self.heap.resolver_slots(id)?.is_some()
                        || self.heap.promise_callback(id)?.is_some()
                    {
                        return Ok(false);
                    }
                    if self.heap.is_compartment_constructor(id)? {
                        return Ok(self.heap.is_plain_function(id)?);
                    }
                    if !self.heap.is_constructible_guest_function(id)? {
                        return Ok(false);
                    }
                    return self.authenticate_guest_constructor(id, check_grant);
                }
                _ => return Ok(false),
            }
        }
        Err(Stop::Resource("call-depth"))
    }

    fn authenticate_guest_constructor(
        &mut self,
        id: ObjectId,
        check_grant: bool,
    ) -> VmResult<bool> {
        self.charge(1)?;
        let closure = self.read_closure(id)?;
        let program = self.load_closure_program(closure.code)?;
        let function = program
            .functions()
            .get((closure.function - 1) as usize)
            .ok_or_else(|| invalid_code("missing new.target constructor entry"))?;
        if check_grant
            && !matches!(
                function.class_role,
                Some(ClassRole::ExplicitDerivedConstructor | ClassRole::DefaultDerivedConstructor)
            )
        {
            self.validate_derived_closure_grant(closure.compartment, &program)?;
        }
        self.check_guest_function_kind(id, function)?;
        match function.class_role {
            Some(
                ClassRole::ExplicitConstructor
                | ClassRole::DefaultConstructor
                | ClassRole::ExplicitDerivedConstructor
                | ClassRole::DefaultDerivedConstructor,
            ) => {
                self.invocation_method_home(id, &closure, &program, function, true)?;
            }
            Some(ClassRole::FieldInitializer | ClassRole::StaticBlock) => {
                return Err(invalid_code(
                    "private class element is not an effective constructor",
                ))
            }
            Some(ClassRole::Member) => return Ok(false),
            None => {
                self.validate_ordinary_closure_realm(&closure)?;
                self.charge(closure.scopes.len() as u64)?;
                self.validate_closure_scopes(id, &closure, function)?;
            }
        }
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use crate::{
        heap::{ErrorKind, Heap, Native},
        program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
        store::{MemoryStore, Store, StoreGroup},
        vm::{
            compartment_global, create_new_target_compartment, evaluate_delivery, key_units,
            promises::ActiveScript, Frame, FuelAccounting,
        },
    };

    use super::*;

    #[test]
    fn alternate_constructor_target_survives_bound_hops_and_enters_guest_frames() {
        let source = "
            var defaults = 0;
            function Target() {}
            function Ordinary(value = ++defaults) {
                this.value = value;
                this.arrow = () => new.target;
            }
            class Class {
                constructor(value) {
                    this.value = value;
                    this.arrow = () => new.target;
                }
            }
            var BoundError = Error.bind({ignored: true}, 'bound');
            var BoundTarget = Target.bind(null);
            Object.defineProperty(BoundTarget, 'prototype', {get() { throw 17; }});
            var boundPrototypeReads = 0;
            var OwnPrototype = Target.bind(null);
            Object.defineProperty(OwnPrototype, 'prototype', {
                get() { boundPrototypeReads++; return Target.prototype; }
            });
            var Fake = () => 0;
            Fake.prototype = Target.prototype;
        ";
        let profile = ScriptProfile::NewTarget;
        let store = MemoryStore::new();
        let mut group = store.begin(None).unwrap();
        create_new_target_compartment(&mut group, 1, &[]).unwrap();
        let artifact = compile_artifact_for_profile(source, profile).unwrap();
        install_for_profile(&mut group, 1, &artifact, profile).unwrap();
        let (_, result) = evaluate_delivery(&mut group, 1, source, 100_000).unwrap();
        assert!(matches!(result, Some(Ok(_))));
        let global = compartment_global(&mut group, 1).unwrap().unwrap();
        group.begin_delivery().unwrap();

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
            code_cache: BTreeMap::new(),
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
        let target = vm.get_property(&global, &key_units("Target")).unwrap();
        let prototype = vm.get_property(&target, &key_units("prototype")).unwrap();
        let bound_error = vm.get_property(&global, &key_units("BoundError")).unwrap();
        let result = vm
            .construct_with_new_target(&bound_error, &target, &[])
            .unwrap();
        let Value::Object(id) = result else {
            panic!("expected Error object, got {result:?}");
        };
        assert_eq!(
            vm.heap.kind(id).unwrap(),
            ObjectKind::Error(ErrorKind::Error)
        );
        assert_eq!(vm.binding_prototype(&result).unwrap(), prototype);
        assert_eq!(
            vm.get_property(&result, &key_units("message")).unwrap(),
            Value::from("bound")
        );

        let ordinary = vm.get_property(&global, &key_units("Ordinary")).unwrap();
        let class = vm.find_binding("Class").unwrap().unwrap().1.value.unwrap();
        for constructor in [&ordinary, &class] {
            let result = vm
                .construct_with_new_target(constructor, &target, &[Value::Number(6.0)])
                .unwrap();
            assert_eq!(vm.binding_prototype(&result).unwrap(), prototype);
            assert_eq!(
                vm.get_property(&result, &key_units("value")).unwrap(),
                Value::Number(6.0)
            );
            let arrow = vm.get_property(&result, &key_units("arrow")).unwrap();
            assert_eq!(vm.call(&Value::Undefined, &arrow, &[]).unwrap(), target);
        }

        let bound_target = vm.get_property(&global, &key_units("BoundTarget")).unwrap();
        let compartment = vm.get_property(&global, &key_units("Compartment")).unwrap();
        let child = vm
            .construct_with_new_target(&compartment, &bound_target, &[])
            .unwrap();
        assert_eq!(
            vm.binding_prototype(&child).unwrap(),
            vm.realm_intrinsic("Compartment.prototype")
        );
        assert!(matches!(
            vm.construct_with_new_target(&ordinary, &bound_target, &[]),
            Err(Stop::Throw(Value::Number(17.0)))
        ));
        assert_eq!(
            vm.get_property(&global, &key_units("defaults")).unwrap(),
            Value::Number(0.0)
        );

        let bound_target = vm
            .get_property(&global, &key_units("OwnPrototype"))
            .unwrap();
        let result = vm
            .construct_with_new_target(&ordinary, &bound_target, &[])
            .unwrap();
        assert_eq!(vm.binding_prototype(&result).unwrap(), prototype);
        let arrow = vm.get_property(&result, &key_units("arrow")).unwrap();
        assert_eq!(
            vm.call(&Value::Undefined, &arrow, &[]).unwrap(),
            bound_target
        );
        assert_eq!(
            vm.get_property(&global, &key_units("boundPrototypeReads"))
                .unwrap(),
            Value::Number(1.0)
        );

        let fake = vm.get_property(&global, &key_units("Fake")).unwrap();
        assert!(matches!(
            vm.construct_with_new_target(&ordinary, &fake, &[]),
            Err(Stop::Abrupt(super::super::GuestError::TypeError))
        ));

        let alias = Value::Native(Native::ErrorConstructor(ErrorKind::Error));
        let result = vm
            .construct_with_new_target(&ordinary, &alias, &[])
            .unwrap();
        let arrow = vm.get_property(&result, &key_units("arrow")).unwrap();
        let error = vm.realm_intrinsic("Error");
        assert_eq!(vm.call(&Value::Undefined, &arrow, &[]).unwrap(), error);
    }
}
