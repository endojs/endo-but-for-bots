//! Native Proxy creation, revocation, and [[Get]].
use pigiron_proxy_slots::{ProxyKind, ProxyLinks};

use super::*;
use crate::vm::native::argument;

pub(super) enum ProxyOwnRead {
    Method,
    Invariant,
    BulkDescriptor(usize),
    ReflectList(Option<usize>),
    OwnKeyElement(usize),
}

impl<G: StoreGroup> Vm<'_, G> {
    pub(in crate::vm) fn create_guest_proxy(&mut self, args: &[Value]) -> VmResult<ObjectId> {
        let target = argument(args, 0);
        self.check_reflect_object(target)?;
        let handler = argument(args, 1);
        self.check_reflect_object(handler)?;
        let kind = if !self.is_callable(target)? {
            ProxyKind::NonCallable
        } else if self.is_constructor(target)? {
            ProxyKind::Constructor
        } else {
            ProxyKind::Callable
        };
        self.charge(1)?;
        Ok(self.heap.create_proxy(target, handler, kind)?)
    }

    pub(in crate::vm) fn create_revocable_proxy(&mut self, args: &[Value]) -> VmResult<Value> {
        let proxy = self.create_guest_proxy(args)?;
        self.charge(1)?;
        let fuel = &mut self.fuel;
        let revoke = self
            .heap
            .create_proxy_revoker(proxy, || Self::debit(fuel, 1))?;
        self.charge(1)?;
        let result = Value::Object(self.heap.allocate(ObjectKind::Ordinary)?);
        for (name, value) in [("proxy", proxy), ("revoke", revoke)] {
            self.charge(1)?;
            self.define_own_data_property(
                &result,
                &PropertyKey::from(name),
                &Value::Object(value),
            )?;
        }
        Ok(result)
    }

    pub(in crate::vm) fn call_proxy_revoker(&mut self, id: ObjectId) -> VmResult<Value> {
        self.with_call_depth(|vm| {
            vm.charge(1)?;
            vm.charge(1)?;
            let fuel = &mut vm.fuel;
            vm.heap.revoke_proxy_with(id, || Self::debit(fuel, 1))?;
            Ok(Value::Undefined)
        })
    }

    pub(in crate::vm) fn check_reflect_object(&mut self, object: &Value) -> VmResult<()> {
        self.charge(1)?;
        match object {
            Value::Object(_) => Ok(()),
            Value::Native(_) => self.check_value_reference(object),
            _ => Err(Stop::TYPE_ERROR),
        }
    }

    // Validate and capture once. A trap getter or trap invocation may revoke
    // the wrapper, while this activation still owns the original references.
    pub(in crate::vm) fn with_proxy_activation<T>(
        &mut self,
        id: ObjectId,
        operation: impl FnOnce(&mut Self, Value, Value) -> VmResult<T>,
    ) -> VmResult<T> {
        self.with_call_depth(|vm| {
            vm.with_proxy_reflect_scratch(|vm| {
                let (target, handler) = vm.proxy_live_links(id)?;
                vm.retain_proxy_value(&target)?;
                vm.retain_proxy_value(&handler)?;
                operation(vm, target, handler)
            })
        })
    }

    // IsArray and GetFunctionRealm traverse the target without selecting a
    // trap or keeping a handler capture across the next step.
    pub(in crate::vm) fn with_proxy_target<T>(
        &mut self,
        id: ObjectId,
        operation: impl FnOnce(&mut Self, &Value) -> VmResult<T>,
    ) -> VmResult<T> {
        self.with_call_depth(|vm| {
            vm.with_proxy_reflect_scratch(|vm| {
                let (target, _) = vm.proxy_live_links(id)?;
                vm.retain_proxy_value(&target)?;
                operation(vm, &target)
            })
        })
    }

    fn proxy_live_links(&mut self, id: ObjectId) -> VmResult<(Value, Value)> {
        self.charge(1)?;
        match self.heap.proxy_slots(id)?.links {
            ProxyLinks::Live { target, handler } => Ok((target, handler)),
            ProxyLinks::Revoked => Err(Stop::TYPE_ERROR),
        }
    }

    // Constructor fallback uses a shared intrinsic identity, but ECMA-262
    // requires GetFunctionRealm to fail upon crossing a revoked Proxy.
    pub(in crate::vm) fn check_constructor_fallback_realm(
        &mut self,
        new_target: &Value,
    ) -> VmResult<()> {
        if !self.profile.has_proxy() {
            return Ok(());
        }
        let Value::Object(id) = *new_target else {
            return Ok(());
        };
        if self.heap.proxy_brand(id)? == Some(ObjectKind::Proxy) {
            return self.with_proxy_target(id, Self::check_constructor_fallback_realm);
        }
        if let Some(constructible) = self.heap.bound_constructible(id)? {
            return self.with_bound_target(
                id,
                constructible,
                Self::check_constructor_fallback_realm,
            );
        }
        Ok(())
    }

    pub(in crate::vm) fn proxy_get_method(
        &mut self,
        handler: &Value,
        name: &str,
    ) -> VmResult<Option<Value>> {
        self.charge(1)?;
        let method = self.get_from_property_chain(
            handler,
            handler,
            &PropertyKey::from(name),
            true,
            GetRead::ProxyMethod,
        )?;
        if matches!(method, Value::Undefined | Value::Null) {
            return Ok(None);
        }
        if !self.is_callable(&method)? {
            return Err(Stop::TYPE_ERROR);
        }
        self.retain_proxy_value(&method)?;
        Ok(Some(method))
    }

    pub(in crate::vm) fn call_proxy(
        &mut self,
        id: ObjectId,
        receiver: &Value,
        args: &[Value],
    ) -> VmResult<Value> {
        self.with_proxy_activation(id, |vm, target, handler| {
            vm.retain_proxy_value(receiver)?;
            let trap = vm.proxy_get_method(&handler, "apply")?;
            let Some(trap) = trap else {
                vm.charge(1)?;
                return vm.call(receiver, &target, args);
            };
            let list = vm.proxy_argument_array(args)?;
            vm.charge(1)?;
            vm.call(&handler, &trap, &[target, receiver.clone(), list])
        })
    }

    pub(in crate::vm) fn construct_proxy(
        &mut self,
        id: ObjectId,
        new_target: &Value,
        args: &[Value],
    ) -> VmResult<Value> {
        self.with_proxy_activation(id, |vm, target, handler| {
            vm.retain_proxy_value(new_target)?;
            let trap = vm.proxy_get_method(&handler, "construct")?;
            let Some(trap) = trap else {
                vm.charge(1)?;
                return vm.construct_with_canonical_new_target(&target, new_target, args);
            };
            let list = vm.proxy_argument_array(args)?;
            vm.charge(1)?;
            let result = vm.call(&handler, &trap, &[target, list, new_target.clone()])?;
            if !is_object(&result) {
                return Err(Stop::TYPE_ERROR);
            }
            Ok(result)
        })
    }

    fn proxy_argument_array(&mut self, args: &[Value]) -> VmResult<Value> {
        let length = u32::try_from(args.len()).map_err(|_| Stop::Resource("array-length"))?;
        // The new guest Array is itself retained alongside its argument data.
        self.reserve_proxy_scratch(9)?;
        self.charge(1)?;
        let list = Value::Object(self.heap.allocate_array(length)?);
        for (index, value) in args.iter().enumerate() {
            self.retain_proxy_value(value)?;
            self.charge(1)?;
            let key = PropertyKey::String(key_units(&index.to_string()));
            self.define_own_data_property(&list, &key, value)?;
        }
        Ok(list)
    }

    pub(super) fn proxy_get(
        &mut self,
        id: ObjectId,
        receiver: &Value,
        key: &PropertyKey,
        meter_edges: bool,
        read: GetRead,
    ) -> VmResult<Value> {
        self.with_proxy_activation(id, |vm, target, handler| {
            vm.retain_proxy_value(receiver)?;
            vm.reserve_proxy_scratch(key.encoded_width())?;
            let trap = vm.proxy_get_method(&handler, "get")?;
            vm.charge(1)?;
            let Some(trap) = trap else {
                return vm.get_from_property_chain(&target, receiver, key, meter_edges, read);
            };
            // The arguments become the new owner of the target and property key.
            let args = [target, key.to_value(), receiver.clone()];
            let result = vm.call(&handler, &trap, &args)?;
            vm.retain_proxy_value(&result)?;
            vm.charge(1)?;
            if let Some(desc) = vm.proxy_observed_own_property(&args[0], key, true)? {
                if !desc.configurable() {
                    match desc {
                        OwnProperty::Accessor { get: None, .. } => {
                            if result != Value::Undefined {
                                return Err(Stop::TYPE_ERROR);
                            }
                        }
                        OwnProperty::DataDescriptor {
                            value,
                            writable: false,
                            ..
                        } => {
                            if !vm.proxy_same_value(&value, &result)? {
                                return Err(Stop::TYPE_ERROR);
                            }
                        }
                        _ => {}
                    }
                }
            }
            if matches!(read, GetRead::Json) {
                vm.json_retain_value(&result)?;
            }
            Ok(result)
        })
    }

    // Bound the ordinary descriptor probe before materializing stored data.
    pub(super) fn read_proxy_property(
        &mut self,
        object: &Value,
        key: &PropertyKey,
        mode: ProxyOwnRead,
    ) -> VmResult<Option<OwnProperty>> {
        if matches!(
            mode,
            ProxyOwnRead::Invariant | ProxyOwnRead::BulkDescriptor(_)
        ) && self.profile.has_proxy()
        {
            if let Value::Object(id) = object {
                if self.heap.proxy_brand(*id)? == Some(ObjectKind::Proxy) {
                    return self.proxy_get_own_property(*id, key, mode);
                }
            }
        }
        let limit = self.remaining_proxy_scratch();
        let (read, meter_strings, list_limit) = match mode {
            ProxyOwnRead::Invariant => (DescriptorValueRead::Complete(limit), false, None),
            ProxyOwnRead::BulkDescriptor(bytes) => {
                (DescriptorValueRead::Complete(limit.min(bytes)), true, None)
            }
            ProxyOwnRead::Method => (DescriptorValueRead::Get(Some(limit)), false, None),
            ProxyOwnRead::OwnKeyElement(_) => (DescriptorValueRead::OwnKeyGet, true, None),
            ProxyOwnRead::ReflectList(list_limit) => {
                (DescriptorValueRead::Get(Some(limit)), true, list_limit)
            }
        };
        self.read_bounded_property(object, key, read, meter_strings, |width, key_kind| {
            let width = if let ProxyOwnRead::OwnKeyElement(units_left) = mode {
                match key_kind {
                    Some(OwnKeyData::String(units)) => {
                        if units > units_left {
                            return Err(Stop::Resource("proxy-own-keys-units"));
                        }
                        super::proxy_keys::ENTRY_BYTES + 2 * units
                    }
                    Some(OwnKeyData::Symbol) => super::proxy_keys::ENTRY_BYTES + width,
                    None => width,
                }
            } else {
                width
            };
            if let ProxyOwnRead::BulkDescriptor(bytes) = mode {
                Self::descriptor_width_fits(width, Some(bytes))?;
            }
            if list_limit.is_some_and(|limit| width > limit) {
                Err(Stop::Resource("reflect-list-bytes"))
            } else if width > limit {
                Err(Stop::Resource("proxy-scratch-bytes"))
            } else {
                Ok(())
            }
        })
    }

    pub(in crate::vm) fn proxy_same_value(
        &mut self,
        left: &Value,
        right: &Value,
    ) -> VmResult<bool> {
        self.charge(1)?;
        for value in [left, right] {
            match value {
                Value::String(units) => self.charge_units(units.len())?,
                Value::BigInt(bytes) => {
                    self.charge((bytes.len().saturating_sub(1) as u64).div_ceil(64))?
                }
                _ => {}
            }
        }
        self.validate_equality_symbols(left, right, &mut [None; 2])?;
        Ok(match (left, right) {
            (Value::Number(left), Value::Number(right)) => {
                left.to_bits() == right.to_bits() || left.is_nan() && right.is_nan()
            }
            _ => left == right,
        })
    }

    pub(in crate::vm) fn reflect_get(&mut self, args: &[Value]) -> VmResult<Value> {
        self.with_proxy_reflect_scratch(|vm| {
            let target = argument(args, 0);
            vm.check_reflect_object(target)?;
            let key = vm.proxy_property_key(argument(args, 1))?;
            let receiver = args.get(2).unwrap_or(target);
            vm.get_binding_property_from(target, receiver, &key, true)
        })
    }
}
