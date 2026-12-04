//! Proxy prototype operations and the raw ordinary cycle check.
use super::*;

impl<G: StoreGroup> Vm<'_, G> {
    pub(in crate::vm) fn binding_prototype(&mut self, object: &Value) -> VmResult<Value> {
        if let Value::Object(id) = object {
            if self.profile.has_proxy() && self.heap.proxy_brand(*id)? == Some(ObjectKind::Proxy) {
                return self.with_proxy_activation(*id, |vm, target, handler| {
                    let trap = vm.proxy_get_method(&handler, "getPrototypeOf")?;
                    vm.charge(1)?;
                    let Some(trap) = trap else {
                        return vm.binding_prototype(&target);
                    };
                    let reported = vm.call(&handler, &trap, std::slice::from_ref(&target))?;
                    if !is_object(&reported) && reported != Value::Null {
                        return Err(Stop::TYPE_ERROR);
                    }
                    vm.retain_proxy_value(&reported)?;
                    vm.charge(1)?;
                    if !vm.guest_extensibility(&target, ExtensibilityOp::IsExtensible)? {
                        vm.charge(1)?;
                        if vm.binding_prototype(&target)? != reported {
                            return Err(Stop::TYPE_ERROR);
                        }
                    }
                    Ok(reported)
                });
            }
        }
        self.raw_binding_prototype(object)
    }

    pub(super) fn guest_set_prototype(&mut self, object: &Value, proto: &Value) -> VmResult<bool> {
        if let Value::Object(id) = object {
            if self.heap.proxy_brand(*id)? == Some(ObjectKind::Proxy) {
                return self.with_proxy_activation(*id, |vm, target, handler| {
                    vm.retain_proxy_value(proto)?;
                    let trap = vm.proxy_get_method(&handler, "setPrototypeOf")?;
                    vm.charge(1)?;
                    let Some(trap) = trap else {
                        return vm.guest_set_prototype(&target, proto);
                    };
                    let args = [target, proto.clone()];
                    if !truthy(&vm.call(&handler, &trap, &args)?) {
                        return Ok(false);
                    }
                    vm.charge(1)?;
                    if !vm.guest_extensibility(&args[0], ExtensibilityOp::IsExtensible)? {
                        vm.charge(1)?;
                        if vm.binding_prototype(&args[0])? != *proto {
                            return Err(Stop::TYPE_ERROR);
                        }
                    }
                    Ok(true)
                });
            }
        }
        if self.raw_binding_prototype(object)? == *proto {
            return Ok(true);
        }
        let Value::Object(id) = object else {
            return Ok(false);
        };
        if !self.heap.is_extensible(*id)? {
            return Ok(false);
        }

        // OrdinarySetPrototypeOf checks identity before inspecting the candidate's
        // internal method. At an exotic method it stops without invoking guest code.
        let mut current = proto.clone();
        let mut seen = Vec::new();
        while current != Value::Null {
            if current == *object {
                return Ok(false);
            }
            if let Value::Object(candidate) = &current {
                if self.heap.proxy_brand(*candidate)? == Some(ObjectKind::Proxy) {
                    break;
                }
            }
            current = self.next_prototype(&current, &mut seen, true)?;
        }
        self.write_binding_prototype(*id, proto)?;
        Ok(true)
    }
}
