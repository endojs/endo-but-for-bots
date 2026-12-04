//! Script-free VM entry and retained intrinsic resolver delivery.

use std::collections::BTreeMap;

use crate::{
    heap::{promise::ResolverSlots, Heap, ObjectId, Value, MAX_STRING_UNITS},
    program_wire::ScriptProfile,
    store::{consumer_format, incompatible_format, StoreError, StoreGroup},
};

use super::{
    complete_delivery,
    consumer_pins::{
        check_dispatch, check_global, check_promise_and_gate, check_target, read_pin, Origin,
        PinToken,
    },
    invalid_code,
    promises::ActiveScript,
    DeliveryProgress, Frame, FuelAccounting, Stop, Vm, VmResult,
};

pub const CONSUMER_INVOKE_SCHEDULE: &str = crate::store::CONSUMER_INVOKE_SCHEDULE;
pub const BITWISE_CONSUMER_INVOKE_SCHEDULE: &str = crate::store::BITWISE_CONSUMER_INVOKE_SCHEDULE;

pub const BOXED_SCALARS_CONSUMER_INVOKE_SCHEDULE: &str =
    crate::store::BOXED_SCALARS_CONSUMER_INVOKE_SCHEDULE;
pub const DURABLE_SET_CONSUMER_INVOKE_SCHEDULE: &str =
    crate::store::DURABLE_SET_CONSUMER_INVOKE_SCHEDULE;
pub const SET_COMPOSITION_CONSUMER_INVOKE_SCHEDULE: &str =
    crate::store::SET_COMPOSITION_CONSUMER_INVOKE_SCHEDULE;
pub const NATIVE_ERRORS_CONSUMER_INVOKE_SCHEDULE: &str =
    crate::store::NATIVE_ERRORS_CONSUMER_INVOKE_SCHEDULE;
pub const AGGREGATE_ERROR_CONSUMER_INVOKE_SCHEDULE: &str =
    crate::store::AGGREGATE_ERROR_CONSUMER_INVOKE_SCHEDULE;
pub const GENERATORS_CONSUMER_INVOKE_SCHEDULE: &str =
    crate::store::GENERATORS_CONSUMER_INVOKE_SCHEDULE;
pub const PROMISE_COMBINATORS_CONSUMER_INVOKE_SCHEDULE: &str =
    crate::store::PROMISE_COMBINATORS_CONSUMER_INVOKE_SCHEDULE;
pub const TEMPLATE_LITERALS_CONSUMER_INVOKE_SCHEDULE: &str =
    crate::store::TEMPLATE_LITERALS_CONSUMER_INVOKE_SCHEDULE;
pub const UINT8ARRAY_ITERATION_CONSUMER_INVOKE_SCHEDULE: &str =
    crate::store::UINT8ARRAY_ITERATION_CONSUMER_INVOKE_SCHEDULE;
pub const BASE_CLASSES_CONSUMER_INVOKE_SCHEDULE: &str =
    crate::store::BASE_CLASSES_CONSUMER_INVOKE_SCHEDULE;
pub const NEW_TARGET_CONSUMER_INVOKE_SCHEDULE: &str =
    crate::store::NEW_TARGET_CONSUMER_INVOKE_SCHEDULE;
pub const DERIVED_CLASSES_CONSUMER_INVOKE_SCHEDULE: &str =
    crate::store::DERIVED_CLASSES_CONSUMER_INVOKE_SCHEDULE;
pub const REFLECT_CALL_CONSUMER_INVOKE_SCHEDULE: &str =
    crate::store::REFLECT_CALL_CONSUMER_INVOKE_SCHEDULE;
pub const ARGUMENTS_OBJECT_CONSUMER_INVOKE_SCHEDULE: &str =
    crate::store::ARGUMENTS_OBJECT_CONSUMER_INVOKE_SCHEDULE;
pub const PUBLIC_CLASS_ELEMENTS_CONSUMER_INVOKE_SCHEDULE: &str =
    crate::store::PUBLIC_CLASS_ELEMENTS_CONSUMER_INVOKE_SCHEDULE;
pub const PRIVATE_CLASS_ELEMENTS_CONSUMER_INVOKE_SCHEDULE: &str =
    crate::store::PRIVATE_CLASS_ELEMENTS_CONSUMER_INVOKE_SCHEDULE;
pub const OPTIONAL_CHAINS_AND_LOGICAL_ASSIGNMENT_CONSUMER_INVOKE_SCHEDULE: &str =
    crate::store::OPTIONAL_CHAINS_AND_LOGICAL_ASSIGNMENT_CONSUMER_INVOKE_SCHEDULE;
pub const ASYNC_ITERATION_CONSUMER_INVOKE_SCHEDULE: &str =
    crate::store::ASYNC_ITERATION_CONSUMER_INVOKE_SCHEDULE;
pub const ASYNC_GENERATORS_CONSUMER_INVOKE_SCHEDULE: &str =
    crate::store::ASYNC_GENERATORS_CONSUMER_INVOKE_SCHEDULE;
pub const ASSIGNMENT_PATTERNS_CONSUMER_INVOKE_SCHEDULE: &str =
    crate::store::ASSIGNMENT_PATTERNS_CONSUMER_INVOKE_SCHEDULE;
pub const REGEXP_CONSUMER_INVOKE_SCHEDULE: &str = crate::store::REGEXP_CONSUMER_INVOKE_SCHEDULE;
pub const REGEXP_LOOKAHEAD_CONSUMER_INVOKE_SCHEDULE: &str =
    crate::store::REGEXP_LOOKAHEAD_CONSUMER_INVOKE_SCHEDULE;
pub const STRING_CODE_UNITS_CONSUMER_INVOKE_SCHEDULE: &str =
    crate::store::STRING_CODE_UNITS_CONSUMER_INVOKE_SCHEDULE;
pub const BIGINT_PRIMITIVE_CONSUMER_INVOKE_SCHEDULE: &str =
    crate::store::BIGINT_PRIMITIVE_CONSUMER_INVOKE_SCHEDULE;
pub const BIGINT_ARITHMETIC_CONSUMER_INVOKE_SCHEDULE: &str =
    crate::store::BIGINT_ARITHMETIC_CONSUMER_INVOKE_SCHEDULE;
pub const STRING_CHAR_CODE_AT_CONSUMER_INVOKE_SCHEDULE: &str =
    crate::store::STRING_CHAR_CODE_AT_CONSUMER_INVOKE_SCHEDULE;
pub const ARRAY_CALLBACK_METHODS_CONSUMER_INVOKE_SCHEDULE: &str =
    crate::store::ARRAY_CALLBACK_METHODS_CONSUMER_INVOKE_SCHEDULE;
pub const LARGE_BYTE_VIEWS_CONSUMER_INVOKE_SCHEDULE: &str =
    crate::store::LARGE_BYTE_VIEWS_CONSUMER_INVOKE_SCHEDULE;
pub const TYPED_ARRAY_SET_CONSUMER_INVOKE_SCHEDULE: &str =
    crate::store::TYPED_ARRAY_SET_CONSUMER_INVOKE_SCHEDULE;
pub const NAMED_ASYNC_FUNCTIONS_CONSUMER_INVOKE_SCHEDULE: &str =
    crate::store::NAMED_ASYNC_FUNCTIONS_CONSUMER_INVOKE_SCHEDULE;
pub const ARRAY_REDUCTION_CONSUMER_INVOKE_SCHEDULE: &str =
    crate::store::ARRAY_REDUCTION_CONSUMER_INVOKE_SCHEDULE;
pub const REGEXP_PROPERTIES_CONSUMER_INVOKE_SCHEDULE: &str =
    crate::store::REGEXP_PROPERTIES_CONSUMER_INVOKE_SCHEDULE;
pub const STRING_FROM_CODE_POINT_CONSUMER_INVOKE_SCHEDULE: &str =
    crate::store::STRING_FROM_CODE_POINT_CONSUMER_INVOKE_SCHEDULE;
pub const ARRAY_PROTOTYPE_TO_STRING_CONSUMER_INVOKE_SCHEDULE: &str =
    crate::store::ARRAY_PROTOTYPE_TO_STRING_CONSUMER_INVOKE_SCHEDULE;
pub const BIGINT_OBJECTS_CONSUMER_INVOKE_SCHEDULE: &str =
    crate::store::BIGINT_OBJECTS_CONSUMER_INVOKE_SCHEDULE;
pub const BIGINT_COMPARISONS_CONSUMER_INVOKE_SCHEDULE: &str =
    crate::store::BIGINT_COMPARISONS_CONSUMER_INVOKE_SCHEDULE;
pub const BIGINT_OPERATORS_CONSUMER_INVOKE_SCHEDULE: &str =
    crate::store::BIGINT_OPERATORS_CONSUMER_INVOKE_SCHEDULE;
pub const OBJECT_DESCRIPTORS_CONSUMER_INVOKE_SCHEDULE: &str =
    crate::store::OBJECT_DESCRIPTORS_CONSUMER_INVOKE_SCHEDULE;
pub const JSON_CONSUMER_INVOKE_SCHEDULE: &str = crate::store::JSON_CONSUMER_INVOKE_SCHEDULE;
pub const PROXY_CONSUMER_INVOKE_SCHEDULE: &str = crate::store::PROXY_CONSUMER_INVOKE_SCHEDULE;

/// Typed data accepted by a retained intrinsic resolver delivery.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scalar<'a> {
    Undefined,
    Null,
    Boolean(bool),
    NumberBits(u64),
    String(&'a [u16]),
}

/// Run one resolver input at a quiescent boundary. Publication is owned by the
/// caller. The resolver completion stays inside the VM.
pub fn run_resolver_delivery(
    group: &mut impl StoreGroup,
    origin: Origin,
    token: &PinToken,
    argument: Scalar<'_>,
    budget: u64,
) -> Result<DeliveryProgress, StoreError> {
    if !group.supports_consumer_message_delivery() {
        return Err(incompatible_format());
    }
    let tuple = consumer_format(group.checkpoint_format()).ok_or_else(incompatible_format)?;
    let profile =
        crate::program_wire::profile_for_format(tuple.base).ok_or_else(incompatible_format)?;
    let mut fuel = FuelAccounting {
        schedule: tuple.schedule,
        initial: budget,
        consumed: 0,
        remaining: budget,
    };
    group.begin_delivery()?;
    let result = execute(group, origin, token, argument, profile, &mut fuel);
    let result = complete_delivery(group, fuel, result.map(|()| None), true);
    if result.is_err() {
        group.fail_group();
    }
    result.map(|(progress, _)| progress)
}

impl<'a, G: StoreGroup> Vm<'a, G> {
    pub(super) fn without_script(
        heap: Heap<'a, G>,
        realm: u64,
        global: ObjectId,
        profile: ScriptProfile,
        fuel: FuelAccounting,
    ) -> Self {
        Self {
            heap,
            frame: Frame::new(realm, global, Value::Undefined, None, Vec::new()),
            call_depth: 0,
            private_live_owners: Default::default(),
            active_array_iterators: Vec::new(),
            executing_generators: Vec::new(),
            aggregate_error_list: Default::default(),
            reflect_list: Default::default(),
            descriptor_keys: Default::default(),
            json_usage: Default::default(),
            code_cache: BTreeMap::new(),
            meter_artifact_loads: true,
            fuel,
            profile,
            script_association: ActiveScript::Bound(None),
            output_records: 0,
            output_bytes: 0,
        }
    }
}

fn execute<G: StoreGroup>(
    group: &mut G,
    origin: Origin,
    token: &PinToken,
    argument: Scalar<'_>,
    profile: ScriptProfile,
    fuel: &mut FuelAccounting,
) -> VmResult<()> {
    let mut heap = Heap::new(group);
    let (slots, global) = prepare(&mut heap, origin, token, fuel)?;
    Vm::<G>::debit(fuel, 1)?;
    let value = match argument {
        Scalar::Undefined => Value::Undefined,
        Scalar::Null => Value::Null,
        Scalar::Boolean(value) => Value::Bool(value),
        Scalar::NumberBits(bits) => {
            let value = f64::from_bits(bits);
            Value::Number(if value.is_nan() {
                f64::from_bits(0x7ff8_0000_0000_0000)
            } else {
                value
            })
        }
        Scalar::String(units) => {
            if units.len() > MAX_STRING_UNITS {
                return Err(Stop::Resource("consumer-string-units"));
            }
            Vm::<G>::debit(fuel, units.len() as u64)?;
            Value::String(units.to_vec())
        }
    };
    let mut vm = Vm::without_script(heap, slots.home.0, global, profile, *fuel);
    let completion = vm.dispatch_resolver(slots, &value);
    let result = vm.drain_promise_delivery(completion);
    *fuel = vm.fuel;
    result.map(|_| ())
}

fn prepare<G: StoreGroup>(
    heap: &mut Heap<'_, G>,
    origin: Origin,
    token: &PinToken,
    fuel: &mut FuelAccounting,
) -> VmResult<(ResolverSlots, ObjectId)> {
    Vm::<G>::debit(fuel, 1)?;
    if !check_dispatch(heap.group(), origin, token)? {
        return Err(Stop::Rejected);
    }
    Vm::<G>::debit(fuel, 1)?;
    let pin = read_pin(heap.group(), origin, token)?.ok_or(Stop::Rejected)?;
    Vm::<G>::debit(fuel, 1)?;
    check_global(heap, pin.origin)?
        .ok_or_else(|| invalid_code("missing retained resolver origin"))?;
    Vm::<G>::debit(fuel, 1)?;
    let slots = check_target(heap, &pin)?;
    Vm::<G>::debit(fuel, 1)?;
    check_promise_and_gate(heap, slots)?;
    Vm::<G>::debit(fuel, 1)?;
    let global = check_global(heap, pin.home)?
        .ok_or_else(|| invalid_code("missing retained resolver home"))?;
    if heap.promise_queue()?.count != 0 {
        return Err(invalid_code("nonempty Promise queue at delivery entry"));
    }
    Ok((slots, global))
}

#[cfg(test)]
mod tests {
    use pigiron_promise_codec::{decode_job, job_key};
    use pigiron_promise_jobs::{Completion, PromiseId, PromiseState, ScriptId};

    use crate::{
        program_wire::{compile_artifact_for_profile, install_for_profile},
        store::{
            memory::MemoryGroup, Change, MemoryStore, NextHead, Output, PointKey, Publication,
            Space, Store,
        },
        vm::{
            admit_guest_compartment, compartment_global, create_exponentiation_compartment,
            initialize_consumer, key_units, open_consumer, recover_resolver, retain_resolver,
            run_delivery, Endowment, Lineage, PinEntropy,
        },
    };

    use super::*;

    const PROFILE: ScriptProfile = ScriptProfile::Exponentiation;
    const LINEAGE_BYTES: [u8; 32] = [0xb7; 32];
    const ORIGIN: u64 = 17;
    const SETUP: &str = "
        var p = new Promise(function (resolve) { globalThis.reply = resolve; });
    ";

    fn fixture() -> (MemoryStore, Origin, PinToken, PromiseId) {
        let store = MemoryStore::new();
        let lineage = Lineage::new(LINEAGE_BYTES);
        let origin = Origin::new(lineage, ORIGIN);
        let mut group = store.begin(None).unwrap();
        initialize_consumer(&mut group, lineage).unwrap();
        create_exponentiation_compartment(&mut group, ORIGIN, &[]).unwrap();
        let artifact = compile_artifact_for_profile(SETUP, PROFILE).unwrap();
        install_for_profile(&mut group, ORIGIN, &artifact, PROFILE).unwrap();
        assert!(matches!(
            run_delivery(&mut group, ORIGIN, SETUP, 10_000).unwrap(),
            DeliveryProgress::Quiescent { .. }
        ));

        let global = compartment_global(&mut group, ORIGIN).unwrap().unwrap();
        let mut heap = Heap::new(&mut group);
        let Value::Object(resolver) = heap.get_property(global, &key_units("reply")).unwrap()
        else {
            panic!("missing setup resolver");
        };
        let slots = heap.resolver_slots(resolver).unwrap().unwrap();
        let issue = retain_resolver(
            &mut group,
            origin,
            &key_units("reply"),
            PinEntropy::new([0x19; 16]),
            "setup",
        )
        .unwrap()
        .unwrap();
        assert!(matches!(
            group.commit(
                NextHead {
                    revision: "setup".into(),
                    format_version: crate::store::CONSUMER_MESSAGE_DELIVERY_FORMAT.into(),
                    consumer: vec![],
                },
                &[],
            ),
            Publication::Committed(_)
        ));
        let head = store.snapshot().unwrap().unwrap();
        let token = recover_resolver(&store, &head, origin, issue.serial())
            .unwrap()
            .unwrap();
        (store, origin, token, slots.promise)
    }

    #[test]
    fn exact_ingress_boundaries_rollback_and_claimed_gate() {
        let (store, origin, token, promise) = fixture();
        let head = store.snapshot().unwrap().unwrap();
        let mut group = open_consumer(&store, &head, Lineage::new(LINEAGE_BYTES)).unwrap();
        for budget in 0..=10 {
            assert_eq!(
                run_resolver_delivery(&mut group, origin, &token, Scalar::Undefined, budget)
                    .unwrap(),
                DeliveryProgress::FuelExhausted {
                    fuel: FuelAccounting {
                        schedule: CONSUMER_INVOKE_SCHEDULE,
                        initial: budget,
                        consumed: budget,
                        remaining: 0,
                    },
                }
            );
            assert_eq!(
                Heap::new(&mut group).promise_state(promise).unwrap(),
                PromiseState::Pending { count: 0 }
            );
        }
        assert!(matches!(
            run_resolver_delivery(&mut group, origin, &token, Scalar::Undefined, 100).unwrap(),
            DeliveryProgress::Quiescent { .. }
        ));
        for size in [0, 1, MAX_STRING_UNITS] {
            let units = vec![0xdfff; size];
            let budget = 9 + size as u64;
            assert_eq!(
                run_resolver_delivery(&mut group, origin, &token, Scalar::String(&units), budget)
                    .unwrap(),
                DeliveryProgress::Quiescent {
                    fuel: FuelAccounting {
                        schedule: CONSUMER_INVOKE_SCHEDULE,
                        initial: budget,
                        consumed: budget,
                        remaining: 0,
                    },
                }
            );
            assert!(matches!(
                run_resolver_delivery(
                    &mut group,
                    origin,
                    &token,
                    Scalar::String(&units),
                    budget - 1,
                )
                .unwrap(),
                DeliveryProgress::FuelExhausted { .. }
            ));
        }
        let dynamic_budget = 7 + MAX_STRING_UNITS as u64 - 1;
        assert_eq!(
            run_resolver_delivery(
                &mut group,
                origin,
                &token,
                Scalar::String(&vec![0xd800; MAX_STRING_UNITS]),
                dynamic_budget,
            )
            .unwrap(),
            DeliveryProgress::FuelExhausted {
                fuel: FuelAccounting {
                    schedule: CONSUMER_INVOKE_SCHEDULE,
                    initial: dynamic_budget,
                    consumed: 7,
                    remaining: dynamic_budget - 7,
                },
            }
        );
        let overlong = vec![0; MAX_STRING_UNITS + 1];
        assert!(matches!(
            run_resolver_delivery(&mut group, origin, &token, Scalar::String(&overlong), 6)
                .unwrap(),
            DeliveryProgress::FuelExhausted { .. }
        ));
        assert_eq!(
            run_resolver_delivery(&mut group, origin, &token, Scalar::String(&overlong), 7)
                .unwrap(),
            DeliveryProgress::ResourceExhausted {
                resource: "consumer-string-units",
                fuel: FuelAccounting {
                    schedule: CONSUMER_INVOKE_SCHEDULE,
                    initial: 7,
                    consumed: 7,
                    remaining: 0,
                },
            }
        );
        let mut heap = Heap::new(&mut group);
        let PromiseState::Settled(Completion::Fulfill(id)) = heap.promise_state(promise).unwrap()
        else {
            panic!("resolver did not settle Promise");
        };
        assert_eq!(heap.promise_value(id).unwrap(), Value::Undefined);
    }

    #[test]
    fn scalar_conversion_preserves_units_and_non_nan_number_bits() {
        let source_units = key_units("throw 42;");
        let max_units = vec![0xd800; MAX_STRING_UNITS];
        let cases = [
            (Scalar::Undefined, Value::Undefined),
            (Scalar::Null, Value::Null),
            (Scalar::Boolean(false), Value::Bool(false)),
            (Scalar::Boolean(true), Value::Bool(true)),
            (
                Scalar::String(&[0xd800, 0, 0xdfff]),
                Value::String(vec![0xd800, 0, 0xdfff]),
            ),
            (
                Scalar::String(&source_units),
                Value::String(source_units.clone()),
            ),
            (Scalar::String(&max_units), Value::String(max_units.clone())),
            (Scalar::NumberBits(1), Value::Number(f64::from_bits(1))),
            (
                Scalar::NumberBits(0x8000_0000_0000_0000),
                Value::Number(-0.0),
            ),
            (
                Scalar::NumberBits(0x7ff0_0000_0000_0000),
                Value::Number(f64::INFINITY),
            ),
            (
                Scalar::NumberBits(0xfff0_0000_0000_0000),
                Value::Number(f64::NEG_INFINITY),
            ),
            (
                Scalar::NumberBits(0xfff8_0123_4567_89ab),
                Value::Number(f64::from_bits(0x7ff8_0000_0000_0000)),
            ),
            (
                Scalar::NumberBits(0x7ff0_0000_0000_0001),
                Value::Number(f64::from_bits(0x7ff8_0000_0000_0000)),
            ),
        ];
        for (argument, expected) in cases {
            let (store, origin, token, promise) = fixture();
            let head = store.snapshot().unwrap().unwrap();
            let mut group = open_consumer(&store, &head, Lineage::new(LINEAGE_BYTES)).unwrap();
            assert!(matches!(
                run_resolver_delivery(
                    &mut group,
                    origin,
                    &token,
                    argument,
                    MAX_STRING_UNITS as u64 * 2,
                )
                .unwrap(),
                DeliveryProgress::Quiescent { .. }
            ));
            let mut heap = Heap::new(&mut group);
            let PromiseState::Settled(Completion::Fulfill(id)) =
                heap.promise_state(promise).unwrap()
            else {
                panic!("resolver did not settle Promise");
            };
            let actual = heap.promise_value(id).unwrap();
            if let (Value::Number(actual), Value::Number(expected)) = (&actual, &expected) {
                assert_eq!(actual.to_bits(), expected.to_bits());
            } else {
                assert_eq!(actual, expected);
            }
        }
    }

    struct Trace<'a> {
        group: MemoryGroup<'a>,
        lengths: Vec<Vec<u8>>,
        reads: Vec<Vec<u8>>,
        job_scripts: Vec<Option<ScriptId>>,
    }

    impl StoreGroup for Trace<'_> {
        fn checkpoint_format(&self) -> &str {
            self.group.checkpoint_format()
        }

        fn supports_consumer_message_delivery(&self) -> bool {
            self.group.supports_consumer_message_delivery()
        }

        fn consumer_lineage(&self) -> Option<[u8; 32]> {
            self.group.consumer_lineage()
        }

        fn fail_group(&mut self) {
            self.group.fail_group();
        }

        fn stage_group(&mut self, changes: &[Change]) -> Result<(), StoreError> {
            self.group.stage_group(changes)
        }

        fn begin_delivery(&mut self) -> Result<(), StoreError> {
            self.lengths.clear();
            self.reads.clear();
            self.job_scripts.clear();
            self.group.begin_delivery()
        }

        fn stage(&mut self, changes: &[Change], outputs: &[Output]) -> Result<(), StoreError> {
            for change in changes {
                if let Change::Put(key, bytes) = change {
                    if key.space == Space::Execution && key.key.starts_with(&job_key(0)[..9]) {
                        self.job_scripts
                            .push(decode_job(bytes).unwrap().active_script);
                    }
                }
            }
            self.group.stage(changes, outputs)
        }

        fn read(&mut self, keys: &[PointKey]) -> Result<Vec<Option<Vec<u8>>>, StoreError> {
            for key in keys {
                if key.space == Space::Code {
                    self.reads.push(key.key.clone());
                }
            }
            self.group.read(keys)
        }

        fn read_bounded(
            &mut self,
            key: &PointKey,
            max_bytes: usize,
        ) -> Result<Option<Vec<u8>>, StoreError> {
            if key.space == Space::Code {
                self.reads.push(key.key.clone());
            }
            self.group.read_bounded(key, max_bytes)
        }

        fn read_artifact_len(
            &mut self,
            key: &PointKey,
            max_bytes: usize,
        ) -> Result<Option<usize>, StoreError> {
            self.lengths.push(key.key.clone());
            self.group.read_artifact_len(key, max_bytes)
        }

        fn finish_delivery(&mut self) -> Result<(), StoreError> {
            self.group.finish_delivery()
        }

        fn discard_delivery(&mut self) -> Result<(), StoreError> {
            self.group.discard_delivery()
        }

        fn discard(self) -> Result<(), StoreError> {
            self.group.discard()
        }

        fn commit(self, next: NextHead, retire: &[String]) -> Publication {
            self.group.commit(next, retire)
        }
    }

    #[test]
    fn continuation_and_nested_evaluation_precharge_code_and_bind_their_own_jobs() {
        let store = MemoryStore::new();
        let lineage = Lineage::new(LINEAGE_BYTES);
        let origin = Origin::new(lineage, ORIGIN);
        let mut setup = store.begin(None).unwrap();
        initialize_consumer(&mut setup, lineage).unwrap();
        create_exponentiation_compartment(
            &mut setup,
            ORIGIN,
            &[Endowment {
                name: "out".into(),
                tag: 9,
            }],
        )
        .unwrap();
        let initialize = "var child = new Compartment({ out: out });";
        let nested = "Promise.resolve(9).then(function (x) { out(new Uint8Array([x])); });";
        let suspend = format!(
            "{SETUP}
             (async function () {{
                 var x = await p;
                 child.evaluate({nested:?});
                 out(new Uint8Array([x]));
             }})();"
        );
        for source in [initialize, &suspend] {
            let artifact = compile_artifact_for_profile(source, PROFILE).unwrap();
            install_for_profile(&mut setup, ORIGIN, &artifact, PROFILE).unwrap();
            assert!(matches!(
                run_delivery(&mut setup, ORIGIN, source, 20_000).unwrap(),
                DeliveryProgress::Quiescent { .. }
            ));
        }
        let continuation = compile_artifact_for_profile(&suspend, PROFILE).unwrap();
        let nested = compile_artifact_for_profile(nested, PROFILE).unwrap();
        admit_guest_compartment(&mut setup, ORIGIN, "child", &nested).unwrap();
        let pin = retain_resolver(
            &mut setup,
            origin,
            &key_units("reply"),
            PinEntropy::new([0x19; 16]),
            "setup",
        )
        .unwrap()
        .unwrap();
        assert!(matches!(
            setup.commit(
                NextHead {
                    revision: "setup".into(),
                    format_version: crate::store::CONSUMER_MESSAGE_DELIVERY_FORMAT.into(),
                    consumer: vec![],
                },
                &[],
            ),
            Publication::Committed(_)
        ));
        let head = store.snapshot().unwrap().unwrap();
        let token = recover_resolver(&store, &head, origin, pin.serial())
            .unwrap()
            .unwrap();
        let mut trace = Trace {
            group: open_consumer(&store, &head, lineage).unwrap(),
            lengths: vec![],
            reads: vec![],
            job_scripts: vec![],
        };

        let continuation_id = continuation.identity().to_vec();
        let nested_id = nested.identity().to_vec();
        let argument = Scalar::NumberBits(42.0f64.to_bits());
        let mut budget = 0;
        for (id, charge) in [
            (&continuation_id, continuation.bytes().len() as u64),
            (&nested_id, (nested.bytes().len() as u64).div_ceil(64)),
        ] {
            loop {
                assert!(budget < 20_000, "code length lookup was never reached");
                let result =
                    run_resolver_delivery(&mut trace, origin, &token, argument, budget).unwrap();
                assert!(matches!(result, DeliveryProgress::FuelExhausted { .. }));
                if trace.lengths.contains(id) {
                    assert!(!trace.reads.contains(id));
                    break;
                }
                budget += 1;
            }
            assert!(matches!(
                run_resolver_delivery(&mut trace, origin, &token, argument, budget + charge - 1)
                    .unwrap(),
                DeliveryProgress::FuelExhausted { .. }
            ));
            assert!(!trace.reads.contains(id));
            budget += charge;
            assert!(matches!(
                run_resolver_delivery(&mut trace, origin, &token, argument, budget).unwrap(),
                DeliveryProgress::FuelExhausted { .. }
            ));
            assert!(trace.reads.contains(id));
        }

        assert!(matches!(
            run_resolver_delivery(&mut trace, origin, &token, argument, 20_000).unwrap(),
            DeliveryProgress::Quiescent { .. }
        ));
        assert_eq!(trace.lengths, [continuation_id.clone(), nested_id.clone()]);
        assert_eq!(
            trace
                .reads
                .iter()
                .filter(|id| id.len() == 32)
                .cloned()
                .collect::<Vec<_>>(),
            [continuation_id, nested_id],
        );
        assert!(matches!(trace.job_scripts.as_slice(), [None, Some(_)]));
        assert!(matches!(
            trace.commit(
                NextHead {
                    revision: "reply".into(),
                    format_version: crate::store::CONSUMER_MESSAGE_DELIVERY_FORMAT.into(),
                    consumer: vec![],
                },
                &[],
            ),
            Publication::Committed(_)
        ));
        let head = store.snapshot().unwrap().unwrap();
        let batch = store.batch(&head, "reply").unwrap().unwrap();
        assert_eq!(
            batch
                .iter()
                .map(|record| record.payload[0])
                .collect::<Vec<_>>(),
            [42, 9]
        );
    }
}
