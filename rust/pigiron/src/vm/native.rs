use pigiron_intrinsic_manifest as manifest;

use crate::{
    heap::{BoxedScalarData, ErrorKind, Native, ObjectId, ObjectKind, Uint8View, Value},
    store::{Output, StoreGroup},
};

use super::{
    global_identity_key, immutable_global, invalid_code, key_units, read_point, GuestError, Stop,
    Vm, VmResult,
};

const LEGACY_MAX_VIEW_BYTES: u32 = 65_536;
const LARGE_MAX_VIEW_BYTES: u32 = 104_857_600;
const MAX_INITIALIZER_VALUES: u32 = 1_048_576;
const MAX_OUTPUT_BYTES: u32 = 65_536;
const MAX_OUTPUT_RECORDS: u32 = 1_024;
const MAX_INITIALIZER_STRING_UNITS: usize = 1 << 20;

pub(super) fn is_key(key: &[u16], name: &str) -> bool {
    name.encode_utf16().eq(key.iter().copied())
}

pub(super) fn index_key_for_profile(
    key: &[u16],
    profile: crate::compiler::ScriptProfile,
) -> Option<Option<u32>> {
    // A canonical binary64 spelling has at most 17 significant digits.
    // The fixed form and scientific notation used by decimal both fit here.
    if key.len() > 64 {
        return None;
    }
    let text = String::from_utf16(key).ok()?;
    if text == "-0" {
        return Some(None);
    }
    let number = match text.as_str() {
        "NaN" => f64::NAN,
        "Infinity" => f64::INFINITY,
        "-Infinity" => f64::NEG_INFINITY,
        _ => text.parse::<f64>().ok()?,
    };
    if crate::number::decimal(number, profile) != text {
        return None;
    }
    Some(
        (number >= 0.0 && number <= f64::from(u32::MAX) && number.fract() == 0.0)
            .then_some(number as u32),
    )
}

pub(super) fn argument(args: &[Value], index: usize) -> &Value {
    args.get(index).unwrap_or(&Value::Undefined)
}

pub(super) fn integer_or_infinity(number: f64) -> f64 {
    if number.is_nan() {
        0.0
    } else {
        number.trunc()
    }
}

pub(super) fn relative_index(number: f64, length: u32) -> u32 {
    let number = integer_or_infinity(number);
    let length = f64::from(length);
    if number < 0.0 {
        (length + number).max(0.0) as u32
    } else {
        number.min(length) as u32
    }
}

pub(super) fn byte(number: f64) -> u8 {
    if number.is_finite() {
        number.trunc().rem_euclid(256.0) as u8
    } else {
        0
    }
}

// Instance kinds determine their fixed intrinsic prototype chains.
pub(super) fn default_prototype_edges(kind: ObjectKind) -> u64 {
    match kind {
        ObjectKind::Ordinary | ObjectKind::Arguments => 1,
        ObjectKind::Array
        | ObjectKind::Map
        | ObjectKind::WeakMap
        | ObjectKind::WeakSet
        | ObjectKind::FinalizationRegistry
        | ObjectKind::Set
        | ObjectKind::String
        | ObjectKind::BooleanWrapper
        | ObjectKind::NumberWrapper
        | ObjectKind::SymbolWrapper
        | ObjectKind::BigIntWrapper
        | ObjectKind::ArrayBuffer
        | ObjectKind::Function
        | ObjectKind::ProxyRevoker
        | ObjectKind::Promise
        | ObjectKind::RegExp => 2,
        ObjectKind::Uint8Array
        | ObjectKind::Error(_)
        | ObjectKind::ArrayIterator
        | ObjectKind::MapIterator
        | ObjectKind::SetIterator
        | ObjectKind::StringIterator
        | ObjectKind::Generator => 3,
        ObjectKind::Proxy => unreachable!("Proxy has no ordinary prototype chain"),
    }
}

pub(super) fn native_prototype_edges(native: Native) -> u64 {
    match native {
        Native::PromisePrototype => 1,
        Native::ErrorPrototype(_) => 2,
        _ => 2,
    }
}

// In this slice, non-Promise built-in constructors cannot publish or call a
// species capability executor. Represent it only as a constructor argument.
enum ConstructorArgument<'a> {
    Guest(&'a [Value]),
    CapabilityExecutor,
}

impl<G: StoreGroup> Vm<'_, G> {
    pub(super) fn charge_prototype_edges(&mut self, edges: u64) -> VmResult<()> {
        for _ in 0..edges {
            self.charge(1)?;
        }
        Ok(())
    }

    pub(super) fn get_property(&mut self, receiver: &Value, key: &[u16]) -> VmResult<Value> {
        self.get_property_with_edges(receiver, key, false)
    }

    pub(super) fn get_property_with_edges(
        &mut self,
        receiver: &Value,
        key: &[u16],
        meter_edges: bool,
    ) -> VmResult<Value> {
        if self.profile.has_bindings() {
            return self.get_binding_property(
                receiver,
                &super::realm::PropertyKey::String(key.to_vec()),
                meter_edges,
            );
        }
        let Value::Object(id) = receiver else {
            return Ok(match receiver {
                Value::Undefined | Value::Null => return Err(Stop::TYPE_ERROR),
                Value::String(units) if is_key(key, "length") => Value::Number(units.len() as f64),
                Value::Native(native) => {
                    return self.get_native_property(*native, key, meter_edges);
                }
                Value::String(units) => index_key_for_profile(key, self.profile)
                    .flatten()
                    .and_then(|index| units.get(index as usize))
                    .map_or(Value::Undefined, |unit| Value::String(vec![*unit])),
                _ => Value::Undefined,
            });
        };
        let kind = self.checked_kind(*id)?;
        if kind == ObjectKind::Uint8Array {
            if let Some(index) = index_key_for_profile(key, self.profile) {
                let Some(index) = index else {
                    return Ok(Value::Undefined);
                };
                return Ok(self
                    .heap
                    .uint8_get(*id, index)?
                    .map_or(Value::Undefined, |byte| Value::Number(f64::from(byte))));
            }
        }
        if self.profile.has_promises() {
            if let Some(getter) = self.heap.property_getter(*id, key)? {
                return self.invoke_getter(receiver, &getter);
            }
        }
        if self.heap.has_property(*id, key)? {
            return Ok(self.heap.get_property(*id, key)?);
        }
        if let Some(prototype) = match kind {
            ObjectKind::Promise => Some(Native::PromisePrototype),
            ObjectKind::Error(kind) => Some(Native::ErrorPrototype(kind)),
            _ => None,
        } {
            if meter_edges {
                self.charge(1)?;
            }
            return self.get_native_property(prototype, key, meter_edges);
        }
        if kind == ObjectKind::Function && self.profile.has_promises() {
            let length = is_key(key, "length");
            if length || is_key(key, "name") {
                let resolver = self.heap.resolver_slots(*id)?;
                if resolver.is_some_and(|slots| slots.has_own_metadata(length)) {
                    return Ok(if length {
                        Value::Number(1.0)
                    } else {
                        Value::from("")
                    });
                }
                if resolver.is_some() || self.profile.has_async() {
                    if meter_edges {
                        self.charge_prototype_edges(default_prototype_edges(kind))?;
                    }
                    // Deleting the own descriptor reveals Function.prototype's defaults.
                    return Ok(if length {
                        Value::Number(0.0)
                    } else {
                        Value::from("")
                    });
                }
            }
        }
        if meter_edges {
            self.charge_prototype_edges(default_prototype_edges(kind))?;
        }
        match kind {
            _ if is_key(key, "toString") => Ok(Value::Native(Native::ObjectToString)),
            _ if is_key(key, "valueOf") => Ok(Value::Native(Native::ObjectValueOf)),
            ObjectKind::Map if is_key(key, "size") => {
                Ok(Value::Number(self.heap.map_size(*id)? as f64))
            }
            ObjectKind::Map if is_key(key, "get") => Ok(Value::Native(Native::MapGet)),
            ObjectKind::Map if is_key(key, "has") => Ok(Value::Native(Native::MapHas)),
            ObjectKind::Map if is_key(key, "set") => Ok(Value::Native(Native::MapSet)),
            ObjectKind::Map if is_key(key, "delete") => Ok(Value::Native(Native::MapDelete)),
            ObjectKind::Uint8Array if is_key(key, "subarray") => {
                Ok(Value::Native(Native::Uint8ArraySubarray))
            }
            ObjectKind::Uint8Array => {
                let view = self.heap.uint8_view(*id)?;
                Ok(if is_key(key, "length") || is_key(key, "byteLength") {
                    Value::Number(f64::from(view.length))
                } else if is_key(key, "byteOffset") {
                    Value::Number(f64::from(view.offset))
                } else if is_key(key, "buffer") {
                    Value::Object(view.buffer)
                } else {
                    Value::Undefined
                })
            }
            ObjectKind::ArrayBuffer if is_key(key, "byteLength") => {
                Ok(Value::Number(f64::from(self.heap.buffer_length(*id)?)))
            }
            _ => Ok(Value::Undefined),
        }
    }

    pub(super) fn invoke_getter(&mut self, receiver: &Value, getter: &Value) -> VmResult<Value> {
        if matches!(getter, Value::Undefined) {
            return Ok(Value::Undefined);
        }
        if !self.is_callable(getter)? {
            return Err(invalid_code("accessor getter is not callable"));
        }
        self.call(receiver, getter, &[])
    }

    pub(super) fn checked_kind(&mut self, id: ObjectId) -> VmResult<ObjectKind> {
        let kind = self.heap.kind(id)?;
        if kind == ObjectKind::BigIntWrapper && !self.profile.has_bigint_objects() {
            return Err(invalid_code(
                "BigInt wrapper requires the BigInt objects profile",
            ));
        }
        if self.profile == crate::compiler::ScriptProfile::Core
            && matches!(kind, ObjectKind::Promise | ObjectKind::Error(_))
        {
            return Err(invalid_code("heap object requires the Promise profile"));
        }
        Ok(kind)
    }

    pub(super) fn check_native(&self, native: Native) -> VmResult<()> {
        if let Some(id) = native.manifest_id() {
            if !self.profile.has_bindings()
                || self.profile.manifest().intrinsic(id.name()).is_none()
            {
                return Err(invalid_code("intrinsic is outside the execution manifest"));
            }
        }
        if self.profile == crate::compiler::ScriptProfile::Core
            && matches!(
                native,
                Native::Promise
                    | Native::PromiseThen
                    | Native::PromiseSpecies
                    | Native::PromisePrototype
                    | Native::ErrorConstructor(_)
                    | Native::ErrorPrototype(_)
            )
        {
            return Err(invalid_code("intrinsic requires the Promise profile"));
        }
        Ok(())
    }

    fn get_native_property(
        &mut self,
        native: Native,
        key: &[u16],
        meter_edges: bool,
    ) -> VmResult<Value> {
        self.check_native(native)?;
        let property = match native {
            Native::Promise if is_key(key, "prototype") => Value::Native(Native::PromisePrototype),
            Native::Promise if is_key(key, "length") => Value::Number(1.0),
            Native::Promise if is_key(key, "name") => Value::from("Promise"),
            Native::PromisePrototype if is_key(key, "then") => Value::Native(Native::PromiseThen),
            Native::PromisePrototype if is_key(key, "constructor") => {
                Value::Native(Native::Promise)
            }
            Native::PromiseThen if is_key(key, "length") => Value::Number(2.0),
            Native::PromiseThen if is_key(key, "name") => Value::from("then"),
            Native::ErrorConstructor(kind) if is_key(key, "prototype") => {
                Value::Native(Native::ErrorPrototype(kind))
            }
            Native::ErrorConstructor(kind) | Native::ErrorPrototype(kind)
                if is_key(key, "name") =>
            {
                Value::from(kind.name())
            }
            Native::ErrorPrototype(kind) if is_key(key, "constructor") => {
                Value::Native(Native::ErrorConstructor(kind))
            }
            Native::ErrorPrototype(_) if is_key(key, "message") => Value::from(""),
            _ => {
                if meter_edges {
                    self.charge_prototype_edges(native_prototype_edges(native))?;
                }
                if is_key(key, "toString") {
                    Value::Native(Native::ObjectToString)
                } else if is_key(key, "valueOf") {
                    Value::Native(Native::ObjectValueOf)
                } else {
                    Value::Undefined
                }
            }
        };
        Ok(property)
    }

    pub(super) fn guest_error_object(&mut self, error: GuestError) -> VmResult<Value> {
        let kind = match error {
            GuestError::TypeError => ErrorKind::TypeError,
            GuestError::ReferenceError => ErrorKind::ReferenceError,
            GuestError::RangeError => ErrorKind::RangeError,
            GuestError::SyntaxError => ErrorKind::SyntaxError,
            GuestError::Unsupported => return Err(Stop::UNSUPPORTED),
        };
        Ok(Value::Object(self.heap.allocate(ObjectKind::Error(kind))?))
    }

    fn construct_error(&mut self, kind: ErrorKind, message: &Value) -> VmResult<Value> {
        let id = self.heap.allocate(ObjectKind::Error(kind))?;
        if !matches!(message, Value::Undefined) {
            let message = self.primitive(message, true)?;
            let units = self.string(&message)?;
            self.heap
                .set_property(id, &key_units("message"), &Value::String(units))?;
        }
        Ok(Value::Object(id))
    }

    pub(super) fn run_non_intrinsic_species(&mut self, species: &Value) -> VmResult<()> {
        self.construct_with_argument(species, species, ConstructorArgument::CapabilityExecutor)?;
        Ok(())
    }

    pub(super) fn try_delete_json_heap_property(
        &mut self,
        id: ObjectId,
        key: &[u16],
        mut max_live_bytes: usize,
    ) -> VmResult<bool> {
        use crate::heap::WritebackWork;

        self.delete_heap_property_with(id, key, |vm| {
            let fuel = &mut vm.fuel;
            vm.heap.delete_writeback_data(id, key, |work| match work {
                WritebackWork::Copies(widths) => {
                    Self::json_writeback_copy(fuel, &mut max_live_bytes, widths)
                }
                WritebackWork::OldBigInt(bytes) => Self::debit(fuel, bytes as u64),
                WritebackWork::NewValue => {
                    Err(invalid_code("Delete cannot write a replacement value"))
                }
            })
        })
    }

    fn delete_heap_property_with(
        &mut self,
        id: ObjectId,
        key: &[u16],
        delete: impl FnOnce(&mut Self) -> VmResult<bool>,
    ) -> VmResult<bool> {
        let allowed = match self.checked_kind(id)? {
            ObjectKind::Array if is_key(key, "length") => false,
            ObjectKind::Uint8Array if index_key_for_profile(key, self.profile).is_some() => {
                match index_key_for_profile(key, self.profile).flatten() {
                    Some(index) => index >= self.heap.uint8_length(id)?,
                    None => true,
                }
            }
            _ if immutable_global(key)
                && read_point(self.heap.group(), global_identity_key(id), 1)?.is_some() =>
            {
                false
            }
            ObjectKind::Function
                if self.profile.has_promises()
                    && (is_key(key, "length") || is_key(key, "name")) =>
            {
                let resolver = self.heap.resolver_slots(id)?;
                let deleted = delete(self)?;
                if deleted {
                    if let Some(slots) = resolver {
                        self.heap.mark_resolver_metadata_deleted(
                            id,
                            slots,
                            is_key(key, "length"),
                        )?;
                    }
                }
                deleted
            }
            _ => delete(self)?,
        };
        Ok(allowed)
    }

    pub(super) fn delete_property(&mut self, receiver: &Value, key: &[u16]) -> VmResult<()> {
        if self.profile.has_proxy() {
            if let Value::Object(id) = receiver {
                if self.heap.proxy_brand(*id)? == Some(ObjectKind::Proxy) {
                    return self.delete_binding_property(
                        receiver,
                        &super::realm::PropertyKey::String(key.to_vec()),
                    );
                }
            }
        }
        self.try_delete_string_property(receiver, key)?
            .then_some(())
            .ok_or(Stop::TYPE_ERROR)
    }

    pub(super) fn try_delete_string_property(
        &mut self,
        receiver: &Value,
        key: &[u16],
    ) -> VmResult<bool> {
        Ok(match receiver {
            Value::Object(id) => self.delete_heap_property_with(*id, key, |vm| {
                Ok(vm.heap.delete_property(*id, key)?)
            })?,
            Value::Native(native) => {
                self.check_native(*native)?;
                !match native {
                    Native::Promise | Native::ErrorConstructor(_) => {
                        ["prototype", "name", "length"]
                            .iter()
                            .any(|name| is_key(key, name))
                    }
                    Native::PromisePrototype => {
                        ["constructor", "then"].iter().any(|name| is_key(key, name))
                    }
                    Native::PromiseThen => ["name", "length"].iter().any(|name| is_key(key, name)),
                    Native::ErrorPrototype(_) => ["constructor", "name", "message"]
                        .iter()
                        .any(|name| is_key(key, name)),
                    _ => false,
                }
            }
            Value::String(units) => {
                !is_key(key, "length")
                    && index_key_for_profile(key, self.profile)
                        .flatten()
                        .is_none_or(|index| (index as usize) >= units.len())
            }
            Value::Null | Value::Undefined => false,
            _ => true,
        })
    }

    pub(super) fn set_property(
        &mut self,
        receiver: &Value,
        key: &[u16],
        value: &Value,
    ) -> VmResult<()> {
        if self.profile.has_bindings() {
            return self.set_binding_property(
                receiver,
                &super::realm::PropertyKey::String(key.to_vec()),
                value,
            );
        }
        self.set_legacy_property(receiver, key, value)
    }

    pub(super) fn set_legacy_property(
        &mut self,
        receiver: &Value,
        key: &[u16],
        value: &Value,
    ) -> VmResult<()> {
        let Value::Object(id) = receiver else {
            return Err(Stop::TYPE_ERROR);
        };
        if immutable_global(key)
            && read_point(self.heap.group(), global_identity_key(*id), 1)?.is_some()
        {
            return Err(Stop::TYPE_ERROR);
        }
        if self.profile.has_promises() {
            if let Some(setter) = self.heap.property_setter(*id, key)? {
                if matches!(setter, Value::Undefined) {
                    return Err(Stop::TYPE_ERROR);
                }
                if !self.is_callable(&setter)? {
                    return Err(invalid_code("accessor setter is not callable"));
                }
                self.call(receiver, &setter, std::slice::from_ref(value))?;
                return Ok(());
            }
        }
        match self.checked_kind(*id)? {
            ObjectKind::Function
                if self.profile.has_promises()
                    && (is_key(key, "length") || is_key(key, "name"))
                    && !self.heap.has_property(*id, key)?
                    && (self.profile.has_async() || self.heap.resolver_slots(*id)?.is_some()) =>
            {
                Err(Stop::TYPE_ERROR)
            }
            ObjectKind::Map if is_key(key, "size") => Err(Stop::TYPE_ERROR),
            ObjectKind::Uint8Array => {
                if let Some(index) = index_key_for_profile(key, self.profile) {
                    let byte = byte(self.number(value)?);
                    if let Some(index) = index {
                        self.heap.uint8_set(*id, index, byte)?;
                    }
                    return Ok(());
                }
                if ["length", "byteLength", "byteOffset", "buffer"]
                    .iter()
                    .any(|name| is_key(key, name))
                {
                    return Err(Stop::TYPE_ERROR);
                }
                Ok(self.heap.set_property(*id, key, value)?)
            }
            ObjectKind::Array if is_key(key, "length") => {
                let length = self.number(value)?;
                if length < 0.0 || length > f64::from(u32::MAX) || length.fract() != 0.0 {
                    return Err(Stop::RANGE_ERROR);
                }
                let old = self.heap.get_property(*id, key)?;
                if matches!(old, Value::Number(old) if old > length) {
                    return Err(Stop::UNSUPPORTED);
                }
                Ok(self.heap.set_property(*id, key, &Value::Number(length))?)
            }
            _ => Ok(self.heap.set_property(*id, key, value)?),
        }
    }

    pub(super) fn call(
        &mut self,
        receiver: &Value,
        callee: &Value,
        args: &[Value],
    ) -> VmResult<Value> {
        if let Value::Object(id) = callee {
            if self.profile.has_proxy() {
                match self.heap.proxy_brand(*id)? {
                    Some(ObjectKind::Proxy) => {
                        if !self.is_callable(callee)? {
                            return Err(Stop::TYPE_ERROR);
                        }
                        return self.call_proxy(*id, receiver, args);
                    }
                    Some(ObjectKind::ProxyRevoker) => return self.call_proxy_revoker(*id),
                    _ => {}
                }
            }
            if self.checked_kind(*id)? == ObjectKind::Function {
                if self.profile.has_promise_combinators() && self.heap.is_combinator_element(*id)? {
                    return self.with_call_depth(|vm| {
                        vm.charge(1)?;
                        vm.call_promise_combinator_element(*id, argument(args, 0))
                    });
                }
                if self.profile.has_object_methods() && self.heap.is_method_function(*id)? {
                    return self.call_function(*id, receiver, args);
                }
                if self.profile.has_bound_functions() {
                    if let Some(constructible) = self.heap.bound_constructible(*id)? {
                        return self.dispatch_bound(*id, constructible, args, None);
                    }
                }
                if self.profile.has_promise_methods() && self.heap.is_finally_function(*id)? {
                    return self.with_call_depth(|vm| {
                        vm.charge(1)?;
                        vm.call_promise_finally_function(*id, argument(args, 0))
                    });
                }
                if self.profile.has_bindings() && self.heap.is_compartment_constructor(*id)? {
                    return self.with_call_depth(|vm| {
                        vm.charge(1)?;
                        Err(Stop::TYPE_ERROR)
                    });
                }
                if self.profile.has_promises() {
                    if let Some(slots) = self.heap.resolver_slots(*id)? {
                        return self.dispatch_resolver(slots, argument(args, 0));
                    }
                }
                if let Some(callback) = self.heap.promise_callback(*id)? {
                    return self.with_call_depth(|vm| {
                        vm.charge(1)?;
                        vm.call_promise_callback(*id, callback, args)
                    });
                }
                return self.call_function(*id, receiver, args);
            }
        }
        let Value::Native(native) = callee else {
            return Err(Stop::TYPE_ERROR);
        };
        if self.profile.has_promises() {
            return self.with_call_depth(|vm| vm.call_native(native, receiver, args));
        }
        self.call_native(native, receiver, args)
    }

    fn call_native(
        &mut self,
        native: &Native,
        receiver: &Value,
        args: &[Value],
    ) -> VmResult<Value> {
        self.check_native(*native)?;
        self.charge(1)?;
        if self.profile.supports_native_errors() {
            if let Some(kind) = native.error_constructor_kind(self.profile) {
                return self.construct_native_error(kind, &Value::Native(*native), args);
            }
        }
        match native {
            Native::Intrinsic(_) | Native::AdditionalIntrinsic(_) => {
                let id = native.manifest_id().expect("manifest intrinsic");
                if self.profile.has_exact_math() {
                    if let Some(operation) = super::math::MathOperation::from_name(id.name()) {
                        if self.manifest_descriptor(id)?.call != manifest::Dispatch::Native {
                            return Err(Stop::TYPE_ERROR);
                        }
                        return self.call_exact_math(operation, args);
                    }
                }
                self.call_manifest(id, receiver, args)
            }
            Native::ObjectToString => self.object_to_string(receiver),
            Native::ObjectValueOf if self.profile.has_boxed_scalars() => {
                self.box_iteration_receiver(receiver)
            }
            Native::ObjectValueOf => match receiver {
                Value::Object(_) | Value::Native(_) => Ok(receiver.clone()),
                Value::String(units) if self.profile.has_bindings() => self.box_string(units),
                Value::Symbol(_) | Value::DynamicSymbol(_) if self.profile.has_guest_symbols() => {
                    self.box_symbol(receiver)
                }
                Value::Null | Value::Undefined => Err(Stop::TYPE_ERROR),
                _ => Err(Stop::UNSUPPORTED),
            },
            Native::Map
            | Native::Uint8Array
            | Native::Promise
            | Native::PromisePrototype
            | Native::ErrorPrototype(_) => Err(Stop::TYPE_ERROR),
            Native::PromiseThen => self.promise_then(receiver, args),
            Native::PromiseSpecies => Ok(receiver.clone()),
            Native::ErrorConstructor(kind) => self.construct_error(*kind, argument(args, 0)),
            Native::MapGet | Native::MapHas | Native::MapSet | Native::MapDelete => {
                let Value::Object(id) = receiver else {
                    return Err(Stop::TYPE_ERROR);
                };
                if self.heap.kind(*id)? != ObjectKind::Map {
                    return Err(Stop::TYPE_ERROR);
                }
                let key = argument(args, 0);
                if let Value::String(units) = key {
                    self.charge_units(units.len())?;
                }
                if let Value::DynamicSymbol(symbol) = key {
                    self.validate_dynamic_symbol(*symbol)?;
                }
                if self.profile.supports_bigint_primitive() {
                    use crate::heap::{MapOp, MapWorkError};
                    let op = match native {
                        Native::MapGet => MapOp::Get,
                        Native::MapHas => MapOp::Has,
                        Native::MapSet => MapOp::Set,
                        Native::MapDelete => MapOp::Delete,
                        _ => unreachable!(),
                    };
                    let fuel = &mut self.fuel;
                    return self
                        .heap
                        .metered_map(op, *id, key, argument(args, 1), &mut |work| {
                            Self::debit(fuel, work).is_ok()
                        })
                        .map_err(|error| match error {
                            MapWorkError::Store(error) => Stop::Store(error),
                            MapWorkError::Fuel => Stop::Fuel,
                        });
                }
                match native {
                    Native::MapGet => Ok(self.heap.map_get(*id, key)?),
                    Native::MapHas => Ok(Value::Bool(self.heap.map_has(*id, key)?)),
                    Native::MapSet => {
                        self.heap.map_set(*id, key, argument(args, 1))?;
                        Ok(receiver.clone())
                    }
                    Native::MapDelete => Ok(Value::Bool(self.heap.map_delete(*id, key)?)),
                    _ => unreachable!(),
                }
            }
            Native::Uint8ArraySubarray => {
                let Value::Object(id) = receiver else {
                    return Err(Stop::TYPE_ERROR);
                };
                if self.heap.kind(*id)? != ObjectKind::Uint8Array {
                    return Err(Stop::TYPE_ERROR);
                }
                let length = self.heap.uint8_length(*id)?;
                let start = relative_index(self.number(argument(args, 0))?, length);
                let end = match argument(args, 1) {
                    Value::Undefined => length,
                    value => relative_index(self.number(value)?, length),
                }
                .max(start);
                Ok(Value::Object(self.heap.uint8_subarray(*id, start, end)?))
            }
            Native::ByteOut { identity, tag } => {
                if self.profile.has_promises() {
                    self.endowment_home(*identity, *tag)?;
                }
                let [Value::Object(id)] = args else {
                    return Err(Stop::TYPE_ERROR);
                };
                if self.heap.kind(*id)? != ObjectKind::Uint8Array {
                    return Err(Stop::TYPE_ERROR);
                }
                let length = self.heap.uint8_length(*id)?;
                let Some(total_bytes) = self.output_bytes.checked_add(length) else {
                    return Err(Stop::Resource("output-bytes"));
                };
                if total_bytes > MAX_OUTPUT_BYTES {
                    return Err(Stop::Resource("output-bytes"));
                }
                if self.output_records == MAX_OUTPUT_RECORDS {
                    return Err(Stop::Resource("output-records"));
                }
                self.charge_units(length as usize)?;
                let payload = self.heap.uint8_bytes(*id)?;
                self.heap
                    .group()
                    .stage(&[], &[Output { tag: *tag, payload }])?;
                self.output_bytes = total_bytes;
                self.output_records += 1;
                Ok(Value::Undefined)
            }
        }
    }

    fn object_to_string(&mut self, receiver: &Value) -> VmResult<Value> {
        if self.profile.has_boxed_scalars() && !matches!(receiver, Value::Null | Value::Undefined) {
            let object = self.box_iteration_receiver(receiver)?;
            let default = self.object_default_tag(&object)?;
            return Ok(self
                .object_custom_tag(&object)?
                .unwrap_or_else(|| Value::from(default)));
        }
        if self.profile.has_guest_symbols()
            && matches!(receiver, Value::Symbol(_) | Value::DynamicSymbol(_))
        {
            let boxed = self.box_symbol(receiver)?;
            return self.object_to_string(&boxed);
        }
        if self.profile.has_bindings() && matches!(receiver, Value::Object(_) | Value::Native(_)) {
            if let Some(value) = self.object_custom_tag(receiver)? {
                return Ok(value);
            }
        }
        self.object_default_tag(receiver).map(Value::from)
    }

    fn object_custom_tag(&mut self, receiver: &Value) -> VmResult<Option<Value>> {
        let key = self.well_known_key("toStringTag")?;
        if let Value::String(tag) = self.get_binding_property(receiver, &key, false)? {
            let length = tag.len() + "[object ]".len();
            if length > super::MAX_STRING_UNITS {
                return Err(Stop::Resource("string-code-units"));
            }
            self.charge_units(length)?;
            let mut string = key_units("[object ");
            string.extend(tag);
            string.push(u16::from(b']'));
            return Ok(Some(Value::String(string)));
        }
        Ok(None)
    }

    fn object_default_tag(&mut self, receiver: &Value) -> VmResult<&'static str> {
        if let Some(data) = self.intrinsic_scalar_data(receiver) {
            return Ok(match data {
                BoxedScalarData::Boolean(_) => "[object Boolean]",
                BoxedScalarData::Number(_) => "[object Number]",
            });
        }
        Ok(match receiver {
            Value::Undefined => "[object Undefined]",
            Value::Null => "[object Null]",
            Value::Bool(_) => "[object Boolean]",
            Value::Number(_) => "[object Number]",
            Value::BigInt(_) => return Err(Stop::UNSUPPORTED),
            Value::String(_) => "[object String]",
            Value::Symbol(_) | Value::DynamicSymbol(_) => "[object Symbol]",
            value
                if self.profile.has_bindings()
                    && *value == self.realm_intrinsic("String.prototype") =>
            {
                "[object String]"
            }
            Value::Native(native)
                if self.profile.has_bindings() && native.is_callable(self.profile) =>
            {
                "[object Function]"
            }
            Value::Native(_) if self.profile.has_bindings() => "[object Object]",
            Value::Native(_) => return Err(Stop::UNSUPPORTED),
            Value::Object(id)
                if self.profile.has_proxy()
                    && self.heap.proxy_brand(*id)? == Some(ObjectKind::Proxy) =>
            {
                if self.array_brand(receiver)? {
                    "[object Array]"
                } else if self.is_callable(receiver)? {
                    "[object Function]"
                } else {
                    "[object Object]"
                }
            }
            Value::Object(id) => match self.heap.kind(*id)? {
                ObjectKind::Ordinary
                | ObjectKind::SymbolWrapper
                | ObjectKind::BigIntWrapper
                | ObjectKind::ArrayIterator
                | ObjectKind::MapIterator
                | ObjectKind::WeakMap
                | ObjectKind::WeakSet
                | ObjectKind::FinalizationRegistry
                | ObjectKind::Set
                | ObjectKind::SetIterator
                | ObjectKind::StringIterator
                | ObjectKind::Generator => "[object Object]",
                ObjectKind::Arguments => "[object Arguments]",
                ObjectKind::RegExp => "[object RegExp]",
                ObjectKind::Promise => "[object Promise]",
                ObjectKind::Error(_) => "[object Error]",
                ObjectKind::Map => "[object Map]",
                ObjectKind::String => "[object String]",
                ObjectKind::BooleanWrapper => "[object Boolean]",
                ObjectKind::NumberWrapper => "[object Number]",
                ObjectKind::ArrayBuffer => "[object ArrayBuffer]",
                ObjectKind::Array if self.profile.has_bindings() => "[object Array]",
                ObjectKind::Uint8Array if self.profile.has_bindings() => "[object Uint8Array]",
                ObjectKind::ProxyRevoker => "[object Function]",
                ObjectKind::Proxy => return Err(Stop::UNSUPPORTED),
                ObjectKind::Function if self.profile.has_bindings() => "[object Function]",
                ObjectKind::Array | ObjectKind::Uint8Array | ObjectKind::Function => {
                    return Err(Stop::UNSUPPORTED);
                }
            },
        })
    }

    pub(in crate::vm) fn distinct_native_target(&self, callee: &Value, new_target: &Value) -> bool {
        self.profile.supports_derived_classes()
            && !super::new_target::same_target(callee, new_target)
    }

    pub(in crate::vm) fn native_allocation_prototype(
        &mut self,
        new_target: &Value,
        fallback: &str,
    ) -> VmResult<Value> {
        self.charge(1)?;
        let prototype = self.get_property_with_edges(new_target, &key_units("prototype"), true)?;
        Ok(match prototype {
            Value::Object(_) | Value::Native(_) => prototype,
            _ => {
                self.check_constructor_fallback_realm(new_target)?;
                self.realm_intrinsic(fallback)
            }
        })
    }

    pub(in crate::vm) fn install_native_prototype(
        &mut self,
        receiver: ObjectId,
        prototype: Option<&Value>,
        default: &str,
    ) -> VmResult<()> {
        if let Some(prototype) = prototype {
            if *prototype != self.realm_intrinsic(default) {
                self.charge(1)?;
                self.write_binding_prototype(receiver, prototype)?;
            }
        }
        Ok(())
    }

    pub(super) fn is_constructor(&mut self, constructor: &Value) -> VmResult<bool> {
        match constructor {
            Value::Native(native) => {
                self.check_native(*native)?;
                if self.profile.supports_derived_classes() {
                    return Ok(crate::heap::arrow_new_target::is_manifest_constructor(
                        *native,
                        self.profile,
                    ));
                }
                Ok(match native {
                    Native::Promise
                    | Native::Map
                    | Native::Uint8Array
                    | Native::ErrorConstructor(_) => true,
                    Native::Intrinsic(_) | Native::AdditionalIntrinsic(_) => {
                        self.manifest_descriptor(native.manifest_id().expect("manifest intrinsic"))?
                            .construct
                            != manifest::Dispatch::Absent
                    }
                    _ => false,
                })
            }
            Value::Object(id) => {
                if self.profile.has_proxy()
                    && self.heap.proxy_brand(*id)? == Some(ObjectKind::Proxy)
                {
                    self.charge(1)?;
                    return Ok(self
                        .heap
                        .proxy_role(*id)?
                        .is_some_and(pigiron_proxy_slots::ProxyKind::is_constructible));
                }
                if self.checked_kind(*id)? != ObjectKind::Function {
                    return Ok(false);
                }
                if self.profile.has_object_methods() && self.heap.is_method_function(*id)? {
                    return Ok(false);
                }
                if self.profile.has_bound_functions() {
                    if let Some(constructible) = self.heap.bound_constructible(*id)? {
                        return Ok(constructible);
                    }
                }
                if self.profile.has_promise_methods() {
                    return Ok(self.heap.is_compartment_constructor(*id)?
                        || self.heap.is_constructible_guest_function(*id)?);
                }
                if self.heap.resolver_slots(*id)?.is_some()
                    || self.heap.promise_callback(*id)?.is_some()
                {
                    return Ok(false);
                }
                if self.heap.is_compartment_constructor(*id)? {
                    return Ok(true);
                }
                let closure = self.read_closure(*id)?;
                let program = self.load_closure_program(closure.code)?;
                let function = program
                    .functions()
                    .get((closure.function - 1) as usize)
                    .ok_or_else(|| invalid_code("missing constructor body"))?;
                Ok(!function.is_arrow && !function.is_async)
            }
            _ => Ok(false),
        }
    }

    pub(super) fn construct(&mut self, callee: &Value, args: &[Value]) -> VmResult<Value> {
        self.construct_with_new_target(callee, callee, args)
    }

    pub(super) fn construct_with_new_target(
        &mut self,
        callee: &Value,
        new_target: &Value,
        args: &[Value],
    ) -> VmResult<Value> {
        if self.profile.supports_new_target() {
            if !super::new_target::same_target(callee, new_target)
                && !self.authenticate_new_target(new_target)?
            {
                return Err(Stop::TYPE_ERROR);
            }
            return self.construct_with_canonical_new_target(callee, new_target, args);
        }
        self.construct_with_checked_new_target(callee, new_target, args)
    }

    pub(super) fn construct_with_canonical_new_target(
        &mut self,
        callee: &Value,
        new_target: &Value,
        args: &[Value],
    ) -> VmResult<Value> {
        if let Value::Native(native) = new_target {
            if let Some(id) = native.intrinsic_identity() {
                let canonical = Value::Native(Native::from_manifest_id(id));
                return self.construct_with_checked_new_target(callee, &canonical, args);
            }
        }
        self.construct_with_checked_new_target(callee, new_target, args)
    }

    // Bound forwarding already authenticated a distinct target, or substituted
    // the very constructor whose existing dispatch now checks its role.
    pub(super) fn construct_with_checked_new_target(
        &mut self,
        callee: &Value,
        new_target: &Value,
        args: &[Value],
    ) -> VmResult<Value> {
        let canonical;
        let callee = if self.profile.supports_derived_classes() {
            if let Value::Native(native) = callee {
                self.check_native(*native)?;
                canonical = Value::Native(
                    native
                        .intrinsic_identity()
                        .map_or(*native, Native::from_manifest_id),
                );
                &canonical
            } else {
                callee
            }
        } else {
            callee
        };
        if self.profile.has_bindings() {
            match callee {
                Value::Object(id) => {
                    if self.profile.has_proxy()
                        && self.heap.proxy_brand(*id)? == Some(ObjectKind::Proxy)
                    {
                        if !self.is_constructor(callee)? {
                            return Err(Stop::TYPE_ERROR);
                        }
                        return self.construct_proxy(*id, new_target, args);
                    }
                    if self.checked_kind(*id)? != ObjectKind::Function {
                        return Err(Stop::TYPE_ERROR);
                    }
                    if self.profile.has_object_methods() && self.heap.is_method_function(*id)? {
                        return Err(Stop::TYPE_ERROR);
                    }
                    if self.profile.has_bound_functions() {
                        if let Some(constructible) = self.heap.bound_constructible(*id)? {
                            return self.dispatch_bound(*id, constructible, args, Some(new_target));
                        }
                    }
                    if (self.profile.has_promise_combinators()
                        && self.heap.is_combinator_element(*id)?)
                        || (self.profile.has_promise_methods()
                            && self.heap.is_finally_function(*id)?)
                        || self.heap.resolver_slots(*id)?.is_some()
                        || self.heap.promise_callback(*id)?.is_some()
                    {
                        return Err(Stop::TYPE_ERROR);
                    }
                    if self.heap.is_compartment_constructor(*id)? {
                        return self.with_call_depth(|vm| {
                            vm.charge(1)?;
                            vm.construct_compartment(callee, new_target, args)
                        });
                    }
                    return self.construct_function(*id, new_target, args);
                }
                Value::Native(native)
                    if self.profile.supports_native_errors()
                        && native.error_constructor_kind(self.profile).is_some() =>
                {
                    return self.with_call_depth(|vm| {
                        vm.construct_with_argument(
                            callee,
                            new_target,
                            ConstructorArgument::Guest(args),
                        )
                    });
                }
                Value::Native(native) if native.manifest_id().is_some() => {
                    let id = native.manifest_id().expect("manifest intrinsic");
                    return self.with_call_depth(|vm| {
                        vm.charge(1)?;
                        vm.construct_manifest(id, new_target, args)
                    });
                }
                _ => {}
            }
        }
        let input = ConstructorArgument::Guest(args);
        if self.profile.has_promises() {
            return self
                .with_call_depth(|vm| vm.construct_with_argument(callee, new_target, input));
        }
        self.construct_with_argument(callee, new_target, input)
    }

    fn construct_with_argument(
        &mut self,
        callee: &Value,
        new_target: &Value,
        input: ConstructorArgument<'_>,
    ) -> VmResult<Value> {
        let Value::Native(native) = callee else {
            return Err(Stop::TYPE_ERROR);
        };
        self.check_native(*native)?;
        self.charge(1)?;
        if self.profile.supports_native_errors() {
            if let (Some(kind), ConstructorArgument::Guest(args)) =
                (native.error_constructor_kind(self.profile), &input)
            {
                return self.construct_native_error(kind, new_target, args);
            }
        }
        match native {
            Native::Map => {
                if let ConstructorArgument::Guest(args) = input {
                    if self.distinct_native_target(callee, new_target) {
                        return self.construct_distinct_map(new_target, argument(args, 0));
                    }
                }
                let map = self.heap.allocate(ObjectKind::Map)?;
                match input {
                    ConstructorArgument::Guest([] | [Value::Undefined | Value::Null, ..]) => {}
                    ConstructorArgument::Guest([Value::Object(array), ..])
                        if self.heap.kind(*array)? == ObjectKind::Array =>
                    {
                        let Value::Number(length) =
                            self.heap.get_property(*array, &key_units("length"))?
                        else {
                            return Err(super::invalid_code("invalid array length"));
                        };
                        for index in 0..length as u32 {
                            self.charge(1)?;
                            let entry = self.get_property(
                                &Value::Object(*array),
                                &key_units(&index.to_string()),
                            )?;
                            if !matches!(entry, Value::Object(_) | Value::Native(_)) {
                                return Err(Stop::TYPE_ERROR);
                            }
                            let key = self.get_property(&entry, &key_units("0"))?;
                            let value = self.get_property(&entry, &key_units("1"))?;
                            if let Value::String(units) = &key {
                                self.charge_units(units.len())?;
                            }
                            if let Value::DynamicSymbol(symbol) = key {
                                self.validate_dynamic_symbol(symbol)?;
                            }
                            if self.profile.supports_bigint_primitive() {
                                let fuel = &mut self.fuel;
                                self.heap.metered_map(
                                    crate::heap::MapOp::Set,
                                    map,
                                    &key,
                                    &value,
                                    &mut |work| Self::debit(fuel, work).is_ok(),
                                )?;
                            } else {
                                self.heap.map_set(map, &key, &value)?;
                            }
                        }
                    }
                    _ => return Err(Stop::TYPE_ERROR),
                }
                Ok(Value::Object(map))
            }
            Native::Uint8Array => match input {
                ConstructorArgument::Guest(args) => {
                    let target = self
                        .distinct_native_target(callee, new_target)
                        .then_some(new_target);
                    self.construct_bytes(target, args)
                }
                ConstructorArgument::CapabilityExecutor => {
                    // The built-in executor has length 2 and no indexed properties.
                    self.charge_byte_allocation(2)?;
                    self.charge(2)?;
                    Ok(Value::Object(self.heap.allocate_uint8_bytes(&[0, 0])?))
                }
            },
            Native::Promise => match input {
                ConstructorArgument::Guest(args) => {
                    let target = self
                        .distinct_native_target(callee, new_target)
                        .then_some(new_target);
                    self.construct_promise(target, argument(args, 0))
                }
                ConstructorArgument::CapabilityExecutor => Err(invalid_code(
                    "intrinsic Promise species uses a native capability",
                )),
            },
            Native::ErrorConstructor(kind) => match input {
                ConstructorArgument::Guest(args) => self.construct_error(*kind, argument(args, 0)),
                ConstructorArgument::CapabilityExecutor => {
                    self.construct_error(*kind, &Value::from("function () { [native code] }"))
                }
            },
            _ => Err(Stop::TYPE_ERROR),
        }
    }

    fn construct_distinct_map(&mut self, target: &Value, iterable: &Value) -> VmResult<Value> {
        let prototype = self.native_allocation_prototype(target, "Map.prototype")?;
        let map = self.heap.allocate(ObjectKind::Map)?;
        self.install_native_prototype(map, Some(&prototype), "Map.prototype")?;
        let map = Value::Object(map);
        if matches!(iterable, Value::Undefined | Value::Null) {
            return Ok(map);
        }
        let adder = self.iterator_get(&map, &super::realm::PropertyKey::from("set"))?;
        if !self.is_callable(&adder)? {
            return Err(Stop::TYPE_ERROR);
        }
        let mut iterator = self.get_iterator(iterable)?;
        while let Some(entry) = self.iterator_step_value(&mut iterator)? {
            let result = (|| {
                if !matches!(entry, Value::Object(_) | Value::Native(_)) {
                    return Err(Stop::TYPE_ERROR);
                }
                let key = self.iterator_get(&entry, &super::realm::PropertyKey::from("0"))?;
                let value = self.iterator_get(&entry, &super::realm::PropertyKey::from("1"))?;
                self.call(&map, &adder, &[key, value])?;
                Ok(())
            })();
            if let Err(stop) = result {
                return self.iterator_close(&mut iterator, Err(stop));
            }
        }
        Ok(map)
    }

    fn construct_bytes(&mut self, target: Option<&Value>, args: &[Value]) -> VmResult<Value> {
        let input = argument(args, 0);
        if let Value::Object(source) = input {
            let prototype = target
                .map(|target| self.native_allocation_prototype(target, "Uint8Array.prototype"))
                .transpose()?;
            let length = match self.heap.kind(*source)? {
                ObjectKind::Uint8Array => {
                    let view = self.heap.uint8_view(*source)?;
                    self.charge_byte_allocation(view.length)?;
                    let id = if self.has_large_byte_views() {
                        self.heap.copy_uint8_view(view)?
                    } else {
                        let bytes = self.heap.uint8_bytes(*source)?;
                        self.heap.allocate_uint8_bytes(&bytes)?
                    };
                    self.install_native_prototype(id, prototype.as_ref(), "Uint8Array.prototype")?;
                    return Ok(Value::Object(id));
                }
                ObjectKind::Array => {
                    if let Some(prototype) = prototype.as_ref() {
                        return self.construct_uint8_from_array(*source, input, prototype);
                    }
                    self.byte_input_array_length(*source)?
                }
                ObjectKind::ArrayBuffer if self.profile.has_iterators() => {
                    return self.construct_buffer_view(*source, prototype.as_ref(), args)
                }
                _ => return Err(Stop::UNSUPPORTED),
            };
            self.charge_byte_allocation(length)?;
            // This constructor collects indexed values before running coercions.
            if self.has_large_byte_views() && length > MAX_INITIALIZER_VALUES {
                return Err(Stop::Resource("initializer-values"));
            }
            self.charge(u64::from(length))?;
            let mut values = Vec::with_capacity(length as usize);
            let mut string_units = 0;
            for index in 0..length {
                let key = key_units(&index.to_string());
                let value = self.get_property(input, &key)?;
                if let Value::String(units) = &value {
                    string_units += units.len();
                    if string_units > MAX_INITIALIZER_STRING_UNITS {
                        return Err(Stop::Resource("initializer-string-code-units"));
                    }
                }
                values.push(value);
            }
            let bytes: Vec<_> = values
                .iter()
                .map(|value| self.number(value).map(byte))
                .collect::<VmResult<_>>()?;
            let id = self.heap.allocate_uint8_bytes(&bytes)?;
            self.install_native_prototype(id, prototype.as_ref(), "Uint8Array.prototype")?;
            return Ok(Value::Object(id));
        }
        if let Some(target) = target {
            if matches!(input, Value::Native(_)) {
                self.native_allocation_prototype(target, "Uint8Array.prototype")?;
                return Err(Stop::UNSUPPORTED);
            }
        }
        let length = self.coerce_index(input)?;
        let prototype = target
            .map(|target| self.native_allocation_prototype(target, "Uint8Array.prototype"))
            .transpose()?;
        let length = self.byte_allocation_length(length)?;
        let view = self.heap.allocate_uint8_array(length)?;
        self.install_native_prototype(view, prototype.as_ref(), "Uint8Array.prototype")?;
        Ok(Value::Object(view))
    }

    fn byte_input_array_length(&mut self, source: ObjectId) -> VmResult<u32> {
        let Value::Number(length) = self.heap.get_property(source, &key_units("length"))? else {
            return Err(invalid_code("invalid array length"));
        };
        Ok(length as u32)
    }

    fn construct_uint8_from_array(
        &mut self,
        source: ObjectId,
        input: &Value,
        prototype: &Value,
    ) -> VmResult<Value> {
        let method = self.iterator_get_method(input, &self.well_known_key("iterator")?)?;
        let (length, values) = if let Some(method) = method {
            let (limit, outcome) = if self.has_large_byte_views() {
                (MAX_INITIALIZER_VALUES, "initializer-values")
            } else {
                (LEGACY_MAX_VIEW_BYTES, "view-bytes")
            };
            self.charge(1)?;
            let iterator = self.call(input, &method, &[])?;
            let mut iterator = self.get_iterator_direct(iterator)?;
            let mut values = Vec::new();
            let mut string_units = 0;
            while let Some(value) = self.iterator_step_value(&mut iterator)? {
                if values.len() == limit as usize {
                    return Err(Stop::Resource(outcome));
                }
                self.charge(1)?;
                if let Value::String(units) = &value {
                    string_units += units.len();
                    if string_units > MAX_INITIALIZER_STRING_UNITS {
                        return Err(Stop::Resource("initializer-string-code-units"));
                    }
                    self.charge_units(units.len())?;
                }
                values.push(value);
            }
            (values.len() as u32, Some(values))
        } else {
            (self.byte_input_array_length(source)?, None)
        };
        self.charge_byte_allocation(length)?;
        if values.is_none() {
            self.charge(u64::from(length))?;
        }
        let view = self.heap.allocate_uint8_array(length)?;
        self.install_native_prototype(view, Some(prototype), "Uint8Array.prototype")?;
        if self.has_large_byte_views() && values.is_none() {
            self.initialize_uint8_from_indexed(view, input)?;
            return Ok(Value::Object(view));
        }
        let mut bytes = Vec::with_capacity(length as usize);
        if let Some(values) = values {
            for value in values {
                bytes.push(byte(self.number(&value)?));
            }
        } else {
            for index in 0..length {
                let value = self.get_property(input, &key_units(&index.to_string()))?;
                bytes.push(byte(self.number(&value)?));
            }
        }
        self.heap.initialize_uint8_bytes(view, &bytes)?;
        Ok(Value::Object(view))
    }

    fn initialize_uint8_from_indexed(&mut self, id: ObjectId, input: &Value) -> VmResult<()> {
        let view = self.heap.uint8_view(id)?;
        let mut page = [0; Uint8View::PAGE_BYTES];
        let page_bytes = Uint8View::PAGE_BYTES as u32;
        for start in (0..view.length).step_by(Uint8View::PAGE_BYTES) {
            let length = (view.length - start).min(page_bytes) as usize;
            let bytes = &mut page[..length];
            for (offset, slot) in bytes.iter_mut().enumerate() {
                let key = key_units(&(start + offset as u32).to_string());
                let value = self.get_property(input, &key)?;
                *slot = byte(self.number(&value)?);
            }
            self.heap
                .initialize_uint8_page(view, start / page_bytes, bytes)?;
        }
        Ok(())
    }

    fn construct_buffer_view(
        &mut self,
        buffer: ObjectId,
        prototype: Option<&Value>,
        args: &[Value],
    ) -> VmResult<Value> {
        let offset = self.coerce_index(argument(args, 1))?;
        let length = match argument(args, 2) {
            Value::Undefined => None,
            length => Some(self.coerce_index(length)?),
        };
        let available = f64::from(self.heap.buffer_length(buffer)?) - offset;
        let length = length.unwrap_or(available);
        if available < 0.0 || length > available {
            return Err(Stop::RANGE_ERROR);
        }
        // The constructor charge covers the view record. It allocates no backing bytes.
        let view = self
            .heap
            .allocate_uint8_view(buffer, offset as u32, length as u32)?;
        self.install_native_prototype(view, prototype, "Uint8Array.prototype")?;
        Ok(Value::Object(view))
    }

    pub(super) fn construct_array_buffer(
        &mut self,
        target: Option<&Value>,
        args: &[Value],
    ) -> VmResult<Value> {
        let length = self.coerce_index(argument(args, 0))?;
        let options = argument(args, 1);
        if matches!(options, Value::Object(_) | Value::Native(_)) {
            let maximum = self.get_property(options, &key_units("maxByteLength"))?;
            if !matches!(maximum, Value::Undefined) {
                if length > self.coerce_index(&maximum)? {
                    return Err(Stop::RANGE_ERROR);
                }
                return Err(Stop::UNSUPPORTED);
            }
        }
        let prototype = target
            .map(|target| self.native_allocation_prototype(target, "ArrayBuffer.prototype"))
            .transpose()?;
        let length = self.byte_allocation_length(length)?;
        let buffer = self.heap.allocate_array_buffer(length)?;
        self.install_native_prototype(buffer, prototype.as_ref(), "ArrayBuffer.prototype")?;
        Ok(Value::Object(buffer))
    }

    pub(super) fn coerce_index(&mut self, value: &Value) -> VmResult<f64> {
        let index = integer_or_infinity(self.number(value)?);
        // ToIndex's range is separate from the profile's allocation quota.
        if !(0.0..=9_007_199_254_740_991.0).contains(&index) {
            return Err(Stop::RANGE_ERROR);
        }
        Ok(index)
    }

    fn byte_allocation_length(&mut self, length: f64) -> VmResult<u32> {
        if length > f64::from(self.max_view_bytes()) {
            return Err(Stop::Resource("view-bytes"));
        }
        let length = length as u32;
        self.charge_byte_allocation(length)?;
        Ok(length)
    }

    fn charge_byte_allocation(&mut self, length: u32) -> VmResult<()> {
        if length > self.max_view_bytes() {
            return Err(Stop::Resource("view-bytes"));
        }
        self.charge_units(length as usize)
    }

    fn max_view_bytes(&self) -> u32 {
        if self.has_large_byte_views() {
            LARGE_MAX_VIEW_BYTES
        } else {
            LEGACY_MAX_VIEW_BYTES
        }
    }

    fn has_large_byte_views(&self) -> bool {
        self.profile
            .includes(crate::compiler::ScriptProfile::LargeByteViews50)
    }
}

#[cfg(test)]
#[path = "native_constructor_tests.rs"]
mod native_constructor_tests;
