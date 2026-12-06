//! Authoritative Array discovery at the D1 settlement points.
use super::*;
use crate::{value::SlotIndex, DeliveryCompletion, DeliveryControl, DeliveryLimits};
use std::sync::{atomic::AtomicBool, Arc};

const UNIT: u128 = 16_384;
const FILLER_NAMES: usize = 12;

fn push_named(vm: &mut Interp, owner: SlotIndex, id: u16, mut slot: Slot) {
    slot.id = id;
    slot.next = vm.slots.get(owner).next;
    let index = vm.slots.alloc(slot);
    vm.slots.get_mut(owner).next = index;
}

struct GuardSeed {
    vm: Interp,
    array: SlotIndex,
    iterator_id: u16,
}

impl GuardSeed {
    fn new(shadow: bool) -> Self {
        let mut vm = Interp::new();
        let names = ["next".into(), "0".into()]
            .into_iter()
            .chain((0..FILLER_NAMES).map(|n| format!("filler{n}").into()))
            .collect::<Vec<_>>();
        vm.link_intrinsics(&names);
        let iterator_id = vm.well_known_symbol_property_id("iterator").unwrap();
        let next_id = *vm.symbol_ids.get("next").unwrap();
        let zero_id = *vm.symbol_ids.get("0").unwrap();
        let values = vm
            .slots
            .get(vm.find_property(vm.array_proto, iterator_id).unwrap());
        let next = vm
            .slots
            .get(vm.find_property(vm.array_iterator_proto, next_id).unwrap());

        // Isolate the three owners whose slot counts are checked. Each
        // fixture still uses the actual boot function identities.
        let iter_proto = vm.slots.alloc(Slot::instance(SlotIndex::NULL));
        vm.array_iterator_proto = iter_proto;
        push_named(&mut vm, iter_proto, next_id, next);
        let proto = vm.slots.alloc(Slot::instance(SlotIndex::NULL));
        vm.set_own_accessor_unmetered(proto, zero_id, Some(values), None);
        let array = vm.new_array_unmetered();
        vm.slots.get_mut(array).value = Payload::Reference(proto);
        vm.arrays.get_mut(&array).unwrap().length = 2;
        push_named(&mut vm, array, iterator_id, values);
        for n in 0..FILLER_NAMES {
            let id = *vm.symbol_ids.get(format!("filler{n}")).unwrap();
            let mut slot = Slot::integer(7);
            if n == 0 {
                slot.flag = XS_INTERNAL_FLAG;
            }
            push_named(&mut vm, array, id, slot);
        }
        if shadow {
            push_named(&mut vm, array, zero_id, Slot::integer(9));
        }
        Self {
            vm,
            array,
            iterator_id,
        }
    }

    fn arm(&mut self, fuel: u64, control: DeliveryControl) {
        self.vm.meter.delivery = Some(Box::new(delivery::DeliveryRuntime::new(
            DeliveryLimits {
                fuel,
                max_output_records: 0,
                max_output_bytes: 0,
            },
            control,
            0,
            delivery::DeliverySchedule::CombinedDiscovery,
        )));
    }

    fn guard(&mut self) -> (Result<bool, Step>, u128) {
        let eligible = self.vm.array_can_snapshot_intrinsic_values(self.array);
        let raw = self.vm.meter.delivery.take().unwrap().raw;
        (eligible, raw)
    }
}

#[test]
fn d1_guard_counts_shadow_searches_with_cold_and_warm_property_lookup() {
    for shadow in [false, true] {
        for warm in [false, true] {
            let mut seed = GuardSeed::new(shadow);
            if warm {
                // The iterator id lies past the short scan. An exact-id miss
                // and this hit both run the ordinary derived property lookup.
                let zero_id = *seed.vm.symbol_ids.get("0").unwrap();
                let _ = seed.vm.find_property(seed.array, zero_id);
                assert!(seed
                    .vm
                    .find_property(seed.array, seed.iterator_id)
                    .is_some());
            }
            let receiver_slots = FILLER_NAMES as u128 + 1 + u128::from(shadow);
            let next = 2;
            let iterator = 1 + receiver_slots;
            let eligibility = 1 + receiver_slots + 2;
            let shadow_search = 1 + if shadow { 1 } else { receiver_slots };
            let expected_raw = UNIT * (next + iterator + eligibility + shadow_search);
            seed.arm(
                (expected_raw >> 16).try_into().unwrap(),
                DeliveryControl::default(),
            );
            let (eligible, raw) = seed.guard();
            assert_eq!(eligible.expect("funded guard"), shadow);
            assert_eq!(raw, expected_raw);
        }
    }
}

#[test]
fn d1_guard_short_circuits_on_a_next_accessor_and_checks_each_visit() {
    let mut seed = GuardSeed::new(false);
    let next_id = *seed.vm.symbol_ids.get("next").unwrap();
    let proto = seed.vm.array_iterator_proto;
    let next = seed
        .vm
        .slots
        .get(seed.vm.find_property(proto, next_id).unwrap());
    seed.vm
        .set_own_accessor_unmetered(proto, next_id, Some(next), None);
    seed.arm(1_000_000, DeliveryControl::default());
    let (eligible, raw) = seed.guard();
    assert!(!eligible.expect("funded guard"));
    assert_eq!(raw, 2 * UNIT);

    let mut seed = GuardSeed::new(false);
    seed.arm(0, DeliveryControl::default());
    let (eligible, raw) = seed.guard();
    assert!(matches!(eligible, Err(Step::Host(Halt::MeterAbort))));
    assert_eq!(raw, 4 * UNIT);

    let mut seed = GuardSeed::new(false);
    seed.arm(
        1_000_000,
        DeliveryControl {
            cancellation: Some(Arc::new(AtomicBool::new(true))),
            ..DeliveryControl::default()
        },
    );
    let (eligible, raw) = seed.guard();
    assert!(matches!(eligible, Err(Step::Host(Halt::MeterAbort))));
    assert_eq!(raw, UNIT);
}

#[test]
fn d1_iteration_observes_the_getter_result_and_receiver_mutation() {
    let mut vm = Interp::new();
    let source = r#"'use strict';
        const array = [7, 9];
        let count = 0;
        const values = Array.prototype.values;
        Object.defineProperty(array, Symbol.iterator, {
            get() {
                if (this !== array) throw new Error('receiver');
                count++;
                this.length = 1;
                return values;
            }
        });
        const result = new Uint8Array(array);
        if (count !== 1 || result.length !== 1 || result[0] !== 7) throw new Error('result');"#;
    let (code, names) = ironhorse_compile::compile_atoms(source).unwrap();
    let code = vm
        .relink_native_delivery(&code, &crate::parse_symbols(&names))
        .unwrap();
    let outcome = vm
        .run_combined_delivery_controlled(
            code.into(),
            DeliveryLimits {
                fuel: 1_000_000,
                max_output_records: 0,
                max_output_bytes: 0,
            },
            DeliveryControl::default(),
        )
        .expect("funded delivery");
    assert_eq!(outcome.completion, DeliveryCompletion::Return);
}
