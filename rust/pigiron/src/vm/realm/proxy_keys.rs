//! Ordered [[OwnPropertyKeys]] and Proxy key-list invariants.
use std::collections::BTreeMap;

use super::*;
use crate::{heap::encode_value, vm::native::integer_or_infinity};

const MAX_KEYS: usize = 65_537;
const MAX_UNITS: usize = 1_048_576;
const MAX_LENGTH: f64 = 9_007_199_254_740_991.0;
pub(super) const ENTRY_BYTES: usize = 32;
const PREFIX_BYTES: usize = 32;
const STRING_ROOT: usize = 0;
const SYMBOL_ROOT: usize = 1;

struct KeyEntry {
    key: PropertyKey,
    fixed: bool,
}

#[derive(Default)]
struct KeyList {
    entries: Vec<KeyEntry>,
    units: usize,
}

impl KeyList {
    fn check_length(length: usize) -> VmResult<()> {
        if length > MAX_KEYS {
            return Err(Stop::Resource("proxy-own-keys-entries"));
        }
        Ok(())
    }

    fn push<G: StoreGroup>(
        &mut self,
        vm: &mut Vm<'_, G>,
        key: PropertyKey,
        trap: bool,
    ) -> VmResult<()> {
        Self::check_length(self.entries.len() + 1)?;
        let units = match &key {
            PropertyKey::String(units) => units.len(),
            _ => 0,
        };
        let total_units = self.units + units;
        if total_units > MAX_UNITS {
            return Err(Stop::Resource("proxy-own-keys-units"));
        }
        vm.reserve_proxy_scratch(Self::entry_width(&key))?;
        if trap {
            vm.charge(1)?;
        }
        self.entries.push(KeyEntry { key, fixed: false });
        self.units = total_units;
        Ok(())
    }

    fn entry_width(key: &PropertyKey) -> usize {
        ENTRY_BYTES
            + match key {
                PropertyKey::String(units) => 2 * units.len(),
                _ => key.encoded_width(),
            }
    }

    fn retained_width(&self) -> usize {
        self.entries
            .iter()
            .map(|entry| Self::entry_width(&entry.key))
            .sum()
    }
}

struct KeyMembership {
    edges: BTreeMap<(usize, u8), usize>,
    available: Vec<bool>,
    remaining: usize,
}

impl KeyMembership {
    fn new<G: StoreGroup>(vm: &mut Vm<'_, G>) -> VmResult<Self> {
        vm.reserve_proxy_scratch(2 * PREFIX_BYTES)?;
        Ok(Self {
            edges: BTreeMap::new(),
            available: vec![false, false],
            remaining: 0,
        })
    }

    fn root(key: &PropertyKey) -> usize {
        if matches!(key, PropertyKey::String(_)) {
            STRING_ROOT
        } else {
            SYMBOL_ROOT
        }
    }

    fn insert<G: StoreGroup>(&mut self, vm: &mut Vm<'_, G>, key: &PropertyKey) -> VmResult<()> {
        vm.charge(1)?;
        let mut node = Self::root(key);
        visit_key_bytes(key, |byte| {
            vm.charge(1)?;
            let next = match self.edges.get(&(node, byte)) {
                Some(&next) => next,
                None => {
                    vm.reserve_proxy_scratch(PREFIX_BYTES)?;
                    let next = self.available.len();
                    self.edges.insert((node, byte), next);
                    self.available.push(false);
                    next
                }
            };
            node = next;
            Ok(())
        })?;
        if self.available[node] {
            return Err(Stop::TYPE_ERROR);
        }
        self.available[node] = true;
        self.remaining += 1;
        Ok(())
    }

    fn consume<G: StoreGroup>(&mut self, vm: &mut Vm<'_, G>, key: &PropertyKey) -> VmResult<bool> {
        vm.charge(1)?;
        let mut node = Some(Self::root(key));
        visit_key_bytes(key, |byte| {
            vm.charge(1)?;
            node = node.and_then(|node| self.edges.get(&(node, byte)).copied());
            Ok(())
        })?;
        let Some(node) = node else {
            return Ok(false);
        };
        if !self.available[node] {
            return Ok(false);
        }
        self.available[node] = false;
        self.remaining -= 1;
        Ok(true)
    }
}

fn visit_key_bytes(key: &PropertyKey, mut visit: impl FnMut(u8) -> VmResult<()>) -> VmResult<()> {
    match key {
        PropertyKey::String(units) => {
            for &unit in units {
                for byte in unit.to_be_bytes() {
                    visit(byte)?;
                }
            }
        }
        _ => {
            for byte in encode_value(&key.to_value()) {
                visit(byte)?;
            }
        }
    }
    Ok(())
}

impl<G: StoreGroup> Vm<'_, G> {
    pub(in crate::vm) fn is_guest_proxy(&mut self, value: &Value) -> VmResult<bool> {
        if !self.profile.has_proxy() {
            return Ok(false);
        }
        let Value::Object(id) = value else {
            return Ok(false);
        };
        Ok(self.heap.proxy_brand(*id)? == Some(ObjectKind::Proxy))
    }

    /// Keep the ordered key list in the shared scratch account while its
    /// consumer performs possibly reentrant guest operations.
    pub(in crate::vm) fn with_guest_own_keys<T>(
        &mut self,
        target: &Value,
        operation: impl FnOnce(&mut Self, Vec<PropertyKey>) -> VmResult<T>,
    ) -> VmResult<T> {
        self.with_proxy_scratch_scope(|vm| {
            let (keys, _) = vm.retain_guest_own_keys(target)?;
            operation(vm, keys)
        })
    }

    /// Capture once and leave the whole snapshot charged until its owner releases it.
    pub(super) fn retain_guest_own_keys(
        &mut self,
        target: &Value,
    ) -> VmResult<(Vec<PropertyKey>, usize)> {
        let keys = self.with_proxy_scratch_scope(|vm| vm.guest_own_key_list(target))?;
        let width = keys.retained_width();
        self.reserve_proxy_scratch(width)?;
        Ok((
            keys.entries.into_iter().map(|entry| entry.key).collect(),
            width,
        ))
    }

    pub(super) fn reflect_guest_own_keys(&mut self, target: &Value) -> VmResult<Value> {
        self.with_proxy_reflect_scratch(|vm| {
            if !is_object(target) {
                return Err(Stop::TYPE_ERROR);
            }
            if vm.is_guest_proxy(target)? {
                vm.with_guest_own_keys(target, |vm, keys| vm.key_array(keys, true))
            } else {
                vm.binding_keys(target, false)
            }
        })
    }

    fn guest_own_key_list(&mut self, target: &Value) -> VmResult<KeyList> {
        if let Value::Object(id) = target {
            if self.is_guest_proxy(target)? {
                return self.proxy_own_keys(*id);
            }
        }
        let keys = match self.proxy_target_key_snapshot(target, MAX_KEYS, MAX_UNITS, ENTRY_BYTES) {
            Err(Stop::Resource("own-properties" | "own-key-result-count")) => {
                return Err(Stop::Resource("proxy-own-keys-entries"));
            }
            Err(Stop::Resource("own-key-result-code-units")) => {
                return Err(Stop::Resource("proxy-own-keys-units"));
            }
            result => result?,
        };
        let mut result = KeyList::default();
        for key in keys {
            result.push(self, key, false)?;
        }
        Ok(result)
    }

    fn proxy_own_keys(&mut self, id: ObjectId) -> VmResult<KeyList> {
        self.with_proxy_activation(id, |vm, target, handler| {
            let trap = vm.proxy_get_method(&handler, "ownKeys")?;
            vm.charge(1)?;
            let Some(trap) = trap else {
                return vm.guest_own_key_list(&target);
            };
            let list = vm.call(&handler, &trap, std::slice::from_ref(&target))?;
            let returned = vm.with_proxy_scratch_scope(|vm| {
                vm.check_reflect_object(&list)?;
                vm.retain_proxy_value(&list)?;
                let count = vm.with_proxy_scratch_scope(|vm| {
                    let length = vm.get_reflect_list_property(&list, key_units("length"))?;
                    vm.retain_proxy_value(&length)?;
                    let length = integer_or_infinity(vm.number(&length)?).clamp(0.0, MAX_LENGTH);
                    if length > MAX_KEYS as f64 {
                        return Err(Stop::Resource("proxy-own-keys-entries"));
                    }
                    Ok(length as usize)
                })?;
                let mut returned = KeyList::default();
                for index in 0..count {
                    vm.charge(1)?;
                    let key = vm.get_from_property_chain(
                        &list,
                        &list,
                        &PropertyKey::from(index.to_string().as_str()),
                        false,
                        GetRead::OwnKeyElement(MAX_UNITS - returned.units),
                    )?;
                    let key = match key {
                        Value::String(units) => PropertyKey::String(units),
                        Value::Symbol(symbol) => PropertyKey::Symbol(symbol),
                        Value::DynamicSymbol(symbol) => PropertyKey::DynamicSymbol(symbol),
                        _ => return Err(Stop::TYPE_ERROR),
                    };
                    vm.validate_dynamic_key(&key)?;
                    returned.push(vm, key, true)?;
                }

                Ok(returned)
            })?;
            vm.reserve_proxy_scratch(returned.retained_width())?;

            let mut membership = KeyMembership::new(vm)?;
            for entry in &returned.entries {
                membership.insert(vm, &entry.key)?;
            }
            vm.charge(1)?;
            let extensible = vm.guest_extensibility(&target, ExtensibilityOp::IsExtensible)?;
            vm.charge(1)?;
            let mut target_keys =
                vm.with_proxy_scratch_scope(|vm| vm.guest_own_key_list(&target))?;
            vm.reserve_proxy_scratch(target_keys.retained_width())?;

            for entry in &mut target_keys.entries {
                vm.charge(1)?;
                let descriptor = vm.proxy_observed_own_property(&target, &entry.key, true)?;
                entry.fixed = descriptor.is_some_and(|descriptor| !descriptor.configurable());
            }
            for entry in target_keys.entries.iter().filter(|entry| entry.fixed) {
                if !membership.consume(vm, &entry.key)? {
                    return Err(Stop::TYPE_ERROR);
                }
            }
            if !extensible {
                for entry in target_keys.entries.iter().filter(|entry| !entry.fixed) {
                    if !membership.consume(vm, &entry.key)? {
                        return Err(Stop::TYPE_ERROR);
                    }
                }
                if membership.remaining != 0 {
                    return Err(Stop::TYPE_ERROR);
                }
            }
            Ok(returned)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vm::reflect_call::tests::scratch_with_profile;

    #[test]
    fn own_key_units_win_when_a_stored_element_also_exceeds_scratch() {
        scratch_with_profile(
            ScriptProfile::Proxy62,
            r#"
            function observe() {
                let key = 'x';
                for (let i = 0; i < 16; i++) key += key;
                return Reflect.ownKeys(new Proxy({}, {ownKeys() {
                    return [key,key,key,key,key,key,key,key,key,key,key,key,key,key,key,key,key];
                }}));
            }
            "#,
            |vm| {
                let observe = vm
                    .get_binding_property(
                        &Value::Object(vm.frame.global),
                        &PropertyKey::from("observe"),
                        true,
                    )
                    .unwrap();
                // Enough to retain the first 16 full keys and enter the
                // final read, but insufficient for its String data.
                let remaining = 2_100_000;
                vm.reserve_proxy_scratch(vm.remaining_proxy_scratch() - remaining)
                    .unwrap();
                assert!(matches!(
                    vm.call(&Value::Undefined, &observe, &[]),
                    Err(Stop::Resource("proxy-own-keys-units"))
                ));
                assert_eq!(vm.remaining_proxy_scratch(), remaining);
            },
        );
    }

    #[test]
    fn a_stored_key_needs_room_for_its_entry_before_copy_debit() {
        scratch_with_profile(ScriptProfile::Proxy62, "", |vm| {
            let id = vm.heap.allocate(ObjectKind::Ordinary).unwrap();
            let list = Value::Object(id);
            let index = PropertyKey::from("0");
            vm.heap
                .set_property(id, &key_units("0"), &Value::from("a"))
                .unwrap();
            // The String value fits by itself, but its key-list entry does not.
            vm.reserve_proxy_scratch(vm.remaining_proxy_scratch() - 3)
                .unwrap();
            let before = vm.fuel.consumed;
            assert!(matches!(
                vm.get_from_property_chain(&list, &list, &index, false, GetRead::OwnKeyElement(1)),
                Err(Stop::Resource("proxy-scratch-bytes"))
            ));
            assert_eq!(vm.fuel.consumed, before);
        });
    }
}
