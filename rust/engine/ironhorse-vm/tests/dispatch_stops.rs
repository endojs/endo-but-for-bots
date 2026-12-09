//! The dispatch loop runs its metering and ceiling guards at a precomputed
//! stop rather than before every opcode. The halts those guards raise must
//! come at the same dispatch count as when they ran at every opcode: the
//! counts below were recorded before the change.

use ironhorse_vm::{Halt, Interp};
use std::cell::Cell;
use std::rc::Rc;

/// A loop of 1,700,027 dispatches, enough to cross many
/// 4096-dispatch meter windows.
const LOOP: &str = "var i = 0; for (i = 0; i < 100000; i++) { i = i; } i";

fn compiled(vm: &mut Interp, source: &str) -> Vec<u8> {
    let (code, symbols) = ironhorse_compile::compile_atoms(source).expect("compiles");
    vm.link_intrinsics(&ironhorse_vm::parse_symbols(&symbols));
    code
}

#[test]
fn a_finite_step_limit_halts_at_the_same_count() {
    for limit in [1, 4095, 4096, 4097, 12_345] {
        let mut vm = Interp::new();
        let code = compiled(&mut vm, LOOP);
        let out = vm.run_bounded(&code, limit);
        assert!(
            matches!(out.halt, Halt::StepLimit(n) if n == limit),
            "{limit}: {:?}",
            out.halt
        );
        #[cfg(feature = "cost-calibration")]
        assert_eq!(vm.n_dispatched(), limit);
    }
}

#[test]
fn a_refused_meter_check_halts_at_the_first_multiple_of_4096_after_the_budget() {
    // Straight-line code: a backward branch or a call consults the meter
    // too, so only the dispatch loop's 4096-dispatch check runs here.
    let mut vm = Interp::new();
    let code = compiled(&mut vm, &"globalThis.x = 1; ".repeat(10_000));
    let consulted = Rc::new(Cell::new(0_u32));
    let seen = consulted.clone();
    // The budget runs out between two check points; the host is consulted
    // only every 4096 dispatches, so the halt comes at the next one.
    vm.arm_meter(
        100,
        Box::new(move |computrons| {
            seen.set(seen.get() + 1);
            computrons <= 20_000
        }),
    );
    let out = vm.run(&code);
    assert!(matches!(out.halt, Halt::MeterAbort), "{:?}", out.halt);
    assert_eq!(
        (vm.meter_index(), consulted.get()),
        (RECORDED_METER_ABORT.1, RECORDED_METER_ABORT.2)
    );
    #[cfg(feature = "cost-calibration")]
    assert_eq!(vm.n_dispatched(), RECORDED_METER_ABORT.0);
}

/// `(n_dispatched, meter_index, host consultations)` at the meter abort,
/// recorded at llm 6dc5333687 before the change. The count, 20,480, is the
/// fifth multiple of 4096.
const RECORDED_METER_ABORT: (u64, u64, u32) = (20_480, 1_342_392_112, 5);

#[cfg(feature = "deterministic-math")]
mod delivery {
    use ironhorse_vm::{DeliveryControl, DeliveryError, DeliveryLimits, Interp};
    use std::rc::Rc;

    const LIMITS: DeliveryLimits = DeliveryLimits {
        fuel: 1_000_000_000,
        max_output_records: 10,
        max_output_bytes: 1024,
    };

    fn linked(vm: &mut Interp, source: &str) -> Rc<[u8]> {
        let (code, symbols) = ironhorse_compile::compile_atoms(source).unwrap();
        vm.relink_crank(&code, &ironhorse_vm::parse_symbols(&symbols))
            .unwrap()
            .into()
    }

    /// A dispatch limit that is not a multiple of 4096, reached after earlier
    /// work moved the delivery's start off a multiple too.
    #[test]
    fn a_delivery_dispatch_limit_halts_at_the_same_count() {
        for max in [0, 1, 4095, 4096, 5000, 9999] {
            let mut vm = Interp::new();
            vm.install_native_delivery_emit(7).unwrap();
            let warm = linked(&mut vm, "'use strict'; for (let i = 0; i < 77; ++i) {}");
            vm.run_native_delivery(warm, LIMITS).unwrap();
            #[cfg(feature = "cost-calibration")]
            let start = vm.n_dispatched();
            let code = linked(
                &mut vm,
                "'use strict'; for (let i = 0; i < 100000; ++i) {} globalThis.done = 'yes';",
            );
            let result = vm.run_native_delivery_controlled(
                code,
                LIMITS,
                DeliveryControl {
                    max_dispatches: Some(max),
                    ..DeliveryControl::default()
                },
            );
            assert_eq!(
                result,
                Err(DeliveryError::DispatchLimit { dispatched: max }),
                "{max}"
            );
            #[cfg(feature = "cost-calibration")]
            assert_eq!(vm.n_dispatched() - start, max, "{max}");
            assert_eq!(vm.global_string("done"), None);
        }
    }
}

#[cfg(feature = "cost-calibration")]
mod calibration {
    use super::{compiled, LOOP};
    use ironhorse_vm::Interp;

    /// The opcode histogram is the dispatch count, so it cannot move; the
    /// guards run at a handful of stops, not at every one of the program's
    /// opcodes.
    #[test]
    fn the_guards_run_once_per_stop_not_once_per_opcode() {
        let mut vm = Interp::new();
        let code = compiled(&mut vm, LOOP);
        let out = vm.run(&code);
        assert!(out.completed, "{:?}", out.halt);
        let dispatched = vm.n_dispatched();
        assert_eq!(dispatched, 1_700_027);
        let recorder = vm.cost_recorder();
        assert_eq!(recorder.opcode_total(), dispatched);
        let stops = recorder.dispatch_stops();
        assert!(
            stops <= dispatched / 4096 + 16,
            "{stops} guard runs for {dispatched} dispatches"
        );
    }
}
