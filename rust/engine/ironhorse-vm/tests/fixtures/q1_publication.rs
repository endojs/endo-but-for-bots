//! Observe the publication predicate during a real native delivery.
use super::*;
use std::cell::Cell;

#[derive(Clone, Copy, Debug)]
struct Observation {
    eligible: bool,
    jobs: usize,
    values: usize,
    frames: usize,
    native_depth: usize,
}

impl Observation {
    fn capture(vm: &Interp) -> Self {
        Self {
            eligible: vm.is_publication_quiescent(),
            jobs: vm.promise_jobs.len(),
            values: vm.stack.len(),
            frames: vm.call_stack.len(),
            native_depth: vm.native_depth,
        }
    }
}

thread_local! {
    static OBSERVATIONS: Cell<Option<[Option<Observation>; 3]>> = const { Cell::new(None) };
}

fn observe(vm: &Interp, select: impl FnOnce(&DeliveryRuntime) -> Option<usize>) {
    OBSERVATIONS.with(|probe| {
        let Some(mut observations) = probe.get() else {
            return;
        };
        if let Some(index) = vm.meter.delivery.as_deref().and_then(select) {
            observations[index].get_or_insert_with(|| Observation::capture(vm));
            probe.set(Some(observations));
        }
    });
}

pub(in crate::interp) fn observe_dispatch(vm: &Interp) {
    observe(vm, |delivery| {
        if vm.n_dispatched - delivery.dispatch_start == 1 {
            Some(0)
        } else if delivery.outputs.len() == 3 {
            Some(2)
        } else {
            None
        }
    });
}

pub(in crate::interp) fn observe_between_jobs(vm: &Interp) {
    observe(vm, |delivery| (delivery.outputs.len() == 1).then_some(1));
}

#[test]
fn q1_publication_refuses_each_in_flight_boundary() {
    let mut vm = Interp::new();
    vm.install_native_delivery_emit(7).unwrap();
    let run = |vm: &mut Interp, source| {
        let (code, symbols) = ironhorse_compile::compile_atoms(source).unwrap();
        let code = vm
            .relink_native_delivery(&code, &crate::parse_symbols(&symbols))
            .unwrap();
        vm.run_native_delivery(
            Rc::from(code),
            DeliveryLimits {
                fuel: 1_000_000,
                max_output_records: 3,
                max_output_bytes: 3,
            },
        )
    };
    let seed = run(
        &mut vm,
        "'use strict'; globalThis.n = 7; globalThis.trace = '';",
    )
    .unwrap();
    assert!(seed.outputs.is_empty());
    assert!(vm.is_publication_quiescent());

    OBSERVATIONS.set(Some([None; 3]));
    let outcome = run(
        &mut vm,
        r#"'use strict';
        if (n !== 7 || trace !== '') throw 'seed';
        globalThis.n = 10;
        const pending = new Promise(resolve => { globalThis.release = resolve; });
        (async () => {
            await pending;
            if (n !== 30 || trace !== '123') return;
            globalThis.trace += '4';
            emit(new Uint8Array([40]));
        })();
        Promise.resolve().then(() => {
            if (n !== 10 || trace !== '') throw 'J1';
            globalThis.trace += '1';
            emit(new Uint8Array([10]));
            Promise.resolve().then(() => {
                if (trace !== '12' || globalThis.rejected !== 98) throw 'J3';
                globalThis.trace += '3';
                globalThis.n = 30;
                emit(new Uint8Array([30]));
            });
        });
        // Handle J2's exception in the reaction's own reject capability.
        // A following catch reaction would leave another runnable job at J3.
        const job2 = Promise.resolve();
        Object.defineProperty(job2, 'constructor', {
            value: { [Symbol.species]: function (executor) {
                executor(() => {}, reason => { globalThis.rejected = reason; });
            } }
        });
        job2.then(() => {
            if (trace !== '1') throw 'J2';
            globalThis.trace += '2';
            emit(new Uint8Array([20]));
            throw 98;
        });
        throw 99;"#,
    );
    let [script, between, final_job] = OBSERVATIONS.take().unwrap();
    let outcome = outcome.unwrap();

    let script = script.expect("executing the top-level script");
    assert_eq!((script.jobs, script.frames), (0, 0));
    assert!(script.native_depth > 0);
    assert!(!script.eligible, "{script:?}");

    let between = between.expect("after J1 and before J2");
    assert_eq!(
        (
            between.jobs,
            between.values,
            between.frames,
            between.native_depth
        ),
        (2, 0, 0, 0)
    );
    assert!(!between.eligible, "{between:?}");

    let final_job = final_job.expect("executing J3 after its emit");
    assert_eq!(final_job.jobs, 0);
    assert!(final_job.frames > 0 && final_job.native_depth > 0);
    assert!(!final_job.eligible, "{final_job:?}");

    assert_eq!(outcome.completion, DeliveryCompletion::Throw);
    assert_eq!(
        outcome.outputs,
        [10, 20, 30].map(|byte| DeliveryOutput {
            tag: 7,
            bytes: vec![byte]
        })
    );
    assert!(vm.is_publication_quiescent());
    assert_eq!(vm.global_string("trace").as_deref(), Some("123"));
    assert_eq!(
        vm.async_instances
            .values()
            .filter(|data| data.frame.is_some())
            .count(),
        1
    );
    let reply = run(&mut vm, "'use strict'; release(); release();").unwrap();
    assert_eq!(
        reply.outputs,
        [DeliveryOutput {
            tag: 7,
            bytes: vec![40]
        }]
    );
    assert_eq!(vm.global_string("trace").as_deref(), Some("1234"));
}
