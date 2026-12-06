//! Read-only binding of the native trial's quiescent async activation.
use super::*;
use crate::aot::{AwaitBinding, AwaitCompletion, Refusal, SuspensionSite, VerifiedCombinedScript};
use crate::SlotIndex;

fn require(ok: bool) -> Result<(), Refusal> {
    ok.then_some(()).ok_or(Refusal::Malformed)
}

fn value_matches(a: Slot, b: Slot) -> bool {
    a.kind == b.kind && a.value == b.value
}

impl Interp {
    /// Bind a provisional restored frame to its guest roots, code, and
    /// incoming Promise reaction before admitting another delivery.
    pub fn check_combined_suspension(
        &self,
        artifact: &VerifiedCombinedScript<'_>,
        expected: AwaitBinding,
    ) -> Result<SuspensionSite, Refusal> {
        require(self.is_publication_quiescent())?;
        let global = self
            .native_child_snapshot_environment(expected.child, expected.child_identity)
            .ok_or(Refusal::Authority)?;
        let resolver = self
            .promise_functions
            .get(&expected.awaited_resolver)
            .ok_or(Refusal::Malformed)?;
        require(
            is_promise_resolving_guard(resolver.guard)
                && resolver.promise != expected.result_promise,
        )?;
        let awaited = self
            .promises
            .get(&resolver.promise)
            .ok_or(Refusal::Malformed)?;
        let result = self
            .promises
            .get(&expected.result_promise)
            .ok_or(Refusal::Malformed)?;
        require(
            awaited.state == PromiseState::Pending
                && result.state == PromiseState::Pending
                && awaited.global_env == global
                && result.global_env == global,
        )?;
        let [reaction] = awaited.reactions.as_slice() else {
            return Err(Refusal::Malformed);
        };
        let ReactionKind::AsyncAwait(owner) = reaction.kind else {
            return Err(Refusal::Malformed);
        };
        let activation = self.async_instances.get(&owner).ok_or(Refusal::Malformed)?;
        require(!activation.done && activation.result_promise == expected.result_promise)?;
        let frame = activation.frame.as_ref().ok_or(Refusal::Malformed)?;
        require(
            frame.global_env == global
                && frame.strict
                && !frame.cur_target
                && frame.target_func.is_null()
                && frame.args.is_empty(),
        )?;
        let callable = self
            .functions
            .get(&frame.cur_func)
            .ok_or(Refusal::Malformed)?;
        require(callable.global_env == global && callable.home.is_null() && callable.arity == 0)?;
        let segment_index = *self
            .func_segments
            .get(&frame.cur_func)
            .ok_or(Refusal::Malformed)?;
        let segment = self
            .code_segments
            .get(segment_index)
            .ok_or(Refusal::Malformed)?;
        let linked = artifact.restore_linked(self.program_symbol_names())?;
        require(segment.as_ref() == linked.as_slice())?;
        let entry = artifact
            .entry_for_body(
                callable.body_start.ok_or(Refusal::Malformed)? as u64,
                callable.body_len as u64,
            )
            .ok_or(Refusal::Malformed)?;
        let site = artifact
            .suspension_sites()
            .find(|s| s.entry == entry.index && s.resume as usize == frame.resume_pc)
            .ok_or(Refusal::Malformed)?;
        require(
            frame.locals.len() == usize::from(site.locals)
                && frame.stack_slice.is_empty()
                && site.operands == 0
                && frame.jumps.len() == usize::from(site.handlers),
        )?;

        let captures = entry.captures().len();
        require(frame.locals.len() == captures + 3 && frame.id_map.len() == captures)?;
        let live = |index: SlotIndex| {
            (index.0 < self.slots.capacity() && !self.slots.is_free_index(index))
                .then(|| self.slots.get(index))
                .ok_or(Refusal::Malformed)
        };
        let environment = live(callable.closures)?;
        let mut next = live(environment.next)?.next;
        for (ordinal, local) in frame.locals[..captures].iter().enumerate() {
            let stored = live(next)?;
            require(
                local.kind == Kind::Closure
                    && value_matches(*local, stored)
                    && local.id == stored.id
                    && local.flag == stored.flag
                    && local.id != 0
                    && frame.id_map.get(&local.id) == Some(&ordinal),
            )?;
            next = stored.next;
        }
        require(next.is_null())?;

        // Both qualified await operands load the corresponding imported cell.
        let at = site.instruction as usize;
        let load = linked
            .get(at.checked_sub(2).ok_or(Refusal::Malformed)?..at)
            .ok_or(Refusal::Malformed)?;
        require(load[0] == Opcode::XS_CODE_GET_CLOSURE_1 as u8)?;
        let ordinal = usize::from(load[1])
            .checked_sub(1)
            .ok_or(Refusal::Malformed)?;
        let captured = frame.locals[..captures]
            .get(ordinal)
            .ok_or(Refusal::Malformed)?;
        let Payload::Reference(cell) = captured.value else {
            return Err(Refusal::Malformed);
        };
        let value = live(cell)?;
        require(
            value.kind == Kind::Reference && value.value == Payload::Reference(resolver.promise),
        )?;

        let mut expected_jumps = artifact.handlers_at(site);
        for jump in &frame.jumps {
            let (pc, operands, locals) = expected_jumps.next().ok_or(Refusal::Malformed)?;
            require(
                jump.target_pc == pc as usize
                    && jump.segment == Some(segment_index)
                    && jump.stack_offset == usize::from(operands)
                    && jump.locals_len == usize::from(locals)
                    && jump.call_depth_offset == 0
                    && jump.flag == 1
                    && jump.id_map == frame.id_map
                    && jump.env == frame.env,
            )?;
        }
        require(expected_jumps.next().is_none())?;
        let temporaries = &frame.locals[captures..];
        require(
            temporaries.iter().all(|slot| slot.id == 0) && temporaries[2].kind == Kind::Undefined,
        )?;
        let mask = match expected.completion {
            AwaitCompletion::Normal => {
                require(
                    temporaries[0].kind == Kind::Undefined
                        && temporaries[1].as_integer() == Some(0)
                        && frame.result.kind == Kind::Undefined,
                )?;
                1
            }
            AwaitCompletion::Return(value) => {
                require(
                    temporaries[0].kind == Kind::Undefined
                        && temporaries[1].as_integer() == Some(1)
                        && value_matches(frame.result, value),
                )?;
                2
            }
            AwaitCompletion::Throw(value) => {
                require(
                    value_matches(temporaries[0], value)
                        && temporaries[1].as_integer() == Some(0)
                        && frame.result.kind == Kind::Undefined,
                )?;
                4
            }
        };
        require(site.pending_mask & mask != 0)?;
        Ok(site)
    }
}
