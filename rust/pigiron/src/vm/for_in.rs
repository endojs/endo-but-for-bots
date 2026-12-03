//! Synchronous enumeration over durable, privately owned key snapshots.

use crate::{
    compiler::{LoopKind, ScriptProgram},
    heap::{
        for_in::{EnumerationLimit, ForInCandidate, ForInCursor, ForInError},
        Value,
    },
    store::StoreGroup,
};

use super::{
    for_of::{LiveLoop, LoopRecord},
    invalid_code,
    native::index_key_for_profile,
    Stop, Vm, VmResult,
};

impl From<EnumerationLimit> for Stop {
    fn from(error: EnumerationLimit) -> Self {
        Self::Resource(error.0)
    }
}

impl From<ForInError> for Stop {
    fn from(error: ForInError) -> Self {
        match error {
            ForInError::Store(error) => error.into(),
            ForInError::Limit(error) => error.into(),
        }
    }
}

impl<G: StoreGroup> Vm<'_, G> {
    pub(super) fn for_in_acquire(
        &mut self,
        program: &ScriptProgram,
        function: usize,
        acquire: usize,
        pc: &mut usize,
    ) -> VmResult<()> {
        let layout = program
            .loop_interval(function, acquire)
            .filter(|layout| layout.kind == LoopKind::ForIn)
            .ok_or_else(|| invalid_code("missing for-in layout"))?;
        let value = self.pop()?;
        if matches!(value, Value::Null | Value::Undefined) {
            self.frame.completion = Some(Value::Undefined);
            *pc = layout.exit;
            return Ok(());
        }
        let object = self.box_iteration_receiver(&value)?;
        let cursor = self.heap.for_in_acquire(layout.byte_offset, object)?;
        self.frame.loops.push(LiveLoop {
            acquire,
            scope_depth: self.frame.scopes.len(),
            operand_depth: self.frame.operands.len(),
            completion_depth: self.frame.saved_completions.len(),
            record: LoopRecord::ForIn(cursor),
        });
        self.frame.completion = Some(Value::Undefined);
        Ok(())
    }

    pub(super) fn for_in_step(
        &mut self,
        program: &ScriptProgram,
        function: usize,
        pc: &mut usize,
    ) -> VmResult<()> {
        let mut live = self
            .frame
            .loops
            .pop()
            .ok_or_else(|| invalid_code("missing for-in record at step"))?;
        let layout = program
            .loop_interval(function, live.acquire)
            .filter(|layout| layout.kind == LoopKind::ForIn)
            .ok_or_else(|| invalid_code("missing for-in layout"))?;
        let LoopRecord::ForIn(cursor) = &mut live.record else {
            return Err(invalid_code("for-in step has the wrong loop kind"));
        };
        let other_bytes = self
            .frame
            .loops
            .iter()
            .filter_map(|live| match &live.record {
                LoopRecord::ForIn(cursor) => Some(cursor.name_bytes()),
                LoopRecord::ForOf(_) | LoopRecord::AsyncIterator(..) => None,
            })
            .sum();
        match self.for_in_next(cursor, other_bytes) {
            Ok(Some(name)) => {
                self.frame.loops.push(live);
                self.frame
                    .saved_completions
                    .push(self.frame.completion.take());
                self.push(Value::String(name))?;
            }
            Ok(None) => {
                self.for_in_retire(cursor)?;
                *pc = layout.exit;
            }
            Err(stop) => {
                if super::iterators::is_guest_throw(&stop) {
                    self.for_in_retire(cursor)?;
                }
                return Err(stop);
            }
        }
        Ok(())
    }

    fn for_in_next(
        &mut self,
        cursor: &mut ForInCursor,
        other_bytes: usize,
    ) -> VmResult<Option<Vec<u16>>> {
        if !cursor.has_snapshot() {
            self.for_in_snapshot(cursor, other_bytes)?;
        }
        // Prototype links can change during guest execution between steps.
        let mut traversed = Vec::new();
        loop {
            let fuel = &mut self.fuel;
            match self.heap.for_in_candidate(
                cursor,
                other_bytes,
                |work| Self::debit(fuel, work),
                |name| index_key_for_profile(name, self.profile),
            )? {
                ForInCandidate::Yield(name) => return Ok(Some(name)),
                ForInCandidate::Skip => {}
                ForInCandidate::Exhausted => {
                    let fuel = &mut self.fuel;
                    self.heap
                        .for_in_leave_level(cursor, |work| Self::debit(fuel, work))?;
                    let prototype = self.next_prototype(&cursor.object, &mut traversed, true)?;
                    if prototype == Value::Null {
                        return Ok(None);
                    }
                    if traversed.contains(&prototype) {
                        return Err(invalid_code("cyclic stored prototype chain"));
                    }
                    cursor.object = prototype;
                    self.for_in_snapshot(cursor, other_bytes)?;
                }
            }
        }
    }

    fn for_in_snapshot(&mut self, cursor: &mut ForInCursor, other_bytes: usize) -> VmResult<()> {
        let fuel = &mut self.fuel;
        self.heap.for_in_snapshot(
            cursor,
            other_bytes,
            |work| Self::debit(fuel, work),
            |name| index_key_for_profile(name, self.profile),
        )
    }

    pub(super) fn for_in_retire(&mut self, cursor: &ForInCursor) -> VmResult<()> {
        let fuel = &mut self.fuel;
        self.heap
            .for_in_retire(cursor, |work| Self::debit(fuel, work))
    }
}
