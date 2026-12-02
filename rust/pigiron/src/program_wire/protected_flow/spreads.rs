//! Validate private spread-builder intervals before following executable edges.

use crate::compiler::{Op, SpreadKind};

use super::{Structure, WireError, MAX_NESTING};

impl Structure<'_> {
    pub(super) fn check_spreads(
        &mut self,
        ops: &[Op],
        has_spread: bool,
        phase_depths: &[usize],
    ) -> Result<(), WireError> {
        use Op::*;
        let mut stack = Vec::new();
        for (pc, op) in ops.iter().enumerate() {
            let inner = stack.last().copied();
            self.spreads[pc] = inner.map(|(begin, _, _, _)| begin);
            if !has_spread
                && matches!(
                    op,
                    SpreadBegin(..) | SpreadAppend | SpreadIterate | SpreadHoles(_) | SpreadEnd
                )
            {
                return Err(WireError::Incompatible);
            }
            match *op {
                SpreadBegin(kind, end) => {
                    let end = end as usize;
                    if end <= pc
                        || ops.get(end) != Some(&SpreadEnd)
                        || inner.is_some_and(|(_, parent_end, _, _)| end >= parent_end)
                        || self.paths[pc] != self.paths[end]
                        || self.loops.paths[pc] != self.loops.paths[end]
                        || self.patterns[pc] != self.patterns[end]
                        || (pc < self.body) != (end < self.body)
                    {
                        return Err(WireError::ControlFlow);
                    }
                    stack.push((pc, end, kind, false));
                }
                SpreadEnd => match stack.pop() {
                    Some((_, end, _, true)) if end == pc => {}
                    _ => return Err(WireError::ControlFlow),
                },
                SpreadIterate => {
                    stack.last_mut().ok_or(WireError::ControlFlow)?.3 = true;
                }
                SpreadAppend if inner.is_none() => return Err(WireError::ControlFlow),
                SpreadHoles(count)
                    if count == 0
                        || !inner.is_some_and(|(_, _, kind, _)| kind == SpreadKind::Array) =>
                {
                    return Err(WireError::ControlFlow);
                }
                ReturnFunction | ReturnScript if inner.is_some() => {
                    return Err(WireError::ControlFlow);
                }
                _ => {}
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
