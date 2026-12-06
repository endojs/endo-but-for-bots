#![forbid(unsafe_code)]

use endo::ironhorse_delivery::{DeliveryMachine, Limits, Program};
use ironhorse_snapshot::store::MemoryStore;

fn main() {
    let catalog = || {
        Program::compile_reference(
            &[
                (
                    "select",
                    r#"{
                    const value = m.get(k);
                    emit(new Uint8Array([value.marker, typeof pin === "function"]));
                }"#,
                ),
                (
                    "resolve",
                    r#"{
                    const n = typeof pin === "function" ? pin().marker : 0;
                    emit(new Uint8Array([n]));
                }"#,
                ),
            ],
            7,
            "globalThis.k = {}; globalThis.m = new Map([[k, {marker: 41}]]);",
        )
        .unwrap()
    };
    let mut vm = DeliveryMachine::create_indexed(
        MemoryStore::new_reference_publication(),
        catalog(),
        Limits::default(),
        b"",
    )
    .unwrap();
    vm.deliver(1, "select", 100_000).unwrap();
    vm.publish([1; 16], b"selected").unwrap();
    let mut vm =
        DeliveryMachine::resume_indexed(vm.into_store(), catalog(), Limits::default()).unwrap();
    vm.deliver(2, "resolve", 100_000).unwrap();
    vm.publish([2; 16], b"reopened").unwrap();
    let state = vm.committed().unwrap();
    println!(
        "marker and service availability: {:?}",
        state.pending[0].effects[0].bytes
    );
    println!(
        "resolution after reopen: {:?}",
        state.pending[1].effects[0].bytes
    );
}
