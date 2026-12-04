//! Synchronous enumeration over durable, privately owned key snapshots.

use crate::{
    compiler::{LoopKind, ScriptProgram},
    heap::{
        for_in::{
            name_units, EnumerationLimit, ForInCandidate, ForInCursor, ForInError, ForInProbe,
        },
        Value,
    },
    store::StoreGroup,
};

use super::{
    for_of::{LiveLoop, LoopRecord},
    invalid_code,
    native::index_key_for_profile,
    realm::PropertyKey,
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
        let mut proxy = self.is_guest_proxy(&cursor.object)?;
        if !cursor.has_snapshot() {
            self.for_in_snapshot(cursor, other_bytes, proxy)?;
        }
        // Raw prototype cycles indicate corruption. A Proxy may report the
        // same object and later report a different one. Its virtual edges are
        // bounded by the cursor's durable prototype-depth counter instead.
        let mut traversed = Vec::new();
        loop {
            match self.for_in_candidate(cursor, other_bytes, proxy)? {
                ForInCandidate::Yield(name) => return Ok(Some(name)),
                ForInCandidate::Skip => {}
                ForInCandidate::Exhausted => {
                    let fuel = &mut self.fuel;
                    self.heap
                        .for_in_leave_level(cursor, |work| Self::debit(fuel, work))?;
                    let prototype = if proxy {
                        traversed.clear();
                        self.charge(1)?;
                        self.binding_prototype(&cursor.object)?
                    } else {
                        self.next_prototype(&cursor.object, &mut traversed, true)?
                    };
                    if prototype == Value::Null {
                        return Ok(None);
                    }
                    if traversed.contains(&prototype) {
                        return Err(invalid_code("cyclic stored prototype chain"));
                    }
                    cursor.object = prototype;
                    proxy = self.is_guest_proxy(&cursor.object)?;
                    self.for_in_snapshot(cursor, other_bytes, proxy)?;
                }
            }
        }
    }

    fn for_in_candidate(
        &mut self,
        cursor: &mut ForInCursor,
        other_bytes: usize,
        proxy: bool,
    ) -> VmResult<ForInCandidate> {
        let fuel = &mut self.fuel;
        if !proxy {
            return self.heap.for_in_candidate(
                cursor,
                other_bytes,
                |work| Self::debit(fuel, work),
                |name| index_key_for_profile(name, self.profile),
            );
        }
        let name = match self
            .heap
            .for_in_probe(cursor, |work| Self::debit(fuel, work))?
        {
            ForInProbe::Unseen(name) => name,
            ForInProbe::Skip => return Ok(ForInCandidate::Skip),
            ForInProbe::Exhausted => return Ok(ForInCandidate::Exhausted),
        };
        let (units, enumerable) = self.with_proxy_scratch_scope(|vm| {
            // The encoded name and decoded trap key both survive reentry.
            vm.reserve_proxy_scratch(2 * name.len())?;
            let key = PropertyKey::String(name_units(&name).collect());
            let enumerable = vm
                .proxy_observed_own_property(&cursor.object, &key, true)?
                .map(|property| property.enumerable());
            let PropertyKey::String(units) = key else {
                unreachable!("for-in keys are strings");
            };
            Ok((units, enumerable))
        })?;
        self.heap
            .for_in_finish_candidate(cursor, other_bytes, name, units, enumerable)
    }

    fn for_in_snapshot(
        &mut self,
        cursor: &mut ForInCursor,
        other_bytes: usize,
        proxy: bool,
    ) -> VmResult<()> {
        let fuel = &mut self.fuel;
        if !proxy {
            return self.heap.for_in_snapshot(
                cursor,
                other_bytes,
                |work| Self::debit(fuel, work),
                |name| index_key_for_profile(name, self.profile),
            );
        }
        self.heap
            .for_in_start_snapshot::<Stop>(cursor, |work| Self::debit(fuel, work))?;
        let object = cursor.object.clone();
        self.with_guest_own_keys(&object, |vm, keys| {
            let count = keys.len();
            vm.heap.for_in_guest_snapshot(
                cursor,
                other_bytes,
                count,
                keys.into_iter().filter_map(|key| match key {
                    PropertyKey::String(name) => Some(name),
                    _ => None,
                }),
                |work| Self::debit(&mut vm.fuel, work),
            )
        })
    }

    pub(super) fn for_in_retire(&mut self, cursor: &ForInCursor) -> VmResult<()> {
        let fuel = &mut self.fuel;
        self.heap
            .for_in_retire(cursor, |work| Self::debit(fuel, work))
    }
}
