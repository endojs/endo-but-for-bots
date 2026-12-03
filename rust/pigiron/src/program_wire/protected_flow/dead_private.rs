//! Prove private operand shapes even when no executable edge reaches an opener.

use std::collections::{btree_map::Entry, BTreeMap, BTreeSet};

use crate::compiler::{
    BindingMode, BindingReference, ClassName, Op, PatternAssignmentReference, PatternOperandKind,
};

use super::{
    falls_through, private_intervals::leaves_private_expression, Flow, Layout, PrivateRole,
    PrivateSlot, Role, WireError, MAX_SLOTS,
};

impl Flow<'_> {
    // The synthetic walk starts at the super reference opener. The checked
    // pattern source and keys were evaluated before that opener, so model
    // precisely their relative prefix when proving the reference's consumer.
    fn seed_dead_assignment_pattern(
        &mut self,
        op: &Op,
        end: usize,
        layout: &mut Layout,
        derived: bool,
    ) -> Result<bool, WireError> {
        let keys = match op {
            Op::PatternGetWithReference(keys, _, PatternAssignmentReference::Super) => *keys + 1,
            Op::PatternObjectRestWithReference(keys, PatternAssignmentReference::Super) => *keys,
            _ => return Ok(false),
        } as usize;
        let Some((parent, pair)) = self.expressions.pop(layout.expressions) else {
            return Ok(false);
        };
        if !matches!(pair.role, Role::Super { prep, .. } if prep == end) {
            return Ok(false);
        }
        let width = PatternAssignmentReference::Super.width(derived);
        if parent != 0
            || pair.position != 0
            || layout.operands != width
            || layout.kinds != 0
            || layout.private != 0
            || keys + width >= MAX_SLOTS
        {
            return Err(WireError::ControlFlow);
        }
        *self.budget = self.budget.checked_sub(keys + 1).ok_or(WireError::Bounds)?;
        layout.expressions = parent;
        layout.kinds = self.kinds.push(0, (0, PatternOperandKind::CheckedSource));
        for key in 1..=keys {
            layout.kinds = self
                .kinds
                .push(layout.kinds, (key, PatternOperandKind::PropertyKey));
        }
        layout.operands += keys + 1;
        self.push_expression(layout, keys + 1, pair.role);
        Ok(true)
    }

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
        let dead_reference_tail = (derived || self.structure.assignment_patterns)
            && ops.iter().enumerate().any(|(pc, op)| {
                self.states[pc].is_none() && matches!(op, Op::SuperGet(_) | Op::SuperFinish(_))
            });
        let dead_super_reference = !derived
            && (self.structure.assignment_patterns && dead_reference_tail
                || self
                    .structure
                    .logical_members
                    .members()
                    .any(|site| site.kind == 1 && self.states[site.branch].is_none())
                || ops.iter().enumerate().any(|(pc, op)| {
                    self.states[pc].is_none()
                        && op.pattern_assignment_reference()
                            == Some(PatternAssignmentReference::Super)
                }));
        for (pc, op) in ops.iter().enumerate() {
            let logical = self
                .structure
                .logical_members
                .producer(pc)
                .filter(|site| site.kind == 0)
                .or_else(|| {
                    self.structure
                        .logical_members
                        .producer(pc + 1)
                        .filter(|site| site.kind == 2)
                });
            let compound = self.structure.compound_sets.get(&pc).copied();
            let (end, check_reference, ordinary_super) = match op {
                Op::GetNameReference(_) if self.states[pc].is_none() => {
                    (compound.ok_or(WireError::ControlFlow)?, false, false)
                }
                Op::DerivedClassBegin { end, .. } | Op::SuperCallBegin { end } => {
                    (*end as usize, false, false)
                }
                Op::ClassBegin { end, .. } if public_class_elements => {
                    (*end as usize, false, false)
                }
                Op::SuperReceiverBegin { end } => (*end as usize, true, false),
                Op::SuperReference(0) if dead_super_reference && self.states[pc].is_none() => {
                    (pc, true, true)
                }
                _ if logical.is_some() => (logical.unwrap().join, false, false),
                _ => continue,
            };
            if checked[pc]
                || dead_count[end + 1] == dead_count[pc]
                    && !(check_reference && dead_reference_tail)
            {
                continue;
            }
            let mut initial = Layout::default();
            let mut ambient_compounds = Vec::new();
            let mut path = self.structure.compound_path(pc);
            while let Some(get) = path {
                ambient_compounds.push(get);
                path = self.structure.compound_path(get);
            }
            for get in ambient_compounds.into_iter().rev() {
                self.push_compound_reference(&mut initial, get, 0)?;
            }
            if ordinary_super || logical.is_some_and(|site| site.kind == 2) {
                initial.operands = 1;
            } else if logical.is_some() {
                initial.operands = 2;
            }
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

            // Process in Code order so forward inputs meet before execution.
            // Same-layout loops inside logical arms can revisit a String proof.
            let mut layouts = BTreeMap::from([(pc, initial)]);
            let mut work = BTreeSet::from([pc]);
            let mut saw_end = false;
            let mut reference_join = None;
            let mut pattern_bases = BTreeMap::new();
            let ambient = self.structure.logical_members.path(pc);
            let ambient_pattern = self.structure.patterns[pc];
            while let Some(index) = work.pop_first() {
                let mut layout = layouts[&index];
                *self.budget = self.budget.checked_sub(1).ok_or(WireError::Bounds)?;
                let op = ops.get(index).ok_or(WireError::ControlFlow)?;
                saw_end |= index == end;
                if !self.structure.compound_paths.is_empty() {
                    self.check_compound_layout(index, layout.references)?;
                }
                self.check_extended_reference_depth(index, layout.expressions)?;
                self.check_logical_layout(index, layout, ambient)?;
                if logical.is_some() && index == end || reference_join == Some(index) {
                    continue;
                }
                checked[index] = true;
                let logical_arm = self.structure.logical_members.path(index) != ambient
                    && self.structure.logical_members.path(index).is_some();
                let abrupt = (logical_arm || self.structure.compound_path(index).is_some())
                    && match op {
                        Op::Throw | Op::Break(_) | Op::Continue(_) => true,
                        Op::ReturnFunction => {
                            self.structure.compound_path(index).is_some()
                                || layout.references == 0
                                    && (self.structure.paths[index].is_some()
                                        || self.structure.loops.paths[index].is_some())
                        }
                        _ => false,
                    };
                let held_source = check_reference
                    && index > end
                    && self.seed_dead_assignment_pattern(op, end, &mut layout, derived)?;
                let binding_allowed = logical_arm
                    || ordinary_super
                    || held_source
                    || self.structure.assignment_patterns;
                let binding = binding_allowed
                    && matches!(
                        op,
                        Op::PatternAcquire(_)
                            | Op::PatternEnd
                            | Op::PatternBind
                            | Op::PatternResolve(BindingMode::Assign, _)
                    );
                if leaves_private_expression(op) && !abrupt && !binding {
                    return Err(WireError::ControlFlow);
                }
                let (take, mut give, pair) =
                    self.consume_private(index, op, &mut layout, derived)?;
                self.take_strings(op, &mut layout, take)?;
                let input = layout.operands;
                if binding_allowed {
                    self.take_pattern_operands(op, &mut layout, take, derived)?;
                }
                if !matches!(op, Op::Dup | Op::Dup2) {
                    layout.operands -= take;
                } else {
                    give -= take;
                }
                if binding_allowed {
                    use PatternOperandKind::{CheckedSource, PropertyKey};
                    if matches!(op, Op::PatternBind) {
                        self.pop_binding_reference(&mut layout, None)?;
                    }
                    let active =
                        self.structure.patterns[index].filter(|id| Some(*id) != ambient_pattern);
                    if let Some(id) = active {
                        let base = *pattern_bases.get(&id).ok_or(WireError::ControlFlow)?;
                        if !self.retains(layout, base)
                            || matches!(op, Op::PatternEnd)
                                && layout.structural() != base.structural()
                        {
                            return Err(WireError::ControlFlow);
                        }
                    }
                    match op {
                        Op::PatternAcquire(_) => {
                            pattern_bases.insert(index, layout);
                        }
                        Op::PatternObject => {
                            layout.kinds =
                                self.kinds.push(layout.kinds, (input - 1, CheckedSource));
                        }
                        Op::PatternKey => {
                            layout.kinds = self.kinds.push(layout.kinds, (input - 1, PropertyKey));
                        }
                        Op::PatternGet(_, true) | Op::PatternGetWithReference(_, true, _) => {
                            layout.kinds = self
                                .kinds
                                .push(layout.kinds, (layout.operands, PropertyKey));
                        }
                        Op::PatternResolve(BindingMode::Assign, _) => {
                            if self.references.depth(layout.references) >= super::MAX_NESTING {
                                return Err(WireError::Bounds);
                            }
                            layout.references = self.references.push(
                                layout.references,
                                BindingReference {
                                    compound: false,
                                    resolve: index,
                                    byte_offset: 0,
                                    explicit_scope: None,
                                },
                            );
                        }
                        _ => {}
                    }
                }
                match op {
                    Op::GetNameReference(_) => {
                        self.push_compound_reference(&mut layout, index, 0)?
                    }
                    Op::SetNameReference(get) => {
                        self.pop_binding_reference(&mut layout, Some(*get as usize))?;
                    }
                    _ => {}
                }
                if abrupt {
                    continue;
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
                        && !matches!(
                            op,
                            Op::SuperGet(2)
                                | Op::PatternGetWithReference(..)
                                | Op::PatternObjectRestWithReference(..)
                        )
                });
                if (!check_reference && index == end)
                    || (check_reference && finished_reference && reference_join.is_none())
                {
                    continue;
                }
                if let Op::LogicalMemberBranch { target, .. } = op {
                    let target = *target as usize;
                    if check_reference && self.expressions.pop(layout.expressions).is_some_and(|(_, slot)| {
                        matches!(slot.role, Role::Super { prep, .. } if prep == end)
                    }) {
                        reference_join = Some(target);
                    }
                    if !check_reference && target > end {
                        return Err(WireError::ControlFlow);
                    }
                    let short = self.logical_short_layout(index, layout)?;
                    self.join_dead_edge(&mut layouts, &mut work, target, short)?;
                }
                if falls_through(op) || matches!(op, Op::SuperFinish(2)) {
                    self.join_dead_edge(&mut layouts, &mut work, index + 1, layout)?;
                } else if !matches!(op, Op::Jump(_)) {
                    return Err(WireError::ControlFlow);
                }
                if let Op::Jump(target)
                | Op::JumpIfFalse(target)
                | Op::JumpIfTrue(target)
                | Op::JumpIfNotNullish(target) = op
                {
                    let target = *target as usize;
                    if (target <= index && !logical_arm) || !check_reference && target > end {
                        return Err(WireError::ControlFlow);
                    }
                    self.join_dead_edge(&mut layouts, &mut work, target, layout)?;
                }
            }
            if !saw_end {
                return Err(WireError::ControlFlow);
            }
        }
        if self
            .structure
            .logical_members
            .members()
            .any(|site| self.states[site.branch].is_none() && !checked[site.branch])
        {
            return Err(WireError::ControlFlow);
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
        layouts: &mut BTreeMap<usize, Layout>,
        work: &mut BTreeSet<usize>,
        pc: usize,
        layout: Layout,
    ) -> Result<(), WireError> {
        match layouts.entry(pc) {
            Entry::Vacant(entry) => {
                entry.insert(layout);
                work.insert(pc);
            }
            Entry::Occupied(mut entry) => {
                let prior = entry.get_mut();
                if prior.structural() != layout.structural() {
                    return Err(WireError::ControlFlow);
                }
                let strings = Self::join_strings(
                    &mut self.strings,
                    self.budget,
                    prior.strings,
                    layout.strings,
                )?;
                if prior.strings != strings {
                    prior.strings = strings;
                    work.insert(pc);
                }
            }
        }
        Ok(())
    }
}
