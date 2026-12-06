//! Read-only linkage of a retained ordinary callable in the combined trial.

use super::Interp;
use crate::aot::{CaptureSource, ClosureCapture, ClosureEntry, Refusal, VerifiedCombinedScript};
use crate::interp::{XS_METHOD_FLAG, XS_NAME_FLAG};
use crate::{opcode, Kind, Opcode, Payload, SlotIndex};

fn require(condition: bool) -> Result<(), Refusal> {
    condition.then_some(()).ok_or(Refusal::Malformed)
}

fn binding_name<'wire>(
    artifact: &VerifiedCombinedScript<'wire>,
    linked: &[u8],
    mut owner: ClosureEntry<'wire>,
    mut capture: ClosureCapture,
) -> Option<u16> {
    loop {
        let source = artifact.entry(owner.parent?)?;
        if source.index != capture.source_entry {
            return None;
        }
        match capture.source {
            CaptureSource::Local(ordinal) => {
                return local_closure_name(
                    linked,
                    source.start as usize,
                    owner.start as usize,
                    ordinal,
                );
            }
            CaptureSource::Imported(ordinal) => {
                capture = source.captures().nth(usize::from(ordinal))?;
                owner = source;
            }
        }
    }
}

// Walk the defining entry's local declarations, excluding its imported
// prefix. Nested CODE instructions enclose separate scopes.
fn local_closure_name(linked: &[u8], mut pc: usize, end: usize, ordinal: u16) -> Option<u16> {
    use Opcode::*;

    let mut locals = 0u16;
    let mut name = None;
    while pc < end {
        let width = opcode::instruction_len(linked, pc)?;
        let bytes = &linked[pc..pc + width];
        pc += width;
        match Opcode::from_u8(bytes[0])? {
            XS_CODE_NEW_CLOSURE => {
                if locals == ordinal {
                    name = Some(u16::from_le_bytes([bytes[1], bytes[2]]));
                }
                locals += 1;
            }
            XS_CODE_NEW_LOCAL | XS_CODE_NEW_TEMPORARY => locals += 1,
            XS_CODE_UNWIND_1 => {
                locals = locals.checked_sub(u16::from(bytes[1]))?;
                if locals <= ordinal {
                    name = None;
                }
            }
            XS_CODE_EVAL_ENVIRONMENT => {
                locals = 0;
                name = None;
            }
            XS_CODE_CODE_1 | XS_CODE_CODE_2 if pc == end => break,
            XS_CODE_CODE_1 => pc += usize::from(bytes[1]),
            XS_CODE_CODE_2 => pc += usize::from(u16::from_le_bytes([bytes[1], bytes[2]])),
            _ => {}
        }
    }
    (pc == end).then_some(name).flatten()
}

impl Interp {
    /// Check a retained ordinary method and return its verified body and captured cells.
    #[doc(hidden)]
    pub fn check_combined_callable(
        &self,
        artifact: &VerifiedCombinedScript<'_>,
        child: SlotIndex,
        child_identity: u32,
        callable: SlotIndex,
        expected_home: SlotIndex,
    ) -> Result<(u16, Vec<SlotIndex>), Refusal> {
        require(self.is_publication_quiescent())?;
        let global = self
            .native_child_snapshot_environment(child, child_identity)
            .ok_or(Refusal::Authority)?;
        let ctx = self.environment_context(global).ok_or(Refusal::Authority)?;
        if ctx.native_child_id != Some(child_identity) {
            return Err(Refusal::Authority);
        }
        let live = |index: SlotIndex| {
            (index.0 < self.slots.capacity() && !self.slots.is_free_index(index))
                .then(|| self.slots.get(index))
                .ok_or(Refusal::Malformed)
        };
        let info = self.functions.get(&callable).ok_or(Refusal::Malformed)?;
        require(
            live(callable)?.kind == Kind::Instance
                && info.global_env == global
                && info.home == expected_home
                && info.native.is_none()
                && info.method.is_none()
                && info.host.is_none()
                && !info.is_generator
                && info.class_derived.is_none()
                && !self.bound_functions.contains_key(&callable),
        )?;
        let segment = self
            .func_segments
            .get(&callable)
            .and_then(|&index| self.code_segments.get(index))
            .ok_or(Refusal::Malformed)?;
        let linked = artifact.restore_linked(self.program_symbol_names())?;
        require(segment.as_ref() == linked.as_slice())?;
        let start = info.body_start.ok_or(Refusal::Malformed)?;
        let entry = artifact
            .entry_for_body(start as u64, info.body_len as u64)
            .ok_or(Refusal::Malformed)?;
        let arity = u8::try_from(info.arity).map_err(|_| Refusal::Malformed)?;
        require(
            linked.get(start..start + 2) == Some(&[Opcode::XS_CODE_BEGIN_STRICT as u8, arity])
                && !artifact
                    .suspension_sites()
                    .any(|site| site.entry == entry.index),
        )?;

        let captures = entry.captures();
        // The linked body is followed by FUNCTION_ENVIRONMENT, one STORE_1
        // for each capture, POP, then the method definition on its home.
        let property = entry.end as usize + 2 + 2 * captures.len();
        let property = linked
            .get(property..property + 5)
            .ok_or(Refusal::Malformed)?;
        require(
            property[0] == Opcode::XS_CODE_NEW_PROPERTY as u8
                && property[3] == Opcode::XS_CODE_INTEGER_1 as u8
                && property[4] == (XS_NAME_FLAG | XS_METHOD_FLAG),
        )?;
        let symbol = u16::from_le_bytes([property[1], property[2]]);
        let value = self
            .snapshot_own_data_property_id(expected_home, symbol)
            .ok_or(Refusal::Malformed)?;
        require(value.kind == Kind::Reference && value.value == Payload::Reference(callable))?;

        let environment = live(info.closures)?;
        let behavior = live(environment.next)?;
        require(
            environment.kind == Kind::Instance
                && behavior.kind == Kind::Uninitialized
                && behavior.value == Payload::None
                && behavior.id == 0
                && behavior.flag == 0,
        )?;
        let mut next = behavior.next;
        let mut cells = Vec::with_capacity(captures.len());
        for capture in captures {
            let stored = live(next)?;
            let Payload::Reference(cell) = stored.value else {
                return Err(Refusal::Malformed);
            };
            let variable = live(cell)?;
            require(
                stored.kind == Kind::Closure
                    && binding_name(artifact, &linked, entry, capture) == Some(stored.id)
                    && variable.id == 0
                    && variable.next.is_null()
                    && !matches!(variable.kind, Kind::Instance | Kind::Closure),
            )?;
            cells.push(cell);
            next = stored.next;
        }
        require(next.is_null())?;
        Ok((entry.index, cells))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capture_name_skips_inline_bodies_and_cleared_scope() {
        use Opcode::*;

        let linked = [
            XS_CODE_NEW_CLOSURE as u8,
            1,
            0,
            XS_CODE_EVAL_ENVIRONMENT as u8,
            XS_CODE_NEW_LOCAL as u8,
            2,
            0,
            XS_CODE_NEW_CLOSURE as u8,
            3,
            0,
            XS_CODE_CODE_1 as u8,
            3,
            XS_CODE_NEW_CLOSURE as u8,
            4,
            0,
            XS_CODE_CODE_2 as u8,
            3,
            0,
            XS_CODE_NEW_CLOSURE as u8,
            5,
            0,
        ];
        assert_eq!(local_closure_name(&linked, 0, 18, 0), None);
        assert_eq!(local_closure_name(&linked, 0, 18, 1), Some(3));
        assert_eq!(local_closure_name(&linked, 0, 18, 2), None);
    }
}
