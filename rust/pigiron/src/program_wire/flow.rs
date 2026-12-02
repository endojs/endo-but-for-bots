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
    if !is_async && ops.iter().any(|op| matches!(op, Op::Await)) {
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
        let (take, give) = match &ops[pc] {
            MakeFunction(i) => {
                if *i == 0 || *i as usize > functions {
                    return Err(WireError::Format);
                }
                (0, 1)
            }
            Undefined | Null | Bool(_) | Number(_) | String(_) | This | Object | Array(_)
            | Load(_) | ResolveTypeof(_) => (0, 1),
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
                (0, 0)
            }
            LeaveScope => {
                let entry = s
                    .scope
                    .filter(|id| *id != 0)
                    .ok_or(WireError::ControlFlow)?;
                s.scope = states[entry].ok_or(WireError::ControlFlow)?.scope;
                s.scope_depth -= 1;
                (0, 0)
            }
            Initialize(_) | Store(_) | Unary(_) | Key => (1, 1),
            Get | Delete | Define(_) | Binary(_) => (2, 1),
            Set => (3, 1),
            Dup => (1, 2),
            Dup2 => (2, 4),
            Pop | SetCompletion | DeclareGlobalFunction(_) => (1, 0),
            Call(n) | Construct(n) => {
                let receiver = if matches!(ops[pc], Call(_)) { 2 } else { 1 };
                (n.checked_add(receiver).ok_or(WireError::Bounds)?, 1)
            }
            Jump(_) | ResetCompletion => (0, 0),
            JumpIfFalse(_) | JumpIfTrue(_) => (1, 0),
            PushCompletion => {
                s.completions += 1;
                if s.completions > 1024 {
                    return Err(WireError::Bounds);
                }
                (0, 0)
            }
            MergeCompletion => {
                s.completions = s.completions.checked_sub(1).ok_or(WireError::ControlFlow)?;
                (0, 0)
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
                        byte_offset: offsets[pc],
                        operand_count: operand_count as usize,
                        saved_completion_count: s.completions as usize,
                        scope: s.scope,
                    });
                }
                (1, 1)
            }
            Throw => {
                if s.stack == 0 {
                    return Err(WireError::ControlFlow);
                }
                continue;
            }
        };
        s.stack = s.stack.checked_sub(take).ok_or(WireError::ControlFlow)? + give;
        max = max.max(s.stack);
        if max > 1024 {
            return Err(WireError::Bounds);
        }
        if let Jump(target) | JumpIfFalse(target) | JumpIfTrue(target) = ops[pc] {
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
