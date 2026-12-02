//! Verify typed computed-name, member reference and yielded-head operands.

use crate::compiler::{ClassName, ExpressionOperandKind, LoopKind, Op};

use super::{operand_effect, Flow, FunctionContext, Layout, PrivateRole, Structure, WireError};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Role {
    LiteralKey {
        owner: usize,
        prep: usize,
    },
    Member {
        prep: usize,
    },
    Super {
        prep: usize,
        canonical: bool,
        head: bool,
    },
    Head {
        begin: usize,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct ExpressionSlot {
    position: usize,
    pub(super) role: Role,
}

impl ExpressionSlot {
    pub(super) fn floor(self) -> usize {
        self.position
            + if matches!(self.role, Role::Member { .. } | Role::Super { .. }) {
                2
            } else {
                1
            }
    }
}

impl Structure<'_> {
    pub(super) fn check_expression_instructions(
        &mut self,
        ops: &[Op],
        context: FunctionContext<'_>,
    ) -> Result<(), WireError> {
        use Op::*;
        let mut head = None;
        let mut prepared = false;
        for (pc, op) in ops.iter().enumerate() {
            self.super_heads[pc] = head;
            let super_op = matches!(
                op,
                SuperReference(_) | SuperGet(_) | SuperFinish(_) | SuperHeadBegin
            );
            if super_op
                || matches!(
                    op,
                    ObjectLiteralKey
                        | ObjectLiteralDefineComputed
                        | ObjectLiteralMakeNamed(_)
                        | ObjectLiteralMethod(_)
                )
            {
                if !context.has_object_methods {
                    return Err(WireError::Incompatible);
                }
                if super_op && !context.has_home {
                    return Err(WireError::ControlFlow);
                }
                operand_effect(op)?;
            }
            if let Some(begin) = head {
                if self.loops.paths[pc] != self.loops.paths[begin]
                    || self.paths[pc] != self.paths[begin]
                    || self.loops.sinks[pc].is_some()
                    || matches!(
                        op,
                        Break(_)
                            | Continue(_)
                            | ReturnFunction
                            | ReturnScript
                            | ForOfRepeat
                            | ForInRepeat
                    )
                {
                    return Err(WireError::ControlFlow);
                }
            }
            match op {
                ObjectLiteralMakeNamed(_)
                    if ops.get(pc + 1) != Some(&ObjectLiteralDefineComputed)
                        || self.private_paths[pc + 1] != self.private_paths[pc] =>
                {
                    return Err(WireError::ControlFlow);
                }
                SuperHeadBegin => {
                    let loop_id = self.loops.paths[pc].ok_or(WireError::ControlFlow)?;
                    if head.is_some() || self.loops.definitions[&loop_id].step + 1 != pc {
                        return Err(WireError::ControlFlow);
                    }
                    head = Some(pc);
                    prepared = false;
                }
                SuperReference(1) => {
                    if head.is_none() || prepared {
                        return Err(WireError::ControlFlow);
                    }
                    prepared = true;
                }
                SuperFinish(3) => {
                    if head.take().is_none() || !prepared {
                        return Err(WireError::ControlFlow);
                    }
                }
                _ => {}
            }
        }
        if head.is_some() {
            return Err(WireError::ControlFlow);
        }
        Ok(())
    }
}

impl Flow<'_> {
    pub(super) fn expression_floor(&self, path: usize) -> usize {
        self.expressions
            .pop(path)
            .map_or(0, |(_, slot)| slot.floor())
    }

    pub(super) fn retains_expressions(&self, mut path: usize, base: Layout) -> bool {
        if base.operands < self.expression_floor(base.expressions) {
            return false;
        }
        while path != base.expressions {
            let Some((parent, slot)) = self.expressions.pop(path) else {
                return false;
            };
            if slot.position < base.operands {
                return false;
            }
            path = parent;
        }
        true
    }

    pub(super) fn expression_prefix(&self, mut path: usize, operands: usize) -> usize {
        while let Some((parent, slot)) = self.expressions.pop(path) {
            if slot.floor() <= operands {
                break;
            }
            path = parent;
        }
        path
    }

    fn push_expression(&mut self, layout: &mut Layout, position: usize, role: Role) {
        layout.expressions = self
            .expressions
            .push(layout.expressions, ExpressionSlot { position, role });
    }

    /// Prepare post-consume shape for exceptional edges. Reinstatement of a
    /// canonical pair or new key takes place only on the normal successor.
    pub(super) fn consume_expression(
        &self,
        op: &Op,
        layout: &mut Layout,
        take: usize,
        ordinary_floor: usize,
    ) -> Result<Option<ExpressionSlot>, WireError> {
        use Op::*;
        let private_floor = self.private_floor(layout.private);
        let top = self.expressions.pop(layout.expressions);
        let ordinary = |width: usize| {
            layout
                .operands
                .checked_sub(ordinary_floor)
                .is_some_and(|n| n >= width)
        };
        match op {
            ObjectLiteralDefineComputed
            | ObjectLiteralMethod(_)
            | ObjectLiteralMakeNamed(_)
            | ClassBegin {
                name: ClassName::Computed,
                ..
            } => {
                let owner = self
                    .private
                    .pop(layout.private)
                    .ok_or(WireError::ControlFlow)?
                    .1;
                let (parent, key) = top.ok_or(WireError::ControlFlow)?;
                if owner.role != PrivateRole::Literal
                    || !matches!(key.role, Role::LiteralKey { owner: begin, .. } if begin == owner.begin)
                    || key.position != owner.floor
                    || layout.operands
                        != key.floor() + usize::from(matches!(op, ObjectLiteralDefineComputed))
                {
                    return Err(WireError::ControlFlow);
                }
                if !matches!(op, ObjectLiteralMakeNamed(_) | ClassBegin { .. }) {
                    layout.expressions = parent;
                }
                Ok(None)
            }
            SuperReference(1) => {
                let (_, slot) = top.ok_or(WireError::ControlFlow)?;
                if !matches!(slot.role, Role::Head { begin } if Some(begin) == layout.super_head)
                    || slot.position < private_floor
                    || layout.operands != slot.floor() + 1
                {
                    return Err(WireError::ControlFlow);
                }
                Ok(None)
            }
            SetMemberReference => {
                let (parent, pair) = top.ok_or(WireError::ControlFlow)?;
                if !matches!(pair.role, Role::Member { .. })
                    || pair.position < private_floor
                    || layout.operands != pair.floor() + 1
                {
                    return Err(WireError::ControlFlow);
                }
                layout.expressions = parent;
                Ok(None)
            }
            SuperGet(mode) | SuperFinish(mode) => {
                let (parent, pair) = top.ok_or(WireError::ControlFlow)?;
                let Role::Super {
                    canonical, head, ..
                } = pair.role
                else {
                    return Err(WireError::ControlFlow);
                };
                let get = matches!(op, SuperGet(_));
                let required = match (get, *mode) {
                    (true, 2) | (false, 2 | 3) => Some(false),
                    (false, 1 | 4) => Some(true),
                    _ => None,
                };
                let yielded = !get && *mode == 3;
                let above = take - 2 - usize::from(yielded);
                if head != yielded
                    || required.is_some_and(|required| canonical != required)
                    || pair.position < private_floor
                    || layout.operands != pair.floor() + above
                {
                    return Err(WireError::ControlFlow);
                }
                layout.expressions = parent;
                if yielded {
                    let (parent, yield_slot) =
                        self.expressions.pop(parent).ok_or(WireError::ControlFlow)?;
                    if !matches!(yield_slot.role, Role::Head { begin } if Some(begin) == layout.super_head)
                        || yield_slot.floor() != pair.position
                        || yield_slot.position < private_floor
                    {
                        return Err(WireError::ControlFlow);
                    }
                    layout.expressions = parent;
                    layout.super_head = None;
                }
                Ok(Some(pair))
            }
            ObjectLiteralKey => {
                let owner = self
                    .private
                    .pop(layout.private)
                    .ok_or(WireError::ControlFlow)?
                    .1;
                if owner.role != PrivateRole::Literal
                    || ordinary_floor != owner.floor
                    || layout.operands != owner.floor + 1
                {
                    return Err(WireError::ControlFlow);
                }
                Ok(None)
            }
            _ if ordinary(match op {
                PatternGet(keys, _) => *keys as usize + 2,
                _ => take,
            }) =>
            {
                Ok(None)
            }
            _ => Err(WireError::ControlFlow),
        }
    }

    pub(super) fn produce_expression(
        &mut self,
        pc: usize,
        op: &Op,
        layout: &mut Layout,
        old_pair: Option<ExpressionSlot>,
    ) -> Result<(), WireError> {
        use Op::*;
        match op {
            ObjectLiteralKey => {
                let owner = self
                    .private
                    .pop(layout.private)
                    .ok_or(WireError::ControlFlow)?
                    .1
                    .begin;
                self.push_expression(
                    layout,
                    layout.operands,
                    Role::LiteralKey { owner, prep: pc },
                );
            }
            GetMemberReference => {
                self.push_expression(layout, layout.operands, Role::Member { prep: pc });
            }
            SuperReference(mode) => {
                self.push_expression(
                    layout,
                    layout.operands,
                    Role::Super {
                        prep: pc,
                        head: *mode == 1,
                        canonical: false,
                    },
                );
            }
            SuperGet(2) => {
                let pair = old_pair.ok_or(WireError::ControlFlow)?;
                let Role::Super { prep, .. } = pair.role else {
                    return Err(WireError::ControlFlow);
                };
                self.push_expression(
                    layout,
                    pair.position,
                    Role::Super {
                        prep,
                        head: false,
                        canonical: true,
                    },
                );
            }
            SuperHeadBegin | SuperFinish(3) => {
                let acquire = self.structure.loops.paths[pc].ok_or(WireError::ControlFlow)?;
                let mut expected = self.loop_base(acquire)?;
                expected.completions += 1;
                if matches!(op, SuperHeadBegin) {
                    if self
                        .expression_floor(layout.expressions)
                        .max(self.private_floor(layout.private))
                        >= layout.operands
                    {
                        return Err(WireError::ControlFlow);
                    }
                    expected.operands += 1;
                }
                if *layout != expected {
                    return Err(WireError::ControlFlow);
                }
                if matches!(op, SuperHeadBegin) {
                    layout.super_head = Some(pc);
                    self.push_expression(layout, layout.operands - 1, Role::Head { begin: pc });
                }
            }
            _ => {}
        }
        Ok(())
    }

    pub(super) fn expression_operands(&self, path: usize) -> Vec<(usize, ExpressionOperandKind)> {
        use ExpressionOperandKind::*;
        let mut result = Vec::new();
        for slot in self.expressions.materialize(path) {
            let position = slot.position;
            match slot.role {
                Role::LiteralKey { .. } => result.push((position, PropertyKey)),
                Role::Member { .. } => {
                    result.push((position, MemberReceiver));
                    result.push((position + 1, MemberKey));
                }
                Role::Super { canonical, .. } => {
                    result.push((
                        position,
                        if canonical {
                            CanonicalSuperBase
                        } else {
                            RawSuperBase
                        },
                    ));
                    result.push((
                        position + 1,
                        if canonical { PropertyKey } else { RawSuperKey },
                    ));
                }
                Role::Head { begin } => {
                    let acquire = self.structure.loops.paths[begin].unwrap();
                    let kind = self.structure.loops.definitions[&acquire].kind;
                    result.push((
                        position,
                        if kind == LoopKind::ForIn {
                            ForInYield
                        } else {
                            ForOfYield
                        },
                    ));
                }
            }
        }
        result
    }
}
