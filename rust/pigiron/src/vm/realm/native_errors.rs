//! Profile 26 Error construction and trusted inspection of thrown Error objects.

use crate::{
    heap::{encoded_value_width, ErrorKind, ObjectId, ObjectKind, Value, MAX_STRING_UNITS},
    store::{problem, StoreErrorKind, StoreGroup},
};

use super::{invalid_code, is_object, key_units, PropertyKey, Stop, Vm, VmResult};
use crate::vm::native::argument;

const MAX_LIST_ENTRIES: usize = 65_536;
const MAX_LIST_BYTES: usize = 8_388_608;
const MAX_LIVE_LIST_ENTRIES: usize = 131_072;
const MAX_LIVE_LIST_BYTES: usize = 16_777_216;
const LIST_CHUNK_ENTRIES: usize = 256;

#[derive(Clone, Copy, Default)]
pub(in crate::vm) struct ListUsage {
    entries: usize,
    bytes: usize,
}

#[derive(Default)]
struct ErrorList {
    usage: ListUsage,
    chunks: Vec<Vec<(Value, usize)>>,
}

impl ErrorList {
    fn append(&mut self, value: Value, width: usize) -> VmResult<()> {
        // Reserve a bounded directory once, then allocate fixed-size chunks
        // without moving any previously retained values at a later append.
        let allocation_error = |_| {
            problem(
                StoreErrorKind::Storage,
                "cannot allocate AggregateError list",
            )
        };
        if self.chunks.is_empty() {
            self.chunks
                .try_reserve_exact(MAX_LIST_ENTRIES.div_ceil(LIST_CHUNK_ENTRIES))
                .map_err(allocation_error)?;
        }
        if self.usage.entries.is_multiple_of(LIST_CHUNK_ENTRIES) {
            let mut chunk = Vec::new();
            chunk
                .try_reserve_exact(LIST_CHUNK_ENTRIES)
                .map_err(allocation_error)?;
            self.chunks.push(chunk);
        }
        self.chunks
            .last_mut()
            .expect("AggregateError list chunk")
            .push((value, width));
        self.usage.entries += 1;
        self.usage.bytes += width;
        Ok(())
    }
}

impl<G: StoreGroup> Vm<'_, G> {
    pub(in crate::vm) fn construct_native_error(
        &mut self,
        kind: ErrorKind,
        new_target: &Value,
        args: &[Value],
    ) -> VmResult<Value> {
        let prototype = self.get_property_with_edges(new_target, &key_units("prototype"), true)?;
        if !is_object(&prototype) {
            self.check_constructor_fallback_realm(new_target)?;
        }
        let default = self.realm_intrinsic(kind.prototype_name());

        self.charge(1)?;
        let error = self.heap.allocate(ObjectKind::Error(kind))?;
        if is_object(&prototype) && prototype != default {
            self.charge(1)?;
            self.write_binding_prototype(error, &prototype)?;
        }

        let message_index = usize::from(kind == ErrorKind::AggregateError);
        let message = argument(args, message_index);
        if *message != Value::Undefined {
            let primitive = self.primitive(message, true)?;
            let message = Value::String(self.string(&primitive)?);
            self.define_error_property(error, "message", &message)?;
        }

        let options = argument(args, message_index + 1);
        if is_object(options) {
            let cause = PropertyKey::from("cause");
            if self
                .lookup_binding_property(options, &cause, true)?
                .is_some()
            {
                let value = self.get_binding_property(options, &cause, true)?;
                self.define_error_property(error, "cause", &value)?;
            }
        }
        if kind == ErrorKind::AggregateError {
            let errors = self.collect_aggregate_errors(argument(args, 0))?;
            self.define_error_property(error, "errors", &errors)?;
        }
        Ok(Value::Object(error))
    }

    fn collect_aggregate_errors(&mut self, iterable: &Value) -> VmResult<Value> {
        // A nested invocation returns with its caller's usage restored. Save
        // that usage here so any failed step or definition releases this list.
        let surrounding = self.aggregate_error_list;
        let result = (|| {
            let mut list = ErrorList::default();
            {
                let mut iterator = self.get_iterator(iterable)?;
                while let Some(value) = self.iterator_step_value(&mut iterator)? {
                    self.append_aggregate_error(&mut list, value)?;
                }
            }

            self.charge(1)?;
            let array = self.heap.allocate_array(list.usage.entries as u32)?;
            for (index, (value, width)) in list.chunks.into_iter().flatten().enumerate() {
                self.charge(1)?;
                if let Value::String(units) = &value {
                    self.charge_units(units.len())?;
                }
                if !self.heap.define_data_property(
                    array,
                    &key_units(&index.to_string()),
                    &value,
                    true,
                    true,
                    true,
                )? {
                    return Err(invalid_code(
                        "cannot define fresh AggregateError Array index",
                    ));
                }
                self.aggregate_error_list.entries -= 1;
                self.aggregate_error_list.bytes -= width;
            }
            Ok(Value::Object(array))
        })();
        self.aggregate_error_list = surrounding;
        result
    }

    fn append_aggregate_error(&mut self, list: &mut ErrorList, value: Value) -> VmResult<()> {
        let live = self.aggregate_error_list;
        if list.usage.entries == MAX_LIST_ENTRIES || live.entries == MAX_LIVE_LIST_ENTRIES {
            return Err(Stop::Resource("aggregate-error-elements"));
        }
        if matches!(&value, Value::String(units) if units.len() > MAX_STRING_UNITS) {
            return Err(Stop::Resource("string-code-units"));
        }
        let width = encoded_value_width(&value);
        if width > MAX_LIST_BYTES - list.usage.bytes || width > MAX_LIVE_LIST_BYTES - live.bytes {
            return Err(Stop::Resource("aggregate-error-bytes"));
        }
        self.charge(1)?;
        list.append(value, width)?;
        self.aggregate_error_list.entries += 1;
        self.aggregate_error_list.bytes += width;
        Ok(())
    }

    fn define_error_property(
        &mut self,
        error: ObjectId,
        name: &str,
        value: &Value,
    ) -> VmResult<()> {
        self.charge(1)?;
        if let Value::String(units) = value {
            self.charge_units(units.len())?;
        }
        if !self
            .heap
            .define_data_property(error, &key_units(name), value, true, false, true)?
        {
            return Err(invalid_code("cannot define fresh Error property"));
        }
        Ok(())
    }
}

/// Identify the visible canonical constructor through descriptor lookup without
/// invoking any getter. An unbranded thrown value has no native Error type.
#[cfg(feature = "conformance-cli")]
pub fn thrown_native_error_type(
    group: &mut impl StoreGroup,
    compartment: u64,
    value: &Value,
) -> Result<Option<&'static str>, crate::store::StoreError> {
    use std::collections::BTreeMap;

    use crate::heap::{Heap, OwnProperty};
    use crate::vm::{
        compartment_global, corrupt, execution_profile, promises::ActiveScript, Frame,
        FuelAccounting, Stop,
    };

    let Value::Object(id) = value else {
        return Ok(None);
    };
    let profile = execution_profile(group)?;
    if !profile.supports_native_errors() {
        return Err(corrupt(
            "native Error inspection requires checkpoint format 26",
        ));
    }
    let global = compartment_global(group, compartment)?
        .ok_or_else(|| corrupt("missing compartment for native Error inspection"))?;
    let mut heap = Heap::new(group);
    if !matches!(heap.kind(*id)?, ObjectKind::Error(_)) {
        return Ok(None);
    }
    let mut vm = Vm {
        heap,
        frame: Frame::new(compartment, global, Value::Undefined, None, Vec::new()),
        call_depth: 0,
        private_live_owners: Default::default(),
        active_array_iterators: Vec::new(),
        executing_generators: Vec::new(),
        aggregate_error_list: Default::default(),
        reflect_list: Default::default(),
        descriptor_keys: Default::default(),
        json_usage: Default::default(),
        code_cache: BTreeMap::new(),
        meter_artifact_loads: false,
        fuel: FuelAccounting {
            schedule: profile.schedule(),
            initial: 0,
            consumed: 0,
            remaining: 0,
        },
        profile,
        script_association: ActiveScript::Unbound {
            code: [0; 32],
            compartment,
        },
        output_records: 0,
        output_bytes: 0,
    };
    let property = vm
        .lookup_binding_property(value, &PropertyKey::from("constructor"), false)
        .map_err(|stop| match stop {
            Stop::Store(error) => error,
            Stop::Resource(resource) => corrupt(resource),
            _ => corrupt("invalid native Error constructor lookup"),
        })?;
    Ok(property
        .and_then(OwnProperty::into_data)
        .and_then(|value| match value {
            Value::Native(native) => native.error_constructor_kind(profile).map(ErrorKind::name),
            _ => None,
        }))
}

#[cfg(test)]
mod tests {
    use super::{
        ErrorList, ListUsage, MAX_LIST_BYTES, MAX_LIST_ENTRIES, MAX_LIVE_LIST_BYTES,
        MAX_LIVE_LIST_ENTRIES,
    };
    use crate::{
        heap::{
            encode_value, encoded_value_width, DynamicSymbolId, Heap, Native, ObjectId, ObjectKind,
            Value,
        },
        program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
        store::{memory::MemoryGroup, MemoryStore, PointKey, Space, Store, StoreGroup},
        vm::{
            compartment_global, create_aggregate_error_compartment,
            create_native_errors_compartment, evaluate_delivery, key_units, promises::ActiveScript,
            DeliveryProgress, Frame, FuelAccounting, Stop, Vm,
        },
    };

    const PROFILE: ScriptProfile = ScriptProfile::NativeErrors;
    const BUDGET: u64 = 100_000;

    fn fuel(budget: u64) -> FuelAccounting {
        FuelAccounting {
            schedule: PROFILE.schedule(),
            initial: budget,
            consumed: 0,
            remaining: budget,
        }
    }

    fn with_vm(seed: &str, test: impl FnOnce(&mut Vm<'_, MemoryGroup<'_>>)) {
        with_profile_vm(PROFILE, seed, test);
    }

    fn with_profile_vm(
        profile: ScriptProfile,
        seed: &str,
        test: impl FnOnce(&mut Vm<'_, MemoryGroup<'_>>),
    ) {
        let store = MemoryStore::new();
        let mut group = store.begin(None).unwrap();
        if profile.supports_aggregate_error() {
            create_aggregate_error_compartment(&mut group, 1, &[]).unwrap();
        } else {
            create_native_errors_compartment(&mut group, 1, &[]).unwrap();
        }
        let artifact = compile_artifact_for_profile(seed, profile).unwrap();
        install_for_profile(&mut group, 1, &artifact, profile).unwrap();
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
                schedule: profile.schedule(),
                ..fuel(BUDGET)
            },
            profile,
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

    #[test]
    fn aggregate_error_constructor_credits() {
        let seed = r#"
            globalThis.missing = { [Symbol.iterator]: undefined };
            globalThis.malformed = { [Symbol.iterator]: Object.prototype.valueOf,
                                     next: Object.prototype.toString };
            globalThis.empty = { [Symbol.iterator]: Object.prototype.valueOf,
                                 next: Object.prototype.valueOf, done: true };
        "#;
        for (input, amount) in [("missing", 4), ("malformed", 8), ("empty", 11)] {
            for exact in [false, true] {
                with_profile_vm(ScriptProfile::AggregateError, seed, |vm| {
                    let global = Value::Object(vm.frame.global);
                    let iterable = vm.get_property(&global, &key_units(input)).unwrap();
                    let constructor = vm.realm_intrinsic("AggregateError");
                    vm.fuel = FuelAccounting {
                        schedule: vm.profile.schedule(),
                        ..fuel(amount - u64::from(!exact))
                    };
                    let result = vm.construct(&constructor, &[iterable]);
                    assert_eq!(vm.fuel.remaining, 0);
                    match (exact, input, result) {
                        (false, _, Err(Stop::Fuel)) => {}
                        (true, "empty", Ok(Value::Object(error))) => {
                            let Value::Object(array) =
                                vm.heap.get_property(error, &key_units("errors")).unwrap()
                            else {
                                panic!("expected errors Array");
                            };
                            assert_eq!(vm.heap.kind(array).unwrap(), ObjectKind::Array);
                            assert_eq!(
                                vm.heap.get_property(array, &key_units("length")).unwrap(),
                                Value::Number(0.0)
                            );
                        }
                        (
                            true,
                            "missing" | "malformed",
                            Err(Stop::Abrupt(crate::vm::GuestError::TypeError)),
                        ) => {}
                        (_, _, result) => panic!("{input}, exact={exact}: {result:?}"),
                    }
                    assert_eq!(vm.aggregate_error_list.entries, 0);
                    assert_eq!(vm.aggregate_error_list.bytes, 0);
                });
            }
        }
    }

    #[test]
    fn aggregate_error_materialization_credits() {
        let seed = r#"
            globalThis.item = { done: false };
            globalThis.end = { done: true };
            globalThis.iterable = {
                turn: 0,
                [Symbol.iterator]: Object.prototype.valueOf,
                next() {
                    this.turn = this.turn + 1;
                    return this.turn === 1 ? item : end;
                }
            };
        "#;
        for (value, relative_credits) in [(Value::Undefined, 14), (Value::String(vec![65; 65]), 16)]
        {
            for exact in [false, true] {
                with_profile_vm(ScriptProfile::AggregateError, seed, |vm| {
                    let global = Value::Object(vm.frame.global);
                    let iterable = vm.get_property(&global, &key_units("iterable")).unwrap();
                    let Value::Object(item) = vm.get_property(&global, &key_units("item")).unwrap()
                    else {
                        panic!("expected an iterator result");
                    };
                    vm.heap
                        .set_property(item, &key_units("value"), &value)
                        .unwrap();
                    let next = vm.get_property(&iterable, &key_units("next")).unwrap();
                    let previous = vm.fuel.consumed;
                    vm.call(&iterable, &next, &[]).unwrap();
                    vm.call(&iterable, &next, &[]).unwrap();
                    // Measure work inside the guest steps separately. The
                    // native Symbol.iterator method adds one entry credit.
                    let amount = relative_credits + 1 + (vm.fuel.consumed - previous);
                    let Value::Object(iterator) = iterable else {
                        panic!("expected an iterator");
                    };
                    vm.heap
                        .set_property(iterator, &key_units("turn"), &Value::Number(0.0))
                        .unwrap();
                    vm.fuel = FuelAccounting {
                        schedule: vm.profile.schedule(),
                        ..fuel(amount - u64::from(!exact))
                    };
                    let constructor = vm.realm_intrinsic("AggregateError");
                    let result = vm.call(&global, &constructor, &[iterable]);
                    assert_eq!(vm.fuel.remaining, 0);
                    if exact {
                        let errors = vm
                            .get_property(&result.unwrap(), &key_units("errors"))
                            .unwrap();
                        assert_eq!(vm.get_property(&errors, &key_units("0")).unwrap(), value);
                    } else {
                        assert!(matches!(result, Err(Stop::Fuel)));
                    }
                    assert_eq!(vm.aggregate_error_list.entries, 0);
                    assert_eq!(vm.aggregate_error_list.bytes, 0);
                });
            }
        }
    }

    #[test]
    fn aggregate_error_effective_target_and_iterator_order() {
        let seed = r#"
            globalThis.trace = '';
            globalThis.sentinel = {};
            globalThis.options = {};
            globalThis.useDefault = false;
            globalThis.proto = { set errors(_) { throw 'setter'; } };
            globalThis.target = (function() {}).bind(null);
            Object.defineProperty(target, 'prototype', { get() {
                if (this !== target) throw 'target receiver';
                trace += 'p';
                return useDefault ? null : proto;
            } });
            globalThis.done = { get done() {
                if (this !== done) throw 'done receiver';
                trace += 'D';
                return {};
            }, get value() { throw 'done value'; } };
            globalThis.result = { get done() {
                if (this !== result) throw 'result receiver';
                trace += 'd';
                return false;
            }, get value() {
                if (this !== result) throw 'value receiver';
                trace += 'v';
                return sentinel;
            } };
            globalThis.iterable = {};
            globalThis.iterator = { get next() {
                if (this !== iterator) throw 'next receiver';
                trace += 'n';
                return function() {
                    if (this !== iterator) throw 'step receiver';
                    trace += 's';
                    if (turn++ === 0) {
                        Object.defineProperty(iterator, 'next', {
                            value() { throw 'uncaptured next'; }
                        });
                        return result;
                    }
                    return done;
                };
            }, get return() { throw 'iterator close'; } };
            globalThis.turn = 0;
            globalThis.message = { [Symbol.toPrimitive](hint) {
                if (this !== message || hint !== 'string') throw 'coercion';
                trace += 'm';
                Object.defineProperty(options, 'cause', { get() {
                    if (this !== options) throw 'options receiver';
                    trace += 'c';
                    Object.defineProperty(iterable, Symbol.iterator, { get() {
                        if (this !== iterable) throw 'iterator getter receiver';
                        trace += 'i';
                        return function() {
                            if (this !== iterable) throw 'iterator call receiver';
                            trace += 'g';
                            return iterator;
                        };
                    } });
                    return sentinel;
                } });
                return 'message';
            } };
            globalThis.wrapper = AggregateError.bind(null).bind(null);
        "#;
        for use_default in [false, true] {
            with_profile_vm(ScriptProfile::AggregateError, seed, |vm| {
                let global = Value::Object(vm.frame.global);
                let [wrapper, target, iterable, message, options, override_proto, sentinel] = [
                    "wrapper", "target", "iterable", "message", "options", "proto", "sentinel",
                ]
                .map(|name| vm.get_property(&global, &key_units(name)).unwrap());
                vm.heap
                    .set_property(
                        vm.frame.global,
                        &key_units("useDefault"),
                        &Value::Bool(use_default),
                    )
                    .unwrap();
                let result = vm
                    .construct_with_new_target(&wrapper, &target, &[iterable, message, options])
                    .unwrap();
                assert_eq!(
                    vm.get_property(&global, &key_units("trace")).unwrap(),
                    Value::from("pmcignsdvsD")
                );
                let Value::Object(error) = result else {
                    panic!("expected AggregateError");
                };
                assert_eq!(
                    vm.heap.kind(error).unwrap(),
                    ObjectKind::Error(crate::heap::ErrorKind::AggregateError)
                );
                assert_eq!(
                    vm.binding_prototype(&result).unwrap(),
                    if use_default {
                        vm.realm_intrinsic("AggregateError.prototype")
                    } else {
                        override_proto
                    }
                );
                assert_eq!(
                    vm.get_property(&result, &key_units("cause")).unwrap(),
                    sentinel
                );
                let errors = vm.get_property(&result, &key_units("errors")).unwrap();
                assert_eq!(vm.get_property(&errors, &key_units("0")).unwrap(), sentinel);
                assert_eq!(vm.aggregate_error_list.entries, 0);
                assert_eq!(vm.aggregate_error_list.bytes, 0);
            });
        }
    }

    #[test]
    fn aggregate_error_promise_capability_uses_the_executor_as_errors() {
        with_profile_vm(ScriptProfile::AggregateError, "void 0;", |vm| {
            let allocation = PointKey {
                space: Space::Allocation,
                key: b"object".to_vec(),
            };
            let before = vm
                .heap
                .group()
                .read_bounded(&allocation, 8)
                .unwrap()
                .unwrap();
            let before = u64::from_be_bytes(before.try_into().unwrap());
            let constructor = vm.realm_intrinsic("AggregateError");
            assert!(matches!(
                vm.static_promise_capability(&constructor),
                Err(Stop::Abrupt(crate::vm::GuestError::TypeError))
            ));
            let capability_credits = vm.fuel.consumed;
            let after = vm
                .heap
                .group()
                .read_bounded(&allocation, 8)
                .unwrap()
                .unwrap();
            let after = u64::from_be_bytes(after.try_into().unwrap());
            // The executor and the Error are allocated before acquisition
            // fails. No Array identity has been reserved.
            assert_eq!(after, before + 2);
            let executor = crate::heap::ObjectId::from_bytes((before + 1).to_be_bytes());
            assert!(matches!(
                vm.heap.promise_callback(executor).unwrap(),
                Some(crate::heap::promise_aggregate::PromiseCallback::Executor { .. })
            ));
            assert!(matches!(
                vm.construct(&constructor, &[Value::Object(executor)]),
                Err(Stop::Abrupt(crate::vm::GuestError::TypeError))
            ));
            assert_eq!(
                vm.fuel.consumed - capability_credits + 1,
                capability_credits
            );
        });
    }

    #[test]
    fn aggregate_error_list_includes_the_exact_bounds_and_checks_limits_before_fuel() {
        with_profile_vm(ScriptProfile::AggregateError, "void 0;", |vm| {
            let mut list = ErrorList::default();
            for _ in 0..MAX_LIST_ENTRIES {
                vm.append_aggregate_error(&mut list, Value::Undefined)
                    .unwrap();
            }
            assert_eq!(list.usage.entries, MAX_LIST_ENTRIES);
            assert_eq!(list.usage.bytes, MAX_LIST_ENTRIES);
            vm.fuel.remaining = 0;
            assert!(matches!(
                vm.append_aggregate_error(&mut list, Value::Undefined),
                Err(Stop::Resource("aggregate-error-elements"))
            ));

            drop(list);
            vm.aggregate_error_list = ListUsage::default();
            vm.fuel.remaining = 64;
            let mut list = ErrorList::default();
            for _ in 0..63 {
                vm.append_aggregate_error(&mut list, Value::String(vec![0xd800; 65_536]))
                    .unwrap();
            }
            vm.append_aggregate_error(&mut list, Value::String(vec![0xd800; 65_504]))
                .unwrap();
            assert_eq!(list.usage.entries, 64);
            assert_eq!(list.usage.bytes, MAX_LIST_BYTES);
            assert_eq!(vm.fuel.remaining, 0);
            assert!(matches!(
                vm.append_aggregate_error(&mut list, Value::Undefined),
                Err(Stop::Resource("aggregate-error-bytes"))
            ));
        });
    }

    #[test]
    fn aggregate_error_nested_lists_share_limits_and_restore_surrounding_usage() {
        let seed = r#"
            globalThis.sentinel = {};
            globalThis.mode = 0;
            globalThis.iterable = {
                turn: 0,
                [Symbol.iterator]: Object.prototype.valueOf,
                next() {
                    this.turn = this.turn + 1;
                    if (this.turn === 1) return { done: false };
                    if (mode === 0) AggregateError([]);
                    if (mode === 1) AggregateError([undefined]);
                    if (mode === 2) throw sentinel;
                    return { done: true };
                }
            };
        "#;
        for (mode, entries, expected) in [
            (0, MAX_LIVE_LIST_ENTRIES - 1, None),
            (
                1,
                MAX_LIVE_LIST_ENTRIES - 1,
                Some("aggregate-error-elements"),
            ),
            (1, 64, Some("aggregate-error-bytes")),
            (2, 64, None),
        ] {
            with_profile_vm(ScriptProfile::AggregateError, seed, |vm| {
                let global = Value::Object(vm.frame.global);
                let iterable = vm.get_property(&global, &key_units("iterable")).unwrap();
                let sentinel = vm.get_property(&global, &key_units("sentinel")).unwrap();
                vm.heap
                    .set_property(
                        vm.frame.global,
                        &key_units("mode"),
                        &Value::Number(f64::from(mode)),
                    )
                    .unwrap();
                let constructor = vm.realm_intrinsic("AggregateError");
                vm.aggregate_error_list = ListUsage {
                    entries,
                    bytes: MAX_LIVE_LIST_BYTES - 1,
                };
                let result = vm.construct(&constructor, &[iterable]);
                match (mode, expected, result) {
                    (0, None, Ok(Value::Object(_))) => {}
                    (1, Some(name), Err(Stop::Resource(resource))) => assert_eq!(resource, name),
                    (2, None, Err(Stop::Throw(value))) => assert_eq!(value, sentinel),
                    (_, _, result) => panic!("mode {mode}: {result:?}"),
                }
                assert_eq!(vm.aggregate_error_list.entries, entries);
                assert_eq!(vm.aggregate_error_list.bytes, MAX_LIVE_LIST_BYTES - 1);
            });
        }
    }

    #[test]
    fn aggregate_error_width_matches_canonical_heap_values() {
        let object = ObjectId::from_bytes(1u64.to_be_bytes());
        let values = [
            Value::Undefined,
            Value::Null,
            Value::Bool(false),
            Value::Bool(true),
            Value::Number(f64::NAN),
            Value::String(vec![0xd800; 65_536]),
            Value::Object(object),
            Value::DynamicSymbol(DynamicSymbolId::new(1).unwrap()),
            Value::Native(Native::ByteOut {
                identity: object,
                tag: 1,
            }),
        ];
        let symbols = pigiron_intrinsic_manifest::symbols()
            .iter()
            .copied()
            .map(Value::Symbol);
        let intrinsics = pigiron_intrinsic_manifest_v12::objects()
            .iter()
            .map(|id| Value::Native(Native::from_manifest_id((*id).into())));
        for value in values.into_iter().chain(symbols).chain(intrinsics) {
            assert_eq!(encoded_value_width(&value), encode_value(&value).len());
        }
    }

    #[test]
    fn constructor_local_fuel_and_cause_lookup_edges() {
        for construct in [false, true] {
            for (mode, amount) in [
                (0, 2),
                (1, 2),
                (2, 3),
                (3, 4),
                (4, 7),
                (5, 3),
                (6, 5),
                (7, 5),
                (8, 4),
                (9, 2),
                (10, 3),
            ] {
                for exact in [false, true] {
                    with_vm("void 0;", |vm| {
                        let object = vm.heap.allocate(ObjectKind::Ordinary).unwrap();
                        let options = Value::Object(object);
                        let parent = vm.heap.allocate(ObjectKind::Ordinary).unwrap();
                        let text = Value::String(vec![b'x' as u16; 65]);
                        let args = match mode {
                            0 => vec![],
                            1 => vec![Value::Undefined, Value::Number(7.0)],
                            2 => vec![Value::from("")],
                            3 => vec![Value::Null],
                            4 => vec![text],
                            5 | 6 | 7 | 10 => {
                                let cause = match mode {
                                    6 => text,
                                    7 => Value::Bool(true),
                                    10 => Value::Object(parent),
                                    _ => Value::Undefined,
                                };
                                if mode == 7 {
                                    vm.write_binding_prototype(object, &Value::Object(parent))
                                        .unwrap();
                                }
                                vm.heap
                                    .set_property(
                                        if mode == 7 { parent } else { object },
                                        &key_units("cause"),
                                        &cause,
                                    )
                                    .unwrap();
                                vec![Value::Undefined, options]
                            }
                            8 => vec![Value::Undefined, options],
                            9 => vec![Value::Undefined, Value::Undefined],
                            _ => unreachable!(),
                        };
                        let constructor = vm.realm_intrinsic("Error");
                        vm.fuel = fuel(amount - u64::from(!exact));
                        let result = if construct {
                            vm.construct(&constructor, &args)
                        } else {
                            vm.call(&Value::Undefined, &constructor, &args)
                        };
                        if exact {
                            assert!(
                                matches!(result, Ok(Value::Object(_))),
                                "mode {mode}: {result:?}"
                            );
                            assert_eq!(vm.fuel.consumed, amount);
                        } else {
                            assert!(matches!(result, Err(Stop::Fuel)), "mode {mode}: {result:?}");
                        }
                    });
                }
            }
        }
    }

    #[test]
    fn effective_new_target_survives_bound_layers_and_precedes_message_and_cause() {
        let seed = r#"
            globalThis.trace = '';
            globalThis.mode = 0;
            globalThis.sentinel = {};
            globalThis.target = (function() {}).bind(null);
            Object.defineProperty(target, 'prototype', { get() {
                if (this !== target) throw 'receiver';
                trace += 'p';
                if (mode === 1) throw sentinel;
                if (mode === 2) return null;
                return RangeError.prototype;
            } });
            globalThis.wrapper = TypeError.bind(null).bind(null);
            globalThis.options = {};
            globalThis.message = { [Symbol.toPrimitive](hint) {
                if (hint !== 'string') throw 'hint';
                trace += 'm';
                if (mode === 3) throw sentinel;
                Object.defineProperty(options, 'cause', { configurable: true, get() {
                    if (this !== options) throw 'receiver';
                    trace += 'c';
                    return sentinel;
                } });
                return 'message';
            } };
        "#;
        for (mode, trace) in [(0, "pmc"), (1, "p"), (2, "pmc"), (3, "pm")] {
            with_vm(seed, |vm| {
                let global = Value::Object(vm.frame.global);
                let [wrapper, target, message, options, sentinel] =
                    ["wrapper", "target", "message", "options", "sentinel"]
                        .map(|name| vm.get_property(&global, &key_units(name)).unwrap());
                vm.heap
                    .set_property(
                        vm.frame.global,
                        &key_units("mode"),
                        &Value::Number(f64::from(mode)),
                    )
                    .unwrap();
                let result = vm.construct_with_new_target(&wrapper, &target, &[message, options]);
                assert_eq!(
                    vm.get_property(&global, &key_units("trace")).unwrap(),
                    Value::from(trace)
                );
                if mode == 1 || mode == 3 {
                    assert!(matches!(result, Err(Stop::Throw(value)) if value == sentinel));
                    return;
                }
                let Value::Object(id) = result.unwrap() else {
                    panic!("expected an Error");
                };
                assert_eq!(
                    vm.heap.kind(id).unwrap(),
                    ObjectKind::Error(crate::heap::ErrorKind::TypeError)
                );
                let prototype = PointKey {
                    space: Space::Heap,
                    key: [&[7][..], &id.to_bytes()].concat(),
                };
                let override_record = vm.heap.group().read_bounded(&prototype, 130).unwrap();
                if mode == 2 {
                    assert_eq!(override_record, None);
                } else {
                    assert_eq!(
                        override_record,
                        Some([&[7, 17][..], b"RangeError.prototype"].concat())
                    );
                }
                assert_eq!(
                    vm.heap.get_property(id, &key_units("message")).unwrap(),
                    Value::from("message")
                );
                assert_eq!(
                    vm.heap.get_property(id, &key_units("cause")).unwrap(),
                    sentinel
                );
            });
        }
    }

    #[test]
    fn error_to_string_local_fuel_and_utf16_limit() {
        for (name_len, message_len, amount) in [
            (None, None, 1),
            (Some(0), Some(0), 1),
            (Some(1), Some(1), 4),
            (Some(65), Some(1), 6),
            (Some(65_533), Some(1), 2050),
        ] {
            with_vm("void 0;", |vm| {
                let object = vm.heap.allocate(ObjectKind::Ordinary).unwrap();
                for (field, len) in [("name", name_len), ("message", message_len)] {
                    if let Some(len) = len {
                        vm.heap
                            .set_property(
                                object,
                                &key_units(field),
                                &Value::String(vec![0xd800; len]),
                            )
                            .unwrap();
                    }
                }
                let show = vm.realm_intrinsic("Error.prototype.toString");
                vm.fuel = fuel(amount - 1);
                assert!(matches!(
                    vm.call(&Value::Object(object), &show, &[]),
                    Err(Stop::Fuel)
                ));
                vm.fuel = fuel(amount);
                assert!(matches!(
                    vm.call(&Value::Object(object), &show, &[]),
                    Ok(Value::String(_))
                ));
                assert_eq!(vm.fuel.consumed, amount);
            });
        }
        with_vm("void 0;", |vm| {
            let show = vm.realm_intrinsic("Error.prototype.toString");
            let object = vm.heap.allocate(ObjectKind::Ordinary).unwrap();
            vm.heap
                .set_property(
                    object,
                    &key_units("name"),
                    &Value::String(vec![0xd800; 65_534]),
                )
                .unwrap();
            vm.heap
                .set_property(object, &key_units("message"), &Value::from("m"))
                .unwrap();
            vm.fuel = fuel(1026);
            assert!(matches!(
                vm.call(&Value::Object(object), &show, &[]),
                Err(Stop::Resource("string-code-units"))
            ));
            assert_eq!(vm.fuel.consumed, 1026);
        });
    }

    #[test]
    fn promise_capability_uses_real_executor_at_the_specified_cost() {
        for name in [
            "Error",
            "EvalError",
            "URIError",
            "TypeError",
            "ReferenceError",
            "RangeError",
            "SyntaxError",
        ] {
            for budget in [7, 8] {
                with_vm("void 0;", |vm| {
                    let constructor = vm.realm_intrinsic(name);
                    assert!(matches!(
                        constructor,
                        Value::Native(
                            Native::ErrorConstructor(_)
                                | Native::Intrinsic(_)
                                | Native::AdditionalIntrinsic(_)
                        )
                    ));
                    vm.fuel = fuel(budget);
                    let capability = vm.static_promise_capability(&constructor);
                    if budget == 8 {
                        assert!(matches!(
                            capability,
                            Err(Stop::Abrupt(crate::vm::GuestError::TypeError))
                        ));
                        assert_eq!(vm.fuel.consumed, 8);
                    } else {
                        assert!(matches!(capability, Err(Stop::Fuel)));
                    }
                });
            }
        }
    }
}
