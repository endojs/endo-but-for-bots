//! Bulk own-descriptor reflection and two-phase definition in profile 60.

use super::*;
use crate::heap::encoded_value_width;

const CALL_VALUE_BYTES: usize = 8_388_608;
const LIVE_VALUE_BYTES: usize = 16_777_216;

pub(super) struct DescriptorPatch {
    pub(super) enumerable: Option<bool>,
    pub(super) configurable: Option<bool>,
    pub(super) value: Option<Value>,
    pub(super) writable: Option<bool>,
    pub(super) getter: Option<Value>,
    pub(super) setter: Option<Value>,
}

impl DescriptorPatch {
    pub(super) fn is_accessor(&self) -> bool {
        self.getter.is_some() || self.setter.is_some()
    }

    pub(super) fn is_data(&self) -> bool {
        self.writable.is_some() || self.value.is_some()
    }

    fn retained_width(&self) -> usize {
        [&self.value, &self.getter, &self.setter]
            .into_iter()
            .filter_map(Option::as_ref)
            .map(encoded_value_width)
            .sum()
    }
}

/// The surrounding call can retain patches while invoking guest getters or indexed conversions.
#[derive(Clone, Copy)]
pub(super) struct ValueBudget {
    surrounding: usize,
}

impl ValueBudget {
    fn remaining(self, live: usize) -> usize {
        (CALL_VALUE_BYTES - (live - self.surrounding)).min(LIVE_VALUE_BYTES - live)
    }

    fn retain<G: StoreGroup>(self, vm: &mut Vm<'_, G>, value: &Value) -> VmResult<()> {
        let width = encoded_value_width(value);
        if width > self.remaining(vm.descriptor_keys.retained_value_bytes) {
            return Err(Stop::Resource("descriptor-retained-value-bytes"));
        }
        vm.meter_retained_value(value)?;
        if let Value::String(units) = value {
            vm.charge_units(units.len())?;
        }
        vm.descriptor_keys.retained_value_bytes += width;
        Ok(())
    }
}

impl<G: StoreGroup> Vm<'_, G> {
    pub(super) fn complete_descriptor_fields(
        property: OwnProperty,
        standard_order: bool,
    ) -> [(&'static str, Value); 4] {
        let enumerable = ("enumerable", Value::Bool(property.enumerable()));
        let configurable = ("configurable", Value::Bool(property.configurable()));
        let writable = ("writable", Value::Bool(property.writable()));
        match property {
            OwnProperty::Accessor { get, set, .. } => {
                let get = ("get", get.unwrap_or(Value::Undefined));
                let set = ("set", set.unwrap_or(Value::Undefined));
                if standard_order {
                    [get, set, enumerable, configurable]
                } else {
                    [enumerable, configurable, get, set]
                }
            }
            OwnProperty::Data(value)
            | OwnProperty::FunctionMetadata(value)
            | OwnProperty::DataDescriptor { value, .. } => {
                let value = ("value", value);
                if standard_order {
                    [value, writable, enumerable, configurable]
                } else {
                    [enumerable, configurable, writable, value]
                }
            }
        }
    }

    pub(super) fn select_descriptor_field(
        &mut self,
        object: &Value,
        budget: Option<ValueBudget>,
        name: &str,
    ) -> VmResult<Option<Value>> {
        let Some(budget) = budget else {
            return self.descriptor_field(object, name);
        };
        self.charge(1)?;
        let key = PropertyKey::String(key_units(name));
        if !self.has_bulk_descriptor_field(object, &key)? {
            return Ok(None);
        }
        let retained = matches!(name, "value" | "get" | "set");
        let limit = retained.then(|| budget.remaining(self.descriptor_keys.retained_value_bytes));
        let value = self.get_bulk_descriptor_field(object, &key, limit)?;
        if retained {
            budget.retain(self, &value)?;
        }
        Ok(Some(value))
    }

    fn with_bulk_source<T>(
        &mut self,
        source: &Value,
        operation: impl FnOnce(&mut Self, &Value, Vec<PropertyKey>, ValueBudget) -> VmResult<T>,
    ) -> VmResult<T> {
        self.charge(1)?;
        if matches!(source, Value::Undefined | Value::Null) {
            return Err(Stop::TYPE_ERROR);
        }
        let boxed = self.box_reflection_primitive(source)?;
        let source = boxed.as_ref().unwrap_or(source);
        let budget = ValueBudget {
            surrounding: self.descriptor_keys.retained_value_bytes,
        };
        self.with_descriptor_keys(source, |vm, keys| operation(vm, source, keys, budget))
    }

    // req: OBJDESC-READ-1, OBJDESC-WORK-1
    pub(super) fn bulk_own_descriptors(&mut self, source: &Value) -> VmResult<Value> {
        self.with_bulk_source(source, |vm, source, keys, budget| {
            vm.charge(1)?;
            let result = Value::Object(vm.heap.allocate(ObjectKind::Ordinary)?);
            for key in keys {
                vm.charge(1)?;
                let remaining = budget.remaining(vm.descriptor_keys.retained_value_bytes);
                if let Some(property) = vm.bulk_own_descriptor(source, &key, remaining)? {
                    vm.charge(1)?;
                    let object = Value::Object(vm.heap.allocate(ObjectKind::Ordinary)?);
                    for (name, value) in Self::complete_descriptor_fields(property, true) {
                        if matches!(name, "get" | "set" | "value") {
                            budget.retain(vm, &value)?;
                        }
                        vm.charge(1)?;
                        vm.define_own_data_property(
                            &object,
                            &PropertyKey::String(key_units(name)),
                            &value,
                        )?;
                    }
                    vm.charge(1)?;
                    vm.define_own_data_property(&result, &key, &object)?;
                }
                vm.release_descriptor_key(key);
            }
            Ok(result)
        })
    }

    // req: OBJDESC-DEFINE-1, OBJDESC-CONVERT-1, OBJDESC-FAIL-1
    pub(super) fn bulk_define_properties(
        &mut self,
        target: &Value,
        source: &Value,
    ) -> VmResult<Value> {
        if !is_object(target) {
            return Err(Stop::TYPE_ERROR);
        }
        self.with_bulk_source(source, |vm, source, keys, budget| {
            let mut patches = Vec::new();
            for key in keys {
                vm.charge(1)?;
                if !vm.bulk_descriptor_map_enumerable(source, &key)? {
                    vm.release_descriptor_key(key);
                    continue;
                }
                vm.charge(1)?;
                let record = vm.get_bulk_descriptor_field(source, &key, None)?;
                let patch = vm.capture_descriptor(&record, Some(budget))?;
                vm.charge(1)?;
                patches.push((key, patch));
            }
            for (key, patch) in patches {
                let width = patch.retained_width();
                vm.charge(1)?;
                vm.apply_descriptor(target, &key, patch)?;
                vm.descriptor_keys.retained_value_bytes -= width;
                vm.release_descriptor_key(key);
            }
            vm.copy_library_value(target)
        })
    }
}
