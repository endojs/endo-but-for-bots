//! Static transfers for the M5 numeric closure trial.
//!
//! Each body owns a straight-line instruction stream. CODE skips its inline
//! child and the verifier analyzes that child when its capture environment
//! has been constructed. CALL/RUN can only target a completed entry of known
//! arity and result. Captured cells are always initialized Numbers, so the
//! same proof applies to each activation and after every admitted write.

// The transfer table below describes the supported compiler output. A scope
// index addresses a live slot from one; symbol ids address the canonical
// symbol atom with zero reserved for an anonymous FUNCTION. Each arrow has
// zero parameter slots and returns a Number.
//
// Width | Opcodes                       | Transfer
// 1     | UNDEFINED                     | push undefined
// 1     | ADD, MULTIPLY                 | two Numbers become one Number
// 1     | INCREMENT                     | replace top Number with Number
// 1     | CALL                          | verify receiver/known function; push result and frame markers
// 1     | FUNCTION_ENVIRONMENT          | push temporary environment over pending function
// 1     | POP                           | discard value, or finalize temporary environment and function
// 1     | SET_RESULT                    | pop Number into result register
// 1     | RETURN, END_ARROW             | exact end; result Number; stack empty
// 2     | BEGIN_STRICT                  | entry only, zero declared arguments
// 2     | RESERVE_1                     | declare scope capacity in prologue
// 2     | INTEGER_1                     | signed immediate; push Number
// 2     | CODE_1                        | unsigned body length; skip child to parent successor
// 2     | RETRIEVE_1                    | import exact nonzero count of cells ahead of declarations
// 2     | GET_CLOSURE_1                 | read initialized cell into Number operand
// 2     | LET_CLOSURE_1                 | initialize owned cell with Number, preserving operand
// 2     | SET_CLOSURE_1                 | assign initialized cell with Number, preserving operand
// 2     | STORE_1                       | append visible initialized cell to temporary environment
// 2     | CONST_LOCAL_1, GET_LOCAL_1    | initialize constant from value; push initialized constant
// 2     | RUN_1                         | zero arguments; consume call quartet, push callee Number
// 3     | FUNCTION                      | symbol id; push pending function
// 3     | NEW_LOCAL, NEW_CLOSURE        | nonzero symbol id; append uninitialized binding
//
// Bounds apply to every entry, including uncalled bodies. Analysis uses at
// most 256 active lexical frames, and subject execution at most 256 call
// frames, the VM's usable value stack, and 1,000,000 dispatches.

use core::mem::size_of;

use super::{
    Refusal, VerifierBudget, Work, MAX_CODE_BYTES, MAX_DESCRIPTORS, MAX_ENTRIES, MAX_FRAME_SLOTS,
    MAX_SYMBOLS,
};
use crate::interp::{FRAME_OVERHEAD_SLOTS, STACK_SLOT_COUNT, STACK_SLOT_RESERVED};
use crate::Opcode::{self, *};

const NO_PARENT: u16 = u16::MAX;
const FRAME_SLOTS: usize = MAX_FRAME_SLOTS as usize;
const MAX_CALL_FRAMES: usize = 256;
const MAX_DISPATCHES: u64 = 1_000_000;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Operand {
    Number,
    Undefined,
    Function(u16),
    Building,
    Environment,
    ResultMarker,
    FrameMarker,
}

impl Operand {
    fn is_value(self) -> bool {
        matches!(self, Self::Number | Self::Undefined | Self::Function(_))
    }
}

// This pair denotes a declaration in an activation, not an address. The
// interpreter supplies the actual identity afresh for each activation and
// preserves it on STORE/RETRIEVE.
#[derive(Clone, Copy)]
struct CellOrigin {
    entry: u16,
    local: u16,
}

#[derive(Clone, Copy)]
enum Binding {
    NewLocal,
    NewCell,
    Const(Operand),
    Cell(CellOrigin),
}

#[derive(Clone, Copy)]
struct Slot {
    ordinal: u16,
    imported: bool,
    binding: Binding,
}

#[derive(Clone, Copy)]
struct Capture {
    source: u16,
    imported: bool,
    ordinal: u16,
    origin: CellOrigin,
}

#[derive(Clone, Copy)]
struct Entry {
    start: usize,
    end: usize,
    parent: u16,
    locals: u16,
    max_operands: u16,
    first_capture: u16,
    capture_count: u16,
    dispatches: u64,
    call_frames: usize,
    peak_live: usize,
    complete: bool,
}

impl Entry {
    fn new(start: usize, end: usize, parent: u16, first_capture: u16) -> Self {
        Self {
            start,
            end,
            parent,
            locals: 0,
            max_operands: 0,
            first_capture,
            capture_count: 0,
            dispatches: 0,
            call_frames: 1,
            peak_live: FRAME_OVERHEAD_SLOTS,
            complete: false,
        }
    }
}

#[derive(Clone, Copy)]
enum Pending {
    None,
    Code,
    Environment(u16),
    Stores(u16),
    Run(u16),
}

#[derive(Clone, Copy)]
struct Frame {
    entry: u16,
    pc: usize,
    operand_base: usize,
    scope_base: usize,
    reserve: usize,
    retrieved: bool,
    has_result: bool,
    pending: Pending,
}

// All growable backing storage lives here. Keep capacity after a pop so
// suspended frames and reused storage count exactly once. Grow explicitly
// so that the old and replacement allocations and slot copies are charged.
#[derive(Default)]
struct Analysis {
    entries: Vec<Entry>,
    captures: Vec<Capture>,
    frames: Vec<Frame>,
    operands: Vec<Operand>,
    scope: Vec<Slot>,
    capacity_bytes: usize,
}

fn push<T: Copy>(
    vec: &mut Vec<T>,
    value: T,
    limit: usize,
    capacity_bytes: &mut usize,
    budget: &mut VerifierBudget,
) -> Result<(), Refusal> {
    if vec.len() == limit {
        return Err(Refusal::Limit);
    }
    if vec.len() == vec.capacity() {
        let capacity = (vec.capacity() * 2).max(1).min(limit);
        budget.scratch(*capacity_bytes + capacity * size_of::<T>())?;
        budget.debit(Work::AbstractSlot, 2 * vec.len())?;
        let mut replacement = Vec::new();
        replacement
            .try_reserve_exact(capacity)
            .map_err(|_| Refusal::Limit)?;
        budget.scratch(*capacity_bytes + replacement.capacity() * size_of::<T>())?;
        replacement.extend_from_slice(vec);
        *capacity_bytes += (replacement.capacity() - vec.capacity()) * size_of::<T>();
        *vec = replacement;
    }
    budget.debit(Work::AbstractSlot, 1)?;
    vec.push(value);
    Ok(())
}

impl Analysis {
    fn add_entry(&mut self, entry: Entry, budget: &mut VerifierBudget) -> Result<u16, Refusal> {
        let index = self.entries.len() as u16;
        budget.debit(Work::Record, 1)?;
        push(
            &mut self.entries,
            entry,
            MAX_ENTRIES,
            &mut self.capacity_bytes,
            budget,
        )?;
        Ok(index)
    }

    fn enter(&mut self, entry: u16, budget: &mut VerifierBudget) -> Result<(), Refusal> {
        budget.debit(Work::AbstractSlot, 1)?;
        let frame = Frame {
            entry,
            pc: self.entries[usize::from(entry)].start,
            operand_base: self.operands.len(),
            scope_base: self.scope.len(),
            reserve: 0,
            retrieved: false,
            has_result: false,
            pending: Pending::None,
        };
        push(
            &mut self.frames,
            frame,
            MAX_CALL_FRAMES,
            &mut self.capacity_bytes,
            budget,
        )
    }

    fn operand(
        &self,
        frame: Frame,
        depth: usize,
        budget: &mut VerifierBudget,
    ) -> Result<Operand, Refusal> {
        budget.debit(Work::AbstractSlot, 1)?;
        let i = self
            .operands
            .len()
            .checked_sub(depth)
            .ok_or(Refusal::Malformed)?;
        require(i >= frame.operand_base)?;
        Ok(self.operands[i])
    }

    fn expect_operand(
        &self,
        frame: Frame,
        depth: usize,
        expected: Operand,
        budget: &mut VerifierBudget,
    ) -> Result<(), Refusal> {
        let actual = self.operand(frame, depth, budget)?;
        budget.debit(Work::AbstractSlot, 1)?;
        require(actual == expected)
    }

    fn push_operand(
        &mut self,
        frame: Frame,
        operand: Operand,
        budget: &mut VerifierBudget,
    ) -> Result<(), Refusal> {
        if self.operands.len() - frame.operand_base == FRAME_SLOTS {
            return Err(Refusal::Limit);
        }
        push(
            &mut self.operands,
            operand,
            FRAME_SLOTS * MAX_CALL_FRAMES,
            &mut self.capacity_bytes,
            budget,
        )
    }

    fn scope_index(&self, frame: Frame, index: usize) -> Result<usize, Refusal> {
        require(index != 0 && index <= self.scope.len() - frame.scope_base)?;
        Ok(frame.scope_base + index - 1)
    }

    fn push_scope(
        &mut self,
        frame: Frame,
        slot: Slot,
        budget: &mut VerifierBudget,
    ) -> Result<(), Refusal> {
        require(self.scope.len() - frame.scope_base < frame.reserve)?;
        push(
            &mut self.scope,
            slot,
            FRAME_SLOTS * MAX_CALL_FRAMES,
            &mut self.capacity_bytes,
            budget,
        )
    }

    fn finish(self, budget: &mut VerifierBudget) -> Result<(Vec<u8>, u64), Refusal> {
        // Only entry and capture rows survive into serialization.
        let Analysis {
            entries,
            captures,
            frames,
            operands,
            scope,
            capacity_bytes: _,
        } = self;
        drop((frames, operands, scope));
        let bytes = 8 + 20 * entries.len() + 8 * captures.len();
        let live =
            entries.capacity() * size_of::<Entry>() + captures.capacity() * size_of::<Capture>();
        budget.scratch(live + bytes + size_of::<u32>())?;
        let mut wire = Vec::new();
        wire.try_reserve_exact(bytes).map_err(|_| Refusal::Limit)?;
        budget.scratch(live + wire.capacity() + size_of::<u32>())?;
        budget.debit(Work::AbstractSlot, 2 * entries.len() + captures.len() + 1)?;
        wire.extend_from_slice(&(entries.len() as u16).to_le_bytes());
        wire.extend_from_slice(&(captures.len() as u16).to_le_bytes());
        wire.extend_from_slice(&0u32.to_le_bytes()); // Handler and suspend counts.
        for entry in &entries {
            wire.extend_from_slice(&(entry.start as u32).to_le_bytes());
            wire.extend_from_slice(&(entry.end as u32).to_le_bytes());
            wire.extend_from_slice(&entry.parent.to_le_bytes());
            wire.extend_from_slice(&entry.locals.to_le_bytes());
            wire.extend_from_slice(&entry.capture_count.to_le_bytes());
            wire.extend_from_slice(&entry.max_operands.to_le_bytes());
            wire.extend_from_slice(&entry.first_capture.to_le_bytes());
            wire.extend_from_slice(&0u16.to_le_bytes()); // First handler.
        }
        for (owner, entry) in entries.iter().enumerate() {
            let first = usize::from(entry.first_capture);
            for capture in &captures[first..first + usize::from(entry.capture_count)] {
                wire.extend_from_slice(&(owner as u16).to_le_bytes());
                wire.extend_from_slice(&capture.source.to_le_bytes());
                wire.push(u8::from(capture.imported));
                wire.push(0);
                wire.extend_from_slice(&capture.ordinal.to_le_bytes());
            }
        }
        Ok((wire, entries[0].dispatches))
    }
}

fn require(condition: bool) -> Result<(), Refusal> {
    if condition {
        Ok(())
    } else {
        Err(Refusal::Malformed)
    }
}

// Fixed widths include the opcode, but exclude the separately owned body
// after CODE_1. All operands in this frozen surface are a byte or u16 id.
fn width(op: Opcode) -> Result<usize, Refusal> {
    Ok(match op {
        XS_CODE_ADD
        | XS_CODE_CALL
        | XS_CODE_END_ARROW
        | XS_CODE_FUNCTION_ENVIRONMENT
        | XS_CODE_INCREMENT
        | XS_CODE_MULTIPLY
        | XS_CODE_POP
        | XS_CODE_RETURN
        | XS_CODE_SET_RESULT
        | XS_CODE_UNDEFINED => 1,
        XS_CODE_BEGIN_STRICT
        | XS_CODE_CODE_1
        | XS_CODE_CONST_LOCAL_1
        | XS_CODE_GET_CLOSURE_1
        | XS_CODE_GET_LOCAL_1
        | XS_CODE_INTEGER_1
        | XS_CODE_LET_CLOSURE_1
        | XS_CODE_RESERVE_1
        | XS_CODE_RETRIEVE_1
        | XS_CODE_RUN_1
        | XS_CODE_SET_CLOSURE_1
        | XS_CODE_STORE_1 => 2,
        XS_CODE_FUNCTION | XS_CODE_NEW_CLOSURE | XS_CODE_NEW_LOCAL => 3,
        _ => return Err(Refusal::Incompatible),
    })
}

pub(super) fn closure_metadata(
    code: &[u8],
    symbol_count: usize,
    budget: &mut VerifierBudget,
) -> Result<(Vec<u8>, u64), Refusal> {
    if code.len() > MAX_CODE_BYTES || symbol_count > MAX_SYMBOLS {
        return Err(Refusal::Limit);
    }
    let mut analysis = Analysis::default();
    analysis.add_entry(Entry::new(0, code.len(), NO_PARENT, 0), budget)?;
    analysis.enter(0, budget)?;
    while let Some(last) = analysis.frames.len().checked_sub(1) {
        budget.debit(Work::AbstractSlot, 2)?;
        let mut frame = analysis.frames[last];
        let entry_index = usize::from(frame.entry);
        let mut entry = analysis.entries[entry_index];
        require(frame.pc < entry.end)?;
        let at_start = frame.pc == entry.start;
        if !at_start {
            budget.debit(Work::Edge, 1)?;
        }
        budget.debit(Work::Instruction, 1)?;
        budget.debit(Work::InputBytes, 1)?;
        let op = Opcode::from_u8(code[frame.pc]).ok_or(Refusal::Incompatible)?;
        let width = width(op)?;
        let next = frame.pc + width;
        require(next <= entry.end)?;
        budget.debit(Work::InputBytes, width - 1)?;
        let operand = match width {
            1 => 0,
            2 => usize::from(code[frame.pc + 1]),
            3 => usize::from(u16::from_le_bytes([code[frame.pc + 1], code[frame.pc + 2]])),
            _ => unreachable!("trial opcodes have a fixed width"),
        };
        require((op == XS_CODE_BEGIN_STRICT) == at_start)?;
        match frame.pending {
            Pending::None => {}
            Pending::Code => require(op == XS_CODE_CODE_1)?,
            Pending::Environment(_) => require(op == XS_CODE_FUNCTION_ENVIRONMENT)?,
            Pending::Stores(_) => require(matches!(op, XS_CODE_STORE_1 | XS_CODE_POP))?,
            Pending::Run(_) => require(op == XS_CODE_RUN_1)?,
        }
        let previous = frame.pc;
        frame.pc = next;
        entry.dispatches += 1;
        let mut enter = None;
        match op {
            XS_CODE_BEGIN_STRICT => require(operand == 0)?,
            XS_CODE_RESERVE_1 => {
                // Only an optional prologue instruction reserves scope.
                require(previous == entry.start + 2)?;
                frame.reserve = operand;
            }
            XS_CODE_UNDEFINED => analysis.push_operand(frame, Operand::Undefined, budget)?,
            XS_CODE_INTEGER_1 => analysis.push_operand(frame, Operand::Number, budget)?,
            XS_CODE_FUNCTION => {
                require(operand <= symbol_count)?;
                analysis.push_operand(frame, Operand::Building, budget)?;
                frame.pending = Pending::Code;
            }
            XS_CODE_CODE_1 => {
                require(matches!(frame.pending, Pending::Code))?;
                analysis.expect_operand(frame, 1, Operand::Building, budget)?;
                let end = next + operand;
                // The parent needs a successor after the skipped body.
                require(operand != 0 && end < entry.end)?;
                let first = analysis.captures.len() as u16;
                let child =
                    analysis.add_entry(Entry::new(next, end, frame.entry, first), budget)?;
                frame.pending = Pending::Environment(child);
                frame.pc = end;
            }
            XS_CODE_FUNCTION_ENVIRONMENT => {
                let Pending::Environment(child) = frame.pending else {
                    return Err(Refusal::Malformed);
                };
                analysis.expect_operand(frame, 1, Operand::Building, budget)?;
                analysis.push_operand(frame, Operand::Environment, budget)?;
                frame.pending = Pending::Stores(child);
            }
            XS_CODE_STORE_1 => {
                let Pending::Stores(child) = frame.pending else {
                    return Err(Refusal::Malformed);
                };
                analysis.expect_operand(frame, 1, Operand::Environment, budget)?;
                let slot = analysis.scope_index(frame, operand)?;
                budget.debit(Work::AbstractSlot, 2)?;
                let Slot {
                    ordinal,
                    imported,
                    binding: Binding::Cell(origin),
                } = analysis.scope[slot]
                else {
                    return Err(Refusal::Malformed);
                };
                // Imports may be re-exported to a nested child. The row
                // names the immediate parent slot, while its cell identity
                // continues to name the original declaration.
                if imported {
                    require(origin.entry < frame.entry)?;
                } else {
                    require(origin.entry == frame.entry && origin.local == ordinal)?;
                }
                let child = &mut analysis.entries[usize::from(child)];
                if usize::from(child.capture_count) == FRAME_SLOTS {
                    return Err(Refusal::Limit);
                }
                budget.debit(Work::Record, 1)?;
                push(
                    &mut analysis.captures,
                    Capture {
                        source: frame.entry,
                        imported,
                        ordinal,
                        origin,
                    },
                    MAX_DESCRIPTORS,
                    &mut analysis.capacity_bytes,
                    budget,
                )?;
                budget.debit(Work::AbstractSlot, 1)?;
                child.capture_count += 1;
            }
            XS_CODE_POP => {
                let top = analysis.operand(frame, 1, budget)?;
                budget.debit(Work::AbstractSlot, 1)?;
                analysis.operands.pop();
                if let Pending::Stores(child) = frame.pending {
                    require(top == Operand::Environment)?;
                    analysis.expect_operand(frame, 1, Operand::Building, budget)?;
                    budget.debit(Work::AbstractSlot, 1)?;
                    *analysis.operands.last_mut().expect("checked stack") =
                        Operand::Function(child);
                    frame.pending = Pending::None;
                    enter = Some(child);
                } else {
                    require(top.is_value())?;
                }
            }
            XS_CODE_RETRIEVE_1 => {
                require(entry.parent != NO_PARENT && !frame.retrieved && entry.locals == 0)?;
                require(
                    analysis.scope.len() == frame.scope_base
                        && analysis.operands.len() == frame.operand_base,
                )?;
                require(operand != 0 && operand == usize::from(entry.capture_count))?;
                for ordinal in 0..operand {
                    budget.debit(Work::AbstractSlot, 1)?;
                    let capture = analysis.captures[usize::from(entry.first_capture) + ordinal];
                    analysis.push_scope(
                        frame,
                        Slot {
                            ordinal: ordinal as u16,
                            imported: true,
                            binding: Binding::Cell(capture.origin),
                        },
                        budget,
                    )?;
                }
                frame.retrieved = true;
            }
            XS_CODE_NEW_LOCAL | XS_CODE_NEW_CLOSURE => {
                require(operand != 0 && operand <= symbol_count)?;
                require(entry.capture_count == 0 || frame.retrieved)?;
                if usize::from(entry.locals) == FRAME_SLOTS {
                    return Err(Refusal::Limit);
                }
                let binding = if op == XS_CODE_NEW_LOCAL {
                    Binding::NewLocal
                } else {
                    Binding::NewCell
                };
                analysis.push_scope(
                    frame,
                    Slot {
                        ordinal: entry.locals,
                        imported: false,
                        binding,
                    },
                    budget,
                )?;
                entry.locals += 1;
            }
            XS_CODE_CONST_LOCAL_1 | XS_CODE_LET_CLOSURE_1 | XS_CODE_SET_CLOSURE_1 => {
                let index = analysis.scope_index(frame, operand)?;
                let value = analysis.operand(frame, 1, budget)?;
                budget.debit(Work::AbstractSlot, 4)?; // read and compare both slots; write binding below
                let slot = &mut analysis.scope[index];
                slot.binding = match (op, slot.binding) {
                    (XS_CODE_CONST_LOCAL_1, Binding::NewLocal) if value.is_value() => {
                        Binding::Const(value)
                    }
                    (XS_CODE_LET_CLOSURE_1, Binding::NewCell) if value == Operand::Number => {
                        Binding::Cell(CellOrigin {
                            entry: frame.entry,
                            local: slot.ordinal,
                        })
                    }
                    (XS_CODE_SET_CLOSURE_1, Binding::Cell(origin)) if value == Operand::Number => {
                        Binding::Cell(origin)
                    }
                    _ => return Err(Refusal::Malformed),
                };
            }
            XS_CODE_GET_LOCAL_1 | XS_CODE_GET_CLOSURE_1 => {
                let index = analysis.scope_index(frame, operand)?;
                budget.debit(Work::AbstractSlot, 2)?;
                let value = match (op, analysis.scope[index].binding) {
                    (XS_CODE_GET_LOCAL_1, Binding::Const(value)) => value,
                    (XS_CODE_GET_CLOSURE_1, Binding::Cell(_)) => Operand::Number,
                    _ => return Err(Refusal::Malformed),
                };
                analysis.push_operand(frame, value, budget)?;
            }
            XS_CODE_INCREMENT => analysis.expect_operand(frame, 1, Operand::Number, budget)?,
            XS_CODE_ADD | XS_CODE_MULTIPLY => {
                analysis.expect_operand(frame, 1, Operand::Number, budget)?;
                analysis.expect_operand(frame, 2, Operand::Number, budget)?;
                // Both inputs and the replacement have the same abstract type.
                analysis.operands.pop();
                budget.debit(Work::AbstractSlot, 1)?;
            }
            XS_CODE_CALL => {
                budget.debit(Work::AbstractSlot, 1)?;
                let Operand::Function(target) = analysis.operand(frame, 1, budget)? else {
                    return Err(Refusal::Malformed);
                };
                analysis.expect_operand(frame, 2, Operand::Undefined, budget)?;
                analysis.push_operand(frame, Operand::ResultMarker, budget)?;
                analysis.push_operand(frame, Operand::FrameMarker, budget)?;
                frame.pending = Pending::Run(target);
            }
            XS_CODE_RUN_1 => {
                let Pending::Run(target) = frame.pending else {
                    return Err(Refusal::Malformed);
                };
                // Every admitted entry declares zero parameters.
                require(operand == 0)?;
                analysis.expect_operand(frame, 1, Operand::FrameMarker, budget)?;
                analysis.expect_operand(frame, 2, Operand::ResultMarker, budget)?;
                analysis.expect_operand(frame, 3, Operand::Function(target), budget)?;
                analysis.expect_operand(frame, 4, Operand::Undefined, budget)?;
                budget.debit(Work::AbstractSlot, 1)?;
                let callee = analysis.entries[usize::from(target)];
                require(callee.complete)?;
                budget.debit(Work::Edge, 2)?; // call entry and return to the successor
                entry.dispatches += callee.dispatches;
                entry.call_frames = entry.call_frames.max(1 + callee.call_frames);
                // Include the VM's pre-truncation frame allocation check, then
                // the suspended caller plus the entire verified callee demand.
                let suspended = analysis.operands.len() - frame.operand_base - 4
                    + analysis.scope.len()
                    - frame.scope_base
                    + FRAME_OVERHEAD_SLOTS;
                entry.peak_live = entry
                    .peak_live
                    .max(suspended + (2 * FRAME_OVERHEAD_SLOTS).max(callee.peak_live));
                analysis.operands.truncate(analysis.operands.len() - 4);
                analysis.push_operand(frame, Operand::Number, budget)?;
                frame.pending = Pending::None;
            }
            XS_CODE_SET_RESULT => {
                analysis.expect_operand(frame, 1, Operand::Number, budget)?;
                analysis.operands.pop();
                budget.debit(Work::AbstractSlot, 1)?;
                frame.has_result = true;
            }
            XS_CODE_RETURN | XS_CODE_END_ARROW => {
                require((op == XS_CODE_RETURN) == (entry.parent == NO_PARENT))?;
                require(frame.pc == entry.end && analysis.operands.len() == frame.operand_base)?;
                budget.debit(Work::AbstractSlot, 2)?;
                require(frame.has_result && (entry.capture_count == 0 || frame.retrieved))?;
                entry.complete = true;
            }
            _ => unreachable!("checked transfer width"),
        }
        let operands = analysis.operands.len() - frame.operand_base;
        let scope = analysis.scope.len() - frame.scope_base;
        entry.max_operands = entry.max_operands.max(operands as u16);
        entry.peak_live = entry.peak_live.max(operands + scope + FRAME_OVERHEAD_SLOTS);
        if entry.dispatches > MAX_DISPATCHES
            || entry.call_frames > MAX_CALL_FRAMES
            || entry.peak_live > STACK_SLOT_COUNT - STACK_SLOT_RESERVED
        {
            return Err(Refusal::Limit);
        }
        budget.debit(Work::AbstractSlot, 2)?;
        analysis.entries[entry_index] = entry;
        if entry.complete {
            analysis.scope.truncate(frame.scope_base);
            analysis.frames.pop();
        } else {
            analysis.frames[last] = frame;
            if let Some(child) = enter {
                analysis.enter(child, budget)?;
            }
        }
    }
    analysis.finish(budget)
}
