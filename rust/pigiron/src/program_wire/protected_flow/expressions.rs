//! Verify typed computed-name, member reference and yielded-head operands.

use crate::compiler::{ClassName, ExpressionOperandKind, LoopKind, Op, PatternAssignmentReference};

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
    RawPatternMember {
        extract: usize,
        public: bool,
    },
    Super {
        prep: usize,
        pattern_extract: Option<usize>,
        canonical: bool,
        head: bool,
        derived: bool,
    },
    PrivateLogicalReceiver,
    SuperCall {
        begin: usize,
    },
    SuperReceiver {
        begin: usize,
    },
    Head {
        begin: usize,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct ExpressionSlot {
    pub(super) position: usize,
    pub(super) role: Role,
    extended_references: usize,
    reference_regions: usize,
    nearest_logical: Option<usize>,
    pub(super) logical: Option<usize>,
}

impl ExpressionSlot {
    pub(super) fn floor(self) -> usize {
        self.position
            + match self.role {
                Role::Super { derived: true, .. } => 3,
                Role::Member { .. }
                | Role::RawPatternMember { public: true, .. }
                | Role::Super { .. } => 2,
                _ => 1,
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
                SuperReference(_)
                    | SuperGet(_)
                    | SuperFinish(_)
                    | SuperHeadBegin
                    | SuperReceiverBegin { .. }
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
                            | ForAwaitRepeat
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

    pub(super) fn push_expression(&mut self, layout: &mut Layout, position: usize, role: Role) {
        self.push_expression_role(layout, position, role, None);
    }

    fn push_expression_role(
        &mut self,
        layout: &mut Layout,
        position: usize,
        role: Role,
        logical: Option<usize>,
    ) {
        let parent = self
            .expressions
            .pop(layout.expressions)
            .map(|(_, slot)| slot);
        let extended_references = parent.map_or(0, |slot| slot.extended_references)
            + usize::from(matches!(role, Role::Super { derived: true, .. }));
        let reference_regions = parent.map_or(0, |slot| slot.reference_regions)
            + usize::from(matches!(
                role,
                Role::Member { .. }
                    | Role::RawPatternMember { .. }
                    | Role::Super { .. }
                    | Role::PrivateLogicalReceiver
                    | Role::Head { .. }
            ));
        let nearest_logical = logical.or_else(|| parent.and_then(|slot| slot.nearest_logical));
        layout.expressions = self.expressions.push(
            layout.expressions,
            ExpressionSlot {
                position,
                role,
                extended_references,
                reference_regions,
                nearest_logical,
                logical,
            },
        );
    }

    pub(super) fn check_logical_layout(
        &self,
        pc: usize,
        layout: Layout,
        ambient: Option<usize>,
    ) -> Result<(), WireError> {
        let expected = self
            .structure
            .logical_members
            .at(pc)
            .map(|site| site.branch)
            .or_else(|| self.structure.logical_members.path(pc));
        let top = self
            .expressions
            .pop(layout.expressions)
            .map(|(_, slot)| slot);
        if top.and_then(|slot| slot.nearest_logical)
            != expected.filter(|site| Some(*site) != ambient)
        {
            return Err(WireError::ControlFlow);
        }
        if let Some(slot) = top.filter(|slot| slot.nearest_logical.is_some()) {
            if self.structure.region_counts[pc]
                .checked_add(slot.reference_regions)
                .is_none_or(|depth| depth > super::MAX_NESTING)
            {
                return Err(WireError::Bounds);
            }
        }
        Ok(())
    }

    pub(super) fn extended_reference_depth(&self, path: usize) -> usize {
        self.expressions
            .pop(path)
            .map_or(0, |(_, slot)| slot.extended_references)
    }

    pub(super) fn check_extended_reference_depth(
        &self,
        pc: usize,
        path: usize,
    ) -> Result<(), WireError> {
        let depth = self.extended_reference_depth(path);
        if depth != 0
            && self
                .structure
                .region_counts
                .get(pc)
                .ok_or(WireError::ControlFlow)?
                + depth
                > super::MAX_NESTING
        {
            return Err(WireError::Bounds);
        }
        Ok(())
    }

    /// Prepare post-consume shape for exceptional edges. Reinstatement of a
    /// canonical pair or new key takes place only on the normal successor.
    pub(super) fn consume_expression(
        &self,
        pc: usize,
        op: &Op,
        layout: &mut Layout,
        take: usize,
        ordinary_floor: usize,
        derived: bool,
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
        let setter = self.structure.logical_members.setter(pc);
        if let Some(site) = setter {
            let (_, slot) = top.ok_or(WireError::ControlFlow)?;
            if slot.logical != Some(site.branch) {
                return Err(WireError::ControlFlow);
            }
        }
        let expected_extract = self.structure.pattern_extracts.get(&pc).copied();
        if let Some(extract) = expected_extract {
            let (_, slot) = top.ok_or(WireError::ControlFlow)?;
            if !matches!(slot.role,
                Role::RawPatternMember { extract: owner, .. }
                | Role::Super { pattern_extract: Some(owner), .. } if owner == extract)
            {
                return Err(WireError::ControlFlow);
            }
        }
        match op {
            PatternGetWithReference(keys, _, reference)
            | PatternObjectRestWithReference(keys, reference) => {
                let width = reference.width(derived);
                let source = layout
                    .operands
                    .checked_sub(
                        width
                            + *keys as usize
                            + 1
                            + usize::from(matches!(op, PatternGetWithReference(..))),
                    )
                    .ok_or(WireError::ControlFlow)?;
                if *reference == crate::compiler::PatternAssignmentReference::Super {
                    let (parent, pair) = top.ok_or(WireError::ControlFlow)?;
                    if !matches!(pair.role, Role::Super {
                        canonical: false,
                        head: false,
                        pattern_extract: None,
                        derived: actual,
                        ..
                    } if actual == derived)
                        || pair.logical.is_some()
                        || pair.floor() != layout.operands
                        || source < private_floor.max(self.expression_floor(parent))
                    {
                        return Err(WireError::ControlFlow);
                    }
                    layout.expressions = parent;
                    Ok(Some(pair))
                } else if source >= ordinary_floor {
                    Ok(None)
                } else {
                    Err(WireError::ControlFlow)
                }
            }
            Set | PrivateSet { mode: 0, .. } if expected_extract.is_some() => {
                let (parent, slot) = top.ok_or(WireError::ControlFlow)?;
                if !matches!(slot.role, Role::RawPatternMember { public, .. }
                    if public == matches!(op, Set))
                    || slot.position < private_floor
                    || layout.operands != slot.floor() + 1
                {
                    return Err(WireError::ControlFlow);
                }
                layout.expressions = parent;
                Ok(None)
            }
            PrivateSet { .. } if setter.is_some() => {
                let (parent, slot) = top.ok_or(WireError::ControlFlow)?;
                if slot.role != Role::PrivateLogicalReceiver
                    || slot.position < private_floor
                    || layout.operands != slot.floor() + 1
                {
                    return Err(WireError::ControlFlow);
                }
                layout.expressions = parent;
                Ok(None)
            }
            ObjectLiteralDefineComputed
            | ObjectLiteralMethod(_)
            | ObjectLiteralMakeNamed(_)
            | ClassBegin {
                name: ClassName::Computed,
                ..
            }
            | DerivedClassBegin {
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
                if !matches!(
                    op,
                    ObjectLiteralMakeNamed(_) | ClassBegin { .. } | DerivedClassBegin { .. }
                ) {
                    layout.expressions = parent;
                }
                Ok(None)
            }
            SuperReference(mode) if derived => {
                let (parent, receiver) = top.ok_or(WireError::ControlFlow)?;
                if !matches!(receiver.role, Role::SuperReceiver { begin }
                    if self.structure.super_consumers.get(&pc) == Some(&begin))
                    || receiver.position < private_floor
                    || layout.operands != receiver.floor() + 1
                {
                    return Err(WireError::ControlFlow);
                }
                if *mode == 1 {
                    let (_, head) = self.expressions.pop(parent).ok_or(WireError::ControlFlow)?;
                    if !matches!(head.role, Role::Head { begin } if Some(begin) == layout.super_head)
                        || receiver.position != head.floor()
                    {
                        return Err(WireError::ControlFlow);
                    }
                }
                layout.expressions = parent;
                Ok(None)
            }
            SuperCall(_) | SpreadEnd if self.structure.super_consumers.contains_key(&pc) => {
                let (parent, snapshot) = top.ok_or(WireError::ControlFlow)?;
                let spread = matches!(op, SpreadEnd);
                let minimum = if spread {
                    let (parent, slot) = self
                        .private
                        .pop(layout.private)
                        .ok_or(WireError::ControlFlow)?;
                    if slot.role != PrivateRole::Spread || slot.floor != snapshot.floor() {
                        return Err(WireError::ControlFlow);
                    }
                    self.private_floor(parent)
                } else {
                    private_floor
                };
                if !matches!(snapshot.role, Role::SuperCall { begin }
                    if self.structure.super_consumers.get(&pc) == Some(&begin))
                    || snapshot.position < minimum
                    || layout.operands != snapshot.position + take
                {
                    return Err(WireError::ControlFlow);
                }
                layout.expressions = parent;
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
                    || pair.logical != setter.map(|site| site.branch)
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
                    canonical,
                    head,
                    derived,
                    pattern_extract,
                    ..
                } = pair.role
                else {
                    return Err(WireError::ControlFlow);
                };
                let get = matches!(op, SuperGet(_));
                let required = match (get, *mode) {
                    (true, 2) | (false, 2 | 3) => Some(false),
                    (false, 1 | 4..=8) => Some(true),
                    _ => None,
                };
                let yielded = !get && *mode == 3;
                let above = take - 2 - usize::from(derived) - usize::from(yielded);
                if pair.logical != setter.map(|site| site.branch)
                    || pattern_extract != expected_extract
                    || (setter.is_some() && !canonical)
                    || head != yielded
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
        derived: bool,
    ) -> Result<(), WireError> {
        use Op::*;
        let site = self.structure.logical_members.producer(pc);
        if let Some(site) = site {
            // The protected reference and its old Value must both fit before
            // interning the producer's role.
            let give = match site.kind {
                0 => 3,
                1 => 3 + usize::from(derived),
                _ => 1,
            };
            if layout
                .operands
                .checked_add(give)
                .is_none_or(|count| count > super::MAX_SLOTS)
            {
                return Err(WireError::Bounds);
            }
        }
        let logical = site.map(|site| site.branch);
        match op {
            PrivateGet(_) if logical.is_some() => {
                let position = layout
                    .operands
                    .checked_sub(1)
                    .ok_or(WireError::ControlFlow)?;
                self.push_expression_role(layout, position, Role::PrivateLogicalReceiver, logical);
            }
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
                self.push_expression_role(
                    layout,
                    layout.operands,
                    Role::Member { prep: pc },
                    logical,
                );
            }
            SuperCallBegin { .. } => {
                self.push_expression(layout, layout.operands, Role::SuperCall { begin: pc });
            }
            SuperReceiverBegin { .. } => {
                self.push_expression(layout, layout.operands, Role::SuperReceiver { begin: pc });
            }
            SuperReference(mode) => {
                self.push_expression(
                    layout,
                    layout.operands,
                    Role::Super {
                        prep: pc,
                        pattern_extract: None,
                        head: *mode == 1,
                        canonical: false,
                        derived,
                    },
                );
            }
            SuperGet(2) => {
                let pair = old_pair.ok_or(WireError::ControlFlow)?;
                let Role::Super { prep, .. } = pair.role else {
                    return Err(WireError::ControlFlow);
                };
                self.push_expression_role(
                    layout,
                    pair.position,
                    Role::Super {
                        prep,
                        pattern_extract: None,
                        head: false,
                        canonical: true,
                        derived,
                    },
                    logical,
                );
            }
            PatternGetWithReference(_, _, reference)
            | PatternObjectRestWithReference(_, reference) => {
                let retained = usize::from(matches!(op, PatternGetWithReference(_, true, _)));
                let role = if let Some(pair) = old_pair {
                    let Role::Super { prep, .. } = pair.role else {
                        return Err(WireError::ControlFlow);
                    };
                    Role::Super {
                        prep,
                        pattern_extract: self.structure.pattern_writes.contains(&pc).then_some(pc),
                        head: false,
                        canonical: false,
                        derived,
                    }
                } else if self.structure.pattern_writes.contains(&pc) {
                    Role::RawPatternMember {
                        extract: pc,
                        public: *reference == PatternAssignmentReference::Public,
                    }
                } else {
                    return Ok(());
                };
                self.push_expression(layout, layout.operands + retained, role);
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
                // Both values in a raw member reference have ordinary Value
                // encoding. In particular its key has not been coerced.
                Role::RawPatternMember { .. } => {}
                Role::PrivateLogicalReceiver => result.push((position, PrivateLogicalReceiver)),
                Role::SuperCall { .. } => result.push((position, SuperClassSnapshot)),
                Role::SuperReceiver { .. } => result.push((position, DerivedSuperReceiver)),
                Role::Super {
                    canonical, derived, ..
                } => {
                    let position = if derived {
                        result.push((position, DerivedSuperReceiver));
                        position + 1
                    } else {
                        position
                    };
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
