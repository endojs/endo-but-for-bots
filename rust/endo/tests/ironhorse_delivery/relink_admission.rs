#![forbid(unsafe_code)]

use endo::ironhorse_delivery::{DeliveryMachine, Error, Limits, Program};
use ironhorse_snapshot::store::MemoryStore;

#[test]
fn a_relink_admission_refusal_keeps_the_staged_prefix_and_its_reservation() {
    let many_new_names = (0..2_000)
        .map(|i| format!("globalThis.admissionBoundaryFreshName{i};"))
        .collect::<String>();
    let entries = [
        (
            "fill_property_ids",
            "for (let i = 0; i < 63000; ++i) {
                    let object = {};
                    object[Symbol()] = 1;
                }
                emit(new Uint8Array([41]));",
        ),
        ("unknown_binding", many_new_names.as_str()),
        ("work_exhaustion", "for (;;) {}"),
    ];
    let fresh = |limits| {
        DeliveryMachine::create(
            MemoryStore::new(),
            Program::compile(&entries, 7).unwrap(),
            limits,
            b"",
        )
        .unwrap()
    };
    let mut probe = fresh(Limits::default());
    probe
        .deliver(1, "fill_property_ids", 1_000_000_000)
        .unwrap();
    let max_recovery_work = probe.usage().recovery_reserve;
    drop(probe);

    let mut machine = fresh(Limits {
        max_recovery_work,
        ..Limits::default()
    });
    machine
        .deliver(1, "fill_property_ids", 1_000_000_000)
        .unwrap();

    let before = machine.usage();
    let refused = machine.deliver(2, "unknown_binding", 100_000);
    eprintln!(
        "refused: {refused:?}\nbefore: {before:?}\nafter: {:?}",
        machine.usage()
    );
    assert!(matches!(refused, Err(Error::Rejected("VM entry refused"))));
    let after = machine.usage();
    let next = machine.deliver(2, "work_exhaustion", 20);
    eprintln!("next: {next:?}");

    machine.publish([1; 16], b"one").unwrap();
    let committed = machine.committed().unwrap();
    assert_eq!(committed.frontier, 1);
    assert_eq!(committed.pending[0].effects[0].bytes, [41]);
    assert!(matches!(next, Err(Error::Fuel { .. })));
    assert_eq!(after.recovery_attempts, before.recovery_attempts);
    assert_eq!(after.recovery_spent, before.recovery_spent);
}
