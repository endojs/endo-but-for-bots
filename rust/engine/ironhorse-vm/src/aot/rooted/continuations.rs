//! Structured async transfers for the combined strict Script profile.
use super::*;

#[derive(Clone, Copy)]
pub(super) struct Suspend {
    pub(super) owner: u16,
    pub(super) site: usize,
    resume: usize,
    locals: u16,
    pending: u8,
    handler_depth: u16,
}

impl Suspend {
    pub(super) fn encode(self, wire: &mut Vec<u8>) {
        wire.extend_from_slice(&self.owner.to_le_bytes());
        wire.extend_from_slice(&[1, self.pending]);
        wire.extend_from_slice(&(self.site as u32).to_le_bytes());
        wire.extend_from_slice(&(self.resume as u32).to_le_bytes());
        wire.extend_from_slice(&0u16.to_le_bytes());
        wire.extend_from_slice(&self.locals.to_le_bytes());
        wire.extend_from_slice(&self.handler_depth.to_le_bytes());
        wire.extend_from_slice(&0u16.to_le_bytes());
    }
}

#[derive(Default)]
enum Phase {
    #[default]
    Prologue,
    InstallTry,
    Try,
    InstallCatch,
    Catch,
    Finally,
}

#[derive(Default)]
enum Loop {
    #[default]
    Before,
    Head {
        pc: usize,
        state: State,
    },
    Body {
        pc: usize,
        exit: usize,
        state: State,
    },
    Exit {
        pc: usize,
    },
    After,
}

#[derive(Default)]
pub(super) struct Continuation {
    phase: Phase,
    cut: usize,
    catch: usize,
    cleanup: usize,
    loop_: Loop,
    try_return: Option<usize>,
    awaited_finally: bool,
}

pub(super) enum Transfer {
    Value,
    Continue(usize),
    End,
}

impl Continuation {
    pub(super) fn cut(&self) -> usize {
        self.cut
    }

    pub(super) fn declaration(&self) -> Option<usize> {
        matches!(self.phase, Phase::Catch).then_some(self.catch + 3)
    }

    pub(super) fn declares_local(&self, state: &State, pc: usize) -> bool {
        self.declaration() == Some(pc)
            || (matches!(self.phase, Phase::Try)
                && self.try_return.is_some()
                && matches!(self.loop_, Loop::Before)
                && state.bindings_len == self.cut)
    }

    pub(super) fn unwinds_local(&self, pc: usize) -> bool {
        matches!(self.loop_, Loop::Exit { pc: exit } if pc == exit)
    }

    fn at_cut(&self, state: &State) -> Check {
        require(state.bindings_len == self.cut && state.operands_len == 0 && !state.result)
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn step(
        &mut self,
        analysis: &mut Analysis<'_, '_>,
        state: &mut State,
        entry: &mut Entry,
        owner: u16,
        pc: usize,
        next: usize,
        op: Opcode,
        pending: Pending,
        assignments: usize,
        reserve: usize,
    ) -> Check<Transfer> {
        let code = analysis.code;
        let end = entry.end;
        let selector = (self.cut as u8).saturating_sub(1);
        analysis.budget.debit(Work::AbstractSlot, 1)?;

        let sealed = |budget: &mut VerifierBudget| -> Check {
            require(matches!(pending, Pending::None) && assignments == 0)?;
            budget.debit(Work::Edge, 1)
        };

        match self.phase {
            Phase::Prologue => {
                if op != XS_CODE_START_ASYNC {
                    require(matches!(
                        op,
                        XS_CODE_BEGIN_STRICT | XS_CODE_RESERVE_1 | XS_CODE_RETRIEVE_1
                    ))?;
                    if op == XS_CODE_BEGIN_STRICT {
                        require(code[pc + 1] == 0)?;
                    }
                    return Ok(Transfer::Value);
                }
                sealed(analysis.budget)?;
                require(
                    entry.captures != 0
                        && pc == entry.start + 6
                        && state.bindings_len == usize::from(entry.captures)
                        && state.operands_len == 0
                        && !state.result,
                )?;
                self.cut = state.bindings_len + 3;
                let selector = u8::try_from(self.cut - 1).map_err(|_| Refusal::Limit)?;
                let prefix = [
                    XS_CODE_NEW_TEMPORARY as u8,
                    XS_CODE_NEW_TEMPORARY as u8,
                    XS_CODE_NEW_TEMPORARY as u8,
                    XS_CODE_INTEGER_1 as u8,
                    0,
                    XS_CODE_SET_LOCAL_1 as u8,
                    selector,
                    XS_CODE_POP as u8,
                ];
                analysis.exact_instructions(next, end, &prefix, 6)?;
                analysis.budget.debit(Work::Edge, 6)?;
                for _ in 0..3 {
                    state.declare(Binding::Temporary, reserve)?;
                }
                entry.locals += 3;
                entry.max_operands = entry.max_operands.max(1);
                self.phase = Phase::InstallTry;
                return Ok(Transfer::Continue(next + prefix.len()));
            }
            Phase::InstallTry | Phase::InstallCatch => {
                sealed(analysis.budget)?;
                self.at_cut(state)?;
                require(op == XS_CODE_CATCH_2)?;
                let target = forward_target(next, &code[pc..next], end)?;
                let finally = matches!(self.phase, Phase::InstallCatch);
                require(target >= next + if finally { 21 } else { 18 })?;
                analysis.record_handler(Handler {
                    owner,
                    kind: u16::from(finally),
                    start: next,
                    end: target - 1,
                    target,
                    lexical_depth: self.cut as u16,
                })?;
                if finally {
                    require(pc == self.catch && target == self.cleanup)?;
                    self.phase = Phase::Catch;
                } else {
                    self.catch = target;
                    self.phase = Phase::Try;
                }
                return Ok(Transfer::Continue(next));
            }
            Phase::Try => {
                // Exceptional edges restore the installation cut, including
                // while loop declarations and call operands are live.
                analysis.budget.debit(Work::Edge, 1)?;
                require(pc <= self.catch - 8)?;
                if pc == self.catch - 8 {
                    sealed(analysis.budget)?;
                    require(
                        op == XS_CODE_SET_RESULT
                            && matches!(self.loop_, Loop::After)
                            && state.bindings_len == self.cut
                            && state.operands_len == 1
                            && !state.result,
                    )?;
                    state.pop(Operand::Value)?;
                    let return_target = branch(analysis, end, pc + 1)?;
                    let normal_target = branch(analysis, end, pc + 4)?;
                    require(
                        self.try_return == Some(return_target)
                            && normal_target == return_target + 6,
                    )?;
                    analysis.exact_instructions(
                        self.catch - 1,
                        end,
                        &[XS_CODE_UNCATCH as u8],
                        1,
                    )?;
                    self.cleanup = return_target + 12;
                    analysis.budget.debit(Work::Edge, 4)?;
                    self.phase = Phase::InstallCatch;
                    return Ok(Transfer::Continue(self.catch));
                }
            }
            Phase::Catch => {
                analysis.budget.debit(Work::Edge, 1)?;
                require(pc <= self.cleanup - 17)?;
                if pc == self.cleanup - 17 {
                    sealed(analysis.budget)?;
                    require(
                        op == XS_CODE_THROW
                            && state.operands_len == 1
                            && state.bindings_len == self.cut + 1
                            && matches!(state.bindings[self.cut], Binding::MutableLocal)
                            && !state.result,
                    )?;
                    state.pop(Operand::Value)?;
                    state.bindings_len -= 1;
                    let tail = [
                        XS_CODE_UNWIND_1 as u8,
                        1,
                        XS_CODE_BRANCH_1 as u8,
                        6,
                        XS_CODE_INTEGER_1 as u8,
                        1,
                        XS_CODE_PULL_LOCAL_1 as u8,
                        selector,
                        XS_CODE_BRANCH_1 as u8,
                        5,
                        XS_CODE_INTEGER_1 as u8,
                        2,
                        XS_CODE_SET_LOCAL_1 as u8,
                        selector,
                        XS_CODE_POP as u8,
                        XS_CODE_UNCATCH as u8,
                        XS_CODE_EXCEPTION as u8,
                        XS_CODE_SET_LOCAL_1 as u8,
                        selector - 1,
                        XS_CODE_POP as u8,
                    ];
                    analysis.exact_instructions(next, end, &tail, 12)?;
                    analysis.budget.debit(Work::Edge, 13)?;
                    self.phase = Phase::Finally;
                    return Ok(Transfer::Continue(next + tail.len()));
                }
            }
            Phase::Finally => {
                let tail_start = end.checked_sub(15).ok_or(Refusal::Malformed)?;
                require(pc <= tail_start)?;
                if pc == tail_start {
                    sealed(analysis.budget)?;
                    self.at_cut(state)?;
                    require(self.awaited_finally)?;
                    let tail = [
                        XS_CODE_GET_LOCAL_1 as u8,
                        selector,
                        XS_CODE_BRANCH_IF_1 as u8,
                        3,
                        XS_CODE_GET_LOCAL_1 as u8,
                        selector - 1,
                        XS_CODE_THROW as u8,
                        XS_CODE_INTEGER_1 as u8,
                        1,
                        XS_CODE_GET_LOCAL_1 as u8,
                        selector,
                        XS_CODE_STRICT_EQUAL as u8,
                        XS_CODE_BRANCH_ELSE_1 as u8,
                        0,
                        XS_CODE_END as u8,
                    ];
                    analysis.exact_instructions(pc, end, &tail, 9)?;
                    analysis.budget.debit(Work::Edge, 11)?;
                    entry.max_operands = entry.max_operands.max(2);
                    return Ok(Transfer::End);
                }
            }
        }

        if let Loop::Exit { pc: exit } = self.loop_ {
            if pc == exit {
                require(
                    op == XS_CODE_UNWIND_1
                        && code[pc + 1] == 1
                        && state.bindings_len == self.cut + 1,
                )?;
                return Ok(Transfer::Value);
            }
            require(pc == exit + 2 && state.bindings_len == self.cut)?;
            self.loop_ = Loop::After;
        }
        if self.declaration() == Some(pc) {
            require(op == XS_CODE_NEW_LOCAL)?;
        }
        match op {
            XS_CODE_AWAIT => {
                sealed(analysis.budget)?;
                let in_try = matches!(self.phase, Phase::Try);
                require(if in_try {
                    self.try_return.is_none() && matches!(self.loop_, Loop::Before)
                } else {
                    matches!(self.phase, Phase::Finally) && !self.awaited_finally
                })?;
                state.pop(Operand::Value)?;
                self.at_cut(state)?;
                if in_try {
                    let resume = [XS_CODE_BRANCH_STATUS_1 as u8, 4, XS_CODE_SET_RESULT as u8];
                    analysis.exact_instructions(next, end, &resume, 2)?;
                    self.try_return = Some(branch(analysis, end, next + 3)?);
                    require(next + 7 <= self.catch - 8)?;
                    analysis.exact_instructions(next + 6, end, &[XS_CODE_POP as u8], 1)?;
                } else {
                    let resume = [
                        XS_CODE_BRANCH_STATUS_1 as u8,
                        2,
                        XS_CODE_SET_RESULT as u8,
                        XS_CODE_END as u8,
                        XS_CODE_POP as u8,
                    ];
                    analysis.exact_instructions(next, end, &resume, 4)?;
                    self.awaited_finally = true;
                }
                analysis.record_suspend(Suspend {
                    owner,
                    site: pc,
                    resume: next,
                    locals: self.cut as u16,
                    pending: if in_try { 1 } else { 6 },
                    handler_depth: u16::from(in_try),
                })?;
                // Fulfillment pushes the sent value for the checked POP.
                // Rejection restores the active catch or escapes.
                analysis.budget.debit(Work::Edge, 3)?;
                Ok(Transfer::Continue(next + if in_try { 7 } else { 5 }))
            }
            XS_CODE_REFRESH_LOCAL_1 => {
                require(
                    matches!(self.phase, Phase::Try)
                        && self.try_return.is_some()
                        && state.bindings_len == self.cut + 1
                        && matches!(state.bindings[self.cut], Binding::MutableLocal)
                        && state.operands_len == 0
                        && usize::from(code[pc + 1]) == self.cut + 1,
                )?;
                match self.loop_ {
                    Loop::Before => {
                        sealed(analysis.budget)?;
                        analysis.budget.debit(Work::AbstractSlot, 4 * SLOTS)?;
                        self.loop_ = Loop::Head {
                            pc: next,
                            state: *state,
                        };
                    }
                    Loop::Body { .. } => {}
                    _ => return Err(Refusal::Malformed),
                }
                Ok(Transfer::Value)
            }
            XS_CODE_BRANCH_ELSE_1 => {
                sealed(analysis.budget)?;
                let Loop::Head {
                    pc: head,
                    state: saved,
                } = std::mem::take(&mut self.loop_)
                else {
                    return Err(Refusal::Malformed);
                };
                state.pop(Operand::Value)?;
                state.matches(&saved, analysis.budget)?;
                let exit = forward_target(next, &code[pc..next], end)?;
                require(exit < self.catch - 8)?;
                self.loop_ = Loop::Body {
                    pc: head,
                    exit,
                    state: saved,
                };
                analysis.budget.debit(Work::Edge, 1)?;
                Ok(Transfer::Continue(next))
            }
            XS_CODE_BRANCH_1 => {
                sealed(analysis.budget)?;
                let Loop::Body {
                    pc: head,
                    exit,
                    state: saved,
                } = std::mem::take(&mut self.loop_)
                else {
                    return Err(Refusal::Malformed);
                };
                require(
                    next == exit
                        && next.checked_add_signed(isize::from(code[pc + 1] as i8)) == Some(head),
                )?;
                state.matches(&saved, analysis.budget)?;
                self.loop_ = Loop::Exit { pc: exit };
                Ok(Transfer::Continue(exit))
            }
            XS_CODE_SET_RESULT
            | XS_CODE_CATCH_1
            | XS_CODE_CATCH_2
            | XS_CODE_UNCATCH
            | XS_CODE_THROW
            | XS_CODE_BRANCH_2
            | XS_CODE_BRANCH_IF_1
            | XS_CODE_BRANCH_STATUS_1
            | XS_CODE_START_ASYNC
            | XS_CODE_END
            | XS_CODE_RETURN
            | XS_CODE_END_ARROW => Err(Refusal::Malformed),
            XS_CODE_NEW_LOCAL => {
                require(self.declares_local(state, pc))?;
                Ok(Transfer::Value)
            }
            XS_CODE_NEW_CLOSURE | XS_CODE_EVAL | XS_CODE_WITH => Err(Refusal::Malformed),
            _ => Ok(Transfer::Value),
        }
    }
}

fn branch(analysis: &mut Analysis<'_, '_>, end: usize, pc: usize) -> Check<usize> {
    require(pc < end)?;
    let (op, bytes) = analysis.instruction(pc, end)?;
    require(op == XS_CODE_BRANCH_2)?;
    forward_target(pc + 3, bytes, end)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A small hand-assembled graph with a single imported cell. Its loop uses
    /// a constant condition rather than the frozen child's numeric expression.
    fn graph() -> (Vec<u8>, [usize; 6]) {
        let mut code = Vec::new();
        macro_rules! bytes {
            ($($byte:expr),+ $(,)?) => { code.extend([$($byte as u8),+]); }
        }
        bytes!(
            XS_CODE_BEGIN_STRICT,
            0,
            XS_CODE_RESERVE_1,
            1,
            XS_CODE_NEW_CLOSURE,
            1,
            0,
            XS_CODE_UNDEFINED,
            XS_CODE_LET_CLOSURE_1,
            1,
            XS_CODE_POP,
            XS_CODE_ASYNC_FUNCTION,
            0,
            0,
            XS_CODE_CODE_1,
            0,
        );
        let body = code.len();
        bytes!(
            XS_CODE_BEGIN_STRICT,
            0,
            XS_CODE_RESERVE_1,
            5,
            XS_CODE_RETRIEVE_1,
            1,
            XS_CODE_START_ASYNC,
            XS_CODE_NEW_TEMPORARY,
            XS_CODE_NEW_TEMPORARY,
            XS_CODE_NEW_TEMPORARY,
            XS_CODE_INTEGER_1,
            0,
            XS_CODE_SET_LOCAL_1,
            3,
            XS_CODE_POP,
        );
        let install_try = code.len();
        bytes!(XS_CODE_CATCH_2, 0, 0, XS_CODE_GET_CLOSURE_1, 1);
        let await_try = code.len();
        bytes!(
            XS_CODE_AWAIT,
            XS_CODE_BRANCH_STATUS_1,
            4,
            XS_CODE_SET_RESULT
        );
        let early_return = code.len();
        bytes!(
            XS_CODE_BRANCH_2,
            0,
            0,
            XS_CODE_POP,
            XS_CODE_NEW_LOCAL,
            2,
            0,
            XS_CODE_INTEGER_1,
            0,
            XS_CODE_LET_LOCAL_1,
            5,
            XS_CODE_POP,
            XS_CODE_REFRESH_LOCAL_1,
            5,
        );
        let loop_head = code.len();
        bytes!(XS_CODE_UNDEFINED, XS_CODE_BRANCH_ELSE_1, 2);
        let back = code.len();
        bytes!(
            XS_CODE_BRANCH_1,
            0,
            XS_CODE_UNWIND_1,
            1,
            XS_CODE_INTEGER_1,
            7,
            XS_CODE_SET_RESULT
        );
        let return_branch = code.len();
        bytes!(
            XS_CODE_BRANCH_2,
            0,
            0,
            XS_CODE_BRANCH_2,
            0,
            0,
            XS_CODE_UNCATCH
        );
        let catch = code.len();
        bytes!(
            XS_CODE_CATCH_2,
            0,
            0,
            XS_CODE_NEW_LOCAL,
            3,
            0,
            XS_CODE_EXCEPTION,
            XS_CODE_LET_LOCAL_1,
            5,
            XS_CODE_POP,
            XS_CODE_GET_LOCAL_1,
            5,
            XS_CODE_THROW,
            XS_CODE_UNWIND_1,
            1,
            XS_CODE_BRANCH_1,
            6,
        );
        let finalize_return = code.len();
        bytes!(
            XS_CODE_INTEGER_1,
            1,
            XS_CODE_PULL_LOCAL_1,
            3,
            XS_CODE_BRANCH_1,
            5
        );
        let finalize_normal = code.len();
        bytes!(
            XS_CODE_INTEGER_1,
            2,
            XS_CODE_SET_LOCAL_1,
            3,
            XS_CODE_POP,
            XS_CODE_UNCATCH
        );
        let finalize_throw = code.len();
        bytes!(
            XS_CODE_EXCEPTION,
            XS_CODE_SET_LOCAL_1,
            2,
            XS_CODE_POP,
            XS_CODE_GET_CLOSURE_1,
            1
        );
        let await_finally = code.len();
        bytes!(
            XS_CODE_AWAIT,
            XS_CODE_BRANCH_STATUS_1,
            2,
            XS_CODE_SET_RESULT,
            XS_CODE_END,
            XS_CODE_POP,
            XS_CODE_GET_LOCAL_1,
            3,
            XS_CODE_BRANCH_IF_1,
            3,
            XS_CODE_GET_LOCAL_1,
            2,
            XS_CODE_THROW,
            XS_CODE_INTEGER_1,
            1,
            XS_CODE_GET_LOCAL_1,
            3,
            XS_CODE_STRICT_EQUAL,
            XS_CODE_BRANCH_ELSE_1,
            0,
            XS_CODE_END,
        );
        code[body - 1] = (code.len() - body) as u8;
        bytes!(
            XS_CODE_FUNCTION_ENVIRONMENT,
            XS_CODE_STORE_1,
            1,
            XS_CODE_POP,
            XS_CODE_SET_RESULT,
            XS_CODE_RETURN
        );
        for (pc, target) in [
            (install_try, catch),
            (early_return, finalize_return),
            (return_branch, finalize_return),
            (return_branch + 3, finalize_normal),
            (catch, finalize_throw),
        ] {
            code[pc + 1..pc + 3].copy_from_slice(&((target - pc - 3) as i16).to_le_bytes());
        }
        code[back + 1] = (loop_head as isize - (back + 2) as isize) as i8 as u8;
        (
            code,
            [
                install_try,
                catch,
                await_try,
                await_finally,
                loop_head,
                back,
            ],
        )
    }

    fn verify(code: &[u8]) -> Check<Vec<u8>> {
        combined_metadata(code, 3, &mut VerifierBudget::new(100_000, 100_000))
    }

    #[test]
    fn derives_two_awaits_from_independent_loop_and_handler_geometry() {
        let (code, [install_try, catch, first, second, ..]) = graph();
        let wire = verify(&code).unwrap();
        assert_eq!(&wire[..8], &[2, 0, 1, 0, 2, 0, 2, 0]);
        let handler = &wire[56..76];
        assert_eq!(&handler[..4], &[1, 0, 0, 0]);
        assert_eq!(
            u32::from_le_bytes(handler[4..8].try_into().unwrap()) as usize,
            install_try + 3
        );
        assert_eq!(
            u32::from_le_bytes(handler[8..12].try_into().unwrap()) as usize,
            catch - 1
        );
        assert_eq!(
            u32::from_le_bytes(handler[12..16].try_into().unwrap()) as usize,
            catch
        );
        for (row, pc, mask, depth) in [(&wire[96..116], first, 1, 1), (&wire[116..], second, 6, 0)]
        {
            assert_eq!(&row[..4], &[1, 0, 1, mask]);
            assert_eq!(
                u32::from_le_bytes(row[4..8].try_into().unwrap()) as usize,
                pc
            );
            assert_eq!(
                u32::from_le_bytes(row[8..12].try_into().unwrap()) as usize,
                pc + 1
            );
            assert_eq!(&row[12..], &[0, 0, 4, 0, depth, 0, 0, 0]);
        }
    }

    #[test]
    fn refuses_wrong_handler_cuts_scope_and_resume_continuations() {
        let (code, [install_try, catch, first, second, head, back]) = graph();
        for (at, byte) in [
            (install_try + 1, code[install_try + 1] + 1),
            (catch + 4, 1),  // Catch name collides with the imported cell.
            (catch + 8, 4),  // Initializer points outside the catch binding.
            (first + 2, 5),  // Fulfillment no longer lands on POP.
            (second + 2, 1), // Fulfillment enters the unavailable Return arm.
            (head + 2, 1),   // Loop exit inside the back branch.
            (back + 1, code[back + 1] + 1), // Back edge skips the loop head.
            (back + 3, 2),   // Exit unwinds a private completion slot.
            (second + 7, 2), // Dispatch on the payload instead of the selector.
        ] {
            let mut bad = code.clone();
            bad[at] = byte;
            assert_eq!(verify(&bad), Err(Refusal::Malformed), "mutation at {at}");
        }
    }

    #[test]
    fn rejects_claimed_cursors_inside_instructions_and_at_other_boundaries() {
        use crate::aot::{VerifiedCombinedScript, COMBINED_PROFILE};
        use ironhorse_compile::aot_producer::envelope;

        let (code, [_, _, first, second, head, _]) = graph();
        let symbols = [4, 0, b'a', 0, b'b', 0, b'c', 0];
        let metadata = verify(&code).unwrap();
        let artifact = envelope(COMBINED_PROFILE, [0; 32], &code, &symbols, &metadata);
        let admitted = VerifiedCombinedScript::verify(&artifact).unwrap();
        assert_eq!(admitted.suspension_sites().len(), 2);

        let first_resume = metadata.len() - 40 + 8;
        for target in [first + 2, head, second + 1] {
            let mut claimed = metadata.clone();
            claimed[first_resume..first_resume + 4].copy_from_slice(&(target as u32).to_le_bytes());
            let artifact = envelope(COMBINED_PROFILE, [0; 32], &code, &symbols, &claimed);
            assert!(matches!(
                VerifiedCombinedScript::verify(&artifact),
                Err(Refusal::Malformed)
            ));
        }
    }
}
