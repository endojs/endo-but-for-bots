//! Static Promise methods for the iterator development profile.

use pigiron_intrinsic_manifest as manifest;
use pigiron_promise_jobs::{CallableId, CompartmentId, ValueId};

use crate::{
    heap::{
        promise_aggregate::{Aggregate, PromiseCallback, MAX_AGGREGATE_ELEMENTS},
        Native, ObjectId, ObjectKind, Value,
    },
    store::StoreGroup,
};

use super::{
    invalid_code, key_units, native::argument, promises::promise_object, Frame, Stop, Vm, VmResult,
};

pub(super) struct Capability {
    pub result: Value,
    pub resolve: Value,
    pub reject: Value,
}

impl<G: StoreGroup> Vm<'_, G> {
    pub(super) fn static_promise_capability(
        &mut self,
        constructor: &Value,
    ) -> VmResult<Capability> {
        let home = CompartmentId(self.frame.compartment);
        if *constructor == Value::Native(Native::Promise) {
            let pair = self.new_promise(home)?;
            return Ok(Capability {
                result: promise_object(pair.promise),
                resolve: Value::Object(pair.resolve),
                reject: Value::Object(pair.reject),
            });
        }
        if !self.is_promise_capability_constructor(constructor)? {
            return Err(Stop::TYPE_ERROR);
        }
        self.charge(1)?;
        let executor = self.allocate_promise_callback(2)?;
        self.heap
            .write_promise_executor(executor, home, None, None)?;
        let result = self.construct(constructor, &[Value::Object(executor)])?;
        self.charge(1)?;
        let Some(PromiseCallback::Executor {
            home: captured_home,
            resolve,
            reject,
        }) = self.heap.promise_callback(executor)?
        else {
            return Err(invalid_code("missing Promise capability executor"));
        };
        if home != captured_home {
            return Err(invalid_code("invalid Promise capability executor realm"));
        }
        let resolve = self.read_promise_capture(resolve)?;
        let reject = self.read_promise_capture(reject)?;
        if !self.is_callable(&resolve)? || !self.is_callable(&reject)? {
            return Err(Stop::TYPE_ERROR);
        }
        Ok(Capability {
            result,
            resolve,
            reject,
        })
    }

    pub(super) fn is_promise_capability_constructor(
        &mut self,
        constructor: &Value,
    ) -> VmResult<bool> {
        match constructor {
            Value::Native(native) => {
                self.check_native(*native)?;
                Ok(match native {
                    Native::Promise
                    | Native::Map
                    | Native::Uint8Array
                    | Native::ErrorConstructor(_) => true,
                    Native::Intrinsic(_) | Native::AdditionalIntrinsic(_) => {
                        self.manifest_descriptor(native.manifest_id().expect("manifest intrinsic"))?
                            .construct
                            != manifest::Dispatch::Absent
                    }
                    _ => false,
                })
            }
            Value::Object(id) => {
                if self.checked_kind(*id)? != ObjectKind::Function {
                    return Ok(false);
                }
                if self.profile.has_promise_methods() {
                    return Ok(self.heap.is_compartment_constructor(*id)?
                        || self.heap.is_constructible_guest_function(*id)?);
                }
                if self.heap.resolver_slots(*id)?.is_some()
                    || self.heap.promise_callback(*id)?.is_some()
                {
                    return Ok(false);
                }
                if self.heap.is_compartment_constructor(*id)? {
                    return Ok(true);
                }
                let closure = self.read_closure(*id)?;
                let program = self.load_closure_program(closure.code)?;
                let function = program
                    .functions()
                    .get((closure.function - 1) as usize)
                    .ok_or_else(|| invalid_code("missing Promise capability constructor body"))?;
                Ok(!function.is_arrow && !function.is_async)
            }
            _ => Ok(false),
        }
    }

    fn allocate_promise_callback(&mut self, arity: u16) -> VmResult<ObjectId> {
        let id = self.heap.allocate(ObjectKind::Function)?;
        self.heap.define_function_metadata(id, Vec::new(), arity)?;
        Ok(id)
    }

    fn read_promise_capture(&mut self, id: Option<ValueId>) -> VmResult<Value> {
        match id {
            Some(id) => {
                let value = self.heap.promise_value(id)?;
                if value == Value::Undefined {
                    return Err(invalid_code("invalid undefined Promise executor capture"));
                }
                Ok(value)
            }
            None => Ok(Value::Undefined),
        }
    }

    fn capture_promise_argument(&mut self, value: &Value) -> VmResult<Option<ValueId>> {
        if *value == Value::Undefined {
            Ok(None)
        } else {
            self.preserve_promise_value(value).map(Some)
        }
    }

    pub(super) fn call_promise_callback(
        &mut self,
        function: ObjectId,
        callback: PromiseCallback,
        args: &[Value],
    ) -> VmResult<Value> {
        self.charge(1)?;
        let home = callback.home();
        let global = self.promise_job_global(home)?;
        if home.0 == self.frame.compartment {
            return self.perform_promise_callback(function, callback, args);
        }
        let frame = Frame::new(home.0, global, Value::Undefined, None, Vec::new());
        let caller = std::mem::replace(&mut self.frame, frame);
        let result = self.perform_promise_callback(function, callback, args);
        self.frame = caller;
        result
    }

    fn perform_promise_callback(
        &mut self,
        function: ObjectId,
        callback: PromiseCallback,
        args: &[Value],
    ) -> VmResult<Value> {
        match callback {
            PromiseCallback::Executor {
                home,
                resolve,
                reject,
            } => {
                if resolve.is_some() || reject.is_some() {
                    return Err(Stop::TYPE_ERROR);
                }
                let resolve = self.capture_promise_argument(argument(args, 0))?;
                let reject = self.capture_promise_argument(argument(args, 1))?;
                self.heap
                    .write_promise_executor(function, home, resolve, reject)?;
            }
            PromiseCallback::Element {
                home,
                aggregate: id,
                index,
            } => {
                let mut aggregate = self.heap.promise_aggregate(id)?;
                if aggregate.home != home || index >= aggregate.count {
                    return Err(invalid_code(
                        "invalid Promise resolve-element aggregate reference",
                    ));
                }
                let (expected, filled) = self.heap.promise_aggregate_slot(id, index)?;
                if expected != function {
                    return Err(invalid_code("invalid Promise resolve-element slot owner"));
                }
                if filled.is_some() {
                    return Ok(Value::Undefined);
                }
                if aggregate.remaining <= u32::from(aggregate.open) {
                    return Err(invalid_code(
                        "invalid Promise resolve-element outstanding count",
                    ));
                }
                let value = self.preserve_promise_value(argument(args, 0))?;
                aggregate.remaining -= 1;
                self.heap
                    .fill_promise_aggregate_slot(id, aggregate, index, function, value)?;
                return self.maybe_resolve_promise_aggregate(id, aggregate);
            }
        }
        Ok(Value::Undefined)
    }

    pub(in crate::vm) fn promise_static_resolve(
        &mut self,
        constructor: &Value,
        input: &Value,
    ) -> VmResult<Value> {
        if !matches!(constructor, Value::Object(_) | Value::Native(_)) {
            return Err(Stop::TYPE_ERROR);
        }
        if let Value::Object(object) = input {
            if self.checked_kind(*object)? == ObjectKind::Promise
                && self.promise_get(input, "constructor")? == *constructor
            {
                return Ok(input.clone());
            }
        }
        let capability = self.static_promise_capability(constructor)?;
        self.call(
            &Value::Undefined,
            &capability.resolve,
            std::slice::from_ref(input),
        )?;
        Ok(capability.result)
    }

    pub(in crate::vm) fn promise_static_reject(
        &mut self,
        constructor: &Value,
        reason: &Value,
    ) -> VmResult<Value> {
        let capability = self.static_promise_capability(constructor)?;
        self.call(
            &Value::Undefined,
            &capability.reject,
            std::slice::from_ref(reason),
        )?;
        Ok(capability.result)
    }

    pub(in crate::vm) fn promise_static_all(
        &mut self,
        constructor: &Value,
        iterable: &Value,
    ) -> VmResult<Value> {
        let capability = self.static_promise_capability(constructor)?;
        if let Err(stop) = self.perform_promise_all(constructor, iterable, &capability) {
            let reason = self.guest_throw(stop)?;
            self.call(&Value::Undefined, &capability.reject, &[reason])?;
        }
        Ok(capability.result)
    }

    fn perform_promise_all(
        &mut self,
        constructor: &Value,
        iterable: &Value,
        capability: &Capability,
    ) -> VmResult<()> {
        let resolve = self.promise_get(constructor, "resolve")?;
        if !self.is_callable(&resolve)? {
            return Err(Stop::TYPE_ERROR);
        }
        let mut iterator = self.get_iterator(iterable)?;
        self.charge(1)?;
        let id = self.fresh_promise_identity()?;
        let aggregate = Aggregate {
            home: CompartmentId(self.frame.compartment),
            resolve: self.preserve_promise_value(&capability.resolve)?,
            count: 0,
            remaining: 1,
            open: true,
        };
        self.heap.write_promise_aggregate(id, aggregate)?;
        while let Some(next) = self.iterator_step_value(&mut iterator)? {
            if let Err(stop) =
                self.append_promise_element(id, constructor, &resolve, next, capability)
            {
                return self.iterator_close(&mut iterator, Err(stop));
            }
        }
        self.charge(1)?;
        let mut aggregate = self.heap.promise_aggregate(id)?;
        if !aggregate.open {
            return Err(invalid_code("Promise aggregate enumeration already closed"));
        }
        aggregate.open = false;
        aggregate.remaining -= 1;
        self.heap.write_promise_aggregate(id, aggregate)?;
        self.maybe_resolve_promise_aggregate(id, aggregate)?;
        Ok(())
    }

    fn append_promise_element(
        &mut self,
        id: u64,
        constructor: &Value,
        resolve: &Value,
        next: Value,
        capability: &Capability,
    ) -> VmResult<()> {
        self.charge(1)?;
        let mut aggregate = self.heap.promise_aggregate(id)?;
        if !aggregate.open {
            return Err(invalid_code("cannot extend closed Promise aggregate"));
        }
        let index = aggregate.count;
        if index == MAX_AGGREGATE_ELEMENTS {
            return Err(Stop::Resource("promise-all-elements"));
        }
        aggregate.count += 1;
        aggregate.remaining += 1;
        let callback = self.allocate_promise_callback(1)?;
        self.heap
            .append_promise_aggregate_element(id, aggregate, index, callback)?;
        let next = self.call(constructor, resolve, &[next])?;
        let then = self.promise_get(&next, "then")?;
        self.call(
            &next,
            &then,
            &[Value::Object(callback), capability.reject.clone()],
        )?;
        Ok(())
    }

    fn maybe_resolve_promise_aggregate(
        &mut self,
        id: u64,
        aggregate: Aggregate,
    ) -> VmResult<Value> {
        if aggregate.remaining != 0 {
            return Ok(Value::Undefined);
        }
        self.charge(1)?;
        let resolve = self
            .heap
            .promise_callable(CallableId(aggregate.resolve.0))?;
        let array = self.heap.allocate_array(aggregate.count)?;
        for index in 0..aggregate.count {
            self.charge(1)?;
            let (callback, value) = self.heap.promise_aggregate_slot(id, index)?;
            let Some(PromiseCallback::Element {
                home,
                aggregate: owner,
                index: slot_index,
            }) = self.heap.promise_callback(callback)?
            else {
                return Err(invalid_code(
                    "missing filled Promise resolve-element callback",
                ));
            };
            if home != aggregate.home || owner != id || slot_index != index {
                return Err(invalid_code("invalid filled Promise aggregate slot owner"));
            }
            let value = value.ok_or_else(|| invalid_code("unfilled Promise aggregate slot"))?;
            let value = self.heap.promise_value(value)?;
            if let Value::String(units) = &value {
                self.charge_units(units.len())?;
            }
            self.heap
                .set_property(array, &key_units(&index.to_string()), &value)?;
        }
        self.call(&Value::Undefined, &resolve, &[Value::Object(array)])
    }
}
