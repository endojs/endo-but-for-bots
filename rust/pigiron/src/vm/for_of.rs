//! Private activation records and synchronous for-of protocol execution.

use crate::{
    compiler::{LoopKind, ScriptProgram},
    heap::{for_in::ForInCursor, Value},
    store::StoreGroup,
};

use super::{invalid_code, iterators::IteratorRecord, Vm, VmResult};

pub(super) struct LiveLoop {
    pub(super) acquire: usize,
    pub(super) scope_depth: usize,
    pub(super) operand_depth: usize,
    pub(super) completion_depth: usize,
    pub(super) record: LoopRecord,
}

pub(super) enum LoopRecord {
    ForOf(IteratorRecord),
    AsyncIterator(IteratorRecord, bool),
    ForIn(ForInCursor),
}

impl LoopRecord {
    pub(super) fn iterator(&self) -> Option<&IteratorRecord> {
        match self {
            Self::ForOf(iterator) | Self::AsyncIterator(iterator, _) => Some(iterator),
            Self::ForIn(_) => None,
        }
    }

    pub(super) fn kind(&self) -> LoopKind {
        match self {
            Self::ForOf(_) => LoopKind::ForOf,
            Self::AsyncIterator(..) => LoopKind::ForAwait,
            Self::ForIn(_) => LoopKind::ForIn,
        }
    }
}

impl<G: StoreGroup> Vm<'_, G> {
    pub(super) fn for_of_acquire(&mut self, acquire: usize) -> VmResult<()> {
        let iterable = self.pop()?;
        let iterator = self.get_iterator(&iterable)?;
        self.frame.loops.push(LiveLoop {
            acquire,
            scope_depth: self.frame.scopes.len(),
            operand_depth: self.frame.operands.len(),
            completion_depth: self.frame.saved_completions.len(),
            record: LoopRecord::ForOf(iterator),
        });
        self.frame.completion = Some(Value::Undefined);
        Ok(())
    }

    pub(super) fn for_of_step(
        &mut self,
        program: &ScriptProgram,
        function: usize,
        pc: &mut usize,
    ) -> VmResult<()> {
        let mut live = self
            .frame
            .loops
            .pop()
            .ok_or_else(|| invalid_code("missing for-of record at step"))?;
        let layout = program
            .for_of_loop(function, live.acquire)
            .ok_or_else(|| invalid_code("missing for-of layout"))?;
        let LoopRecord::ForOf(iterator) = &mut live.record else {
            return Err(invalid_code("for-of step has the wrong loop kind"));
        };
        if let Some(value) = self.iterator_step_value(iterator)? {
            self.frame.loops.push(live);
            self.frame
                .saved_completions
                .push(self.frame.completion.take());
            self.push(value)?;
        } else {
            *pc = layout.exit;
        }
        Ok(())
    }

    pub(super) fn loop_repeat(
        &mut self,
        program: &ScriptProgram,
        function: usize,
        pc: &mut usize,
        kind: LoopKind,
    ) -> VmResult<()> {
        let live = self
            .frame
            .loops
            .last()
            .ok_or_else(|| invalid_code("missing loop record at repeat"))?;
        let layout = program
            .loop_interval(function, live.acquire)
            .ok_or_else(|| invalid_code("missing loop layout"))?;
        if live.record.kind() != kind || layout.kind != kind {
            return Err(invalid_code("repeat has the wrong loop kind"));
        }
        let previous = self
            .frame
            .saved_completions
            .pop()
            .ok_or_else(|| invalid_code("missing loop completion at repeat"))?;
        self.frame.completion = self.frame.completion.take().or(previous);
        *pc = layout.step;
        Ok(())
    }
}
