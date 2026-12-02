//! Validate private spread-builder and object literal intervals before following edges.

use crate::compiler::{Op, SpreadKind};

use super::{FunctionContext, Structure, WireError, MAX_NESTING};

#[derive(Clone, Copy)]
enum Kind {
    Spread(SpreadKind),
    Literal,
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
        for (pc, op) in ops.iter().enumerate() {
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
