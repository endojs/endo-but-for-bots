//! Shallow object integrity and native hardening of the descriptor graph.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use crate::heap::{array_index, OwnKey};

use super::*;

const MAX_OWN_KEYS: usize = 65_536;
const MAX_HARDEN_OBJECTS: usize = 65_536;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum HardenObject {
    Heap(ObjectId),
    Endowment { identity: ObjectId, tag: u32 },
}

#[derive(Default)]
struct HardenTraversal {
    visited: BTreeSet<HardenObject>,
    queued: BTreeSet<HardenObject>,
    pending: VecDeque<HardenObject>,
}

impl HardenTraversal {
    fn prepare(&self, value: &Value) -> VmResult<Option<HardenObject>> {
        let object = match value {
            Value::Object(object) => HardenObject::Heap(*object),
            Value::Native(Native::ByteOut { identity, tag }) => HardenObject::Endowment {
                identity: *identity,
                tag: *tag,
            },
            Value::Native(native) if manifest_identity(*native).is_none() => {
                return Err(invalid_code("native identity missing from manifest"));
            }
            // Primitives and manifest-certified intrinsics have no node work.
            _ => return Ok(None),
        };
        if self.visited.contains(&object) || self.queued.contains(&object) {
            return Ok(None);
        }
        if self.pending.len() == MAX_HARDEN_OBJECTS {
            return Err(Stop::Resource("harden-pending"));
        }
        Ok(Some(object))
    }

    fn enqueue(&mut self, object: Option<HardenObject>) {
        if let Some(object) = object {
            self.queued.insert(object);
            self.pending.push_back(object);
        }
    }

    fn visit_next(&mut self) -> VmResult<Option<HardenObject>> {
        let Some(&object) = self.pending.front() else {
            return Ok(None);
        };
        if self.visited.len() == MAX_HARDEN_OBJECTS {
            return Err(Stop::Resource("harden-visited"));
        }
        self.pending.pop_front();
        self.queued.remove(&object);
        self.visited.insert(object);
        Ok(Some(object))
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum IntegrityLevel {
    Sealed,
    Frozen,
}

struct FreezePlan {
    object: ObjectId,
    prototype: Option<ObjectId>,
    properties: Vec<(OwnKey, OwnProperty)>,
}

impl<G: StoreGroup> Vm<'_, G> {
    pub(super) fn set_integrity_level(
        &mut self,
        target: &Value,
        level: IntegrityLevel,
    ) -> VmResult<Value> {
        if !is_object(target) {
            return self.copy_library_value(target);
        }
        if !self.guest_extensibility(target, ExtensibilityOp::PreventExtensions)? {
            return Err(Stop::TYPE_ERROR);
        }
        self.with_guest_own_keys(target, |vm, keys| {
            for key in keys {
                vm.charge(1)?;
                let writable = if level == IntegrityLevel::Frozen {
                    let Some(property) = vm.proxy_observed_own_property(target, &key, true)? else {
                        continue;
                    };
                    (!matches!(property, OwnProperty::Accessor { .. })).then_some(false)
                } else {
                    None
                };
                let patch = proxy_descriptor::ProxyDescriptor {
                    configurable: Some(false),
                    writable,
                    ..Default::default()
                };
                if !vm.guest_define_own_property(target, &key, patch)? {
                    return Err(Stop::TYPE_ERROR);
                }
            }
            vm.copy_library_value(target)
        })
    }

    pub(super) fn test_integrity_level(
        &mut self,
        target: &Value,
        level: IntegrityLevel,
    ) -> VmResult<bool> {
        if !is_object(target) {
            return Ok(true);
        }
        if self.guest_extensibility(target, ExtensibilityOp::IsExtensible)? {
            return Ok(false);
        }
        self.with_guest_own_keys(target, |vm, keys| {
            for key in keys {
                vm.charge(1)?;
                if let Some(property) = vm.proxy_observed_own_property(target, &key, true)? {
                    if property.configurable()
                        || (level == IntegrityLevel::Frozen && property.writable())
                    {
                        return Ok(false);
                    }
                }
            }
            Ok(true)
        })
    }

    pub(super) fn binding_is_frozen(&mut self, value: &Value) -> VmResult<bool> {
        self.require_non_proxy(value)?;
        let Value::Object(object) = value else {
            return Ok(true);
        };
        if self.heap.is_extensible(*object)?
            || (self.checked_kind(*object)? == ObjectKind::Uint8Array
                && self.heap.uint8_length(*object)? != 0)
        {
            return Ok(false);
        }
        let properties = self.freeze_properties(*object)?;
        Ok(properties
            .iter()
            .all(|(_, property)| !property.writable() && !property.configurable()))
    }

    pub(super) fn binding_freeze(&mut self, value: &Value) -> VmResult<Value> {
        self.require_non_proxy(value)?;
        if let Value::Object(object) = value {
            self.heap.prevent_extensions(*object)?;
            if self.checked_kind(*object)? == ObjectKind::Uint8Array
                && self.heap.uint8_length(*object)? != 0
            {
                return Err(Stop::TYPE_ERROR);
            }
            let properties = self.freeze_properties(*object)?;
            self.apply_frozen_properties(*object, properties, true)?;
        }
        self.copy_library_value(value)
    }

    pub(super) fn binding_harden(&mut self, value: &Value) -> VmResult<Value> {
        let mut traversal = HardenTraversal::default();
        let mut plans = Vec::new();
        traversal.enqueue(traversal.prepare(value)?);
        while let Some(object) = traversal.visit_next()? {
            self.charge(2)?;
            let object = match object {
                HardenObject::Heap(object) => object,
                HardenObject::Endowment { identity, tag } => {
                    // The host callable has no own descriptors and its prototype is certified.
                    self.charge(1)?;
                    self.raw_binding_prototype(&Value::Native(Native::ByteOut { identity, tag }))?;
                    continue;
                }
            };

            if self.profile.has_proxy() && self.heap.proxy_brand(object)? == Some(ObjectKind::Proxy)
            {
                return Err(Stop::TYPE_ERROR);
            }

            let mut properties = Vec::new();
            for key in self.harden_own_keys(object)? {
                self.charge(1)?;
                let property = self.read_freeze_property(object, &key)?;
                match &property {
                    OwnProperty::Accessor { get, set, .. } => {
                        for callable in get.iter().chain(set.iter()) {
                            let target = traversal.prepare(callable)?;
                            self.charge(1)?;
                            if !self.is_callable(callable)? {
                                return Err(invalid_code("noncallable hardened accessor"));
                            }
                            traversal.enqueue(target);
                        }
                    }
                    OwnProperty::Data(value)
                    | OwnProperty::DataDescriptor { value, .. }
                    | OwnProperty::FunctionMetadata(value)
                        if is_object(value) =>
                    {
                        let target = traversal.prepare(value)?;
                        self.charge(1)?;
                        traversal.enqueue(target);
                    }
                    _ => {}
                }
                properties.push((key, property));
            }
            self.charge(1)?;
            let parent = self.raw_binding_prototype(&Value::Object(object))?;
            traversal.enqueue(traversal.prepare(&parent)?);
            let prototype = match parent {
                Value::Object(parent) => Some(parent),
                _ => None,
            };
            plans.push(FreezePlan {
                object,
                prototype,
                properties,
            });
        }

        // Own-value cycles are ordinary. Prototype cycles are invalid storage.
        verify_hardened_prototype_paths(&plans)?;
        for FreezePlan {
            object, properties, ..
        } in plans
        {
            self.heap.prevent_extensions(object)?;
            self.apply_frozen_properties(object, properties, false)?;
        }
        self.copy_library_value(value)
    }

    fn harden_own_keys(&mut self, object: ObjectId) -> VmResult<Vec<OwnKey>> {
        let count = self.heap.own_key_count(object)?;
        if count > MAX_OWN_KEYS {
            return Err(Stop::Resource("own-properties"));
        }
        let mut keys = self
            .heap
            .own_keys(object, count)?
            .ok_or_else(|| invalid_code("own keys exceed their recorded count"))?;
        if self.checked_kind(object)? == ObjectKind::Uint8Array {
            // Skip legacy shadow records as well as the virtual byte-backed indices.
            keys.retain(|key| !matches!(key, OwnKey::String(key) if index_key_for_profile(key, self.profile).is_some()));
        }
        keys.sort_by_key(|key| match key {
            OwnKey::String(key) => array_index(key).map_or((1, 0), |index| (0, index)),
            OwnKey::Symbol(_) | OwnKey::DynamicSymbol(_) => (2, 0),
        });
        Ok(keys)
    }

    pub(super) fn binding_keys(&mut self, value: &Value, enumerable_only: bool) -> VmResult<Value> {
        if matches!(value, Value::Null | Value::Undefined)
            || (!enumerable_only && !is_object(value))
        {
            return Err(Stop::TYPE_ERROR);
        }
        if matches!(value, Value::BigInt(_)) && !self.profile.has_bigint_objects() {
            return Err(Stop::UNSUPPORTED);
        }
        if self.is_guest_proxy(value)? {
            return self.with_guest_own_keys(value, |vm, keys| {
                let keys = vm.filter_key_snapshot(value, keys, enumerable_only)?;
                vm.key_array(keys, true)
            });
        }
        let boxed = self.box_reflection_primitive(value)?;
        let keys = self.binding_key_snapshot(boxed.as_ref().unwrap_or(value), enumerable_only)?;
        self.key_array(keys, true)
    }

    pub(super) fn key_array(
        &mut self,
        keys: Vec<PropertyKey>,
        meter_strings: bool,
    ) -> VmResult<Value> {
        let length = keys.len();
        self.charge(1)?;
        let result = self.heap.allocate_array(length as u32)?;
        for (index, key) in keys.into_iter().enumerate() {
            self.charge(1)?;
            self.validate_dynamic_key(&key)?;
            let key = key.into_value();
            if meter_strings {
                if let Value::String(units) = &key {
                    self.charge_units(units.len())?;
                }
            }
            self.heap
                .set_property(result, &key_units(&index.to_string()), &key)?;
        }
        Ok(Value::Object(result))
    }

    fn filter_key_snapshot(
        &mut self,
        value: &Value,
        keys: Vec<PropertyKey>,
        enumerable_only: bool,
    ) -> VmResult<Vec<PropertyKey>> {
        if !enumerable_only {
            return Ok(keys);
        }
        let mut result = Vec::new();
        for key in keys {
            if matches!(key, PropertyKey::String(_))
                && self
                    .proxy_observed_own_property(value, &key, true)?
                    .is_some_and(|descriptor| descriptor.enumerable())
            {
                result.push(key);
            }
        }
        Ok(result)
    }

    pub(in crate::vm) fn binding_key_snapshot(
        &mut self,
        value: &Value,
        enumerable_only: bool,
    ) -> VmResult<Vec<PropertyKey>> {
        if self.is_guest_proxy(value)? {
            return self.with_guest_own_keys(value, |vm, keys| {
                vm.filter_key_snapshot(value, keys, enumerable_only)
            });
        }
        let mut indices = Vec::new();
        let mut names = Vec::new();
        let mut symbols = Vec::new();

        match value {
            Value::Object(object) => {
                let kind = self.checked_kind(*object)?;
                if kind == ObjectKind::String {
                    let length = self
                        .heap
                        .string_object_length(*object)?
                        .ok_or_else(|| invalid_code("missing String object length"))?;
                    self.charge(u64::from(length) + u64::from(!enumerable_only))?;
                    indices.extend((0..length).map(|index| (index, key_units(&index.to_string()))));
                    if !enumerable_only {
                        names.push(key_units("length"));
                    }
                } else if kind == ObjectKind::Uint8Array {
                    let length = self.heap.uint8_length(*object)?;
                    self.charge(u64::from(length))?;
                    if self.profile.includes(ScriptProfile::LargeByteViews50)
                        && length as usize > MAX_OWN_KEYS
                    {
                        return Err(Stop::Resource("own-properties"));
                    }
                    indices.extend((0..length).map(|index| (index, key_units(&index.to_string()))));
                }
                for key in self.binding_own_keys(*object)? {
                    match key {
                        OwnKey::String(key) => {
                            // Older format-5 checkpoints can have shadow records
                            // from definitions that bypassed the byte view.
                            if kind == ObjectKind::Uint8Array
                                && index_key_for_profile(&key, self.profile).is_some()
                            {
                                continue;
                            }
                            if enumerable_only
                                && !self
                                    .heap
                                    .own_property(*object, &key)?
                                    .is_some_and(|property| property.enumerable())
                            {
                                continue;
                            }
                            if let Some(index) = index_key_for_profile(&key, self.profile)
                                .flatten()
                                .filter(|index| *index != u32::MAX)
                            {
                                indices.push((index, key));
                            } else {
                                names.push(key);
                            }
                        }
                        OwnKey::Symbol(symbol) if !enumerable_only => {
                            symbols.push(PropertyKey::Symbol(symbol))
                        }
                        OwnKey::DynamicSymbol(symbol) if !enumerable_only => {
                            symbols.push(PropertyKey::DynamicSymbol(symbol))
                        }
                        OwnKey::Symbol(_) | OwnKey::DynamicSymbol(_) => {}
                    }
                }
            }
            Value::Native(native) => {
                if let Some(id) = manifest_identity(*native) {
                    for (key, enumerable) in self.manifest_descriptor(id)?.own_keys() {
                        self.charge(1)?;
                        if enumerable_only && !enumerable {
                            continue;
                        }
                        match key {
                            manifest::Key::String(key) => names.push(key_units(key)),
                            manifest::Key::Symbol(key) if !enumerable_only => {
                                symbols.push(PropertyKey::Symbol(key))
                            }
                            manifest::Key::Symbol(_) => {}
                        }
                    }
                }
            }
            Value::String(units) => {
                self.charge(units.len() as u64)?;
                names.extend((0..units.len()).map(|index| key_units(&index.to_string())));
            }
            _ => {}
        };
        indices.sort_unstable_by_key(|(index, _)| *index);
        Ok(indices
            .into_iter()
            .map(|(_, key)| PropertyKey::String(key))
            .chain(names.into_iter().map(PropertyKey::String))
            .chain(symbols)
            .collect())
    }

    pub(super) fn binding_own_keys(&mut self, object: ObjectId) -> VmResult<Vec<OwnKey>> {
        let count = self.heap.own_key_count(object)?;
        if count > MAX_OWN_KEYS {
            return Err(Stop::Resource("own-properties"));
        }
        self.charge(count as u64)?;
        self.heap
            .own_keys(object, count)?
            .ok_or_else(|| invalid_code("own keys exceed their recorded count"))
    }

    fn freeze_properties(&mut self, object: ObjectId) -> VmResult<Vec<(OwnKey, OwnProperty)>> {
        let keys = self.binding_own_keys(object)?;
        keys.into_iter()
            .map(|key| {
                let property = self.read_freeze_property(object, &key)?;
                Ok((key, property))
            })
            .collect()
    }

    fn read_freeze_property(&mut self, object: ObjectId, key: &OwnKey) -> VmResult<OwnProperty> {
        match key {
            OwnKey::String(key) => self.heap.own_property(object, key)?,
            OwnKey::Symbol(key) => self.heap.own_symbol_property(object, *key)?,
            OwnKey::DynamicSymbol(key) => {
                self.validate_dynamic_symbol(*key)?;
                self.heap.own_symbol_property(object, *key)?
            }
        }
        .ok_or_else(|| invalid_code("missing indexed own property"))
    }

    fn apply_frozen_properties(
        &mut self,
        object: ObjectId,
        properties: Vec<(OwnKey, OwnProperty)>,
        meter_transitions: bool,
    ) -> VmResult<()> {
        for (key, property) in properties {
            if !property.configurable() && !property.writable() {
                continue;
            }
            if meter_transitions {
                self.charge(1)?;
            }
            let enumerable = property.enumerable();
            let accepted = match (key, property) {
                (OwnKey::String(key), OwnProperty::Accessor { get, set, .. }) => self
                    .heap
                    .define_accessor(object, &key, get, set, enumerable, false)?,
                (OwnKey::Symbol(key), OwnProperty::Accessor { get, set, .. }) => self
                    .heap
                    .define_symbol_accessor(object, key, get, set, enumerable, false)?,
                (OwnKey::String(key), property) => {
                    let value = property.into_data().expect("data property");
                    self.heap
                        .define_data_property(object, &key, &value, false, enumerable, false)?
                }
                (OwnKey::DynamicSymbol(key), OwnProperty::Accessor { get, set, .. }) => {
                    self.heap
                        .define_symbol_accessor(object, key, get, set, enumerable, false)?
                }
                (OwnKey::DynamicSymbol(key), property) => {
                    let value = property.into_data().expect("data property");
                    self.heap.define_symbol_data_property(
                        object, key, &value, false, enumerable, false,
                    )?
                }
                (OwnKey::Symbol(key), property) => {
                    let value = property.into_data().expect("data property");
                    self.heap.define_symbol_data_property(
                        object, key, &value, false, enumerable, false,
                    )?
                }
            };
            if !accepted {
                return Err(invalid_code("own descriptor rejected a freeze transition"));
            }
        }
        Ok(())
    }
}

fn verify_hardened_prototype_paths(plans: &[FreezePlan]) -> VmResult<()> {
    let parents: BTreeMap<_, _> = plans
        .iter()
        .map(|plan| (plan.object, plan.prototype))
        .collect();
    let mut depths = BTreeMap::new();
    for object in parents.keys().copied() {
        let mut path = Vec::new();
        let mut next = Some(object);
        let mut depth = 0;
        while let Some(object) = next {
            if let Some(cached) = depths.get(&object) {
                depth = *cached;
                break;
            }
            if path.contains(&object) {
                return Err(invalid_code("cyclic stored prototype chain"));
            }
            if path.len() == MAX_PROTOTYPE_DEPTH {
                return Err(Stop::Resource("prototype-depth"));
            }
            path.push(object);
            next = parents[&object];
        }
        for object in path.into_iter().rev() {
            depth += 1;
            if depth > MAX_PROTOTYPE_DEPTH {
                return Err(Stop::Resource("prototype-depth"));
            }
            depths.insert(object, depth);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn harden_pending_and_visited_limits_are_independent() {
        const LIMIT: u64 = 65_536;
        let value = |id: u64| Value::Object(ObjectId::from_bytes(id.to_be_bytes()));
        let mut traversal = HardenTraversal::default();
        for id in 1..=LIMIT {
            traversal.enqueue(traversal.prepare(&value(id)).unwrap());
        }
        assert!(traversal.prepare(&value(1)).unwrap().is_none());
        assert!(matches!(
            traversal.prepare(&value(LIMIT + 1)),
            Err(Stop::Resource("harden-pending"))
        ));

        assert!(traversal.visit_next().unwrap().is_some());
        assert!(traversal.prepare(&value(1)).unwrap().is_none());
        traversal.enqueue(traversal.prepare(&value(LIMIT + 1)).unwrap());
        for _ in 1..LIMIT {
            assert!(traversal.visit_next().unwrap().is_some());
        }
        assert!(matches!(
            traversal.visit_next(),
            Err(Stop::Resource("harden-visited"))
        ));
    }
}
