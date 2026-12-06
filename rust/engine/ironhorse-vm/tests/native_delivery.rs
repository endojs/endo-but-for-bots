//! Oracle-free controls for the opt-in native delivery boundary.
#![cfg(feature = "deterministic-math")]

use ironhorse_vm::{DeliveryCompletion, DeliveryError, DeliveryLimits, DeliveryQuota, Interp};
use std::rc::Rc;

fn linked(vm: &mut Interp, source: &str) -> Rc<[u8]> {
    let (code, symbols) = ironhorse_compile::compile_atoms(source).unwrap();
    vm.relink_crank(&code, &ironhorse_vm::parse_symbols(&symbols))
        .unwrap()
        .into()
}

fn machine() -> Interp {
    let mut vm = Interp::new();
    vm.install_native_delivery_emit(7).unwrap();
    vm
}

const LIMITS: DeliveryLimits = DeliveryLimits {
    fuel: 1_000_000,
    max_output_records: 10,
    max_output_bytes: 1024,
};

#[test]
fn throw_drains_fifo_and_current_view_bytes_are_copied() {
    let mut vm = machine();
    let code = linked(
        &mut vm,
        "'use strict';
         var b = new Uint8Array([99, 41, 42, 98]);
         var v = new Uint8Array(b.buffer, 1, 2);
         emit(v);
         Promise.resolve().then(() => {
             emit(v);
             Promise.resolve().then(() => emit(new Uint8Array([30])));
         });
         Promise.resolve().then(() => {
             emit(new Uint8Array([20]));
             throw 2;
         });
         b[1] = 51;
         b[2] = 52;
         throw {get toString() { emit(new Uint8Array([255])); }};",
    );
    let outcome = vm.run_native_delivery(code, LIMITS).unwrap();
    assert_eq!(outcome.completion, DeliveryCompletion::Throw);
    assert_eq!(
        outcome
            .outputs
            .iter()
            .map(|record| (record.tag, record.bytes.as_slice()))
            .collect::<Vec<_>>(),
        vec![
            (7, &[41, 42][..]),
            (7, &[51, 52][..]),
            (7, &[20][..]),
            (7, &[30][..]),
        ],
    );
    assert!(vm.is_quiescent());
}

#[test]
fn fuel_counts_script_and_jobs_with_a_final_settled_check() {
    const SOURCE: &str = "'use strict';
         Promise.resolve().then(() => emit(new Uint8Array([10])));
         throw 42;";
    let run = |fuel| {
        let mut vm = machine();
        let code = linked(&mut vm, SOURCE);
        vm.run_native_delivery(code, DeliveryLimits { fuel, ..LIMITS })
    };
    let outcome = run(LIMITS.fuel).unwrap();
    let receipt = outcome.receipt;
    assert!(receipt.whole > 0);
    assert_eq!(receipt.whole, receipt.raw >> 16);
    let exact = run(receipt.whole).unwrap();
    assert_eq!(exact.receipt.raw, receipt.raw);
    assert_eq!(exact.receipt.remaining, 0);
    assert!(matches!(
        run(receipt.whole - 1),
        Err(DeliveryError::Fuel { .. })
    ));
}

#[test]
fn empty_views_consume_record_quota_and_invalid_views_do_not() {
    let mut vm = machine();
    let code = linked(
        &mut vm,
        "'use strict';
         for (const args of [[], [new Uint16Array(0)], [new Proxy(new Uint8Array(0), {})],
                             [new Uint8Array(0), 2]]) {
             try { emit(...args); } catch (error) {
                 if (error instanceof TypeError) continue;
                 throw error;
             }
             throw 1;
         }
         emit(new Uint8Array(0));",
    );
    let limits = DeliveryLimits {
        max_output_records: 1,
        max_output_bytes: 0,
        ..LIMITS
    };
    let outcome = vm.run_native_delivery(code.clone(), limits).unwrap();
    assert_eq!(outcome.completion, DeliveryCompletion::Return);
    assert_eq!(outcome.outputs.len(), 1);
    assert!(outcome.outputs[0].bytes.is_empty());
    assert!(matches!(
        vm.run_native_delivery(
            code,
            DeliveryLimits {
                max_output_records: 0,
                ..limits
            }
        ),
        Err(DeliveryError::Quota {
            resource: DeliveryQuota::OutputRecords,
            limit: 0,
            ..
        })
    ));
}
