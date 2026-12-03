//! Promise.allSettled and Promise.any with persistent element functions.

use pigiron_promise_jobs::CompartmentId;

use crate::{
    heap::{
        promise_aggregate::MAX_AGGREGATE_ELEMENTS,
        promise_combinators::{Aggregate, Element, Kind, Phase, Role, Slot},
        ErrorKind, ObjectId, ObjectKind, Value,
    },
    store::StoreGroup,
};

use super::{
    invalid_code, iterators::is_guest_throw, key_units, promise_aggregate::Capability, Frame, Stop,
    Vm, VmResult,
};

impl<G: StoreGroup> Vm<'_, G> {
    pub(in crate::vm) fn promise_static_combinator(
        &mut self,
        kind: Kind,
        constructor: &Value,
        iterable: &Value,
    ) -> VmResult<Value> {
        let capability = self.static_promise_capability(constructor)?;
        if let Err(stop) = self.enumerate_combinator(kind, constructor, iterable, &capability) {
            let reason = self.guest_throw(stop)?;
            self.call(&Value::Undefined, &capability.reject, &[reason])?;
        }
        Ok(capability.result)
    }

    fn enumerate_combinator(
        &mut self,
        kind: Kind,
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
            kind,
            home: CompartmentId(self.frame.compartment),
            result: self.preserve_promise_value(&capability.result)?,
            resolve: self.preserve_promise_value(&capability.resolve)?,
            reject: self.preserve_promise_value(&capability.reject)?,
            admitted: 0,
            armed: 0,
            remaining: 1,
            phase: Phase::Enumerating,
        };
        self.heap.write_combinator_aggregate(id, aggregate)?;

        loop {
            let iteration = match self.iterator_step_value(&mut iterator) {
                Ok(Some(next)) => {
                    self.append_combinator_slot(id, constructor, &resolve, next, capability)
                }
                Ok(None) => break,
                Err(stop) => Err(stop),
            };
            if let Err(stop) = iteration {
                if !is_guest_throw(&stop) {
                    return Err(stop);
                }
                self.seal_combinator(id, Phase::Abandoned)?;
                return self.iterator_close(&mut iterator, Err(stop));
            }
        }

        let aggregate = self.seal_combinator(id, Phase::Exhausted)?;
        if aggregate.remaining == 0 {
            let result = self.materialize_combinator(id, aggregate)?;
            match kind {
                Kind::AllSettled => {
                    self.call(&Value::Undefined, &capability.resolve, &[result])?;
                }
                Kind::Any => return Err(Stop::Throw(result)),
            }
        }
        Ok(())
    }

    fn read_enumerating_combinator(&mut self, id: u64) -> VmResult<Aggregate> {
        let aggregate = self.heap.combinator_aggregate(id)?;
        if aggregate.phase != Phase::Enumerating {
            return Err(invalid_code("Promise combinator enumeration is closed"));
        }
        Ok(aggregate)
    }

    fn seal_combinator(&mut self, id: u64, phase: Phase) -> VmResult<Aggregate> {
        self.charge(1)?;
        let mut aggregate = self.read_enumerating_combinator(id)?;
        if phase == Phase::Exhausted {
            aggregate.remaining -= 1;
        }
        aggregate.phase = phase;
        self.heap.write_combinator_aggregate(id, aggregate)?;
        Ok(aggregate)
    }

    fn append_combinator_slot(
        &mut self,
        id: u64,
        constructor: &Value,
        resolve: &Value,
        next: Value,
        capability: &Capability,
    ) -> VmResult<()> {
        self.charge(1)?;
        let mut aggregate = self.read_enumerating_combinator(id)?;
        let index = aggregate.admitted;
        if index != aggregate.armed {
            return Err(invalid_code("unarmed Promise combinator append"));
        }
        if index == MAX_AGGREGATE_ELEMENTS {
            return Err(Stop::Resource("promise-combinator-elements"));
        }
        aggregate.admitted = index
            .checked_add(1)
            .ok_or_else(|| invalid_code("Promise combinator admitted count overflow"))?;
        self.heap
            .write_combinator_slot(id, aggregate, index, Slot::default())?;

        let next = self.call(constructor, resolve, &[next])?;
        let element = |role| Element {
            role,
            home: aggregate.home,
            aggregate: id,
            index,
        };
        let (fulfill, reject_role) = match aggregate.kind {
            Kind::AllSettled => (
                Some(self.capture_combinator_element(element(Role::Fulfill))?),
                Role::Reject,
            ),
            Kind::Any => (None, Role::AnyReject),
        };
        let reject = self.capture_combinator_element(element(reject_role))?;

        self.charge(1)?;
        // Resolve may have called earlier elements. Keep its count updates.
        let mut aggregate = self.read_enumerating_combinator(id)?;
        if aggregate.armed != index
            || self.heap.combinator_slot(id, aggregate, index)? != Slot::default()
        {
            return Err(invalid_code("invalid Promise combinator arm transition"));
        }
        aggregate.armed = aggregate.admitted;
        aggregate.remaining = aggregate
            .remaining
            .checked_add(1)
            .ok_or_else(|| invalid_code("Promise combinator remaining count overflow"))?;
        let slot = Slot {
            fulfill,
            reject: Some(reject),
            filled: None,
        };
        self.heap
            .write_combinator_slot(id, aggregate, index, slot)?;

        let fulfill = fulfill.map_or_else(|| capability.resolve.clone(), Value::Object);
        let then = self.promise_get(&next, "then")?;
        self.call(&next, &then, &[fulfill, Value::Object(reject)])?;
        Ok(())
    }

    fn capture_combinator_element(&mut self, element: Element) -> VmResult<ObjectId> {
        self.charge(1)?;
        Ok(self.heap.allocate_combinator_element(element)?)
    }

    pub(super) fn call_promise_combinator_element(
        &mut self,
        function: ObjectId,
        input: &Value,
    ) -> VmResult<Value> {
        self.charge(1)?;
        let element = self.heap.combinator_element(function)?;
        let global = self.promise_job_global(element.home)?;
        let aggregate = self.heap.combinator_aggregate(element.aggregate)?;
        if element.home != aggregate.home || element.index >= aggregate.armed {
            return Err(invalid_code(
                "invalid Promise combinator aggregate reference",
            ));
        }
        let slot = self
            .heap
            .combinator_slot(element.aggregate, aggregate, element.index)?;
        if slot.owner(aggregate.kind, element.role) != Some(function) {
            return Err(invalid_code("invalid Promise combinator element owner"));
        }
        let result = self.read_promise_value(aggregate.result)?;
        let resolve = self.read_promise_value(aggregate.resolve)?;
        let reject = self.read_promise_value(aggregate.reject)?;
        if !matches!(result, Value::Object(_) | Value::Native(_))
            || !self.is_callable(&resolve)?
            || !self.is_callable(&reject)?
        {
            return Err(invalid_code("invalid Promise combinator capability"));
        }
        if slot.filled.is_some() {
            return Ok(Value::Undefined);
        }

        let resolver = match aggregate.kind {
            Kind::AllSettled => resolve,
            Kind::Any => reject,
        };
        if self.frame.compartment == element.home.0 {
            return self.fill_combinator_element(element, aggregate, slot, input, &resolver);
        }
        let frame = Frame::new(element.home.0, global, Value::Undefined, None, Vec::new());
        let caller = std::mem::replace(&mut self.frame, frame);
        let result = self.fill_combinator_element(element, aggregate, slot, input, &resolver);
        self.frame = caller;
        result
    }

    fn fill_combinator_element(
        &mut self,
        element: Element,
        mut aggregate: Aggregate,
        mut slot: Slot,
        input: &Value,
        resolver: &Value,
    ) -> VmResult<Value> {
        let captured = match element.role {
            Role::Fulfill | Role::Reject => {
                let snapshot = self.combinator_snapshot(element.role, input)?;
                self.preserve_promise_value(&snapshot)?
            }
            Role::AnyReject => self.preserve_promise_value(input)?,
        };
        // The addressed slot was validated as unfilled with a count above the sentinel.
        aggregate.remaining -= 1;
        slot.filled = Some(captured);
        self.heap
            .write_combinator_slot(element.aggregate, aggregate, element.index, slot)?;
        if aggregate.remaining == 0 {
            let result = self.materialize_combinator(element.aggregate, aggregate)?;
            return self.call(&Value::Undefined, resolver, &[result]);
        }
        Ok(Value::Undefined)
    }

    fn combinator_snapshot(&mut self, role: Role, input: &Value) -> VmResult<Value> {
        self.charge(1)?;
        let snapshot = self.heap.allocate(ObjectKind::Ordinary)?;
        let (status, name) = if role == Role::Fulfill {
            ("fulfilled", "value")
        } else {
            ("rejected", "reason")
        };
        self.charge(1)?;
        self.define_combinator_property(snapshot, "status", &Value::from(status), true)?;
        self.charge(1)?;
        if let Value::String(units) = input {
            self.charge_units(units.len())?;
        }
        self.define_combinator_property(snapshot, name, input, true)?;
        Ok(Value::Object(snapshot))
    }

    fn materialize_combinator(&mut self, id: u64, aggregate: Aggregate) -> VmResult<Value> {
        let error = if aggregate.kind == Kind::Any {
            self.charge(1)?;
            Some(
                self.heap
                    .allocate(ObjectKind::Error(ErrorKind::AggregateError))?,
            )
        } else {
            None
        };
        self.charge(1)?;
        let array = self.heap.allocate_array(aggregate.admitted)?;
        for index in 0..aggregate.admitted {
            self.charge(1)?;
            let slot = self.heap.combinator_slot(id, aggregate, index)?;
            self.heap
                .validate_combinator_slot_payloads(id, aggregate, index, slot)?;
            let filled = slot
                .filled
                .ok_or_else(|| invalid_code("unfilled Promise combinator result slot"))?;
            let value = self.heap.combinator_filled_value(aggregate.kind, filled)?;
            if let Value::String(units) = &value {
                self.charge_units(units.len())?;
            }
            self.define_combinator_property(array, &index.to_string(), &value, true)?;
        }
        let result = Value::Object(array);
        if let Some(error) = error {
            self.charge(1)?;
            self.define_combinator_property(error, "errors", &result, false)?;
            return Ok(Value::Object(error));
        }
        Ok(result)
    }

    fn define_combinator_property(
        &mut self,
        object: ObjectId,
        name: &str,
        value: &Value,
        enumerable: bool,
    ) -> VmResult<()> {
        if !self.heap.define_data_property(
            object,
            &key_units(name),
            value,
            true,
            enumerable,
            true,
        )? {
            return Err(invalid_code(
                "cannot define fresh Promise combinator property",
            ));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        compiler::ScriptProfile,
        heap::Heap,
        program_wire::{compile_artifact_for_profile, install_for_profile},
        store::{memory::MemoryGroup, MemoryStore, Store},
        vm::{
            compartment_global, create_promise_combinators_compartment, evaluate_delivery,
            promises::ActiveScript, DeliveryProgress, FuelAccounting,
        },
    };

    const PROFILE: ScriptProfile = ScriptProfile::PromiseCombinators;
    const BUDGET: u64 = 100_000;

    fn with_vm(seed: &str, test: impl FnOnce(&mut Vm<'_, MemoryGroup<'_>>)) {
        let store = MemoryStore::new();
        let mut group = store.begin(None).unwrap();
        create_promise_combinators_compartment(&mut group, 1, &[]).unwrap();
        let artifact = compile_artifact_for_profile(seed, PROFILE).unwrap();
        install_for_profile(&mut group, 1, &artifact, PROFILE).unwrap();
        assert!(matches!(
            evaluate_delivery(&mut group, 1, seed, BUDGET).unwrap(),
            (DeliveryProgress::Quiescent { .. }, Some(Ok(_)))
        ));
        let global = compartment_global(&mut group, 1).unwrap().unwrap();
        group.begin_delivery().unwrap();
        let mut vm = Vm {
            heap: Heap::new(&mut group),
            frame: Frame::new(1, global, Value::Object(global), None, Vec::new()),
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
                consumed: 0,
                remaining: BUDGET,
            },
            profile: PROFILE,
            script_association: ActiveScript::Unbound {
                code: [0; 32],
                compartment: 1,
            },
            output_records: 0,
            output_bytes: 0,
        };
        test(&mut vm);
        vm.heap.group().discard_delivery().unwrap();
    }

    fn global(vm: &mut Vm<'_, MemoryGroup<'_>>, name: &str) -> Value {
        vm.get_property(&Value::Object(vm.frame.global), &key_units(name))
            .unwrap()
    }

    #[test]
    fn registry_work_deltas_after_iterator_acquisition() {
        with_vm(
            r#"
            var noop = Object.getPrototypeOf(function () {});
            var empty = [], single = [0], payload = 42, slot = 0;
            var thenable = { then: function (yes, no) {
                if (slot === 0) yes(payload);
                else no(payload);
            }};
            function C(executor) { executor(noop, noop); }
            C.resolve = function () { return thenable; };
            "#,
            |vm| {
                let c = global(vm, "C");
                let empty = global(vm, "empty");
                let single = global(vm, "single");
                let noop = global(vm, "noop");
                for (kind, iterable, which, long, expected) in [
                    (Kind::AllSettled, &empty, 0, false, 6),
                    (Kind::Any, &empty, 1, false, 8),
                    (Kind::AllSettled, &single, 0, false, 17),
                    (Kind::Any, &single, 1, false, 15),
                    (Kind::Any, &single, 1, true, 19),
                ] {
                    vm.set_property(
                        &Value::Object(vm.frame.global),
                        &key_units("slot"),
                        &Value::Number(f64::from(which)),
                    )
                    .unwrap();
                    vm.set_property(
                        &Value::Object(vm.frame.global),
                        &key_units("payload"),
                        &if long {
                            Value::from("x".repeat(65).as_str())
                        } else {
                            Value::Number(42.0)
                        },
                    )
                    .unwrap();

                    let start = vm.fuel.consumed;
                    vm.promise_static_combinator(kind, &c, iterable).unwrap();
                    let total = vm.fuel.consumed - start;

                    // Substitute an ordinary native call for element invocation, and omit
                    // the extra Invoke Get debit while retaining ordinary property work.
                    let start = vm.fuel.consumed;
                    vm.static_promise_capability(&c).unwrap();
                    let resolve = vm.promise_get(&c, "resolve").unwrap();
                    let mut iterator = vm.get_iterator(iterable).unwrap();
                    while let Some(input) = vm.iterator_step_value(&mut iterator).unwrap() {
                        let receiver = vm.call(&c, &resolve, &[input]).unwrap();
                        let then = vm
                            .get_property_with_edges(&receiver, &key_units("then"), true)
                            .unwrap();
                        vm.call(&receiver, &then, &[noop.clone(), noop.clone()])
                            .unwrap();
                    }
                    vm.call(&Value::Undefined, &noop, &[Value::Undefined])
                        .unwrap();
                    let inherited = vm.fuel.consumed - start;
                    assert_eq!(total - inherited, expected, "{kind:?}, {long}");
                }
            },
        );
    }

    #[test]
    fn duplicate_element_tariff_before_and_after_materialization() {
        with_vm(
            r#"
            var noop = Object.getPrototypeOf(function () {});
            var wait = [], results;
            function C(executor) { executor(function (v) { results = v; }, noop); }
            C.resolve = function (i) {
                return { then: function (yes, no) { wait[i] = [yes, no]; }};
            };
            Promise.allSettled.call(C, [0, 1]);
            var first = wait[0][0], duplicate = wait[0][1], last = wait[1][0];
            first();
            "#,
            |vm| {
                let duplicate = global(vm, "duplicate");
                let last = global(vm, "last");
                for after_materialization in [false, true] {
                    if after_materialization {
                        vm.call(&Value::Undefined, &last, &[]).unwrap();
                    }
                    let start = vm.fuel.consumed;
                    assert_eq!(
                        vm.call(&Value::Null, &duplicate, &[Value::Number(12.0)])
                            .unwrap(),
                        Value::Undefined
                    );
                    assert_eq!(vm.fuel.consumed - start, 2);
                }
            },
        );
    }
}
