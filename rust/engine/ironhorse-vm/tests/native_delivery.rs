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
    for expression in [
        "emit()",
        "emit(new Uint16Array(0))",
        "emit(new Proxy(new Uint8Array(0), {}))",
        "emit(new Uint8Array(0), 2)",
    ] {
        let code = linked(
            &mut vm,
            &format!(
                "'use strict'; let outcome = false;
                 try {{ {expression}; }} catch (error) {{ outcome = error instanceof TypeError; }}
                 if (!outcome) throw 1;"
            ),
        );
        let outcome = vm.run_native_delivery(code, LIMITS).unwrap();
        assert_eq!(
            outcome.completion,
            DeliveryCompletion::Return,
            "{expression}"
        );
        assert!(outcome.outputs.is_empty(), "{expression}");
    }
    let code = linked(&mut vm, "'use strict'; emit(new Uint8Array(0));");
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

#[test]
fn silent_finalizers_and_pending_await_are_quiescent() {
    let mut vm = machine();
    let seed = linked(
        &mut vm,
        "'use strict';
         globalThis.registry = new FinalizationRegistry(() => {
             globalThis.cleaned = true;
         });
         registry.register({}, 1);
         const pending = new Promise(resolve => { globalThis.release = resolve; });
         (async () => emit(new Uint8Array([await pending])))();",
    );
    let result = vm.run_native_delivery(seed, LIMITS).unwrap();
    assert!(result.outputs.is_empty());
    assert!(vm.is_quiescent());
    vm.collect_garbage().unwrap();
    assert!(vm.finalization_cleanup_pending());

    let code = linked(
        &mut vm,
        "'use strict'; if (globalThis.cleaned) throw 1; release(40);",
    );
    let result = vm.run_native_delivery(code, LIMITS).unwrap();
    assert_eq!(result.completion, DeliveryCompletion::Return);
    assert_eq!(result.outputs[0].bytes, [40]);
    assert!(vm.finalization_cleanup_pending());
    assert!(vm.is_quiescent());
}

#[test]
fn legacy_credit_paths_keep_the_same_settled_bill() {
    for source in [
        "'use strict'; (async () => { await Promise.resolve(1); })(); 0;",
        "'use strict';
         const p = Promise.resolve(1);
         Object.defineProperty(p, 'constructor', {get() {
             for (let i = 0; i < 4; i++) {}
             return Promise;
         }});
         (async () => { await p; })(); 0;",
        "'use strict'; Promise.resolve().then(() => { throw 1; }); 0;",
        "'use strict'; try { Object.prototype.valueOf.call(null) } catch (e) {}",
        "'use strict'; try { Object.getPrototypeOf(new Proxy({}, {getPrototypeOf: 1})); } catch (e) {}",
        "'use strict'; 'ab'.split(/(?:)/); 0;",
    ] {
        let mut legacy = Interp::new();
        let legacy_code = linked(&mut legacy, source);
        let expected = legacy.run(&legacy_code);
        assert!(expected.completed, "{source}: {:?}", expected.halt);
        let fuel = expected.meter_raw_this_run >> 16;

        let mut vm = Interp::new();
        let code = linked(&mut vm, source);
        let result = vm
            .run_native_delivery(code, DeliveryLimits { fuel, ..LIMITS })
            .unwrap_or_else(|error| panic!("{source}: {error:?}"));
        assert_eq!(result.receipt.raw, expected.meter_raw_this_run, "{source}");
        assert_eq!(result.receipt.remaining, 0, "{source}");
    }
}

#[test]
fn input_admission_and_operational_stops_leave_the_machine_untouched() {
    use ironhorse_vm::DeliveryControl;
    use std::{
        sync::{atomic::AtomicBool, Arc},
        time::Instant,
    };

    let mut vm = machine();
    let strict = linked(&mut vm, "'use strict'; emit(new Uint8Array([1]));");
    let sloppy = linked(&mut vm, "emit(new Uint8Array([2]));");
    let credit_limit = u64::MAX >> 16;
    assert!(matches!(
        vm.run_native_delivery(
            strict.clone(),
            DeliveryLimits {
                fuel: credit_limit + 1,
                ..LIMITS
            }
        ),
        Err(DeliveryError::Admission(_))
    ));
    assert!(matches!(
        vm.run_native_delivery(sloppy, LIMITS),
        Err(DeliveryError::Admission(_))
    ));
    assert_eq!(
        vm.run_native_delivery_controlled(
            strict.clone(),
            LIMITS,
            DeliveryControl {
                cancellation: Some(Arc::new(AtomicBool::new(true))),
                ..DeliveryControl::default()
            }
        ),
        Err(DeliveryError::Cancelled)
    );
    assert_eq!(
        vm.run_native_delivery_controlled(
            strict.clone(),
            LIMITS,
            DeliveryControl {
                deadline: Some(Instant::now()),
                ..DeliveryControl::default()
            }
        ),
        Err(DeliveryError::TimedOut)
    );
    let result = vm
        .run_native_delivery(
            strict,
            DeliveryLimits {
                fuel: credit_limit,
                ..LIMITS
            },
        )
        .unwrap();
    assert_eq!(result.outputs[0].bytes, [1]);
}

#[test]
fn byte_quota_and_fuel_both_refuse_before_copy() {
    let run = |fuel, max_output_bytes| {
        let mut vm = machine();
        let code = linked(
            &mut vm,
            "'use strict';
             const payload = new Uint8Array(128);
             emit(new Uint8Array([88]));
             globalThis.staged = 'yes';
             try { emit(payload); throw 42; }
             catch (e) {
                 globalThis.caught = 'yes';
                 emit(new Uint8Array([1]));
             }
             finally { globalThis.finallyRan = 'yes'; }",
        );
        let result = vm.run_native_delivery(
            code,
            DeliveryLimits {
                fuel,
                max_output_bytes,
                ..LIMITS
            },
        );
        assert_eq!(vm.global_string("staged").as_deref(), Some("yes"));
        let handlers_ran = result.is_ok().then_some("yes");
        assert_eq!(vm.global_string("caught").as_deref(), handlers_ran);
        assert_eq!(vm.global_string("finallyRan").as_deref(), handlers_ran);
        result
    };
    let completed = run(LIMITS.fuel, LIMITS.max_output_bytes).unwrap();
    assert_eq!(completed.completion, DeliveryCompletion::Return);
    assert_eq!(completed.outputs.len(), 3);
    assert_eq!(completed.outputs[0].bytes, [88]);
    assert_eq!(completed.outputs[1].bytes, [0; 128]);
    assert_eq!(completed.outputs[2].bytes, [1]);

    let quota_use = run(LIMITS.fuel, 128).unwrap_err();
    let DeliveryError::Quota {
        resource: DeliveryQuota::OutputBytes,
        limit: 128,
        receipt,
    } = quota_use
    else {
        panic!("unexpected output refusal: {quota_use:?}");
    };
    assert!(matches!(
        run(receipt.whole - 1, 128),
        Err(DeliveryError::Fuel {
            attempted_raw: Some(_),
            ..
        })
    ));
}

#[test]
fn outbound_validation_rejects_shared_detached_and_out_of_bounds_views() {
    let mut vm = machine();
    for (setup, expression) in [
        ("const b = new SharedArrayBuffer(1);", "new Uint8Array(b)"),
        (
            "const b = new ArrayBuffer(1); const v = new Uint8Array(b); b.transfer();",
            "v",
        ),
        (
            "const b = new ArrayBuffer(2, {maxByteLength: 4});
          const v = new Uint8Array(b, 1, 1); b.resize(0);",
            "v",
        ),
    ] {
        let code = linked(
            &mut vm,
            &format!(
                "'use strict'; {setup}
             let rejected = false;
             try {{ emit({expression}); }} catch (e) {{ rejected = e instanceof TypeError; }}
             if (!rejected) throw 1;"
            ),
        );
        let result = vm.run_native_delivery(code, LIMITS).unwrap();
        assert_eq!(result.completion, DeliveryCompletion::Return, "{setup}");
        assert!(result.outputs.is_empty(), "{setup}");
    }
}

#[test]
fn fuel_interrupts_regexp_work_before_the_match_completes() {
    let mut vm = Interp::new();
    let code = linked(
        &mut vm,
        "'use strict'; /(a+)+$/.test('aaaaaaaaaaaaaaaaaaaab');",
    );
    let limits = DeliveryLimits {
        fuel: 50_000,
        ..LIMITS
    };
    let result = vm.run_native_delivery(code, limits).unwrap_err();
    let DeliveryError::Fuel {
        attempted_whole: Some(attempted),
        ..
    } = result
    else {
        panic!("unexpected matcher refusal: {result:?}");
    };
    assert!(attempted > limits.fuel && attempted < limits.fuel + 10_000);
}

#[test]
fn outbound_copy_prices_only_the_current_length() {
    use ironhorse_vm::delivery_copy_debit;

    for (length, raw) in [(0, 16), (1, 16_408), (8, 131_096), (9, 147_488)] {
        assert_eq!(delivery_copy_debit(length), Some(raw));
    }
    assert_eq!(delivery_copy_debit(u64::MAX), None);
}

#[test]
fn periodic_and_recovery_dispatch_checks_start_at_the_current_delivery() {
    use ironhorse_vm::DeliveryControl;

    let mut vm = Interp::new();
    let code = linked(
        &mut vm,
        &format!("'use strict'; {}", "globalThis;".repeat(4_300)),
    );
    let expected = vm.run_native_delivery(code.clone(), LIMITS).unwrap();
    assert!(expected.dispatched > 4096);
    assert!(expected.gross_raw >= u128::from(expected.receipt.raw));
    let limits = DeliveryLimits {
        fuel: 4000,
        ..LIMITS
    };
    let observed = vm.run_native_delivery(code, limits).unwrap_err();

    let mut fresh = Interp::new();
    let code = linked(
        &mut fresh,
        &format!("'use strict'; {}", "globalThis;".repeat(4_300)),
    );
    let fresh_error = fresh.run_native_delivery(code, limits).unwrap_err();
    assert_eq!(fresh_error, observed);
    assert!(matches!(observed, DeliveryError::Fuel { .. }));

    let mut bounded = Interp::new();
    let code = linked(&mut bounded, "'use strict'; globalThis.wrote = 'yes';");
    let stop = bounded.run_native_delivery_controlled(
        code,
        LIMITS,
        DeliveryControl {
            max_dispatches: Some(0),
            ..DeliveryControl::default()
        },
    );
    assert_eq!(stop, Err(DeliveryError::DispatchLimit { dispatched: 0 }));
    assert_eq!(bounded.global_string("wrote"), None);
}

#[test]
fn a_throw_from_a_jobs_custom_capability_does_not_stop_later_jobs() {
    let mut vm = machine();
    let code = linked(
        &mut vm,
        "'use strict';
         const p = Promise.resolve(1);
         Object.defineProperty(p, 'constructor', {
             value: { [Symbol.species]: function (executor) {
                 executor(() => { throw 42; }, () => {});
             } }
         });
         p.then(() => emit(new Uint8Array([1])));
         Promise.resolve().then(() => emit(new Uint8Array([2])));",
    );
    let result = vm.run_native_delivery(code, LIMITS).unwrap();
    assert_eq!(result.completion, DeliveryCompletion::Return);
    assert_eq!(result.outputs.len(), 2);
    assert_eq!(result.outputs[0].bytes, [1]);
    assert_eq!(result.outputs[1].bytes, [2]);
    assert!(vm.is_quiescent());
}

#[test]
fn slot_exhaustion_uses_the_slot_limit_and_bypasses_guest_handlers() {
    let mut vm = machine();
    let code = linked(
        &mut vm,
        "'use strict';
         try {
             const retained = [];
             for (let i = 0; i < 5_000; i++) retained.push({ value: i });
         } catch (_) {
             globalThis.caught = 'yes';
         } finally {
             globalThis.cleaned = 'yes';
         }",
    );
    let ceiling = 5_000;
    vm.set_slot_ceiling(ceiling).unwrap();
    assert!(matches!(
        vm.run_native_delivery(code, LIMITS),
        Err(DeliveryError::Quota { resource: DeliveryQuota::HeapSlots, limit, .. })
            if limit == u64::from(ceiling)
    ));
    assert_eq!(vm.global_string("caught"), None);
    assert_eq!(vm.global_string("cleaned"), None);
}

#[test]
fn native_relink_slot_refusal_is_admission_before_guest_execution() {
    let mut vm = machine();
    let (code, symbols) =
        ironhorse_compile::compile_atoms("'use strict'; globalThis.ran = 'yes'; Math.abs(-1);")
            .unwrap();
    vm.set_slot_ceiling(vm.slots().capacity()).unwrap();
    let failure = vm.relink_native_delivery(&code, &ironhorse_vm::parse_symbols(&symbols));
    assert_eq!(
        failure,
        Err(DeliveryError::Admission(ironhorse_vm::Halt::HeapExhausted))
    );
    assert_eq!(vm.global_string("ran"), None);
}

#[test]
fn operational_stop_discards_staged_outputs() {
    use ironhorse_vm::DeliveryControl;

    let mut vm = machine();
    let code = linked(
        &mut vm,
        "'use strict'; emit(new Uint8Array([17])); globalThis.trace = 'emitted';
         for (let i = 0; i < 1000; ++i) {} globalThis.trace = 'finished';",
    );
    let before = vm.meter_index();
    let result = vm.run_native_delivery_controlled(
        code,
        LIMITS,
        DeliveryControl {
            max_dispatches: Some(200),
            ..DeliveryControl::default()
        },
    );
    assert_eq!(
        result,
        Err(DeliveryError::DispatchLimit { dispatched: 200 })
    );
    assert_eq!(vm.global_string("trace").as_deref(), Some("emitted"));
    assert_eq!(vm.meter_index(), before);
    assert!(!vm.is_quiescent());
}
