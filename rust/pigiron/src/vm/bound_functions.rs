//! Capture and dispatch persistent bound functions.

use crate::{
    heap::{
        bound_function::{
            bound_capture_key, bound_capture_key_width, bound_value_width, MAX_BOUND_ARGUMENTS,
            MAX_BOUND_ARGUMENT_BYTES,
        },
        promise::MAX_VALUE_BYTES,
        ObjectId, ObjectKind, Value, MAX_STRING_UNITS,
    },
    store::StoreGroup,
};

use super::{
    invalid_code, native::argument, realm::PropertyKey, Stop, Vm, VmResult, MAX_CALL_DEPTH,
};

impl<G: StoreGroup> Vm<'_, G> {
    pub(super) fn bind_function(&mut self, target: &Value, args: &[Value]) -> VmResult<Value> {
        if !self.is_callable(target)? {
            return Err(Stop::TYPE_ERROR);
        }
        let receiver = argument(args, 0);
        let captures = args.get(1..).unwrap_or_default();
        if captures.len() > MAX_BOUND_ARGUMENTS as usize {
            return Err(Stop::Resource("bound-arguments"));
        }
        let mut bytes: usize = 0;
        for value in [target, receiver].into_iter().chain(captures) {
            if matches!(value, Value::String(units) if units.len() > MAX_STRING_UNITS) {
                return Err(Stop::Resource("string-code-units"));
            }
        }
        for value in captures {
            bytes = bytes
                .checked_add(bound_value_width(value))
                .filter(|bytes| *bytes <= MAX_BOUND_ARGUMENT_BYTES as usize)
                .ok_or(Stop::Resource("bound-argument-bytes"))?;
        }

        self.charge(1)?;
        let prototype = self.binding_prototype(target)?;
        let constructible = self.is_constructor(target)?;
        self.charge(1)?;
        let length_key = PropertyKey::from("length");
        let length_property = match target {
            Value::Object(id)
                if self.profile.has_proxy()
                    && self.heap.proxy_brand(*id)? == Some(ObjectKind::Proxy) =>
            {
                self.proxy_observed_own_property(target, &length_key, true)?
            }
            _ => self.binding_own_property(target, &length_key)?,
        };
        let length = if length_property.is_some() {
            self.charge(1)?;
            bound_length(
                self.get_binding_property(target, &length_key, true)?,
                captures.len(),
            )
        } else {
            0.0
        };
        self.charge(1)?;
        let name = self.get_binding_property(target, &PropertyKey::from("name"), true)?;
        let suffix = match &name {
            Value::String(units) => units.as_slice(),
            _ => &[],
        };
        let prefix = "bound ";
        let name_length = prefix.len() + suffix.len();
        if name_length > MAX_STRING_UNITS {
            return Err(Stop::Resource("string-code-units"));
        }
        self.charge_units(name_length)?;
        let mut name = Vec::with_capacity(name_length);
        name.extend(prefix.encode_utf16());
        name.extend_from_slice(suffix);

        // Allocation, prototype, length, name and argument header.
        for _ in 0..5 {
            self.charge(1)?;
        }
        for (index, value) in [target, receiver].into_iter().chain(captures).enumerate() {
            self.charge(1)?;
            self.charge_bound_string(value)?;
            if let Value::BigInt(payload) = value {
                let width = 1 + payload.len();
                self.charge((bound_capture_key_width(index >= 2) + 3 * width) as u64)?;
            }
        }
        Ok(Value::Object(self.heap.allocate_bound_function(
            constructible,
            &prototype,
            length,
            &name,
            target,
            receiver,
            captures,
        )?))
    }

    fn charge_bound_string(&mut self, value: &Value) -> VmResult<()> {
        if let Value::String(units) = value {
            self.charge_units(units.len())?;
        }
        Ok(())
    }

    pub(super) fn read_bound_target(
        &mut self,
        id: ObjectId,
        constructible: bool,
    ) -> VmResult<Value> {
        self.charge(1)?;
        let target = self.heap.bound_target(id)?;
        if self.is_constructor(&target)? != constructible {
            return Err(invalid_code("bound target constructibility mismatch"));
        }
        Ok(target)
    }

    pub(super) fn with_bound_target<T>(
        &mut self,
        id: ObjectId,
        constructible: bool,
        use_target: impl FnOnce(&mut Self, &Value) -> VmResult<T>,
    ) -> VmResult<T> {
        self.with_call_depth(|vm| {
            let target = vm.read_bound_target(id, constructible)?;
            use_target(vm, &target)
        })
    }

    pub(super) fn dispatch_bound(
        &mut self,
        id: ObjectId,
        constructible: bool,
        args: &[Value],
        new_target: Option<&Value>,
    ) -> VmResult<Value> {
        let depth = self.call_depth;
        let result = self.forward_bound(id, constructible, args, new_target.cloned());
        self.call_depth = depth;
        result
    }

    fn read_bigint_bound_capture(
        &mut self,
        id: ObjectId,
        index: Option<u32>,
    ) -> VmResult<(Value, usize)> {
        let key = bound_capture_key(id, index);
        let record = self
            .read_bigint_value_point(&key, MAX_VALUE_BYTES, 0)?
            .ok_or_else(|| invalid_code("missing bound function capture"))?;
        let (value, width, _) = self.heap.decode_bound_value(&record)?;
        self.meter_retained_value(&value)?;
        Ok((value, width))
    }

    fn forward_bound(
        &mut self,
        mut id: ObjectId,
        mut constructible: bool,
        args: &[Value],
        mut new_target: Option<Value>,
    ) -> VmResult<Value> {
        let mut layers = Vec::new();
        let mut total_count = args.len();
        let mut total_bytes: u32 = 0;
        let (target, receiver) = loop {
            if new_target.is_some() && !constructible {
                return Err(Stop::TYPE_ERROR);
            }
            if self.call_depth == MAX_CALL_DEPTH {
                return Err(Stop::Resource("call-depth"));
            }
            self.call_depth += 1;
            let target = self.read_bound_target(id, constructible)?;
            self.charge(1)?;
            let header = self.heap.bound_arguments(id)?;
            total_count = total_count
                .checked_add(header.count as usize)
                .filter(|count| *count <= MAX_BOUND_ARGUMENTS as usize)
                .ok_or(Stop::Resource("bound-arguments"))?;
            total_bytes = total_bytes
                .checked_add(header.bytes)
                .filter(|bytes| *bytes <= MAX_BOUND_ARGUMENT_BYTES)
                .ok_or(Stop::Resource("bound-argument-bytes"))?;
            if header.count != 0 {
                let mut values = Vec::with_capacity(header.count as usize);
                let mut remaining = header.bytes as usize;
                for index in 0..header.count {
                    self.charge(1)?;
                    let (value, width) = if self.profile.supports_bigint_primitive() {
                        self.read_bigint_bound_capture(id, Some(index))?
                    } else {
                        self.heap.bound_argument(id, index)?
                    };
                    remaining = remaining
                        .checked_sub(width)
                        .ok_or_else(|| invalid_code("bound argument byte count exceeded"))?;
                    self.charge_bound_string(&value)?;
                    values.push(value);
                }
                if remaining != 0 {
                    return Err(invalid_code("bound argument byte count mismatch"));
                }
                layers.push(values);
            }

            if new_target.as_ref() == Some(&Value::Object(id)) {
                new_target = Some(target.clone());
            }
            if let Value::Object(target_id) = target {
                if let Some(target_constructible) = self.heap.bound_constructible(target_id)? {
                    id = target_id;
                    constructible = target_constructible;
                    continue;
                }
            }
            let receiver = if new_target.is_none() {
                self.charge(1)?;
                let receiver = if self.profile.supports_bigint_primitive() {
                    self.read_bigint_bound_capture(id, None)?.0
                } else {
                    self.heap.bound_receiver(id)?
                };
                self.charge_bound_string(&receiver)?;
                receiver
            } else {
                Value::Undefined
            };
            break (target, receiver);
        };

        let mut combined = Vec::new();
        let args = if layers.is_empty() {
            args
        } else {
            self.charge(total_count as u64)?;
            combined.reserve_exact(total_count);
            for layer in layers.into_iter().rev() {
                combined.extend(layer);
            }
            combined.extend_from_slice(args);
            &combined
        };
        if let Some(new_target) = new_target {
            self.construct_with_checked_new_target(&target, &new_target, args)
        } else {
            self.call(&receiver, &target, args)
        }
    }
}

fn bound_length(value: Value, count: usize) -> f64 {
    let Value::Number(length) = value else {
        return 0.0;
    };
    if length.is_nan() || length <= 0.0 {
        return 0.0;
    }
    // At and above 2^70, subtracting at most 65,536 is no farther from
    // the original Number, including the even tie at the power of two.
    if length >= (1_u128 << 70) as f64 {
        return length;
    }
    // Convert an exact truncated integer and round only the final difference.
    (length as u128).saturating_sub(count as u128) as f64
}

#[cfg(test)]
mod tests {
    use crate::{
        program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
        store::{MemoryStore, Store},
        vm::{create_bound_functions_compartment, evaluate_delivery, DeliveryProgress},
    };

    use super::{bound_length, Value};

    #[test]
    fn rounds_bound_length_at_binary64_binade_boundaries() {
        let wide = 2_f64.powi(54);
        assert_eq!(bound_length(Value::Number(wide), 1), wide);
        assert_eq!(bound_length(Value::Number(wide), 3), wide - 4.0);
        let threshold = 2_f64.powi(70);
        let below = threshold.next_down();
        assert_eq!(bound_length(Value::Number(threshold), 65_536), threshold);
        assert_eq!(
            bound_length(Value::Number(below), 65_536),
            below.next_down()
        );
        assert_eq!(
            bound_length(Value::Number(f64::NEG_INFINITY), 0).to_bits(),
            0_f64.to_bits()
        );
    }

    #[test]
    fn creation_get_charges_include_name_and_only_own_length() {
        const SEED: &str = "
            function own() {}
            function missing() {}
            delete missing.length;
            let target = own;
            const prototype = Object.getPrototypeOf(own);
            const call = prototype.call;
            let method = prototype;
        ";
        const SELECT_BIND: &str = "method = prototype.bind;";
        const SELECT_MISSING: &str = "target = missing;";
        const INVOKE: &str = "call.call(method, target);";
        let store = MemoryStore::new();
        let mut group = store.begin(None).unwrap();
        create_bound_functions_compartment(&mut group, 1, &[]).unwrap();
        for source in [SEED, SELECT_BIND, SELECT_MISSING, INVOKE] {
            let artifact = compile_artifact_for_profile(source, ScriptProfile::BoundFunctions)
                .unwrap_or_else(|error| panic!("compile {source}: {error:?}"));
            install_for_profile(&mut group, 1, &artifact, ScriptProfile::BoundFunctions).unwrap();
        }
        evaluate_delivery(&mut group, 1, SEED, 100_000).unwrap();
        let (progress, control) = evaluate_delivery(&mut group, 1, INVOKE, 100_000).unwrap();
        let DeliveryProgress::Quiescent { fuel } = progress else {
            panic!("control did not quiesce: {progress:?}");
        };
        assert!(matches!(control, Some(Ok(Value::Undefined))));

        // Prototype, length presence, name Get and copy, and seven allocation
        // and record debits. The own length adds a single ordinary Get.
        for (selection, extra) in [(SELECT_BIND, 12), (SELECT_MISSING, 11)] {
            evaluate_delivery(&mut group, 1, selection, 100_000).unwrap();
            let (progress, result) =
                evaluate_delivery(&mut group, 1, INVOKE, fuel.consumed + extra).unwrap();
            assert!(matches!(
                progress,
                DeliveryProgress::Quiescent { fuel } if fuel.remaining == 0
            ));
            assert!(matches!(result, Some(Ok(Value::Object(_)))));
        }
    }

    #[test]
    fn terminal_dispatch_respects_the_last_available_frame() {
        const SEED: &str = "
            let allowed = () => 1;
            for (let i = 0; i < 63; i++) allowed = allowed.bind(null);
            const excessive = allowed.bind(null);

            let predicate = function () {};
            for (let i = 0; i < 31; i++) predicate = predicate.bind(null);
            const excessivePredicate = predicate.bind(null);
            void 0;
        ";
        const CONTROL: &str = "allowed() === 1 && !(0 instanceof predicate);";
        const STOPS: [&str; 2] = ["excessive();", "0 instanceof excessivePredicate;"];
        let store = MemoryStore::new();
        let mut group = store.begin(None).unwrap();
        create_bound_functions_compartment(&mut group, 1, &[]).unwrap();
        for source in [SEED, CONTROL].into_iter().chain(STOPS) {
            let artifact = compile_artifact_for_profile(source, ScriptProfile::BoundFunctions)
                .unwrap_or_else(|error| panic!("compile {source}: {error:?}"));
            install_for_profile(&mut group, 1, &artifact, ScriptProfile::BoundFunctions).unwrap();
        }
        let (_, seed) = evaluate_delivery(&mut group, 1, SEED, 100_000).unwrap();
        assert!(matches!(seed, Some(Ok(Value::Undefined))));
        for source in STOPS {
            let (progress, _) = evaluate_delivery(&mut group, 1, source, 100_000).unwrap();
            assert!(
                matches!(
                    progress,
                    DeliveryProgress::ResourceExhausted {
                        resource: "call-depth",
                        ..
                    }
                ),
                "{source}: {progress:?}"
            );
            let (_, control) = evaluate_delivery(&mut group, 1, CONTROL, 100_000).unwrap();
            assert!(matches!(control, Some(Ok(Value::Bool(true)))));
        }
    }
}
