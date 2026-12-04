//! Metered snapshots whose keys stay accounted for across reentrant bulk calls.

use super::{
    realm::{
        reflection_keys::{MAX_RESULT_KEYS, MAX_RESULT_UNITS},
        PropertyKey,
    },
    StoreGroup, Value, Vm, VmResult,
};

const MAX_LIVE_KEYS: usize = 131_074;
const MAX_LIVE_UNITS: usize = 2_097_152;

#[derive(Clone, Copy, Default)]
pub(super) struct KeyUsage {
    count: usize,
    units: usize,
    pub(super) retained_value_bytes: usize,
}

impl KeyUsage {
    fn snapshot_limits(self) -> (usize, usize) {
        (
            MAX_RESULT_KEYS.min(MAX_LIVE_KEYS - self.count),
            MAX_RESULT_UNITS.min(MAX_LIVE_UNITS - self.units),
        )
    }

    fn release(&mut self, key: PropertyKey) {
        self.count -= 1;
        if let PropertyKey::String(units) = key {
            self.units -= units.len();
        }
    }
}

impl<G: StoreGroup> Vm<'_, G> {
    pub(super) fn with_descriptor_keys<T>(
        &mut self,
        source: &Value,
        visit: impl FnOnce(&mut Self, Vec<PropertyKey>) -> VmResult<T>,
    ) -> VmResult<T> {
        let surrounding = self.descriptor_keys;
        let (max_keys, max_units) = surrounding.snapshot_limits();
        if self.is_guest_proxy(source)? {
            return self.with_guest_own_keys(source, |vm, keys| {
                if keys.len() > max_keys {
                    return Err(super::Stop::Resource("own-key-result-count"));
                }
                let units = keys
                    .iter()
                    .map(|key| match key {
                        PropertyKey::String(name) => name.len(),
                        _ => 0,
                    })
                    .sum::<usize>();
                if units > max_units {
                    return Err(super::Stop::Resource("own-key-result-code-units"));
                }
                vm.visit_descriptor_keys(keys, units, visit)
            });
        }
        let (keys, units) = self.ordinary_bounded_all_key_snapshot(source, max_keys, max_units)?;
        self.visit_descriptor_keys(keys, units, visit)
    }

    fn visit_descriptor_keys<T>(
        &mut self,
        keys: Vec<PropertyKey>,
        units: usize,
        visit: impl FnOnce(&mut Self, Vec<PropertyKey>) -> VmResult<T>,
    ) -> VmResult<T> {
        let surrounding = self.descriptor_keys;
        self.descriptor_keys.count += keys.len();
        self.descriptor_keys.units += units;
        let result = visit(self, keys);
        self.descriptor_keys = surrounding;
        result
    }

    /// Consume the key once the caller has finished visiting it or applying
    /// its captured patch. Moving it to a patch keeps the reservation live.
    pub(super) fn release_descriptor_key(&mut self, key: PropertyKey) {
        self.descriptor_keys.release(key);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        compiler::ScriptProfile,
        heap::Heap,
        program_wire::{compile_artifact_for_profile, install_for_profile},
        store::{MemoryStore, Store},
        vm::{
            compartment_global, evaluate_delivery, promises::ActiveScript, provision_compartment,
            Frame, FuelAccounting, GuestError, Stop,
        },
    };

    fn scratch(probe: impl FnOnce(&mut Vm<'_, <MemoryStore as Store>::Group<'_>>)) {
        scratch_with_source("", 8, probe);
    }

    fn scratch_with_source(
        source: &str,
        budget: u64,
        probe: impl FnOnce(&mut Vm<'_, <MemoryStore as Store>::Group<'_>>),
    ) {
        const PROFILE: ScriptProfile = ScriptProfile::ObjectDescriptors60;
        let store = MemoryStore::new();
        let mut group = store.begin(None).unwrap();
        provision_compartment(&mut group, 1, &[], PROFILE).unwrap();
        if !source.is_empty() {
            let artifact = compile_artifact_for_profile(source, PROFILE).unwrap();
            install_for_profile(&mut group, 1, &artifact, PROFILE).unwrap();
            assert!(matches!(
                evaluate_delivery(&mut group, 1, source, budget).unwrap().1,
                Some(Ok(_))
            ));
        }
        let global = compartment_global(&mut group, 1).unwrap().unwrap();
        group.begin_delivery().unwrap();
        probe(&mut Vm {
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
                schedule: PROFILE.schedule(),
                initial: budget,
                consumed: 0,
                remaining: budget,
            },
            profile: PROFILE,
            script_association: ActiveScript::Bound(None),
            output_records: 0,
            output_bytes: 0,
        });
    }

    #[test]
    fn live_snapshot_remaining_limits_are_independent() {
        let empty = KeyUsage::default();
        assert_eq!(empty.snapshot_limits(), (MAX_RESULT_KEYS, MAX_RESULT_UNITS));

        let mut live = KeyUsage {
            count: MAX_LIVE_KEYS,
            units: MAX_LIVE_UNITS,
            ..Default::default()
        };
        assert_eq!(live.snapshot_limits(), (0, 0));
        live.release(PropertyKey::String(Vec::new()));
        assert_eq!(live.snapshot_limits(), (1, 0));
        live.release(PropertyKey::String(vec![0xd800, 0]));
        assert_eq!(live.snapshot_limits(), (2, 2));
    }

    #[test]
    fn oversized_typed_view_fails_before_virtual_key_work() {
        scratch(|vm| {
            let view = Value::Object(vm.heap.allocate_uint8_array(100 * 1024 * 1024).unwrap());
            let result = vm.with_descriptor_keys::<()>(&view, |_, _| {
                panic!("oversized view must not reach descriptor lookup")
            });
            assert!(matches!(
                result,
                Err(Stop::Resource("own-key-result-count"))
            ));
            assert_eq!(vm.fuel.consumed, 0);
        });
    }

    #[test]
    fn nested_count_preflight_uses_live_keys_and_restores_surrounding_usage() {
        scratch(|vm| {
            vm.descriptor_keys.count = MAX_LIVE_KEYS - 2;
            vm.descriptor_keys.retained_value_bytes = 42;
            let source = Value::String(vec![0xd800]);
            let result = vm.with_descriptor_keys(&source, |vm, keys| {
                assert_eq!(keys.len(), 2);
                assert_eq!(vm.descriptor_keys.units, 7);
                let nested = vm.with_descriptor_keys::<()>(&source, |_, _| {
                    panic!("the outer snapshot is still live")
                });
                assert!(matches!(
                    nested,
                    Err(Stop::Resource("own-key-result-count"))
                ));
                assert_eq!(vm.fuel.consumed, 4);

                for key in keys {
                    vm.release_descriptor_key(key);
                }
                let nested = vm.with_descriptor_keys(&source, |vm, _| {
                    vm.descriptor_keys.retained_value_bytes += 43;
                    Err::<(), _>(Stop::TYPE_ERROR)
                });
                assert!(matches!(nested, Err(Stop::Abrupt(GuestError::TypeError))));
                assert_eq!(vm.fuel.consumed, 8);
                assert_eq!(vm.descriptor_keys.count, MAX_LIVE_KEYS - 2);
                assert_eq!(vm.descriptor_keys.units, 0);
                assert_eq!(vm.descriptor_keys.retained_value_bytes, 42);
                Err::<(), _>(Stop::TYPE_ERROR)
            });
            assert!(matches!(result, Err(Stop::Abrupt(GuestError::TypeError))));
            assert_eq!(vm.descriptor_keys.count, MAX_LIVE_KEYS - 2);
            assert_eq!(vm.descriptor_keys.units, 0);
            assert_eq!(vm.descriptor_keys.retained_value_bytes, 42);
        });
    }

    #[test]
    fn one_short_virtual_snapshot_does_not_reach_descriptor_lookup() {
        scratch(|vm| {
            vm.charge(5).unwrap();
            let source = Value::String(vec![0xd800]);
            let result = vm.with_descriptor_keys::<()>(&source, |_, _| {
                panic!("the second virtual key is one credit short")
            });
            assert!(matches!(result, Err(Stop::Fuel)));
            assert_eq!(vm.fuel.consumed, 8);
            assert_eq!(vm.descriptor_keys.count, 0);
            assert_eq!(vm.descriptor_keys.units, 0);
        });
    }

    #[test]
    fn getter_return_value_is_charged_against_reentrant_limit_before_any_definition() {
        const LIVE_BYTES: usize = 16_777_216;
        const SOURCE: &str = r#"
            let target = {};
            let called = 0;
            let later = 0;
            let map = {
                first: {},
                second: { get value() { called += 1; return '\uD800'; } },
                get third() { later += 1; return {}; },
            };
        "#;
        scratch_with_source(SOURCE, 200_000, |vm| {
            let target = vm.find_binding("target").unwrap().unwrap().1.value.unwrap();
            let map = vm.find_binding("map").unwrap().unwrap().1.value.unwrap();
            let first = PropertyKey::from("first");
            let second = PropertyKey::from("second");
            let define_properties = vm.realm_intrinsic("Object.defineProperties");
            let args = [target.clone(), map];
            let called = |vm: &mut Vm<'_, _>| vm.find_binding("called").unwrap().unwrap().1.value;
            let later = |vm: &mut Vm<'_, _>| vm.find_binding("later").unwrap().unwrap().1.value;

            vm.descriptor_keys.retained_value_bytes = LIVE_BYTES - 2;
            let failed = vm.call(&Value::Undefined, &define_properties, &args);
            assert!(matches!(
                failed,
                Err(Stop::Resource("descriptor-retained-value-bytes"))
            ));
            assert_eq!(called(vm), Some(Value::Number(1.0)));
            assert_eq!(later(vm), Some(Value::Number(0.0)));
            assert!(vm.binding_own_property(&target, &first).unwrap().is_none());
            assert_eq!(vm.descriptor_keys.retained_value_bytes, LIVE_BYTES - 2);
            assert_eq!(vm.descriptor_keys.count, 0);
            assert_eq!(vm.descriptor_keys.units, 0);

            vm.descriptor_keys.retained_value_bytes = LIVE_BYTES - 3;
            assert_eq!(
                vm.call(&Value::Undefined, &define_properties, &args)
                    .unwrap(),
                target
            );
            assert_eq!(called(vm), Some(Value::Number(2.0)));
            assert_eq!(later(vm), Some(Value::Number(1.0)));
            assert!(vm.binding_own_property(&target, &first).unwrap().is_some());
            assert_eq!(
                vm.binding_own_property(&target, &second)
                    .unwrap()
                    .and_then(crate::heap::OwnProperty::into_data),
                Some(Value::String(vec![0xd800]))
            );
            assert_eq!(vm.descriptor_keys.retained_value_bytes, LIVE_BYTES - 3);
            assert_eq!(vm.descriptor_keys.count, 0);
            assert_eq!(vm.descriptor_keys.units, 0);
        });
    }

    #[test]
    fn guest_reentry_accounts_for_captured_outer_values_until_application() {
        const LIVE_BYTES: usize = 16_777_216;
        const SOURCE: &str = r#"
            let target = {};
            let nested = { leaf: '\uD800' };
            let map = {
                first: { value: undefined },
                second: {
                    get value() {
                        return Object.getOwnPropertyDescriptors(nested).leaf.value;
                    },
                },
            };
        "#;
        scratch_with_source(SOURCE, 200_000, |vm| {
            let target = vm.find_binding("target").unwrap().unwrap().1.value.unwrap();
            let map = vm.find_binding("map").unwrap().unwrap().1.value.unwrap();
            let define_properties = vm.realm_intrinsic("Object.defineProperties");
            let args = [target.clone(), map];
            let first = PropertyKey::from("first");
            let second = PropertyKey::from("second");

            vm.descriptor_keys.retained_value_bytes = LIVE_BYTES - 3;
            assert!(matches!(
                vm.call(&Value::Undefined, &define_properties, &args),
                Err(Stop::Resource("descriptor-retained-value-bytes"))
            ));
            assert!(vm.binding_own_property(&target, &first).unwrap().is_none());
            assert_eq!(vm.descriptor_keys.retained_value_bytes, LIVE_BYTES - 3);
            assert_eq!((vm.descriptor_keys.count, vm.descriptor_keys.units), (0, 0));

            vm.descriptor_keys.retained_value_bytes = LIVE_BYTES - 4;
            assert_eq!(
                vm.call(&Value::Undefined, &define_properties, &args)
                    .unwrap(),
                target
            );
            assert!(vm.binding_own_property(&target, &first).unwrap().is_some());
            assert_eq!(
                vm.binding_own_property(&target, &second)
                    .unwrap()
                    .and_then(crate::heap::OwnProperty::into_data),
                Some(Value::String(vec![0xd800]))
            );
            assert_eq!(vm.descriptor_keys.retained_value_bytes, LIVE_BYTES - 4);
            assert_eq!((vm.descriptor_keys.count, vm.descriptor_keys.units), (0, 0));
        });
    }

    #[test]
    fn indexed_application_keeps_its_patch_live_during_guest_reentry() {
        const LIVE_BYTES: usize = 16_777_216;
        const SOURCE: &str = r#"
            let target = new Uint8Array([1]);
            let nested = { leaf: '\uD800' };
            let map = {
                0: { value: {
                    valueOf() {
                        Object.getOwnPropertyDescriptors(nested);
                        return 9;
                    },
                } },
            };
        "#;
        scratch_with_source(SOURCE, 200_000, |vm| {
            let target = vm.find_binding("target").unwrap().unwrap().1.value.unwrap();
            let map = vm.find_binding("map").unwrap().unwrap().1.value.unwrap();
            let define_properties = vm.realm_intrinsic("Object.defineProperties");
            let args = [target.clone(), map];
            let Value::Object(view) = target else {
                panic!("fixture target must be a view");
            };

            // The outer patch holds a nine-byte object reference while its
            // valueOf requests a three-byte String descriptor from the inner call.
            vm.descriptor_keys.retained_value_bytes = LIVE_BYTES - 11;
            assert!(matches!(
                vm.call(&Value::Undefined, &define_properties, &args),
                Err(Stop::Resource("descriptor-retained-value-bytes"))
            ));
            assert_eq!(vm.heap.uint8_get(view, 0).unwrap(), Some(1));
            assert_eq!(vm.descriptor_keys.retained_value_bytes, LIVE_BYTES - 11);
            assert_eq!((vm.descriptor_keys.count, vm.descriptor_keys.units), (0, 0));

            vm.descriptor_keys.retained_value_bytes = LIVE_BYTES - 12;
            assert_eq!(
                vm.call(&Value::Undefined, &define_properties, &args)
                    .unwrap(),
                target
            );
            assert_eq!(vm.heap.uint8_get(view, 0).unwrap(), Some(9));
            assert_eq!(vm.descriptor_keys.retained_value_bytes, LIVE_BYTES - 12);
            assert_eq!((vm.descriptor_keys.count, vm.descriptor_keys.units), (0, 0));
        });
    }
}
