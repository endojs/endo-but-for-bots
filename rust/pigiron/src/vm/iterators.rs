//! Shared synchronous iterator protocol operations.

use super::{
    key_units, realm::PropertyKey, values::truthy, GuestError, ObjectKind, Stop, StoreGroup, Value,
    Vm, VmResult,
};

pub(super) struct IteratorRecord {
    pub iterator: Value,
    pub next: Value,
    pub done: bool,
}

pub(super) fn is_guest_throw(stop: &Stop) -> bool {
    matches!(
        stop,
        Stop::Throw(_)
            | Stop::Abrupt(
                GuestError::TypeError
                    | GuestError::ReferenceError
                    | GuestError::RangeError
                    | GuestError::SyntaxError
            )
    )
}

pub(super) fn require_object(value: &Value) -> VmResult<()> {
    if !matches!(value, Value::Object(_) | Value::Native(_)) {
        return Err(Stop::TYPE_ERROR);
    }
    Ok(())
}

impl<G: StoreGroup> Vm<'_, G> {
    pub(super) fn iterator_pair(&mut self, key: &Value, value: &Value) -> VmResult<Value> {
        self.charge(1)?;
        let pair = self.heap.allocate_array(2)?;
        self.charge(1)?;
        self.write_iterator_data(pair, "0", key)?;
        self.charge(1)?;
        self.write_iterator_data(pair, "1", value)?;
        Ok(Value::Object(pair))
    }

    pub(super) fn iterator_result(&mut self, value: Value, done: bool) -> VmResult<Value> {
        self.charge(1)?;
        let object = self.heap.allocate(ObjectKind::Ordinary)?;
        self.charge(1)?;
        self.write_iterator_data(object, "value", &value)?;
        self.charge(1)?;
        self.heap
            .set_property(object, &key_units("done"), &Value::Bool(done))?;
        Ok(Value::Object(object))
    }

    fn write_iterator_data(
        &mut self,
        id: crate::heap::ObjectId,
        name: &str,
        value: &Value,
    ) -> VmResult<()> {
        let units = key_units(name);
        if matches!(value, Value::BigInt(_)) {
            let key = PropertyKey::String(units);
            self.meter_bigint_property_write(&key, value, true, true, true)?;
            let PropertyKey::String(units) = key else {
                unreachable!()
            };
            self.heap.set_property(id, &units, value)?;
        } else {
            self.heap.set_property(id, &units, value)?;
        }
        Ok(())
    }

    pub(super) fn iterator_get_method(
        &mut self,
        receiver: &Value,
        key: &PropertyKey,
    ) -> VmResult<Option<Value>> {
        let method = self.iterator_get(receiver, key)?;
        if matches!(method, Value::Undefined | Value::Null) {
            return Ok(None);
        }
        if !self.is_callable(&method)? {
            return Err(Stop::TYPE_ERROR);
        }
        Ok(Some(method))
    }

    pub(super) fn iterator_get(&mut self, receiver: &Value, key: &PropertyKey) -> VmResult<Value> {
        self.charge(1)?;
        self.get_binding_property(receiver, key, true)
    }

    pub(super) fn get_iterator(&mut self, iterable: &Value) -> VmResult<IteratorRecord> {
        self.charge(1)?;
        let method = self
            .iterator_get_method(iterable, &self.well_known_key("iterator")?)?
            .ok_or(Stop::TYPE_ERROR)?;
        let iterator = self.call(iterable, &method, &[])?;
        self.get_iterator_direct(iterator)
    }

    pub(super) fn get_iterator_direct(&mut self, iterator: Value) -> VmResult<IteratorRecord> {
        require_object(&iterator)?;
        let next = self.iterator_get(&iterator, &PropertyKey::from("next"))?;
        Ok(IteratorRecord {
            iterator,
            next,
            done: false,
        })
    }

    pub(super) fn iterator_step_value(
        &mut self,
        record: &mut IteratorRecord,
    ) -> VmResult<Option<Value>> {
        self.iterator_step(record, true)
    }

    pub(super) fn iterator_step(
        &mut self,
        record: &mut IteratorRecord,
        read_value: bool,
    ) -> VmResult<Option<Value>> {
        if record.done {
            return Ok(None);
        }
        self.charge(1)?;
        let step = (|| {
            let result = self.call(&record.iterator, &record.next, &[])?;
            require_object(&result)?;
            let done = self.iterator_get(&result, &PropertyKey::from("done"))?;
            if truthy(&done) {
                return Ok(None);
            }
            if read_value {
                self.iterator_get(&result, &PropertyKey::from("value"))
                    .map(Some)
            } else {
                Ok(Some(Value::Undefined))
            }
        })();
        if matches!(&step, Ok(None)) || step.as_ref().is_err_and(is_guest_throw) {
            record.done = true;
        }
        step
    }

    pub(super) fn iterator_close<T>(
        &mut self,
        record: &mut IteratorRecord,
        completion: VmResult<T>,
    ) -> VmResult<T> {
        if record.done || completion.as_ref().is_err_and(|stop| !is_guest_throw(stop)) {
            return completion;
        }
        self.charge(1)?;
        record.done = true;
        let result = (|| {
            if let Some(method) =
                self.iterator_get_method(&record.iterator, &PropertyKey::from("return"))?
            {
                let value = self.call(&record.iterator, &method, &[])?;
                require_object(&value)?;
            }
            Ok(())
        })();
        if let Err(stop) = result {
            if !is_guest_throw(&stop) || completion.is_ok() {
                return Err(stop);
            }
        }
        completion
    }
}
