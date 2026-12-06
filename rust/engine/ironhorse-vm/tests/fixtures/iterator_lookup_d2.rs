//! Interruption before an ordinary D2 record access.
use super::*;
use crate::{value::SlotIndex, DeliveryControl, DeliveryLimits};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};

fn arm(vm: &mut Interp, fuel: u64, cancellation: Option<Arc<AtomicBool>>) {
    vm.meter.delivery = Some(Box::new(delivery::DeliveryRuntime::new(
        DeliveryLimits {
            fuel,
            max_output_records: 0,
            max_output_bytes: 0,
        },
        DeliveryControl {
            cancellation,
            ..DeliveryControl::default()
        },
        0,
        delivery::DeliverySchedule::CombinedLookup,
    )));
}

#[test]
fn cancellation_precedes_the_first_ordinary_owner_load() {
    let mut vm = Interp::new();
    let id = vm.intern_static_key("next");
    let unreadable = SlotIndex(vm.slots.capacity());
    let receiver = Slot::of(Kind::Reference, Payload::Reference(unreadable));
    let flag = Arc::new(AtomicBool::new(true));
    arm(&mut vm, 1_000, Some(Arc::clone(&flag)));

    assert!(matches!(
        vm.typed_array_iterator_get(&[], unreadable, id, receiver),
        Err(Step::Host(Halt::MeterAbort))
    ));
    assert_eq!(vm.native_depth, 0);
    let mut meter = vm.meter.delivery.take().unwrap();
    assert_eq!(meter.raw, 16_384);
    flag.store(false, Ordering::Relaxed);
    assert_eq!(meter.check(), MeterCheck::Abort);
}

#[test]
fn fuel_exhaustion_precedes_the_unfunded_named_record_load() {
    let mut vm = Interp::new();
    let id = vm.intern_static_key("next");
    let filler = vm.intern_static_key("filler");
    let owner = vm.slots.alloc(Slot::instance(SlotIndex::NULL));
    let mut slot = Slot::integer(0);
    slot.id = filler;
    let tail = vm.slots.alloc(slot);
    slot.next = tail;
    let head = vm.slots.alloc(slot);
    // The fourth unit crosses the first fuel boundary. Loading its record
    // before the check would index an unreadable slot.
    vm.slots.get_mut(tail).next = SlotIndex(vm.slots.capacity());
    vm.slots.get_mut(owner).next = head;
    let receiver = Slot::of(Kind::Reference, Payload::Reference(owner));
    arm(&mut vm, 0, None);

    assert!(matches!(
        vm.typed_array_iterator_get(&[], owner, id, receiver),
        Err(Step::Host(Halt::MeterAbort))
    ));
    assert_eq!(vm.native_depth, 0);
    assert_eq!(vm.meter.delivery.take().unwrap().raw, 65_536);
}

#[test]
fn first_matching_raw_id_wins_even_with_an_internal_flag() {
    let mut vm = Interp::new();
    let id = vm.intern_static_key("next");
    let owner = vm.slots.alloc(Slot::instance(SlotIndex::NULL));
    let mut slot = Slot::integer(7);
    slot.id = id;
    let older = vm.slots.alloc(slot);
    let mut slot = Slot::integer(9);
    slot.id = id;
    slot.flag = XS_INTERNAL_FLAG;
    slot.next = older;
    let newer = vm.slots.alloc(slot);
    vm.slots.get_mut(owner).next = newer;
    let receiver = Slot::of(Kind::Reference, Payload::Reference(owner));
    let legacy = vm.mop_get(&[], owner, id, receiver).expect("legacy read");
    assert!(matches!(legacy.value, Payload::Integer(9)));

    arm(&mut vm, 0, None);
    let d2 = vm
        .typed_array_iterator_get(&[], owner, id, receiver)
        .expect("funded read");
    assert!(matches!(d2.value, Payload::Integer(9)));
    assert_eq!(vm.meter.delivery.take().unwrap().raw, 32_768);
}
