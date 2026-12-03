//! Prove private operand shapes even when no executable edge reaches an opener.

use std::collections::{btree_map::Entry, BTreeMap};

use crate::compiler::{ClassName, Op};

use super::{
    falls_through, private_intervals::leaves_private_expression, Flow, Layout, PrivateRole,
    PrivateSlot, Role, WireError, MAX_SLOTS,
};

impl Flow<'_> {
    pub(super) fn check_dead_private(
        &mut self,
        ops: &[Op],
        derived: bool,
        public_class_elements: bool,
    ) -> Result<(), WireError> {
        let mut checked = vec![false; ops.len()];
        let mut dead_count = Vec::with_capacity(ops.len() + 1);
        dead_count.push(0);
        for state in &self.states {
            dead_count.push(dead_count.last().unwrap() + usize::from(state.is_none()));
        }
        let dead_reference_tail = derived
            && ops.iter().enumerate().any(|(pc, op)| {
                self.states[pc].is_none() && matches!(op, Op::SuperGet(_) | Op::SuperFinish(_))
            });
        for (pc, op) in ops.iter().enumerate() {
            let (end, check_reference) = match op {
                Op::DerivedClassBegin { end, .. } | Op::SuperCallBegin { end } => {
                    (*end as usize, false)
                }
                Op::ClassBegin { end, .. } if public_class_elements => (*end as usize, false),
                Op::SuperReceiverBegin { end } => (*end as usize, true),
                _ => continue,
            };
            if checked[pc]
                || dead_count[end + 1] == dead_count[pc]
                    && !(check_reference && dead_reference_tail)
            {
                continue;
            }
            let mut initial = Layout::default();
            if matches!(
                op,
                Op::ClassBegin {
                    name: ClassName::Computed,
                    ..
                } | Op::DerivedClassBegin {
                    name: ClassName::Computed,
                    ..
                }
            ) {
                let owner = self.structure.builder_paths[pc].ok_or(WireError::ControlFlow)?;
                initial.private = self.private.push(
                    0,
                    PrivateSlot {
                        begin: owner,
                        floor: 1,
                        role: PrivateRole::Literal,
                    },
                );
                self.push_expression(&mut initial, 1, Role::LiteralKey { owner, prep: pc });
                initial.operands = 2;
            }
            if check_reference && matches!(ops[end], Op::SuperReference(1)) {
                let begin = self.structure.super_heads[pc].ok_or(WireError::ControlFlow)?;
                initial.super_head = Some(begin);
                self.push_expression(&mut initial, 0, Role::Head { begin });
                initial.operands = 1;
            }

            // Every synthetic branch points forward. Process in Code order so
            // all incoming String proofs can meet before any consumer executes.
            let mut work = BTreeMap::from([(pc, initial)]);
            let mut saw_end = false;
            while let Some((index, mut layout)) = work.pop_first() {
                *self.budget = self.budget.checked_sub(1).ok_or(WireError::Bounds)?;
                let op = ops.get(index).ok_or(WireError::ControlFlow)?;
                checked[index] = true;
                saw_end |= index == end;
                self.check_extended_reference_depth(index, layout.expressions)?;
                if leaves_private_expression(op) {
                    return Err(WireError::ControlFlow);
                }
                let (take, mut give, pair) =
                    self.consume_private(index, op, &mut layout, derived)?;
                self.take_strings(op, &mut layout, take)?;
                if !matches!(op, Op::Dup | Op::Dup2) {
                    layout.operands -= take;
                } else {
                    give -= take;
                }
                self.transition_builder(index, op, &mut layout, true)?;
                // A loop-head reference expires when its protected yield and
                // reference are consumed. The synthetic walk has no loop base.
                if check_reference && index > end && matches!(op, Op::SuperFinish(3)) {
                    if layout.super_head.is_some()
                        || layout.operands != 0
                        || layout.expressions != 0
                    {
                        return Err(WireError::ControlFlow);
                    }
                    continue;
                }
                self.produce_expression(index, op, &mut layout, pair, derived)?;
                // SuperDelete has no runtime normal edge. Analyze the rest of
                // the expression as if it produced one ordinary result.
                if matches!(op, Op::SuperFinish(2)) {
                    give = 1;
                }
                self.give_strings(op, &mut layout);
                layout.operands += give;
                if layout.operands > MAX_SLOTS {
                    return Err(WireError::Bounds);
                }
                let finished_reference = pair.is_some_and(|slot| {
                    matches!(slot.role, Role::Super { prep, .. } if prep == end)
                        && !matches!(op, Op::SuperGet(2))
                });
                if (!check_reference && index == end) || (check_reference && finished_reference) {
                    continue;
                }
                if falls_through(op) || matches!(op, Op::SuperFinish(2)) {
                    self.join_dead_edge(&mut work, index + 1, layout)?;
                } else if !matches!(op, Op::Jump(_)) {
                    return Err(WireError::ControlFlow);
                }
                if let Op::Jump(target)
                | Op::JumpIfFalse(target)
                | Op::JumpIfTrue(target)
                | Op::JumpIfNotNullish(target) = op
                {
                    let target = *target as usize;
                    if target <= index || !check_reference && target > end {
                        return Err(WireError::ControlFlow);
                    }
                    self.join_dead_edge(&mut work, target, layout)?;
                }
            }
            if !saw_end {
                return Err(WireError::ControlFlow);
            }
        }
        if dead_reference_tail
            && ops.iter().enumerate().any(|(pc, op)| {
                self.states[pc].is_none()
                    && matches!(op, Op::SuperGet(_) | Op::SuperFinish(_))
                    && !checked[pc]
            })
        {
            return Err(WireError::ControlFlow);
        }
        Ok(())
    }

    fn join_dead_edge(
        &mut self,
        work: &mut BTreeMap<usize, Layout>,
        pc: usize,
        layout: Layout,
    ) -> Result<(), WireError> {
        match work.entry(pc) {
            Entry::Vacant(entry) => {
                entry.insert(layout);
            }
            Entry::Occupied(mut entry) => {
                let prior = entry.get_mut();
                if prior.structural() != layout.structural() {
                    return Err(WireError::ControlFlow);
                }
                prior.strings = Self::join_strings(
                    &mut self.strings,
                    self.budget,
                    prior.strings,
                    layout.strings,
                )?;
            }
        }
        Ok(())
    }
}
