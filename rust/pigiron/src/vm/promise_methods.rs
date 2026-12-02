//! Invoke-based Promise prototype methods and their persistent native functions.

use pigiron_promise_jobs::CompartmentId;

use crate::{
    heap::{
        promise_finally::{FinallyCapture, FinallySlots},
        ObjectId, Value,
    },
    store::StoreGroup,
};

use super::{invalid_code, Frame, Stop, Vm, VmResult};

impl<G: StoreGroup> Vm<'_, G> {
    pub(super) fn promise_catch(&mut self, receiver: &Value, handler: &Value) -> VmResult<Value> {
        self.invoke_promise_then(receiver, &[Value::Undefined, handler.clone()])
    }

    pub(super) fn promise_finally(&mut self, receiver: &Value, handler: &Value) -> VmResult<Value> {
        if !matches!(receiver, Value::Object(_) | Value::Native(_)) {
            return Err(Stop::TYPE_ERROR);
        }
        let constructor = self.promise_species_constructor(receiver)?;
        if !self.is_callable(handler)? {
            return self.invoke_promise_then(receiver, &[handler.clone(), handler.clone()]);
        }
        let callback = self.preserve_promise_value(handler)?;
        let constructor = self.preserve_promise_value(&constructor)?;
        let fulfill = self.allocate_finally_function(FinallyCapture::Wrapper {
            reject: false,
            callback,
            constructor,
        })?;
        let reject = self.allocate_finally_function(FinallyCapture::Wrapper {
            reject: true,
            callback,
            constructor,
        })?;
        self.invoke_promise_then(receiver, &[fulfill, reject])
    }

    fn invoke_promise_then(&mut self, receiver: &Value, args: &[Value]) -> VmResult<Value> {
        let then = self.promise_get(receiver, "then")?;
        self.call(receiver, &then, args)
    }

    fn allocate_finally_function(&mut self, capture: FinallyCapture) -> VmResult<Value> {
        self.charge(1)?;
        let id = self.heap.allocate_finally_function(FinallySlots {
            home: CompartmentId(self.frame.compartment),
            capture,
        })?;
        Ok(Value::Object(id))
    }

    pub(super) fn call_promise_finally_function(
        &mut self,
        id: ObjectId,
        original: &Value,
    ) -> VmResult<Value> {
        self.charge(1)?;
        let slots = self
            .heap
            .finally_slots(id)?
            .ok_or_else(|| invalid_code("missing Promise finally function slots"))?;
        let global = self.promise_job_global(slots.home())?;
        if self.frame.compartment == slots.home().0 {
            return self.run_promise_finally_function(slots.capture, original);
        }
        let frame = Frame::new(slots.home().0, global, Value::Undefined, None, Vec::new());
        let caller = std::mem::replace(&mut self.frame, frame);
        let result = self.run_promise_finally_function(slots.capture, original);
        self.frame = caller;
        result
    }

    fn run_promise_finally_function(
        &mut self,
        capture: FinallyCapture,
        original: &Value,
    ) -> VmResult<Value> {
        match capture {
            FinallyCapture::Wrapper {
                reject,
                callback,
                constructor,
            } => {
                let callback = self.heap.promise_value(callback)?;
                let constructor = self.heap.promise_value(constructor)?;
                if !self.is_callable(&callback)?
                    || !self.is_promise_capability_constructor(&constructor)?
                {
                    return Err(invalid_code("invalid Promise finally wrapper captures"));
                }
                let cleanup = self.call(&Value::Undefined, &callback, &[])?;
                let promise = self.promise_static_resolve(&constructor, &cleanup)?;
                let original = self.preserve_promise_value(original)?;
                let continuation = self
                    .allocate_finally_function(FinallyCapture::Continuation { reject, original })?;
                self.invoke_promise_then(&promise, &[continuation])
            }
            FinallyCapture::Continuation { reject, original } => {
                let original = self.heap.promise_value(original)?;
                if reject {
                    Err(Stop::Throw(original))
                } else {
                    Ok(original)
                }
            }
        }
    }
}
