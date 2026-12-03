//! Derive the open/done states of records that can reach each pattern instruction.
//!
//! Abrupt routes remove all live pattern records before reaching a statement handler.
//! These states follow ordinary successors, including a resumed Await's success edge.
use crate::compiler::Op;

use super::{falls_through, Flow, WireError, MAX_NESTING};

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct RecordStates {
    open: [u64; MAX_NESTING / 64],
    done: [u64; MAX_NESTING / 64],
}

impl RecordStates {
    fn set(&mut self, index: usize, is_open: bool, is_done: bool) {
        let bit = 1u64 << (index % 64);
        let word = index / 64;
        self.open[word] = (self.open[word] & !bit) | (u64::from(is_open) * bit);
        self.done[word] = (self.done[word] & !bit) | (u64::from(is_done) * bit);
    }

    pub(super) fn get(self, index: usize) -> (bool, bool) {
        let bit = 1u64 << (index % 64);
        let word = index / 64;
        (self.open[word] & bit != 0, self.done[word] & bit != 0)
    }

    fn union(&mut self, other: Self) -> bool {
        let previous = *self;
        for i in 0..self.open.len() {
            self.open[i] |= other.open[i];
            self.done[i] |= other.done[i];
        }
        *self != previous
    }
}

pub(super) fn derive(
    ops: &[Op],
    flow: &Flow<'_>,
    budget: &mut usize,
) -> Result<Vec<RecordStates>, WireError> {
    let mut states = vec![RecordStates::default(); ops.len()];
    let mut depths = vec![0; ops.len()];
    let mut queue = Vec::new();
    for (pc, op) in ops.iter().enumerate() {
        if let Some(parent) = flow.structure.patterns[pc] {
            depths[pc] = depths[parent] + 1;
        }
        if flow.states[pc].is_some() && depths[pc] == 0 && matches!(op, Op::PatternAcquire(_)) {
            queue.push(pc);
        }
    }
    while let Some(pc) = queue.pop() {
        *budget = budget.checked_sub(1).ok_or(WireError::Bounds)?;
        let op = &ops[pc];
        let mut state = states[pc];
        let depth = depths[pc];
        match op {
            Op::PatternAcquire(_) => state.set(depth, true, false),
            Op::PatternNext(_) => state.set(depth - 1, state.get(depth - 1).0, true),
            Op::PatternArrayRest => state.set(depth - 1, false, true),
            Op::PatternEnd => state.set(depth - 1, false, false),
            _ => {}
        }
        let mut edge = |next: usize| {
            if depths[next] != 0 && states[next].union(state) {
                queue.push(next);
            }
        };
        if falls_through(op) {
            edge(pc + 1);
        }
        if let Op::Jump(target)
        | Op::JumpIfFalse(target)
        | Op::JumpIfTrue(target)
        | Op::JumpIfNotNullish(target)
        | Op::LogicalMemberBranch { target, .. } = op
        {
            edge(*target as usize);
        }
    }
    Ok(states)
}
