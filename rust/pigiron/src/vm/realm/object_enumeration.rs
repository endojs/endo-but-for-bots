//! Native EnumerableOwnProperties and direct creation of its result Arrays.

use super::*;

const OBJECT_REFERENCE_BYTES: usize = 9;
const LIST_ENTRY_BYTES: usize = 32;

impl<G: StoreGroup> Vm<'_, G> {
    pub(super) fn object_enumeration(&mut self, input: &Value, entries: bool) -> VmResult<Value> {
        // Native dispatch already holds the call depth slot.
        self.with_proxy_reflect_scratch(|vm| {
            let mut collected = Vec::new();
            vm.collect_own_values(input, entries, &mut collected)?;

            vm.reserve_proxy_scratch(OBJECT_REFERENCE_BYTES)?;
            vm.charge(1)?;
            let result = vm.heap.allocate_array(collected.len() as u32)?;
            for (index, value) in collected.into_iter().enumerate() {
                vm.charge(1)?;
                vm.define_enumeration_element(result, &index.to_string(), &value)?;
                let width = LIST_ENTRY_BYTES + encoded_value_width(&value);
                drop(value);
                vm.release_proxy_scratch(width);
            }
            Ok(Value::Object(result))
        })
    }

    fn collect_own_values(
        &mut self,
        input: &Value,
        entries: bool,
        collected: &mut Vec<Value>,
    ) -> VmResult<()> {
        if matches!(input, Value::Null | Value::Undefined) {
            return Err(Stop::TYPE_ERROR);
        }
        let target_width = if is_object(input) {
            encoded_value_width(input)
        } else {
            OBJECT_REFERENCE_BYTES
        };
        self.reserve_proxy_scratch(target_width)?;
        let target = self.box_iteration_receiver(input)?;
        let (keys, key_width) = self.retain_guest_own_keys(&target)?;
        for key in &keys {
            let PropertyKey::String(units) = key else {
                continue;
            };
            self.charge(1)?;
            let enumerable = if self.is_guest_proxy(&target)? {
                self.with_proxy_scratch_scope(|vm| {
                    let property = vm.proxy_observed_own_property(&target, key, true)?;
                    Ok(property.is_some_and(|property| property.enumerable()))
                })?
            } else {
                let profile = self.profile;
                self.heap.own_string_enumerable(&target, units, |name| {
                    index_key_for_profile(name, profile)
                })? == Some(true)
            };
            if !enumerable {
                continue;
            }

            self.charge(1)?;
            let value = self.get_from_property_chain(
                &target,
                &target,
                key,
                true,
                GetRead::ObjectEnumeration,
            )?;
            self.retain_proxy_value(&value)?;

            self.reserve_proxy_scratch(LIST_ENTRY_BYTES)?;
            let collected_value = if entries {
                self.reserve_proxy_scratch(OBJECT_REFERENCE_BYTES)?;
                self.charge(1)?;
                let pair = self.heap.allocate_array(2)?;

                let key_value_width = 1 + 2 * units.len();
                self.reserve_proxy_scratch(key_value_width)?;
                self.charge(1)?;
                self.charge_units(units.len())?;
                self.define_enumeration_element(pair, "0", &Value::String(units.clone()))?;
                self.release_proxy_scratch(key_value_width);

                self.charge(1)?;
                self.define_enumeration_element(pair, "1", &value)?;
                let width = encoded_value_width(&value);
                drop(value);
                self.release_proxy_scratch(width);
                Value::Object(pair)
            } else {
                value
            };
            self.charge(1)?;
            collected.push(collected_value);
        }
        drop(keys);
        drop(target);
        self.release_proxy_scratch(key_width + target_width);
        Ok(())
    }

    fn define_enumeration_element(
        &mut self,
        array: ObjectId,
        index: &str,
        value: &Value,
    ) -> VmResult<()> {
        let key = PropertyKey::from(index);
        self.meter_bigint_property_write(&key, value, true, true, true)?;
        let PropertyKey::String(units) = key else {
            unreachable!("Array index is a String");
        };
        // The writeback path encodes the borrowed value directly into the
        // property record without creating another host Value.
        if !self
            .heap
            .define_writeback_data(array, &units, value, |_| Ok::<(), Stop>(()))?
        {
            return Err(invalid_code("fresh Array rejected its own element"));
        }
        Ok(())
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use crate::vm::reflect_call::tests::scratch_with_profile;

    #[test]
    fn enumeration_debits_include_only_the_entries_key_copy_width() {
        for (entries, width, expected) in [
            (false, 0, 6),
            (false, 64, 6),
            (false, 65, 6),
            (true, 0, 9),
            (true, 64, 10),
            (true, 65, 11),
        ] {
            for budget in [expected - 1, expected] {
                scratch_with_profile(ScriptProfile::ObjectEnumeration63, "", |vm| {
                    let source = vm.heap.allocate(ObjectKind::Ordinary).unwrap();
                    vm.heap
                        .set_property(source, &vec![120; width], &Value::Bool(true))
                        .unwrap();

                    vm.fuel.initial = budget;
                    vm.fuel.remaining = budget;
                    let available = vm.remaining_proxy_scratch();
                    let result = vm.object_enumeration(&Value::Object(source), entries);
                    assert_eq!(vm.fuel.consumed, budget);
                    assert_eq!(vm.remaining_proxy_scratch(), available);
                    if budget == expected {
                        let result = result.unwrap();
                        let first = vm.get_property(&result, &key_units("0")).unwrap();
                        if entries {
                            assert_eq!(
                                vm.get_property(&first, &key_units("0")).unwrap(),
                                Value::String(vec![120; width])
                            );
                            assert_eq!(
                                vm.get_property(&first, &key_units("1")).unwrap(),
                                Value::Bool(true)
                            );
                        } else {
                            assert_eq!(first, Value::Bool(true));
                        }
                    } else {
                        assert!(matches!(result, Err(Stop::Fuel)));
                    }
                });
            }
        }
    }

    #[test]
    fn enumeration_preserves_keys_and_values_across_a_reentrant_proxy_get() {
        scratch_with_profile(
            ScriptProfile::ObjectEnumeration63,
            r#"
            function observe() {
                let trace = "";
                const wrapped = new Proxy({ a: 1, b: 2 }, {
                    ownKeys() { return ["b", Symbol.iterator, "a"]; },
                    getOwnPropertyDescriptor(target, key) {
                        trace += "d" + key;
                        return { configurable: true, enumerable: true, value: 42 };
                    },
                    get(target, key, receiver) {
                        if (receiver !== wrapped) throw "wrong receiver";
                        trace += "g" + key;
                        return Object.values({ item: target[key] })[0];
                    }
                });
                const pairs = Object.entries(wrapped);
                return trace + ":" + pairs[0][0] + pairs[0][1] + pairs[1][0] + pairs[1][1];
            }
            "#,
            |vm| {
                let observe = vm
                    .get_property(&Value::Object(vm.frame.global), &key_units("observe"))
                    .unwrap();
                let available = vm.remaining_proxy_scratch();
                let result = vm.call(&Value::Undefined, &observe, &[]).unwrap();
                assert_eq!(result, Value::from("dbgbdaga:b2a1"));
                assert_eq!(vm.remaining_proxy_scratch(), available);
            },
        );
    }

    #[test]
    fn nested_enumeration_shares_the_retained_value_budget() {
        let script = r#"
            const inner = { payload: "WIDE" };
            function observeInner() { return Object.values(inner); }
            function observeOuter() {
                const outer = {
                    a: "WIDE",
                    get b() { return Object.values(inner); }
                };
                return Object.values(outer);
            }
        "#
        .replace("WIDE", &"x".repeat(200));
        scratch_with_profile(ScriptProfile::ObjectEnumeration63, &script, |vm| {
            let global = Value::Object(vm.frame.global);
            let inner = vm
                .get_property(&global, &key_units("observeInner"))
                .unwrap();
            let outer = vm
                .get_property(&global, &key_units("observeOuter"))
                .unwrap();
            let available = vm.remaining_proxy_scratch();
            let constrained = 1000;
            vm.reserve_proxy_scratch(available - constrained).unwrap();

            assert!(vm.call(&Value::Undefined, &inner, &[]).is_ok());
            assert!(matches!(
                vm.call(&Value::Undefined, &outer, &[]),
                Err(Stop::Resource("proxy-scratch-bytes"))
            ));
            assert_eq!(vm.remaining_proxy_scratch(), constrained);
        });
    }

    #[test]
    fn enumeration_boxes_utf16_and_skips_hidden_ordinary_data() {
        scratch_with_profile(ScriptProfile::ObjectEnumeration63, "", |vm| {
            let source = vm.heap.allocate(ObjectKind::Ordinary).unwrap();
            assert!(vm
                .heap
                .define_data_property(
                    source,
                    &key_units("hidden"),
                    &Value::String(vec![120; crate::vm::MAX_STRING_UNITS]),
                    true,
                    false,
                    true
                )
                .unwrap());
            let available = vm.remaining_proxy_scratch();
            vm.reserve_proxy_scratch(available - 512).unwrap();
            let result = vm
                .object_enumeration(&Value::Object(source), false)
                .unwrap();
            assert_eq!(
                vm.get_property(&result, &key_units("length")).unwrap(),
                Value::Number(0.0)
            );
            assert_eq!(vm.remaining_proxy_scratch(), 512);

            let units = [0xd800, 0xdfff, 0xd800];
            let result = vm
                .object_enumeration(&Value::String(units.to_vec()), false)
                .unwrap();
            for (index, unit) in units.into_iter().enumerate() {
                assert_eq!(
                    vm.get_property(&result, &key_units(&index.to_string()))
                        .unwrap(),
                    Value::String(vec![unit])
                );
            }
            assert_eq!(vm.remaining_proxy_scratch(), 512);
        });
    }
}
