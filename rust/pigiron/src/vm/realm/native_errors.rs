//! Profile 26 Error construction and trusted inspection of thrown Error objects.

use crate::{
    heap::{ErrorKind, ObjectId, ObjectKind, Value},
    store::StoreGroup,
};

use super::{invalid_code, is_object, key_units, PropertyKey, Vm, VmResult};
use crate::vm::native::argument;

impl<G: StoreGroup> Vm<'_, G> {
    pub(in crate::vm) fn construct_native_error(
        &mut self,
        kind: ErrorKind,
        new_target: &Value,
        args: &[Value],
    ) -> VmResult<Value> {
        let prototype = self.get_property_with_edges(new_target, &key_units("prototype"), true)?;
        let default = self.realm_intrinsic(kind.prototype_name());

        self.charge(1)?;
        let error = self.heap.allocate(ObjectKind::Error(kind))?;
        if is_object(&prototype) && prototype != default {
            self.charge(1)?;
            self.write_binding_prototype(error, &prototype)?;
        }

        let message = argument(args, 0);
        if *message != Value::Undefined {
            let primitive = self.primitive(message, true)?;
            let message = Value::String(self.string(&primitive)?);
            self.define_error_property(error, "message", &message)?;
        }

        let options = argument(args, 1);
        if is_object(options) {
            let cause = PropertyKey::from("cause");
            if self
                .lookup_binding_property(options, &cause, true)?
                .is_some()
            {
                let value = self.get_binding_property(options, &cause, true)?;
                self.define_error_property(error, "cause", &value)?;
            }
        }
        Ok(Value::Object(error))
    }

    fn define_error_property(
        &mut self,
        error: ObjectId,
        name: &str,
        value: &Value,
    ) -> VmResult<()> {
        self.charge(1)?;
        if let Value::String(units) = value {
            self.charge_units(units.len())?;
        }
        if !self
            .heap
            .define_data_property(error, &key_units(name), value, true, false, true)?
        {
            return Err(invalid_code("cannot define fresh Error property"));
        }
        Ok(())
    }
}

/// Identify the visible canonical constructor through descriptor lookup without
/// invoking any getter. An unbranded thrown value has no native Error type.
#[cfg(feature = "conformance-cli")]
pub fn thrown_native_error_type(
    group: &mut impl StoreGroup,
    compartment: u64,
    value: &Value,
) -> Result<Option<&'static str>, crate::store::StoreError> {
    use std::collections::BTreeMap;

    use crate::heap::{Heap, OwnProperty};
    use crate::vm::{
        compartment_global, corrupt, execution_profile, promises::ActiveScript, Frame,
        FuelAccounting, Stop,
    };

    let Value::Object(id) = value else {
        return Ok(None);
    };
    let profile = execution_profile(group)?;
    if !profile.supports_native_errors() {
        return Err(corrupt(
            "native Error inspection requires checkpoint format 26",
        ));
    }
    let global = compartment_global(group, compartment)?
        .ok_or_else(|| corrupt("missing compartment for native Error inspection"))?;
    let mut heap = Heap::new(group);
    if !matches!(heap.kind(*id)?, ObjectKind::Error(_)) {
        return Ok(None);
    }
    let mut vm = Vm {
        heap,
        frame: Frame::new(compartment, global, Value::Undefined, None, Vec::new()),
        call_depth: 0,
        active_array_iterators: Vec::new(),
        code_cache: BTreeMap::new(),
        meter_artifact_loads: false,
        fuel: FuelAccounting {
            schedule: profile.schedule(),
            initial: 0,
            consumed: 0,
            remaining: 0,
        },
        profile,
        script_association: ActiveScript::Unbound {
            code: [0; 32],
            compartment,
        },
        output_records: 0,
        output_bytes: 0,
    };
    let property = vm
        .lookup_binding_property(value, &PropertyKey::from("constructor"), false)
        .map_err(|stop| match stop {
            Stop::Store(error) => error,
            Stop::Resource(resource) => corrupt(resource),
            _ => corrupt("invalid native Error constructor lookup"),
        })?;
    Ok(property
        .and_then(OwnProperty::into_data)
        .and_then(|value| match value {
            Value::Native(native) => native.error_constructor_kind().map(ErrorKind::name),
            _ => None,
        }))
}

#[cfg(test)]
mod tests {
    use crate::{
        heap::{Heap, Native, ObjectKind, Value},
        program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
        store::{memory::MemoryGroup, MemoryStore, PointKey, Space, Store, StoreGroup},
        vm::{
            compartment_global, create_native_errors_compartment, evaluate_delivery, key_units,
            promises::ActiveScript, DeliveryProgress, Frame, FuelAccounting, Stop, Vm,
        },
    };

    const PROFILE: ScriptProfile = ScriptProfile::NativeErrors;
    const BUDGET: u64 = 100_000;

    fn fuel(budget: u64) -> FuelAccounting {
        FuelAccounting {
            schedule: PROFILE.schedule(),
            initial: budget,
            consumed: 0,
            remaining: budget,
        }
    }

    fn with_vm(seed: &str, test: impl FnOnce(&mut Vm<'_, MemoryGroup<'_>>)) {
        let store = MemoryStore::new();
        let mut group = store.begin(None).unwrap();
        create_native_errors_compartment(&mut group, 1, &[]).unwrap();
        let artifact = compile_artifact_for_profile(seed, PROFILE).unwrap();
        install_for_profile(&mut group, 1, &artifact, PROFILE).unwrap();
        assert!(matches!(
            evaluate_delivery(&mut group, 1, seed, BUDGET).unwrap(),
            (DeliveryProgress::Quiescent { .. }, Some(Ok(_)))
        ));
        let global = compartment_global(&mut group, 1).unwrap().unwrap();
        group.begin_delivery().unwrap();
        let mut vm = Vm {
            heap: Heap::new(&mut group),
            frame: Frame::new(1, global, Value::Object(global), None, Vec::new()),
            call_depth: 0,
            active_array_iterators: Vec::new(),
            code_cache: Default::default(),
            meter_artifact_loads: false,
            fuel: fuel(BUDGET),
            profile: PROFILE,
            script_association: ActiveScript::Unbound {
                code: [0; 32],
                compartment: 1,
            },
            output_records: 0,
            output_bytes: 0,
        };
        test(&mut vm);
        vm.heap.group().discard_delivery().unwrap();
    }

    #[test]
    fn constructor_local_fuel_and_cause_lookup_edges() {
        for construct in [false, true] {
            for (mode, amount) in [
                (0, 2),
                (1, 2),
                (2, 3),
                (3, 4),
                (4, 7),
                (5, 3),
                (6, 5),
                (7, 5),
                (8, 4),
                (9, 2),
                (10, 3),
            ] {
                for exact in [false, true] {
                    with_vm("void 0;", |vm| {
                        let object = vm.heap.allocate(ObjectKind::Ordinary).unwrap();
                        let options = Value::Object(object);
                        let parent = vm.heap.allocate(ObjectKind::Ordinary).unwrap();
                        let text = Value::String(vec![b'x' as u16; 65]);
                        let args = match mode {
                            0 => vec![],
                            1 => vec![Value::Undefined, Value::Number(7.0)],
                            2 => vec![Value::from("")],
                            3 => vec![Value::Null],
                            4 => vec![text],
                            5 | 6 | 7 | 10 => {
                                let cause = match mode {
                                    6 => text,
                                    7 => Value::Bool(true),
                                    10 => Value::Object(parent),
                                    _ => Value::Undefined,
                                };
                                if mode == 7 {
                                    vm.write_binding_prototype(object, &Value::Object(parent))
                                        .unwrap();
                                }
                                vm.heap
                                    .set_property(
                                        if mode == 7 { parent } else { object },
                                        &key_units("cause"),
                                        &cause,
                                    )
                                    .unwrap();
                                vec![Value::Undefined, options]
                            }
                            8 => vec![Value::Undefined, options],
                            9 => vec![Value::Undefined, Value::Undefined],
                            _ => unreachable!(),
                        };
                        let constructor = vm.realm_intrinsic("Error");
                        vm.fuel = fuel(amount - u64::from(!exact));
                        let result = if construct {
                            vm.construct(&constructor, &args)
                        } else {
                            vm.call(&Value::Undefined, &constructor, &args)
                        };
                        if exact {
                            assert!(
                                matches!(result, Ok(Value::Object(_))),
                                "mode {mode}: {result:?}"
                            );
                            assert_eq!(vm.fuel.consumed, amount);
                        } else {
                            assert!(matches!(result, Err(Stop::Fuel)), "mode {mode}: {result:?}");
                        }
                    });
                }
            }
        }
    }

    #[test]
    fn effective_new_target_survives_bound_layers_and_precedes_message_and_cause() {
        let seed = r#"
            globalThis.trace = '';
            globalThis.mode = 0;
            globalThis.sentinel = {};
            globalThis.target = (function() {}).bind(null);
            Object.defineProperty(target, 'prototype', { get() {
                if (this !== target) throw 'receiver';
                trace += 'p';
                if (mode === 1) throw sentinel;
                if (mode === 2) return null;
                return RangeError.prototype;
            } });
            globalThis.wrapper = TypeError.bind(null).bind(null);
            globalThis.options = {};
            globalThis.message = { [Symbol.toPrimitive](hint) {
                if (hint !== 'string') throw 'hint';
                trace += 'm';
                if (mode === 3) throw sentinel;
                Object.defineProperty(options, 'cause', { configurable: true, get() {
                    if (this !== options) throw 'receiver';
                    trace += 'c';
                    return sentinel;
                } });
                return 'message';
            } };
        "#;
        for (mode, trace) in [(0, "pmc"), (1, "p"), (2, "pmc"), (3, "pm")] {
            with_vm(seed, |vm| {
                let global = Value::Object(vm.frame.global);
                let [wrapper, target, message, options, sentinel] =
                    ["wrapper", "target", "message", "options", "sentinel"]
                        .map(|name| vm.get_property(&global, &key_units(name)).unwrap());
                vm.heap
                    .set_property(
                        vm.frame.global,
                        &key_units("mode"),
                        &Value::Number(f64::from(mode)),
                    )
                    .unwrap();
                let result = vm.construct_with_new_target(&wrapper, &target, &[message, options]);
                assert_eq!(
                    vm.get_property(&global, &key_units("trace")).unwrap(),
                    Value::from(trace)
                );
                if mode == 1 || mode == 3 {
                    assert!(matches!(result, Err(Stop::Throw(value)) if value == sentinel));
                    return;
                }
                let Value::Object(id) = result.unwrap() else {
                    panic!("expected an Error");
                };
                assert_eq!(
                    vm.heap.kind(id).unwrap(),
                    ObjectKind::Error(crate::heap::ErrorKind::TypeError)
                );
                let prototype = PointKey {
                    space: Space::Heap,
                    key: [&[7][..], &id.to_bytes()].concat(),
                };
                let override_record = vm.heap.group().read_bounded(&prototype, 130).unwrap();
                if mode == 2 {
                    assert_eq!(override_record, None);
                } else {
                    assert_eq!(
                        override_record,
                        Some([&[7, 17][..], b"RangeError.prototype"].concat())
                    );
                }
                assert_eq!(
                    vm.heap.get_property(id, &key_units("message")).unwrap(),
                    Value::from("message")
                );
                assert_eq!(
                    vm.heap.get_property(id, &key_units("cause")).unwrap(),
                    sentinel
                );
            });
        }
    }

    #[test]
    fn error_to_string_local_fuel_and_utf16_limit() {
        for (name_len, message_len, amount) in [
            (None, None, 1),
            (Some(0), Some(0), 1),
            (Some(1), Some(1), 4),
            (Some(65), Some(1), 6),
            (Some(65_533), Some(1), 2050),
        ] {
            with_vm("void 0;", |vm| {
                let object = vm.heap.allocate(ObjectKind::Ordinary).unwrap();
                for (field, len) in [("name", name_len), ("message", message_len)] {
                    if let Some(len) = len {
                        vm.heap
                            .set_property(
                                object,
                                &key_units(field),
                                &Value::String(vec![0xd800; len]),
                            )
                            .unwrap();
                    }
                }
                let show = vm.realm_intrinsic("Error.prototype.toString");
                vm.fuel = fuel(amount - 1);
                assert!(matches!(
                    vm.call(&Value::Object(object), &show, &[]),
                    Err(Stop::Fuel)
                ));
                vm.fuel = fuel(amount);
                assert!(matches!(
                    vm.call(&Value::Object(object), &show, &[]),
                    Ok(Value::String(_))
                ));
                assert_eq!(vm.fuel.consumed, amount);
            });
        }
        with_vm("void 0;", |vm| {
            let show = vm.realm_intrinsic("Error.prototype.toString");
            let object = vm.heap.allocate(ObjectKind::Ordinary).unwrap();
            vm.heap
                .set_property(
                    object,
                    &key_units("name"),
                    &Value::String(vec![0xd800; 65_534]),
                )
                .unwrap();
            vm.heap
                .set_property(object, &key_units("message"), &Value::from("m"))
                .unwrap();
            vm.fuel = fuel(1026);
            assert!(matches!(
                vm.call(&Value::Object(object), &show, &[]),
                Err(Stop::Resource("string-code-units"))
            ));
            assert_eq!(vm.fuel.consumed, 1026);
        });
    }

    #[test]
    fn promise_capability_uses_real_executor_at_the_specified_cost() {
        for name in [
            "Error",
            "EvalError",
            "URIError",
            "TypeError",
            "ReferenceError",
            "RangeError",
            "SyntaxError",
        ] {
            for budget in [7, 8] {
                with_vm("void 0;", |vm| {
                    let constructor = vm.realm_intrinsic(name);
                    assert!(matches!(
                        constructor,
                        Value::Native(
                            Native::ErrorConstructor(_)
                                | Native::Intrinsic(_)
                                | Native::AdditionalIntrinsic(_)
                        )
                    ));
                    vm.fuel = fuel(budget);
                    let capability = vm.static_promise_capability(&constructor);
                    if budget == 8 {
                        assert!(matches!(
                            capability,
                            Err(Stop::Abrupt(crate::vm::GuestError::TypeError))
                        ));
                        assert_eq!(vm.fuel.consumed, 8);
                    } else {
                        assert!(matches!(capability, Err(Stop::Fuel)));
                    }
                });
            }
        }
    }
}
