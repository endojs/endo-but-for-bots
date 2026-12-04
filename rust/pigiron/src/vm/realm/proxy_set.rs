//! Successor [[Set]] dispatch, including OrdinarySetWithOwnDescriptor.
use super::*;
use crate::vm::native::argument;
use proxy_descriptor::ProxyDescriptor;

enum SetStep {
    Complete(bool),
    WriteReceiver,
}

impl<G: StoreGroup> Vm<'_, G> {
    pub(super) fn guest_set(
        &mut self,
        base: &Value,
        receiver: &Value,
        key: &PropertyKey,
        value: &Value,
        meter_edges: bool,
    ) -> VmResult<bool> {
        self.validate_dynamic_key(key)?;
        if matches!(base, Value::Null | Value::Undefined) {
            return Err(Stop::TYPE_ERROR);
        }
        let step = self.walk_property_chain(base, key, meter_edges, |vm, target, key| {
            vm.set_at_target(target, receiver, key, value, meter_edges)
        })?;
        match step {
            Some(SetStep::Complete(accepted)) => Ok(accepted),
            Some(SetStep::WriteReceiver) | None => self.guest_set_on_receiver(receiver, key, value),
        }
    }

    fn set_at_target(
        &mut self,
        target: &Value,
        receiver: &Value,
        key: &PropertyKey,
        value: &Value,
        meter_edges: bool,
    ) -> VmResult<Option<SetStep>> {
        if let Value::Object(id) = target {
            if self.heap.proxy_brand(*id)? == Some(ObjectKind::Proxy) {
                return self
                    .proxy_set(*id, receiver, key, value, meter_edges)
                    .map(SetStep::Complete)
                    .map(Some);
            }
            if let PropertyKey::String(units) = key {
                if let Some(index) = index_key_for_profile(units, self.profile) {
                    if self.checked_kind(*id)? == ObjectKind::Uint8Array {
                        if target == receiver {
                            self.set_uint8_element(*id, index, value)?;
                            return Ok(Some(SetStep::Complete(true)));
                        }
                        let length = self.heap.uint8_length(*id)?;
                        return Ok(Some(if index.is_some_and(|index| index < length) {
                            SetStep::WriteReceiver
                        } else {
                            SetStep::Complete(true)
                        }));
                    }
                }
            }
        }
        Ok(match self.binding_own_property_validated(target, key)? {
            Some(OwnProperty::Accessor { set: Some(set), .. }) => {
                if !self.is_callable(&set)? {
                    return Err(invalid_code("accessor setter is not callable"));
                }
                self.call(receiver, &set, std::slice::from_ref(value))?;
                Some(SetStep::Complete(true))
            }
            Some(own) if !own.writable() => Some(SetStep::Complete(false)),
            Some(_) => Some(SetStep::WriteReceiver),
            None => None,
        })
    }

    fn guest_set_on_receiver(
        &mut self,
        receiver: &Value,
        key: &PropertyKey,
        value: &Value,
    ) -> VmResult<bool> {
        let id = match receiver {
            Value::Object(id) if self.heap.proxy_brand(*id)? != Some(ObjectKind::Proxy) => *id,
            Value::Object(_) | Value::Native(_) => {
                return self.guest_define_receiver_value(receiver, key, value);
            }
            _ => return Ok(false),
        };
        if let PropertyKey::String(units) = key {
            if let Some(index) = index_key_for_profile(units, self.profile) {
                if self.checked_kind(id)? == ObjectKind::Uint8Array {
                    return self.try_define_uint8_index(
                        id,
                        index,
                        indexed::IndexedDescriptor {
                            value: Some(value),
                            ..Default::default()
                        },
                        Self::number,
                        |_| Ok(()),
                    );
                }
            }
        }
        let own = self.binding_own_property_validated(receiver, key)?;
        if own.as_ref().is_some_and(|property| !property.writable()) {
            return Ok(false);
        }
        self.write_receiver_data(id, key, value, own.as_ref())
    }

    fn guest_define_receiver_value(
        &mut self,
        receiver: &Value,
        key: &PropertyKey,
        value: &Value,
    ) -> VmResult<bool> {
        self.with_proxy_scratch_scope(|vm| {
            let own = vm.proxy_observed_own_property(receiver, key, true)?;
            let create = match own {
                Some(property) if !property.writable() => return Ok(false),
                Some(_) => None,
                None => Some(true),
            };
            vm.retain_proxy_value(value)?;
            vm.guest_define_own_property(
                receiver,
                key,
                ProxyDescriptor {
                    value: Some(value.clone()),
                    writable: create,
                    enumerable: create,
                    configurable: create,
                    ..Default::default()
                },
            )
        })
    }

    fn proxy_set(
        &mut self,
        id: ObjectId,
        receiver: &Value,
        key: &PropertyKey,
        value: &Value,
        meter_edges: bool,
    ) -> VmResult<bool> {
        self.with_proxy_activation(id, |vm, target, handler| {
            vm.retain_proxy_value(receiver)?;
            vm.retain_proxy_value(value)?;
            vm.reserve_proxy_scratch(key.encoded_width())?;
            let trap = vm.proxy_get_method(&handler, "set")?;
            vm.charge(1)?;
            let Some(trap) = trap else {
                return vm.guest_set(&target, receiver, key, value, meter_edges);
            };
            let args = [target, key.to_value(), value.clone(), receiver.clone()];
            if !truthy(&vm.call(&handler, &trap, &args)?) {
                return Ok(false);
            }
            vm.charge(1)?;
            if let Some(own) = vm.proxy_observed_own_property(&args[0], key, true)? {
                if !own.configurable() {
                    match own {
                        OwnProperty::Accessor { set: None, .. } => return Err(Stop::TYPE_ERROR),
                        OwnProperty::DataDescriptor {
                            value: current,
                            writable: false,
                            ..
                        } if !vm.proxy_same_value(&current, value)? => {
                            return Err(Stop::TYPE_ERROR);
                        }
                        _ => {}
                    }
                }
            }
            Ok(true)
        })
    }

    pub(in crate::vm) fn reflect_set(&mut self, args: &[Value]) -> VmResult<Value> {
        self.with_proxy_reflect_scratch(|vm| {
            let target = argument(args, 0);
            vm.check_reflect_object(target)?;
            let key = vm.binding_property_key(argument(args, 1))?;
            vm.reserve_proxy_scratch(key.encoded_width())?;
            let value = argument(args, 2);
            let receiver = args.get(3).unwrap_or(target);
            vm.guest_set(target, receiver, &key, value, true)
                .map(Value::Bool)
        })
    }
}
