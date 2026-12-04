//! HasProperty dispatch, including Proxy targets and prototypes.
use super::*;

impl<G: StoreGroup> Vm<'_, G> {
    pub(in crate::vm) fn guest_has_property(
        &mut self,
        target: &Value,
        key: &PropertyKey,
        meter_edges: bool,
    ) -> VmResult<bool> {
        let result = self.walk_property_chain(target, key, meter_edges, |vm, current, key| {
            if let Value::Object(id) = current {
                if vm.heap.proxy_brand(*id)? == Some(ObjectKind::Proxy) {
                    return vm.proxy_has(*id, key, meter_edges).map(Some);
                }
                if let Some(symbol) = key.symbol_key() {
                    return Ok(vm.heap.probe_symbol_attributes(*id, symbol)?.map(|_| true));
                }
                if let PropertyKey::String(units) = key {
                    let profile = vm.profile;
                    let (property, terminal) =
                        vm.heap.probe_own_string(current, units, |name| {
                            index_key_for_profile(name, profile)
                        })?;
                    if terminal || property.is_some() {
                        return Ok(Some(property.is_some()));
                    }
                    return Ok(None);
                }
            }
            Ok(vm
                .binding_own_property_validated(current, key)?
                .map(|_| true))
        })?;
        Ok(result.unwrap_or(false))
    }

    fn proxy_has(&mut self, id: ObjectId, key: &PropertyKey, meter_edges: bool) -> VmResult<bool> {
        self.with_proxy_activation(id, |vm, target, handler| {
            vm.reserve_proxy_scratch(key.encoded_width())?;
            let trap = vm.proxy_get_method(&handler, "has")?;
            vm.charge(1)?;
            let Some(trap) = trap else {
                return vm.guest_has_property(&target, key, meter_edges);
            };
            let args = [target, key.to_value()];
            if truthy(&vm.call(&handler, &trap, &args)?) {
                return Ok(true);
            }
            vm.charge(1)?;
            if let Some(descriptor) = vm.proxy_observed_own_property(&args[0], key, true)? {
                if !descriptor.configurable() {
                    return Err(Stop::TYPE_ERROR);
                }
                vm.charge(1)?;
                if !vm.guest_extensibility(&args[0], ExtensibilityOp::IsExtensible)? {
                    return Err(Stop::TYPE_ERROR);
                }
            }
            Ok(false)
        })
    }
}
