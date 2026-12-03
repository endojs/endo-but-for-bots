//! Native Set construction, membership and live iteration.

use super::{is_object, ObjectKind, PropertyKey, Stop, StoreGroup, Value, Vm, VmResult};
use crate::heap::{SetData, SetIterationKind, SetIteratorCursor, SetValueKey};

pub(super) enum SetPointOperation {
    Add,
    Delete,
    Has,
}

impl<G: StoreGroup> Vm<'_, G> {
    pub(super) fn construct_set(
        &mut self,
        new_target: Option<&Value>,
        iterable: &Value,
    ) -> VmResult<Value> {
        self.charge(1)?;
        let new_target = new_target.ok_or(Stop::TYPE_ERROR)?;
        self.charge(1)?;
        let prototype =
            self.get_binding_property(new_target, &PropertyKey::from("prototype"), true)?;
        self.charge(1)?;
        let id = self.heap.allocate(ObjectKind::Set)?;
        if is_object(&prototype) && prototype != self.realm_intrinsic("Set.prototype") {
            if self.distinct_native_target(&self.realm_intrinsic("Set"), new_target) {
                self.charge(1)?;
            }
            self.write_binding_prototype(id, &prototype)?;
        }
        let set = Value::Object(id);

        if matches!(iterable, Value::Undefined | Value::Null) {
            return Ok(set);
        }
        self.charge(1)?;
        let adder = self.iterator_get(&set, &PropertyKey::from("add"))?;
        if !self.is_callable(&adder)? {
            return Err(Stop::TYPE_ERROR);
        }
        self.charge(1)?;
        let mut iterator = self.get_iterator(iterable)?;
        loop {
            self.charge(1)?;
            let Some(value) = self.iterator_step_value(&mut iterator)? else {
                return Ok(set);
            };
            self.charge(1)?;
            if let Err(stop) = self.call(&set, &adder, &[value]) {
                return self.iterator_close(&mut iterator, Err(stop));
            }
        }
    }

    pub(super) fn set_receiver(&mut self, receiver: &Value) -> VmResult<SetData> {
        self.charge(1)?;
        let Value::Object(id) = receiver else {
            return Err(Stop::TYPE_ERROR);
        };
        self.heap.set_data(*id)?.ok_or(Stop::TYPE_ERROR)
    }

    pub(super) fn set_point(
        &mut self,
        receiver: &Value,
        element: &Value,
        operation: SetPointOperation,
    ) -> VmResult<Value> {
        let set = self.set_receiver(receiver)?;
        let units = match element {
            Value::String(units) => (units.len() as u64).div_ceil(16),
            _ => 0,
        };
        self.charge(1 + units)?;
        if let Value::BigInt(bytes) = element {
            self.charge_bigint_width(bytes)?;
        }
        let key = SetValueKey::encode(element);
        if let Value::DynamicSymbol(symbol) = element {
            self.validate_dynamic_symbol(*symbol)?;
        }
        self.charge(match operation {
            SetPointOperation::Has => 2,
            SetPointOperation::Add | SetPointOperation::Delete => 4,
        })?;
        let fuel = &mut self.fuel;
        let mut debit = |work| Self::debit(fuel, work).is_ok();
        match operation {
            SetPointOperation::Add => {
                self.heap.set_add_data(set, key, &mut debit)?;
                Ok(receiver.clone())
            }
            SetPointOperation::Delete => Ok(Value::Bool(
                self.heap.set_delete_data(set, &key, &mut debit)?,
            )),
            SetPointOperation::Has => {
                Ok(Value::Bool(self.heap.set_has_data(set, &key, &mut debit)?))
            }
        }
    }

    pub(super) fn set_size(&mut self, receiver: &Value) -> VmResult<Value> {
        let set = self.set_receiver(receiver)?;
        Ok(Value::Number(set.size() as f64))
    }

    pub(super) fn clear_set(&mut self, receiver: &Value) -> VmResult<Value> {
        let set = self.set_receiver(receiver)?;
        self.charge(set.size())?;
        self.heap.set_clear_data(set)?;
        Ok(Value::Undefined)
    }

    pub(super) fn create_set_iterator(
        &mut self,
        receiver: &Value,
        kind: SetIterationKind,
    ) -> VmResult<Value> {
        let set = self.set_receiver(receiver)?;
        self.charge(1)?;
        Ok(Value::Object(
            self.heap.allocate_set_iterator(kind, set.id())?,
        ))
    }

    pub(super) fn set_iterator_next(&mut self, receiver: &Value) -> VmResult<Value> {
        self.charge(1)?;
        let Value::Object(id) = receiver else {
            return Err(Stop::TYPE_ERROR);
        };
        let kind = self.heap.set_iterator_kind(*id)?.ok_or(Stop::TYPE_ERROR)?;
        let Some(mut cursor) = self.heap.set_iterator_cursor(*id)? else {
            return self.iterator_result(Value::Undefined, true);
        };
        let Some(element) = self.set_iteration_step(&mut cursor)? else {
            self.heap.advance_set_iterator(*id, None)?;
            return self.iterator_result(Value::Undefined, true);
        };

        self.heap.advance_set_iterator(*id, Some(cursor))?;
        let value = match kind {
            SetIterationKind::Value => element,
            SetIterationKind::Entry => self.iterator_pair(&element, &element)?,
        };
        self.iterator_result(value, false)
    }

    pub(super) fn set_for_each(
        &mut self,
        receiver: &Value,
        callback: &Value,
        this_arg: &Value,
    ) -> VmResult<Value> {
        let set = self.set_receiver(receiver)?.id();
        if !self.is_callable(callback)? {
            return Err(Stop::TYPE_ERROR);
        }
        let mut cursor = SetIteratorCursor { set, next: 0 };
        loop {
            self.charge(1)?;
            let Some(element) = self.set_iteration_step(&mut cursor)? else {
                return Ok(Value::Undefined);
            };
            self.charge(1)?;
            self.call(
                this_arg,
                callback,
                &[element.clone(), element, Value::Object(set)],
            )?;
        }
    }

    fn set_iteration_step(&mut self, cursor: &mut SetIteratorCursor) -> VmResult<Option<Value>> {
        let Some(position) = self.heap.set_successor(cursor.set, cursor.next)? else {
            return Ok(None);
        };
        self.charge(1)?;
        let fuel = &mut self.fuel;
        let record = self
            .heap
            .metered_set_order_value(position, &mut |work| Self::debit(fuel, work).is_ok())?;
        self.charge_units(record.string_units())?;
        let element = record.decode()?;
        if let Value::DynamicSymbol(symbol) = element {
            self.validate_dynamic_symbol(symbol)?;
        }
        // A validated ordinal is strictly below the Set's allocation frontier.
        cursor.next = position.ordinal + 1;
        Ok(Some(element))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        heap::Heap,
        program_wire::{compile_artifact_for_profile, install_for_profile, resolve_for_profile},
        store::{MemoryStore, Store},
        vm::{
            compartment_global, create_durable_set_compartment, evaluate_delivery, key_units,
            promises::ActiveScript, Frame, FuelAccounting, ScriptProfile,
        },
    };

    const PROFILE: ScriptProfile = ScriptProfile::DurableSet;
    const BUDGET: u64 = 100_000;

    const SEED: &str = "
        var state = { log: '', count: 0 };
        var sentinel = {};
        var target = (function() {}).bind(null);
        var boundSet = Set.bind(null);
        var mode = 0;
        var proto = Object.create(Set.prototype);
        Object.defineProperty(target, 'prototype', { get() {
            state.log += 'P';
            if (mode === 5) throw sentinel;
            return mode === 6 ? null : proto;
        } });
        Object.defineProperty(proto, 'add', { configurable: true, get() {
            state.log += 'G';
            if (mode === 4) return 0;
            return function(value) {
                state.log += 'A';
                Object.defineProperty(proto, 'add', {
                    configurable: true,
                    get() { throw 'read add again'; }
                });
                if (mode === 1 || mode === 2) throw sentinel;
                Set.prototype.add.call(this, value);
                return null;
            };
        } });
        var iterable = { [Symbol.iterator]() {
            state.log += 'I';
            return {
                next() {
                    state.log += 'N';
                    state.count++;
                    return { value: 4, done: state.count > 2 };
                },
                get return() {
                    state.log += 'R';
                    if (mode === 1) throw 'return getter';
                    return function() {
                        state.log += 'C';
                        throw 'return call';
                    };
                }
            };
        } };
        void 0;
    ";

    fn with_seed(mode: u8, budget: u64, input: bool) -> (String, u64, bool) {
        let store = MemoryStore::new();
        let mut group = store.begin(None).unwrap();
        create_durable_set_compartment(&mut group, 1, &[]).unwrap();
        let select = format!("mode = {mode};");
        for source in [SEED, &select] {
            let artifact = compile_artifact_for_profile(source, PROFILE).unwrap();
            install_for_profile(&mut group, 1, &artifact, PROFILE).unwrap();
            assert!(matches!(
                evaluate_delivery(&mut group, 1, source, BUDGET).unwrap(),
                (crate::vm::DeliveryProgress::Quiescent { .. }, Some(Ok(_)))
            ));
        }
        let global = compartment_global(&mut group, 1).unwrap().unwrap();
        let program = resolve_for_profile(&mut group, 1, SEED, PROFILE).unwrap();
        let identity = program.identity().unwrap();
        let global_value = Value::Object(global);
        group.begin_delivery().unwrap();
        let mut vm = Vm {
            heap: Heap::new(&mut group),
            frame: Frame::new(1, global, global_value.clone(), Some(identity), Vec::new()),
            call_depth: 0,
            private_live_owners: Default::default(),
            active_array_iterators: Vec::new(),
            executing_generators: Vec::new(),
            aggregate_error_list: Default::default(),
            reflect_list: Default::default(),
            descriptor_keys: Default::default(),
            json_usage: Default::default(),
            code_cache: Default::default(),
            meter_artifact_loads: false,
            fuel: FuelAccounting {
                schedule: PROFILE.schedule(),
                initial: BUDGET,
                remaining: BUDGET,
                consumed: 0,
            },
            profile: PROFILE,
            script_association: ActiveScript::Unbound {
                code: identity,
                compartment: 1,
            },
            output_records: 0,
            output_bytes: 0,
        };
        let [callee, target, iterable, state, sentinel, prototype] = [
            "boundSet", "target", "iterable", "state", "sentinel", "proto",
        ]
        .map(|name| vm.get_property(&global_value, &key_units(name)).unwrap());
        assert!(vm.is_constructor(&target).unwrap());

        vm.fuel.initial = budget;
        vm.fuel.remaining = budget;
        vm.fuel.consumed = 0;
        let args = if input { &[iterable][..] } else { &[] };
        let result = vm.construct_with_new_target(&callee, &target, args);
        let consumed = vm.fuel.consumed;

        if matches!(result, Err(Stop::Fuel)) {
            vm.heap.group().discard_delivery().unwrap();
            return (String::new(), consumed, true);
        }
        vm.fuel.initial = BUDGET;
        vm.fuel.remaining = BUDGET;
        vm.fuel.consumed = 0;
        match mode {
            1 | 2 | 5 => assert!(matches!(result, Err(Stop::Throw(value)) if value == sentinel)),
            4 if input => assert!(matches!(
                result,
                Err(Stop::Abrupt(crate::vm::GuestError::TypeError))
            )),
            _ => {
                let set = result.unwrap();
                let expected = if mode == 6 {
                    vm.realm_intrinsic("Set.prototype")
                } else {
                    prototype
                };
                assert_eq!(vm.binding_prototype(&set).unwrap(), expected);
                let Value::Object(id) = set else {
                    panic!("expected Set")
                };
                assert_eq!(vm.heap.set_size(id).unwrap(), u64::from(input));
            }
        }
        let log = vm.get_property(&state, &key_units("log")).unwrap();
        vm.heap.group().finish_delivery().unwrap();
        let Value::String(log) = log else {
            panic!("expected trace")
        };
        (String::from_utf16(&log).unwrap(), consumed, false)
    }

    #[test]
    fn constructor_captures_adder_and_preserves_close_precedence() {
        for (mode, input, expected) in [
            (0, true, "PGINANAN"),
            (1, true, "PGINAR"),
            (2, true, "PGINARC"),
            (4, true, "PG"),
            (4, false, "P"),
            (5, true, "P"),
            (6, true, "PINNN"),
        ] {
            let (log, consumed, exhausted) = with_seed(mode, BUDGET, input);
            assert_eq!(log, expected);
            assert!(!exhausted);
            assert!(with_seed(mode, consumed - 1, input).2);
            assert_eq!(with_seed(mode, consumed, input), (log, consumed, false));
        }
    }
}
