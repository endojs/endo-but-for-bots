use super::*;
use crate::vm::{
    reflect_call::tests::{scratch_with_profile, scratch_with_setup},
    GuestError,
};

const FAIL: &str = "function fail() { return null.x; }";

#[test]
fn set_reports_refusal_separately_from_a_setters_type_error() {
    scratch_with_setup(FAIL, |vm| {
        let base = vm.heap.allocate(ObjectKind::Ordinary).unwrap();
        let receiver = vm.heap.allocate(ObjectKind::Ordinary).unwrap();
        let key = PropertyKey::String(key_units("item"));
        let value = Value::Number(7.0);
        let base_value = Value::Object(base);
        let receiver_value = Value::Object(receiver);
        vm.write_binding_prototype(receiver, &base_value).unwrap();

        let name = key_units("item");
        vm.heap
            .define_accessor_fixture(base, &name, None, None, true, true)
            .unwrap();
        assert!(!vm
            .try_set_binding_property(&receiver_value, &key, &value)
            .unwrap());
        assert!(!vm
            .try_set_binding_property_from(&base_value, &receiver_value, &key, &value)
            .unwrap());
        assert!(matches!(
            vm.set_binding_property(&receiver_value, &key, &value),
            Err(Stop::Abrupt(GuestError::TypeError))
        ));
        assert!(matches!(
            vm.set_binding_property_from(&base_value, &receiver_value, &key, &value),
            Err(Stop::Abrupt(GuestError::TypeError))
        ));

        let fail = vm
            .get_property(&Value::Object(vm.frame.global), &key_units("fail"))
            .unwrap();
        vm.heap
            .define_accessor_fixture(base, &name, None, Some(fail), true, true)
            .unwrap();
        assert!(matches!(
            vm.try_set_binding_property(&receiver_value, &key, &value),
            Err(Stop::Abrupt(GuestError::TypeError))
        ));
        assert!(matches!(
            vm.try_set_binding_property_from(&base_value, &receiver_value, &key, &value),
            Err(Stop::Abrupt(GuestError::TypeError))
        ));
    });
}

#[test]
fn set_propagates_receiver_definition_outcomes_and_coercion_errors() {
    scratch_with_setup(
        &format!("{FAIL} var coercion = {{ valueOf: fail }};"),
        |vm| {
            let coercion = vm
                .get_property(&Value::Object(vm.frame.global), &key_units("coercion"))
                .unwrap();
            assert!(matches!(coercion, Value::Object(_)));
            let array = vm.heap.allocate(ObjectKind::Array).unwrap();
            let item = Value::Number(7.0);
            for (index, configurable) in [("1", false), ("2", true)] {
                assert!(vm
                    .heap
                    .define_data_property(array, &key_units(index), &item, true, true, configurable)
                    .unwrap());
            }
            let array_value = Value::Object(array);
            let length = PropertyKey::String(key_units("length"));
            assert!(matches!(
                vm.try_set_binding_property(&array_value, &length, &coercion),
                Err(Stop::Abrupt(GuestError::TypeError))
            ));
            assert!(!vm
                .try_set_binding_property(&array_value, &length, &Value::Number(0.0))
                .unwrap());
            assert_eq!(
                vm.heap.get_property(array, &key_units("length")).unwrap(),
                Value::Number(2.0)
            );
            assert!(!vm.heap.has_property(array, &key_units("2")).unwrap());

            let base = Value::Object(vm.heap.allocate(ObjectKind::Ordinary).unwrap());
            let view = Value::Object(vm.heap.allocate_uint8_array(1).unwrap());
            let index = PropertyKey::String(key_units("1"));
            assert!(!vm
                .try_set_binding_property_from(&base, &view, &index, &coercion)
                .unwrap());
            assert!(matches!(
                vm.try_set_binding_property(&view, &index, &coercion),
                Err(Stop::Abrupt(GuestError::TypeError))
            ));
            assert!(matches!(
                vm.try_set_binding_property_from(&view, &view, &index, &coercion),
                Err(Stop::Abrupt(GuestError::TypeError))
            ));
            assert!(vm
                .try_set_binding_property_from(&view, &base, &index, &coercion)
                .unwrap());
        },
    );
}

#[test]
fn inherited_data_set_updates_only_the_receiver_and_preserves_edge_charges() {
    for profile in [ScriptProfile::Json61, ScriptProfile::Proxy62] {
        scratch_with_profile(profile, "", |vm| {
            let owner = vm.heap.allocate(ObjectKind::Ordinary).unwrap();
            let base = vm.heap.allocate(ObjectKind::Ordinary).unwrap();
            let direct = vm.heap.allocate(ObjectKind::Ordinary).unwrap();
            let receiver = vm.heap.allocate(ObjectKind::Ordinary).unwrap();
            for object in [base, direct] {
                vm.write_binding_prototype(object, &Value::Object(owner))
                    .unwrap();
            }
            let name = key_units("item");
            let key = PropertyKey::String(name.clone());
            let original = Value::Number(3.0);
            let next = Value::Number(7.0);
            vm.heap.set_property(owner, &name, &original).unwrap();

            let before = vm.fuel.consumed;
            assert!(vm
                .try_set_binding_property(&Value::Object(direct), &key, &next)
                .unwrap());
            assert_eq!(vm.fuel.consumed - before, 0);

            let before = vm.fuel.consumed;
            assert!(vm
                .try_set_binding_property_from(
                    &Value::Object(base),
                    &Value::Object(receiver),
                    &key,
                    &next,
                )
                .unwrap());
            assert_eq!(vm.fuel.consumed - before, 1);

            assert_eq!(vm.heap.get_property(owner, &name).unwrap(), original);
            assert!(!vm.heap.has_property(base, &name).unwrap());
            for object in [direct, receiver] {
                assert_eq!(vm.heap.get_property(object, &name).unwrap(), next);
            }
        });
    }
}

#[test]
fn trapless_proxy_set_only_adds_the_three_exotic_debits() {
    scratch_with_profile(ScriptProfile::Proxy62, "", |vm| {
        let target = vm.heap.allocate(ObjectKind::Ordinary).unwrap();
        let handler = vm.heap.allocate(ObjectKind::Ordinary).unwrap();
        let receiver = Value::Object(vm.heap.allocate(ObjectKind::Ordinary).unwrap());
        let key = PropertyKey::from("item");
        let value = Value::Number(7.0);
        vm.heap
            .set_property(target, &key_units("item"), &Value::Undefined)
            .unwrap();
        vm.heap
            .set_property(handler, &key_units("set"), &Value::Null)
            .unwrap();
        let proxy = vm
            .create_guest_proxy(&[Value::Object(target), Value::Object(handler)])
            .unwrap();

        let before = vm.fuel.consumed;
        assert!(vm
            .try_set_binding_property_from(&Value::Object(proxy), &receiver, &key, &value)
            .unwrap());
        assert_eq!(vm.fuel.consumed - before, 3);
        assert_eq!(
            vm.get_binding_property(&receiver, &key, true).unwrap(),
            value
        );
    });
}

#[test]
fn reflect_string_key_and_activation_share_the_outer_scratch_budget() {
    scratch_with_profile(ScriptProfile::Proxy62, "", |vm| {
        let target = Value::Object(vm.heap.allocate(ObjectKind::Ordinary).unwrap());
        let args = [target, Value::String(vec![0xdc00, 0x61])];
        // A native Reflect activation reserves 128 bytes. This two-unit key needs five.
        for method in [
            "Reflect.get",
            "Reflect.set",
            "Reflect.has",
            "Reflect.deleteProperty",
        ] {
            let id = vm.profile.manifest().intrinsic(method).unwrap();
            let remaining = vm.remaining_proxy_scratch();
            let result = vm.with_proxy_scratch_scope(|vm| {
                vm.reserve_proxy_scratch(remaining - 132)?;
                vm.call_manifest(id, &Value::Undefined, &args)
            });
            assert!(
                matches!(result, Err(Stop::Resource("proxy-scratch-bytes"))),
                "{method}"
            );
            assert_eq!(vm.remaining_proxy_scratch(), remaining);
        }
        let get = vm.profile.manifest().intrinsic("Reflect.get").unwrap();
        let remaining = vm.remaining_proxy_scratch();
        let result = vm.with_proxy_scratch_scope(|vm| {
            vm.reserve_proxy_scratch(remaining - 133)?;
            vm.call_manifest(get, &Value::Undefined, &args)
        });
        assert_eq!(result.unwrap(), Value::Undefined);
        assert_eq!(vm.remaining_proxy_scratch(), remaining);
    });
}
