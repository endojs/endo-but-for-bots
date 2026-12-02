//! Manifest-backed property and prototype operations for the bindings profile.

mod array_iterators;
mod compartments;
pub(super) use compartments::valid_compartment_binding_name;
mod indexed;
mod integrity;
mod library;
mod string_objects;

use std::borrow::Cow;

use pigiron_intrinsic_manifest::{self as manifest, Id, SymbolId};

use crate::{
    compiler::ScriptProfile,
    heap::{ErrorKind, Native, ObjectId, ObjectKind, OwnProperty, Value},
    store::StoreGroup,
};

use super::{
    invalid_code, key_units,
    native::{error_name, index_key, is_key},
    values::truthy,
    Stop, Vm, VmResult,
};

const MAX_PROTOTYPE_DEPTH: usize = 256;

pub(super) enum PropertyKey {
    String(Vec<u16>),
    Symbol(SymbolId),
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
    use ErrorKind::*;
    Value::Native(match id.name() {
        "Map" => Native::Map,
        "Map.prototype.get" => Native::MapGet,
        "Map.prototype.has" => Native::MapHas,
        "Map.prototype.set" => Native::MapSet,
        "Map.prototype.delete" => Native::MapDelete,
        "Uint8Array" => Native::Uint8Array,
        "TypedArray.prototype.subarray" => Native::Uint8ArraySubarray,
        "Object.prototype.toString" => Native::ObjectToString,
        "Object.prototype.valueOf" => Native::ObjectValueOf,
        "Promise" => Native::Promise,
        "Promise.prototype.then" => Native::PromiseThen,
        "Promise.get [@@species]" => Native::PromiseSpecies,
        "Promise.prototype" => Native::PromisePrototype,
        "TypeError" => Native::ErrorConstructor(TypeError),
        "RangeError" => Native::ErrorConstructor(RangeError),
        "ReferenceError" => Native::ErrorConstructor(ReferenceError),
        "SyntaxError" => Native::ErrorConstructor(SyntaxError),
        "TypeError.prototype" => Native::ErrorPrototype(TypeError),
        "RangeError.prototype" => Native::ErrorPrototype(RangeError),
        "ReferenceError.prototype" => Native::ErrorPrototype(ReferenceError),
        "SyntaxError.prototype" => Native::ErrorPrototype(SyntaxError),
        _ => Native::Intrinsic(id),
    })
}

fn manifest_identity(native: Native) -> Option<Id> {
    let name = match native {
        Native::Intrinsic(id) => return Some(id),
        Native::ByteOut { .. } => return None,
        Native::Map => "Map",
        Native::MapGet => "Map.prototype.get",
        Native::MapHas => "Map.prototype.has",
        Native::MapSet => "Map.prototype.set",
        Native::MapDelete => "Map.prototype.delete",
        Native::Uint8Array => "Uint8Array",
        Native::Uint8ArraySubarray => "TypedArray.prototype.subarray",
        Native::ObjectToString => "Object.prototype.toString",
        Native::ObjectValueOf => "Object.prototype.valueOf",
        Native::Promise => "Promise",
        Native::PromiseThen => "Promise.prototype.then",
        Native::PromiseSpecies => "Promise.get [@@species]",
        Native::PromisePrototype => "Promise.prototype",
        Native::ErrorConstructor(kind) => error_name(kind),
        Native::ErrorPrototype(kind) => {
            return manifest::intrinsic(&format!("{}.prototype", error_name(kind)))
        }
    };
    manifest::intrinsic(name)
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

    pub(super) fn manifest_descriptor(&self, id: Id) -> VmResult<&'static manifest::Object> {
        self.profile
            .manifest()
            .object(id)
            .ok_or_else(|| invalid_code("intrinsic is outside the execution manifest"))
    }

    pub(super) fn binding_property_key(&mut self, key: &Value) -> VmResult<PropertyKey> {
        let key = self.primitive(key, true)?;
        match key.as_ref() {
            Value::Symbol(symbol) => Ok(PropertyKey::Symbol(*symbol)),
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

    pub(super) fn binding_prototype(&mut self, object: &Value) -> VmResult<Value> {
        match object {
            Value::Object(id) => {
                if let Some(parent) = self.heap.prototype_override(*id)? {
                    return Ok(match parent {
                        Value::Native(Native::ByteOut { identity, tag }) => {
                            self.endowment_home(identity, tag)?;
                            Value::Native(Native::ByteOut { identity, tag })
                        }
                        Value::Native(native) => {
                            manifest_identity(native).map_or(Value::Native(native), manifest_object)
                        }
                        value => value,
                    });
                }
                self.default_binding_prototype(*id)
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
            ObjectKind::Ordinary if self.heap.compartment_receiver(id)?.is_some() => {
                self.realm_intrinsic("Compartment.prototype")
            }
            ObjectKind::Ordinary => self.realm_intrinsic("Object.prototype"),
            ObjectKind::Array => self.realm_intrinsic("Array.prototype"),
            ObjectKind::ArrayIterator => self.realm_intrinsic("ArrayIteratorPrototype"),
            ObjectKind::String => self.realm_intrinsic("String.prototype"),
            ObjectKind::Map => self.realm_intrinsic("Map.prototype"),
            ObjectKind::ArrayBuffer => self.realm_intrinsic("ArrayBuffer.prototype"),
            ObjectKind::Uint8Array => self.realm_intrinsic("Uint8Array.prototype"),
            ObjectKind::Promise => self.realm_intrinsic("Promise.prototype"),
            ObjectKind::Error(kind) => Value::Native(Native::ErrorPrototype(kind)),
            ObjectKind::Function => {
                let is_async = if self.heap.is_compartment_constructor(id)?
                    || self.heap.resolver_slots(id)?.is_some()
                    || self.heap.promise_callback(id)?.is_some()
                {
                    false
                } else {
                    let closure = self.read_closure(id)?;
                    let program = self.load_closure_program(closure.code)?;
                    program
                        .functions()
                        .get((closure.function - 1) as usize)
                        .ok_or_else(|| invalid_code("missing function for prototype"))?
                        .is_async
                };
                self.realm_intrinsic(if is_async {
                    "AsyncFunction.prototype"
                } else {
                    "Function.prototype"
                })
            }
        })
    }

    pub(super) fn write_binding_prototype(
        &mut self,
        id: ObjectId,
        prototype: &Value,
    ) -> VmResult<()> {
        if self.default_binding_prototype(id)? == *prototype {
            if self.heap.prototype_override(id)?.is_some() {
                self.heap.clear_prototype_override(id)?;
            }
            return Ok(());
        }
        let stored = match prototype {
            Value::Native(Native::ByteOut { identity, tag }) => {
                self.endowment_home(*identity, *tag)?;
                prototype.clone()
            }
            Value::Native(native) => manifest_identity(*native).map_or_else(
                || prototype.clone(),
                |id| Value::Native(Native::Intrinsic(id)),
            ),
            object => object.clone(),
        };
        self.heap.set_prototype_override(id, &stored)?;
        Ok(())
    }

    fn binding_own_property(
        &mut self,
        receiver: &Value,
        key: &PropertyKey,
    ) -> VmResult<Option<OwnProperty>> {
        match receiver {
            Value::Native(native) => {
                let Some(id) = manifest_identity(*native) else {
                    return Ok(None);
                };
                self.manifest_descriptor(id)?;
                let manifest = self.profile.manifest();
                let property = match key {
                    PropertyKey::String(key) => manifest.own_string(id, key),
                    PropertyKey::Symbol(key) => manifest.own_symbol(id, *key),
                };
                Ok(property.map(|own| match own.property {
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
                }))
            }
            Value::Object(id) => {
                let PropertyKey::String(key) = key else {
                    let PropertyKey::Symbol(key) = key else {
                        unreachable!()
                    };
                    return Ok(self.heap.own_symbol_property(*id, *key)?);
                };
                match self.checked_kind(*id)? {
                    ObjectKind::Uint8Array if index_key(key).is_some() => {
                        let value = match index_key(key).flatten() {
                            Some(index) => self.heap.uint8_get(*id, index)?,
                            None => None,
                        };
                        return Ok(value.map(|byte| {
                            descriptor(Value::Number(f64::from(byte)), true, true, true)
                        }));
                    }
                    _ => {}
                }
                Ok(self.heap.own_property(*id, key)?)
            }
            Value::String(units) => Ok(Self::primitive_string_own_property(units, key)),
            _ => Ok(None),
        }
    }

    fn next_prototype(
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
        let mut current = Cow::Borrowed(receiver);
        let mut seen = Vec::new();
        loop {
            if seen.contains(current.as_ref()) {
                return Err(invalid_code("cyclic stored prototype chain"));
            }
            if let Some(property) = self.binding_own_property(&current, key)? {
                return Ok(Some(property));
            }
            // Integer-indexed exotic misses never follow the prototype.
            if let (Value::Object(id), PropertyKey::String(key)) = (current.as_ref(), key) {
                if index_key(key).is_some() && self.checked_kind(*id)? == ObjectKind::Uint8Array {
                    return Ok(None);
                }
            }
            current = Cow::Owned(match current.as_ref() {
                Value::String(_) => {
                    if meter_edges {
                        self.charge(1)?;
                    }
                    let prototype = self.realm_intrinsic("String.prototype");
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
        Ok(self
            .lookup_binding_property(receiver, &PropertyKey::String(key.to_vec()), false)?
            .is_some())
    }

    pub(super) fn get_binding_property(
        &mut self,
        receiver: &Value,
        key: &PropertyKey,
        meter_edges: bool,
    ) -> VmResult<Value> {
        if matches!(receiver, Value::Null | Value::Undefined) {
            return Err(Stop::TYPE_ERROR);
        }
        match self.lookup_binding_property(receiver, key, meter_edges)? {
            None | Some(OwnProperty::Accessor { get: None, .. }) => Ok(Value::Undefined),
            Some(OwnProperty::Accessor { get: Some(get), .. }) => {
                self.invoke_getter(receiver, &get)
            }
            Some(property) => property
                .into_data()
                .ok_or_else(|| invalid_code("invalid data descriptor")),
        }
    }

    pub(super) fn set_binding_property(
        &mut self,
        receiver: &Value,
        key: &PropertyKey,
        value: &Value,
    ) -> VmResult<()> {
        if let (Value::Object(id), PropertyKey::String(key)) = (receiver, key) {
            if self.checked_kind(*id)? == ObjectKind::Uint8Array && index_key(key).is_some() {
                return self.set_legacy_property(receiver, key, value);
            }
        }
        match self.lookup_binding_property(receiver, key, false)? {
            Some(OwnProperty::Accessor { set: Some(set), .. }) => {
                if !self.is_callable(&set)? {
                    return Err(invalid_code("accessor setter is not callable"));
                }
                self.call(receiver, &set, std::slice::from_ref(value))?;
                return Ok(());
            }
            Some(property) if !property.writable() => return Err(Stop::TYPE_ERROR),
            _ => {}
        };
        let Value::Object(id) = receiver else {
            return Err(Stop::TYPE_ERROR);
        };
        let own = self.binding_own_property(receiver, key)?;
        if own.is_none() && !self.heap.is_extensible(*id)? {
            return Err(Stop::TYPE_ERROR);
        }
        let enumerable = own.as_ref().is_none_or(OwnProperty::enumerable);
        let configurable = own.as_ref().is_none_or(OwnProperty::configurable);
        let accepted = match key {
            PropertyKey::String(key)
                if is_key(key, "length") && self.checked_kind(*id)? == ObjectKind::Array =>
            {
                self.define_array_length(
                    *id,
                    indexed::IndexedDescriptor {
                        value: Some(value),
                        ..Default::default()
                    },
                )?;
                true
            }
            PropertyKey::String(key) => {
                self.heap
                    .define_data_property(*id, key, value, true, enumerable, configurable)?
            }
            PropertyKey::Symbol(key) => self.heap.define_symbol_data_property(
                *id,
                *key,
                value,
                true,
                enumerable,
                configurable,
            )?,
        };
        if accepted {
            Ok(())
        } else {
            Err(Stop::TYPE_ERROR)
        }
    }

    pub(super) fn delete_binding_property(
        &mut self,
        receiver: &Value,
        key: &PropertyKey,
    ) -> VmResult<()> {
        if self
            .binding_own_property(receiver, key)?
            .is_some_and(|own| !own.configurable())
        {
            return Err(Stop::TYPE_ERROR);
        }
        match (receiver, key) {
            (Value::Object(id), PropertyKey::Symbol(key)) => {
                if !self.heap.delete_symbol_property(*id, *key)? {
                    return Err(Stop::TYPE_ERROR);
                }
                Ok(())
            }
            (_, PropertyKey::String(key)) => self.delete_property(receiver, key),
            _ => Ok(()),
        }
    }

    pub(super) fn binding_in(&mut self, left: &Value, right: &Value) -> VmResult<bool> {
        if !is_object(right) {
            return Err(Stop::TYPE_ERROR);
        }
        let key = self.binding_property_key(left)?;
        self.charge(1)?;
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
        if !self.is_callable(right)? || !is_object(left) {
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
            current = self.next_prototype(&current, &mut seen, true)?;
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
