//! Completion of inadmissible registered symbols on native collection paths.
#![cfg(feature = "deterministic-math")]

use ironhorse_compile::{compile_atoms_goal, Goal};
use ironhorse_vm::{
    aot::NativeChildCatalog, parse_symbols, DeliveryCompletion, DeliveryControl, DeliveryError,
    DeliveryLimits, Halt, Interp,
};
use std::rc::Rc;

const LIMITS: DeliveryLimits = DeliveryLimits {
    fuel: 1_000_000,
    max_output_records: 10,
    max_output_bytes: 1024,
};

fn locked_machine() -> Interp {
    let mut vm = Interp::new();
    // Install the iterator vocabulary before lockdown, as in the strict Test262 harness.
    let (boot, symbols) = compile_atoms_goal(
        "void Array.prototype[Symbol.iterator]; void [].values().next; lockdown();",
        Goal::Script,
        true,
    )
    .unwrap();
    vm.link_intrinsics(&parse_symbols(&symbols));
    vm.install_native_delivery_emit(7).unwrap();
    let outcome = vm.run(&boot);
    assert!(outcome.completed, "{:?}", outcome.halt);
    vm
}

fn link(vm: &mut Interp, source: &str) -> Rc<[u8]> {
    let (code, symbols) = compile_atoms_goal(source, Goal::Script, true).unwrap();
    vm.relink_native_delivery(&code, &parse_symbols(&symbols))
        .unwrap()
        .into()
}

#[test]
fn invalid_registered_symbols_complete_through_catch_and_finally() {
    for expression in [
        "new WeakMap([[{}, 0], [key, 1]])",
        "new WeakSet([{}, key])",
        "new WeakMap(new Map([[key, 1]]))",
        "new WeakSet(new Set([key]))",
        "new WeakMap().set(key, 1)",
        "new WeakSet().add(key)",
        "new WeakMap([[1, 1]])",
        "new WeakSet([1])",
    ] {
        let mut vm = locked_machine();
        let code = link(
            &mut vm,
            &format!(
                r#"
                    const key = Symbol.for('weak-key');
                    const trace = [0];
                    try {{
                        {expression};
                        trace.push(9);
                    }} catch (error) {{
                        trace.push(error instanceof TypeError ? 1 : 8);
                    }} finally {{
                        trace.push(2);
                    }}
                    trace.push(3);
                    emit(new Uint8Array(trace));
                "#
            ),
        );
        let outcome = vm
            .run_combined_lookup_delivery_controlled(code, LIMITS, DeliveryControl::default())
            .unwrap_or_else(|error| panic!("{expression}: {error:?}"));
        assert_eq!(
            outcome.completion,
            DeliveryCompletion::Return,
            "{expression}"
        );
        assert_eq!(outcome.outputs.len(), 1, "{expression}");
        assert_eq!(outcome.outputs[0].bytes, [0, 1, 2, 3], "{expression}");
    }
}

#[test]
fn uncaught_registered_symbol_type_error_still_drains_jobs() {
    let mut vm = locked_machine();
    let code = link(
        &mut vm,
        r#"
            Promise.resolve().then(() => emit(new Uint8Array([2])));
            try {
                new WeakSet([Symbol.for('weak-key')]);
            } finally {
                emit(new Uint8Array([1]));
            }
        "#,
    );
    let outcome = vm.run_native_delivery(code, LIMITS).unwrap();
    assert_eq!(outcome.completion, DeliveryCompletion::Throw);
    assert_eq!(outcome.outputs.len(), 2);
    assert_eq!(outcome.outputs[0].bytes, [1]);
    assert_eq!(outcome.outputs[1].bytes, [2]);
    assert!(vm.is_quiescent());
}

#[test]
fn custom_iterable_closes_at_failed_adder_and_object_keys_are_admitted() {
    let mut vm = locked_machine();
    let code = link(
        &mut vm,
        r#"
            const object = {};
            if (new WeakMap([[object, 1]]).get(object) !== 1) throw 1;
            if (!new WeakSet([object]).has(object)) throw 2;
            const trace = [];
            const source = {
                [Symbol.iterator]() {
                    return {
                        next() {
                            trace.push(1);
                            return {value: Symbol.for('weak-key'), done: false};
                        },
                        return() {
                            trace.push(2);
                            return {done: true};
                        },
                    };
                },
            };
            try {
                new WeakSet(source);
            } catch (error) {
                trace.push(error instanceof TypeError ? 3 : 9);
            }
            emit(new Uint8Array(trace));
        "#,
    );
    let outcome = vm.run_native_delivery(code, LIMITS).unwrap();
    assert_eq!(outcome.completion, DeliveryCompletion::Return);
    assert_eq!(outcome.outputs.len(), 1);
    assert_eq!(outcome.outputs[0].bytes, [1, 2, 3]);
}

#[test]
fn only_registry_membership_selects_the_new_completion() {
    for key in ["Symbol('weak-key')", "Symbol.iterator"] {
        for constructor in ["new WeakMap([[key, 1]]);", "new WeakSet([key]);"] {
            let mut vm = locked_machine();
            let code = link(
                &mut vm,
                &format!("Symbol.for('weak-key'); const key = {key}; {constructor}"),
            );
            let outcome = vm.run_native_delivery(code, LIMITS);
            assert!(
                matches!(
                    outcome,
                    Err(DeliveryError::Operational(Halt::Refused(
                        "collection-constructor:weak-symbol-oracle-version"
                    )))
                ),
                "{key}, {constructor}: {outcome:?}"
            );
        }
    }
}

#[test]
fn unmetered_execution_retains_its_historical_symbol_refusal() {
    let mut vm = locked_machine();
    let code = link(&mut vm, "new WeakSet([Symbol.for('weak-key')]);");
    let result = vm.run(&code);
    assert!(matches!(
        result.halt,
        Halt::Refused("collection-constructor:weak-symbol-oracle-version")
    ));
}

#[test]
fn shared_child_catalog_retains_its_historical_symbol_refusal() {
    let catalog = Rc::new(NativeChildCatalog::new(&[], &[]).unwrap());
    let mut vm = Interp::new_native_child_delivery();
    vm.initialize_native_child_history(&catalog).unwrap();
    let code = link(
        &mut vm,
        "void [].values().next; new WeakSet([Symbol.for('weak-key')]);",
    );
    let result =
        vm.run_native_child_delivery_controlled(code, LIMITS, DeliveryControl::default(), catalog);
    assert!(
        matches!(
            result,
            Err(DeliveryError::Operational(Halt::Refused(
                "collection-constructor:weak-symbol-oracle-version"
            )))
        ),
        "{result:?}"
    );
}
