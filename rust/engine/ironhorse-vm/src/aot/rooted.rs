//! Structural verification of the rooted strict Script profile.

use core::mem::size_of;

use super::{
    Refusal, VerifierBudget, Work, MAX_CODE_BYTES, MAX_DESCRIPTORS, MAX_ENTRIES, MAX_FRAME_SLOTS,
    MAX_SYMBOLS,
};
use crate::interp::{FRAME_OVERHEAD_SLOTS, STACK_SLOT_COUNT, STACK_SLOT_RESERVED};
use crate::Opcode::{self, *};

const MAX_LEXICAL_DEPTH: usize = 32;
const MAX_OPEN_BRANCHES: usize = i8::MAX as usize;
const SLOTS: usize = MAX_FRAME_SLOTS as usize;
const ROOT: u16 = u16::MAX;

type Check<T = ()> = Result<T, Refusal>;

fn require(condition: bool) -> Check {
    condition.then_some(()).ok_or(Refusal::Malformed)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Operand {
    Value,
    Function,
    Environment,
    Reference(u16),
    Key,
    Construct,
    Result,
    Frame,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Binding {
    NewLocal,
    Local,
    NewCell,
    Cell,
    Imported,
    Temporary,
}

#[derive(Clone, Copy)]
struct State {
    operands: [Operand; SLOTS],
    bindings: [Binding; SLOTS],
    operands_len: usize,
    bindings_len: usize,
    result: bool,
}

impl State {
    fn new() -> Self {
        Self {
            operands: [Operand::Value; SLOTS],
            bindings: [Binding::NewLocal; SLOTS],
            operands_len: 0,
            bindings_len: 0,
            result: false,
        }
    }

    fn matches(&self, other: &Self, budget: &mut VerifierBudget) -> Check {
        budget.debit(
            Work::AbstractSlot,
            6 + 2 * (self.operands_len + self.bindings_len),
        )?;
        require(
            self.operands_len == other.operands_len
                && self.bindings_len == other.bindings_len
                && self.result == other.result
                && self.operands[..self.operands_len] == other.operands[..other.operands_len]
                && self.bindings[..self.bindings_len] == other.bindings[..other.bindings_len],
        )
    }

    fn peek(&self, depth: usize) -> Check<Operand> {
        let index = self
            .operands_len
            .checked_sub(depth + 1)
            .ok_or(Refusal::Malformed)?;
        Ok(self.operands[index])
    }

    fn pop(&mut self, expected: Operand) -> Check {
        require(self.peek(0)? == expected)?;
        self.operands_len -= 1;
        Ok(())
    }

    fn push(&mut self, operand: Operand) -> Check {
        let slot = self
            .operands
            .get_mut(self.operands_len)
            .ok_or(Refusal::Limit)?;
        *slot = operand;
        self.operands_len += 1;
        Ok(())
    }

    fn replace_values(&mut self, count: usize, output: Operand) -> Check {
        for _ in 0..count {
            self.pop(Operand::Value)?;
        }
        self.push(output)
    }

    fn binding(&mut self, one_based: usize) -> Check<&mut Binding> {
        require(one_based > 0 && one_based <= self.bindings_len)?;
        Ok(&mut self.bindings[one_based - 1])
    }

    fn declare(&mut self, binding: Binding, reserve: usize) -> Check {
        require(self.bindings_len < reserve)?;
        self.bindings[self.bindings_len] = binding;
        self.bindings_len += 1;
        Ok(())
    }

    fn run(&mut self, argc: usize, budget: &mut VerifierBudget) -> Check {
        budget.debit(Work::AbstractSlot, 2 * argc)?;
        for _ in 0..argc {
            self.pop(Operand::Value)?;
        }
        self.pop(Operand::Frame)?;
        self.pop(Operand::Result)?;
        self.pop(Operand::Value)?;
        require(matches!(self.peek(0)?, Operand::Value | Operand::Construct))?;
        self.operands_len -= 1;
        self.push(Operand::Value)
    }
}

struct Branch {
    target: usize,
    state: State,
}

#[derive(Clone, Copy)]
struct Entry {
    start: usize,
    end: usize,
    parent: u16,
    locals: u16,
    captures: u16,
    first_capture: u16,
    max_operands: u16,
}

#[derive(Clone, Copy)]
struct Capture {
    ordinal: u16,
    imported: bool,
}

#[derive(Clone, Copy)]
enum Pending {
    None,
    Code,
    Environment(usize, usize),
    Stores(usize, usize, usize),
    Reference(u16),
}

struct Analysis<'a, 'b> {
    code: &'a [u8],
    symbols: usize,
    budget: &'b mut VerifierBudget,
    entries: Vec<Entry>,
    captures: Vec<Capture>,
    allocated: usize,
    depth: usize,
}

impl Analysis<'_, '_> {
    fn scratch(&mut self, extra: usize) -> Check {
        self.budget
            .scratch(self.allocated + self.depth * size_of::<State>() + extra)
    }

    fn reserve<T>(&mut self, vec: &mut Vec<T>, limit: usize, slots_per_record: usize) -> Check {
        if vec.len() == limit {
            return Err(Refusal::Limit);
        }
        if vec.len() == vec.capacity() {
            let capacity = (2 * vec.capacity()).max(1).min(limit);
            self.scratch(capacity * size_of::<T>())?;
            self.budget
                .debit(Work::AbstractSlot, 2 * vec.len() * slots_per_record)?;
            let mut replacement = Vec::new();
            replacement
                .try_reserve_exact(capacity)
                .map_err(|_| Refusal::Limit)?;
            self.scratch(replacement.capacity() * size_of::<T>())?;
            replacement.append(vec);
            self.allocated += (replacement.capacity() - vec.capacity()) * size_of::<T>();
            *vec = replacement;
        }
        Ok(())
    }

    fn symbol(&self, code: &[u8], anonymous: bool) -> Check<u16> {
        let id = u16::from_le_bytes([code[1], code[2]]);
        require((anonymous || id != 0) && usize::from(id) <= self.symbols)?;
        Ok(id)
    }

    fn instruction(&mut self, pc: usize, end: usize) -> Check<(Opcode, &'_ [u8])> {
        self.budget.debit(Work::Instruction, 1)?;
        self.budget.debit(Work::InputBytes, 1)?;
        let op = Opcode::from_u8(self.code[pc]).ok_or(Refusal::Incompatible)?;
        let width = match op {
            XS_CODE_FUNCTION_ENVIRONMENT
            | XS_CODE_EVAL_ENVIRONMENT
            | XS_CODE_RETURN
            | XS_CODE_END_ARROW
            | XS_CODE_NEW_TEMPORARY
            | XS_CODE_UNDEFINED
            | XS_CODE_OBJECT
            | XS_CODE_ADD
            | XS_CODE_MULTIPLY
            | XS_CODE_STRICT_EQUAL
            | XS_CODE_STRICT_NOT_EQUAL
            | XS_CODE_INCREMENT
            | XS_CODE_POP
            | XS_CODE_DUB
            | XS_CODE_SET_RESULT
            | XS_CODE_AT_2
            | XS_CODE_SET_PROPERTY_AT
            | XS_CODE_CALL
            | XS_CODE_NEW => 1,
            XS_CODE_BEGIN_STRICT
            | XS_CODE_RESERVE_1
            | XS_CODE_CODE_1
            | XS_CODE_RETRIEVE_1
            | XS_CODE_STORE_1
            | XS_CODE_ARGUMENT
            | XS_CODE_UNWIND_1
            | XS_CODE_VAR_LOCAL_1
            | XS_CODE_CONST_LOCAL_1
            | XS_CODE_SET_LOCAL_1
            | XS_CODE_GET_LOCAL_1
            | XS_CODE_LET_CLOSURE_1
            | XS_CODE_GET_CLOSURE_1
            | XS_CODE_SET_CLOSURE_1
            | XS_CODE_PULL_CLOSURE_1
            | XS_CODE_INTEGER_1
            | XS_CODE_RUN_1
            | XS_CODE_BRANCH_1
            | XS_CODE_BRANCH_ELSE_1 => 2,
            XS_CODE_FUNCTION
            | XS_CODE_NEW_LOCAL
            | XS_CODE_NEW_CLOSURE
            | XS_CODE_EVAL_REFERENCE
            | XS_CODE_GET_VARIABLE
            | XS_CODE_SET_VARIABLE
            | XS_CODE_GET_THIS_VARIABLE
            | XS_CODE_GET_PROPERTY
            | XS_CODE_SET_PROPERTY => 3,
            XS_CODE_NEW_PROPERTY => 5,
            XS_CODE_STRING_1 => {
                require(pc + 1 < end)?;
                2 + usize::from(self.code[pc + 1])
            }
            _ => return Err(Refusal::Incompatible),
        };
        require(pc + width <= end)?;
        self.budget.debit(Work::InputBytes, width - 1)?;
        Ok((op, &self.code[pc..pc + width]))
    }

    fn entry(&mut self, mut entry: Entry) -> Check {
        if self.depth == MAX_LEXICAL_DEPTH {
            return Err(Refusal::Limit);
        }
        self.depth += 1;
        self.scratch(0)?;
        let mut entries = std::mem::take(&mut self.entries);
        self.reserve(&mut entries, MAX_ENTRIES, 1)?;
        let index = entries.len();
        entries.push(entry);
        self.entries = entries;
        self.budget.debit(Work::Record, 1)?;
        self.budget.debit(Work::AbstractSlot, 2 * SLOTS)?;

        let code = self.code;
        let mut pc = entry.start;
        let mut state = State::new();
        let mut branches: Vec<Branch> = Vec::new();
        let mut reachable = true;
        let mut pending = Pending::None;
        let mut arity = 0;
        let mut reserve = 0;
        let mut retrieved = entry.captures == 0;
        let mut declared_temporary = false;
        let mut after_hoist = None;
        let mut pending_assignments = 0usize;

        loop {
            require(pc < entry.end)?;
            self.budget.debit(Work::AbstractSlot, branches.len() + 12)?;
            let mut i = 0;
            while i < branches.len() {
                let target = branches[i].target;
                require(target >= pc)?;
                if target != pc {
                    i += 1;
                    continue;
                }
                require(matches!(pending, Pending::None))?;
                if reachable {
                    state.matches(&branches[i].state, self.budget)?;
                } else {
                    self.budget.debit(Work::AbstractSlot, 4 * SLOTS)?;
                    state = branches[i].state;
                    reachable = true;
                }
                let active = branches.len() - 1;
                if i != active {
                    self.budget.debit(Work::AbstractSlot, 4 * SLOTS)?;
                }
                branches.swap_remove(i);
            }
            require(reachable)?;

            let (op, bytes) = self.instruction(pc, entry.end)?;
            let width = bytes.len();
            let operand = if width > 1 {
                usize::from(code[pc + 1])
            } else {
                0
            };
            let bytes = &code[pc..pc + width];
            let next = pc + width;
            require((op == XS_CODE_BEGIN_STRICT) == (pc == entry.start))?;
            match pending {
                Pending::None => {}
                Pending::Code => require(op == XS_CODE_CODE_1)?,
                Pending::Environment(..) => require(op == XS_CODE_FUNCTION_ENVIRONMENT)?,
                Pending::Stores(..) => require(matches!(op, XS_CODE_STORE_1 | XS_CODE_POP))?,
                Pending::Reference(_) => require(matches!(
                    op,
                    XS_CODE_GET_VARIABLE | XS_CODE_GET_THIS_VARIABLE
                ))?,
            }

            if !branches.is_empty() {
                require(!matches!(
                    op,
                    XS_CODE_FUNCTION
                        | XS_CODE_NEW_LOCAL
                        | XS_CODE_NEW_CLOSURE
                        | XS_CODE_NEW_TEMPORARY
                        | XS_CODE_UNWIND_1
                        | XS_CODE_CONST_LOCAL_1
                        | XS_CODE_VAR_LOCAL_1
                        | XS_CODE_LET_CLOSURE_1
                        | XS_CODE_RETRIEVE_1
                ))?;
            }
            if !retrieved {
                require(matches!(
                    op,
                    XS_CODE_BEGIN_STRICT | XS_CODE_RESERVE_1 | XS_CODE_RETRIEVE_1
                ))?;
            }

            match op {
                XS_CODE_BEGIN_STRICT => {
                    require(entry.parent != ROOT || operand == 0)?;
                    arity = operand;
                }
                XS_CODE_RESERVE_1 => {
                    require(pc == entry.start + 2 || after_hoist == Some(pc))?;
                    reserve = operand;
                }
                XS_CODE_EVAL_ENVIRONMENT => {
                    // The Script prologue hoists its initialized var slots and
                    // clears the local frame before declaring lexical bindings.
                    require(
                        entry.parent == ROOT
                            && branches.is_empty()
                            && after_hoist.is_none()
                            && !state.result
                            && state.operands_len == 0
                            && state.bindings_len > 0,
                    )?;
                    self.budget.debit(Work::AbstractSlot, state.bindings_len)?;
                    require(
                        state.bindings[..state.bindings_len]
                            .iter()
                            .all(|b| *b == Binding::Local),
                    )?;
                    state.bindings_len = 0;
                    reserve = 0;
                    after_hoist = Some(next);
                }
                XS_CODE_FUNCTION => {
                    self.symbol(bytes, true)?;
                    state.push(Operand::Function)?;
                    pending = Pending::Code;
                }
                XS_CODE_CODE_1 => {
                    require(matches!(pending, Pending::Code))?;
                    let end = next + operand;
                    require(operand != 0 && end < entry.end)?;
                    self.budget.debit(Work::Edge, 1)?;
                    pending = Pending::Environment(next, end);
                    pc = end;
                    continue;
                }
                XS_CODE_FUNCTION_ENVIRONMENT => {
                    let Pending::Environment(start, end) = pending else {
                        return Err(Refusal::Malformed);
                    };
                    require(state.peek(0)? == Operand::Function)?;
                    state.push(Operand::Environment)?;
                    pending = Pending::Stores(start, end, self.captures.len());
                }
                XS_CODE_STORE_1 => {
                    let Pending::Stores(_, _, first) = pending else {
                        return Err(Refusal::Malformed);
                    };
                    require(self.captures.len() - first < SLOTS)?;
                    let binding = *state.binding(operand)?;
                    require(matches!(binding, Binding::Cell | Binding::Imported))?;
                    let imported = binding == Binding::Imported;
                    let ordinal = operand
                        - 1
                        - if imported {
                            0
                        } else {
                            usize::from(entry.captures)
                        };
                    let mut captures = std::mem::take(&mut self.captures);
                    self.reserve(&mut captures, MAX_DESCRIPTORS, 1)?;
                    self.budget.debit(Work::Record, 1)?;
                    captures.push(Capture {
                        imported,
                        ordinal: ordinal as u16,
                    });
                    self.captures = captures;
                }
                XS_CODE_POP => {
                    if let Pending::Stores(start, end, first) = pending {
                        state.pop(Operand::Environment)?;
                        state.pop(Operand::Function)?;
                        state.push(Operand::Value)?;
                        let child = Entry {
                            start,
                            end,
                            parent: index as u16,
                            captures: (self.captures.len() - first) as u16,
                            first_capture: first as u16,
                            locals: 0,
                            max_operands: 0,
                        };
                        self.entry(child)?;
                        pending = Pending::None;
                    } else {
                        state.pop(Operand::Value)?;
                    }
                }
                XS_CODE_RETRIEVE_1 => {
                    require(
                        !retrieved
                            && pc == entry.start + 4
                            && operand == usize::from(entry.captures),
                    )?;
                    self.budget.debit(Work::AbstractSlot, operand)?;
                    for _ in 0..operand {
                        state.declare(Binding::Imported, reserve)?;
                    }
                    retrieved = true;
                }
                XS_CODE_NEW_LOCAL | XS_CODE_NEW_CLOSURE | XS_CODE_NEW_TEMPORARY => {
                    let binding = match op {
                        XS_CODE_NEW_TEMPORARY => {
                            declared_temporary = true;
                            Binding::Temporary
                        }
                        XS_CODE_NEW_LOCAL => Binding::NewLocal,
                        _ => Binding::NewCell,
                    };
                    if binding != Binding::Temporary {
                        require(!declared_temporary)?;
                        self.symbol(bytes, false)?;
                    }
                    state.declare(binding, reserve)?;
                    if usize::from(entry.locals) == SLOTS {
                        return Err(Refusal::Limit);
                    }
                    entry.locals += 1;
                }
                XS_CODE_UNWIND_1 => {
                    let keep = state
                        .bindings_len
                        .checked_sub(operand)
                        .ok_or(Refusal::Malformed)?;
                    self.budget.debit(Work::AbstractSlot, operand)?;
                    require(
                        operand != 0
                            && state.bindings[keep..state.bindings_len]
                                .iter()
                                .all(|binding| *binding == Binding::Temporary),
                    )?;
                    state.bindings_len = keep;
                }
                XS_CODE_VAR_LOCAL_1 | XS_CODE_CONST_LOCAL_1 | XS_CODE_LET_CLOSURE_1 => {
                    require(state.peek(0)? == Operand::Value)?;
                    let binding = state.binding(operand)?;
                    let (previous, initialized) = if op == XS_CODE_LET_CLOSURE_1 {
                        (Binding::NewCell, Binding::Cell)
                    } else {
                        (Binding::NewLocal, Binding::Local)
                    };
                    require(*binding == previous)?;
                    *binding = initialized;
                }
                XS_CODE_SET_LOCAL_1 => {
                    require(
                        state.peek(0)? == Operand::Value
                            && *state.binding(operand)? == Binding::Temporary,
                    )?;
                }
                XS_CODE_GET_LOCAL_1 | XS_CODE_GET_CLOSURE_1 => {
                    let binding = *state.binding(operand)?;
                    require(if op == XS_CODE_GET_LOCAL_1 {
                        matches!(binding, Binding::Local | Binding::Temporary)
                    } else {
                        matches!(binding, Binding::Cell | Binding::Imported)
                    })?;
                    state.push(Operand::Value)?;
                }
                XS_CODE_SET_CLOSURE_1 | XS_CODE_PULL_CLOSURE_1 => {
                    require(matches!(
                        *state.binding(operand)?,
                        Binding::Cell | Binding::Imported
                    ))?;
                    require(state.peek(0)? == Operand::Value)?;
                    if op == XS_CODE_PULL_CLOSURE_1 {
                        state.pop(Operand::Value)?;
                    }
                }
                XS_CODE_ARGUMENT => {
                    require(operand < arity)?;
                    state.push(Operand::Value)?;
                }
                XS_CODE_INTEGER_1 | XS_CODE_UNDEFINED | XS_CODE_OBJECT => {
                    state.push(Operand::Value)?
                }
                XS_CODE_STRING_1 => {
                    let (last, text) = bytes[2..].split_last().ok_or(Refusal::Malformed)?;
                    self.budget.debit(Work::InputBytes, 1 + text.len())?;
                    require(*last == 0 && text.iter().all(|byte| (1..128).contains(byte)))?;
                    state.push(Operand::Value)?;
                }
                XS_CODE_ADD
                | XS_CODE_MULTIPLY
                | XS_CODE_STRICT_EQUAL
                | XS_CODE_STRICT_NOT_EQUAL => {
                    state.replace_values(2, Operand::Value)?;
                }
                XS_CODE_INCREMENT => require(state.peek(0)? == Operand::Value)?,
                XS_CODE_DUB => {
                    require(state.peek(0)? == Operand::Value)?;
                    state.push(Operand::Value)?;
                }
                XS_CODE_SET_RESULT => {
                    state.pop(Operand::Value)?;
                    state.result = true;
                }
                XS_CODE_EVAL_REFERENCE => {
                    let symbol = self.symbol(bytes, false)?;
                    let next_op = code.get(next).copied();
                    self.budget
                        .debit(Work::InputBytes, usize::from(next_op.is_some()))?;
                    if next_op == Some(XS_CODE_GET_THIS_VARIABLE as u8) {
                        require(state.peek(0)? == Operand::Value)?;
                    }
                    state.push(Operand::Reference(symbol))?;
                    if matches!(
                        next_op.and_then(Opcode::from_u8),
                        Some(XS_CODE_GET_VARIABLE | XS_CODE_GET_THIS_VARIABLE)
                    ) {
                        pending = Pending::Reference(symbol);
                    } else {
                        pending_assignments += 1;
                    }
                }
                XS_CODE_GET_VARIABLE | XS_CODE_GET_THIS_VARIABLE => {
                    let Pending::Reference(symbol) = pending else {
                        return Err(Refusal::Malformed);
                    };
                    require(self.symbol(bytes, false)? == symbol)?;
                    state.pop(Operand::Reference(symbol))?;
                    state.push(Operand::Value)?;
                    pending = Pending::None;
                }
                XS_CODE_SET_VARIABLE => {
                    let symbol = self.symbol(bytes, false)?;
                    state.pop(Operand::Value)?;
                    state.pop(Operand::Reference(symbol))?;
                    pending_assignments = pending_assignments
                        .checked_sub(1)
                        .ok_or(Refusal::Malformed)?;
                    state.push(Operand::Value)?;
                }
                XS_CODE_GET_PROPERTY | XS_CODE_SET_PROPERTY => {
                    self.symbol(bytes, false)?;
                    let values = if op == XS_CODE_GET_PROPERTY { 1 } else { 2 };
                    state.replace_values(values, Operand::Value)?;
                }
                XS_CODE_AT_2 => {
                    for depth in 0..3 {
                        require(state.peek(depth)? == Operand::Value)?;
                    }
                    state.operands[state.operands_len - 2] = Operand::Key;
                }
                XS_CODE_SET_PROPERTY_AT => {
                    state.pop(Operand::Value)?;
                    state.pop(Operand::Key)?;
                    state.replace_values(1, Operand::Value)?;
                }
                XS_CODE_NEW_PROPERTY => {
                    self.symbol(bytes, false)?;
                    require(
                        bytes[3] == XS_CODE_INTEGER_1 as u8
                            && matches!(bytes[4], 0 | crate::interp::XS_NAME_FLAG),
                    )?;
                    state.pop(Operand::Value)?;
                    state.pop(Operand::Value)?;
                }
                XS_CODE_CALL | XS_CODE_NEW => {
                    if op == XS_CODE_CALL {
                        require(
                            state.peek(0)? == Operand::Value && state.peek(1)? == Operand::Value,
                        )?;
                    } else {
                        state.pop(Operand::Value)?;
                        state.push(Operand::Construct)?;
                        state.push(Operand::Value)?;
                    }
                    state.push(Operand::Result)?;
                    state.push(Operand::Frame)?;
                }
                XS_CODE_RUN_1 => state.run(operand, self.budget)?,
                XS_CODE_BRANCH_1 | XS_CODE_BRANCH_ELSE_1 => {
                    require(matches!(pending, Pending::None))?;
                    require(pending_assignments == 0)?;
                    require((1..=127).contains(&operand) && next + operand < entry.end)?;
                    if op == XS_CODE_BRANCH_ELSE_1 {
                        state.pop(Operand::Value)?;
                    } else {
                        reachable = false;
                    }
                    self.budget.debit(Work::AbstractSlot, 4 * SLOTS)?;
                    self.budget.debit(Work::Edge, 1)?;
                    self.reserve(&mut branches, MAX_OPEN_BRANCHES, 2 * SLOTS)?;
                    branches.push(Branch {
                        target: next + operand,
                        state,
                    });
                }
                XS_CODE_RETURN | XS_CODE_END_ARROW => {
                    require((op == XS_CODE_RETURN) == (entry.parent == ROOT))?;
                    require(
                        next == entry.end
                            && state.operands_len == 0
                            && state.result
                            && branches.is_empty(),
                    )?;
                    break;
                }
                _ => unreachable!("opcode width checked"),
            }
            if state.operands_len + state.bindings_len + FRAME_OVERHEAD_SLOTS
                > STACK_SLOT_COUNT - STACK_SLOT_RESERVED
            {
                return Err(Refusal::Limit);
            }
            entry.max_operands = entry.max_operands.max(state.operands_len as u16);
            if reachable {
                self.budget.debit(Work::Edge, 1)?;
            }
            pc = next;
        }
        self.entries[index] = entry;
        self.allocated -= branches.capacity() * size_of::<Branch>();
        self.depth -= 1;
        Ok(())
    }

    fn finish(mut self) -> Check<Vec<u8>> {
        let bytes = 8 + 20 * self.entries.len() + 8 * self.captures.len();
        self.scratch(bytes)?;
        let mut wire = Vec::new();
        wire.try_reserve_exact(bytes).map_err(|_| Refusal::Limit)?;
        self.scratch(wire.capacity())?;
        self.budget.debit(Work::AbstractSlot, bytes)?;
        wire.extend_from_slice(&(self.entries.len() as u16).to_le_bytes());
        wire.extend_from_slice(&(self.captures.len() as u16).to_le_bytes());
        wire.extend_from_slice(&0u32.to_le_bytes());
        let mut first_capture = 0u16;
        for entry in &self.entries {
            wire.extend_from_slice(&(entry.start as u32).to_le_bytes());
            wire.extend_from_slice(&(entry.end as u32).to_le_bytes());
            wire.extend_from_slice(&entry.parent.to_le_bytes());
            wire.extend_from_slice(&entry.locals.to_le_bytes());
            wire.extend_from_slice(&entry.captures.to_le_bytes());
            wire.extend_from_slice(&entry.max_operands.to_le_bytes());
            wire.extend_from_slice(&first_capture.to_le_bytes());
            wire.extend_from_slice(&0u16.to_le_bytes());
            first_capture += entry.captures;
        }
        for (owner, entry) in self.entries.iter().enumerate() {
            let first = usize::from(entry.first_capture);
            for capture in &self.captures[first..first + usize::from(entry.captures)] {
                wire.extend_from_slice(&(owner as u16).to_le_bytes());
                wire.extend_from_slice(&entry.parent.to_le_bytes());
                wire.push(u8::from(capture.imported));
                wire.push(0);
                wire.extend_from_slice(&capture.ordinal.to_le_bytes());
            }
        }
        Ok(wire)
    }
}

pub(super) fn rooted_metadata(
    code: &[u8],
    symbol_count: usize,
    budget: &mut VerifierBudget,
) -> Check<Vec<u8>> {
    if code.len() > MAX_CODE_BYTES || symbol_count > MAX_SYMBOLS {
        return Err(Refusal::Limit);
    }
    let mut analysis = Analysis {
        code,
        symbols: symbol_count,
        budget,
        entries: Vec::new(),
        captures: Vec::new(),
        allocated: 0,
        depth: 0,
    };
    analysis.entry(Entry {
        start: 0,
        end: code.len(),
        parent: ROOT,
        locals: 0,
        captures: 0,
        first_capture: 0,
        max_operands: 0,
    })?;
    analysis.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn metadata(code: &[u8]) -> Check<Vec<u8>> {
        rooted_metadata(code, 1, &mut VerifierBudget::new(100_000, 100_000))
    }

    #[test]
    fn rooted_branches_require_instruction_starts_and_equal_live_stack() {
        let code = [
            XS_CODE_BEGIN_STRICT as u8,
            0,
            XS_CODE_INTEGER_1 as u8,
            0,
            XS_CODE_BRANCH_ELSE_1 as u8,
            4,
            XS_CODE_INTEGER_1 as u8,
            7,
            XS_CODE_BRANCH_1 as u8,
            2,
            XS_CODE_INTEGER_1 as u8,
            9,
            XS_CODE_SET_RESULT as u8,
            XS_CODE_RETURN as u8,
        ];
        let verified = metadata(&code).unwrap();
        assert_eq!(&verified[22..24], &1u16.to_le_bytes());
        for (offset, byte) in [(5, 5), (10, XS_CODE_INCREMENT as u8), (5, 255)] {
            let mut malformed = code;
            malformed[offset] = byte;
            assert_eq!(metadata(&malformed), Err(Refusal::Malformed));
        }

        let mut mismatched = code.to_vec();
        // The else path reaches the join with one value. Make the true path
        // discard its value before taking its edge to that join.
        mismatched.insert(8, XS_CODE_POP as u8);
        mismatched[5] += 1;
        assert_eq!(metadata(&mismatched), Err(Refusal::Malformed));
    }

    #[test]
    fn scoped_assignment_checks_the_lvalue_below_the_rhs() {
        let code = [
            XS_CODE_BEGIN_STRICT as u8,
            0,
            XS_CODE_EVAL_REFERENCE as u8,
            1,
            0,
            XS_CODE_EVAL_REFERENCE as u8,
            2,
            0,
            XS_CODE_GET_VARIABLE as u8,
            2,
            0,
            XS_CODE_SET_VARIABLE as u8,
            1,
            0,
            XS_CODE_SET_RESULT as u8,
            XS_CODE_RETURN as u8,
        ];
        let check =
            |code: &[u8]| rooted_metadata(code, 2, &mut VerifierBudget::new(100_000, 100_000));
        assert!(check(&code).is_ok());
        let mut wrong_target = code;
        wrong_target[12] = 2;
        assert_eq!(check(&wrong_target), Err(Refusal::Malformed));
        let mut missing_reference = code.to_vec();
        missing_reference.drain(2..5);
        assert_eq!(check(&missing_reference), Err(Refusal::Malformed));
    }

    #[test]
    fn global_var_hoist_clears_the_old_scope() {
        let mut code = vec![
            XS_CODE_BEGIN_STRICT as u8,
            0,
            XS_CODE_RESERVE_1 as u8,
            1,
            XS_CODE_NEW_LOCAL as u8,
            1,
            0,
            XS_CODE_UNDEFINED as u8,
            XS_CODE_VAR_LOCAL_1 as u8,
            1,
            XS_CODE_POP as u8,
            XS_CODE_EVAL_ENVIRONMENT as u8,
            XS_CODE_UNDEFINED as u8,
            XS_CODE_SET_RESULT as u8,
            XS_CODE_RETURN as u8,
        ];
        assert!(metadata(&code).is_ok());
        code.splice(12..13, [XS_CODE_GET_LOCAL_1 as u8, 1]);
        assert_eq!(metadata(&code), Err(Refusal::Malformed));
    }

    #[test]
    fn rooted_call_markers_cannot_be_duplicated_or_removed_as_arguments() {
        let code = [
            XS_CODE_BEGIN_STRICT as u8,
            0,
            XS_CODE_UNDEFINED as u8,
            XS_CODE_UNDEFINED as u8,
            XS_CODE_CALL as u8,
            XS_CODE_INTEGER_1 as u8,
            7,
            XS_CODE_RUN_1 as u8,
            1,
            XS_CODE_SET_RESULT as u8,
            XS_CODE_RETURN as u8,
        ];
        assert!(metadata(&code).is_ok());
        let mut wrong_count = code;
        wrong_count[8] = 2;
        assert_eq!(metadata(&wrong_count), Err(Refusal::Malformed));
        let mut copied_marker = code;
        copied_marker[5] = XS_CODE_DUB as u8;
        assert_eq!(metadata(&copied_marker), Err(Refusal::Malformed));
    }
    #[test]
    fn rooted_capture_and_inline_end_are_checked_even_for_uncalled_functions() {
        let code = [
            XS_CODE_BEGIN_STRICT as u8,
            0,
            XS_CODE_RESERVE_1 as u8,
            1,
            XS_CODE_NEW_CLOSURE as u8,
            1,
            0,
            XS_CODE_INTEGER_1 as u8,
            7,
            XS_CODE_LET_CLOSURE_1 as u8,
            1,
            XS_CODE_POP as u8,
            XS_CODE_FUNCTION as u8,
            0,
            0,
            XS_CODE_CODE_1 as u8,
            10,
            XS_CODE_BEGIN_STRICT as u8,
            0,
            XS_CODE_RESERVE_1 as u8,
            1,
            XS_CODE_RETRIEVE_1 as u8,
            1,
            XS_CODE_GET_CLOSURE_1 as u8,
            1,
            XS_CODE_SET_RESULT as u8,
            XS_CODE_END_ARROW as u8,
            XS_CODE_FUNCTION_ENVIRONMENT as u8,
            XS_CODE_STORE_1 as u8,
            1,
            XS_CODE_POP as u8,
            XS_CODE_SET_RESULT as u8,
            XS_CODE_RETURN as u8,
        ];
        let table = metadata(&code).unwrap();
        assert_eq!(&table[48..], &[1, 0, 0, 0, 0, 0, 0, 0]);
        let mut missing_capture = code;
        missing_capture[29] = 0;
        assert_eq!(metadata(&missing_capture), Err(Refusal::Malformed));
        let mut truncated_child = code;
        truncated_child[16] = 7;
        // Remove the would-be parent environment mismatch so the child
        // itself is examined and rejects the truncated internal operand.
        truncated_child[24] = XS_CODE_FUNCTION_ENVIRONMENT as u8;
        truncated_child[25] = XS_CODE_STORE_1 as u8;
        truncated_child[26] = 1;
        truncated_child[27] = XS_CODE_POP as u8;
        assert_eq!(metadata(&truncated_child), Err(Refusal::Malformed));
    }
}
