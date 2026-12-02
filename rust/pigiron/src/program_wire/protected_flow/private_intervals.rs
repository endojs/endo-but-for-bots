//! Validate private spread, object literal and class intervals before following edges.

use crate::compiler::{ClassName, Op, SpreadKind};

use super::{FunctionContext, Structure, WireError, MAX_NESTING};

#[derive(Clone, Copy)]
enum Kind {
    Spread(SpreadKind),
    Literal,
    Class,
}

struct Interval {
    begin: usize,
    end: usize,
    kind: Kind,
    feature: bool,
    prototype_setter: bool,
}

impl Structure<'_> {
    pub(super) fn check_private_intervals(
        &mut self,
        ops: &[Op],
        context: FunctionContext<'_>,
        phase_depths: &[usize],
    ) -> Result<(), WireError> {
        use Op::*;
        let mut stack: Vec<Interval> = Vec::new();
        // Track the nearest class and its next ordinal independently of
        // nested spreads and object literals, which share the interval stack.
        let mut classes = Vec::<(usize, usize)>::new();
        for (pc, op) in ops.iter().enumerate() {
            if let Some(&(begin, progress)) = classes.last() {
                self.class_progress[pc] = progress;
                if self.paths[pc] != self.paths[begin]
                    || self.loops.paths[pc] != self.loops.paths[begin]
                    || matches!(
                        op,
                        EnterScope(_)
                            | LeaveScope
                            | Initialize(_)
                            | InstantiateBody(..)
                            | ForOfHeadName(_)
                            | Break(_)
                            | Continue(_)
                            | ReceiveTransfer(..)
                            | ForOfAcquire(_)
                            | ForInAcquire(_)
                            | EndPhase(_)
                            | FinishFormals
                            | FormalValue
                            | FormalRest
                            | PushCompletion
                            | MergeCompletion
                            | ResetCompletion
                            | SetCompletion
                    )
                {
                    return Err(WireError::ControlFlow);
                }
            }
            let inner = stack.last_mut();
            self.private_paths[pc] = inner.as_ref().map(|region| region.begin);
            let opener = match *op {
                SpreadBegin(kind, end) => {
                    Some((context.has_spread, Kind::Spread(kind), end, SpreadEnd))
                }
                ObjectLiteralBegin(end) => Some((
                    context.has_object_rest_spread,
                    Kind::Literal,
                    end,
                    ObjectLiteralEnd,
                )),
                ClassBegin { end, ref name, .. } => {
                    if *name == ClassName::Computed {
                        let define = (end as usize).checked_add(1).ok_or(WireError::Bounds)?;
                        if !inner
                            .as_ref()
                            .is_some_and(|parent| matches!(parent.kind, Kind::Literal))
                            || ops.get(define) != Some(&ObjectLiteralDefineComputed)
                        {
                            return Err(WireError::ControlFlow);
                        }
                        self.sequential_entries.insert(define);
                    }
                    classes.push((pc, 0));
                    Some((context.has_base_classes, Kind::Class, end, ClassEnd))
                }
                _ => None,
            };
            if let Some((admitted, kind, end, expected)) = opener {
                if !admitted {
                    return Err(WireError::Incompatible);
                }
                let end = end as usize;
                if end <= pc
                    || ops.get(end) != Some(&expected)
                    || inner.is_some_and(|parent| end >= parent.end)
                    || self.paths[pc] != self.paths[end]
                    || self.loops.paths[pc] != self.loops.paths[end]
                    || self.patterns[pc] != self.patterns[end]
                    || (pc < self.body) != (end < self.body)
                {
                    return Err(WireError::ControlFlow);
                }
                stack.push(Interval {
                    begin: pc,
                    end,
                    kind,
                    feature: false,
                    prototype_setter: false,
                });
            } else {
                match *op {
                    ClassEnd | ClassKey | ClassMethod { .. } => {
                        let region = inner.ok_or(WireError::ControlFlow)?;
                        if !matches!(region.kind, Kind::Class) {
                            return Err(WireError::ControlFlow);
                        }
                        let (begin, progress) = classes.last_mut().ok_or(WireError::ControlFlow)?;
                        match op {
                            ClassEnd => {
                                if region.end != pc {
                                    return Err(WireError::ControlFlow);
                                }
                                self.sequential_entries.insert(pc);
                                stack.pop();
                                classes.pop();
                            }
                            ClassKey => {
                                if !matches!(ops.get(pc + 1), Some(ClassMethod { key: None, .. })) {
                                    return Err(WireError::ControlFlow);
                                }
                            }
                            ClassMethod { is_static, key, .. } => {
                                if let Some(key) = key {
                                    let reserved = if *is_static {
                                        "prototype"
                                    } else {
                                        "constructor"
                                    };
                                    if key.iter().copied().eq(reserved.encode_utf16()) {
                                        return Err(WireError::Format);
                                    }
                                } else if pc == 0 || ops[pc - 1] != ClassKey {
                                    return Err(WireError::ControlFlow);
                                }
                                self.class_method_owners.insert(pc, *begin);
                                self.sequential_entries.insert(pc);
                                *progress += 1;
                            }
                            _ => unreachable!(),
                        }
                    }
                    SpreadEnd | ObjectLiteralEnd => {
                        if !stack
                            .pop()
                            .is_some_and(|region| region.end == pc && region.feature)
                        {
                            return Err(WireError::ControlFlow);
                        }
                    }
                    SpreadAppend | SpreadIterate | SpreadHoles(_) => {
                        let region = inner.ok_or(WireError::ControlFlow)?;
                        let Kind::Spread(kind) = region.kind else {
                            return Err(WireError::ControlFlow);
                        };
                        if matches!(*op, SpreadHoles(count) if count == 0 || kind != SpreadKind::Array)
                        {
                            return Err(WireError::ControlFlow);
                        }
                        region.feature |= *op == SpreadIterate;
                    }
                    ObjectLiteralDefine(_)
                    | ObjectLiteralSpread
                    | ObjectLiteralSetPrototype
                    | ObjectLiteralKey
                    | ObjectLiteralDefineComputed
                    | ObjectLiteralMakeNamed(_)
                    | ObjectLiteralMethod(_) => {
                        let region = inner.ok_or(WireError::ControlFlow)?;
                        if !matches!(region.kind, Kind::Literal) {
                            return Err(WireError::ControlFlow);
                        }
                        if *op == ObjectLiteralSetPrototype {
                            if region.prototype_setter {
                                return Err(WireError::ControlFlow);
                            }
                            region.prototype_setter = true;
                        }
                        region.feature |= matches!(
                            op,
                            ObjectLiteralSpread
                                | ObjectLiteralSetPrototype
                                | ObjectLiteralDefineComputed
                                | ObjectLiteralMethod(_)
                        );
                    }
                    ReturnFunction | ReturnScript if inner.is_some() => {
                        return Err(WireError::ControlFlow);
                    }
                    _ => {}
                }
            }
            if !stack.is_empty() {
                let mut depth = stack.len() + phase_depths[pc];
                let mut loop_path = self.loops.paths[pc];
                while let Some(id) = loop_path {
                    depth += 1;
                    loop_path = self.loops.paths[id];
                }
                let mut pattern = self.patterns[pc];
                while let Some(id) = pattern {
                    depth += 1;
                    pattern = self.patterns[id];
                }
                depth += usize::from(matches!(
                    op,
                    ForInAcquire(_) | ForOfAcquire(_) | PatternAcquire(_)
                ));
                if depth > MAX_NESTING {
                    return Err(WireError::Bounds);
                }
            }
        }
        Ok(())
    }
}
