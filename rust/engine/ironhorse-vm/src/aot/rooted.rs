//! Structural verification of the rooted strict Script profile.

use core::mem::size_of;

use super::{
    Refusal, VerifierBudget, Work, MAX_CODE_BYTES, MAX_DESCRIPTORS, MAX_ENTRIES, MAX_FRAME_SLOTS,
    MAX_SYMBOLS,
};
use crate::interp::{FRAME_OVERHEAD_SLOTS, STACK_SLOT_COUNT, STACK_SLOT_RESERVED};
use crate::Opcode::{self, *};

mod continuations;
mod values;

use continuations::{Continuation, Suspend, Transfer};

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
    EvalCount,
    EmptyEnvironmentInput,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Binding {
    NewLocal,
    Local,
    MutableLocal,
    CatchLocal,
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
        self.matches_shape(other, self.result == other.result, budget)
    }

    fn matches_shape(&self, other: &Self, same_result: bool, budget: &mut VerifierBudget) -> Check {
        budget.debit(
            Work::AbstractSlot,
            6 + 2 * (self.operands_len + self.bindings_len),
        )?;
        require(
            self.operands_len == other.operands_len
                && self.bindings_len == other.bindings_len
                && same_result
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

    fn run(&mut self, argc: usize, allow_construct: bool, budget: &mut VerifierBudget) -> Check {
        budget.debit(Work::AbstractSlot, 2 * argc)?;
        for _ in 0..argc {
            self.pop(Operand::Value)?;
        }
        self.pop(Operand::Frame)?;
        self.pop(Operand::Result)?;
        self.pop(Operand::Value)?;
        let receiver = self.peek(0)?;
        require(receiver == Operand::Value || (allow_construct && receiver == Operand::Construct))?;
        self.operands_len -= 1;
        self.push(Operand::Value)
    }
}

struct Branch {
    target: usize,
    state: State,
}

struct TryBlock {
    start: usize,
    target: usize,
    saved: State,
    normal: Option<(usize, bool)>,
    cleanup: Option<Cleanup>,
    selector: usize,
}

struct Cleanup {
    start: usize,
    target: usize,
    declaration: usize,
}

struct Handler {
    owner: u16,
    kind: u16,
    start: usize,
    end: usize,
    target: usize,
    lexical_depth: u16,
}

fn forward_target(next: usize, bytes: &[u8], end: usize) -> Check<usize> {
    let displacement = match bytes {
        [_, a] => i16::from(*a as i8),
        [_, a, b] => i16::from_le_bytes([*a, *b]),
        _ => return Err(Refusal::Malformed),
    };
    require(displacement > 0 && next + (displacement as usize) < end)?;
    Ok(next + displacement as usize)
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
    Code(Option<Opcode>),
    Environment(usize, usize, Option<Opcode>),
    Stores(usize, usize, usize, Option<Opcode>),
    Reference(u16),
    Eval,
    ScopeEnvironment,
    ScopeStores(usize),
}

struct Analysis<'a, 'b> {
    code: &'a [u8],
    symbols: usize,
    budget: &'b mut VerifierBudget,
    entries: Vec<Entry>,
    captures: Vec<Capture>,
    capture_symbols: Vec<u16>,
    handlers: Vec<Handler>,
    root_driver: bool,
    combined: bool,
    root_terminal_throw: bool,
    suspends: Vec<Suspend>,
    allocated: usize,
    depth: usize,
}

impl Analysis<'_, '_> {
    fn scratch(&mut self, extra: usize) -> Check {
        self.budget.scratch(
            self.allocated
                + self.depth
                    * (size_of::<State>()
                        + if self.combined {
                            size_of::<Continuation>()
                        } else {
                            0
                        })
                + extra,
        )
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
            XS_CODE_AWAIT if self.combined => 1,
            XS_CODE_BRANCH_STATUS_1 if self.combined => 2,
            _ if self.combined && values::has_width(op) => values::width(op, self.code, pc, end)?,
            XS_CODE_UNCATCH | XS_CODE_EXCEPTION | XS_CODE_THROW if self.root_driver => 1,
            XS_CODE_CATCH_1 | XS_CODE_BRANCH_IF_1 | XS_CODE_LET_LOCAL_1 if self.root_driver => 2,
            XS_CODE_CATCH_2 | XS_CODE_BRANCH_2 if self.root_driver => 3,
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
            XS_CODE_WITH
            | XS_CODE_EVAL
            | XS_CODE_START_GENERATOR
            | XS_CODE_START_ASYNC
            | XS_CODE_START_ASYNC_GENERATOR
            | XS_CODE_END
                if self.root_driver =>
            {
                1
            }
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
            XS_CODE_CONST_CLOSURE_1 if self.root_driver => 2,
            XS_CODE_CONSTRUCTOR_FUNCTION
            | XS_CODE_GENERATOR_FUNCTION
            | XS_CODE_ASYNC_FUNCTION
            | XS_CODE_ASYNC_GENERATOR_FUNCTION
            | XS_CODE_CODE_2
                if self.root_driver =>
            {
                3
            }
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

    fn exact_instructions(&mut self, pc: usize, end: usize, bytes: &[u8], count: usize) -> Check {
        self.budget.debit(Work::InputBytes, bytes.len())?;
        self.budget.debit(Work::Instruction, count)?;
        require(pc + bytes.len() <= end && &self.code[pc..pc + bytes.len()] == bytes)
    }

    fn record_handler(&mut self, handler: Handler) -> Check {
        let mut handlers = std::mem::take(&mut self.handlers);
        self.reserve(&mut handlers, MAX_DESCRIPTORS, 6)?;
        let mut index = handlers.len();
        while index > 0 {
            self.budget.debit(Work::AbstractSlot, 1)?;
            if handlers[index - 1].owner <= handler.owner {
                break;
            }
            index -= 1;
        }
        self.budget.debit(Work::Record, 1)?;
        self.budget
            .debit(Work::AbstractSlot, 12 * (handlers.len() - index) + 6)?;
        handlers.insert(index, handler);
        self.handlers = handlers;
        Ok(())
    }

    fn close_cleanup(
        &mut self,
        block: &TryBlock,
        pc: usize,
        end: usize,
        state: &State,
        owner: u16,
    ) -> Check<usize> {
        let (normal_pc, normal_result) = block.normal.as_ref().ok_or(Refusal::Malformed)?;
        let cleanup = block.cleanup.as_ref().ok_or(Refusal::Malformed)?;
        require(*normal_pc == pc && cleanup.target == pc + 6)?;
        state.matches_shape(&block.saved, state.result == *normal_result, self.budget)?;
        // Try success and catch success each carry a different jump. These
        // instructions pop the respective live jump. On the exceptional edge
        // it is already gone, and the restored selector is still zero.
        let selector = block.selector as u8;
        let exception = selector - 1;
        let suffix = [
            XS_CODE_INTEGER_1 as u8,
            2,
            XS_CODE_SET_LOCAL_1 as u8,
            selector,
            XS_CODE_POP as u8,
            XS_CODE_UNCATCH as u8,
            XS_CODE_EXCEPTION as u8,
            XS_CODE_SET_LOCAL_1 as u8,
            exception,
            XS_CODE_POP as u8,
            XS_CODE_GET_LOCAL_1 as u8,
            selector,
            XS_CODE_BRANCH_IF_1 as u8,
            3,
            XS_CODE_GET_LOCAL_1 as u8,
            exception,
            XS_CODE_THROW as u8,
        ];
        self.exact_instructions(pc, end, &suffix, 11)?;
        self.budget.debit(Work::Edge, 16)?;
        self.budget.debit(Work::AbstractSlot, 28)?;
        self.record_handler(Handler {
            owner,
            kind: 1,
            start: cleanup.start,
            end: cleanup.target - 1,
            target: cleanup.target,
            lexical_depth: block.saved.bindings_len as u16,
        })?;
        Ok(pc + suffix.len())
    }

    fn record_suspend(&mut self, record: Suspend) -> Check {
        let mut suspends = std::mem::take(&mut self.suspends);
        self.reserve(&mut suspends, MAX_DESCRIPTORS, 6)?;
        self.budget.debit(Work::Record, 1)?;
        self.budget.debit(Work::AbstractSlot, 6)?;
        let mut index = suspends.len();
        while index > 0 {
            self.budget.debit(Work::AbstractSlot, 1)?;
            let before = &suspends[index - 1];
            if (before.owner, before.site) < (record.owner, record.site) {
                break;
            }
            index -= 1;
        }
        self.budget
            .debit(Work::AbstractSlot, 12 * (suspends.len() - index))?;
        suspends.insert(index, record);
        self.suspends = suspends;
        Ok(())
    }

    fn entry(&mut self, mut entry: Entry, kind: Option<Opcode>) -> Check {
        let mut flow =
            (self.combined && kind == Some(XS_CODE_ASYNC_FUNCTION)).then(Continuation::default);
        let empty_function = kind.filter(|op| {
            !self.combined || !matches!(op, XS_CODE_ASYNC_FUNCTION | XS_CODE_CONSTRUCTOR_FUNCTION)
        });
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
        if let Some(kind) = empty_function {
            require(entry.captures == 0)?;
            self.budget
                .debit(Work::InputBytes, entry.end - entry.start)?;
            let startup = match kind {
                XS_CODE_CONSTRUCTOR_FUNCTION => None,
                XS_CODE_GENERATOR_FUNCTION => Some(XS_CODE_START_GENERATOR),
                XS_CODE_ASYNC_FUNCTION => Some(XS_CODE_START_ASYNC),
                XS_CODE_ASYNC_GENERATOR_FUNCTION => Some(XS_CODE_START_ASYNC_GENERATOR),
                _ => unreachable!("checked function kind"),
            };
            let body = &code[entry.start..entry.end];
            require(body.starts_with(&[XS_CODE_BEGIN_STRICT as u8, 0]))?;
            let tail = if let Some(startup) = startup {
                require(body.get(2) == Some(&(startup as u8)))?;
                &body[3..]
            } else {
                &body[2..]
            };
            require(
                tail == [
                    XS_CODE_UNDEFINED as u8,
                    XS_CODE_POP as u8,
                    XS_CODE_END as u8,
                ],
            )?;
        }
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
        let mut try_blocks: Vec<TryBlock> = Vec::new();
        let mut binding_symbols = Vec::new();
        if self.root_driver {
            self.scratch(SLOTS * size_of::<u16>())?;
            binding_symbols
                .try_reserve_exact(SLOTS)
                .map_err(|_| Refusal::Limit)?;
            let bytes = binding_symbols.capacity() * size_of::<u16>();
            self.scratch(bytes)?;
            self.allocated += bytes;
            self.budget.debit(Work::AbstractSlot, SLOTS)?;
            binding_symbols.resize(SLOTS, 0);
        }
        let mut temporary_run = None;
        let mut last_join = None;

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
                last_join = Some(pc);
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

            if let Some(block) = try_blocks.first() {
                if block.cleanup.is_some()
                    && block
                        .normal
                        .as_ref()
                        .is_some_and(|(target, _)| *target == pc)
                {
                    require(
                        branches.is_empty()
                            && matches!(pending, Pending::None)
                            && pending_assignments == 0,
                    )?;
                    pc = self.close_cleanup(block, pc, entry.end, &state, index as u16)?;
                    entry.max_operands = entry.max_operands.max(1);
                    try_blocks.clear();
                    continue;
                }
            }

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
                Pending::Code(_) => require(matches!(op, XS_CODE_CODE_1 | XS_CODE_CODE_2))?,
                Pending::Environment(..) => require(op == XS_CODE_FUNCTION_ENVIRONMENT)?,
                Pending::Stores(..) => require(matches!(op, XS_CODE_STORE_1 | XS_CODE_POP))?,
                Pending::Reference(_) => require(matches!(
                    op,
                    XS_CODE_GET_VARIABLE | XS_CODE_GET_THIS_VARIABLE
                ))?,
                Pending::Eval => require(op == XS_CODE_EVAL)?,
                Pending::ScopeEnvironment => require(op == XS_CODE_WITH)?,
                Pending::ScopeStores(index) => require(if index <= state.bindings_len {
                    op == XS_CODE_STORE_1
                } else {
                    op == XS_CODE_POP
                })?,
            }

            if !branches.is_empty() {
                require(!matches!(
                    op,
                    XS_CODE_FUNCTION
                        | XS_CODE_CONSTRUCTOR_FUNCTION
                        | XS_CODE_GENERATOR_FUNCTION
                        | XS_CODE_ASYNC_FUNCTION
                        | XS_CODE_ASYNC_GENERATOR_FUNCTION
                        | XS_CODE_NEW_LOCAL
                        | XS_CODE_NEW_CLOSURE
                        | XS_CODE_NEW_TEMPORARY
                        | XS_CODE_UNWIND_1
                        | XS_CODE_CONST_LOCAL_1
                        | XS_CODE_VAR_LOCAL_1
                        | XS_CODE_LET_CLOSURE_1
                        | XS_CODE_CONST_CLOSURE_1
                        | XS_CODE_RETRIEVE_1
                ))?;
            }
            if !retrieved {
                require(matches!(
                    op,
                    XS_CODE_BEGIN_STRICT | XS_CODE_RESERVE_1 | XS_CODE_RETRIEVE_1
                ))?;
            }

            let flow_declares_local = op == XS_CODE_NEW_LOCAL
                && flow
                    .as_ref()
                    .is_some_and(|flow| flow.declares_local(&state, pc));
            let flow_unwinds_local = flow.as_ref().is_some_and(|flow| flow.unwinds_local(pc));
            if let Some(flow) = &mut flow {
                match flow.step(
                    self,
                    &mut state,
                    &mut entry,
                    index as u16,
                    pc,
                    next,
                    op,
                    pending,
                    pending_assignments,
                    reserve,
                )? {
                    Transfer::Value => {}
                    Transfer::Continue(target) => {
                        pc = target;
                        continue;
                    }
                    Transfer::End => break,
                }
            }

            let catch_declaration = try_blocks
                .first()
                .and_then(|block| block.cleanup.as_ref())
                .map(|cleanup| cleanup.declaration)
                .or_else(|| flow.as_ref().and_then(Continuation::declaration));
            if let Some(block) = try_blocks.first() {
                if block.normal.is_none() {
                    require(pc < block.target - 1)?;
                } else if let Some((normal, _)) = &block.normal {
                    require(pc < *normal)?;
                }
                // Guest throws from any protected instruction can abandon
                // its partial work and restore the saved stack and scope.
                self.budget.debit(Work::Edge, 1)?;
                require(!matches!(
                    op,
                    XS_CODE_RETURN | XS_CODE_END_ARROW | XS_CODE_END
                ))?;
            }
            if self.root_driver && op == XS_CODE_NEW_TEMPORARY {
                if temporary_run.is_none_or(|start| start + 3 <= pc) {
                    temporary_run = Some(pc);
                }
            }

            match op {
                XS_CODE_CATCH_1 | XS_CODE_CATCH_2 => {
                    require(
                        branches.is_empty()
                            && matches!(pending, Pending::None)
                            && pending_assignments == 0
                            && state.operands_len == 0,
                    )?;
                    let target = forward_target(next, bytes, entry.end)?;
                    let result_reset = if entry.parent == ROOT {
                        self.budget.debit(Work::InputBytes, 2)?;
                        require(
                            code.get(next..next + 2)
                                == Some(&[XS_CODE_UNDEFINED as u8, XS_CODE_SET_RESULT as u8]),
                        )?;
                        2
                    } else {
                        0
                    };
                    if let Some(block) = try_blocks.first_mut() {
                        let (normal, _) = block.normal.as_ref().ok_or(Refusal::Malformed)?;
                        require(
                            block.cleanup.is_none() && pc == block.target && target == *normal + 6,
                        )?;
                        let declaration = next + result_reset;
                        self.budget.debit(Work::InputBytes, 1)?;
                        require(code.get(declaration) == Some(&(XS_CODE_NEW_LOCAL as u8)))?;
                        block.cleanup = Some(Cleanup {
                            start: next,
                            target,
                            declaration,
                        });
                    } else {
                        let selector = state
                            .bindings_len
                            .checked_sub(1)
                            .ok_or(Refusal::Malformed)?;
                        let prefix_start = pc.checked_sub(8).ok_or(Refusal::Malformed)?;
                        require(
                            selector > 1
                                && selector <= usize::from(u8::MAX)
                                && temporary_run == Some(prefix_start)
                                && last_join.is_none_or(|target| target <= prefix_start),
                        )?;
                        let prefix = [
                            XS_CODE_NEW_TEMPORARY as u8,
                            XS_CODE_NEW_TEMPORARY as u8,
                            XS_CODE_NEW_TEMPORARY as u8,
                            XS_CODE_INTEGER_1 as u8,
                            0,
                            XS_CODE_SET_LOCAL_1 as u8,
                            selector as u8,
                            XS_CODE_POP as u8,
                        ];
                        self.budget.debit(Work::InputBytes, prefix.len())?;
                        require(code.get(prefix_start..pc) == Some(&prefix))?;
                        self.budget.debit(Work::AbstractSlot, 4 * SLOTS + 3)?;
                        require(
                            state.bindings[selector - 2..=selector]
                                .iter()
                                .all(|b| *b == Binding::Temporary),
                        )?;
                        self.reserve(&mut try_blocks, 1, 2 * SLOTS)?;
                        try_blocks.push(TryBlock {
                            start: next,
                            target,
                            saved: state,
                            normal: None,
                            cleanup: None,
                            selector,
                        });
                    }
                }
                XS_CODE_EXCEPTION => {
                    require(catch_declaration.is_some_and(|declaration| pc == declaration + 3))?;
                    state.push(Operand::Value)?;
                }
                XS_CODE_LET_LOCAL_1 => {
                    let caught = try_blocks
                        .first()
                        .and_then(|block| block.cleanup.as_ref())
                        .is_some_and(|cleanup| pc == cleanup.declaration + 4);
                    require(caught || self.combined)?;
                    require(
                        state.peek(0)? == Operand::Value
                            && (!caught || operand == state.bindings_len)
                            && try_blocks
                                .first()
                                .is_none_or(|block| operand > block.saved.bindings_len),
                    )?;
                    let binding = state.binding(operand)?;
                    require(*binding == Binding::NewLocal)?;
                    *binding = if caught {
                        Binding::CatchLocal
                    } else {
                        Binding::MutableLocal
                    };
                }
                XS_CODE_THROW if self.root_terminal_throw && entry.parent == ROOT => {
                    require(
                        try_blocks.is_empty()
                            && branches.is_empty()
                            && last_join != Some(pc)
                            && matches!(pending, Pending::None)
                            && pending_assignments == 0
                            && state.operands_len == 1
                            && next + 1 == entry.end,
                    )?;
                    state.pop(Operand::Value)?;
                    // RETURN is the full compiler epilogue and has no live edge.
                    self.exact_instructions(next, entry.end, &[XS_CODE_RETURN as u8], 1)?;
                    self.budget.debit(Work::Edge, 1)?;
                    break;
                }
                XS_CODE_UNCATCH | XS_CODE_THROW | XS_CODE_BRANCH_IF_1 => {
                    return Err(Refusal::Malformed)
                }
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
                XS_CODE_FUNCTION
                | XS_CODE_CONSTRUCTOR_FUNCTION
                | XS_CODE_GENERATOR_FUNCTION
                | XS_CODE_ASYNC_FUNCTION
                | XS_CODE_ASYNC_GENERATOR_FUNCTION => {
                    let symbol = self.symbol(bytes, true)?;
                    let empty = (op != XS_CODE_FUNCTION).then_some(op);
                    require(
                        empty.is_none()
                            || symbol == 0
                            || (self.combined && op == XS_CODE_CONSTRUCTOR_FUNCTION),
                    )?;
                    state.push(Operand::Function)?;
                    pending = Pending::Code(empty);
                }
                XS_CODE_CODE_1 | XS_CODE_CODE_2 => {
                    let Pending::Code(empty) = pending else {
                        return Err(Refusal::Malformed);
                    };
                    let length = if op == XS_CODE_CODE_2 {
                        usize::from(u16::from_le_bytes([bytes[1], bytes[2]]))
                    } else {
                        operand
                    };
                    let end = next + length;
                    require(length != 0 && end < entry.end)?;
                    self.budget.debit(Work::Edge, 1)?;
                    pending = Pending::Environment(next, end, empty);
                    pc = end;
                    continue;
                }
                XS_CODE_FUNCTION_ENVIRONMENT => {
                    let Pending::Environment(start, end, empty) = pending else {
                        return Err(Refusal::Malformed);
                    };
                    require(state.peek(0)? == Operand::Function)?;
                    state.push(Operand::Environment)?;
                    pending = Pending::Stores(start, end, self.captures.len(), empty);
                }
                XS_CODE_WITH => {
                    require(matches!(pending, Pending::ScopeEnvironment))?;
                    state.pop(Operand::EmptyEnvironmentInput)?;
                    require(
                        entry.parent == ROOT
                            && branches.is_empty()
                            && after_hoist.is_none()
                            && !state.result
                            && state.operands_len == 0
                            && state.bindings_len > 0
                            && pc == entry.start + 5 + 3 * state.bindings_len,
                    )?;
                    self.budget.debit(Work::AbstractSlot, state.bindings_len)?;
                    require(
                        state.bindings[..state.bindings_len]
                            .iter()
                            .all(|b| *b == Binding::NewCell),
                    )?;
                    state.push(Operand::Environment)?;
                    pending = Pending::ScopeStores(1);
                }
                XS_CODE_STORE_1 => {
                    if let Pending::ScopeStores(index) = pending {
                        require(operand == index)?;
                        pending = Pending::ScopeStores(index + 1);
                        pc = next;
                        self.budget.debit(Work::Edge, 1)?;
                        continue;
                    }
                    let Pending::Stores(_, _, first, empty) = pending else {
                        return Err(Refusal::Malformed);
                    };
                    require(
                        empty.is_none()
                            || (self.combined
                                && matches!(
                                    empty,
                                    Some(XS_CODE_CONSTRUCTOR_FUNCTION | XS_CODE_ASYNC_FUNCTION)
                                )),
                    )?;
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
                    if self.root_driver {
                        let mut symbols = std::mem::take(&mut self.capture_symbols);
                        self.reserve(&mut symbols, MAX_DESCRIPTORS, 1)?;
                        self.budget.debit(Work::AbstractSlot, 2)?;
                        let symbol = binding_symbols[operand - 1];
                        if self.combined && empty == Some(XS_CODE_ASYNC_FUNCTION) {
                            self.budget
                                .debit(Work::AbstractSlot, symbols.len() - first)?;
                            require(symbol != 0 && !symbols[first..].contains(&symbol))?;
                        }
                        symbols.push(symbol);
                        self.capture_symbols = symbols;
                    }
                }
                XS_CODE_POP => {
                    if matches!(pending, Pending::ScopeStores(_)) {
                        state.pop(Operand::Environment)?;
                        pending = Pending::None;
                    } else if let Pending::Stores(start, end, first, empty) = pending {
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
                        self.entry(child, empty)?;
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
                    if self.root_driver {
                        let first = usize::from(entry.first_capture);
                        self.budget.debit(Work::AbstractSlot, 2 * operand)?;
                        binding_symbols[..operand]
                            .copy_from_slice(&self.capture_symbols[first..first + operand]);
                    }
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
                    let symbol = if binding == Binding::Temporary {
                        0
                    } else {
                        require(
                            !declared_temporary
                                || (op == XS_CODE_NEW_LOCAL
                                    && (catch_declaration == Some(pc) || flow_declares_local)),
                        )?;
                        self.symbol(bytes, false)?
                    };
                    state.declare(binding, reserve)?;
                    if self.root_driver {
                        self.budget.debit(Work::AbstractSlot, 1)?;
                        let index = state.bindings_len - 1;
                        if catch_declaration == Some(pc) || flow_declares_local {
                            // UNWIND removes the catch name. A collision would
                            // replace the old name on only the caught path.
                            self.budget.debit(Work::AbstractSlot, index)?;
                            require(!binding_symbols[..index].contains(&symbol))?;
                        }
                        binding_symbols[index] = symbol;
                    }
                    if catch_declaration == Some(pc) {
                        let slot = u8::try_from(state.bindings_len).map_err(|_| Refusal::Limit)?;
                        let binding_code = [
                            XS_CODE_EXCEPTION as u8,
                            XS_CODE_LET_LOCAL_1 as u8,
                            slot,
                            XS_CODE_POP as u8,
                        ];
                        self.budget.debit(Work::InputBytes, binding_code.len())?;
                        require(code.get(next..next + binding_code.len()) == Some(&binding_code))?;
                    }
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
                        flow.as_ref().is_none_or(|flow| keep >= flow.cut())
                            && operand != 0
                            && state.bindings[keep..state.bindings_len]
                                .iter()
                                .all(|binding| {
                                    *binding == Binding::Temporary
                                        || (*binding == Binding::CatchLocal && operand == 1)
                                        || (self.combined
                                            && *binding == Binding::MutableLocal
                                            && operand == 1
                                            && (flow.is_none() || flow_unwinds_local))
                                }),
                    )?;
                    if let Some(block) = try_blocks.first() {
                        require(keep >= block.saved.bindings_len)?;
                        if state.bindings[keep] == Binding::CatchLocal {
                            require(
                                block
                                    .normal
                                    .as_ref()
                                    .is_some_and(|(target, _)| *target == next),
                            )?;
                        }
                    }
                    if state.bindings[keep] == Binding::MutableLocal {
                        self.budget.debit(Work::AbstractSlot, keep)?;
                        require(!binding_symbols[..keep].contains(&binding_symbols[keep]))?;
                    }
                    state.bindings_len = keep;
                }
                XS_CODE_VAR_LOCAL_1
                | XS_CODE_CONST_LOCAL_1
                | XS_CODE_LET_CLOSURE_1
                | XS_CODE_CONST_CLOSURE_1 => {
                    require(state.peek(0)? == Operand::Value)?;
                    require(
                        try_blocks
                            .first()
                            .is_none_or(|block| operand > block.saved.bindings_len),
                    )?;
                    let binding = state.binding(operand)?;
                    let (previous, initialized) =
                        if matches!(op, XS_CODE_LET_CLOSURE_1 | XS_CODE_CONST_CLOSURE_1) {
                            (Binding::NewCell, Binding::Cell)
                        } else {
                            (Binding::NewLocal, Binding::Local)
                        };
                    require(*binding == previous)?;
                    *binding = initialized;
                }
                XS_CODE_SET_LOCAL_1 | XS_CODE_PULL_LOCAL_1 => {
                    require(
                        try_blocks
                            .first()
                            .is_none_or(|block| operand != block.selector)
                            && flow.as_ref().is_none_or(|flow| operand > flow.cut()),
                    )?;
                    let binding = *state.binding(operand)?;
                    require(
                        state.peek(0)? == Operand::Value
                            && (binding == Binding::Temporary
                                || (self.combined && binding == Binding::MutableLocal)),
                    )?;
                    if op == XS_CODE_PULL_LOCAL_1 {
                        state.pop(Operand::Value)?;
                    }
                }
                XS_CODE_GET_LOCAL_1 | XS_CODE_GET_CLOSURE_1 => {
                    let binding = *state.binding(operand)?;
                    require(if op == XS_CODE_GET_LOCAL_1 {
                        matches!(
                            binding,
                            Binding::Local
                                | Binding::MutableLocal
                                | Binding::Temporary
                                | Binding::CatchLocal
                        )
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
                XS_CODE_INTEGER_1 | XS_CODE_UNDEFINED if self.root_driver => {
                    let next_op = (next < entry.end).then(|| code[next]);
                    self.budget
                        .debit(Work::InputBytes, usize::from(next_op.is_some()))?;
                    match (op, next_op.and_then(Opcode::from_u8)) {
                        (XS_CODE_INTEGER_1, Some(XS_CODE_EVAL)) => {
                            require(operand == 1)?;
                            state.push(Operand::EvalCount)?;
                            pending = Pending::Eval;
                        }
                        (XS_CODE_UNDEFINED, Some(XS_CODE_WITH)) => {
                            state.push(Operand::EmptyEnvironmentInput)?;
                            pending = Pending::ScopeEnvironment;
                        }
                        _ => state.push(Operand::Value)?,
                    }
                }
                XS_CODE_INTEGER_1 | XS_CODE_UNDEFINED | XS_CODE_OBJECT => {
                    state.push(Operand::Value)?
                }
                XS_CODE_STRING_1 | XS_CODE_STRING_2 => {
                    let payload_start = if op == XS_CODE_STRING_1 { 2 } else { 3 };
                    values::string(&bytes[payload_start..], self.budget)?;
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
                    let flags = bytes[4];
                    require(
                        bytes[3] == XS_CODE_INTEGER_1 as u8
                            && (matches!(flags, 0 | crate::interp::XS_NAME_FLAG)
                                || (self.combined && flags == values::METHOD_FLAGS)),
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
                XS_CODE_RUN_1 | XS_CODE_RUN_TAIL_1 => state.run(operand, true, self.budget)?,
                XS_CODE_EVAL => {
                    require(matches!(pending, Pending::Eval))?;
                    state.pop(Operand::EvalCount)?;
                    state.run(1, false, self.budget)?;
                    pending = Pending::None;
                }
                XS_CODE_START_GENERATOR | XS_CODE_START_ASYNC | XS_CODE_START_ASYNC_GENERATOR => {
                    require(empty_function.is_some())?;
                }
                XS_CODE_END => {
                    require(
                        next == entry.end
                            && (empty_function.is_some()
                                || (self.combined
                                    && entry.parent != ROOT
                                    && state.operands_len == 0
                                    && branches.is_empty())),
                    )?;
                    break;
                }
                XS_CODE_BRANCH_1 | XS_CODE_BRANCH_2 | XS_CODE_BRANCH_ELSE_1 => {
                    require(matches!(pending, Pending::None))?;
                    require(pending_assignments == 0)?;
                    let target = forward_target(next, bytes, entry.end)?;
                    if let Some(block) = try_blocks.first_mut() {
                        if block.normal.is_none()
                            && next + 1 == block.target
                            && op != XS_CODE_BRANCH_ELSE_1
                        {
                            require(branches.is_empty() && target > block.target)?;
                            // Match the saved cuts. The completed Script
                            // clause may have updated the result register.
                            state.matches_shape(&block.saved, true, self.budget)?;
                            self.exact_instructions(next, entry.end, &[XS_CODE_UNCATCH as u8], 1)?;
                            self.record_handler(Handler {
                                owner: index as u16,
                                kind: 0,
                                start: block.start,
                                end: next,
                                target: block.target,
                                lexical_depth: block.saved.bindings_len as u16,
                            })?;
                            block.normal = Some((target, state.result));
                            self.budget.debit(Work::Edge, 2)?;
                            self.budget.debit(Work::AbstractSlot, 4 * SLOTS)?;
                            state = block.saved;
                            pc = block.target;
                            continue;
                        }
                        let limit = block
                            .normal
                            .as_ref()
                            .map_or(block.target - 1, |(target, _)| *target);
                        require(target < limit)?;
                    }
                    if op == XS_CODE_BRANCH_ELSE_1 {
                        state.pop(Operand::Value)?;
                    } else {
                        reachable = false;
                    }
                    self.budget.debit(Work::AbstractSlot, 4 * SLOTS)?;
                    self.budget.debit(Work::Edge, 1)?;
                    self.reserve(&mut branches, MAX_OPEN_BRANCHES, 2 * SLOTS)?;
                    branches.push(Branch { target, state });
                }
                XS_CODE_RETURN | XS_CODE_END_ARROW => {
                    require((op == XS_CODE_RETURN) == (entry.parent == ROOT))?;
                    require(op != XS_CODE_RETURN || !self.root_terminal_throw)?;
                    require(
                        next == entry.end
                            && state.operands_len == 0
                            // Call frames initialize their result to undefined.
                            && (state.result || (self.root_driver && op == XS_CODE_END_ARROW))
                            && branches.is_empty(),
                    )?;
                    break;
                }
                _ if self.combined => values::transfer(op, bytes, operand, &mut state)?,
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
        self.allocated -= branches.capacity() * size_of::<Branch>()
            + try_blocks.capacity() * size_of::<TryBlock>()
            + binding_symbols.capacity() * size_of::<u16>();
        self.depth -= 1;
        Ok(())
    }

    fn finish(mut self) -> Check<Vec<u8>> {
        let bytes = 8
            + 20 * self.entries.len()
            + 8 * self.captures.len()
            + 20 * self.handlers.len()
            + 20 * self.suspends.len();
        self.scratch(bytes)?;
        let mut wire = Vec::new();
        wire.try_reserve_exact(bytes).map_err(|_| Refusal::Limit)?;
        self.scratch(wire.capacity())?;
        self.budget.debit(Work::AbstractSlot, bytes)?;
        wire.extend_from_slice(&(self.entries.len() as u16).to_le_bytes());
        wire.extend_from_slice(&(self.captures.len() as u16).to_le_bytes());
        wire.extend_from_slice(&(self.handlers.len() as u16).to_le_bytes());
        wire.extend_from_slice(&(self.suspends.len() as u16).to_le_bytes());
        let mut first_handler = 0usize;
        let mut first_capture = 0u16;
        for (owner, entry) in self.entries.iter().enumerate() {
            wire.extend_from_slice(&(entry.start as u32).to_le_bytes());
            wire.extend_from_slice(&(entry.end as u32).to_le_bytes());
            wire.extend_from_slice(&entry.parent.to_le_bytes());
            wire.extend_from_slice(&entry.locals.to_le_bytes());
            wire.extend_from_slice(&entry.captures.to_le_bytes());
            wire.extend_from_slice(&entry.max_operands.to_le_bytes());
            wire.extend_from_slice(&first_capture.to_le_bytes());
            wire.extend_from_slice(&(first_handler as u16).to_le_bytes());
            while let Some(handler) = self.handlers.get(first_handler) {
                self.budget.debit(Work::AbstractSlot, 1)?;
                if usize::from(handler.owner) != owner {
                    break;
                }
                first_handler += 1;
            }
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
        for handler in &self.handlers {
            wire.extend_from_slice(&handler.owner.to_le_bytes());
            wire.extend_from_slice(&handler.kind.to_le_bytes());
            wire.extend_from_slice(&(handler.start as u32).to_le_bytes());
            wire.extend_from_slice(&(handler.end as u32).to_le_bytes());
            wire.extend_from_slice(&(handler.target as u32).to_le_bytes());
            wire.extend_from_slice(&0u16.to_le_bytes());
            wire.extend_from_slice(&handler.lexical_depth.to_le_bytes());
        }
        for suspend in self.suspends {
            suspend.encode(&mut wire);
        }
        Ok(wire)
    }
}

pub(super) fn rooted_metadata(
    code: &[u8],
    symbol_count: usize,
    budget: &mut VerifierBudget,
) -> Check<Vec<u8>> {
    metadata(code, symbol_count, budget, false, false, false)
}

pub(super) fn root_driver_metadata(
    code: &[u8],
    symbol_count: usize,
    budget: &mut VerifierBudget,
) -> Check<Vec<u8>> {
    metadata(code, symbol_count, budget, true, false, false)
}

pub(super) fn combined_metadata(
    code: &[u8],
    symbol_count: usize,
    budget: &mut VerifierBudget,
) -> Check<Vec<u8>> {
    metadata(code, symbol_count, budget, true, true, false)
}

pub(super) fn combined_root_throw_metadata(
    code: &[u8],
    symbol_count: usize,
    budget: &mut VerifierBudget,
) -> Check<Vec<u8>> {
    metadata(code, symbol_count, budget, true, true, true)
}

fn metadata(
    code: &[u8],
    symbol_count: usize,
    budget: &mut VerifierBudget,
    root_driver: bool,
    combined: bool,
    root_terminal_throw: bool,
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
        capture_symbols: Vec::new(),
        handlers: Vec::new(),
        root_driver,
        combined,
        root_terminal_throw,
        suspends: Vec::new(),
        allocated: 0,
        depth: 0,
    };
    analysis.entry(
        Entry {
            start: 0,
            end: code.len(),
            parent: ROOT,
            locals: 0,
            captures: 0,
            first_capture: 0,
            max_operands: 0,
        },
        None,
    )?;
    analysis.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn metadata(code: &[u8]) -> Check<Vec<u8>> {
        rooted_metadata(code, 1, &mut VerifierBudget::new(100_000, 100_000))
    }

    fn driver_metadata(code: &[u8], symbols: usize) -> Check<Vec<u8>> {
        root_driver_metadata(code, symbols, &mut VerifierBudget::new(100_000, 100_000))
    }

    #[test]
    fn root_driver_checks_paired_catch_targets_and_metadata() {
        let code = [
            XS_CODE_BEGIN_STRICT as u8,
            0,
            XS_CODE_RESERVE_1 as u8,
            4,
            XS_CODE_NEW_TEMPORARY as u8,
            XS_CODE_NEW_TEMPORARY as u8,
            XS_CODE_NEW_TEMPORARY as u8,
            XS_CODE_INTEGER_1 as u8,
            0,
            XS_CODE_SET_LOCAL_1 as u8,
            2,
            XS_CODE_POP as u8,
            XS_CODE_CATCH_1 as u8,
            5,
            XS_CODE_UNDEFINED as u8,
            XS_CODE_SET_RESULT as u8,
            XS_CODE_BRANCH_1 as u8,
            14,
            XS_CODE_UNCATCH as u8,
            XS_CODE_CATCH_1 as u8,
            17,
            XS_CODE_UNDEFINED as u8,
            XS_CODE_SET_RESULT as u8,
            XS_CODE_NEW_LOCAL as u8,
            1,
            0,
            XS_CODE_EXCEPTION as u8,
            XS_CODE_LET_LOCAL_1 as u8,
            4,
            XS_CODE_POP as u8,
            XS_CODE_UNWIND_1 as u8,
            1,
            XS_CODE_INTEGER_1 as u8,
            2,
            XS_CODE_SET_LOCAL_1 as u8,
            2,
            XS_CODE_POP as u8,
            XS_CODE_UNCATCH as u8,
            XS_CODE_EXCEPTION as u8,
            XS_CODE_SET_LOCAL_1 as u8,
            1,
            XS_CODE_POP as u8,
            XS_CODE_GET_LOCAL_1 as u8,
            2,
            XS_CODE_BRANCH_IF_1 as u8,
            3,
            XS_CODE_GET_LOCAL_1 as u8,
            1,
            XS_CODE_THROW as u8,
            XS_CODE_UNWIND_1 as u8,
            3,
            XS_CODE_RETURN as u8,
        ];
        let check =
            |code: &[u8]| root_driver_metadata(code, 1, &mut VerifierBudget::new(100_000, 100_000));
        let table = check(&code).unwrap();
        assert_eq!(metadata(&code), Err(Refusal::Incompatible));
        assert_eq!(&table[..8], &[1, 0, 0, 0, 2, 0, 0, 0]);
        assert_eq!(&table[26..28], &[0, 0]);
        assert_eq!(
            &table[28..],
            &[
                0, 0, 0, 0, 14, 0, 0, 0, 18, 0, 0, 0, 19, 0, 0, 0, 0, 0, 3, 0, 0, 0, 1, 0, 21, 0,
                0, 0, 37, 0, 0, 0, 38, 0, 0, 0, 0, 0, 3, 0,
            ],
        );
        for (offset, replacement) in [
            (8, 1),   // exception selector must start clear
            (13, 4),  // catch landing at the structural UNCATCH
            (17, 15), // normal branch into the epilogue operand
            (20, 16), // cleanup landing at the normal UNCATCH
            (28, 3),  // binding into the saved lexical prefix
            (31, 2),  // unwinding past the catch local
            (35, 1),  // successful completion writes the exception slot
            (45, 2),  // discriminator lands on the throw instruction
        ] {
            let mut changed = code;
            changed[offset] = replacement;
            assert_eq!(check(&changed), Err(Refusal::Malformed), "offset {offset}");
        }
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
    fn strict_eval_consumes_a_literal_count_and_an_ordinary_call_frame() {
        let code = [
            XS_CODE_BEGIN_STRICT as u8,
            0,
            XS_CODE_UNDEFINED as u8,
            XS_CODE_UNDEFINED as u8,
            XS_CODE_CALL as u8,
            XS_CODE_UNDEFINED as u8,
            XS_CODE_INTEGER_1 as u8,
            1,
            XS_CODE_EVAL as u8,
            XS_CODE_SET_RESULT as u8,
            XS_CODE_RETURN as u8,
        ];
        assert!(driver_metadata(&code, 1).is_ok());
        assert_eq!(metadata(&code), Err(Refusal::Incompatible));
        for (offset, byte) in [
            (4, XS_CODE_NEW as u8),
            (4, XS_CODE_DUB as u8),
            (6, XS_CODE_NEW_LOCAL as u8),
            (7, 0),
            (7, 2),
            (7, 255),
        ] {
            let mut malformed = code;
            malformed[offset] = byte;
            assert_eq!(driver_metadata(&malformed, 1), Err(Refusal::Malformed));
        }
    }

    #[test]
    fn strict_scope_environment_stores_fresh_cells_in_order() {
        let code = [
            XS_CODE_BEGIN_STRICT as u8,
            0,
            XS_CODE_RESERVE_1 as u8,
            2,
            XS_CODE_NEW_CLOSURE as u8,
            1,
            0,
            XS_CODE_NEW_CLOSURE as u8,
            2,
            0,
            XS_CODE_UNDEFINED as u8,
            XS_CODE_WITH as u8,
            XS_CODE_STORE_1 as u8,
            1,
            XS_CODE_STORE_1 as u8,
            2,
            XS_CODE_POP as u8,
            XS_CODE_UNDEFINED as u8,
            XS_CODE_CONST_CLOSURE_1 as u8,
            1,
            XS_CODE_CONST_CLOSURE_1 as u8,
            2,
            XS_CODE_SET_RESULT as u8,
            XS_CODE_RETURN as u8,
        ];
        let check = |code: &[u8]| driver_metadata(code, 2);
        assert!(check(&code).is_ok());
        assert_eq!(
            rooted_metadata(&code, 2, &mut VerifierBudget::new(100_000, 100_000)),
            Err(Refusal::Incompatible)
        );
        for (offset, byte) in [
            (4, XS_CODE_NEW_LOCAL as u8),
            (10, XS_CODE_OBJECT as u8),
            (13, 2),
            (14, XS_CODE_POP as u8),
            (15, 1),
            (16, XS_CODE_STORE_1 as u8),
            (21, 1),
        ] {
            let mut malformed = code;
            malformed[offset] = byte;
            assert_eq!(check(&malformed), Err(Refusal::Malformed));
        }
    }

    #[test]
    fn special_function_templates_have_exact_bodies_and_no_captures() {
        let code = [
            XS_CODE_BEGIN_STRICT as u8,
            0,
            XS_CODE_ASYNC_FUNCTION as u8,
            0,
            0,
            XS_CODE_CODE_2 as u8,
            6,
            0,
            XS_CODE_BEGIN_STRICT as u8,
            0,
            XS_CODE_START_ASYNC as u8,
            XS_CODE_UNDEFINED as u8,
            XS_CODE_POP as u8,
            XS_CODE_END as u8,
            XS_CODE_FUNCTION_ENVIRONMENT as u8,
            XS_CODE_POP as u8,
            XS_CODE_SET_RESULT as u8,
            XS_CODE_RETURN as u8,
        ];
        let descriptors = driver_metadata(&code, 1).unwrap();
        assert_eq!(descriptors.len(), 8 + 2 * 20);
        assert_eq!(metadata(&code), Err(Refusal::Incompatible));
        let mut wide_body = code;
        wide_body[2] = XS_CODE_FUNCTION as u8;
        assert_eq!(metadata(&wide_body), Err(Refusal::Incompatible));
        for (offset, byte) in [
            (3, 1),
            (6, 5),
            (7, 1),
            (9, 1),
            (10, XS_CODE_START_GENERATOR as u8),
            (11, XS_CODE_OBJECT as u8),
            (13, XS_CODE_END_ARROW as u8),
            (15, XS_CODE_STORE_1 as u8),
        ] {
            let mut malformed = code;
            malformed[offset] = byte;
            assert_eq!(driver_metadata(&malformed, 1), Err(Refusal::Malformed));
        }
    }

    #[test]
    fn driver_arrow_can_return_the_frame_default() {
        let code = [
            XS_CODE_BEGIN_STRICT as u8,
            0,
            XS_CODE_FUNCTION as u8,
            0,
            0,
            XS_CODE_CODE_1 as u8,
            3,
            XS_CODE_BEGIN_STRICT as u8,
            0,
            XS_CODE_END_ARROW as u8,
            XS_CODE_FUNCTION_ENVIRONMENT as u8,
            XS_CODE_POP as u8,
            XS_CODE_SET_RESULT as u8,
            XS_CODE_RETURN as u8,
        ];
        assert!(driver_metadata(&code, 1).is_ok());
        assert_eq!(metadata(&code), Err(Refusal::Malformed));
        let without_result = [XS_CODE_BEGIN_STRICT as u8, 0, XS_CODE_RETURN as u8];
        assert_eq!(driver_metadata(&without_result, 1), Err(Refusal::Malformed));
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
