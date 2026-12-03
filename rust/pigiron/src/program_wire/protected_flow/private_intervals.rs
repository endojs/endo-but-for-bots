//! Validate private spread, object literal and class intervals before following edges.

use crate::compiler::{ClassName, Op, SpreadKind};

use super::{FunctionContext, Structure, WireError, MAX_NESTING};

#[derive(Clone, Copy)]
enum Kind {
    Spread(SpreadKind),
    Literal,
    Class { heritage: Option<usize> },
    SuperCall,
    SuperReceiver,
}

struct Interval {
    begin: usize,
    end: usize,
    kind: Kind,
    feature: bool,
    prototype_setter: bool,
    builder_path: Option<usize>,
    derived_path: bool,
}

pub(super) fn leaves_private_expression(op: &Op) -> bool {
    use Op::*;
    matches!(
        op,
        EnterTry(_)
            | CatchEntry(_)
            | FinallyEntry(_)
            | EndPhase(_)
            | ForInAcquire(_)
            | ForOfAcquire(_)
            | ForAwaitAcquire(_)
            | ForInStep
            | ForOfStep
            | ForAwaitStep
            | ForInRepeat
            | ForOfRepeat
            | ForAwaitRepeat
            | ReceiveTransfer(..)
            | EnterScope(_)
            | LeaveScope
            | InstantiateBody(..)
            | Initialize(_)
            | ForOfHeadName(_)
            | Break(_)
            | Continue(_)
            | ReturnFunction
            | ReturnScript
            | GeneratorStart
            | AsyncGeneratorStart
            | Throw
            | FormalValue
            | FormalRest
            | FinishFormals
            | PatternAcquire(_)
            | PatternEnd
            | PatternBind
            | PatternResolve(..)
            | PushCompletion
            | MergeCompletion
            | ResetCompletion
            | SetCompletion
    )
}

impl Structure<'_> {
    fn region_depth(&self, pc: usize, private: usize, phase_depths: &[usize]) -> usize {
        let mut depth = private + phase_depths[pc];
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
        depth
    }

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
        const PREFORMATION: usize = usize::MAX;
        for (pc, op) in ops.iter().enumerate() {
            if let Some(&(begin, progress)) = classes.last() {
                self.class_progress[pc] = progress;
                if context.public_class_elements
                    && matches!(
                        op,
                        Jump(target) | JumpIfFalse(target) | JumpIfTrue(target) | JumpIfNotNullish(target)
                            if *target as usize <= pc
                    )
                {
                    return Err(WireError::ControlFlow);
                }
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
                            | ForAwaitAcquire(_)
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
            let derived_path = stack.last().is_some_and(|interval| interval.derived_path);
            if context.has_derived_classes {
                self.derived_paths[pc] = derived_path;
                self.region_counts[pc] = self.region_depth(pc, stack.len(), phase_depths);
            }
            if derived_path
                && leaves_private_expression(op)
                && !(context.has_assignment_patterns
                    && super::bindings::is_assignment_pattern_flow(op))
            {
                return Err(WireError::ControlFlow);
            }
            let inner = stack.last_mut();
            self.private_paths[pc] = inner.as_ref().map(|region| region.begin);
            self.builder_paths[pc] = inner.as_ref().and_then(|region| region.builder_path);
            let opener = match *op {
                SpreadBegin(kind, end) => {
                    if kind == SpreadKind::SuperCall
                        && (!context.derived_receiver
                            || !inner.as_ref().is_some_and(|parent| {
                                matches!(parent.kind, Kind::SuperCall)
                                    && parent.begin + 1 == pc
                                    && parent.end == end as usize
                            }))
                    {
                        return Err(WireError::ControlFlow);
                    }
                    if kind == SpreadKind::SuperCall {
                        self.sequential_entries.insert(pc);
                    }
                    Some((context.has_spread, Kind::Spread(kind), end, SpreadEnd))
                }
                ObjectLiteralBegin(end) => Some((
                    context.has_object_rest_spread,
                    Kind::Literal,
                    end,
                    ObjectLiteralEnd,
                )),
                ClassBegin { end, ref name, .. } | DerivedClassBegin { end, ref name, .. } => {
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
                    let heritage = if let DerivedClassBegin { heritage, .. } = *op {
                        let heritage = heritage as usize;
                        if !(pc + 1 < heritage && heritage < end as usize)
                            || ops.get(heritage) != Some(&DerivedClassHeritage)
                        {
                            return Err(WireError::ControlFlow);
                        }
                        Some(heritage)
                    } else {
                        None
                    };
                    classes.push((pc, if heritage.is_some() { PREFORMATION } else { 0 }));
                    Some((
                        if heritage.is_some() {
                            context.has_derived_classes
                        } else {
                            context.has_base_classes
                        },
                        Kind::Class { heritage },
                        end,
                        ClassEnd,
                    ))
                }
                SuperCallBegin { end } => {
                    let expected = match ops.get(end as usize) {
                        Some(SuperCall(count)) => SuperCall(*count),
                        Some(SpreadEnd)
                            if ops.get(pc + 1)
                                == Some(&SpreadBegin(SpreadKind::SuperCall, end)) =>
                        {
                            SpreadEnd
                        }
                        _ => return Err(WireError::ControlFlow),
                    };
                    Some((context.derived_receiver, Kind::SuperCall, end, expected))
                }
                SuperReceiverBegin { end } => {
                    let Some(SuperReference(mode)) = ops.get(end as usize) else {
                        return Err(WireError::ControlFlow);
                    };
                    if *mode == 1
                        && !matches!(
                            pc.checked_sub(1).and_then(|i| ops.get(i)),
                            Some(SuperHeadBegin)
                        )
                    {
                        return Err(WireError::ControlFlow);
                    }
                    Some((
                        context.derived_receiver,
                        Kind::SuperReceiver,
                        end,
                        SuperReference(*mode),
                    ))
                }
                _ => None,
            };
            if let Some((admitted, kind, end, expected)) = opener {
                if !admitted {
                    return Err(WireError::Incompatible);
                }
                let end = end as usize;
                let shared_finish = matches!(kind, Kind::Spread(SpreadKind::SuperCall));
                if end <= pc
                    || ops.get(end) != Some(&expected)
                    || inner.is_some_and(|parent| {
                        end > parent.end || end == parent.end && !shared_finish
                    })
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
                    derived_path: derived_path
                        || matches!(
                            kind,
                            Kind::Class { heritage: Some(_) }
                                | Kind::SuperCall
                                | Kind::SuperReceiver
                        ),
                    builder_path: if matches!(kind, Kind::SuperCall | Kind::SuperReceiver) {
                        self.builder_paths[pc]
                    } else {
                        Some(pc)
                    },
                });
            } else {
                match *op {
                    ClassEnd
                    | ClassKey
                    | ClassMethod { .. }
                    | ClassField { .. }
                    | ClassPrivateMethod { .. }
                    | ClassPrivateField { .. }
                    | ClassStaticBlock(_) => {
                        let region = inner.ok_or(WireError::ControlFlow)?;
                        if !matches!(region.kind, Kind::Class { .. }) {
                            return Err(WireError::ControlFlow);
                        }
                        let (begin, progress) = classes.last_mut().ok_or(WireError::ControlFlow)?;
                        if *progress == PREFORMATION {
                            return Err(WireError::ControlFlow);
                        }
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
                                if !matches!(
                                    ops.get(pc + 1),
                                    Some(
                                        ClassMethod { key: None, .. }
                                            | ClassField { key: None, .. }
                                    )
                                ) {
                                    return Err(WireError::ControlFlow);
                                }
                            }
                            ClassMethod { is_static, key, .. }
                            | ClassField { is_static, key, .. } => {
                                if let Some(key) = key {
                                    let constructor =
                                        key.iter().copied().eq("constructor".encode_utf16());
                                    let prototype =
                                        key.iter().copied().eq("prototype".encode_utf16());
                                    if constructor
                                        && (!is_static || matches!(op, ClassField { .. }))
                                        || prototype && *is_static
                                    {
                                        return Err(WireError::Format);
                                    }
                                } else if pc == 0 || ops[pc - 1] != ClassKey {
                                    return Err(WireError::ControlFlow);
                                }
                                if matches!(op, ClassMethod { .. }) {
                                    self.class_method_owners.insert(pc, *begin);
                                }
                                self.sequential_entries.insert(pc);
                                *progress += 1;
                            }
                            ClassPrivateMethod { .. }
                            | ClassPrivateField { .. }
                            | ClassStaticBlock(_) => {
                                if matches!(op, ClassPrivateMethod { .. }) {
                                    self.class_method_owners.insert(pc, *begin);
                                }
                                self.sequential_entries.insert(pc);
                                *progress += 1;
                            }
                            _ => unreachable!(),
                        }
                    }
                    DerivedClassHeritage => {
                        let region = inner.ok_or(WireError::ControlFlow)?;
                        let (_, progress) = classes.last_mut().ok_or(WireError::ControlFlow)?;
                        if !matches!(region.kind, Kind::Class { heritage: Some(commit) } if commit == pc)
                            || *progress != PREFORMATION
                        {
                            return Err(WireError::ControlFlow);
                        }
                        *progress = 0;
                        self.sequential_entries.insert(pc);
                    }
                    SuperCall(_) | SuperReference(_) if context.derived_receiver => {
                        let region = stack.pop().ok_or(WireError::ControlFlow)?;
                        let matches = match op {
                            SuperCall(_) => matches!(region.kind, Kind::SuperCall),
                            _ => matches!(region.kind, Kind::SuperReceiver),
                        };
                        if !matches || region.end != pc {
                            return Err(WireError::ControlFlow);
                        }
                        self.super_consumers.insert(pc, region.begin);
                        self.sequential_entries.insert(pc);
                    }
                    SuperCall(_) => return Err(WireError::ControlFlow),
                    SpreadEnd | ObjectLiteralEnd => {
                        let region = stack.pop().ok_or(WireError::ControlFlow)?;
                        if region.end != pc || !region.feature {
                            return Err(WireError::ControlFlow);
                        }
                        if matches!(region.kind, Kind::Spread(SpreadKind::SuperCall)) {
                            let call = stack.pop().ok_or(WireError::ControlFlow)?;
                            if !matches!(call.kind, Kind::SuperCall) || call.end != pc {
                                return Err(WireError::ControlFlow);
                            }
                            self.super_consumers.insert(pc, call.begin);
                            self.super_spread_finishes.insert(pc);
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
                let mut depth = self.region_depth(pc, stack.len(), phase_depths);
                depth += usize::from(matches!(
                    op,
                    ForInAcquire(_) | ForOfAcquire(_) | ForAwaitAcquire(_) | PatternAcquire(_)
                ));
                if depth > MAX_NESTING {
                    return Err(WireError::Bounds);
                }
            }
        }
        Ok(())
    }
}
