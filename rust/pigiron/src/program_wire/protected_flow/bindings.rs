//! Check binding-pattern intervals and their private operand refinements.
use std::collections::BTreeSet;

use crate::compiler::{BindingMode, LoopKind, Op, PatternAssignmentReference, PatternOperandKind};

use super::{Flow, FunctionContext, Layout, Structure, WireError, MAX_NESTING, MAX_SLOTS};

impl Structure<'_> {
    pub(super) fn check_patterns(
        &mut self,
        ops: &[Op],
        context: FunctionContext<'_>,
        depths: &[usize],
    ) -> Result<(), WireError> {
        use Op::*;
        let body = self.body;
        let region_ends: BTreeSet<_> = self.regions.iter().map(|r| r.end).collect();
        let mut stack = Vec::new();
        let mut used_end = BTreeSet::new();
        let mut held_references = Vec::new();
        for (pc, op) in ops.iter().enumerate() {
            if context.has_assignment_patterns {
                self.pattern_reference_paths[pc] = held_references.last().copied();
                if let Some(extract) = self.pattern_extracts.get(&pc) {
                    if held_references.pop().as_ref() != Some(extract) {
                        return Err(WireError::ControlFlow);
                    }
                } else if !held_references.is_empty()
                    && super::private_intervals::leaves_private_expression(op)
                    && !is_assignment_pattern_flow(op)
                {
                    return Err(WireError::ControlFlow);
                }
            }
            let inner = stack.last().copied();
            self.patterns[pc] = inner;
            if !context.has_patterns && is_pattern_op(op) {
                return Err(WireError::Incompatible);
            }
            if pc < body {
                if self.paths[pc].is_some()
                    || self.loops.paths[pc].is_some()
                    || matches!(
                        op,
                        Await
                            | ReturnFunction
                            | ReturnScript
                            | Break(_)
                            | Continue(_)
                            | ReceiveTransfer(..)
                            | EnterScope(_)
                            | LeaveScope
                            | InstantiateBody(..)
                            | Initialize(_)
                            | PushCompletion
                            | MergeCompletion
                            | ResetCompletion
                            | SetCompletion
                    )
                    || matches!(op, FinishFormals) != (pc + 1 == body)
                {
                    return Err(WireError::ControlFlow);
                }
            } else if matches!(op, FormalValue | FormalRest | FinishFormals) {
                return Err(WireError::ControlFlow);
            }
            if inner.is_some()
                && (matches!(
                    op,
                    EnterTry(_)
                        | CatchEntry(_)
                        | FinallyEntry(_)
                        | EndPhase(_)
                        | ForInAcquire(_)
                        | ForInStep
                        | ForInRepeat
                        | ForOfAcquire(_)
                        | ForAwaitAcquire(_)
                        | ForOfStep
                        | ForAwaitStep
                        | ForOfRepeat
                        | ForAwaitRepeat
                        | ForOfHeadName(_)
                        | ReceiveTransfer(..)
                        | Break(_)
                        | Continue(_)
                        | ReturnFunction
                        | ReturnScript
                        | InstantiateBody(..)
                        | EnterScope(_)
                        | LeaveScope
                        | PushCompletion
                        | MergeCompletion
                        | ResetCompletion
                        | SetCompletion
                        | FinishFormals
                ) || region_ends.contains(&pc))
            {
                return Err(WireError::ControlFlow);
            }
            match op {
                PatternAcquire(end) => {
                    let end = *end as usize;
                    if end <= pc
                        || ops.get(end) != Some(&PatternEnd)
                        || !used_end.insert(end)
                        || self.paths[end] != self.paths[pc]
                        || self.loops.paths[end] != self.loops.paths[pc]
                    {
                        return Err(WireError::ControlFlow);
                    }
                    stack.push(pc);
                    let mut loop_path = self.loops.paths[pc];
                    let mut depth = stack.len() + depths[pc];
                    while let Some(id) = loop_path {
                        depth += 1;
                        loop_path = self.loops.paths[id];
                    }
                    if depth > MAX_NESTING {
                        return Err(WireError::Bounds);
                    }
                }
                PatternEnd
                    if !stack
                        .pop()
                        .is_some_and(|id| ops[id] == PatternAcquire(pc as u32)) =>
                {
                    return Err(WireError::ControlFlow);
                }
                PatternNext(_) | PatternArrayRest if inner.is_none() => {
                    return Err(WireError::ControlFlow);
                }
                PatternGet(keys, _) | PatternObjectRest(keys) if *keys as usize >= MAX_SLOTS => {
                    return Err(WireError::Bounds);
                }
                PatternGetWithReference(..) | PatternObjectRestWithReference(..)
                    if !context.has_assignment_patterns =>
                {
                    let acquire = self.loops.paths[pc].ok_or(WireError::ControlFlow)?;
                    if self.loops.definitions[&acquire].kind != LoopKind::ForAwait {
                        return Err(WireError::ControlFlow);
                    }
                }
                PatternGetWithReference(_, _, reference)
                | PatternObjectRestWithReference(_, reference) => {
                    // A held reference goes straight to its writer unless the
                    // extracted value is tested for undefined first.
                    let write = match ops.get(pc + 1..pc + 6) {
                        Some(
                            [Dup, Undefined, Binary(crate::compiler::Binary::StrictEqual), JumpIfFalse(write), Pop],
                        ) if (*write as usize) > pc + 6 => *write as usize,
                        _ => pc + 1,
                    };
                    let valid_write = match reference {
                        PatternAssignmentReference::Private => {
                            matches!(ops.get(write), Some(PrivateSet { mode: 0, .. }))
                        }
                        PatternAssignmentReference::Public => ops.get(write) == Some(&Set),
                        PatternAssignmentReference::Super => {
                            ops.get(write) == Some(&SuperFinish(0))
                        }
                    };
                    if !valid_write
                        || ops.get(write + 1) != Some(&Pop)
                        || self.pattern_extracts.insert(write, pc).is_some()
                    {
                        return Err(WireError::ControlFlow);
                    }
                    self.pattern_writes.insert(pc);
                    held_references.push(pc);
                    if held_references.len() > MAX_NESTING {
                        return Err(WireError::Bounds);
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }
}

pub(super) fn is_assignment_pattern_flow(op: &Op) -> bool {
    matches!(
        op,
        Op::PatternAcquire(_)
            | Op::PatternEnd
            | Op::PatternBind
            | Op::PatternResolve(BindingMode::Assign, _)
    )
}

fn is_pattern_op(op: &Op) -> bool {
    use Op::*;
    matches!(
        op,
        PatternAcquire(_)
            | PatternNext(_)
            | PatternArrayRest
            | PatternEnd
            | PatternObject
            | PatternKey
            | PatternGet(..)
            | PatternGetWithReference(..)
            | PatternObjectRest(_)
            | PatternObjectRestWithReference(..)
            | PatternResolve(..)
            | PatternBind
            | FormalValue
            | FormalRest
            | FinishFormals
    )
}

impl Flow<'_> {
    pub(super) fn take_pattern_operands(
        &self,
        op: &Op,
        layout: &mut Layout,
        take: usize,
        derived: bool,
    ) -> Result<(), WireError> {
        use Op::*;
        let input = layout.operands;
        let width = op
            .pattern_assignment_reference()
            .map_or(0, |reference| reference.width(derived));
        use PatternOperandKind::{CheckedSource, PropertyKey};
        match op {
            PatternGet(keys, _) | PatternGetWithReference(keys, _, _) => {
                let mut kinds = layout.kinds;
                let key_end = input.checked_sub(width).ok_or(WireError::ControlFlow)?;
                if key_end < *keys as usize + 2 {
                    return Err(WireError::ControlFlow);
                }
                for depth in (key_end - *keys as usize - 1..key_end).rev() {
                    let (parent, _) = self
                        .kinds
                        .pop(kinds)
                        .filter(|entry| entry.1 == (depth, PropertyKey))
                        .ok_or(WireError::ControlFlow)?;
                    kinds = parent;
                }
                if self
                    .kinds
                    .pop(kinds)
                    .is_none_or(|entry| entry.1 != (key_end - *keys as usize - 2, CheckedSource))
                {
                    return Err(WireError::ControlFlow);
                }
                layout.kinds = self.kinds.pop(layout.kinds).unwrap().0;
            }
            PatternObjectRest(keys) | PatternObjectRestWithReference(keys, _) => {
                let key_end = input - width;
                for depth in (key_end - *keys as usize..key_end).rev() {
                    layout.kinds = self
                        .kinds
                        .pop(layout.kinds)
                        .filter(|entry| entry.1 == (depth, PropertyKey))
                        .ok_or(WireError::ControlFlow)?
                        .0;
                }
                layout.kinds = self
                    .kinds
                    .pop(layout.kinds)
                    .filter(|entry| entry.1 == (input - take, CheckedSource))
                    .ok_or(WireError::ControlFlow)?
                    .0;
            }
            Pop if self
                .kinds
                .pop(layout.kinds)
                .is_some_and(|entry| entry.1 == (input - 1, CheckedSource)) =>
            {
                layout.kinds = self.kinds.pop(layout.kinds).unwrap().0
            }
            _ if take != 0
                && self
                    .kinds
                    .pop(layout.kinds)
                    .is_some_and(|(_, (depth, _))| depth >= input - take) =>
            {
                return Err(WireError::ControlFlow);
            }
            _ => {}
        }
        Ok(())
    }
}
