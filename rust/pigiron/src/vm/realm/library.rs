//! Native operations whose identities and descriptors come from the intrinsic manifest.

mod bulk_descriptors;
mod numeric_globals;
use super::proxy_descriptor::ProxyDescriptor as DescriptorPatch;
use bulk_descriptors::ValueBudget;
use numeric_globals::NumericParser;

use super::weak_collections::{WeakBrand, WeakOperation};
use super::*;
use super::{set_composition::SetComposition, set_objects::SetPointOperation};
use crate::heap::{ArrayIterationKind, MapIterationKind, SetIterationKind};
use crate::vm::array_methods::{ArrayCallbackMethod, ArraySearchMethod};
use crate::vm::generators::GeneratorMethod;
use crate::vm::native::argument;

const MAX_ARRAY_WORK: u32 = 65_536;

impl<G: StoreGroup> Vm<'_, G> {
    pub(in crate::vm) fn copy_library_value(&mut self, value: &Value) -> VmResult<Value> {
        self.meter_retained_value(value)?;
        if let Value::String(units) = value {
            self.charge_units(units.len())?;
        }
        Ok(value.clone())
    }

    pub(in crate::vm) fn call_manifest(
        &mut self,
        id: Id,
        receiver: &Value,
        args: &[Value],
    ) -> VmResult<Value> {
        match self.manifest_descriptor(id)?.call {
            manifest::Dispatch::Absent | manifest::Dispatch::ThrowTypeError => {
                return Err(Stop::TYPE_ERROR)
            }
            manifest::Dispatch::Native => {}
        }
        let input = argument(args, 0);
        match id.name() {
            "RegExp" => self.construct_regexp(&manifest_object(id), None, args),
            "RegExp.get [@@species]" | "Array.get [@@species]" => self.copy_library_value(receiver),
            "RegExp.prototype.exec" => self.regexp_exec(receiver, args),
            "RegExp.prototype.get dotAll" => self.regexp_flag(receiver, b's'),
            "RegExp.prototype.get flags" => self.regexp_flags(receiver),
            "RegExp.prototype.get global" => self.regexp_flag(receiver, b'g'),
            "RegExp.prototype.get hasIndices" => self.regexp_flag(receiver, b'd'),
            "RegExp.prototype.get ignoreCase" => self.regexp_flag(receiver, b'i'),
            "RegExp.prototype.get multiline" => self.regexp_flag(receiver, b'm'),
            "RegExp.prototype.get source" => self.regexp_source(receiver),
            "RegExp.prototype.get sticky" => self.regexp_flag(receiver, b'y'),
            "RegExp.prototype.get unicode" => self.regexp_flag(receiver, b'u'),
            "RegExp.prototype.get unicodeSets" => self.regexp_flag(receiver, b'v'),
            "RegExp.prototype.test" => self.regexp_test(receiver, args),
            "RegExp.prototype.toString" => self.regexp_to_string(receiver),
            "Promise.prototype.catch" => self.promise_catch(receiver, input),
            "Promise.prototype.finally" => self.promise_finally(receiver, input),
            "Promise.resolve" => self.promise_static_resolve(receiver, input),
            "Promise.reject" => self.promise_static_reject(receiver, input),
            "Promise.all" => self.promise_static_all(receiver, input),
            "Promise.allSettled" => self.promise_static_combinator(
                crate::heap::promise_combinators::Kind::AllSettled,
                receiver,
                input,
            ),
            "Promise.any" => self.promise_static_combinator(
                crate::heap::promise_combinators::Kind::Any,
                receiver,
                input,
            ),
            "Compartment.prototype.evaluate" => self.evaluate_compartment(receiver, args),
            "Compartment.prototype.get globalThis" => self.compartment_global_this(receiver),
            "Function.prototype" => Ok(Value::Undefined),
            "lockdown" => {
                if self.profile.supports_async_generators() && !args.is_empty() {
                    return Err(Stop::TYPE_ERROR);
                }
                Ok(Value::Undefined)
            }
            "Function.prototype.call" => {
                self.call(input, receiver, args.get(1..).unwrap_or_default())
            }
            "Function.prototype.apply" => {
                if !self.is_callable(receiver)? {
                    return Err(Stop::TYPE_ERROR);
                }
                let list = argument(args, 1);
                let values = if matches!(list, Value::Undefined | Value::Null) {
                    Vec::new()
                } else {
                    if !is_object(list) {
                        return Err(Stop::TYPE_ERROR);
                    }
                    let length = self.array_like_length(list)?;
                    let mut values = Vec::with_capacity(length as usize);
                    for index in 0..length {
                        self.charge(1)?;
                        values.push(self.get_property(list, &key_units(&index.to_string()))?);
                    }
                    values
                };
                self.call(input, receiver, &values)
            }
            "Function.prototype.bind" if self.profile.has_bound_functions() => {
                self.bind_function(receiver, args)
            }
            "Function.prototype.toString" => {
                if !self.is_callable(receiver)? {
                    return Err(Stop::TYPE_ERROR);
                }
                Ok(Value::from("function () { [native code] }"))
            }
            "Function.prototype[@@hasInstance]" => {
                Ok(Value::Bool(self.ordinary_has_instance(receiver, input)?))
            }
            "Object" | "Array" => self.construct_manifest(id, &manifest_object(id), args),
            "Boolean" | "Number" => self.scalar_constructor_value(id, args),
            "FinalizationRegistry" => self.construct_finalization_registry(None, input),
            "FinalizationRegistry.prototype.register" => self.finalization_register(receiver, args),
            "FinalizationRegistry.prototype.unregister" => {
                self.finalization_unregister(receiver, input)
            }
            "WeakMap" => self.construct_weak(WeakBrand::Map, None, input),
            "WeakSet" => self.construct_weak(WeakBrand::Set, None, input),
            "WeakMap.prototype.get" => {
                self.weak_point(WeakBrand::Map, WeakOperation::Get, receiver, args)
            }
            "WeakMap.prototype.has" => {
                self.weak_point(WeakBrand::Map, WeakOperation::Has, receiver, args)
            }
            "WeakMap.prototype.set" => {
                self.weak_point(WeakBrand::Map, WeakOperation::Insert, receiver, args)
            }
            "WeakMap.prototype.delete" => {
                self.weak_point(WeakBrand::Map, WeakOperation::Delete, receiver, args)
            }
            "WeakSet.prototype.has" => {
                self.weak_point(WeakBrand::Set, WeakOperation::Has, receiver, args)
            }
            "WeakSet.prototype.add" => {
                self.weak_point(WeakBrand::Set, WeakOperation::Insert, receiver, args)
            }
            "WeakSet.prototype.delete" => {
                self.weak_point(WeakBrand::Set, WeakOperation::Delete, receiver, args)
            }
            "Set" => self.construct_set(None, input),
            "Set.get [@@species]" => {
                self.charge(1)?;
                Ok(receiver.clone())
            }
            "Set.prototype.add" => self.set_point(receiver, input, SetPointOperation::Add),
            "Set.prototype.has" => self.set_point(receiver, input, SetPointOperation::Has),
            "Set.prototype.delete" => self.set_point(receiver, input, SetPointOperation::Delete),
            "Set.prototype.clear" => self.clear_set(receiver),
            "Set.prototype.get size" => self.set_size(receiver),
            "Set.prototype.forEach" => self.set_for_each(receiver, input, argument(args, 1)),
            "Set.prototype.values" => self.create_set_iterator(receiver, SetIterationKind::Value),
            "Set.prototype.entries" => self.create_set_iterator(receiver, SetIterationKind::Entry),
            "Set.prototype.difference" => {
                self.compose_set(receiver, input, SetComposition::Difference)
            }
            "Set.prototype.intersection" => {
                self.compose_set(receiver, input, SetComposition::Intersection)
            }
            "Set.prototype.isDisjointFrom" => {
                self.compose_set(receiver, input, SetComposition::Disjoint)
            }
            "Set.prototype.isSubsetOf" => self.compose_set(receiver, input, SetComposition::Subset),
            "Set.prototype.isSupersetOf" => {
                self.compose_set(receiver, input, SetComposition::Superset)
            }
            "Set.prototype.symmetricDifference" => {
                self.compose_set(receiver, input, SetComposition::SymmetricDifference)
            }
            "Set.prototype.union" => self.compose_set(receiver, input, SetComposition::Union),
            "SetIteratorPrototype.next" => self.set_iterator_next(receiver),
            "AsyncGenerator.prototype.next" => self.async_generator_request(
                receiver,
                args,
                crate::heap::async_generators::Kind::Normal,
            ),
            "AsyncGenerator.prototype.return" => self.async_generator_request(
                receiver,
                args,
                crate::heap::async_generators::Kind::Return,
            ),
            "AsyncGenerator.prototype.throw" => self.async_generator_request(
                receiver,
                args,
                crate::heap::async_generators::Kind::Throw,
            ),
            "Generator.prototype.next" => {
                self.generator_resume(receiver, args, GeneratorMethod::Next)
            }
            "Generator.prototype.return" => {
                self.generator_resume(receiver, args, GeneratorMethod::Return)
            }
            "Generator.prototype.throw" => {
                self.generator_resume(receiver, args, GeneratorMethod::Throw)
            }
            "Boolean.prototype.valueOf" | "Boolean.prototype.toString" => {
                let boolean = self.this_boolean_value(receiver)?;
                if id.name() == "Boolean.prototype.valueOf" {
                    Ok(Value::Bool(boolean))
                } else {
                    let text = if boolean { "true" } else { "false" };
                    self.charge_units(text.len())?;
                    Ok(Value::from(text))
                }
            }
            "BigInt" => self.bigint_call(input),
            "BigInt.asIntN" | "BigInt.asUintN" => {
                self.bigint_width_call(args, id.name() == "BigInt.asIntN")
            }
            "BigInt.prototype.valueOf" => self.this_bigint_value(receiver).map(Value::BigInt),
            "BigInt.prototype.toString" => self.bigint_text_call(receiver, input),
            "BigInt.prototype.toLocaleString" => self.bigint_text_call(receiver, &Value::Undefined),
            "Number.prototype.valueOf" => self.this_number_value(receiver).map(Value::Number),
            "Number.prototype.toString" => self.number_to_string(receiver, input),
            "Number.isFinite" | "Number.isInteger" | "Number.isNaN" | "Number.isSafeInteger" => {
                self.number_predicate(id, input)
            }
            // req: NUMGLOBAL66-PREDICATE-1, NUMGLOBAL66-WORK-1
            "isFinite" => Ok(Value::Bool(self.metered_number(input)?.is_finite())),
            "isNaN" => Ok(Value::Bool(self.metered_number(input)?.is_nan())),
            "parseFloat" => self.parse_numeric_global(NumericParser::Float, args),
            "parseInt" => self.parse_numeric_global(NumericParser::Int, args),
            "Array.isArray" if self.profile.has_array_methods() => self.array_is_array(input),
            "Array.prototype.forEach" if self.profile.has_array_methods() => {
                self.array_callback_method(ArrayCallbackMethod::ForEach, receiver, args)
            }
            "Array.prototype.push" if self.profile.has_array_methods() => {
                self.array_push(receiver, args)
            }
            "Array.prototype.pop" if self.profile.has_array_methods() => self.array_pop(receiver),
            "Array.prototype.keys" => self.create_array_iterator(receiver, ArrayIterationKind::Key),
            "Array.prototype.values" => {
                self.create_array_iterator(receiver, ArrayIterationKind::Value)
            }
            "Array.prototype.entries" => {
                self.create_array_iterator(receiver, ArrayIterationKind::Entry)
            }
            "TypedArray.prototype.keys" => {
                self.create_uint8_array_iterator(receiver, ArrayIterationKind::Key)
            }
            "TypedArray.prototype.values" => {
                self.create_uint8_array_iterator(receiver, ArrayIterationKind::Value)
            }
            "TypedArray.prototype.entries" => {
                self.create_uint8_array_iterator(receiver, ArrayIterationKind::Entry)
            }
            "ArrayIteratorPrototype.next" => self.array_iterator_next(receiver),
            "Iterator.prototype[@@iterator]" | "AsyncIterator.prototype[@@asyncIterator]" => {
                self.copy_library_value(receiver)
            }
            "Iterator.prototype.get constructor" => Ok(self.realm_intrinsic("Iterator")),
            "Iterator.prototype.get [@@toStringTag]" => Ok(Value::from("Iterator")),
            "Iterator.prototype.set constructor" => self.set_iterator_prototype_property(
                receiver,
                &PropertyKey::from("constructor"),
                input,
            ),
            "Iterator.prototype.set [@@toStringTag]" => self.set_iterator_prototype_property(
                receiver,
                &self.well_known_key("toStringTag")?,
                input,
            ),
            "Symbol" if self.profile.has_guest_symbols() => self.symbol_create(input, false),
            "Symbol.for" if self.profile.has_guest_symbols() => self.symbol_create(input, true),
            "Symbol.keyFor" if self.profile.has_guest_symbols() => self.symbol_key_for(input),
            "Symbol.prototype.get description" if self.profile.has_guest_symbols() => {
                self.symbol_description(receiver)
            }
            "Symbol.prototype.valueOf" | "Symbol.prototype[@@toPrimitive]"
                if self.profile.has_guest_symbols() =>
            {
                self.symbol_value_of(receiver)
            }
            "Symbol.prototype.toString" if self.profile.has_guest_symbols() => {
                self.symbol_descriptive_string(receiver)
            }
            "String" => self.string_call(args),
            "String.fromCharCode" => self.string_from_char_code(args),
            "String.fromCodePoint" => self.string_from_code_point(args),
            "String.prototype.charCodeAt" => self.string_char_code_at(receiver, args),
            "String.prototype.slice" => self.string_slice(receiver, args),
            "String.prototype[@@iterator]" => self.create_string_iterator(receiver),
            "StringIteratorPrototype.next" => self.string_iterator_next(receiver),
            "String.prototype.toString" | "String.prototype.valueOf" => {
                self.this_string_value(receiver)
            }
            "Error.prototype.toString" => {
                if !is_object(receiver) {
                    return Err(Stop::TYPE_ERROR);
                }
                let name = self.get_property(receiver, &key_units("name"))?;
                let name = if matches!(name, Value::Undefined) {
                    key_units("Error")
                } else {
                    let name = self.primitive(&name, true)?;
                    self.string(&name)?
                };
                let message = self.get_property(receiver, &key_units("message"))?;
                let message = if matches!(message, Value::Undefined) {
                    Vec::new()
                } else {
                    let message = self.primitive(&message, true)?;
                    self.string(&message)?
                };
                if name.is_empty() {
                    return Ok(Value::String(message));
                }
                if message.is_empty() {
                    return Ok(Value::String(name));
                }
                let length = name.len() + message.len() + 2;
                if length > crate::vm::MAX_STRING_UNITS {
                    return Err(Stop::Resource("string-code-units"));
                }
                self.charge_units(length)?;
                let mut result = name;
                result.extend(key_units(": "));
                result.extend(message);
                Ok(Value::String(result))
            }
            "Reflect.getPrototypeOf" if self.profile.has_proxy() => self
                .with_proxy_reflect_scratch(|vm| {
                    vm.check_reflect_object(input)?;
                    vm.binding_prototype(input)
                }),
            "Reflect.setPrototypeOf" if self.profile.has_proxy() => self
                .with_proxy_reflect_scratch(|vm| {
                    vm.check_reflect_object(input)?;
                    let proto = argument(args, 1);
                    vm.charge(1)?;
                    if !is_object(proto) && *proto != Value::Null {
                        return Err(Stop::TYPE_ERROR);
                    }
                    vm.guest_set_prototype(input, proto).map(Value::Bool)
                }),
            "Object.getPrototypeOf" => {
                if matches!(input, Value::BigInt(_)) && self.profile.has_bigint_objects() {
                    return Ok(self.realm_intrinsic("BigInt.prototype"));
                }
                if matches!(input, Value::BigInt(_)) && !self.profile.has_bigint_objects() {
                    return Err(Stop::UNSUPPORTED);
                }
                if self.profile.has_guest_symbols()
                    && matches!(input, Value::Symbol(_) | Value::DynamicSymbol(_))
                {
                    let object = self.box_symbol(input)?;
                    return self.next_prototype(&object, &mut Vec::new(), true);
                }
                if matches!(input, Value::String(_)) {
                    return Ok(self.realm_intrinsic("String.prototype"));
                }
                if self.profile.has_boxed_scalars() {
                    match input {
                        Value::Number(_) => return Ok(self.realm_intrinsic("Number.prototype")),
                        Value::Bool(_) => return Ok(self.realm_intrinsic("Boolean.prototype")),
                        _ => {}
                    }
                }
                if !is_object(input) {
                    return Err(Stop::TYPE_ERROR);
                }
                self.next_prototype(input, &mut Vec::new(), true)
            }
            "Object.setPrototypeOf" => {
                let parent = argument(args, 1);
                if !is_object(parent) && *parent != Value::Null {
                    return Err(Stop::TYPE_ERROR);
                }
                if matches!(input, Value::Null | Value::Undefined) {
                    return Err(Stop::TYPE_ERROR);
                }
                if self.profile.has_proxy() && is_object(input) {
                    if !self.guest_set_prototype(input, parent)? {
                        return Err(Stop::TYPE_ERROR);
                    }
                    return self.copy_library_value(input);
                }
                if !is_object(input) || self.binding_prototype(input)? == *parent {
                    return self.copy_library_value(input);
                }
                let Value::Object(object) = input else {
                    return Err(Stop::TYPE_ERROR);
                };
                if !self.heap.is_extensible(*object)?
                    || parent == input
                    || (is_object(parent) && self.prototype_chain_contains(parent, input)?)
                {
                    return Err(Stop::TYPE_ERROR);
                }
                self.write_binding_prototype(*object, parent)?;
                self.copy_library_value(input)
            }
            "Object.create" => {
                if !is_object(input) && *input != Value::Null {
                    return Err(Stop::TYPE_ERROR);
                }
                let properties = argument(args, 1);
                if !self.profile.has_object_descriptors() && !matches!(properties, Value::Undefined)
                {
                    return Err(Stop::UNSUPPORTED);
                }
                self.charge(1)?;
                let object = self.heap.allocate(ObjectKind::Ordinary)?;
                self.write_binding_prototype(object, input)?;
                let result = Value::Object(object);
                if matches!(properties, Value::Undefined) {
                    Ok(result)
                } else {
                    self.bulk_define_properties(&result, properties)
                }
            }
            "Object.entries" if self.profile.has_object_enumeration() => {
                self.object_enumeration(input, true)
            }
            "Object.values" if self.profile.has_object_enumeration() => {
                self.object_enumeration(input, false)
            }
            "Object.getOwnPropertyNames" => self.reflect_own_keys(input, true),
            "Object.getOwnPropertySymbols" => self.reflect_own_keys(input, false),
            "Object.keys" => self.binding_keys(input, true),
            "Proxy.revocable" if self.profile.has_proxy() => self.create_revocable_proxy(args),
            "Reflect.get" if self.profile.has_proxy() => self.reflect_get(args),
            "Reflect.set" if self.profile.has_proxy() => self.reflect_set(args),
            "Reflect.defineProperty" if self.profile.has_proxy() => {
                self.with_proxy_reflect_scratch(|vm| vm.define_property62(args, true))
            }
            "Reflect.getOwnPropertyDescriptor" if self.profile.has_proxy() => self
                .with_proxy_reflect_scratch(|vm| {
                    vm.check_reflect_object(input)?;
                    let key = vm.proxy_property_key(argument(args, 1))?;
                    match vm.proxy_observed_own_property(input, &key, true)? {
                        Some(property) => {
                            vm.retain_own_property(&property)?;
                            vm.descriptor_object(property)
                        }
                        None => Ok(Value::Undefined),
                    }
                }),
            "Reflect.apply" if self.profile.has_proxy() => {
                self.with_proxy_reflect_scratch(|vm| vm.reflect_apply(args))
            }
            "Reflect.construct" if self.profile.has_proxy() => {
                self.with_proxy_reflect_scratch(|vm| vm.reflect_construct(args))
            }
            "Reflect.apply" if self.profile.supports_reflect_call() => self.reflect_apply(args),
            "Reflect.construct" if self.profile.supports_reflect_call() => {
                self.reflect_construct(args)
            }
            "Reflect.ownKeys" if self.profile.has_proxy() => self.reflect_guest_own_keys(input),
            "Reflect.ownKeys" => self.binding_keys(input, false),
            "JSON.parse" if self.profile.has_json() => {
                self.with_json_activation(|vm| vm.json_parse(args))
            }
            "JSON.stringify" if self.profile.has_json() => {
                self.with_json_activation(|vm| vm.json_stringify(args))
            }
            "Object.getOwnPropertyDescriptors" if self.profile.has_object_descriptors() => {
                self.bulk_own_descriptors(input)
            }
            "Object.defineProperties" if self.profile.has_object_descriptors() => {
                self.bulk_define_properties(input, argument(args, 1))
            }
            "Object.getOwnPropertyDescriptor" => {
                if matches!(input, Value::Null | Value::Undefined) {
                    return Err(Stop::TYPE_ERROR);
                }
                if matches!(input, Value::BigInt(_)) && !self.profile.has_bigint_objects() {
                    return Err(Stop::UNSUPPORTED);
                }
                let boxed = self.box_reflection_primitive(input)?;
                let input = boxed.as_ref().unwrap_or(input);
                let key = self.binding_property_key(argument(args, 1))?;
                self.with_object_own_property(input, &key, |vm, property| match property {
                    Some(property) => vm.descriptor_object(property),
                    None => Ok(Value::Undefined),
                })
            }
            "Object.defineProperty" if self.profile.has_proxy() => {
                self.with_proxy_scratch_scope(|vm| vm.define_property62(args, false))
            }
            "Object.defineProperty" => {
                if !is_object(input) {
                    return Err(Stop::TYPE_ERROR);
                }
                let key = self.binding_property_key(argument(args, 1))?;
                self.define_binding_property(input, &key, argument(args, 2))?;
                self.copy_library_value(input)
            }
            "Object.assign" if self.profile.has_proxy() => self.object_assign(args),
            "Object.seal" if self.profile.has_proxy() => {
                self.set_integrity_level(input, integrity::IntegrityLevel::Sealed)
            }
            "Object.isSealed" if self.profile.has_proxy() => self
                .test_integrity_level(input, integrity::IntegrityLevel::Sealed)
                .map(Value::Bool),
            "Object.freeze" if self.is_guest_proxy(input)? => {
                self.set_integrity_level(input, integrity::IntegrityLevel::Frozen)
            }
            "Object.isFrozen" if self.is_guest_proxy(input)? => self
                .test_integrity_level(input, integrity::IntegrityLevel::Frozen)
                .map(Value::Bool),
            "harden" => self.binding_harden(input),
            "Object.freeze" => self.binding_freeze(input),
            "Object.isFrozen" => self.binding_is_frozen(input).map(Value::Bool),
            "Reflect.deleteProperty" if self.profile.has_proxy() => self
                .with_proxy_reflect_scratch(|vm| {
                    vm.check_reflect_object(input)?;
                    let key = vm.proxy_property_key(argument(args, 1))?;
                    vm.guest_delete(input, &key).map(Value::Bool)
                }),
            "Reflect.has" if self.profile.has_proxy() => self.with_proxy_reflect_scratch(|vm| {
                vm.check_reflect_object(input)?;
                let key = vm.proxy_property_key(argument(args, 1))?;
                vm.validate_dynamic_key(&key)?;
                vm.guest_has_property(input, &key, true).map(Value::Bool)
            }),
            "Reflect.isExtensible" | "Reflect.preventExtensions" if self.profile.has_proxy() => {
                self.with_proxy_reflect_scratch(|vm| {
                    vm.check_reflect_object(input)?;
                    let op = if id.name() == "Reflect.isExtensible" {
                        ExtensibilityOp::IsExtensible
                    } else {
                        ExtensibilityOp::PreventExtensions
                    };
                    vm.guest_extensibility(input, op).map(Value::Bool)
                })
            }
            "Object.preventExtensions" => {
                if is_object(input)
                    && !self.guest_extensibility(input, ExtensibilityOp::PreventExtensions)?
                {
                    return Err(Stop::TYPE_ERROR);
                }
                self.copy_library_value(input)
            }
            "Object.isExtensible" => Ok(Value::Bool(
                is_object(input)
                    && self.guest_extensibility(input, ExtensibilityOp::IsExtensible)?,
            )),
            "Object.prototype.hasOwnProperty" | "Object.prototype.propertyIsEnumerable" => {
                let key = self.binding_property_key(input)?;
                if matches!(receiver, Value::Null | Value::Undefined) {
                    return Err(Stop::TYPE_ERROR);
                }
                if matches!(receiver, Value::BigInt(_)) && !self.profile.has_bigint_objects() {
                    return Err(Stop::UNSUPPORTED);
                }
                let boxed = self.box_reflection_primitive(receiver)?;
                self.with_object_own_property(
                    boxed.as_ref().unwrap_or(receiver),
                    &key,
                    |_, property| {
                        Ok(Value::Bool(
                            if id.name() == "Object.prototype.hasOwnProperty" {
                                property.is_some()
                            } else {
                                property.is_some_and(|property| property.enumerable())
                            },
                        ))
                    },
                )
            }
            "Object.prototype.isPrototypeOf" => {
                if !is_object(input) {
                    return Ok(Value::Bool(false));
                }
                if matches!(receiver, Value::Null | Value::Undefined) {
                    return Err(Stop::TYPE_ERROR);
                }
                let boxed = if self.profile.has_boxed_scalars() {
                    Some(self.box_iteration_receiver(receiver)?)
                } else {
                    self.box_reflection_primitive(receiver)?
                };
                Ok(Value::Bool(self.prototype_chain_contains(
                    input,
                    boxed.as_ref().unwrap_or(receiver),
                )?))
            }
            "Object.prototype.toLocaleString" => {
                let method = self.get_property(receiver, &key_units("toString"))?;
                self.call(receiver, &method, &[])
            }
            "Array.prototype.every" => {
                self.array_callback_method(ArrayCallbackMethod::Every, receiver, args)
            }
            "Array.prototype.filter" => {
                self.array_callback_method(ArrayCallbackMethod::Filter, receiver, args)
            }
            "Array.prototype.includes" => {
                self.array_search(ArraySearchMethod::Includes, receiver, args)
            }
            "Array.prototype.indexOf" => {
                self.array_search(ArraySearchMethod::IndexOf, receiver, args)
            }
            "Array.prototype.lastIndexOf" => {
                self.array_search(ArraySearchMethod::LastIndexOf, receiver, args)
            }
            "Array.prototype.map"
                if self
                    .profile
                    .includes(crate::compiler::ScriptProfile::ArrayCallbackMethods49) =>
            {
                self.array_callback_method(ArrayCallbackMethod::Map, receiver, args)
            }
            "Array.prototype.map" => self.array_map(receiver, args),
            "Array.prototype.reduce" => self.array_reduce(receiver, args, false),
            "Array.prototype.reduceRight" => self.array_reduce(receiver, args, true),
            "Array.prototype.some" => {
                self.array_callback_method(ArrayCallbackMethod::Some, receiver, args)
            }
            "Array.prototype.join" => self.array_join(receiver, input),
            "Array.prototype.toString" => self.array_to_string(receiver),
            "Map.prototype.keys" => self.create_map_iterator(receiver, MapIterationKind::Key),
            "Map.prototype.values" => self.create_map_iterator(receiver, MapIterationKind::Value),
            "Map.prototype.entries" => self.create_map_iterator(receiver, MapIterationKind::Entry),
            "MapIteratorPrototype.next" => self.map_iterator_next(receiver),
            "Map.prototype.clear" => self.clear_map(receiver),
            "Map.prototype.forEach" => self.map_for_each(receiver, input, argument(args, 1)),
            "Map.prototype.get size" => {
                let Value::Object(id) = receiver else {
                    return Err(Stop::TYPE_ERROR);
                };
                if self.checked_kind(*id)? != ObjectKind::Map {
                    return Err(Stop::TYPE_ERROR);
                }
                Ok(Value::Number(self.heap.map_size(*id)? as f64))
            }
            "ArrayBuffer.prototype.get byteLength" => {
                let Value::Object(id) = receiver else {
                    return Err(Stop::TYPE_ERROR);
                };
                if self.checked_kind(*id)? != ObjectKind::ArrayBuffer {
                    return Err(Stop::TYPE_ERROR);
                }
                Ok(Value::Number(f64::from(self.heap.buffer_length(*id)?)))
            }
            "TypedArray.prototype.set" => self.typed_array_set(receiver, args),
            "TypedArray.prototype.join" => self.typed_array_join(receiver, input),
            "TypedArray.prototype.get length"
            | "TypedArray.prototype.get byteLength"
            | "TypedArray.prototype.get byteOffset"
            | "TypedArray.prototype.get buffer" => {
                let Value::Object(object) = receiver else {
                    return Err(Stop::TYPE_ERROR);
                };
                if self.checked_kind(*object)? != ObjectKind::Uint8Array {
                    return Err(Stop::TYPE_ERROR);
                }
                let view = self.heap.uint8_view(*object)?;
                Ok(match id.name() {
                    "TypedArray.prototype.get buffer" => Value::Object(view.buffer),
                    "TypedArray.prototype.get byteOffset" => Value::Number(f64::from(view.offset)),
                    _ => Value::Number(f64::from(view.length)),
                })
            }
            "TypedArray.prototype.get [@@toStringTag]" => Ok(match receiver {
                Value::Object(object) if self.checked_kind(*object)? == ObjectKind::Uint8Array => {
                    Value::from("Uint8Array")
                }
                _ => Value::Undefined,
            }),
            _ => Err(Stop::UNSUPPORTED),
        }
    }

    pub(in crate::vm) fn construct_manifest(
        &mut self,
        id: Id,
        new_target: &Value,
        args: &[Value],
    ) -> VmResult<Value> {
        match self.manifest_descriptor(id)?.construct {
            manifest::Dispatch::Absent | manifest::Dispatch::ThrowTypeError => {
                return Err(Stop::TYPE_ERROR)
            }
            manifest::Dispatch::Native => {}
        }
        let target = self
            .distinct_native_target(&manifest_object(id), new_target)
            .then_some(new_target);
        match id.name() {
            "Proxy" if self.profile.has_proxy() => self.create_guest_proxy(args).map(Value::Object),
            "RegExp" => self.construct_regexp(&manifest_object(id), Some(new_target), args),
            "Boolean" | "Number" => self.construct_scalar(id, new_target, args),
            "FinalizationRegistry" => {
                self.construct_finalization_registry(Some(new_target), argument(args, 0))
            }
            "WeakMap" => self.construct_weak(WeakBrand::Map, Some(new_target), argument(args, 0)),
            "WeakSet" => self.construct_weak(WeakBrand::Set, Some(new_target), argument(args, 0)),
            "Set" => self.construct_set(Some(new_target), argument(args, 0)),
            "Object" if target.is_some() => {
                let prototype = self.native_allocation_prototype(new_target, "Object.prototype")?;
                self.charge(1)?;
                let object = self.heap.allocate(ObjectKind::Ordinary)?;
                self.install_native_prototype(object, Some(&prototype), "Object.prototype")?;
                Ok(Value::Object(object))
            }
            "Object" => match argument(args, 0) {
                Value::BigInt(integer) if self.profile.has_bigint_objects() => {
                    self.box_bigint(integer)
                }
                Value::BigInt(_) => Err(Stop::UNSUPPORTED),
                value @ (Value::Number(_) | Value::Bool(_)) if self.profile.has_boxed_scalars() => {
                    self.box_scalar(value)
                }
                value if is_object(value) => Ok(value.clone()),
                Value::String(units) => self.box_string(units),
                value @ (Value::Symbol(_) | Value::DynamicSymbol(_))
                    if self.profile.has_guest_symbols() =>
                {
                    self.box_symbol(value)
                }
                Value::Null | Value::Undefined => {
                    self.charge(1)?;
                    Ok(Value::Object(self.heap.allocate(ObjectKind::Ordinary)?))
                }
                _ => Err(Stop::UNSUPPORTED),
            },
            "String" => self.construct_string(target, args),
            "ArrayBuffer" if self.profile.has_iterators() => {
                self.construct_array_buffer(target, args)
            }
            "Iterator" => {
                let target = target.ok_or(Stop::TYPE_ERROR)?;
                let prototype = self.native_allocation_prototype(target, "Iterator.prototype")?;
                self.charge(1)?;
                let object = self.heap.allocate(ObjectKind::Ordinary)?;
                self.install_native_prototype(object, Some(&prototype), "Object.prototype")?;
                Ok(Value::Object(object))
            }
            "Array" => {
                let prototype = target
                    .map(|target| self.native_allocation_prototype(target, "Array.prototype"))
                    .transpose()?;
                if let [Value::Number(length)] = args {
                    if !(0.0..=f64::from(u32::MAX)).contains(length) || length.fract() != 0.0 {
                        return Err(Stop::RANGE_ERROR);
                    }
                    self.charge(1)?;
                    let array = self.heap.allocate_array(*length as u32)?;
                    self.install_native_prototype(array, prototype.as_ref(), "Array.prototype")?;
                    return Ok(Value::Object(array));
                }
                self.charge(1)?;
                let array = self.heap.allocate_array(args.len() as u32)?;
                self.install_native_prototype(array, prototype.as_ref(), "Array.prototype")?;
                for (index, item) in args.iter().enumerate() {
                    self.charge(1)?;
                    self.heap
                        .set_property(array, &key_units(&index.to_string()), item)?;
                }
                Ok(Value::Object(array))
            }
            _ => Err(Stop::UNSUPPORTED),
        }
    }

    fn array_like_length(&mut self, receiver: &Value) -> VmResult<u32> {
        let length = self.get_property(receiver, &key_units("length"))?;
        let length = self.number(&length)?.trunc().max(0.0);
        if length > f64::from(MAX_ARRAY_WORK) {
            return Err(Stop::Resource("array-length"));
        }
        Ok(length as u32)
    }

    fn array_map(&mut self, receiver: &Value, args: &[Value]) -> VmResult<Value> {
        let boxed = if self.profile.has_boxed_scalars() {
            Some(self.box_iteration_receiver(receiver)?)
        } else {
            self.box_reflection_primitive(receiver)?
        };
        let receiver = boxed.as_ref().unwrap_or(receiver);
        let length = self.array_like_length(receiver)?;
        let mapper = argument(args, 0);
        if !self.is_callable(mapper)? {
            return Err(Stop::TYPE_ERROR);
        }
        let this_arg = argument(args, 1);
        self.charge(1)?;
        let mapped = self.heap.allocate_array(length)?;
        for index in 0..length {
            let key = key_units(&index.to_string());
            self.charge(1)?;
            if self.has_binding_property(receiver, &key)? {
                let item = self.get_property(receiver, &key)?;
                let result = self.call(
                    this_arg,
                    mapper,
                    &[item, Value::Number(f64::from(index)), receiver.clone()],
                )?;
                if let Value::BigInt(payload) = &result {
                    self.charge((9 + 2 * key.len() + 2 * (1 + payload.len())) as u64)?;
                }
                self.heap.set_property(mapped, &key, &result)?;
            }
        }
        Ok(Value::Object(mapped))
    }

    fn array_join(&mut self, receiver: &Value, separator: &Value) -> VmResult<Value> {
        let boxed = if self.profile.has_boxed_scalars() {
            Some(self.box_iteration_receiver(receiver)?)
        } else {
            self.box_reflection_primitive(receiver)?
        };
        let receiver = boxed.as_ref().unwrap_or(receiver);
        let length = self.array_like_length(receiver)?;
        let separator = if matches!(separator, Value::Undefined) {
            vec![u16::from(b',')]
        } else {
            let separator = self.primitive(separator, true)?;
            self.string(&separator)?
        };
        let mut string = Vec::new();
        for index in 0..length {
            self.charge(1)?;
            let item = self.get_property(receiver, &key_units(&index.to_string()))?;
            let units = if matches!(item, Value::Undefined | Value::Null) {
                Vec::new()
            } else {
                let item = self.primitive(&item, true)?;
                self.string(&item)?
            };
            let separator = if index == 0 { &[][..] } else { &separator[..] };
            let added = separator.len() + units.len();
            if string.len() + added > crate::vm::MAX_STRING_UNITS {
                return Err(Stop::Resource("string-code-units"));
            }
            self.charge_units(added)?;
            string.extend(separator);
            string.extend(units);
        }
        Ok(Value::String(string))
    }

    fn object_assign(&mut self, args: &[Value]) -> VmResult<Value> {
        let target = self.box_iteration_receiver(argument(args, 0))?;
        for source in args.iter().skip(1) {
            if matches!(source, Value::Null | Value::Undefined) {
                continue;
            }
            let source = self.box_iteration_receiver(source)?;
            self.with_guest_own_keys(&source, |vm, keys| {
                for key in keys {
                    vm.charge(1)?;
                    let enumerable = vm
                        .proxy_observed_own_property(&source, &key, true)?
                        .is_some_and(|property| property.enumerable());
                    if enumerable {
                        let value = vm.get_binding_property(&source, &key, true)?;
                        if !vm.guest_set(&target, &target, &key, &value, true)? {
                            return Err(Stop::TYPE_ERROR);
                        }
                    }
                }
                Ok(())
            })?;
        }
        Ok(target)
    }

    fn with_object_own_property<T>(
        &mut self,
        object: &Value,
        key: &PropertyKey,
        operation: impl FnOnce(&mut Self, Option<OwnProperty>) -> VmResult<T>,
    ) -> VmResult<T> {
        if self.profile.has_proxy()
            && matches!(object, Value::Object(id)
                if self.heap.proxy_brand(*id)? == Some(ObjectKind::Proxy))
        {
            return self.with_proxy_scratch_scope(|vm| {
                vm.reserve_proxy_scratch(key.encoded_width())?;
                let property = vm.proxy_observed_own_property(object, key, true)?;
                if let Some(property) = &property {
                    vm.retain_own_property(property)?;
                }
                operation(vm, property)
            });
        }
        let property = self.binding_own_property(object, key)?;
        operation(self, property)
    }

    fn descriptor_object(&mut self, property: OwnProperty) -> VmResult<Value> {
        self.charge(1)?;
        let object = self.heap.allocate(ObjectKind::Ordinary)?;
        let fields =
            Self::complete_descriptor_fields(property, self.profile.has_object_descriptors());
        for (key, value) in fields {
            self.charge(1)?;
            self.heap.set_property(object, &key_units(key), &value)?;
        }
        Ok(Value::Object(object))
    }

    fn descriptor_field(&mut self, object: &Value, name: &str) -> VmResult<Option<Value>> {
        let key = key_units(name);
        self.charge(1)?;
        if self.has_binding_property(object, &key)? {
            return self.get_property(object, &key).map(Some);
        }
        Ok(None)
    }

    fn define_binding_property(
        &mut self,
        input: &Value,
        key: &PropertyKey,
        descriptor_object: &Value,
    ) -> VmResult<()> {
        let patch = self.capture_descriptor(descriptor_object, None)?;
        self.apply_descriptor(input, key, patch)
    }

    fn capture_descriptor(
        &mut self,
        descriptor_object: &Value,
        budget: Option<ValueBudget>,
    ) -> VmResult<DescriptorPatch> {
        if !is_object(descriptor_object) {
            return Err(Stop::TYPE_ERROR);
        }
        let enumerable = self
            .select_descriptor_field(descriptor_object, budget, "enumerable")?
            .as_ref()
            .map(truthy);
        let configurable = self
            .select_descriptor_field(descriptor_object, budget, "configurable")?
            .as_ref()
            .map(truthy);
        let value = self.select_descriptor_field(descriptor_object, budget, "value")?;
        let writable = self
            .select_descriptor_field(descriptor_object, budget, "writable")?
            .as_ref()
            .map(truthy);
        let getter = self.select_descriptor_field(descriptor_object, budget, "get")?;
        if let Some(getter) = &getter {
            if !matches!(getter, Value::Undefined) && !self.is_callable(getter)? {
                return Err(Stop::TYPE_ERROR);
            }
        }
        let setter = self.select_descriptor_field(descriptor_object, budget, "set")?;
        if let Some(setter) = &setter {
            if !matches!(setter, Value::Undefined) && !self.is_callable(setter)? {
                return Err(Stop::TYPE_ERROR);
            }
        }
        let patch = DescriptorPatch {
            enumerable,
            configurable,
            value,
            writable,
            getter,
            setter,
        };
        if patch.is_accessor() && patch.is_data() {
            return Err(Stop::TYPE_ERROR);
        }
        Ok(patch)
    }

    fn apply_descriptor(
        &mut self,
        input: &Value,
        key: &PropertyKey,
        patch: DescriptorPatch,
    ) -> VmResult<()> {
        let applied = if self.is_guest_proxy(input)? {
            self.guest_define_own_property(input, key, patch)?
        } else {
            self.try_apply_descriptor(input, key, patch, false)?
        };
        if applied {
            Ok(())
        } else {
            Err(Stop::TYPE_ERROR)
        }
    }

    pub(super) fn try_apply_descriptor(
        &mut self,
        input: &Value,
        key: &PropertyKey,
        patch: DescriptorPatch,
        bounded: bool,
    ) -> VmResult<bool> {
        let accessor = patch.is_accessor();
        let data = patch.is_data();
        let DescriptorPatch {
            enumerable,
            configurable,
            value,
            writable,
            getter,
            setter,
        } = patch;
        let desc = indexed::IndexedDescriptor {
            value: value.as_ref(),
            writable,
            enumerable,
            configurable,
            accessor,
        };
        if let Some(accepted) =
            self.try_define_indexed_property(input, key, desc, Self::number, |_| Ok(()))?
        {
            return Ok(accepted);
        }
        let old = if bounded {
            self.proxy_observed_own_property(input, key, true)?
        } else {
            self.binding_own_property(input, key)?
        };
        let absent = old.is_none();
        let old_configurable = old.as_ref().is_some_and(OwnProperty::configurable);
        let old_enumerable = old.as_ref().is_some_and(OwnProperty::enumerable);
        let old_writable = old.as_ref().is_some_and(OwnProperty::writable);
        if old.is_some()
            && !old_configurable
            && (configurable == Some(true) || enumerable.is_some_and(|v| v != old_enumerable))
        {
            return Ok(false);
        }
        let enumerable = enumerable.unwrap_or(old_enumerable);
        let configurable = configurable.unwrap_or(old_configurable);
        let old_accessor = matches!(old, Some(OwnProperty::Accessor { .. }));
        if old.is_some()
            && !old_configurable
            && ((old_accessor && data) || (!old_accessor && accessor))
        {
            return Ok(false);
        }
        let next = if accessor || old_accessor && !data {
            let (old_get, old_set) = match old {
                Some(OwnProperty::Accessor { get, set, .. }) => (get, set),
                _ => (None, None),
            };
            let get = getter.map_or_else(
                || old_get.clone(),
                |value| (!matches!(value, Value::Undefined)).then_some(value),
            );
            let set = setter.map_or_else(
                || old_set.clone(),
                |value| (!matches!(value, Value::Undefined)).then_some(value),
            );
            if old_accessor && !old_configurable && (get != old_get || set != old_set) {
                return Ok(false);
            }
            OwnProperty::Accessor {
                get,
                set,
                enumerable,
                configurable,
            }
        } else {
            let had_data = old.is_some() && !old_accessor;
            let old_value = old
                .and_then(OwnProperty::into_data)
                .unwrap_or(Value::Undefined);
            let value = value.unwrap_or_else(|| old_value.clone());
            let writable = writable.unwrap_or(old_writable);
            if had_data
                && !old_configurable
                && !old_writable
                && (writable || !self.descriptor_same_value(&value, &old_value)?)
            {
                return Ok(false);
            }
            if matches!(input, Value::Object(_)) {
                self.meter_bigint_property_write(key, &value, writable, enumerable, configurable)?;
            }
            descriptor(value, writable, enumerable, configurable)
        };

        if let Value::Object(object) = input {
            let absent = if bounded {
                absent
            } else {
                self.binding_own_property_validated(input, key)?.is_none()
            };
            if absent && !self.heap.is_extensible(*object)? {
                return Ok(false);
            }
            let accepted = match (key, next) {
                (
                    PropertyKey::String(key),
                    OwnProperty::Accessor {
                        get,
                        set,
                        enumerable,
                        configurable,
                    },
                ) => self
                    .heap
                    .define_accessor(*object, key, get, set, enumerable, configurable)?,
                (
                    key,
                    OwnProperty::Accessor {
                        get,
                        set,
                        enumerable,
                        configurable,
                    },
                ) if key.symbol_key().is_some() => self.heap.define_symbol_accessor(
                    *object,
                    key.symbol_key().unwrap(),
                    get,
                    set,
                    enumerable,
                    configurable,
                )?,
                (
                    PropertyKey::String(key),
                    OwnProperty::DataDescriptor {
                        value,
                        writable,
                        enumerable,
                        configurable,
                    },
                ) => self.heap.define_data_property(
                    *object,
                    key,
                    &value,
                    writable,
                    enumerable,
                    configurable,
                )?,
                (
                    key,
                    OwnProperty::DataDescriptor {
                        value,
                        writable,
                        enumerable,
                        configurable,
                    },
                ) if key.symbol_key().is_some() => self.heap.define_symbol_data_property(
                    *object,
                    key.symbol_key().unwrap(),
                    &value,
                    writable,
                    enumerable,
                    configurable,
                )?,
                _ => return Err(invalid_code("invalid replacement descriptor")),
            };
            return Ok(accepted);
        }
        if bounded {
            Ok(!absent)
        } else {
            Ok(self.binding_own_property_validated(input, key)?.is_some())
        }
    }
}

impl<G: StoreGroup> Vm<'_, G> {
    fn descriptor_same_value(&mut self, left: &Value, right: &Value) -> VmResult<bool> {
        self.validate_equality_symbols(left, right, &mut [None; 2])?;
        self.charge_bigint_equality(left, right)?;
        Ok(match (left, right) {
            (Value::Number(left), Value::Number(right)) => {
                left.to_bits() == right.to_bits() || left.is_nan() && right.is_nan()
            }
            _ => left == right,
        })
    }
}
