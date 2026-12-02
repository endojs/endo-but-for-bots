use std::rc::Rc;

use crate::{
    heap::{ObjectId, ObjectKind, Value},
    program_wire::{resolve_identity_for_profile, ProgramError},
    store::{Change, PointKey, Space, StoreError, StoreGroup},
};

use super::{
    compartment_global, corrupt, invalid_code, lexical_key, read_point, scoped_key, Cell, Frame,
    Stop, Vm, VmResult, MAX_CALL_DEPTH,
};

const MAX_CAPTURE_SCOPES: usize = 256;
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

fn closure_key(id: ObjectId) -> PointKey {
    PointKey {
        space: Space::Execution,
        key: [b"script-closure/".as_slice(), &id.to_bytes()].concat(),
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
        let code = self
            .frame
            .code
            .ok_or_else(|| invalid_code("closure requires installed code"))?;
        let count = self.frame.scopes.iter().flatten().count();
        if count > MAX_CAPTURE_SCOPES {
            return Err(Stop::Resource("capture-scopes"));
        }
        self.charge(count as u64)?;
        let record = Closure {
            code,
            function,
            compartment: self.frame.compartment,
            global: self.frame.global,
            scopes: self.frame.scopes.iter().flatten().copied().collect(),
        };
        let metadata = if self.profile == crate::compiler::ScriptProfile::Async {
            let program = self.load_closure_program(code)?;
            let entry = program
                .functions()
                .get((function - 1) as usize)
                .ok_or_else(|| invalid_code("missing function body"))?;
            self.charge_units(entry.name.len())?;
            Some((entry.name.clone(), entry.parameters.len() as u16))
        } else {
            None
        };
        let id = self.heap.allocate(ObjectKind::Function)?;
        if let Some((name, arity)) = metadata {
            self.heap.define_function_metadata(id, name, arity)?;
        }
        self.heap
            .group()
            .stage(&[Change::Put(closure_key(id), record.encode())], &[])?;
        Ok(Value::Object(id))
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
        let asynchronous = if function.is_async {
            Some(self.start_async(id, closure.function, closure.compartment)?)
        } else {
            None
        };
        self.charge(closure.scopes.len() as u64)?;
        self.charge(function.parameters.len() as u64)?;
        let parameter_scope = self.heap.allocate(ObjectKind::Ordinary)?;
        let mut changes = Vec::with_capacity(function.parameters.len());
        for (index, name) in function.parameters.iter().enumerate() {
            let cell = Cell {
                mutable: true,
                value: Some(args.get(index).cloned().unwrap_or(Value::Undefined)),
            };
            changes.push(Change::Put(
                scoped_key(parameter_scope, name),
                cell.encode(),
            ));
        }
        changes.push(self.create_arguments(parameter_scope, args)?);
        self.heap.group().stage(&changes, &[])?;
        let mut scopes = closure.scopes;
        scopes.push(parameter_scope);
        let mut frame = Frame::new(
            closure.compartment,
            closure.global,
            receiver.clone(),
            Some(closure.code),
            scopes,
        );
        frame.async_activation = asynchronous.map(|(activation, _)| activation);
        let caller = std::mem::replace(&mut self.frame, frame);
        self.call_depth += 1;
        let completion = self.execute(&function.ops, false);
        let result = match asynchronous {
            Some((_, pair)) => self.finish_async(completion, pair),
            None => completion,
        };
        self.call_depth -= 1;
        self.frame = caller;
        result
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
        if let Some(program) = self.code_cache.get(&code) {
            return Ok(Rc::clone(program));
        }
        let program = resolve_identity_for_profile(self.heap.group(), &code, self.profile)
            .map_err(|error| match error {
                ProgramError::Store(error) => Stop::Store(error),
                _ => invalid_code("invalid persisted function code"),
            })?;
        let program = Rc::new(program);
        self.code_cache.insert(code, Rc::clone(&program));
        Ok(program)
    }

    fn create_arguments(&mut self, parameter_scope: ObjectId, args: &[Value]) -> VmResult<Change> {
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
            mutable: true,
            value: Some(Value::Object(id)),
        };
        Ok(Change::Put(
            scoped_key(parameter_scope, "arguments"),
            cell.encode(),
        ))
    }
}
