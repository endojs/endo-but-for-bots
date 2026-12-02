//! Execute trusted Script programs in the private checkpoint overlay.

mod closures;
mod native;
mod values;

use std::{
    collections::{BTreeMap, BTreeSet},
    rc::Rc,
};

use crate::{
    compiler::{Binding, Op, ScriptProgram},
    heap::{decode_value, encode_value, Heap, Native, ObjectId, ObjectKind, Value},
    program_wire::{resolve, ProgramError},
    store::{problem, Change, PointKey, Space, StoreError, StoreErrorKind, StoreGroup},
};

pub const SCHEDULE: &str = "pigiron-script-work-1";
const STACK_LIMIT: usize = 1_024;
const MAX_STRING_UNITS: usize = 65_536;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Endowment {
    pub name: String,
    pub tag: u32,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FuelAccounting {
    pub schedule: &'static str,
    pub initial: u64,
    pub consumed: u64,
    pub remaining: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DeliveryProgress {
    Quiescent {
        fuel: FuelAccounting,
    },
    FuelExhausted {
        fuel: FuelAccounting,
    },
    ResourceExhausted {
        resource: &'static str,
        fuel: FuelAccounting,
    },
    Rejected,
}

const IMMUTABLE_GLOBALS: [&str; 3] = ["undefined", "Infinity", "NaN"];
const RESERVED_ENDOWMENTS: [&str; 4] = ["globalThis", "eval", "Function", "__proto__"];

/// Provision a compartment in the group before beginning a delivery.
pub fn create_compartment(
    group: &mut impl StoreGroup,
    compartment: u64,
    endowments: &[Endowment],
) -> Result<(), StoreError> {
    let bindings = BTreeMap::from([
        ("undefined", Value::Undefined),
        ("Infinity", Value::Number(f64::INFINITY)),
        ("NaN", Value::Number(f64::NAN)),
        ("Map", Value::Native(Native::Map)),
        ("Uint8Array", Value::Native(Native::Uint8Array)),
    ]);
    let mut names = BTreeSet::new();
    for endowment in endowments {
        let name = endowment.name.as_str();
        if name.is_empty()
            || name.len() > MAX_STRING_UNITS
            || RESERVED_ENDOWMENTS.contains(&name)
            || bindings.contains_key(name)
            || !names.insert(name)
        {
            return Err(problem(StoreErrorKind::Conflict, "invalid endowment name"));
        }
    }
    let key = compartment_key(compartment);
    if read_point(group, key.clone())?.is_some() {
        return Err(problem(
            StoreErrorKind::Conflict,
            "compartment already exists",
        ));
    }
    let mut heap = Heap::for_initialization(group);
    let global = heap.allocate(ObjectKind::Ordinary)?;
    for (name, value) in bindings {
        heap.set_property(global, &key_units(name), &value)?;
    }
    for endowment in endowments {
        let identity = heap.allocate(ObjectKind::Function)?;
        let value = Value::Native(Native::ByteOut {
            identity,
            tag: endowment.tag,
        });
        heap.set_property(global, &key_units(&endowment.name), &value)?;
    }
    heap.set_property(global, &key_units("globalThis"), &Value::Object(global))?;
    heap.group().stage_group(&[
        Change::Put(key, global.to_bytes().to_vec()),
        Change::Put(global_identity_key(global), vec![1]),
    ])
}

/// Resolve the persistent global object for trusted administrative initialization.
pub fn compartment_global(
    group: &mut impl StoreGroup,
    compartment: u64,
) -> Result<Option<ObjectId>, StoreError> {
    read_point(group, compartment_key(compartment))?
        .as_deref()
        .map(ObjectId::read)
        .transpose()
}

/// Run one Script input. The caller owns publication and must abandon the group
/// after a storage or engine failure. JavaScript completion stays inside the VM.
pub fn run_delivery(
    group: &mut impl StoreGroup,
    compartment: u64,
    source: &str,
    budget: u64,
) -> Result<DeliveryProgress, StoreError> {
    evaluate_delivery(group, compartment, source, budget).map(|(progress, _)| progress)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum GuestError {
    TypeError,
    ReferenceError,
    RangeError,
    SyntaxError,
    Unsupported,
}

#[cfg(feature = "conformance-cli")]
#[derive(Debug)]
pub enum Evaluation {
    Completed(Value),
    Abrupt(GuestError),
}

/// The conformance runner can observe Script completion inside its own test store.
#[cfg(feature = "conformance-cli")]
pub fn evaluate(
    group: &mut impl StoreGroup,
    compartment: u64,
    source: &str,
    budget: u64,
) -> Result<(DeliveryProgress, Option<Evaluation>), StoreError> {
    let (progress, completion) = evaluate_delivery(group, compartment, source, budget)?;
    let completion = completion.map(|value| match value {
        Ok(value) => Evaluation::Completed(value),
        Err(error) => Evaluation::Abrupt(error),
    });
    Ok((progress, completion))
}

fn evaluate_delivery(
    group: &mut impl StoreGroup,
    compartment: u64,
    source: &str,
    budget: u64,
) -> Result<(DeliveryProgress, Option<Result<Value, GuestError>>), StoreError> {
    let Some(global) = compartment_global(group, compartment)? else {
        return Ok((DeliveryProgress::Rejected, None));
    };
    if source.len() > crate::compiler::MAX_SOURCE_BYTES {
        return Ok((DeliveryProgress::Rejected, None));
    }
    let program = match resolve(group, compartment, source) {
        Ok(program) => Rc::new(program),
        Err(ProgramError::Ungranted) => return Ok((DeliveryProgress::Rejected, None)),
        Err(ProgramError::Store(error)) => return Err(error),
        Err(_) => return Err(corrupt("invalid admitted Script")),
    };
    let identity = program
        .identity()
        .ok_or_else(|| corrupt("missing admitted Script identity"))?;
    group.begin_delivery()?;
    let mut vm = Vm {
        heap: Heap::new(group),
        frame: Frame::new(
            compartment,
            global,
            Value::Object(global),
            program.identity(),
            Vec::new(),
        ),
        call_depth: 0,
        code_cache: BTreeMap::from([(identity, Rc::clone(&program))]),
        fuel: FuelAccounting {
            schedule: SCHEDULE,
            initial: budget,
            consumed: 0,
            remaining: budget,
        },
        output_records: 0,
        output_bytes: 0,
    };
    let result = vm.execute(program.ops(), true);
    let fuel = vm.fuel;
    let group = vm.heap.group();
    match result {
        Ok(value) => {
            group.finish_delivery()?;
            Ok((DeliveryProgress::Quiescent { fuel }, Some(Ok(value))))
        }
        Err(Stop::Abrupt(error)) => {
            group.finish_delivery()?;
            Ok((DeliveryProgress::Quiescent { fuel }, Some(Err(error))))
        }
        Err(Stop::Fuel) => {
            group.discard_delivery()?;
            Ok((DeliveryProgress::FuelExhausted { fuel }, None))
        }
        Err(Stop::Resource(resource)) => {
            group.discard_delivery()?;
            Ok((DeliveryProgress::ResourceExhausted { resource, fuel }, None))
        }
        Err(Stop::Store(error)) => Err(error),
    }
}

#[derive(Debug)]
enum Stop {
    // A JavaScript exception ends this slice's only job.
    Abrupt(GuestError),
    Fuel,
    Resource(&'static str),
    Store(StoreError),
}

impl Stop {
    const TYPE_ERROR: Self = Self::Abrupt(GuestError::TypeError);
    const REFERENCE_ERROR: Self = Self::Abrupt(GuestError::ReferenceError);
    const RANGE_ERROR: Self = Self::Abrupt(GuestError::RangeError);
    const SYNTAX_ERROR: Self = Self::Abrupt(GuestError::SyntaxError);
    const UNSUPPORTED: Self = Self::Abrupt(GuestError::Unsupported);
}

impl From<StoreError> for Stop {
    fn from(error: StoreError) -> Self {
        Self::Store(error)
    }
}

type VmResult<T> = Result<T, Stop>;

struct Cell {
    mutable: bool,
    value: Option<Value>,
}

struct Frame {
    compartment: u64,
    global: ObjectId,
    receiver: Value,
    code: Option<[u8; 32]>,
    operands: Vec<Value>,
    scopes: Vec<Option<ObjectId>>,
    completion: Option<Value>,
    saved_completions: Vec<Option<Value>>,
}

impl Frame {
    fn new(
        compartment: u64,
        global: ObjectId,
        receiver: Value,
        code: Option<[u8; 32]>,
        scopes: Vec<ObjectId>,
    ) -> Self {
        Self {
            compartment,
            global,
            receiver,
            code,
            operands: Vec::new(),
            scopes: scopes.into_iter().map(Some).collect(),
            completion: None,
            saved_completions: Vec::new(),
        }
    }
}

struct Vm<'a, G: StoreGroup> {
    heap: Heap<'a, G>,
    frame: Frame,
    call_depth: u32,
    code_cache: BTreeMap<[u8; 32], Rc<ScriptProgram>>,
    fuel: FuelAccounting,
    output_records: u32,
    output_bytes: u32,
}

fn compartment_key(compartment: u64) -> PointKey {
    PointKey {
        space: Space::Root,
        key: [b"script-global/".as_slice(), &compartment.to_be_bytes()].concat(),
    }
}

fn global_identity_key(global: ObjectId) -> PointKey {
    PointKey {
        space: Space::Root,
        key: [b"script-global-identity/".as_slice(), &global.to_bytes()].concat(),
    }
}

fn lexical_key(compartment: u64, name: &str) -> PointKey {
    PointKey {
        space: Space::Execution,
        key: [
            b"script-lexical/".as_slice(),
            &compartment.to_be_bytes(),
            name.as_bytes(),
        ]
        .concat(),
    }
}

fn scoped_key(scope: ObjectId, name: &str) -> PointKey {
    PointKey {
        space: Space::Execution,
        key: [
            b"script-scope/".as_slice(),
            &scope.to_bytes(),
            name.as_bytes(),
        ]
        .concat(),
    }
}

fn corrupt(message: &str) -> StoreError {
    problem(StoreErrorKind::Corrupt, message)
}

fn invalid_code(message: &str) -> Stop {
    Stop::Store(corrupt(message))
}

fn read_point(group: &mut impl StoreGroup, key: PointKey) -> Result<Option<Vec<u8>>, StoreError> {
    let mut values = group.read(&[key])?;
    values
        .pop()
        .ok_or_else(|| corrupt("missing store point result"))
}

fn key_units(name: &str) -> Vec<u16> {
    name.encode_utf16().collect()
}

fn immutable_global(key: &[u16]) -> bool {
    IMMUTABLE_GLOBALS
        .iter()
        .any(|name| name.encode_utf16().eq(key.iter().copied()))
}

impl Cell {
    fn decode(data: &[u8]) -> Result<Self, StoreError> {
        let (flags, rest) = data
            .split_first()
            .ok_or_else(|| corrupt("empty lexical cell"))?;
        let value = match flags {
            0 | 1 if rest.is_empty() => None,
            2 | 3 => Some(decode_value(rest)?),
            _ => return Err(corrupt("invalid lexical cell encoding")),
        };
        Ok(Self {
            mutable: flags & 1 != 0,
            value,
        })
    }

    fn encode(&self) -> Vec<u8> {
        let mut flags = u8::from(self.mutable);
        if let Some(value) = &self.value {
            flags |= 2;
            let mut bytes = vec![flags];
            bytes.extend(encode_value(value));
            bytes
        } else {
            vec![flags]
        }
    }

    fn assign(&mut self, value: Value, initialize: bool) -> VmResult<()> {
        if initialize {
            if self.value.is_some() {
                return Err(invalid_code("initializing an initialized binding"));
            }
        } else if self.value.is_none() {
            return Err(Stop::REFERENCE_ERROR);
        } else if !self.mutable {
            return Err(Stop::TYPE_ERROR);
        }
        self.value = Some(value);
        Ok(())
    }
}

impl<G: StoreGroup> Vm<'_, G> {
    fn charge(&mut self, work: u64) -> VmResult<()> {
        if !pigiron_fuel_balance::debit(&mut self.fuel.remaining, work) {
            return Err(Stop::Fuel);
        }
        self.fuel.consumed = self.fuel.initial - self.fuel.remaining;
        Ok(())
    }

    fn charge_units(&mut self, count: usize) -> VmResult<()> {
        self.charge((count as u64).div_ceil(64))
    }

    fn push(&mut self, value: Value) -> VmResult<()> {
        if self.frame.operands.len() == STACK_LIMIT {
            return Err(Stop::Resource("operands"));
        }
        self.frame.operands.push(value);
        Ok(())
    }

    fn pop(&mut self) -> VmResult<Value> {
        self.frame
            .operands
            .pop()
            .ok_or_else(|| invalid_code("operand underflow"))
    }

    fn take(&mut self, count: usize) -> VmResult<Vec<Value>> {
        let start = self
            .frame
            .operands
            .len()
            .checked_sub(count)
            .ok_or_else(|| invalid_code("operand underflow"))?;
        Ok(self.frame.operands.split_off(start))
    }

    fn read_cell(&mut self, key: PointKey) -> VmResult<Option<Cell>> {
        read_point(self.heap.group(), key)?
            .map(|data| Cell::decode(&data).map_err(Stop::from))
            .transpose()
    }

    fn enter_scope(&mut self, bindings: &[Binding], global: bool) -> VmResult<()> {
        self.charge(bindings.len() as u64)?;
        let scope = if global {
            None
        } else {
            let scope = if bindings.is_empty() {
                None
            } else {
                Some(self.heap.allocate(ObjectKind::Ordinary)?)
            };
            self.frame.scopes.push(scope);
            scope
        };
        let mut changes = Vec::with_capacity(bindings.len());
        for binding in bindings {
            let key = if let Some(scope) = scope {
                scoped_key(scope, &binding.name)
            } else {
                let key = lexical_key(self.frame.compartment, &binding.name);
                if IMMUTABLE_GLOBALS.contains(&binding.name.as_str())
                    || self.read_cell(key.clone())?.is_some()
                    || read_point(
                        self.heap.group(),
                        closures::global_function_key(self.frame.compartment, &binding.name),
                    )?
                    .is_some()
                {
                    return Err(Stop::SYNTAX_ERROR);
                }
                key
            };
            let cell = Cell {
                mutable: binding.mutable,
                value: None,
            };
            changes.push(Change::Put(key, cell.encode()));
        }
        if !changes.is_empty() {
            self.heap.group().stage(&changes, &[])?;
        }
        Ok(())
    }

    fn find_binding(&mut self, name: &str) -> VmResult<Option<(PointKey, Cell)>> {
        for index in (0..self.frame.scopes.len()).rev() {
            let Some(scope) = self.frame.scopes[index] else {
                continue;
            };
            self.charge(1)?;
            let key = scoped_key(scope, name);
            if let Some(cell) = self.read_cell(key.clone())? {
                return Ok(Some((key, cell)));
            }
        }
        let key = lexical_key(self.frame.compartment, name);
        Ok(self.read_cell(key.clone())?.map(|cell| (key, cell)))
    }

    fn load(&mut self, name: &str) -> VmResult<Option<Value>> {
        if let Some((_, cell)) = self.find_binding(name)? {
            return cell.value.map(Some).ok_or(Stop::REFERENCE_ERROR);
        }
        let key = key_units(name);
        if self.heap.has_property(self.frame.global, &key)? {
            return Ok(Some(self.heap.get_property(self.frame.global, &key)?));
        }
        Ok(None)
    }

    fn write_binding(&mut self, name: &str, value: Value, initialize: bool) -> VmResult<()> {
        let target = if initialize {
            let key = match self.frame.scopes.last() {
                Some(Some(scope)) => scoped_key(*scope, name),
                Some(None) => return Err(invalid_code("initialization in an empty block")),
                None => lexical_key(self.frame.compartment, name),
            };
            let cell = self
                .read_cell(key.clone())?
                .ok_or_else(|| invalid_code("missing declaration"))?;
            Some((key, cell))
        } else {
            self.find_binding(name)?
        };
        if let Some((key, mut cell)) = target {
            cell.assign(value, initialize)?;
            self.heap
                .group()
                .stage(&[Change::Put(key, cell.encode())], &[])?;
            return Ok(());
        }
        let key = key_units(name);
        let global = self.frame.global;
        if !self.heap.has_property(global, &key)? {
            return Err(Stop::REFERENCE_ERROR);
        }
        self.set_property(&Value::Object(global), &key, &value)
    }

    fn execute(&mut self, ops: &[Op], script: bool) -> VmResult<Value> {
        let mut pc = 0;
        loop {
            let op = ops
                .get(pc)
                .ok_or_else(|| invalid_code("invalid instruction address"))?;
            let index = pc;
            pc += 1;
            self.charge(1)?;
            let value = match op {
                Op::Undefined => Value::Undefined,
                Op::Null => Value::Null,
                Op::Bool(value) => Value::Bool(*value),
                Op::Number(value) => Value::Number(*value),
                Op::String(value) => {
                    self.charge_units(value.len())?;
                    Value::String(value.clone())
                }
                Op::This => self.frame.receiver.clone(),
                Op::Load(name) => self.load(name)?.ok_or(Stop::REFERENCE_ERROR)?,
                Op::ResolveTypeof(name) => {
                    let value = self.load(name)?.unwrap_or(Value::Undefined);
                    self.type_of(&value)?
                }
                Op::Object => Value::Object(self.heap.allocate(ObjectKind::Ordinary)?),
                Op::Array(length) => Value::Object(self.heap.allocate_array(*length)?),
                Op::Key => {
                    let value = self.pop()?;
                    Value::String(self.property_key(&value)?)
                }
                Op::Get => {
                    let key = self.pop()?;
                    let receiver = self.pop()?;
                    if matches!(receiver, Value::Undefined | Value::Null) {
                        return Err(Stop::TYPE_ERROR);
                    }
                    let key = self.property_key(&key)?;
                    self.get_property(&receiver, &key)?
                }
                Op::Set => {
                    let value = self.pop()?;
                    let key = self.pop()?;
                    let receiver = self.pop()?;
                    if matches!(receiver, Value::Undefined | Value::Null) {
                        return Err(Stop::TYPE_ERROR);
                    }
                    let key = self.property_key(&key)?;
                    self.set_property(&receiver, &key, &value)?;
                    value
                }
                Op::Define(key) => {
                    let value = self.pop()?;
                    let receiver = self.pop()?;
                    let Value::Object(id) = receiver else {
                        return Err(invalid_code("invalid literal receiver"));
                    };
                    self.charge_units(key.len())?;
                    self.heap.set_property(id, key, &value)?;
                    receiver
                }
                Op::Initialize(name) | Op::Store(name) => {
                    let value = self.pop()?;
                    self.write_binding(name, value.clone(), matches!(op, Op::Initialize(_)))?;
                    value
                }
                Op::Unary(operator) => {
                    let value = self.pop()?;
                    self.unary(*operator, &value)?
                }
                Op::Binary(operator) => {
                    let right = self.pop()?;
                    let left = self.pop()?;
                    self.binary(*operator, &left, &right)?
                }
                Op::Call(arity) => {
                    let args = self.take(*arity as usize)?;
                    let callee = self.pop()?;
                    let receiver = self.pop()?;
                    self.call(&receiver, &callee, &args)?
                }
                Op::Construct(arity) => {
                    let args = self.take(*arity as usize)?;
                    let callee = self.pop()?;
                    self.construct(&callee, &args)?
                }
                Op::Dup | Op::Dup2 => {
                    let count = if matches!(op, Op::Dup) { 1 } else { 2 };
                    let start = self
                        .frame
                        .operands
                        .len()
                        .checked_sub(count)
                        .ok_or_else(|| invalid_code("operand underflow"))?;
                    for i in start..start + count {
                        let value = self.frame.operands[i].clone();
                        self.push(value)?;
                    }
                    continue;
                }
                Op::Pop => {
                    self.pop()?;
                    continue;
                }
                Op::EnterScope(bindings) => {
                    if index == 0 && script {
                        for next in &ops[1..] {
                            match next {
                                Op::MakeFunction(_) => {}
                                Op::DeclareGlobalFunction(name) => {
                                    self.charge(1)?;
                                    self.ensure_function_name(name)?;
                                }
                                _ => break,
                            }
                        }
                    }
                    self.enter_scope(bindings, index == 0 && script)?;
                    continue;
                }
                Op::LeaveScope => {
                    self.frame
                        .scopes
                        .pop()
                        .ok_or_else(|| invalid_code("scope underflow"))?;
                    continue;
                }
                Op::Jump(target) => {
                    pc = *target as usize;
                    continue;
                }
                Op::JumpIfFalse(target) | Op::JumpIfTrue(target) => {
                    let value = self.pop()?;
                    let expected = matches!(op, Op::JumpIfTrue(_));
                    if values::truthy(&value) == expected {
                        pc = *target as usize;
                    }
                    continue;
                }
                Op::PushCompletion => {
                    self.frame
                        .saved_completions
                        .push(self.frame.completion.take());
                    continue;
                }
                Op::MergeCompletion => {
                    let previous = self
                        .frame
                        .saved_completions
                        .pop()
                        .ok_or_else(|| invalid_code("completion underflow"))?;
                    self.frame.completion = self.frame.completion.take().or(previous);
                    continue;
                }
                Op::ResetCompletion => {
                    self.frame.completion = Some(Value::Undefined);
                    continue;
                }
                Op::SetCompletion => {
                    self.frame.completion = Some(self.pop()?);
                    continue;
                }
                Op::ReturnScript => {
                    if !self.frame.operands.is_empty()
                        || !self.frame.saved_completions.is_empty()
                        || !self.frame.scopes.is_empty()
                    {
                        return Err(invalid_code("unbalanced Script exit"));
                    }
                    return Ok(self.frame.completion.take().unwrap_or(Value::Undefined));
                }
                Op::ReturnFunction => return self.pop(),
                Op::MakeFunction(index) => self.make_function(*index)?,
                Op::DeclareGlobalFunction(name) => {
                    let value = self.pop()?;
                    self.declare_global_function(name, &value)?;
                    continue;
                }
            };
            self.push(value)?;
        }
    }
}
