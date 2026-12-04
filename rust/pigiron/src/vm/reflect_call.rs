//! CreateListFromArrayLike and dispatch for the profile 35 Reflect methods.

use crate::{
    heap::{encoded_value_width, Value},
    store::{problem, StoreErrorKind, StoreGroup},
};

use super::{
    key_units,
    native::{argument, integer_or_infinity},
    new_target::same_target,
    Stop, Vm, VmResult,
};

const MAX_LIST_ENTRIES: u32 = 65_536;
const MAX_LIVE_ENTRIES: u32 = 131_072;
const MAX_LIST_BYTES: usize = 8_388_608;
const MAX_LIVE_BYTES: usize = 16_777_216;
const MAX_LENGTH: f64 = 9_007_199_254_740_991.0;

#[derive(Clone, Copy, Default)]
pub(super) struct ListUsage {
    entries: u32,
    bytes: usize,
    proxy_scratch: usize,
}

impl<G: StoreGroup> Vm<'_, G> {
    pub(super) fn with_proxy_reflect_scratch<T>(
        &mut self,
        operation: impl FnOnce(&mut Self) -> VmResult<T>,
    ) -> VmResult<T> {
        self.with_proxy_scratch_scope(|vm| {
            vm.reserve_proxy_scratch(128)?;
            operation(vm)
        })
    }

    pub(super) fn with_proxy_scratch_scope<T>(
        &mut self,
        operation: impl FnOnce(&mut Self) -> VmResult<T>,
    ) -> VmResult<T> {
        let start = self.reflect_list.proxy_scratch;
        let result = operation(self);
        self.reflect_list.proxy_scratch = start;
        result
    }

    pub(super) fn remaining_proxy_scratch(&self) -> usize {
        MAX_LIVE_BYTES - self.reflect_list.proxy_scratch
    }

    pub(super) fn reserve_proxy_scratch(&mut self, width: usize) -> VmResult<()> {
        if width > self.remaining_proxy_scratch() {
            return Err(Stop::Resource("proxy-scratch-bytes"));
        }
        self.reflect_list.proxy_scratch += width;
        Ok(())
    }

    pub(super) fn release_proxy_scratch(&mut self, width: usize) {
        self.reflect_list.proxy_scratch -= width;
    }

    pub(super) fn retain_proxy_value(&mut self, value: &Value) -> VmResult<()> {
        self.reserve_proxy_scratch(encoded_value_width(value))
    }

    pub(super) fn reflect_apply(&mut self, args: &[Value]) -> VmResult<Value> {
        let target = argument(args, 0);
        self.charge(1)?;
        if !self.is_callable(target)? {
            return Err(Stop::TYPE_ERROR);
        }
        let receiver = argument(args, 1);
        self.with_reflect_list(argument(args, 2), receiver, |vm, values| {
            vm.call(receiver, target, values)
        })
    }

    pub(super) fn reflect_construct(&mut self, args: &[Value]) -> VmResult<Value> {
        let target = argument(args, 0);
        self.charge(1)?;
        if !self.is_constructor(target)? {
            return Err(Stop::TYPE_ERROR);
        }
        let new_target = if let Some(explicit) = args.get(2) {
            self.charge(1)?;
            if !self.is_constructor(explicit)?
                || (!same_target(target, explicit)
                    && !self.authenticate_derived_new_target(explicit)?)
            {
                return Err(Stop::TYPE_ERROR);
            }
            explicit
        } else {
            target
        };
        self.with_reflect_list(argument(args, 1), &Value::Undefined, |vm, values| {
            vm.construct_with_canonical_new_target(target, new_target, values)
        })
    }

    // The ordinary native entry holds the invocation's depth slot. The
    // scratch survives reentrant Gets and dispatch, and is never in a frame.
    fn with_reflect_list(
        &mut self,
        list: &Value,
        receiver: &Value,
        dispatch: impl FnOnce(&mut Self, &[Value]) -> VmResult<Value>,
    ) -> VmResult<Value> {
        let surrounding = self.reflect_list;
        let result = (|| {
            self.charge(1)?;
            match list {
                Value::Object(id) => {
                    self.checked_kind(*id)?;
                }
                Value::Native(native) => self.check_native(*native)?,
                _ => return Err(Stop::TYPE_ERROR),
            }
            let length = self.get_reflect_list_property(list, key_units("length"))?;
            let length_scratch = self.reflect_list.proxy_scratch;
            if self.profile.has_proxy() {
                self.retain_proxy_value(&length)?;
            }
            let length = integer_or_infinity(self.number(&length)?).clamp(0.0, MAX_LENGTH);
            self.reflect_list.proxy_scratch = length_scratch;
            if length > f64::from(MAX_LIST_ENTRIES)
                || length > f64::from(MAX_LIVE_ENTRIES - surrounding.entries)
            {
                return Err(Stop::Resource("reflect-list-elements"));
            }
            let count = length as u32;
            self.reflect_list.entries += count;

            let mut handoff = string_work(receiver);
            let mut values = Vec::new();
            for index in 0..count {
                self.charge(1)?;
                let live_bytes = self.reflect_list.bytes;
                let list_bytes = live_bytes - surrounding.bytes;
                let remaining = (MAX_LIST_BYTES - list_bytes).min(MAX_LIVE_BYTES - live_bytes);
                let key = key_units(&index.to_string());
                let value =
                    self.get_reflect_list_property_with_limit(list, key, Some(remaining))?;
                let width = encoded_value_width(&value);
                if width > remaining {
                    return Err(Stop::Resource("reflect-list-bytes"));
                }
                if self.profile.has_proxy() {
                    self.reserve_proxy_scratch(width)?;
                }
                self.charge(1)?;
                values.try_reserve(1).map_err(|_| {
                    problem(
                        StoreErrorKind::Storage,
                        "cannot allocate Reflect argument list",
                    )
                })?;
                // Transfer the owned Get result. Growing the vector moves only
                // Value headers, including when the payload is a large String.
                handoff += string_work(&value);
                values.push(value);
                self.reflect_list.bytes += width;
            }

            self.charge(handoff)?;
            dispatch(self, &values)
        })();
        self.reflect_list = surrounding;
        result
    }
}

fn string_work(value: &Value) -> u64 {
    match value {
        Value::String(units) => (units.len() as u64).div_ceil(64),
        _ => 0,
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::{
        compiler::ScriptProfile,
        heap::{Heap, ObjectId, ObjectKind},
        program_wire::{
            compile_artifact_for_profile, install_for_profile, resolve_identity_for_profile,
        },
        store::{Change, MemoryStore, NextHead, PointKey, Publication, Space, Store},
        vm::{
            compartment_global, evaluate_delivery, promises::ActiveScript, provision_compartment,
            DeliveryProgress, Frame, FuelAccounting, GuestAbrupt,
        },
    };

    const PROFILE: ScriptProfile = ScriptProfile::ReflectCall;
    const BUDGET: u64 = 4_000_000;

    fn fuel(budget: u64) -> FuelAccounting {
        FuelAccounting {
            schedule: PROFILE.schedule(),
            initial: budget,
            consumed: 0,
            remaining: budget,
        }
    }

    fn scratch<T>(probe: impl FnOnce(&mut Vm<'_, <MemoryStore as Store>::Group<'_>>) -> T) -> T {
        scratch_with_setup("", probe)
    }

    pub(in crate::vm) fn scratch_with_setup<T>(
        source: &str,
        probe: impl FnOnce(&mut Vm<'_, <MemoryStore as Store>::Group<'_>>) -> T,
    ) -> T {
        scratch_with_profile(PROFILE, source, probe)
    }

    pub(in crate::vm) fn scratch_with_profile<T>(
        profile: ScriptProfile,
        source: &str,
        probe: impl FnOnce(&mut Vm<'_, <MemoryStore as Store>::Group<'_>>) -> T,
    ) -> T {
        let store = MemoryStore::new();
        let mut group = store.begin(None).unwrap();
        provision_compartment(&mut group, 1, &[], profile).unwrap();
        if !source.is_empty() {
            let artifact = compile_artifact_for_profile(source, profile).unwrap();
            install_for_profile(&mut group, 1, &artifact, profile).unwrap();
            assert!(matches!(
                evaluate_delivery(&mut group, 1, source, BUDGET).unwrap().1,
                Some(Ok(_))
            ));
        }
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
            code_cache: Default::default(),
            meter_artifact_loads: false,
            fuel: FuelAccounting {
                schedule: profile.schedule(),
                ..fuel(BUDGET)
            },
            profile,
            script_association: ActiveScript::Bound(None),
            output_records: 0,
            output_bytes: 0,
        };
        probe(&mut vm)
    }

    fn run(source: &str) -> Result<Value, GuestAbrupt> {
        let store = MemoryStore::new();
        let mut group = store.begin(None).unwrap();
        provision_compartment(&mut group, 1, &[], PROFILE).unwrap();
        let artifact = compile_artifact_for_profile(source, PROFILE).unwrap();
        install_for_profile(&mut group, 1, &artifact, PROFILE).unwrap();
        let (progress, value) = evaluate_delivery(&mut group, 1, source, BUDGET).unwrap();
        assert!(
            matches!(progress, DeliveryProgress::Quiescent { .. }),
            "{progress:?}"
        );
        value.unwrap()
    }

    fn expect(source: &str, expected: Value) {
        match run(source) {
            Ok(result) => assert_eq!(result, expected, "{source}"),
            Err(GuestAbrupt::Error(error)) => panic!("{error:?}: {source}"),
            Err(GuestAbrupt::Throw(value)) => panic!("{value:?}: {source}"),
        }
    }

    #[test]
    fn nested_calls_reenter_from_length_index_and_dispatch() {
        expect(
            r#"
                let trace = '';
                const call = Reflect.apply;
                const list = {
                    get length() {
                        trace += 'l';
                        return call(() => { trace += 'L'; return 1; }, null, []);
                    },
                    get 0() {
                        trace += 'i';
                        return call(() => { trace += 'I'; return 23; }, null, []);
                    }
                };
                const r = call(call, null, [value => {
                    trace += 't';
                    return call(() => { trace += 'T'; return value; }, null, []);
                }, null, list]);
                r === 23 && trace === 'lLiItT';
            "#,
            Value::Bool(true),
        );
    }

    fn list(vm: &mut Vm<'_, impl StoreGroup>, count: u32) -> ObjectId {
        vm.heap.allocate_array(count).unwrap()
    }

    fn assert_released(vm: &Vm<'_, impl StoreGroup>) {
        assert_eq!(vm.reflect_list.entries, 0);
        assert_eq!(vm.reflect_list.bytes, 0);
        assert_eq!(vm.reflect_list.proxy_scratch, 0);
        assert_eq!(vm.call_depth, 0);
    }

    #[test]
    fn count_reservation_and_fuel_are_exact_and_survive_reentry() {
        scratch(|vm| {
            let method = vm.realm_intrinsic("Reflect.apply");
            let target = vm.realm_intrinsic("Function.prototype");
            let array = list(vm, MAX_LIST_ENTRIES);
            let args = [target, Value::Null, Value::Object(array)];
            let cost = 4 + 2 * u64::from(MAX_LIST_ENTRIES);
            vm.fuel = fuel(cost - 1);
            assert!(matches!(
                vm.call(&Value::Undefined, &method, &args),
                Err(Stop::Fuel)
            ));
            assert_released(vm);
            vm.fuel = fuel(cost);
            assert_eq!(
                vm.call(&Value::Undefined, &method, &args).unwrap(),
                Value::Undefined
            );
            assert_eq!(vm.fuel.remaining, 0);
            assert_released(vm);

            vm.fuel = fuel(BUDGET);
            let too_many = Value::Object(list(vm, MAX_LIST_ENTRIES + 1));
            let one = Value::Object(list(vm, 1));
            let full = &args[2];
            let stop = vm.with_reflect_list(full, &Value::Undefined, |vm, _| {
                vm.with_reflect_list(full, &Value::Undefined, |vm, _| {
                    vm.with_reflect_list(&one, &Value::Undefined, |_, _| {
                        panic!("dispatch beyond live count cap")
                    })
                })
            });
            assert!(matches!(stop, Err(Stop::Resource("reflect-list-elements"))));
            assert_released(vm);
            let before = vm.fuel.consumed;
            let stop = vm.with_reflect_list(&too_many, &Value::Undefined, |_, _| {
                panic!("dispatch beyond count cap")
            });
            assert!(matches!(stop, Err(Stop::Resource("reflect-list-elements"))));
            assert_eq!(vm.fuel.consumed - before, 1);
            assert_released(vm);
        });
    }

    #[test]
    fn recursive_reflect_identities_release_depth_and_scratch() {
        scratch(|vm| {
            let method = vm.realm_intrinsic("Reflect.apply");
            let recursive = list(vm, 3);
            let args = [method.clone(), Value::Null, Value::Object(recursive)];
            for (index, value) in args.iter().enumerate() {
                vm.heap
                    .set_property(recursive, &key_units(&index.to_string()), value)
                    .unwrap();
            }
            assert!(matches!(
                vm.call(&Value::Undefined, &method, &args),
                Err(Stop::Resource("call-depth"))
            ));
            assert_released(vm);

            let target = vm.realm_intrinsic("Function.prototype");
            let empty = Value::Object(list(vm, 0));
            assert_eq!(
                vm.call(&Value::Undefined, &method, &[target, Value::Null, empty])
                    .unwrap(),
                Value::Undefined
            );
            assert_released(vm);
        });
    }

    #[test]
    fn construct_classification_debits_explicit_and_distinct_targets() {
        scratch(|vm| {
            let construct = vm.realm_intrinsic("Reflect.construct");
            let object = vm.realm_intrinsic("Object");
            let array = vm.realm_intrinsic("Array");
            let empty = Value::Object(list(vm, 0));
            let native_work = |vm: &mut Vm<'_, _>, args: &[Value]| {
                let before = vm.fuel.consumed;
                vm.call(&Value::Undefined, &construct, args).unwrap();
                vm.fuel.consumed - before
            };
            let omitted = native_work(vm, &[object.clone(), empty.clone()]);
            let explicit = native_work(vm, &[object.clone(), empty.clone(), object.clone()]);
            assert_eq!(explicit, omitted + 1);
            let before = vm.fuel.consumed;
            vm.construct_with_canonical_new_target(&object, &array, &[])
                .unwrap();
            let inherited_dispatch = vm.fuel.consumed - before;
            let alternate = native_work(vm, &[object, empty, array]);
            // Native entry, two role checks, length acquisition, and one
            // inherited authentication credit for the second identity.
            assert_eq!(alternate, inherited_dispatch + 5);
            assert_released(vm);
        });
    }

    #[test]
    fn string_data_and_accessor_results_have_distinct_acquisition_costs() {
        let sizes = [0, 1, 64, 65];
        let source = sizes
            .map(|size| format!("function getter{size}(){{return '{}';}}", "x".repeat(size)))
            .join("\n");
        scratch_with_setup(&source, |vm| {
            let global = Value::Object(vm.frame.global);
            let apply = vm.realm_intrinsic("Reflect.apply");
            let inert = vm.realm_intrinsic("Function.prototype");
            for (size, credits) in sizes.into_iter().zip([0, 1, 1, 2]) {
                let text = Value::String(vec![u16::from(b'x'); size]);
                let own = Value::Object(list(vm, 1));
                let Value::Object(parent) = own else {
                    unreachable!()
                };
                vm.heap
                    .set_property(parent, &key_units("0"), &text)
                    .unwrap();

                let inherited = vm.heap.allocate(ObjectKind::Ordinary).unwrap();
                vm.write_binding_prototype(inherited, &own).unwrap();

                let key = key_units("0");
                let inherited = Value::Object(inherited);
                vm.fuel = fuel(BUDGET);
                assert_eq!(
                    vm.get_property_with_edges(&inherited, &key, true).unwrap(),
                    text
                );
                assert_eq!(vm.fuel.consumed, 1);

                vm.fuel = fuel(BUDGET);
                assert_eq!(vm.get_reflect_list_property(&inherited, key).unwrap(), text);
                assert_eq!(vm.fuel.consumed, credits);

                for data in [own, inherited] {
                    vm.fuel = fuel(BUDGET);
                    vm.call(
                        &Value::Undefined,
                        &apply,
                        &[inert.clone(), Value::Null, data],
                    )
                    .unwrap();
                    assert_eq!(vm.fuel.consumed, 6 + 2 * credits);
                }

                let id = vm.heap.allocate(ObjectKind::Ordinary).unwrap();
                vm.heap
                    .set_property(id, &key_units("length"), &Value::Number(1.0))
                    .unwrap();
                let accessor = Value::Object(id);
                let getter = vm
                    .get_property(&global, &key_units(&format!("getter{size}")))
                    .unwrap();
                vm.fuel = fuel(BUDGET);
                assert_eq!(vm.invoke_getter(&accessor, &getter).unwrap(), text);
                let getter_work = vm.fuel.consumed;
                vm.heap
                    .define_accessor_fixture(id, &key_units("0"), Some(getter), None, true, true)
                    .unwrap();
                vm.fuel = fuel(BUDGET);
                vm.call(
                    &Value::Undefined,
                    &apply,
                    &[inert.clone(), Value::Null, accessor],
                )
                .unwrap();
                assert_eq!(vm.fuel.consumed, 6 + getter_work + credits);
            }

            let boxed = vm.box_string(&key_units("x")).unwrap();
            vm.fuel = fuel(BUDGET);
            vm.call(&Value::Undefined, &apply, &[inert, Value::Null, boxed])
                .unwrap();
            assert_eq!(vm.fuel.consumed, 8);

            let text_length = vm.heap.allocate(ObjectKind::Ordinary).unwrap();
            vm.heap
                .set_property(text_length, &key_units("length"), &Value::from("1"))
                .unwrap();
            vm.fuel = fuel(BUDGET);
            let inert = vm.realm_intrinsic("Function.prototype");
            vm.call(
                &Value::Undefined,
                &apply,
                &[inert, Value::Null, Value::Object(text_length)],
            )
            .unwrap();
            // Direct String length read and ordinary Number conversion.
            assert_eq!(vm.fuel.consumed, 8);
            vm.fuel = fuel(1);
            assert_eq!(
                vm.get_reflect_list_property(&apply, key_units("name"))
                    .unwrap(),
                Value::from("apply")
            );
            assert_eq!(vm.fuel.remaining, 0);
            assert_released(vm);
        });
    }

    #[test]
    fn string_handoff_is_atomic_and_includes_ignored_bound_receiver() {
        scratch(|vm| {
            let text = Value::String(vec![u16::from(b'x'); 65]);
            let values = list(vm, 2);
            for index in ["0", "1"] {
                vm.heap
                    .set_property(values, &key_units(index), &text)
                    .unwrap();
            }
            let values = Value::Object(values);
            // Object/length, two indexes/retentions, and two direct data reads.
            let acquisition = 1 + 4 + 4;
            // Two retained 65-unit strings and a similarly sized receiver.
            let handoff = 6;
            vm.fuel = fuel(acquisition + handoff - 1);
            let outcome = vm.with_reflect_list(&values, &text, |_, _| {
                panic!("dispatch before atomic handoff")
            });
            assert!(matches!(outcome, Err(Stop::Fuel)));
            assert_eq!(vm.fuel.remaining, handoff - 1);
            assert_released(vm);

            vm.fuel = fuel(acquisition + handoff);
            vm.with_reflect_list(&values, &text, |vm, args| {
                assert_eq!(args, &[text.clone(), text.clone()]);
                assert_eq!(vm.fuel.remaining, 0);
                Ok(Value::Undefined)
            })
            .unwrap();
            assert_released(vm);

            let apply = vm.realm_intrinsic("Reflect.apply");
            let inert = vm.realm_intrinsic("Function.prototype");
            let empty = Value::Object(list(vm, 0));
            vm.fuel = fuel(BUDGET);
            let bound = vm.bind_function(&inert, &[Value::Null]).unwrap();
            vm.fuel = fuel(BUDGET);
            vm.call(&Value::Null, &bound, &[]).unwrap();
            let ordinary = vm.fuel.consumed;
            vm.fuel = fuel(BUDGET);
            vm.call(&Value::Undefined, &apply, &[bound, text, empty])
                .unwrap();
            assert_eq!(vm.fuel.consumed, ordinary + 3 + 2);
        });
    }

    #[test]
    fn empty_reflect_list_does_not_change_ordinary_helper_work() {
        let source = format!(
            "function helper(value){{return value;}}              function target(){{return helper('{}');}}",
            "x".repeat(65)
        );
        scratch_with_setup(&source, |vm| {
            let target = vm
                .get_property(&Value::Object(vm.frame.global), &key_units("target"))
                .unwrap();
            let apply = vm.realm_intrinsic("Reflect.apply");
            let empty = Value::Object(list(vm, 0));
            vm.fuel = fuel(BUDGET);
            let ordinary = vm.call(&Value::Null, &target, &[]).unwrap();
            let dispatch = vm.fuel.consumed;
            vm.fuel = fuel(BUDGET);
            let reflected = vm
                .call(&Value::Undefined, &apply, &[target, Value::Null, empty])
                .unwrap();
            assert_eq!(reflected, ordinary);
            assert_eq!(vm.fuel.consumed, dispatch + 3);
        });
    }

    #[test]
    fn revoked_defining_grant_blocks_bound_new_target_before_list_getter() {
        const SEED: &str = "function Alternate() {} var saved = Alternate.bind(null);";
        const PROBE: &str = "Reflect.construct(Object, {get length(){throw 47;}}, saved);";
        let store = MemoryStore::new();
        let mut group = store.begin(None).unwrap();
        provision_compartment(&mut group, 1, &[], PROFILE).unwrap();
        let seed = compile_artifact_for_profile(SEED, PROFILE).unwrap();
        let probe = compile_artifact_for_profile(PROBE, PROFILE).unwrap();
        install_for_profile(&mut group, 1, &seed, PROFILE).unwrap();
        install_for_profile(&mut group, 1, &probe, PROFILE).unwrap();
        assert!(matches!(
            evaluate_delivery(&mut group, 1, SEED, BUDGET).unwrap().1,
            Some(Ok(_))
        ));
        let digest = resolve_identity_for_profile(&mut group, &seed.identity(), PROFILE)
            .unwrap()
            .source_digest()
            .unwrap();
        let publish = |group: <MemoryStore as Store>::Group<'_>, revision: &str| {
            assert!(matches!(
                group.commit(
                    NextHead {
                        revision: revision.into(),
                        format_version: "35".into(),
                        consumer: Vec::new(),
                    },
                    &[]
                ),
                Publication::Committed(_)
            ));
        };
        publish(group, "admitted");

        let mut group = store.begin(Some("admitted")).unwrap();
        assert!(matches!(
            evaluate_delivery(&mut group, 1, PROBE, BUDGET).unwrap().1,
            Some(Err(GuestAbrupt::Throw(Value::Number(47.0))))
        ));
        let defining_grant = PointKey {
            space: Space::Execution,
            key: [b"admit:".as_slice(), &1_u64.to_be_bytes(), &digest].concat(),
        };
        group
            .stage_group(&[Change::Delete(defining_grant)])
            .unwrap();
        publish(group, "revoked");

        let mut group = store.begin(Some("revoked")).unwrap();
        let Err(error) = evaluate_delivery(&mut group, 1, PROBE, BUDGET) else {
            panic!("revoked constructor grant allowed list acquisition");
        };
        assert_eq!(error.kind, StoreErrorKind::Corrupt);
        assert_eq!(error.diagnostic, "invalid derived closure grant");

        let mut group = store.begin(Some("revoked")).unwrap();
        install_for_profile(&mut group, 1, &seed, PROFILE).unwrap();
        assert!(matches!(
            evaluate_delivery(&mut group, 1, PROBE, BUDGET).unwrap().1,
            Some(Err(GuestAbrupt::Throw(Value::Number(47.0))))
        ));
    }

    #[test]
    fn byte_reservation_is_exact_and_counts_repeated_values() {
        scratch(|vm| {
            // Each String contributes 131,071 bytes. Add 64 one-byte
            // undefined holes to reach the inclusive cap exactly.
            let exact = list(vm, 128);
            let text = Value::String(vec![u16::from(b'x'); 65_535]);
            for index in 0..64 {
                vm.heap
                    .set_property(exact, &key_units(&index.to_string()), &text)
                    .unwrap();
            }
            let full = Value::Object(exact);
            let one = Value::Object(list(vm, 1));
            vm.with_reflect_list(&full, &Value::Undefined, |vm, values| {
                assert_eq!(values.len(), 128);
                assert_eq!(vm.reflect_list.bytes, MAX_LIST_BYTES);
                Ok(Value::Undefined)
            })
            .unwrap();
            assert_released(vm);
            let stop = vm.with_reflect_list(&full, &Value::Undefined, |vm, _| {
                vm.with_reflect_list(&full, &Value::Undefined, |vm, _| {
                    assert_eq!(vm.reflect_list.bytes, MAX_LIVE_BYTES);
                    vm.with_reflect_list(&one, &Value::Undefined, |_, _| {
                        panic!("dispatch beyond live byte cap")
                    })
                })
            });
            assert!(matches!(stop, Err(Stop::Resource("reflect-list-bytes"))));
            assert_released(vm);
            vm.heap
                .set_property(exact, &key_units("128"), &Value::Null)
                .unwrap();
            let stop = vm.with_reflect_list(&full, &Value::Undefined, |_, _| {
                panic!("dispatch beyond byte cap")
            });
            assert!(matches!(stop, Err(Stop::Resource("reflect-list-bytes"))));
            assert_released(vm);

            let small = vm.heap.allocate(ObjectKind::Ordinary).unwrap();
            vm.heap
                .set_property(small, &key_units("length"), &Value::Number(1.0))
                .unwrap();
            vm.heap.set_property(small, &key_units("0"), &text).unwrap();
            let before = vm.fuel.consumed;
            vm.with_reflect_list(&Value::Object(small), &Value::Undefined, |_, _| {
                Ok(Value::Undefined)
            })
            .unwrap();
            assert_eq!(vm.fuel.consumed - before, 3 + 2 * 65_535_u64.div_ceil(64));
        });
    }
}
