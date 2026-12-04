use core::num::{NonZeroU32, NonZeroU64};
use std::rc::Rc;

pub(crate) use pigiron_closure_record::MAX_RECORD_BYTES as MAX_CLOSURE_BYTES;
use pigiron_closure_record::{self as closure_codec, ClosureRecord, MAX_CAPTURE_SCOPES};

use crate::{
    compiler::{ClassName, ClassRole, MethodKind},
    heap::{
        classes::{class_constructor_key, class_member_key, ClassConstructor, ClassMember},
        decode_value_for_profile, encode_value,
        method_home::method_home_key,
        promise::IntrinsicCapability,
        ObjectId, ObjectKind, Value, MAX_STRING_UNITS,
    },
    program_wire::{
        read_artifact_len, resolve_identity_for_profile, resolve_identity_with_bigint_debit,
        ProgramError, WireError,
    },
    store::{Change, PointKey, Space, StoreError, StoreGroup},
};

use super::{
    compartment_global, corrupt, invalid_code, lexical_key, read_point, realm::PropertyKey,
    scoped_key, Cell, Frame, Stop, Vm, VmResult, MAX_CALL_DEPTH,
};

struct CallContext<'a> {
    method_home: Option<ObjectId>,
    receiver: &'a Value,
    new_target: Value,
    derived: Option<super::derived::DerivedContext>,
    class_companion: Option<ClassConstructor>,
}

const MAX_ARROW_THIS_BYTES: usize = 1 + 2 * MAX_STRING_UNITS;

#[derive(Clone)]
pub(crate) struct Closure {
    pub(crate) code: [u8; 32],
    pub(crate) function: u32,
    pub(crate) compartment: u64,
    pub(crate) global: ObjectId,
    pub(crate) scopes: Vec<ObjectId>,
}

impl Closure {
    pub(crate) fn decode(record: &[u8]) -> Result<Self, StoreError> {
        let record =
            closure_codec::decode(record).ok_or_else(|| corrupt("invalid closure record"))?;
        Ok(Self {
            code: record.code,
            function: record.function.get(),
            compartment: record.compartment,
            global: record.global.into(),
            scopes: record.scopes.into_iter().map(ObjectId::from).collect(),
        })
    }
}

fn capture_id(id: ObjectId) -> Result<NonZeroU64, StoreError> {
    id.nonzero()
        .ok_or_else(|| corrupt("zero closure object identity"))
}

pub(crate) const CLOSURE_PREFIX: &[u8] = b"script-closure/";

#[cfg(feature = "checkpoint-transfer")]
pub(crate) fn transfer_closure_entry(record: &[u8]) -> Result<([u8; 32], u32, u64), StoreError> {
    let closure = Closure::decode(record)?;
    Ok((closure.code, closure.function, closure.compartment))
}

pub(crate) fn closure_key(id: ObjectId) -> PointKey {
    PointKey {
        space: Space::Execution,
        key: [CLOSURE_PREFIX, &id.to_bytes()].concat(),
    }
}

pub(crate) const ARROW_RECEIVER_PREFIX: &[u8] = b"script-arrow-this/";

pub(crate) fn arrow_this_key(id: ObjectId) -> PointKey {
    PointKey {
        space: Space::Execution,
        key: [ARROW_RECEIVER_PREFIX, &id.to_bytes()].concat(),
    }
}

pub(super) fn global_function_key(compartment: u64, name: &str) -> PointKey {
    PointKey {
        space: Space::Execution,
        key: [
            b"script-function-name/".as_slice(),
            &compartment.to_be_bytes(),
            name.as_bytes(),
        ]
        .concat(),
    }
}

#[derive(Clone, Copy)]
pub(super) enum ClassFormation<'a> {
    Constructor(ClassConstructor, &'a ClassName, Option<&'a str>),
    Member(ClassMember, Option<&'a [u16]>),
}

impl<G: StoreGroup> Vm<'_, G> {
    pub(super) fn ensure_function_name(&mut self, name: &str) -> VmResult<()> {
        let lexical = lexical_key(self.frame.compartment, name);
        if super::IMMUTABLE_GLOBALS.contains(&name) || self.read_cell(lexical)?.is_some() {
            return Err(Stop::SYNTAX_ERROR);
        }
        Ok(())
    }

    pub(super) fn declare_global_function(&mut self, name: &str, value: &Value) -> VmResult<()> {
        let key = super::key_units(name);
        self.set_property(&Value::Object(self.frame.global), &key, value)?;
        self.heap.group().stage(
            &[Change::Put(
                global_function_key(self.frame.compartment, name),
                vec![1],
            )],
            &[],
        )?;
        Ok(())
    }

    pub(super) fn make_function(&mut self, function: u32) -> VmResult<Value> {
        self.make_literal_callable(function, None, None)
            .map(|(value, _)| value)
    }

    pub(super) fn make_literal_callable(
        &mut self,
        function: u32,
        property_name: Option<&PropertyKey>,
        literal_home: Option<ObjectId>,
    ) -> VmResult<(Value, Option<MethodKind>)> {
        self.make_guest_callable(function, property_name, literal_home, None)
    }

    pub(super) fn make_guest_callable(
        &mut self,
        function: u32,
        property_name: Option<&PropertyKey>,
        literal_home: Option<ObjectId>,
        class: Option<ClassFormation<'_>>,
    ) -> VmResult<(Value, Option<MethodKind>)> {
        let code = self
            .frame
            .code
            .ok_or_else(|| invalid_code("closure requires installed code"))?;
        let function = NonZeroU32::new(function)
            .ok_or_else(|| invalid_code("Script entry cannot be a closure"))?;
        let program = if self.profile.has_async() {
            Some(self.load_closure_program(code)?)
        } else {
            None
        };
        let entry = program
            .as_ref()
            .map(|program| {
                program
                    .functions()
                    .get((function.get() - 1) as usize)
                    .ok_or_else(|| invalid_code("missing function body"))
            })
            .transpose()?;
        let role = entry.and_then(|entry| entry.class_role);
        let class_constructor = match (class, role) {
            (None, None) | (Some(ClassFormation::Member(..)), Some(ClassRole::Member)) => None,
            (
                Some(ClassFormation::Constructor(companion, ..)),
                Some(
                    ClassRole::DefaultConstructor
                    | ClassRole::ExplicitConstructor
                    | ClassRole::DefaultDerivedConstructor
                    | ClassRole::ExplicitDerivedConstructor,
                ),
            ) => Some(companion),
            _ => {
                return Err(invalid_code(
                    "callable creation disagrees with verified class role",
                ))
            }
        };
        let method = entry.and_then(|entry| entry.method);
        let home = match (method, literal_home) {
            (None, None)
                if matches!(
                    role,
                    Some(ClassRole::ExplicitConstructor | ClassRole::ExplicitDerivedConstructor)
                ) =>
            {
                class_constructor.map(|companion| companion.prototype)
            }
            (Some(_), Some(home)) if property_name.is_some() || role == Some(ClassRole::Member) => {
                Some(home)
            }
            (None, None) if entry.is_some_and(|entry| entry.inherits_home) => Some(
                self.frame
                    .method_home
                    .ok_or_else(|| invalid_code("missing active method home"))?,
            ),
            (None, None) => None,
            _ => return Err(invalid_code("method definition has invalid home")),
        };
        let has_self = entry.is_some_and(|entry| entry.has_self_binding);
        let count = self.frame.scopes.iter().flatten().count() + usize::from(has_self);
        if count > MAX_CAPTURE_SCOPES {
            return Err(Stop::Resource("capture-scopes"));
        }
        self.charge(count as u64)?;
        let mut record = ClosureRecord {
            code,
            function,
            compartment: self.frame.compartment,
            global: capture_id(self.frame.global)?,
            scopes: self
                .frame
                .scopes
                .iter()
                .flatten()
                .copied()
                .map(capture_id)
                .collect::<Result<_, _>>()?,
        };
        let name = match class {
            Some(ClassFormation::Constructor(_, mode, binding)) => {
                self.class_constructor_name(mode, binding)?
            }
            Some(ClassFormation::Member(_, Some(name))) => {
                self.string_callable_name(name, method, false)?
            }
            _ => {
                let explicit = entry.map_or(&[][..], |entry| entry.name.as_slice());
                self.callable_name(property_name, method, explicit, false)?
            }
        };
        if self.profile.has_bindings() {
            self.charge(1)?;
        }
        let constructible = entry
            .is_some_and(|f| !f.is_async && !f.is_generator && !f.is_arrow && f.method.is_none());
        let id = if method.is_some() {
            self.heap.allocate_method_function()?
        } else {
            self.heap.allocate_guest_function(constructible)?
        };
        let mut changes = Vec::with_capacity(3);
        if let Some(home) = home {
            self.charge(1)?;
            changes.push(Change::Put(method_home_key(id), home.to_bytes().to_vec()));
        }
        if let Some(entry) = entry {
            if has_self {
                let self_name = String::from_utf16(&entry.name)
                    .map_err(|_| invalid_code("invalid self binding name"))?;
                self.charge(1)?;
                let scope = self.heap.allocate(ObjectKind::Ordinary)?;
                self.add_cell(
                    scoped_key(scope, &self_name),
                    false,
                    Some(Value::Object(id)),
                )?;
                record.scopes.push(capture_id(scope)?);
            }
            let arity = entry
                .formals
                .map_or(entry.parameters.len(), |formals| formals.arity)
                as u16;
            if entry.is_generator {
                self.heap
                    .define_function_metadata_length_first(id, name, arity)?;
                let parent = self.realm_intrinsic(if entry.is_async {
                    "AsyncGeneratorFunction.prototype"
                } else {
                    "GeneratorFunction.prototype"
                });
                self.heap.set_prototype_override(id, &parent)?;
                self.charge(1)?;
                let prototype = self.heap.allocate(ObjectKind::Ordinary)?;
                let parent = self.realm_intrinsic(if entry.is_async {
                    "AsyncGenerator.prototype"
                } else {
                    "Generator.prototype"
                });
                self.heap.set_prototype_override(prototype, &parent)?;
                self.charge(1)?;
                if !self.heap.define_data_property(
                    id,
                    &super::key_units("prototype"),
                    &Value::Object(prototype),
                    true,
                    false,
                    false,
                )? {
                    return Err(invalid_code(
                        "fresh generator function prototype was rejected",
                    ));
                }
            } else if class_constructor.is_some() {
                self.charge(2)?;
                self.heap
                    .define_function_metadata_length_first(id, name, arity)?;
            } else {
                self.heap.define_function_metadata(id, name, arity)?;
            }
            if let Some(companion) = class_constructor {
                self.charge(1)?;
                if !self.heap.define_data_property(
                    id,
                    &super::key_units("prototype"),
                    &Value::Object(companion.prototype),
                    false,
                    false,
                    false,
                )? {
                    return Err(invalid_code(
                        "fresh class prototype descriptor was rejected",
                    ));
                }
                self.charge(1)?;
                if !self.heap.define_data_property(
                    companion.prototype,
                    &super::key_units("constructor"),
                    &Value::Object(id),
                    true,
                    false,
                    true,
                )? {
                    return Err(invalid_code(
                        "fresh class constructor backlink was rejected",
                    ));
                }
            } else if self.profile.has_bindings() && constructible {
                self.charge(1)?;
                let prototype = self.heap.allocate(ObjectKind::Ordinary)?;
                self.charge(1)?;
                if !self.heap.define_data_property(
                    id,
                    &super::key_units("prototype"),
                    &Value::Object(prototype),
                    true,
                    false,
                    false,
                )? {
                    return Err(invalid_code(
                        "fresh ordinary function descriptor was rejected",
                    ));
                }
                self.charge(1)?;
                if !self.heap.define_data_property(
                    prototype,
                    &super::key_units("constructor"),
                    &Value::Object(id),
                    true,
                    false,
                    true,
                )? {
                    return Err(invalid_code(
                        "fresh ordinary function descriptor was rejected",
                    ));
                }
            }
            if entry.captures_derived_receiver {
                changes.push(self.capture_derived_arrow(id)?);
            } else if entry.is_arrow {
                self.charge(1)?;
                if let Value::String(units) = &self.frame.receiver {
                    let length = units.len();
                    if length > MAX_STRING_UNITS {
                        return Err(Stop::Resource("string-code-units"));
                    }
                    self.charge_units(length)?;
                }
                let key = arrow_this_key(id);
                if let Value::BigInt(payload) = &self.frame.receiver {
                    self.charge((key.key.len() + 2 * (1 + payload.len())) as u64)?;
                }
                changes.push(Change::Put(key, encode_value(&self.frame.receiver)));
            }
        }
        if let Some(program) = &program {
            if program.class_arrow_home(function.get()).is_some() {
                let constructor = self
                    .frame
                    .element_origin
                    .ok_or_else(|| invalid_code("missing active synthetic class arrow origin"))?;
                let receiver = self.frame.receiver.clone();
                self.validate_class_element_arrow(
                    id,
                    &Closure {
                        code,
                        function: function.get(),
                        compartment: record.compartment,
                        global: record.global.into(),
                        scopes: record.scopes.iter().copied().map(ObjectId::from).collect(),
                    },
                    program,
                    constructor,
                    home,
                    &receiver,
                )?;
                self.charge(1)?;
                changes.push(Change::Put(
                    crate::heap::classes::class_element_arrow_key(id),
                    constructor.to_bytes().to_vec(),
                ));
            }
        }
        if entry.is_some_and(|entry| entry.captures_new_target) {
            if program
                .as_ref()
                .is_some_and(|program| program.class_arrow_new_target_is_synthetic(function.get()))
                && self.frame.new_target != Value::Undefined
            {
                return Err(invalid_code(
                    "synthetic arrow captured a defined new.target",
                ));
            }
            changes.push(self.capture_new_target(id)?);
        }
        let bytes = closure_codec::encode(&record).ok_or(Stop::Resource("capture-scopes"))?;
        if let Some(formation) = class {
            self.charge(1)?;
            let change = match formation {
                ClassFormation::Constructor(companion, ..) => {
                    self.charge(1)?;
                    Change::Put(class_constructor_key(id), companion.encode())
                }
                ClassFormation::Member(companion, _) => {
                    Change::Put(class_member_key(id), companion.encode())
                }
            };
            changes.push(change);
        }
        changes.push(Change::Put(closure_key(id), bytes));
        self.heap.group().stage(&changes, &[])?;
        Ok((Value::Object(id), method))
    }

    fn class_constructor_name(
        &mut self,
        mode: &ClassName,
        binding: Option<&str>,
    ) -> VmResult<Vec<u16>> {
        match mode {
            ClassName::Binding => {
                let name = binding.unwrap_or("");
                self.charge_name_units(name.encode_utf16().count(), true)?;
                Ok(name.encode_utf16().collect())
            }
            ClassName::Inferred(name) => {
                self.charge_name_units(name.len(), true)?;
                Ok(name.clone())
            }
            ClassName::FieldKey => {
                let key = self
                    .frame
                    .field_key
                    .take()
                    .ok_or_else(|| invalid_code("missing active field name"))?;
                let result = self.callable_name(Some(&key), None, &[], true);
                self.frame.field_key = Some(key);
                result
            }
            ClassName::Computed => {
                let key = match self.object_literal_pending_key()? {
                    Value::String(units) => {
                        self.charge_name_units(units.len(), true)?;
                        let Value::String(units) = self.object_literal_pending_key()? else {
                            return Err(invalid_code("computed class name changed"));
                        };
                        return Ok(units.clone());
                    }
                    Value::Symbol(symbol) => PropertyKey::Symbol(*symbol),
                    Value::DynamicSymbol(symbol) => PropertyKey::DynamicSymbol(*symbol),
                    _ => return Err(invalid_code("invalid computed class name")),
                };
                self.callable_name(Some(&key), None, &[], true)
            }
        }
    }

    fn callable_name(
        &mut self,
        key: Option<&PropertyKey>,
        method: Option<MethodKind>,
        explicit: &[u16],
        per_unit: bool,
    ) -> VmResult<Vec<u16>> {
        match key {
            Some(PropertyKey::DynamicSymbol(id)) => {
                let description = self.dynamic_symbol_description(*id)?;
                let prefix = literal_function_name_prefix(method);
                let width = prefix.len() + description.as_ref().map_or(0, |text| text.len() + 2);
                self.charge_name_units(width, per_unit)?;
                let mut name = Vec::with_capacity(width);
                name.extend(prefix.encode_utf16());
                if let Some(text) = description {
                    name.push(u16::from(b'['));
                    name.extend(text);
                    name.push(u16::from(b']'));
                }
                Ok(name)
            }
            Some(key) => self.literal_function_name(key, method, per_unit),
            None => {
                self.charge_units(explicit.len())?;
                Ok(explicit.to_vec())
            }
        }
    }

    fn literal_function_name(
        &mut self,
        key: &PropertyKey,
        method: Option<MethodKind>,
        per_unit: bool,
    ) -> VmResult<Vec<u16>> {
        match key {
            PropertyKey::String(units) => self.string_callable_name(units, method, per_unit),
            PropertyKey::Symbol(symbol) => {
                let prefix = literal_function_name_prefix(method);
                let symbol_prefix = "[Symbol.";
                let width = prefix.len() + symbol_prefix.len() + symbol.name().len() + 1;
                self.charge_name_units(width, per_unit)?;
                let mut units = Vec::with_capacity(width);
                units.extend(prefix.encode_utf16());
                units.extend(symbol_prefix.encode_utf16());
                units.extend(symbol.name().encode_utf16());
                units.push(u16::from(b']'));
                Ok(units)
            }
            PropertyKey::DynamicSymbol(_) => unreachable!("dynamic Symbol name has its own path"),
        }
    }

    fn string_callable_name(
        &mut self,
        key: &[u16],
        method: Option<MethodKind>,
        per_unit: bool,
    ) -> VmResult<Vec<u16>> {
        let prefix = literal_function_name_prefix(method);
        let width = prefix.len() + key.len();
        self.charge_name_units(width, per_unit)?;
        let mut units = Vec::with_capacity(width);
        units.extend(prefix.encode_utf16());
        units.extend_from_slice(key);
        Ok(units)
    }

    fn charge_name_units(&mut self, width: usize, per_unit: bool) -> VmResult<()> {
        if width > MAX_STRING_UNITS {
            return Err(Stop::Resource("string-code-units"));
        }
        if per_unit {
            self.charge(width as u64)
        } else {
            self.charge_units(width)
        }
    }

    pub(super) fn restore_method_home(
        &mut self,
        id: ObjectId,
        function: &crate::compiler::Function,
        charge_home: bool,
    ) -> VmResult<Option<ObjectId>> {
        if !self.profile.has_object_methods() {
            return Ok(None);
        }
        if self.heap.is_method_function(id)? != function.method.is_some() {
            return Err(invalid_code(
                "closure metadata disagrees with verified method kind",
            ));
        }
        if function.inherits_home && !self.heap.is_plain_function(id)? {
            return Err(invalid_code(
                "lexically homed arrow requires the plain function kind",
            ));
        }
        if function.method.is_some() || function.inherits_home {
            if charge_home {
                self.charge(1)?;
            }
            let home = if function.inherits_home && self.profile.supports_base_classes() {
                self.heap.read_homed_object(id, true)?
            } else {
                self.heap.read_method_home(id)?
            };
            return Ok(Some(home));
        }
        Ok(None)
    }

    // The fixed kind supports IsConstructor without fetching code. When execution
    // already has the verified function, check both representations before entry.
    pub(super) fn check_guest_function_kind(
        &mut self,
        id: ObjectId,
        function: &crate::compiler::Function,
    ) -> VmResult<()> {
        if matches!(
            function.class_role,
            Some(ClassRole::FieldInitializer | ClassRole::StaticBlock)
        ) {
            return Err(invalid_code("private class entry represented by a Closure"));
        }
        if function.class_role.is_none()
            && self.profile.has_promise_methods()
            && self.heap.is_constructible_guest_function(id)?
                != (!function.is_async
                    && !function.is_generator
                    && !function.is_arrow
                    && function.method.is_none())
        {
            return Err(invalid_code(
                "closure metadata disagrees with verified constructor kind",
            ));
        }
        if self.profile.supports_new_target()
            && function.is_arrow
            && (!self.heap.is_plain_function(id)?
                || self.heap.is_compartment_constructor(id)?
                || self.heap.resolver_slots(id)?.is_some()
                || self.heap.promise_callback(id)?.is_some())
        {
            return Err(invalid_code("invalid lexical arrow callee kind"));
        }
        if function.is_generator {
            if function.method.is_none() && !self.heap.is_plain_function(id)? {
                return Err(invalid_code("standalone generator is not a plain function"));
            }
            let prototype = self
                .heap
                .prototype_override(id)?
                .ok_or_else(|| invalid_code("missing explicit generator function prototype"))?;
            self.check_value_reference(&prototype)?;
            if self.heap.is_compartment_constructor(id)?
                || super::read_point(self.heap.group(), arrow_this_key(id), 0)?.is_some()
            {
                return Err(invalid_code("invalid generator callee metadata"));
            }
        }
        Ok(())
    }

    pub(super) fn call_function(
        &mut self,
        id: ObjectId,
        receiver: &Value,
        args: &[Value],
    ) -> VmResult<Value> {
        self.call_function_with_target(id, receiver, None, args)
    }

    fn call_function_with_target(
        &mut self,
        id: ObjectId,
        receiver: &Value,
        constructor_target: Option<Value>,
        args: &[Value],
    ) -> VmResult<Value> {
        if self.call_depth == MAX_CALL_DEPTH {
            return Err(Stop::Resource("call-depth"));
        }
        self.charge(1)?;
        let closure = self.read_closure(id)?;
        if !self.profile.supports_base_classes() && self.profile.has_promises() {
            self.validate_ordinary_closure_realm(&closure)?;
        }
        let program = self.load_closure_program(closure.code)?;
        let function = program
            .functions()
            .get((closure.function - 1) as usize)
            .ok_or_else(|| invalid_code("missing function body"))?;
        self.check_guest_function_kind(id, function)?;
        if self.profile.supports_base_classes() && function.class_role.is_none() {
            self.validate_ordinary_closure_realm(&closure)?;
        }
        self.validate_private_captures(&closure, &program)?;
        let method_home = self.invocation_method_home(id, &closure, &program, function, true)?;
        self.invoke_guest_function(
            (id, closure),
            &program,
            method_home,
            receiver,
            constructor_target,
            args,
        )
    }

    pub(super) fn call_selected_private_accessor(
        &mut self,
        program: &crate::compiler::ScriptProgram,
        method: super::private_classes::SelectedPrivateMethod,
        receiver: &Value,
        args: &[Value],
    ) -> VmResult<Value> {
        if self.call_depth == MAX_CALL_DEPTH {
            return Err(Stop::Resource("call-depth"));
        }
        self.charge(1)?;
        let function = program
            .functions()
            .get((method.closure.function - 1) as usize)
            .ok_or_else(|| invalid_code("missing selected private accessor body"))?;
        if !matches!(
            function.method,
            Some(MethodKind::Getter | MethodKind::Setter)
        ) {
            return Err(invalid_code(
                "private accessor slot selected another method kind",
            ));
        }
        self.check_guest_function_kind(method.id, function)?;
        self.validate_private_captures_except(&method.closure, program, Some(method.owner_scope))?;
        self.invoke_guest_function(
            (method.id, method.closure),
            program,
            Some(method.home),
            receiver,
            None,
            args,
        )
    }

    fn invoke_guest_function(
        &mut self,
        (id, closure): (ObjectId, Closure),
        program: &crate::compiler::ScriptProgram,
        method_home: Option<ObjectId>,
        receiver: &Value,
        constructor_target: Option<Value>,
        args: &[Value],
    ) -> VmResult<Value> {
        let function = &program.functions()[(closure.function - 1) as usize];
        let new_target = match constructor_target {
            Some(target) => target,
            None => self
                .read_new_target(id, function, program, &closure)?
                .unwrap_or(Value::Undefined),
        };
        if matches!(
            function.class_role,
            Some(
                ClassRole::ExplicitConstructor
                    | ClassRole::DefaultConstructor
                    | ClassRole::ExplicitDerivedConstructor
                    | ClassRole::DefaultDerivedConstructor
            )
        ) {
            let error = self.guest_error_object(super::GuestError::TypeError)?;
            return Err(Stop::Throw(error));
        }
        if self.profile.has_bindings() && function.class_role.is_none() {
            self.charge(closure.scopes.len() as u64)?;
            self.validate_closure_scopes(id, &closure, function)?;
        }
        let derived = if function.captures_derived_receiver {
            Some(
                self.restore_derived_arrow(
                    id,
                    &closure,
                    program,
                    function.captures_new_target.then_some(&new_target),
                )?
                .0,
            )
        } else {
            None
        };
        self.activate_function(
            closure,
            program,
            id,
            CallContext {
                method_home,
                receiver,
                new_target,
                derived,
                class_companion: None,
            },
            args,
        )
    }

    pub(super) fn validate_ordinary_closure_realm(&mut self, closure: &Closure) -> VmResult<()> {
        if compartment_global(self.heap.group(), closure.compartment)? != Some(closure.global)
            || self.checked_kind(closure.global)? != ObjectKind::Ordinary
        {
            return Err(invalid_code("persisted closure realm mismatch"));
        }
        Ok(())
    }

    fn activate_function(
        &mut self,
        closure: Closure,
        program: &crate::compiler::ScriptProgram,
        id: ObjectId,
        context: CallContext<'_>,
        args: &[Value],
    ) -> VmResult<Value> {
        let function_index = closure.function as usize;
        let class_role = program.functions()[function_index - 1].class_role;
        let (caller, asynchronous) =
            self.enter_function_frame(closure, program, id, context, args)?;
        self.call_depth += 1;
        let completion = self.execute(program, function_index);
        let result = match (asynchronous, class_role) {
            (Some(pair), _) => self.finish_async(completion, pair),
            (None, Some(ClassRole::ExplicitDerivedConstructor)) => {
                completion.and_then(|value| match value {
                    Value::Object(_) | Value::Native(_) => Ok(value),
                    Value::Undefined => self.load_derived_receiver(),
                    _ => Err(Stop::TYPE_ERROR),
                })
            }
            (None, _) => completion,
        };
        self.call_depth -= 1;
        self.frame = caller;
        result
    }

    // Finish allocating and validating locals before retaining the caller across guest execution.
    #[inline(never)]
    fn enter_function_frame(
        &mut self,
        closure: Closure,
        program: &crate::compiler::ScriptProgram,
        id: ObjectId,
        context: CallContext<'_>,
        args: &[Value],
    ) -> VmResult<(Frame, Option<IntrinsicCapability>)> {
        let function = &program.functions()[(closure.function - 1) as usize];
        let captured_receiver = if function.captures_derived_receiver {
            Some(Value::Undefined)
        } else if function.is_arrow {
            Some(self.read_arrow_this(id)?)
        } else {
            None
        };
        let element_origin = self.restore_class_element_origin(
            id,
            &closure,
            program,
            context.method_home,
            captured_receiver.as_ref(),
        )?;
        let asynchronous = if function.is_async && !function.is_generator {
            Some(self.start_async(id, closure.function, closure.compartment)?)
        } else {
            None
        };
        if !self.profile.has_bindings() {
            self.charge(closure.scopes.len() as u64)?;
        }
        self.charge(function.parameters.len() as u64)?;
        if self.profile.has_bindings() {
            self.charge(1)?;
        }
        let mut derived = context.derived;
        let parameter_scope = if function.class_role == Some(ClassRole::ExplicitDerivedConstructor)
        {
            let binding = crate::heap::derived::DerivedBinding {
                constructor: id,
                target: context.new_target.clone(),
                receiver: None,
            };
            self.charge(1 + binding.width() as u64)?;
            let scope = self.heap.allocate_derived_scope(&binding)?;
            derived = Some(super::derived::DerivedContext {
                scope,
                constructor: id,
                target: context.new_target.clone(),
                fields: self.derived_field_authority(context.class_companion, &closure, program)?,
            });
            scope
        } else {
            self.heap.allocate(ObjectKind::Ordinary)?
        };
        let mut changes = Vec::with_capacity(function.parameters.len());
        let needs_arguments = !function.is_arrow;
        let strict_arguments = self.profile.supports_arguments_object();
        if needs_arguments && strict_arguments {
            self.charge(1)?; // The implicit arguments cell.
            let id = self.create_strict_arguments(args)?;
            changes.push(arguments_cell(parameter_scope, id, false));
        }
        for (index, name) in function.parameters.iter().enumerate() {
            if self.profile.has_bindings() {
                self.charge(1)?;
            }
            let cell = Cell {
                mutable: true,
                value: if function.formals.is_some() {
                    None
                } else {
                    Some(args.get(index).cloned().unwrap_or(Value::Undefined))
                },
            };
            let key = scoped_key(parameter_scope, name);
            self.meter_cell_write(&key, &cell)?;
            changes.push(Change::Put(key, cell.encode()));
        }
        if needs_arguments && !strict_arguments {
            if self.profile.has_bindings() {
                self.charge(1)?; // The implicit arguments cell.
            }
            let id = self.create_legacy_arguments(args)?;
            changes.push(arguments_cell(
                parameter_scope,
                id,
                function.formals.is_none(),
            ));
        }
        self.heap.group().stage(&changes, &[])?;
        let mut scopes = closure.scopes;
        scopes.push(parameter_scope);
        let mut frame = Frame::new(
            closure.compartment,
            closure.global,
            captured_receiver.unwrap_or_else(|| context.receiver.clone()),
            Some(closure.code),
            scopes,
        );
        frame.method_home = context.method_home;
        frame.element_origin = element_origin;
        frame.new_target = context.new_target;
        frame.derived = derived;
        frame.async_activation = asynchronous.map(|(activation, _)| activation);
        if function.is_generator {
            frame.generator_activation =
                Some(super::generators::Activation::new(id, closure.function));
        }
        if function.formals.is_some() {
            for argument in args {
                self.meter_retained_value(argument)?;
            }
            frame.formal_arguments = Some(super::patterns::FormalArguments {
                values: args.to_vec(),
                cursor: 0,
            });
        }
        let caller = std::mem::replace(&mut self.frame, frame);
        Ok((caller, asynchronous.map(|(_, pair)| pair)))
    }

    pub(super) fn validate_closure_scopes(
        &mut self,
        id: ObjectId,
        closure: &Closure,
        function: &crate::compiler::Function,
    ) -> VmResult<()> {
        let mut identities = std::collections::BTreeSet::new();
        for scope in &closure.scopes {
            if !identities.insert(*scope) || self.checked_kind(*scope)? != ObjectKind::Ordinary {
                return Err(invalid_code("invalid captured scope identity"));
            }
        }
        if function.has_self_binding {
            let scope = closure
                .scopes
                .last()
                .ok_or_else(|| invalid_code("missing self scope"))?;
            self.validate_closure_self_cell(id, *scope, &function.name)?;
        }
        Ok(())
    }

    pub(super) fn validate_closure_self_cell(
        &mut self,
        id: ObjectId,
        scope: ObjectId,
        name: &[u16],
    ) -> VmResult<()> {
        let name =
            String::from_utf16(name).map_err(|_| invalid_code("invalid self binding name"))?;
        let cell = self
            .read_cell(scoped_key(scope, &name))?
            .ok_or_else(|| invalid_code("missing self cell"))?;
        if cell.mutable || cell.value != Some(Value::Object(id)) {
            return Err(invalid_code("invalid closure self cell"));
        }
        Ok(())
    }

    pub(super) fn construct_function(
        &mut self,
        id: ObjectId,
        new_target: &Value,
        args: &[Value],
    ) -> VmResult<Value> {
        let closure = self.read_closure(id)?;
        let program = self.load_closure_program(closure.code)?;
        let function = program
            .functions()
            .get((closure.function - 1) as usize)
            .ok_or_else(|| invalid_code("missing constructor body"))?;
        self.check_guest_function_kind(id, function)?;
        self.validate_private_captures(&closure, &program)?;
        if function.is_async
            || function.is_generator
            || function.is_arrow
            || function.method.is_some()
        {
            return Err(Stop::TYPE_ERROR);
        }
        if self.call_depth == MAX_CALL_DEPTH {
            return Err(Stop::Resource("call-depth"));
        }
        let class_role = function.class_role;
        let (class_companion, class_home) = if class_role.is_some() {
            let (companion, home) = self.validate_class_constructor(
                id,
                &closure,
                &program,
                Some(crate::heap::classes::ClassLifecycle::Complete),
            )?;
            if self.profile.supports_public_class_elements()
                && !Self::instance_field_plan(&program, companion)?
                    .instance_fields
                    .is_empty()
            {
                self.check_class_point_owner(id)?;
            }
            (Some(companion), home)
        } else {
            if compartment_global(self.heap.group(), closure.compartment)? != Some(closure.global)
                || self.checked_kind(closure.global)? != ObjectKind::Ordinary
            {
                return Err(invalid_code("persisted constructor realm mismatch"));
            }
            (None, None)
        };
        self.read_new_target(id, function, &program, &closure)?;
        if matches!(
            class_role,
            Some(ClassRole::DefaultDerivedConstructor | ClassRole::ExplicitDerivedConstructor)
        ) {
            self.check_no_derived_arrow_capture(id)?;
        }
        if class_role == Some(ClassRole::DefaultDerivedConstructor) {
            return self.with_call_depth(|vm| {
                let superclass = vm.super_class_snapshot(id)?;
                let receiver = vm.super_class_construct(&superclass, new_target, args)?;
                vm.initialize_instance_fields(
                    &program,
                    id,
                    class_companion.expect("derived class companion"),
                    &closure,
                    &receiver,
                    true,
                )?;
                Ok(receiver)
            });
        }
        if class_role == Some(ClassRole::ExplicitDerivedConstructor) {
            self.charge(1)?;
            return self.activate_function(
                closure,
                &program,
                id,
                CallContext {
                    method_home: class_home,
                    receiver: &Value::Undefined,
                    new_target: new_target.clone(),
                    derived: None,
                    class_companion,
                },
                args,
            );
        }
        self.charge(1)?;
        let prototype =
            self.get_property_with_edges(new_target, &super::key_units("prototype"), true)?;
        if !matches!(prototype, Value::Object(_) | Value::Native(_)) {
            self.check_constructor_fallback_realm(new_target)?;
        }
        self.charge(1)?;
        let receiver = self.heap.allocate(ObjectKind::Ordinary)?;
        if matches!(prototype, Value::Object(_) | Value::Native(_))
            && prototype != self.realm_intrinsic("Object.prototype")
        {
            self.write_binding_prototype(receiver, &prototype)?;
        }
        let receiver = Value::Object(receiver);
        if let Some(companion) = class_companion {
            self.initialize_instance_fields(&program, id, companion, &closure, &receiver, false)?;
        }
        let result = match class_role {
            Some(ClassRole::DefaultConstructor) => return Ok(receiver),
            Some(ClassRole::ExplicitConstructor) => {
                self.charge(1)?;
                self.activate_function(
                    closure,
                    &program,
                    id,
                    CallContext {
                        method_home: class_home,
                        receiver: &receiver,
                        new_target: new_target.clone(),
                        derived: None,
                        class_companion,
                    },
                    args,
                )?
            }
            Some(_) => return Err(invalid_code("wrong class construction dispatch")),
            None => {
                self.call_function_with_target(id, &receiver, Some(new_target.clone()), args)?
            }
        };
        Ok(if matches!(result, Value::Object(_) | Value::Native(_)) {
            result
        } else {
            receiver
        })
    }

    pub(super) fn read_arrow_this(&mut self, id: ObjectId) -> VmResult<Value> {
        self.charge(1)?;
        let record = self
            .read_bigint_value_point(&arrow_this_key(id), MAX_ARROW_THIS_BYTES, 0)?
            .ok_or_else(|| invalid_code("missing arrow receiver"))?;
        // Meter the UTF-16 copy using the encoded length before decoding.
        if let [5, units @ ..] = record.as_slice() {
            if units.len() % 2 != 0 {
                return Err(invalid_code("invalid arrow receiver string"));
            }
            self.charge_units(units.len() / 2)?;
        }
        let value = decode_value_for_profile(&record, self.profile)?;
        self.check_value_reference(&value)?;
        Ok(value)
    }

    pub(super) fn read_closure(&mut self, id: ObjectId) -> VmResult<Closure> {
        let record = read_point(self.heap.group(), closure_key(id), MAX_CLOSURE_BYTES)?
            .ok_or_else(|| invalid_code("missing function record"))?;
        Ok(Closure::decode(&record)?)
    }

    pub(super) fn closure_home(&mut self, id: ObjectId) -> VmResult<u64> {
        Ok(self.read_closure(id)?.compartment)
    }

    pub(super) fn load_closure_program(
        &mut self,
        code: [u8; 32],
    ) -> VmResult<Rc<crate::compiler::ScriptProgram>> {
        self.load_verified_program(code, self.meter_artifact_loads)
    }

    pub(super) fn load_verified_program(
        &mut self,
        code: [u8; 32],
        meter_artifact: bool,
    ) -> VmResult<Rc<crate::compiler::ScriptProgram>> {
        if let Some(program) = self.code_cache.get(&code) {
            return Ok(Rc::clone(program));
        }
        let invalid_artifact = |error| match error {
            ProgramError::Store(error) => Stop::Store(error),
            _ => invalid_code("invalid persisted function code"),
        };
        if meter_artifact {
            self.charge(1)?;
            let len = read_artifact_len(self.heap.group(), &code).map_err(invalid_artifact)?;
            self.charge(len as u64)?;
        }
        let fuel = &mut self.fuel;
        let mut depleted = false;
        let program = if self.profile.supports_bigint_primitive() {
            resolve_identity_with_bigint_debit(self.heap.group(), &code, self.profile, |width| {
                if Self::debit(fuel, width).is_err() {
                    depleted = true;
                    return Err(WireError::Bounds);
                }
                Ok(())
            })
        } else {
            resolve_identity_for_profile(self.heap.group(), &code, self.profile)
        };
        if depleted {
            return Err(Stop::Fuel);
        }
        let program = program.map_err(invalid_artifact)?;
        let program = Rc::new(program);
        self.code_cache.insert(code, Rc::clone(&program));
        Ok(program)
    }

    fn create_legacy_arguments(&mut self, args: &[Value]) -> VmResult<ObjectId> {
        self.charge(args.len() as u64)?;
        let id = self.heap.allocate(ObjectKind::Ordinary)?;
        self.heap.set_property(
            id,
            &super::key_units("length"),
            &Value::Number(args.len() as f64),
        )?;
        for (index, value) in args.iter().enumerate() {
            self.heap
                .set_property(id, &super::key_units(&index.to_string()), value)?;
        }
        Ok(id)
    }

    pub(super) fn create_strict_arguments(&mut self, args: &[Value]) -> VmResult<ObjectId> {
        self.charge(1)?;
        let id = self.heap.allocate(ObjectKind::Arguments)?;
        let defined = self.heap.define_data_property(
            id,
            &super::key_units("length"),
            &Value::Number(args.len() as f64),
            true,
            false,
            true,
        )?;
        if !defined {
            return Err(invalid_code("arguments object rejected length definition"));
        }
        for (index, value) in args.iter().enumerate() {
            let units = match value {
                Value::String(units) => units.len(),
                _ => 0,
            };
            if units > MAX_STRING_UNITS {
                return Err(Stop::Resource("string-code-units"));
            }
            self.charge(1 + (units as u64).div_ceil(64))?;
            let key = super::key_units(&index.to_string());
            if let Value::BigInt(payload) = value {
                self.charge((9 + 2 * key.len() + 2 * (1 + payload.len())) as u64)?;
            }
            let defined = self
                .heap
                .define_data_property(id, &key, value, true, true, true)?;
            if !defined {
                return Err(invalid_code("arguments object rejected index definition"));
            }
        }
        self.charge(1)?;
        let iterator = self
            .profile
            .manifest()
            .symbol("iterator")
            .ok_or_else(|| invalid_code("missing well-known iterator symbol"))?;
        let values = self.realm_intrinsic("Array.prototype.values");
        let defined = self
            .heap
            .define_symbol_data_property(id, iterator, &values, true, false, true)?;
        if !defined {
            return Err(invalid_code(
                "arguments object rejected iterator definition",
            ));
        }
        self.charge(1)?;
        let thrower = self.realm_intrinsic("ThrowTypeError");
        let defined = self.heap.define_accessor(
            id,
            &super::key_units("callee"),
            Some(thrower.clone()),
            Some(thrower),
            false,
            false,
        )?;
        if !defined {
            return Err(invalid_code("arguments object rejected callee definition"));
        }
        Ok(id)
    }
}

pub(super) fn arguments_cell(parameter_scope: ObjectId, id: ObjectId, mutable: bool) -> Change {
    let cell = Cell {
        mutable,
        value: Some(Value::Object(id)),
    };
    Change::Put(scoped_key(parameter_scope, "arguments"), cell.encode())
}

fn literal_function_name_prefix(method: Option<MethodKind>) -> &'static str {
    match method {
        Some(MethodKind::Getter) => "get ",
        Some(MethodKind::Setter) => "set ",
        _ => "",
    }
}
