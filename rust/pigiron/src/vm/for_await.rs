//! Native async iteration, using the same Promise continuation path as Await.

use pigiron_promise_jobs::CompartmentId;

use crate::{
    compiler::{LoopKind, ScriptProgram},
    heap::{
        continuation::{PendingCompletion, PendingKind},
        Value,
    },
    store::StoreGroup,
};

use super::{
    for_of::{LiveLoop, LoopRecord},
    invalid_code,
    iterators::{is_guest_throw, require_object, IteratorRecord},
    protected::pending_signature,
    realm::PropertyKey,
    values::truthy,
    Stop, Vm, VmResult,
};

impl<G: StoreGroup> Vm<'_, G> {
    pub(super) fn for_await_acquire(&mut self, acquire: usize) -> VmResult<()> {
        let iterable = self.pop()?;
        let (iterator, adapted) = self.acquire_async_iterator(&iterable)?;
        self.frame.loops.push(LiveLoop {
            acquire,
            scope_depth: self.frame.scopes.len(),
            operand_depth: self.frame.operands.len(),
            completion_depth: self.frame.saved_completions.len(),
            record: LoopRecord::AsyncIterator(iterator, adapted),
        });
        self.frame.completion = Some(Value::Undefined);
        Ok(())
    }

    pub(super) fn acquire_async_iterator(
        &mut self,
        iterable: &Value,
    ) -> VmResult<(IteratorRecord, bool)> {
        self.charge(1)?;
        let key = self.well_known_key("asyncIterator")?;
        let result = if let Some(method) = self.iterator_get_method(iterable, &key)? {
            let iterator = self.call(iterable, &method, &[])?;
            (self.get_iterator_direct(iterator)?, false)
        } else {
            let method = self
                .iterator_get_method(iterable, &self.well_known_key("iterator")?)?
                .ok_or(Stop::TYPE_ERROR)?;
            let iterator = self.call(iterable, &method, &[])?;
            (self.get_iterator_direct(iterator)?, true)
        };
        Ok(result)
    }

    pub(super) fn for_await_step(&mut self, function: usize, index: usize) -> VmResult<()> {
        self.charge(1)?;
        // A failed next or Await leaves no authority to close this loop.
        let live = self
            .frame
            .loops
            .pop()
            .ok_or_else(|| invalid_code("missing for-await step loop"))?;
        let LoopRecord::AsyncIterator(iterator, adapted) = &live.record else {
            return Err(invalid_code("for-await step has the wrong loop kind"));
        };
        let result = if *adapted {
            self.async_from_sync_next(iterator, None)?
        } else {
            self.call(&iterator.iterator, &iterator.next, &[])?
        };
        let awaited = self.await_promise(&result, CompartmentId(self.frame.compartment))?;
        self.frame.loops.push(live);
        self.suspend_async_at(
            awaited,
            |program| program.for_await_step_site(function, index),
            None,
        )
    }

    pub(super) fn resume_for_await_step(
        &mut self,
        program: &ScriptProgram,
        function: usize,
        pc: &mut usize,
        result: VmResult<Value>,
    ) -> VmResult<()> {
        let live = self
            .frame
            .loops
            .pop()
            .ok_or_else(|| invalid_code("missing for-await step loop"))?;
        let layout = program
            .loop_interval(function, live.acquire)
            .filter(|layout| layout.kind == LoopKind::ForAwait)
            .ok_or_else(|| invalid_code("missing for-await step interval"))?;
        let result = result?;
        require_object(&result)?;
        let done = self.iterator_get(&result, &PropertyKey::from("done"))?;
        if truthy(&done) {
            *pc = layout.exit;
        } else {
            let value = self.iterator_get(&result, &PropertyKey::from("value"))?;
            self.frame.loops.push(live);
            self.frame
                .saved_completions
                .push(self.frame.completion.take());
            self.push(value)?;
        }
        Ok(())
    }

    pub(super) fn start_for_await_close(
        &mut self,
        function: usize,
        origin: usize,
        acquire: usize,
        record: &LoopRecord,
        incoming: PendingCompletion,
    ) -> VmResult<(PendingKind, Option<Value>)> {
        self.charge(1)?;
        let LoopRecord::AsyncIterator(iterator, adapted) = record else {
            return Err(invalid_code("for-await close has the wrong loop kind"));
        };
        let awaited = self
            .for_await_close_result(iterator, *adapted)
            .and_then(|result| {
                result
                    .map(|result| {
                        self.await_promise(&result, CompartmentId(self.frame.compartment))
                    })
                    .transpose()
            });
        match awaited {
            Ok(None) => Ok((incoming.kind, incoming.value)),
            Err(stop) => self.select_for_await_close(incoming, Err(stop)),
            Ok(Some(awaited)) => {
                let signature = pending_signature(&incoming);
                self.suspend_async_at(
                    awaited,
                    |program| {
                        program.for_await_close_site(
                            function,
                            origin,
                            acquire,
                            signature.kind,
                            signature.target,
                        )
                    },
                    Some(incoming),
                )?;
                Err(Stop::Suspended)
            }
        }
    }

    fn for_await_close_result(
        &mut self,
        record: &IteratorRecord,
        adapted: bool,
    ) -> VmResult<Option<Value>> {
        if adapted {
            return self.async_from_sync_return(record, None).map(Some);
        }
        self.iterator_get_method(&record.iterator, &PropertyKey::from("return"))?
            .map(|method| self.call(&record.iterator, &method, &[]))
            .transpose()
    }

    pub(super) fn select_for_await_close(
        &mut self,
        incoming: PendingCompletion,
        result: VmResult<Value>,
    ) -> VmResult<(PendingKind, Option<Value>)> {
        match result.and_then(|value| require_object(&value)) {
            Ok(()) => Ok((incoming.kind, incoming.value)),
            Err(stop) if is_guest_throw(&stop) && incoming.kind == PendingKind::Throw => {
                Ok((incoming.kind, incoming.value))
            }
            Err(stop) => Ok((PendingKind::Throw, Some(self.throw_value(stop)?))),
        }
    }
}
