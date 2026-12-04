//! Proxy property descriptor dispatch and conversion.

use super::*;
use crate::vm::native::argument;

#[derive(Default)]
pub(super) struct ProxyDescriptor {
    pub(super) enumerable: Option<bool>,
    pub(super) configurable: Option<bool>,
    pub(super) value: Option<Value>,
    pub(super) writable: Option<bool>,
    pub(super) getter: Option<Value>,
    pub(super) setter: Option<Value>,
}

impl ProxyDescriptor {
    pub(super) fn is_accessor(&self) -> bool {
        self.getter.is_some() || self.setter.is_some()
    }

    pub(super) fn is_data(&self) -> bool {
        self.value.is_some() || self.writable.is_some()
    }

    pub(super) fn retained_width(&self) -> usize {
        [&self.value, &self.getter, &self.setter]
            .into_iter()
            .filter_map(Option::as_ref)
            .map(encoded_value_width)
            .sum()
    }

    fn complete(&mut self) {
        if self.is_accessor() {
            self.getter.get_or_insert(Value::Undefined);
            self.setter.get_or_insert(Value::Undefined);
        } else {
            self.value.get_or_insert(Value::Undefined);
            self.writable.get_or_insert(false);
        }
        self.enumerable.get_or_insert(false);
        self.configurable.get_or_insert(false);
    }

    fn into_complete_property(self) -> OwnProperty {
        let enumerable = self.enumerable.unwrap_or(false);
        let configurable = self.configurable.unwrap_or(false);
        if self.is_accessor() {
            OwnProperty::Accessor {
                get: self
                    .getter
                    .filter(|value| !matches!(value, Value::Undefined)),
                set: self
                    .setter
                    .filter(|value| !matches!(value, Value::Undefined)),
                enumerable,
                configurable,
            }
        } else {
            descriptor(
                self.value.unwrap_or(Value::Undefined),
                self.writable.unwrap_or(false),
                enumerable,
                configurable,
            )
        }
    }
}

impl<G: StoreGroup> Vm<'_, G> {
    pub(super) fn define_property62(&mut self, args: &[Value], reflect: bool) -> VmResult<Value> {
        let target = argument(args, 0);
        if reflect {
            self.check_reflect_object(target)?;
        } else if !is_object(target) {
            return Err(Stop::TYPE_ERROR);
        }
        let key = self.proxy_descriptor_key(argument(args, 1))?;
        let descriptor = argument(args, 2);
        if reflect {
            self.check_reflect_object(descriptor)?;
        }
        let patch = self.capture_proxy_descriptor(descriptor, reflect)?;
        let accepted = self.guest_define_own_property(target, &key, patch)?;
        if reflect {
            Ok(Value::Bool(accepted))
        } else if accepted {
            self.copy_library_value(target)
        } else {
            Err(Stop::TYPE_ERROR)
        }
    }

    pub(super) fn proxy_descriptor_key(&mut self, argument: &Value) -> VmResult<PropertyKey> {
        let primitive = self.primitive(argument, true)?;
        let key = match primitive.as_ref() {
            Value::Symbol(symbol) => PropertyKey::Symbol(*symbol),
            Value::DynamicSymbol(symbol) => PropertyKey::DynamicSymbol(*symbol),
            Value::String(units) => {
                self.charge_units(units.len())?;
                self.reserve_proxy_scratch(1 + 2 * units.len())?;
                return match primitive {
                    Cow::Owned(Value::String(units)) => Ok(PropertyKey::String(units)),
                    _ => Ok(PropertyKey::String(units.clone())),
                };
            }
            primitive => PropertyKey::String(self.string(primitive)?),
        };
        self.reserve_proxy_scratch(key.encoded_width())?;
        Ok(key)
    }

    pub(super) fn guest_define_own_property(
        &mut self,
        target: &Value,
        key: &PropertyKey,
        patch: ProxyDescriptor,
    ) -> VmResult<bool> {
        if let Value::Object(id) = target {
            if self.heap.proxy_brand(*id)? == Some(ObjectKind::Proxy) {
                return self.proxy_define_own_property(*id, key, patch, None);
            }
        }
        self.try_apply_descriptor(target, key, patch, true)
    }

    pub(super) fn proxy_define_own_property(
        &mut self,
        id: ObjectId,
        key: &PropertyKey,
        patch: ProxyDescriptor,
        json_allowance: Option<usize>,
    ) -> VmResult<bool> {
        self.with_proxy_activation(id, |vm, target, handler| {
            let trap = vm.proxy_get_method(&handler, "defineProperty")?;
            let Some(trap) = trap else {
                vm.charge(1)?;
                if let Some(bytes) = json_allowance {
                    let value = patch
                        .value
                        .as_ref()
                        .ok_or_else(|| invalid_code("missing JSON definition value"))?;
                    return vm.try_define_own_data_property(&target, key, value, bytes);
                }
                return vm.guest_define_own_property(&target, key, patch);
            };

            let (target, accepted) = vm.with_proxy_scratch_scope(|vm| {
                let descriptor = vm.proxy_descriptor_object(&patch)?;
                vm.reserve_proxy_scratch(key.encoded_width())?;
                let args = [target, key.to_value(), descriptor];
                vm.charge(1)?;
                let accepted = truthy(&vm.call(&handler, &trap, &args)?);
                let [target, _, _] = args;
                Ok((target, accepted))
            })?;
            if !accepted {
                return Ok(false);
            }

            let target = &target;
            vm.charge(1)?;
            let current = vm.proxy_observed_own_property(target, key, true)?;
            if let Some(current) = &current {
                vm.retain_own_property(current)?;
            }
            vm.charge(1)?;
            let extensible = vm.guest_extensibility(target, ExtensibilityOp::IsExtensible)?;
            let setting_nonconfigurable = patch.configurable == Some(false);
            let Some(current) = current else {
                return if extensible && !setting_nonconfigurable {
                    Ok(true)
                } else {
                    Err(Stop::TYPE_ERROR)
                };
            };

            if !vm.proxy_compatible_descriptor(extensible, &patch, Some(&current))?
                || setting_nonconfigurable && current.configurable()
                || !current.configurable() && current.writable() && patch.writable == Some(false)
            {
                return Err(Stop::TYPE_ERROR);
            }
            Ok(true)
        })
    }

    fn proxy_descriptor_object(&mut self, patch: &ProxyDescriptor) -> VmResult<Value> {
        self.charge(1)?;
        let object = Value::Object(self.heap.allocate(ObjectKind::Ordinary)?);
        self.retain_proxy_value(&object)?;
        let boolean = |flag: Option<bool>| match flag {
            Some(true) => Some(&Value::Bool(true)),
            Some(false) => Some(&Value::Bool(false)),
            None => None,
        };
        for (key, value) in [
            ("value", patch.value.as_ref()),
            ("writable", boolean(patch.writable)),
            ("get", patch.getter.as_ref()),
            ("set", patch.setter.as_ref()),
            ("enumerable", boolean(patch.enumerable)),
            ("configurable", boolean(patch.configurable)),
        ] {
            if let Some(value) = value {
                self.charge(1)?;
                self.define_own_data_property(&object, &PropertyKey::from(key), value)?;
            }
        }
        Ok(object)
    }

    pub(super) fn proxy_get_own_property(
        &mut self,
        id: ObjectId,
        key: &PropertyKey,
        mode: proxy::ProxyOwnRead,
    ) -> VmResult<Option<OwnProperty>> {
        self.with_proxy_activation(id, |vm, target, handler| {
            let trap = vm.proxy_get_method(&handler, "getOwnPropertyDescriptor")?;
            vm.charge(1)?;
            let Some(trap) = trap else {
                return vm.read_proxy_property(&target, key, mode);
            };

            let (target, result) = vm.with_proxy_scratch_scope(|vm| {
                vm.reserve_proxy_scratch(key.encoded_width())?;
                let args = [target, key.to_value()];
                let result = vm.call(&handler, &trap, &args)?;
                let [target, _] = args;
                Ok((target, result))
            })?;
            if !matches!(
                &result,
                Value::Object(_) | Value::Native(_) | Value::Undefined
            ) {
                return Err(Stop::TYPE_ERROR);
            }
            vm.retain_proxy_value(&result)?;

            let target = &target;
            vm.charge(1)?;
            let current = vm.proxy_observed_own_property(target, key, true)?;
            if matches!(result, Value::Undefined) {
                let Some(current) = current else {
                    return Ok(None);
                };
                if !current.configurable() {
                    return Err(Stop::TYPE_ERROR);
                }
                drop(current);
                vm.charge(1)?;
                if !vm.guest_extensibility(target, ExtensibilityOp::IsExtensible)? {
                    return Err(Stop::TYPE_ERROR);
                }
                return Ok(None);
            }

            if let Some(current) = &current {
                vm.retain_own_property(current)?;
            }
            vm.charge(1)?;
            let extensible = vm.guest_extensibility(target, ExtensibilityOp::IsExtensible)?;
            let mut reported = vm.capture_proxy_descriptor(&result, true)?;
            vm.reserve_proxy_scratch(reported.completion_value_width())?;
            reported.complete();
            if !vm.proxy_compatible_descriptor(extensible, &reported, current.as_ref())? {
                return Err(Stop::TYPE_ERROR);
            }
            if reported.configurable == Some(false)
                && current.as_ref().is_none_or(|property| {
                    property.configurable()
                        || reported.writable == Some(false) && property.writable()
                })
            {
                return Err(Stop::TYPE_ERROR);
            }
            if let proxy::ProxyOwnRead::BulkDescriptor(bytes) = mode {
                Self::descriptor_width_fits(reported.retained_width(), Some(bytes))?;
            }
            Ok(Some(reported.into_complete_property()))
        })
    }

    pub(in crate::vm) fn proxy_observed_own_property(
        &mut self,
        target: &Value,
        key: &PropertyKey,
        complete: bool,
    ) -> VmResult<Option<OwnProperty>> {
        self.validate_dynamic_key(key)?;
        let mode = if complete {
            proxy::ProxyOwnRead::Invariant
        } else {
            proxy::ProxyOwnRead::Method
        };
        self.read_proxy_property(target, key, mode)
    }

    pub(super) fn retain_own_property(&mut self, property: &OwnProperty) -> VmResult<()> {
        match property {
            OwnProperty::Accessor { get, set, .. } => {
                self.retain_proxy_value(get.as_ref().unwrap_or(&Value::Undefined))?;
                self.retain_proxy_value(set.as_ref().unwrap_or(&Value::Undefined))
            }
            OwnProperty::Data(value)
            | OwnProperty::FunctionMetadata(value)
            | OwnProperty::DataDescriptor { value, .. } => self.retain_proxy_value(value),
        }
    }

    fn capture_proxy_descriptor(
        &mut self,
        object: &Value,
        new_debits: bool,
    ) -> VmResult<ProxyDescriptor> {
        if !matches!(object, Value::Object(_) | Value::Native(_)) {
            return Err(Stop::TYPE_ERROR);
        }
        let enumerable = self
            .proxy_descriptor_field(object, "enumerable", false, new_debits)?
            .as_ref()
            .map(truthy);
        let configurable = self
            .proxy_descriptor_field(object, "configurable", false, new_debits)?
            .as_ref()
            .map(truthy);
        let value = self.proxy_descriptor_field(object, "value", true, new_debits)?;
        let writable = self
            .proxy_descriptor_field(object, "writable", false, new_debits)?
            .as_ref()
            .map(truthy);
        let getter = self.proxy_descriptor_accessor(object, "get", new_debits)?;
        let setter = self.proxy_descriptor_accessor(object, "set", new_debits)?;
        let desc = ProxyDescriptor {
            enumerable,
            configurable,
            value,
            writable,
            getter,
            setter,
        };
        if desc.is_accessor() && desc.is_data() {
            return Err(Stop::TYPE_ERROR);
        }
        Ok(desc)
    }

    fn proxy_descriptor_field(
        &mut self,
        object: &Value,
        name: &str,
        retained: bool,
        new_debits: bool,
    ) -> VmResult<Option<Value>> {
        let key = PropertyKey::from(name);
        self.charge(1)?;
        if !self.guest_has_property(object, &key, new_debits)? {
            return Ok(None);
        }
        if new_debits {
            self.charge(1)?;
        }
        let read = if retained {
            GetRead::ProxyMethod
        } else {
            GetRead::Binding
        };
        let value = self.get_from_property_chain(object, object, &key, new_debits, read)?;
        if retained {
            self.retain_proxy_value(&value)?;
        }
        Ok(Some(value))
    }

    fn proxy_descriptor_accessor(
        &mut self,
        object: &Value,
        name: &str,
        new_debits: bool,
    ) -> VmResult<Option<Value>> {
        let value = self.proxy_descriptor_field(object, name, true, new_debits)?;
        if let Some(value) = &value {
            if !matches!(value, Value::Undefined) && !self.is_callable(value)? {
                return Err(Stop::TYPE_ERROR);
            }
        }
        Ok(value)
    }

    pub(super) fn proxy_compatible_descriptor(
        &mut self,
        extensible: bool,
        proposed: &ProxyDescriptor,
        current: Option<&OwnProperty>,
    ) -> VmResult<bool> {
        let Some(current) = current else {
            return Ok(extensible);
        };
        if current.configurable() {
            return Ok(true);
        }
        if proposed.configurable == Some(true)
            || proposed
                .enumerable
                .is_some_and(|value| value != current.enumerable())
        {
            return Ok(false);
        }
        if let OwnProperty::Accessor { get, set, .. } = current {
            if proposed.is_data() {
                return Ok(false);
            }
            for (proposed, current) in [(&proposed.getter, get), (&proposed.setter, set)] {
                if let Some(proposed) = proposed {
                    if !self
                        .proxy_same_value(proposed, current.as_ref().unwrap_or(&Value::Undefined))?
                    {
                        return Ok(false);
                    }
                }
            }
        } else if proposed.is_accessor() {
            return Ok(false);
        } else if !current.writable() {
            if proposed.writable == Some(true) {
                return Ok(false);
            }
            if let (Some(proposed), OwnProperty::DataDescriptor { value, .. }) =
                (&proposed.value, current)
            {
                return self.proxy_same_value(proposed, value);
            }
        }
        Ok(true)
    }
}

impl ProxyDescriptor {
    fn completion_value_width(&self) -> usize {
        if self.is_accessor() {
            usize::from(self.getter.is_none()) + usize::from(self.setter.is_none())
        } else {
            usize::from(self.value.is_none())
        }
    }
}
