use super::*;

impl<G: StoreGroup> Vm<'_, G> {
    pub(super) fn proxy_delete(
        &mut self,
        id: ObjectId,
        key: &PropertyKey,
        json_allowance: Option<usize>,
    ) -> VmResult<bool> {
        self.with_proxy_activation(id, |vm, target, handler| {
            vm.reserve_proxy_scratch(key.encoded_width())?;
            let trap = vm.proxy_get_method(&handler, "deleteProperty")?;
            vm.charge(1)?;
            let Some(trap) = trap else {
                return match json_allowance {
                    Some(bytes) => vm.try_delete_binding_property(&target, key, bytes),
                    None => vm.guest_delete(&target, key),
                };
            };
            let args = [target, key.to_value()];
            if !truthy(&vm.call(&handler, &trap, &args)?) {
                return Ok(false);
            }
            vm.charge(1)?;
            if let Some(property) = vm.proxy_observed_own_property(&args[0], key, true)? {
                if !property.configurable() {
                    return Err(Stop::TYPE_ERROR);
                }
                vm.charge(1)?;
                if !vm.guest_extensibility(&args[0], ExtensibilityOp::IsExtensible)? {
                    return Err(Stop::TYPE_ERROR);
                }
            }
            Ok(true)
        })
    }
}
