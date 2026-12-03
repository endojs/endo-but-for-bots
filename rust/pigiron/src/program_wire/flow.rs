use super::{WireError, MAX_OPS};
use crate::compiler::{Op, Suspension, SuspensionMap};

#[derive(Clone, Copy, PartialEq)]
struct Frame {
    stack: u32,
    scope: Option<usize>,
    scope_depth: usize,
    completions: u32,
}

pub(super) fn verify(
    ops: &[Op],
    function_index: usize,
    functions: usize,
    is_async: bool,
    offsets: Option<&[u32]>,
) -> Result<(u16, SuspensionMap), WireError> {
    if ops.len() > MAX_OPS {
        return Err(WireError::Bounds);
    }
    if !matches!(ops.first(), Some(Op::EnterScope(_))) {
        return Err(WireError::ControlFlow);
    }
    if ops.iter().any(|op| match op {
        Op::Await => !is_async,
        Op::GeneratorStart
        | Op::Yield
        | Op::YieldDelegate
        | Op::AsyncGeneratorStart
        | Op::AsyncGeneratorYield
        | Op::AsyncGeneratorDelegate
        | Op::AsyncGeneratorReturn => true,
        _ => false,
    }) {
        return Err(WireError::ControlFlow);
    }
    let mut suspensions = SuspensionMap::default();
    let mut states = vec![None; ops.len()];
    let mut todo = vec![(
        0,
        Frame {
            stack: 0,
            scope: None,
            scope_depth: 0,
            completions: 0,
        },
    )];
    let mut max = 0;
    while let Some((pc, mut s)) = todo.pop() {
        let slot = states.get_mut(pc).ok_or(WireError::ControlFlow)?;
        if let Some(existing) = slot {
            if *existing != s {
                return Err(WireError::ControlFlow);
            }
            continue;
        }
        *slot = Some(s);
        use Op::*;
        let op = &ops[pc];
        match op {
            MakeFunction(i) => {
                if *i == 0 || *i as usize > functions {
                    return Err(WireError::Format);
                }
            }
            EnterScope(names) => {
                if names.len() > 1024 {
                    return Err(WireError::Bounds);
                }
                s.scope_depth += 1;
                if is_async && s.scope_depth > 256 {
                    return Err(WireError::Bounds);
                }
                if is_async && offsets.is_some() {
                    suspensions.scope_parents.insert(pc, s.scope);
                }
                s.scope = Some(pc);
            }
            LeaveScope => {
                let entry = s
                    .scope
                    .filter(|id| *id != 0)
                    .ok_or(WireError::ControlFlow)?;
                s.scope = states[entry].ok_or(WireError::ControlFlow)?.scope;
                s.scope_depth -= 1;
            }
            PushCompletion => {
                s.completions += 1;
                if s.completions > 1024 {
                    return Err(WireError::Bounds);
                }
            }
            MergeCompletion => {
                s.completions = s.completions.checked_sub(1).ok_or(WireError::ControlFlow)?;
            }
            ReturnScript => {
                if function_index != 0 || s.stack != 0 || s.scope != Some(0) || s.completions != 0 {
                    return Err(WireError::ControlFlow);
                }
                continue;
            }
            ReturnFunction => {
                if function_index == 0 || s.stack != 1 {
                    return Err(WireError::ControlFlow);
                }
                continue;
            }
            Await => {
                let operand_count = s.stack.checked_sub(1).ok_or(WireError::ControlFlow)?;
                if let Some(offsets) = offsets {
                    suspensions.sites.push(Suspension {
                        op_index: pc,
                        requires_empty_completion: false,
                        byte_offset: offsets[pc],
                        operand_count: operand_count as usize,
                        saved_completion_count: s.completions as usize,
                        scope: s.scope,
                    });
                }
            }
            Throw => {
                if s.stack == 0 {
                    return Err(WireError::ControlFlow);
                }
                continue;
            }
            EnterTry(_)
            | CatchEntry(_)
            | FinallyEntry(_)
            | EndPhase(_)
            | Break(_)
            | Continue(_)
            | ReceiveTransfer(_, _)
            | Nop
            | SpreadBegin(..)
            | SpreadAppend
            | SpreadIterate
            | SpreadHoles(_)
            | SpreadEnd
            | ObjectLiteralBegin(_)
            | ObjectLiteralDefine(_)
            | ObjectLiteralSpread
            | ObjectLiteralSetPrototype
            | ObjectLiteralEnd
            | ObjectLiteralKey
            | ObjectLiteralDefineComputed
            | ClassField { .. }
            | ClassPrivateField { .. }
            | ClassPrivateMethod { .. }
            | PrivateGet(_)
            | PrivateSet { .. }
            | PrivateIn(_)
            | PrivateUpdate { .. }
            | ClassStaticBlock(_)
            | ClassFieldMakeNamed(_)
            | ObjectLiteralMakeNamed(_)
            | ObjectLiteralMethod(_)
            | SuperReference(_)
            | SuperGet(_)
            | SuperFinish(_)
            | LogicalMemberBranch { .. }
            | GetMemberReference
            | SetMemberReference
            | TemplateToString
            | TemplateConcat(_)
            | TemplateObject(_)
            | SuperHeadBegin => return Err(WireError::Incompatible),
            _ => (),
        }
        let (take, give) = operand_effect(op)?;
        let (take, give) = (take as u32, give as u32);
        s.stack = s.stack.checked_sub(take).ok_or(WireError::ControlFlow)? + give;
        max = max.max(s.stack);
        if max > 1024 {
            return Err(WireError::Bounds);
        }
        if let Jump(target) | JumpIfFalse(target) | JumpIfTrue(target) | JumpIfNotNullish(target) =
            ops[pc]
        {
            if target == 0 {
                return Err(WireError::ControlFlow);
            }
            todo.push((target as usize, s));
        }
        if !matches!(ops[pc], Jump(_)) {
            todo.push((pc + 1, s));
        }
    }
    if states.iter().any(Option::is_none) {
        return Err(WireError::ControlFlow);
    }
    suspensions.sites.sort_unstable_by_key(|site| site.op_index);
    Ok((max as u16, suspensions))
}

pub(super) fn operand_effect(op: &Op) -> Result<(usize, usize), WireError> {
    use Op::*;
    Ok(match op {
        Undefined | Null | Bool(_) | Number(_) | BigInt(_) | String(_) | RegExpLiteral(_)
        | This | LoadNewTarget | Object | Array(_) | Load(_) | TemplateObject(_)
        | ForOfHeadName(_) | GetNameReference(_) | ResolveTypeof(_) | MakeFunction(_)
        | UpdateName(..) => (0, 1),
        Initialize(_)
        | Store(_)
        | SetNameReference(_)
        | Unary(_)
        | Key
        | Await
        | Yield
        | YieldDelegate
        | AsyncGeneratorYield
        | AsyncGeneratorDelegate
        | JumpIfNotNullish(_)
        | TemplateToString => (1, 1),
        LogicalMemberBranch { .. } => (1, 0),
        TemplateConcat(n) => (super::instructions::template_concat_parts(*n)?, 1),
        Get | Delete | Define(_) | Binary(_) | UpdateMember(_) => (2, 1),
        Set => (3, 1),
        ForOfSetMember => (3, 0),
        Dup => (1, 2),
        Dup2 => (2, 4),
        Pop
        | SetCompletion
        | DeclareGlobalFunction(_)
        | JumpIfFalse(_)
        | JumpIfTrue(_)
        | ReturnFunction
        | AsyncGeneratorReturn
        | Throw
        | ForInAcquire(_)
        | ForOfAcquire(_)
        | ForAwaitAcquire(_)
        | PatternAcquire(_)
        | PatternBind => (1, 0),
        Call(n) | Construct(n) => {
            let receiver = if matches!(op, Call(_)) { 2 } else { 1 };
            (
                n.checked_add(receiver).ok_or(WireError::Bounds)? as usize,
                1,
            )
        }
        PatternObject | PatternKey => (1, 1),
        PatternNext(elision) => (0, usize::from(!*elision)),
        PatternArrayRest | FormalValue | FormalRest => (0, 1),
        PatternGet(_, retain) => (1, 1 + usize::from(*retain)),
        PatternObjectRest(keys) => (keys.checked_add(1).ok_or(WireError::Bounds)? as usize, 1),
        PatternGetWithReference(_, retain, reference) => {
            let width = reference.width(false);
            (width + 1, width + 1 + usize::from(*retain))
        }
        PatternObjectRestWithReference(keys, reference) => {
            let width = reference.width(false);
            (*keys as usize + width + 1, width + 1)
        }
        SpreadBegin(kind, _) => (
            match kind {
                crate::compiler::SpreadKind::Call => 2,
                crate::compiler::SpreadKind::Construct => 1,
                crate::compiler::SpreadKind::Array | crate::compiler::SpreadKind::SuperCall => 0,
            },
            0,
        ),
        SpreadAppend | SpreadIterate => (1, 0),
        SpreadHoles(_) => (0, 0),
        SpreadEnd | ObjectLiteralBegin(_) | ClassEnd => (0, 1),
        ClassBegin { .. } | DerivedClassBegin { .. } => (0, 0),
        DerivedClassHeritage => (1, 0),
        SuperCallBegin { .. } | SuperReceiverBegin { .. } => (0, 1),
        SuperCall(n) => (n.checked_add(1).ok_or(WireError::Bounds)? as usize, 1),
        ClassKey => (1, 1),
        ClassMethod { key, .. } | ClassField { key, .. } => (usize::from(key.is_none()), 0),
        ObjectLiteralDefine(_) | ObjectLiteralSpread | ObjectLiteralSetPrototype => (1, 0),
        ObjectLiteralEnd | SuperHeadBegin => (0, 0),
        ObjectLiteralKey => (1, 1),
        ObjectLiteralDefineComputed => (2, 0),
        ObjectLiteralMakeNamed(_) | ClassFieldMakeNamed(_) => (0, 1),
        ClassStaticBlock(_) | ClassPrivateField { .. } | ClassPrivateMethod { .. } => (0, 0),
        PrivateGet(_) | PrivateIn(_) | PrivateUpdate { mode: 0..=3, .. } => (1, 1),
        PrivateSet { mode: 0, .. } => (2, 1),
        PrivateSet { mode: 1, .. } => (2, 0),
        PrivateSet { .. } | PrivateUpdate { .. } => return Err(WireError::Format),
        ObjectLiteralMethod(_) => (1, 0),
        GetMemberReference => (2, 3),
        SetMemberReference => (3, 1),
        SuperReference(0 | 1) => (1, 2),
        SuperGet(0) => (2, 1),
        SuperGet(1) => (2, 2),
        SuperGet(2) => (2, 3),
        SuperFinish(0 | 1 | 5..=8) => (3, 1),
        SuperFinish(2) => (2, 0),
        SuperFinish(3) => (3, 0),
        SuperFinish(4) => (4, 1),
        SuperReference(_) | SuperGet(_) | SuperFinish(_) => return Err(WireError::Format),
        PatternEnd | PatternResolve(..) | FinishFormals => (0, 0),
        EnterScope(_)
        | InstantiateBody(..)
        | LeaveScope
        | Jump(_)
        | PushCompletion
        | MergeCompletion
        | ResetCompletion
        | ReturnScript
        | EnterTry(_)
        | CatchEntry(_)
        | FinallyEntry(_)
        | EndPhase(_)
        | Break(_)
        | Continue(_)
        | ReceiveTransfer(_, _)
        | ForInStep
        | ForInRepeat
        | ForOfStep
        | ForOfRepeat
        | ForAwaitStep
        | ForAwaitRepeat
        | GeneratorStart
        | AsyncGeneratorStart
        | Nop => (0, 0),
    })
}
