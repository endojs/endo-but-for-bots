#![cfg(feature = "conformance-cli")]

use pigiron::{
    heap::Value,
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    store::{MemoryStore, Store},
    vm::{
        create_async_iteration_compartment, evaluate, run_delivery, DeliveryProgress, Evaluation,
    },
};

fn check(source: &str, assertion: &str) {
    const PROFILE: ScriptProfile = ScriptProfile::AsyncIteration;
    const BUDGET: u64 = 1_000_000;

    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_async_iteration_compartment(&mut group, 1, &[]).unwrap();
    for script in [source, assertion] {
        let artifact = compile_artifact_for_profile(script, PROFILE).unwrap();
        install_for_profile(&mut group, 1, &artifact, PROFILE).unwrap();
    }
    let delivery = run_delivery(&mut group, 1, source, BUDGET).unwrap();
    assert!(
        matches!(delivery, DeliveryProgress::Quiescent { .. }),
        "{delivery:?}"
    );
    let (_, result) = evaluate(&mut group, 1, assertion, BUDGET).unwrap();
    assert!(
        matches!(result, Some(Evaluation::Completed(Value::Bool(true)))),
        "{result:?}"
    );
}

#[test]
fn genuine_async_plain_results_take_one_await_job_each() {
    check(
        r#"
        'use strict';
        let log = '', done = false;
        const value = Promise.resolve(17);
        Object.defineProperty(value, 'constructor', {
            get() { log += '!'; return Promise; },
        });
        const iterator = {
            [Symbol.asyncIterator]() { return this; },
            next() {
                log += 'n';
                const result = { done, value };
                Object.defineProperty(result, 'constructor', {
                    get() { log += '!'; return Promise; },
                });
                done = true;
                return result;
            },
        };
        async function run() {
            for await (const item of iterator) log += item === value ? 'b' : '!';
            log += 'e';
        }
        Promise.resolve().then(() => { log += '1'; }).then(() => { log += '2'; });
        run();
        log += 's';
        "#,
        "log === 'ns1bn2e';",
    );
}

#[test]
fn genuine_async_promise_results_observe_each_own_constructor() {
    check(
        r#"
        'use strict';
        let log = '', done = false;
        const value = Promise.resolve(17);
        const iterator = {
            [Symbol.asyncIterator]() { return this; },
            next() {
                log += 'n';
                const result = Promise.resolve({ done, value });
                const marker = done ? 'y' : 'x';
                Object.defineProperty(result, 'constructor', {
                    get() { log += marker; return Promise; },
                });
                done = true;
                return result;
            },
        };
        async function run() {
            for await (const item of iterator) log += item === value ? 'b' : '!';
            log += 'e';
        }
        Promise.resolve().then(() => { log += '1'; }).then(() => { log += '2'; });
        run();
        log += 's';
        "#,
        "log === 'nxs1bny2e';",
    );
}

#[test]
fn async_from_sync_observes_value_constructor_and_takes_two_jobs() {
    check(
        r#"
        'use strict';
        let log = '', done = false;
        const value = Promise.resolve(17);
        Object.defineProperty(value, 'constructor', {
            get() { log += 'x'; return Promise; },
        });
        const iterator = {
            [Symbol.iterator]() { return this; },
            next() {
                log += 'n';
                const result = done ? { done } : { done, value };
                done = true;
                return result;
            },
        };
        async function run() {
            for await (const item of iterator) log += item === 17 ? 'b' : '!';
            log += 'e';
        }
        Promise.resolve()
            .then(() => { log += '1'; })
            .then(() => { log += '2'; })
            .then(() => { log += '3'; })
            .then(() => { log += '4'; });
        run();
        log += 's';
        "#,
        "log === 'nxs12bn34e';",
    );
}

#[test]
fn native_realm_preserves_harness_and_body_constraints() {
    check(
        r#"
        'use strict';
        const descriptor = Object.getOwnPropertyDescriptor(Promise.prototype, 'constructor');
        let replacementRejected = false;
        try {
            Object.defineProperty(Promise.prototype, 'constructor', {
                get() { return Promise; },
                configurable: true,
            });
        } catch (error) {
            replacementRejected = error instanceof TypeError;
        }
        let functionAbsent = false;
        try {
            Function.prototype;
        } catch (error) {
            functionAbsent = error instanceof ReferenceError;
        }
        "#,
        "descriptor.value === Promise && !descriptor.writable && !descriptor.configurable &&
            replacementRejected && functionAbsent && typeof Function === 'undefined';",
    );
}
