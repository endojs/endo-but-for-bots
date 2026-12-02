use std::rc::Rc;

use crate::{
    compiler::MethodKind,
    heap::{
        decode_value_for_profile, encode_value, method_home::method_home_key, ObjectId, ObjectKind,
        Value, MAX_STRING_UNITS,
    },
    program_wire::{read_artifact_len, resolve_identity_for_profile, ProgramError},
    store::{Change, PointKey, Space, StoreError, StoreGroup},
};

use super::{
    compartment_global, corrupt, invalid_code, lexical_key, read_point, realm::PropertyKey,
    scoped_key, Cell, Frame, Stop, Vm, VmResult, MAX_CALL_DEPTH,
};

const MAX_CAPTURE_SCOPES: usize = 256;
const MAX_ARROW_THIS_BYTES: usize = 1 + 2 * MAX_STRING_UNITS;
const CLOSURE_HEADER_BYTES: usize = 52;
pub(crate) const MAX_CLOSURE_BYTES: usize = CLOSURE_HEADER_BYTES + 8 * MAX_CAPTURE_SCOPES;

pub(super) struct Closure {
    pub(super) code: [u8; 32],
    pub(super) function: u32,
    pub(super) compartment: u64,
    pub(super) global: ObjectId,
    pub(super) scopes: Vec<ObjectId>,
}

impl Closure {
    fn encode(&self) -> Vec<u8> {
        let mut record = Vec::with_capacity(CLOSURE_HEADER_BYTES + 8 * self.scopes.len());
        record.extend_from_slice(&self.code);
        record.extend_from_slice(&self.function.to_be_bytes());
        record.extend_from_slice(&self.compartment.to_be_bytes());
        record.extend_from_slice(&self.global.to_bytes());
        for scope in &self.scopes {
            record.extend_from_slice(&scope.to_bytes());
        }
        record
    }

    fn decode(record: &[u8]) -> Result<Self, StoreError> {
        let Some((header, scopes)) = record.split_at_checked(CLOSURE_HEADER_BYTES) else {
            return Err(corrupt("short function record"));
        };
        let (scopes, rest) = scopes.as_chunks::<8>();
        if !rest.is_empty() || scopes.len() > MAX_CAPTURE_SCOPES {
            return Err(corrupt("invalid capture table"));
        }
        let function = u32::from_be_bytes(header[32..36].try_into().expect("function index range"));
        if function == 0 {
            return Err(corrupt("Script entry cannot be a closure"));
        }
        Ok(Self {
            code: header[..32].try_into().expect("code address range"),
            function,
            compartment: u64::from_be_bytes(header[36..44].try_into().expect("compartment range")),
            global: ObjectId::read(&header[44..52])?,
            scopes: scopes
                .iter()
                .map(|id| ObjectId::read(id))
                .collect::<Result<_, _>>()?,
        })
    }
}

pub(crate) const CLOSURE_PREFIX: &[u8] = b"script-closure/";

#[cfg(feature = "browser-cli")]
pub(crate) fn transfer_closure_entry(record: &[u8]) -> Result<([u8; 32], u32), StoreError> {
    let closure = Closure::decode(record)?;
    Ok((closure.code, closure.function))
}

pub(crate) fn closure_key(id: ObjectId) -> PointKey {
    PointKey {
        space: Space::Execution,
        key: [CLOSURE_PREFIX, &id.to_bytes()].concat(),
    }
}

pub(crate) fn arrow_this_key(id: ObjectId) -> PointKey {
    PointKey {
        space: Space::Execution,
        key: [b"script-arrow-this/".as_slice(), &id.to_bytes()].concat(),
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
        let code = self
            .frame
            .code
            .ok_or_else(|| invalid_code("closure requires installed code"))?;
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
                    .get((function - 1) as usize)
                    .ok_or_else(|| invalid_code("missing function body"))
            })
            .transpose()?;
        let method = entry.and_then(|entry| entry.method);
        let home = match (method, literal_home) {
            (Some(_), Some(home)) if property_name.is_some() => Some(home),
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
        let mut record = Closure {
            code,
            function,
            compartment: self.frame.compartment,
            global: self.frame.global,
            scopes: self.frame.scopes.iter().flatten().copied().collect(),
        };
        let name = match property_name {
            Some(PropertyKey::DynamicSymbol(id)) => {
                let description = self.dynamic_symbol_description(*id)?;
                let prefix = literal_function_name_prefix(method);
                let width = prefix.len() + description.as_ref().map_or(0, |text| text.len() + 2);
                if width > MAX_STRING_UNITS {
                    return Err(Stop::Resource("string-code-units"));
                }
                self.charge_units(width)?;
                let mut name = Vec::with_capacity(width);
                name.extend(prefix.encode_utf16());
                if let Some(text) = description {
                    name.push(u16::from(b'['));
                    name.extend(text);
                    name.push(u16::from(b']'));
                }
                name
            }
            key => {
                let name = match key {
                    Some(key) => literal_function_name(key, method)?,
                    None => entry.map_or_else(Vec::new, |entry| entry.name.clone()),
                };
                self.charge_units(name.len())?;
                name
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
                record.scopes.push(scope);
            }
            let arity = entry
                .formals
                .map_or(entry.parameters.len(), |formals| formals.arity)
                as u16;
            if entry.is_generator {
                self.heap
                    .define_generator_function_metadata(id, name, arity)?;
                let parent = self.realm_intrinsic("GeneratorFunction.prototype");
                self.heap.set_prototype_override(id, &parent)?;
                self.charge(1)?;
                let prototype = self.heap.allocate(ObjectKind::Ordinary)?;
                let parent = self.realm_intrinsic("Generator.prototype");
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
            } else {
                self.heap.define_function_metadata(id, name, arity)?;
            }
            if self.profile.has_bindings() && constructible {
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
            if entry.is_arrow {
                self.charge(1)?;
                if let Value::String(units) = &self.frame.receiver {
                    let length = units.len();
                    if length > MAX_STRING_UNITS {
                        return Err(Stop::Resource("string-code-units"));
                    }
                    self.charge_units(length)?;
                }
                changes.push(Change::Put(
                    arrow_this_key(id),
                    encode_value(&self.frame.receiver),
                ));
            }
        }
        changes.push(Change::Put(closure_key(id), record.encode()));
        self.heap.group().stage(&changes, &[])?;
        Ok((Value::Object(id), method))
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
            return Ok(Some(self.heap.read_method_home(id)?));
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
        if self.profile.has_promise_methods()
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
        if self.call_depth == MAX_CALL_DEPTH {
            return Err(Stop::Resource("call-depth"));
        }
        self.charge(1)?;
        let closure = self.read_closure(id)?;
        if self.profile.has_promises()
            && (compartment_global(self.heap.group(), closure.compartment)? != Some(closure.global)
                || self.checked_kind(closure.global)? != ObjectKind::Ordinary)
        {
            return Err(invalid_code("persisted closure realm mismatch"));
        }
        let program = self.load_closure_program(closure.code)?;
        let function = program
            .functions()
            .get((closure.function - 1) as usize)
            .ok_or_else(|| invalid_code("missing function body"))?;
        self.check_guest_function_kind(id, function)?;
        let method_home = self.restore_method_home(id, function, true)?;
        if self.profile.has_bindings() {
            self.charge(closure.scopes.len() as u64)?;
            self.validate_closure_scopes(id, &closure, function)?;
        }
        let captured_receiver = if function.is_arrow {
            Some(self.read_arrow_this(id)?)
        } else {
            None
        };
        let asynchronous = if function.is_async {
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
        let parameter_scope = self.heap.allocate(ObjectKind::Ordinary)?;
        let mut changes = Vec::with_capacity(function.parameters.len());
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
            changes.push(Change::Put(
                scoped_key(parameter_scope, name),
                cell.encode(),
            ));
        }
        if !function.is_arrow {
            if self.profile.has_bindings() {
                self.charge(1)?; // The implicit arguments cell.
            }
            changes.push(self.create_arguments(
                parameter_scope,
                args,
                function.formals.is_none(),
            )?);
        }
        self.heap.group().stage(&changes, &[])?;
        let mut scopes = closure.scopes;
        scopes.push(parameter_scope);
        let mut frame = Frame::new(
            closure.compartment,
            closure.global,
            captured_receiver.unwrap_or_else(|| receiver.clone()),
            Some(closure.code),
            scopes,
        );
        frame.method_home = method_home;
        frame.async_activation = asynchronous.map(|(activation, _)| activation);
        if function.is_generator {
            frame.generator_activation =
                Some(super::generators::Activation::new(id, closure.function));
        }
        if function.formals.is_some() {
            frame.formal_arguments = Some(super::patterns::FormalArguments {
                values: args.to_vec(),
                cursor: 0,
            });
        }
        let caller = std::mem::replace(&mut self.frame, frame);
        self.call_depth += 1;
        let completion = self.execute(&program, closure.function as usize);
        let result = match asynchronous {
            Some((_, pair)) => self.finish_async(completion, pair),
            None => completion,
        };
        self.call_depth -= 1;
        self.frame = caller;
        result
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
            let name = String::from_utf16(&function.name)
                .map_err(|_| invalid_code("invalid self binding name"))?;
            let cell = self
                .read_cell(scoped_key(*scope, &name))?
                .ok_or_else(|| invalid_code("missing self cell"))?;
            if cell.mutable || cell.value != Some(Value::Object(id)) {
                return Err(invalid_code("invalid closure self cell"));
            }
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
        if compartment_global(self.heap.group(), closure.compartment)? != Some(closure.global)
            || self.checked_kind(closure.global)? != ObjectKind::Ordinary
        {
            return Err(invalid_code("persisted constructor realm mismatch"));
        }
        self.charge(1)?;
        let prototype =
            self.get_property_with_edges(new_target, &super::key_units("prototype"), true)?;
        self.charge(1)?;
        let receiver = self.heap.allocate(ObjectKind::Ordinary)?;
        if matches!(prototype, Value::Object(_) | Value::Native(_))
            && prototype != self.realm_intrinsic("Object.prototype")
        {
            self.write_binding_prototype(receiver, &prototype)?;
        }
        let receiver = Value::Object(receiver);
        let result = self.call_function(id, &receiver, args)?;
        Ok(if matches!(result, Value::Object(_) | Value::Native(_)) {
            result
        } else {
            receiver
        })
    }

    pub(super) fn read_arrow_this(&mut self, id: ObjectId) -> VmResult<Value> {
        self.charge(1)?;
        let record = read_point(self.heap.group(), arrow_this_key(id), MAX_ARROW_THIS_BYTES)?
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
        let program = resolve_identity_for_profile(self.heap.group(), &code, self.profile)
            .map_err(invalid_artifact)?;
        let program = Rc::new(program);
        self.code_cache.insert(code, Rc::clone(&program));
        Ok(program)
    }

    fn create_arguments(
        &mut self,
        parameter_scope: ObjectId,
        args: &[Value],
        mutable: bool,
    ) -> VmResult<Change> {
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
        let cell = Cell {
            mutable,
            value: Some(Value::Object(id)),
        };
        Ok(Change::Put(
            scoped_key(parameter_scope, "arguments"),
            cell.encode(),
        ))
    }
}

fn literal_function_name_prefix(method: Option<MethodKind>) -> &'static str {
    match method {
        Some(MethodKind::Getter) => "get ",
        Some(MethodKind::Setter) => "set ",
        _ => "",
    }
}

fn literal_function_name(key: &PropertyKey, method: Option<MethodKind>) -> VmResult<Vec<u16>> {
    let prefix = literal_function_name_prefix(method);
    let symbol_prefix = "[Symbol.";
    let width = prefix.len()
        + match key {
            PropertyKey::String(units) => units.len(),
            PropertyKey::Symbol(symbol) => symbol_prefix.len() + symbol.name().len() + 1,
            PropertyKey::DynamicSymbol(_) => unreachable!("dynamic Symbol name has its own path"),
        };
    if width > MAX_STRING_UNITS {
        return Err(Stop::Resource("string-code-units"));
    }
    let mut units = Vec::with_capacity(width);
    units.extend(prefix.encode_utf16());
    match key {
        PropertyKey::String(key) => units.extend_from_slice(key),
        PropertyKey::Symbol(symbol) => {
            units.extend(symbol_prefix.encode_utf16());
            units.extend(symbol.name().encode_utf16());
            units.push(u16::from(b']'));
        }
        PropertyKey::DynamicSymbol(_) => unreachable!("dynamic Symbol name has its own path"),
    }
    Ok(units)
}
