//! Manifest-backed property and prototype operations for the bindings profile.

mod array_iterators;
mod compartments;
pub(super) use compartments::valid_compartment_binding_name;
mod finalization_registry;
mod indexed;
mod integrity;
mod json_parse;
mod json_stringify;
mod library;
mod map_iterators;
pub(super) mod native_errors;
mod object_enumeration;
mod proxy;
mod proxy_delete;
mod proxy_descriptor;
mod proxy_extensibility;
mod proxy_has;
mod proxy_keys;
mod proxy_prototype;
mod proxy_set;
use proxy_extensibility::ExtensibilityOp;
pub(super) mod reflection_keys;
mod scalar_objects;
mod set_composition;
mod set_objects;
#[cfg(test)]
mod set_tests;
mod string_methods;
mod string_objects;
mod typed_array_set;
mod weak_collections;

use std::borrow::Cow;

use crate::realm_manifest::{self as manifest, Id, SymbolId};

use crate::{
    compiler::ScriptProfile,
    heap::{
        encoded_value_width, DescriptorValueRead, Native, ObjectId, ObjectKind, OwnKeyData,
        OwnProperty, PropertyReadWork, Value,
    },
    store::StoreGroup,
};

use super::{
    invalid_code, key_units,
    native::{index_key_for_profile, is_key},
    values::truthy,
    Stop, Vm, VmResult,
};

const MAX_PROTOTYPE_DEPTH: usize = 256;

#[derive(Clone, Copy)]
enum GetRead {
    Binding,
    ReflectList,
    BoundedReflectList(Option<usize>),
    OwnKeyElement(usize),
    ObjectEnumeration,
    BulkDescriptor(Option<usize>),
    Json,
    ProxyMethod,
}

#[derive(PartialEq, Eq)]
pub(super) enum PropertyKey {
    String(Vec<u16>),
    Symbol(SymbolId),
    DynamicSymbol(crate::heap::DynamicSymbolId),
}

impl PropertyKey {
    pub(super) fn symbol_key(&self) -> Option<crate::heap::SymbolKey> {
        match *self {
            Self::Symbol(id) => Some(id.into()),
            Self::DynamicSymbol(id) => Some(id.into()),
            Self::String(_) => None,
        }
    }

    pub(super) fn from_value(value: Value) -> VmResult<Self> {
        match value {
            Value::String(units) => Ok(Self::String(units)),
            Value::Symbol(symbol) => Ok(Self::Symbol(symbol)),
            Value::DynamicSymbol(symbol) => Ok(Self::DynamicSymbol(symbol)),
            _ => Err(invalid_code("invalid canonical property key")),
        }
    }

    fn to_value(&self) -> Value {
        match self {
            Self::String(units) => Value::String(units.clone()),
            Self::Symbol(symbol) => Value::Symbol(*symbol),
            Self::DynamicSymbol(symbol) => Value::DynamicSymbol(*symbol),
        }
    }

    fn encoded_width(&self) -> usize {
        match self {
            Self::String(units) => 1 + 2 * units.len(),
            Self::Symbol(symbol) => encoded_value_width(&Value::Symbol(*symbol)),
            Self::DynamicSymbol(symbol) => encoded_value_width(&Value::DynamicSymbol(*symbol)),
        }
    }

    pub(super) fn into_value(self) -> Value {
        match self {
            Self::String(units) => Value::String(units),
            Self::Symbol(symbol) => Value::Symbol(symbol),
            Self::DynamicSymbol(symbol) => Value::DynamicSymbol(symbol),
        }
    }
}

impl From<&str> for PropertyKey {
    fn from(name: &str) -> Self {
        Self::String(key_units(name))
    }
}

pub(super) fn intrinsic_for_profile(profile: ScriptProfile, name: &str) -> Value {
    profile
        .manifest()
        .intrinsic(name)
        .map_or(Value::Undefined, manifest_object)
}

fn manifest_object(id: Id) -> Value {
    Value::Native(Native::from_manifest_id(id))
}

fn manifest_identity(native: Native) -> Option<Id> {
    native.intrinsic_identity()
}

pub(super) fn manifest_value(value: manifest::Value) -> Value {
    match value {
        manifest::Value::Undefined => Value::Undefined,
        manifest::Value::NumberBits(bits) => Value::Number(f64::from_bits(bits)),
        manifest::Value::String(text) => Value::from(text),
        manifest::Value::Object(id) => manifest_object(id),
        manifest::Value::Symbol(id) => Value::Symbol(id),
    }
}

fn is_object(value: &Value) -> bool {
    matches!(value, Value::Object(_) | Value::Native(_))
}

fn descriptor(value: Value, writable: bool, enumerable: bool, configurable: bool) -> OwnProperty {
    OwnProperty::DataDescriptor {
        value,
        writable,
        enumerable,
        configurable,
    }
}

impl<G: StoreGroup> Vm<'_, G> {
    pub(super) fn realm_intrinsic(&self, name: &str) -> Value {
        intrinsic_for_profile(self.profile, name)
    }

    pub(super) fn manifest_descriptor(
        &self,
        id: Id,
    ) -> VmResult<crate::realm_manifest::ObjectShape> {
        self.profile
            .manifest()
            .object(id)
            .ok_or_else(|| invalid_code("intrinsic is outside the execution manifest"))
    }

    pub(super) fn binding_property_key(&mut self, key: &Value) -> VmResult<PropertyKey> {
        let key = self.primitive(key, true)?;
        match key.as_ref() {
            Value::Symbol(symbol) => Ok(PropertyKey::Symbol(*symbol)),
            Value::DynamicSymbol(symbol) => Ok(PropertyKey::DynamicSymbol(*symbol)),
            key => Ok(PropertyKey::String(self.string(key)?)),
        }
    }

    pub(super) fn well_known_key(&self, name: &str) -> VmResult<PropertyKey> {
        self.profile
            .manifest()
            .symbol(name)
            .map(PropertyKey::Symbol)
            .ok_or_else(|| invalid_code("missing well-known symbol"))
    }

    pub(super) fn box_iteration_receiver(&mut self, value: &Value) -> VmResult<Value> {
        match value {
            Value::Null | Value::Undefined => Err(Stop::TYPE_ERROR),
            Value::Object(_) | Value::Native(_) => Ok(value.clone()),
            Value::String(units) => self.box_string(units),
            Value::BigInt(integer) if self.profile.has_bigint_objects() => self.box_bigint(integer),
            Value::BigInt(_) => Err(Stop::UNSUPPORTED),
            Value::DynamicSymbol(_) => self.box_symbol(value),
            Value::Symbol(_) if self.profile.has_guest_symbols() => self.box_symbol(value),
            Value::Number(_) | Value::Bool(_) if self.profile.has_boxed_scalars() => {
                self.box_scalar(value)
            }
            Value::Number(_) | Value::Bool(_) | Value::Symbol(_) => {
                self.charge(1)?;
                let wrapper = self.heap.allocate(ObjectKind::Ordinary)?;
                if matches!(value, Value::Symbol(_)) {
                    let prototype = self.realm_intrinsic("Symbol.prototype");
                    self.write_binding_prototype(wrapper, &prototype)?;
                }
                Ok(Value::Object(wrapper))
            }
        }
    }

    pub(in crate::vm) fn raw_binding_prototype(&mut self, object: &Value) -> VmResult<Value> {
        self.require_non_proxy(object)?;
        match object {
            Value::Object(id) => {
                if let Some(parent) = self.heap.prototype_override(*id)? {
                    return Ok(match parent {
                        Value::Native(Native::ByteOut { identity, tag }) => {
                            self.endowment_home(identity, tag)?;
                            Value::Native(Native::ByteOut { identity, tag })
                        }
                        value => value,
                    });
                }
                let default = self.default_binding_prototype(*id)?;
                if self.profile.supports_generators()
                    && (default == self.realm_intrinsic("Generator.prototype")
                        || default == self.realm_intrinsic("GeneratorFunction.prototype")
                        || (self.profile.supports_async_generators()
                            && default == self.realm_intrinsic("AsyncGenerator.prototype")))
                {
                    return Err(invalid_code("missing explicit generator prototype"));
                }
                Ok(default)
            }
            Value::Native(Native::ByteOut { identity, tag }) => {
                self.endowment_home(*identity, *tag)?;
                Ok(self.realm_intrinsic("Function.prototype"))
            }
            Value::Native(native) => {
                let id = manifest_identity(*native)
                    .ok_or_else(|| invalid_code("native identity missing from manifest"))?;
                Ok(self
                    .manifest_descriptor(id)?
                    .prototype
                    .map_or(Value::Null, manifest_object))
            }
            _ => Err(invalid_code("nonobject in prototype walk")),
        }
    }

    fn default_binding_prototype(&mut self, id: ObjectId) -> VmResult<Value> {
        Ok(match self.checked_kind(id)? {
            ObjectKind::Ordinary
                if self.profile.supports_async_generators()
                    && self.heap.is_async_generator(id)? =>
            {
                self.realm_intrinsic("AsyncGenerator.prototype")
            }
            ObjectKind::Ordinary if self.heap.compartment_receiver(id)?.is_some() => {
                self.realm_intrinsic("Compartment.prototype")
            }
            ObjectKind::Ordinary | ObjectKind::Arguments => {
                self.realm_intrinsic("Object.prototype")
            }
            ObjectKind::RegExp => self.realm_intrinsic("RegExp.prototype"),
            ObjectKind::Generator => self.realm_intrinsic("Generator.prototype"),
            ObjectKind::Array => self.realm_intrinsic("Array.prototype"),
            ObjectKind::ArrayIterator => self.realm_intrinsic("ArrayIteratorPrototype"),
            ObjectKind::MapIterator => self.realm_intrinsic("MapIteratorPrototype"),
            ObjectKind::SetIterator => self.realm_intrinsic("SetIteratorPrototype"),
            ObjectKind::StringIterator => self.realm_intrinsic("StringIteratorPrototype"),
            ObjectKind::String => self.realm_intrinsic("String.prototype"),
            ObjectKind::BooleanWrapper => self.realm_intrinsic("Boolean.prototype"),
            ObjectKind::NumberWrapper => self.realm_intrinsic("Number.prototype"),
            ObjectKind::SymbolWrapper => self.realm_intrinsic("Symbol.prototype"),
            ObjectKind::BigIntWrapper => self.realm_intrinsic("BigInt.prototype"),
            ObjectKind::Map => self.realm_intrinsic("Map.prototype"),
            ObjectKind::WeakMap => self.realm_intrinsic("WeakMap.prototype"),
            ObjectKind::WeakSet => self.realm_intrinsic("WeakSet.prototype"),
            ObjectKind::FinalizationRegistry => {
                self.realm_intrinsic("FinalizationRegistry.prototype")
            }
            ObjectKind::Set => self.realm_intrinsic("Set.prototype"),
            ObjectKind::ArrayBuffer => self.realm_intrinsic("ArrayBuffer.prototype"),
            ObjectKind::Uint8Array => self.realm_intrinsic("Uint8Array.prototype"),
            ObjectKind::Promise => self.realm_intrinsic("Promise.prototype"),
            ObjectKind::Error(kind) => self.realm_intrinsic(kind.prototype_name()),
            ObjectKind::Proxy => return Err(Stop::UNSUPPORTED),
            ObjectKind::ProxyRevoker => self.realm_intrinsic("Function.prototype"),
            ObjectKind::Function => {
                if self.profile.has_bound_functions()
                    && self.heap.bound_constructible(id)?.is_some()
                {
                    return Err(invalid_code("missing explicit bound function prototype"));
                }
                let name = if (self.profile.has_promise_combinators()
                    && self.heap.is_combinator_element(id)?)
                    || (self.profile.has_promise_methods() && self.heap.is_finally_function(id)?)
                    || self.heap.is_compartment_constructor(id)?
                    || self.heap.resolver_slots(id)?.is_some()
                    || self.heap.promise_callback(id)?.is_some()
                {
                    "Function.prototype"
                } else {
                    let closure = self.read_closure(id)?;
                    let program = self.load_closure_program(closure.code)?;
                    let entry = program
                        .functions()
                        .get((closure.function - 1) as usize)
                        .ok_or_else(|| invalid_code("missing function for prototype"))?;
                    if entry.is_async {
                        "AsyncFunction.prototype"
                    } else if entry.is_generator {
                        "GeneratorFunction.prototype"
                    } else {
                        "Function.prototype"
                    }
                };
                self.realm_intrinsic(name)
            }
        })
    }

    pub(super) fn write_binding_prototype(
        &mut self,
        id: ObjectId,
        prototype: &Value,
    ) -> VmResult<()> {
        let bound =
            self.profile.has_bound_functions() && self.heap.bound_constructible(id)?.is_some();
        if !bound {
            let default = self.default_binding_prototype(id)?;
            let requires_explicit = self.profile.supports_generators()
                && (default == self.realm_intrinsic("Generator.prototype")
                    || default == self.realm_intrinsic("GeneratorFunction.prototype")
                    || (self.profile.supports_async_generators()
                        && default == self.realm_intrinsic("AsyncGenerator.prototype")));
            if !requires_explicit && default == *prototype {
                if self.heap.prototype_override(id)?.is_some() {
                    self.heap.clear_prototype_override(id)?;
                }
                return Ok(());
            }
        }
        if let Value::Native(Native::ByteOut { identity, tag }) = prototype {
            self.endowment_home(*identity, *tag)?;
        }
        self.heap.set_prototype_override(id, prototype)?;
        Ok(())
    }

    pub(super) fn box_reflection_primitive(&mut self, value: &Value) -> VmResult<Option<Value>> {
        if let Value::BigInt(integer) = value {
            if self.profile.has_bigint_objects() {
                return self.box_bigint(integer).map(Some);
            }
        }
        if self.profile.has_guest_symbols()
            && matches!(value, Value::Symbol(_) | Value::DynamicSymbol(_))
        {
            return self.box_symbol(value).map(Some);
        }
        Ok(None)
    }

    pub(super) fn validate_dynamic_key(&mut self, key: &PropertyKey) -> VmResult<()> {
        if let PropertyKey::DynamicSymbol(symbol) = key {
            self.validate_dynamic_symbol(*symbol)?;
        }
        Ok(())
    }

    pub(super) fn copy_own_enumerable(
        &mut self,
        receiver: &Value,
        key: &PropertyKey,
    ) -> VmResult<bool> {
        if self.is_guest_proxy(receiver)? {
            return Ok(self
                .proxy_observed_own_property(receiver, key, true)?
                .is_some_and(|property| property.enumerable()));
        }
        self.validate_dynamic_key(key)?;
        match (receiver, key) {
            (Value::String(units), PropertyKey::String(name)) => {
                Ok(crate::heap::string_index(name, units.len() as u32).is_some())
            }
            (Value::Object(id), PropertyKey::Symbol(symbol)) => {
                Ok(self.heap.own_symbol_enumerable(*id, *symbol)?)
            }
            (Value::Object(id), PropertyKey::DynamicSymbol(symbol)) => {
                Ok(self.heap.own_symbol_enumerable(*id, *symbol)?)
            }
            (Value::Native(native), PropertyKey::Symbol(symbol)) => {
                let Some(id) = manifest_identity(*native) else {
                    return Ok(false);
                };
                self.manifest_descriptor(id)?;
                Ok(self
                    .profile
                    .manifest()
                    .own_symbol(id, *symbol)
                    .is_some_and(|descriptor| descriptor.enumerable))
            }
            (Value::Object(_) | Value::Native(_), PropertyKey::String(name)) => {
                let profile = self.profile;
                Ok(self.heap.own_string_enumerable(receiver, name, |name| {
                    index_key_for_profile(name, profile)
                })? == Some(true))
            }
            _ => Ok(false),
        }
    }

    pub(super) fn bulk_descriptor_map_enumerable(
        &mut self,
        receiver: &Value,
        key: &PropertyKey,
    ) -> VmResult<bool> {
        if self.is_guest_proxy(receiver)? {
            return Ok(self
                .proxy_observed_own_property(receiver, key, true)?
                .is_some_and(|property| property.enumerable()));
        }
        if let (Value::Object(id), Some(symbol)) = (receiver, key.symbol_key()) {
            self.validate_dynamic_key(key)?;
            return Ok(self.heap.probe_symbol_enumerable(*id, symbol)?);
        }
        self.copy_own_enumerable(receiver, key)
    }

    pub(super) fn bulk_own_descriptor(
        &mut self,
        receiver: &Value,
        key: &PropertyKey,
        remaining_bytes: usize,
    ) -> VmResult<Option<OwnProperty>> {
        self.validate_dynamic_key(key)?;
        if self.is_guest_proxy(receiver)? {
            return self.read_proxy_property(
                receiver,
                key,
                proxy::ProxyOwnRead::BulkDescriptor(remaining_bytes),
            );
        }
        self.bulk_property_value(
            receiver,
            key,
            DescriptorValueRead::Complete(remaining_bytes),
        )
    }

    fn descriptor_width_fits(width: usize, limit: Option<usize>) -> VmResult<()> {
        if limit.is_some_and(|limit| width > limit) {
            return Err(Stop::Resource("descriptor-retained-value-bytes"));
        }
        Ok(())
    }

    fn bulk_property_value(
        &mut self,
        receiver: &Value,
        key: &PropertyKey,
        read: DescriptorValueRead,
    ) -> VmResult<Option<OwnProperty>> {
        let limit = read.limit();
        self.read_bounded_property(receiver, key, read, true, |width, _| {
            Self::descriptor_width_fits(width, limit)
        })
    }

    fn read_bounded_property(
        &mut self,
        receiver: &Value,
        key: &PropertyKey,
        read: DescriptorValueRead,
        meter_strings: bool,
        fits: impl Fn(usize, Option<OwnKeyData>) -> VmResult<()>,
    ) -> VmResult<Option<OwnProperty>> {
        self.require_non_proxy(receiver)?;
        match receiver {
            Value::Object(id) => {
                let PropertyKey::String(name) = key else {
                    let fuel = &mut self.fuel;
                    return self.heap.own_symbol_descriptor_value(
                        *id,
                        key.symbol_key().unwrap(),
                        read,
                        |work| Self::descriptor_read_work(fuel, &fits, meter_strings, work),
                    );
                };
                if let Some(index) = index_key_for_profile(name, self.profile) {
                    if self.checked_kind(*id)? == ObjectKind::Uint8Array {
                        let Some(index) = index else {
                            return Ok(None);
                        };
                        let view = self.heap.uint8_view(*id)?;
                        if index >= view.length {
                            return Ok(None);
                        }
                        fits(9, None)?;
                        let byte = self.heap.uint8_view_byte(view, index)?;
                        return Ok(Some(descriptor(
                            Value::Number(f64::from(byte)),
                            true,
                            true,
                            true,
                        )));
                    }
                }
                let fuel = &mut self.fuel;
                self.heap.own_descriptor_value(*id, name, read, |work| {
                    Self::descriptor_read_work(fuel, &fits, meter_strings, work)
                })
            }
            Value::Native(native) => {
                let Some(property) = self.native_own_property(*native, key)? else {
                    return Ok(None);
                };
                match &property.property {
                    manifest::Property::Data {
                        value: manifest::Value::String(text),
                        ..
                    } => {
                        let units = text.encode_utf16().count();
                        fits(1 + 2 * units, Some(OwnKeyData::String(units)))?;
                        if meter_strings {
                            self.charge_units(units)?;
                        }
                    }
                    manifest::Property::Data { value, .. } => {
                        let width = match *value {
                            manifest::Value::Undefined => 1,
                            manifest::Value::NumberBits(_) => 9,
                            manifest::Value::Symbol(symbol) => {
                                encoded_value_width(&Value::Symbol(symbol))
                            }
                            manifest::Value::Object(id) => {
                                encoded_value_width(&manifest_object(id))
                            }
                            manifest::Value::String(_) => unreachable!("metered above"),
                        };
                        let key_kind = matches!(value, manifest::Value::Symbol(_))
                            .then_some(OwnKeyData::Symbol);
                        fits(width, key_kind)?;
                    }
                    manifest::Property::Accessor { get, set }
                        if matches!(read, DescriptorValueRead::Complete(_)) =>
                    {
                        let width = [get, set]
                            .into_iter()
                            .map(|side| {
                                encoded_value_width(&side.map_or(Value::Undefined, manifest_object))
                            })
                            .sum();
                        fits(width, None)?;
                    }
                    _ => {}
                }
                Ok(Some(Self::manifest_own_descriptor(property)))
            }
            Value::String(units) => {
                if let PropertyKey::String(name) = key {
                    if is_key(name, "length") {
                        fits(9, None)?;
                    } else if crate::heap::string_index(name, units.len() as u32).is_some() {
                        fits(3, Some(OwnKeyData::String(1)))?;
                        if meter_strings {
                            self.charge_units(1)?;
                        }
                    }
                }
                Ok(Self::primitive_string_own_property(units, key))
            }
            _ => Ok(None),
        }
    }

    fn descriptor_read_work(
        fuel: &mut super::FuelAccounting,
        fits: &impl Fn(usize, Option<OwnKeyData>) -> VmResult<()>,
        meter_strings: bool,
        work: PropertyReadWork,
    ) -> VmResult<()> {
        match work {
            PropertyReadWork::RetainedBytes(width, key) => fits(width, key),
            PropertyReadWork::StringUnits(units) if meter_strings => {
                Self::debit(fuel, (units as u64).div_ceil(64))
            }
            PropertyReadWork::StringUnits(_) => Ok(()),
            PropertyReadWork::BigIntBytes(bytes) => Self::debit(fuel, bytes as u64),
            PropertyReadWork::PackedBytes(_) => unreachable!("JSON-only descriptor meter"),
        }
    }

    fn native_own_property(
        &self,
        native: Native,
        key: &PropertyKey,
    ) -> VmResult<Option<manifest::OwnProperty>> {
        let Some(id) = manifest_identity(native) else {
            return Ok(None);
        };
        self.manifest_descriptor(id)?;
        let manifest = self.profile.manifest();
        Ok(match key {
            PropertyKey::String(key) => manifest.own_string(id, key),
            PropertyKey::Symbol(key) => manifest.own_symbol(id, *key),
            PropertyKey::DynamicSymbol(_) => None,
        })
    }

    fn manifest_own_descriptor(own: manifest::OwnProperty) -> OwnProperty {
        match own.property {
            manifest::Property::Data { value, writable } => descriptor(
                manifest_value(value),
                writable,
                own.enumerable,
                own.configurable,
            ),
            manifest::Property::Accessor { get, set } => OwnProperty::Accessor {
                get: get.map(manifest_object),
                set: set.map(manifest_object),
                enumerable: own.enumerable,
                configurable: own.configurable,
            },
        }
    }

    pub(super) fn binding_own_property(
        &mut self,
        receiver: &Value,
        key: &PropertyKey,
    ) -> VmResult<Option<OwnProperty>> {
        self.validate_dynamic_key(key)?;
        self.binding_own_property_validated(receiver, key)
    }

    fn binding_own_property_validated(
        &mut self,
        receiver: &Value,
        key: &PropertyKey,
    ) -> VmResult<Option<OwnProperty>> {
        self.binding_own_property_with_string_meter(receiver, key, false)
    }

    fn binding_own_property_with_string_meter(
        &mut self,
        receiver: &Value,
        key: &PropertyKey,
        meter_strings: bool,
    ) -> VmResult<Option<OwnProperty>> {
        self.require_non_proxy(receiver)?;
        match receiver {
            Value::Native(native) => {
                let property = self.native_own_property(*native, key)?;
                if meter_strings {
                    if let Some(manifest::OwnProperty {
                        property:
                            manifest::Property::Data {
                                value: manifest::Value::String(text),
                                ..
                            },
                        ..
                    }) = property
                    {
                        self.charge_units(text.encode_utf16().count())?;
                    }
                }
                Ok(property.map(Self::manifest_own_descriptor))
            }
            Value::Object(id) => {
                let PropertyKey::String(key) = key else {
                    let symbol = key.symbol_key().unwrap();
                    if self.profile.supports_bigint_primitive() {
                        let fuel = &mut self.fuel;
                        return self.heap.own_symbol_property_metered(*id, symbol, |work| {
                            if let crate::heap::PropertyReadWork::BigIntBytes(bytes) = work {
                                Self::debit(fuel, bytes as u64)?;
                            }
                            Ok(())
                        });
                    }
                    return Ok(self.heap.own_symbol_property(*id, symbol)?);
                };
                match self.checked_kind(*id)? {
                    ObjectKind::Uint8Array
                        if index_key_for_profile(key, self.profile).is_some() =>
                    {
                        let value = match index_key_for_profile(key, self.profile).flatten() {
                            Some(index) => self.heap.uint8_get(*id, index)?,
                            None => None,
                        };
                        return Ok(value.map(|byte| {
                            descriptor(Value::Number(f64::from(byte)), true, true, true)
                        }));
                    }
                    _ => {}
                }
                let meter_bigint = self.profile.supports_bigint_primitive();
                if meter_strings || meter_bigint {
                    use crate::heap::PropertyReadWork;
                    let fuel = &mut self.fuel;
                    self.heap
                        .own_property_metered(*id, key, meter_bigint, |work| match work {
                            PropertyReadWork::StringUnits(units) if meter_strings => {
                                Self::debit(fuel, (units as u64).div_ceil(64))
                            }
                            PropertyReadWork::BigIntBytes(bytes) => Self::debit(fuel, bytes as u64),
                            _ => Ok(()),
                        })
                } else {
                    Ok(self.heap.own_property(*id, key)?)
                }
            }
            Value::String(units) => Ok(Self::primitive_string_own_property(units, key)),
            _ => Ok(None),
        }
    }

    pub(super) fn next_prototype(
        &mut self,
        object: &Value,
        seen: &mut Vec<Value>,
        meter: bool,
    ) -> VmResult<Value> {
        if seen.contains(object) {
            return Err(invalid_code("cyclic stored prototype chain"));
        }
        if seen.len() == MAX_PROTOTYPE_DEPTH {
            return Err(Stop::Resource("prototype-depth"));
        }
        seen.push(object.clone());
        if meter {
            self.charge(1)?;
        }
        self.binding_prototype(object)
    }

    fn lookup_binding_property(
        &mut self,
        receiver: &Value,
        key: &PropertyKey,
        meter_edges: bool,
    ) -> VmResult<Option<OwnProperty>> {
        self.walk_property_chain(
            receiver,
            key,
            meter_edges,
            Self::binding_own_property_validated,
        )
    }

    fn walk_property_chain<T>(
        &mut self,
        base: &Value,
        key: &PropertyKey,
        meter_edges: bool,
        mut visit: impl FnMut(&mut Self, &Value, &PropertyKey) -> VmResult<Option<T>>,
    ) -> VmResult<Option<T>> {
        if self.profile.has_guest_symbols()
            && matches!(base, Value::Symbol(_) | Value::DynamicSymbol(_))
        {
            // The temporary wrapper's only own state is SymbolData. This lookup
            // sees its prototype and passes the original primitive to any getter.
            self.charge_symbol_box(base)?;
        }
        let mut current = Cow::Borrowed(base);
        let mut seen = Vec::new();
        loop {
            if seen.contains(current.as_ref()) {
                return Err(invalid_code("cyclic stored prototype chain"));
            }
            if let Some(result) = visit(self, &current, key)? {
                return Ok(Some(result));
            }
            // Integer-indexed exotic misses never follow the prototype.
            if let (Value::Object(id), PropertyKey::String(key)) = (current.as_ref(), key) {
                if index_key_for_profile(key, self.profile).is_some()
                    && self.checked_kind(*id)? == ObjectKind::Uint8Array
                {
                    return Ok(None);
                }
            }
            current = Cow::Owned(match current.as_ref() {
                Value::BigInt(_) if self.profile.has_bigint_objects() => {
                    if meter_edges {
                        self.charge(1)?;
                    }
                    self.realm_intrinsic("BigInt.prototype")
                }
                Value::BigInt(_) => return Err(Stop::UNSUPPORTED),
                primitive
                    if matches!(primitive, Value::String(_))
                        || self.profile.has_object_rest_spread()
                            && matches!(
                                primitive,
                                Value::Number(_)
                                    | Value::Bool(_)
                                    | Value::Symbol(_)
                                    | Value::DynamicSymbol(_)
                            ) =>
                {
                    if meter_edges {
                        self.charge(1)?;
                    }
                    // These are the prototypes of the wrappers admitted by this manifest.
                    // GetV invokes any inherited getter with the original primitive receiver.
                    let prototype = self.realm_intrinsic(match primitive {
                        Value::String(_) => "String.prototype",
                        Value::Number(_) if self.profile.has_boxed_scalars() => "Number.prototype",
                        Value::Bool(_) if self.profile.has_boxed_scalars() => "Boolean.prototype",
                        Value::Symbol(_) | Value::DynamicSymbol(_) => "Symbol.prototype",
                        _ => "Object.prototype",
                    });
                    if matches!(prototype, Value::Undefined) {
                        return Ok(None);
                    }
                    prototype
                }
                object if is_object(object) => {
                    self.next_prototype(object, &mut seen, meter_edges)?
                }
                _ => return Ok(None),
            });
        }
    }

    pub(super) fn has_binding_property(&mut self, receiver: &Value, key: &[u16]) -> VmResult<bool> {
        let key = PropertyKey::String(key.to_vec());
        if self.profile.has_proxy() {
            return self.guest_has_property(receiver, &key, false);
        }
        Ok(self
            .lookup_binding_property(receiver, &key, false)?
            .is_some())
    }

    pub(super) fn has_bulk_descriptor_field(
        &mut self,
        receiver: &Value,
        key: &PropertyKey,
    ) -> VmResult<bool> {
        if self.profile.has_proxy() {
            return self.guest_has_property(receiver, key, false);
        }
        let present = self.walk_property_chain(receiver, key, false, |vm, target, key| {
            if !is_object(target) {
                return Ok(None);
            }
            if let Value::Native(native) = target {
                return Ok(vm.native_own_property(*native, key)?.map(|_| ()));
            }
            let PropertyKey::String(name) = key else {
                unreachable!("descriptor field names are strings");
            };
            let profile = vm.profile;
            let own = vm
                .heap
                .own_string_enumerable(target, name, |name| index_key_for_profile(name, profile))?;
            Ok(own.map(|_| ()))
        })?;
        Ok(present.is_some())
    }

    pub(super) fn get_bulk_descriptor_field(
        &mut self,
        receiver: &Value,
        key: &PropertyKey,
        remaining_bytes: Option<usize>,
    ) -> VmResult<Value> {
        self.validate_dynamic_key(key)?;
        let value = self.get_from_property_chain(
            receiver,
            receiver,
            key,
            false,
            GetRead::BulkDescriptor(remaining_bytes),
        )?;
        Self::descriptor_width_fits(encoded_value_width(&value), remaining_bytes)?;
        Ok(value)
    }

    pub(super) fn get_binding_property(
        &mut self,
        receiver: &Value,
        key: &PropertyKey,
        meter_edges: bool,
    ) -> VmResult<Value> {
        self.get_binding_property_from(receiver, receiver, key, meter_edges)
    }

    pub(super) fn get_binding_property_from(
        &mut self,
        base: &Value,
        receiver: &Value,
        key: &PropertyKey,
        meter_edges: bool,
    ) -> VmResult<Value> {
        self.validate_dynamic_key(key)?;
        if matches!(base, Value::Null | Value::Undefined) {
            return Err(Stop::TYPE_ERROR);
        }
        self.get_from_property_chain(base, receiver, key, meter_edges, GetRead::Binding)
    }

    pub(super) fn get_reflect_list_property(
        &mut self,
        receiver: &Value,
        units: Vec<u16>,
    ) -> VmResult<Value> {
        self.get_reflect_list_property_with_limit(receiver, units, None)
    }

    pub(super) fn get_reflect_list_property_with_limit(
        &mut self,
        receiver: &Value,
        units: Vec<u16>,
        list_limit: Option<usize>,
    ) -> VmResult<Value> {
        let read = if self.profile.has_proxy() {
            GetRead::BoundedReflectList(list_limit)
        } else {
            GetRead::ReflectList
        };
        self.get_from_property_chain(receiver, receiver, &PropertyKey::String(units), false, read)
    }

    pub(super) fn require_non_proxy(&mut self, value: &Value) -> VmResult<()> {
        if self.profile.has_proxy() {
            if let Value::Object(id) = value {
                if self.heap.proxy_brand(*id)? == Some(ObjectKind::Proxy) {
                    return Err(Stop::UNSUPPORTED);
                }
            }
        }
        Ok(())
    }

    fn get_from_property_chain(
        &mut self,
        base: &Value,
        receiver: &Value,
        key: &PropertyKey,
        meter_edges: bool,
        read: GetRead,
    ) -> VmResult<Value> {
        // Each visited object handles [[Get]] with the original receiver.
        // Continue along an ordinary prototype edge only on an own miss.
        match self.walk_property_chain(base, key, meter_edges, |vm, target, key| {
            vm.get_at_target(target, receiver, key, meter_edges, read)
        })? {
            Some(value) => Ok(value),
            None => self.get_undefined(read),
        }
    }

    fn get_at_target(
        &mut self,
        target: &Value,
        receiver: &Value,
        key: &PropertyKey,
        meter_edges: bool,
        read: GetRead,
    ) -> VmResult<Option<Value>> {
        if self.profile.has_proxy() {
            if let Value::Object(id) = target {
                if self.heap.proxy_brand(*id)? == Some(ObjectKind::Proxy) {
                    if matches!(read, GetRead::Json) {
                        self.charge_json_get_target(key)?;
                    }
                    return self
                        .proxy_get(*id, receiver, key, meter_edges, read)
                        .map(Some);
                }
            }
        }
        let property = match read {
            GetRead::Binding => self.binding_own_property_validated(target, key)?,
            GetRead::ObjectEnumeration => {
                let limit = self.remaining_proxy_scratch();
                self.read_bounded_property(
                    target,
                    key,
                    DescriptorValueRead::Complete(limit),
                    false,
                    |width, _| {
                        if width > limit {
                            return Err(Stop::Resource("proxy-scratch-bytes"));
                        }
                        Ok(())
                    },
                )?
            }
            GetRead::ReflectList => {
                self.binding_own_property_with_string_meter(target, key, true)?
            }
            GetRead::BulkDescriptor(remaining_bytes) => {
                self.bulk_property_value(target, key, DescriptorValueRead::Get(remaining_bytes))?
            }
            GetRead::Json => self.json_own_value(target, key)?,
            GetRead::ProxyMethod => {
                self.read_proxy_property(target, key, proxy::ProxyOwnRead::Method)?
            }
            GetRead::OwnKeyElement(remaining_units) => self.read_proxy_property(
                target,
                key,
                proxy::ProxyOwnRead::OwnKeyElement(remaining_units),
            )?,
            GetRead::BoundedReflectList(list_limit) => {
                self.read_proxy_property(target, key, proxy::ProxyOwnRead::ReflectList(list_limit))?
            }
        };
        let Some(property) = property else {
            return Ok(None);
        };
        let value = match property {
            OwnProperty::Accessor { get: None, .. } => self.get_undefined(read)?,
            OwnProperty::Accessor {
                get: Some(get),
                set,
                ..
            } => match read {
                GetRead::Json => self.json_invoke_getter(receiver, &get)?,
                GetRead::ObjectEnumeration => {
                    drop(set);
                    self.with_proxy_scratch_scope(|vm| {
                        vm.retain_proxy_value(&get)?;
                        vm.invoke_getter(receiver, &get)
                    })?
                }
                _ => self.invoke_getter(receiver, &get)?,
            },
            property => property
                .into_data()
                .ok_or_else(|| invalid_code("invalid data descriptor"))?,
        };
        Ok(Some(value))
    }

    fn get_undefined(&mut self, read: GetRead) -> VmResult<Value> {
        if matches!(read, GetRead::Json) {
            self.json_usage.reserve_bytes(1)?;
        }
        Ok(Value::Undefined)
    }

    pub(super) fn set_binding_property(
        &mut self,
        receiver: &Value,
        key: &PropertyKey,
        value: &Value,
    ) -> VmResult<()> {
        self.try_set_binding_property(receiver, key, value)?
            .then_some(())
            .ok_or(Stop::TYPE_ERROR)
    }

    // Keep the binding write lookup and its unmetered prototype edges.
    fn try_set_binding_property(
        &mut self,
        receiver: &Value,
        key: &PropertyKey,
        value: &Value,
    ) -> VmResult<bool> {
        if self.profile.has_proxy() {
            return self.guest_set(receiver, receiver, key, value, false);
        }
        self.validate_dynamic_key(key)?;
        if let (Value::Object(id), PropertyKey::String(key)) = (receiver, key) {
            if self.checked_kind(*id)? == ObjectKind::Uint8Array
                && index_key_for_profile(key, self.profile).is_some()
            {
                return self
                    .set_legacy_property(receiver, key, value)
                    .map(|()| true);
            }
        }
        match self.lookup_binding_property(receiver, key, false)? {
            Some(OwnProperty::Accessor { set: Some(set), .. }) => {
                if !self.is_callable(&set)? {
                    return Err(invalid_code("accessor setter is not callable"));
                }
                self.call(receiver, &set, std::slice::from_ref(value))?;
                return Ok(true);
            }
            Some(property) if !property.writable() => return Ok(false),
            _ => {}
        };
        let Value::Object(id) = receiver else {
            return Ok(false);
        };
        let own = self.binding_own_property_validated(receiver, key)?;
        self.write_receiver_data(*id, key, value, own.as_ref())
    }

    pub(super) fn set_binding_property_from(
        &mut self,
        base: &Value,
        receiver: &Value,
        key: &PropertyKey,
        value: &Value,
    ) -> VmResult<()> {
        self.try_set_binding_property_from(base, receiver, key, value)?
            .then_some(())
            .ok_or(Stop::TYPE_ERROR)
    }

    // The base and receiver remain distinct through prototype lookup and definition.
    fn try_set_binding_property_from(
        &mut self,
        base: &Value,
        receiver: &Value,
        key: &PropertyKey,
        value: &Value,
    ) -> VmResult<bool> {
        if self.profile.has_proxy() {
            return self.guest_set(base, receiver, key, value, true);
        }
        self.validate_dynamic_key(key)?;
        let mut current = Cow::Borrowed(base);
        let mut seen = Vec::new();
        loop {
            if let (Value::Object(id), PropertyKey::String(units)) = (current.as_ref(), key) {
                if let Some(index) = index_key_for_profile(units, self.profile) {
                    if self.checked_kind(*id)? == ObjectKind::Uint8Array {
                        if current.as_ref() == receiver {
                            if self.profile.has_array_methods() {
                                return self.set_uint8_element(*id, index, value).map(|()| true);
                            }
                            return self
                                .set_legacy_property(receiver, units, value)
                                .map(|()| true);
                        }
                        let length = self.heap.uint8_length(*id)?;
                        if index.is_none_or(|index| index >= length) {
                            return Ok(true);
                        }
                        break;
                    }
                }
            }
            match self.binding_own_property_validated(&current, key)? {
                Some(OwnProperty::Accessor { set: Some(set), .. }) => {
                    if !self.is_callable(&set)? {
                        return Err(invalid_code("accessor setter is not callable"));
                    }
                    self.call(receiver, &set, std::slice::from_ref(value))?;
                    return Ok(true);
                }
                Some(property) if !property.writable() => return Ok(false),
                Some(_) => break,
                None => {
                    let next = self.next_prototype(&current, &mut seen, true)?;
                    if next == Value::Null {
                        break;
                    }
                    current = Cow::Owned(next);
                }
            }
        }
        let Value::Object(id) = receiver else {
            return Ok(false);
        };
        if let PropertyKey::String(units) = key {
            if let Some(index) = index_key_for_profile(units, self.profile) {
                if self.checked_kind(*id)? == ObjectKind::Uint8Array {
                    return self.try_define_uint8_index(
                        *id,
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
        if own
            .as_ref()
            .is_some_and(|descriptor| !descriptor.writable())
        {
            return Ok(false);
        }
        self.write_receiver_data(*id, key, value, own.as_ref())
    }

    pub(super) fn define_class_field(
        &mut self,
        receiver: &Value,
        key: &PropertyKey,
        value: &Value,
    ) -> VmResult<()> {
        self.charge(1)?;
        self.define_own_data_property(receiver, key, value)
    }

    // The caller has already paid the entry debit for this definition.
    pub(super) fn define_own_data_property(
        &mut self,
        receiver: &Value,
        key: &PropertyKey,
        value: &Value,
    ) -> VmResult<()> {
        if let Value::String(units) = value {
            self.charge_units(units.len())?;
        }
        let Value::Object(id) = receiver else {
            // Native objects lack mutable own-property storage.
            return Err(Stop::TYPE_ERROR);
        };
        if self.is_guest_proxy(receiver)? {
            return self.with_proxy_scratch_scope(|vm| {
                vm.retain_proxy_value(value)?;
                let patch = proxy_descriptor::ProxyDescriptor {
                    value: Some(value.clone()),
                    writable: Some(true),
                    enumerable: Some(true),
                    configurable: Some(true),
                    ..Default::default()
                };
                if vm.guest_define_own_property(receiver, key, patch)? {
                    Ok(())
                } else {
                    Err(Stop::TYPE_ERROR)
                }
            });
        }
        let desc = indexed::IndexedDescriptor {
            value: Some(value),
            writable: Some(true),
            enumerable: Some(true),
            configurable: Some(true),
            accessor: false,
        };
        if self.define_indexed_property(receiver, key, desc)? {
            return Ok(());
        }
        let own = self.binding_own_property_validated(receiver, key)?;
        if own
            .as_ref()
            .is_some_and(|property| !property.configurable())
            || own.is_none() && !self.heap.is_extensible(*id)?
        {
            return Err(Stop::TYPE_ERROR);
        }
        self.meter_bigint_property_write(key, value, true, true, true)?;
        let accepted = match key {
            PropertyKey::String(units) => self
                .heap
                .define_data_property(*id, units, value, true, true, true)?,
            _ => self.heap.define_symbol_data_property(
                *id,
                key.symbol_key().unwrap(),
                value,
                true,
                true,
                true,
            )?,
        };
        if accepted {
            Ok(())
        } else {
            Err(Stop::TYPE_ERROR)
        }
    }

    /// JSON CreateDataProperty for a String name. The caller pays the entry
    /// debit and passes its remaining JSON byte allowance for temporary work.
    pub(super) fn try_define_own_data_property(
        &mut self,
        receiver: &Value,
        key: &PropertyKey,
        value: &Value,
        max_live_bytes: usize,
    ) -> VmResult<bool> {
        use crate::heap::WritebackWork;

        if let Value::Object(id) = receiver {
            if self.is_guest_proxy(receiver)? {
                let width = encoded_value_width(value);
                let mut remaining = max_live_bytes;
                Self::json_writeback_copy(&mut self.fuel, &mut remaining, &[width])?;
                self.json_usage.reserve_bytes(width)?;
                let result = self.with_proxy_scratch_scope(|vm| {
                    vm.reserve_proxy_scratch(width)?;
                    let patch = proxy_descriptor::ProxyDescriptor {
                        value: Some(value.clone()),
                        writable: Some(true),
                        enumerable: Some(true),
                        configurable: Some(true),
                        ..Default::default()
                    };
                    vm.proxy_define_own_property(*id, key, patch, Some(remaining))
                });
                self.json_usage.release_bytes(width);
                return result;
            }
        }
        if let Value::String(units) = value {
            self.charge_units(units.len())?;
        }
        let PropertyKey::String(name) = key else {
            return Err(invalid_code(
                "JSON CreateDataProperty requires a String key",
            ));
        };
        let Value::Object(id) = receiver else {
            return Ok(false);
        };
        let desc = indexed::IndexedDescriptor {
            value: Some(value),
            writable: Some(true),
            enumerable: Some(true),
            configurable: Some(true),
            accessor: false,
        };
        if let Some(accepted) =
            self.try_define_indexed_property(receiver, key, desc, Self::json_to_number, |vm| {
                let mut remaining = max_live_bytes;
                Self::json_writeback_copy(
                    &mut vm.fuel,
                    &mut remaining,
                    &[crate::heap::Uint8View::PAGE_BYTES],
                )
            })?
        {
            return Ok(accepted);
        }
        let fuel = &mut self.fuel;
        let mut remaining = max_live_bytes;
        self.heap
            .define_writeback_data(*id, name, value, |work| match work {
                WritebackWork::Copies(widths) => {
                    Self::json_writeback_copy(fuel, &mut remaining, widths)
                }
                WritebackWork::OldBigInt(bytes) => Self::debit(fuel, bytes as u64),
                WritebackWork::NewValue => {
                    if let Value::BigInt(payload) = value {
                        Self::debit(fuel, (9 + 2 * name.len() + 2 * (1 + payload.len())) as u64)?;
                    }
                    Ok(())
                }
            })
    }

    pub(super) fn json_writeback_copy(
        fuel: &mut super::FuelAccounting,
        remaining: &mut usize,
        widths: &[usize],
    ) -> VmResult<()> {
        *remaining = remaining
            .checked_sub(widths.iter().sum())
            .ok_or(Stop::Resource("json-live-bytes"))?;
        for width in widths {
            Self::debit(fuel, width.div_ceil(128) as u64)?;
        }
        Ok(())
    }

    /// JSON Delete for an actual holder object and a String name.
    pub(super) fn try_delete_binding_property(
        &mut self,
        receiver: &Value,
        key: &PropertyKey,
        max_live_bytes: usize,
    ) -> VmResult<bool> {
        if self.profile.has_proxy() {
            if let Value::Object(id) = receiver {
                if self.heap.proxy_brand(*id)? == Some(ObjectKind::Proxy) {
                    return self.proxy_delete(*id, key, Some(max_live_bytes));
                }
            }
        }
        let PropertyKey::String(name) = key else {
            return Err(invalid_code("JSON Delete requires a String key"));
        };
        match receiver {
            Value::Object(id) => self.try_delete_json_heap_property(*id, name, max_live_bytes),
            Value::Native(native) => Ok(self.native_own_property(*native, key)?.is_none()),
            _ => Err(invalid_code("JSON Delete requires an object holder")),
        }
    }

    pub(in crate::vm) fn meter_bigint_property_write(
        &mut self,
        key: &PropertyKey,
        value: &Value,
        writable: bool,
        enumerable: bool,
        configurable: bool,
    ) -> VmResult<()> {
        let Value::BigInt(payload) = value else {
            return Ok(());
        };
        let key_width = match key {
            PropertyKey::String(units) => 9 + 2 * units.len(),
            _ => key.symbol_key().unwrap().stored_width(),
        };
        let descriptor = usize::from(!(writable && enumerable && configurable)) * 2;
        self.charge((key_width + descriptor + 2 * (1 + payload.len())) as u64)
    }

    fn write_receiver_data(
        &mut self,
        id: ObjectId,
        key: &PropertyKey,
        value: &Value,
        own: Option<&OwnProperty>,
    ) -> VmResult<bool> {
        if own.is_none() && !self.heap.is_extensible(id)? {
            return Ok(false);
        }
        let enumerable = own.is_none_or(OwnProperty::enumerable);
        let configurable = own.is_none_or(OwnProperty::configurable);
        self.meter_bigint_property_write(key, value, true, enumerable, configurable)?;
        match key {
            PropertyKey::String(key)
                if is_key(key, "length") && self.checked_kind(id)? == ObjectKind::Array =>
            {
                self.try_define_array_length(
                    id,
                    indexed::IndexedDescriptor {
                        value: Some(value),
                        ..Default::default()
                    },
                    Self::number,
                )
            }
            PropertyKey::String(key) => Ok(self.heap.define_data_property(
                id,
                key,
                value,
                true,
                enumerable,
                configurable,
            )?),
            _ => Ok(self.heap.define_symbol_data_property(
                id,
                key.symbol_key().unwrap(),
                value,
                true,
                enumerable,
                configurable,
            )?),
        }
    }

    pub(super) fn delete_binding_property(
        &mut self,
        receiver: &Value,
        key: &PropertyKey,
    ) -> VmResult<()> {
        self.guest_delete(receiver, key)?
            .then_some(())
            .ok_or(Stop::TYPE_ERROR)
    }

    fn guest_delete(&mut self, receiver: &Value, key: &PropertyKey) -> VmResult<bool> {
        if self.profile.has_proxy() {
            if let Value::Object(id) = receiver {
                if self.heap.proxy_brand(*id)? == Some(ObjectKind::Proxy) {
                    return self.proxy_delete(*id, key, None);
                }
            }
        }
        self.validate_dynamic_key(key)?;
        if self.profile.has_guest_symbols()
            && matches!(receiver, Value::Symbol(_) | Value::DynamicSymbol(_))
        {
            // A temporary Symbol wrapper has no own property to delete.
            self.charge_symbol_box(receiver)?;
            return Ok(true);
        }
        if matches!(receiver, Value::BigInt(_)) {
            if self.profile.has_bigint_objects() {
                // A temporary BigInt wrapper has no own properties to delete.
                self.charge(1)?;
                return Ok(true);
            }
            return Err(Stop::UNSUPPORTED);
        }
        if let Some(own) = self.binding_own_property_validated(receiver, key)? {
            if !own.configurable() {
                return Ok(false);
            }
            if matches!(own.into_data(), Some(Value::BigInt(_))) {
                let width = match key {
                    PropertyKey::String(units) => 9 + 2 * units.len(),
                    _ => key.symbol_key().unwrap().stored_width(),
                };
                self.charge(width as u64)?;
            }
        }
        match (receiver, key) {
            (Value::Object(id), key) if key.symbol_key().is_some() => Ok(self
                .heap
                .delete_symbol_property(*id, key.symbol_key().unwrap())?),
            (_, PropertyKey::String(key)) => self.try_delete_string_property(receiver, key),
            _ => Ok(true),
        }
    }

    pub(super) fn binding_in(&mut self, left: &Value, right: &Value) -> VmResult<bool> {
        if !is_object(right) {
            return Err(Stop::TYPE_ERROR);
        }
        let key = self.binding_property_key(left)?;
        self.validate_dynamic_key(&key)?;
        self.charge(1)?;
        if self.profile.has_proxy() {
            return self.guest_has_property(right, &key, true);
        }
        Ok(self.lookup_binding_property(right, &key, true)?.is_some())
    }

    pub(super) fn instance_of(&mut self, left: &Value, right: &Value) -> VmResult<bool> {
        if !is_object(right) {
            return Err(Stop::TYPE_ERROR);
        }
        self.charge(1)?;
        let method =
            self.get_binding_property(right, &self.well_known_key("hasInstance")?, true)?;
        if !matches!(method, Value::Null | Value::Undefined) {
            if !self.is_callable(&method)? {
                return Err(Stop::TYPE_ERROR);
            }
            return Ok(truthy(&self.call(
                right,
                &method,
                std::slice::from_ref(left),
            )?));
        }
        if !self.is_callable(right)? {
            return Err(Stop::TYPE_ERROR);
        }
        self.ordinary_has_instance(right, left)
    }

    fn ordinary_has_instance(&mut self, right: &Value, left: &Value) -> VmResult<bool> {
        if !self.is_callable(right)? {
            return Ok(false);
        }
        if self.profile.has_bound_functions() {
            if let Value::Object(id) = right {
                if let Some(constructible) = self.heap.bound_constructible(*id)? {
                    return self.with_bound_target(*id, constructible, |vm, target| {
                        vm.instance_of(left, target)
                    });
                }
            }
        }
        if !is_object(left) {
            return Ok(false);
        }
        self.charge(1)?;
        let prototype = self.get_binding_property(right, &PropertyKey::from("prototype"), true)?;
        if !is_object(&prototype) {
            return Err(Stop::TYPE_ERROR);
        }
        self.prototype_chain_contains(left, &prototype)
    }

    fn prototype_chain_contains(&mut self, object: &Value, target: &Value) -> VmResult<bool> {
        let mut current = object.clone();
        let mut seen = Vec::new();
        loop {
            let exotic = self.profile.has_proxy()
                && match &current {
                    Value::Object(id) => self.heap.proxy_brand(*id)? == Some(ObjectKind::Proxy),
                    _ => false,
                };
            current = self.next_prototype(&current, &mut seen, true)?;
            if exotic {
                seen.clear();
            }
            if current == Value::Null {
                return Ok(false);
            }
            if seen.contains(&current) {
                return Err(invalid_code("cyclic stored prototype chain"));
            }
            if &current == target {
                return Ok(true);
            }
        }
    }
}
