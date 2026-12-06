#![cfg(feature = "native-delivery")]

use endo::ironhorse_delivery::{DeliveryMachine, Error, Limits, Program};
use ironhorse_compile::{compile_atoms_goal, Goal};
use ironhorse_store_sqlite::SqliteHeapStore;
use ironhorse_vm::{
    parse_symbols_checked, DeliveryCompletion, DeliveryError, DeliveryLimits, Halt, Interp,
};

const FUEL: u64 = 1_000_000;
const TAG: u32 = 7;
const SEED: &str = r#"
    "use strict";
    globalThis.home = 90;
    emit(new Uint8Array([11]));
"#;
const CHILD: &str = r#""use strict"; globalThis.child = new Compartment();"#;
const OBSERVE: &str = r#"
    "use strict";
    emit(new Uint8Array([globalThis.home, typeof globalThis.child === "undefined" ? 1 : 0]));
"#;
const ENTRIES: &[(&str, &str)] = &[("seed", SEED), ("child", CHILD), ("observe", OBSERVE)];

#[test]
fn guest_child_refusal_preserves_the_published_sqlite_predecessor() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("child.sqlite");
    let program = || Program::compile(ENTRIES, TAG).unwrap();
    let open = || SqliteHeapStore::open_publication(&path, program().profile()).unwrap();
    let mut machine = DeliveryMachine::create(open(), program(), Limits::default(), b"").unwrap();

    machine.deliver(1, "seed", FUEL).unwrap();
    machine.publish([1; 16], b"seed").unwrap();
    let predecessor = machine.committed().unwrap();
    assert_eq!(predecessor.frontier, 1);
    assert_eq!(predecessor.pending.len(), 1);
    let effects = &predecessor.pending[0].effects;
    assert_eq!(effects.len(), 1);
    assert_eq!(
        (effects[0].tag, effects[0].bytes.as_slice()),
        (TAG, &[11][..])
    );

    let refusal = machine.deliver(2, "child", FUEL).unwrap_err();
    println!("native DeliveryMachine refusal: {refusal:?}");
    assert!(matches!(refusal, Error::Engine("native delivery failed")));
    assert_eq!(machine.usage().inputs, 0);
    assert_eq!(machine.usage().output_records, 0);
    assert_eq!(machine.committed().unwrap(), predecessor);

    let receipt = machine.deliver(2, "observe", FUEL).unwrap();
    assert_eq!(machine.committed().unwrap(), predecessor);
    machine.publish([2; 16], b"observe").unwrap();
    let successor = machine.committed().unwrap();
    assert_eq!(successor.frontier, 2);
    assert_ne!(successor.head, predecessor.head);
    assert_eq!(successor.pending.len(), 2);
    assert_eq!(successor.pending[0], predecessor.pending[0]);
    let effects = &successor.pending[1].effects;
    assert_eq!(effects.len(), 1);
    assert_eq!(
        (effects[0].tag, effects[0].bytes.as_slice()),
        (TAG, &[90, 1][..])
    );
    machine.into_store().close().unwrap();

    let reopened = DeliveryMachine::resume(open(), program(), Limits::default()).unwrap();
    assert_eq!(reopened.committed().unwrap(), successor);
    println!(
        "healthy delivery raw={} whole={} effects={:?}",
        receipt.raw, receipt.whole, effects[0].bytes
    );
}

#[test]
fn ordinary_native_vm_reports_the_guest_compartment_refusal() {
    let compile = |source| {
        let (code, symbols) = compile_atoms_goal(source, Goal::Script, true).unwrap();
        (code, parse_symbols_checked(&symbols).unwrap())
    };
    let (boot, names) = compile("lockdown();");
    let mut vm = Interp::new();
    vm.link_intrinsics(&names);
    vm.install_native_delivery_emit(TAG).unwrap();
    assert!(vm.run(&boot).completed && vm.is_quiescent());

    let limits = DeliveryLimits {
        fuel: FUEL,
        max_output_records: Limits::default().max_output_records,
        max_output_bytes: Limits::default().max_output_bytes,
    };
    let (seed, names) = compile(SEED);
    let seed = vm.relink_native_delivery(&seed, &names).unwrap();
    let seeded = vm.run_native_delivery(seed.into(), limits).unwrap();
    assert_eq!(seeded.completion, DeliveryCompletion::Return);
    let (child, names) = compile(CHILD);
    let child = vm.relink_native_delivery(&child, &names).unwrap();
    let refusal = vm.run_native_delivery(child.into(), limits).unwrap_err();
    println!("native VM refusal: {refusal:?}");
    assert_eq!(
        refusal,
        DeliveryError::Operational(Halt::Refused("delivery:guest-compartment"))
    );
}
