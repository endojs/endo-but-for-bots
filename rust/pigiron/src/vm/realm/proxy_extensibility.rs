//! Guest extensibility operations for ordinary and Proxy targets.
use super::*;

#[derive(Clone, Copy)]
pub(super) enum ExtensibilityOp {
    IsExtensible,
    PreventExtensions,
}

impl<G: StoreGroup> Vm<'_, G> {
    pub(super) fn guest_extensibility(
        &mut self,
        target: &Value,
        op: ExtensibilityOp,
    ) -> VmResult<bool> {
        use ExtensibilityOp::*;
        match target {
            Value::Object(id) => {
                if self.profile.has_proxy()
                    && self.heap.proxy_brand(*id)? == Some(ObjectKind::Proxy)
                {
                    self.with_proxy_activation(*id, |vm, target, handler| {
                        let name = match op {
                            IsExtensible => "isExtensible",
                            PreventExtensions => "preventExtensions",
                        };
                        let trap = vm.proxy_get_method(&handler, name)?;
                        vm.charge(1)?;
                        let Some(trap) = trap else {
                            return vm.guest_extensibility(&target, op);
                        };
                        let reported =
                            truthy(&vm.call(&handler, &trap, std::slice::from_ref(&target))?);
                        if matches!(op, PreventExtensions) && !reported {
                            return Ok(false);
                        }
                        vm.charge(1)?;
                        let actual = vm.guest_extensibility(&target, IsExtensible)?;
                        let valid = match op {
                            IsExtensible => reported == actual,
                            PreventExtensions => !actual,
                        };
                        if valid {
                            Ok(reported)
                        } else {
                            Err(Stop::TYPE_ERROR)
                        }
                    })
                } else {
                    match op {
                        IsExtensible => Ok(self.heap.is_extensible(*id)?),
                        PreventExtensions => {
                            self.heap.prevent_extensions(*id)?;
                            Ok(true)
                        }
                    }
                }
            }
            Value::Native(native) => match op {
                IsExtensible => match manifest_identity(*native) {
                    Some(id) => Ok(self.manifest_descriptor(id)?.extensible),
                    None => Ok(false),
                },
                PreventExtensions => Ok(true),
            },
            _ => Err(Stop::TYPE_ERROR),
        }
    }
}
