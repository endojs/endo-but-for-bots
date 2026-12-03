//! Fixed profile-41 work traces and retry from a one-unit-short delivery.
#![cfg(feature = "conformance-cli")]

use pigiron::{
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    store::{MemoryStore, Store},
    vm::{create_async_generators_compartment, run_delivery, DeliveryProgress},
};

const CASES: &[(&str, &str, u64)] = &[
    ("entry", "async function* g() {} g();", 35),
    (
        "plain value and return Await",
        "async function* g() { try { yield 1; } finally { yield 2; } } const a = g(); a.next(); a.return(3); a.next();",
        394,
    ),
    (
        "plain request wait",
        "async function* g() { yield 1; } g().next();",
        149,
    ),
    (
        "delegated request wait",
        "async function* g() { yield* [1]; } g().next();",
        221,
    ),
    (
        "throw before start discards Entry directly",
        "async function* g() { throw 'unreachable'; } const a = g(); a.throw(1); a.next();",
        96,
    ),
    (
        "body Await, explicit return and loop step/close",
        "async function* g() { for await (const a of [1]) { await a; return a; } } g().next();",
        438,
    ),
    (
        "delegate next, throw, and return with done false and true",
        "const i = { [Symbol.asyncIterator]() { return this; }, next() { return { value: 1 }; }, throw(a) { return { value: a }; }, return(a) { return { done: true, value: a }; } }; async function* g() { yield* i; } const a = g(); a.next(); a.throw(2); a.return(3);",
        552,
    ),
    (
        "delegate absent return",
        "const i = { [Symbol.asyncIterator]() { return this; }, next() { return { value: 1 }; } }; async function* g() { yield* i; } const a = g(); a.next(); a.return(2);",
        373,
    ),
    (
        "delegate missing throw awaiting close",
        "const i = { [Symbol.asyncIterator]() { return this; }, next() { return { value: 1 }; }, return() { return {}; } }; async function* g() { yield* i; } const a = g(); a.next(); a.throw(2);",
        346,
    ),
    (
        "delegate return unwrap parked pending",
        "async function* g() { yield* [1]; } const a = g(), p = new Promise(() => {}); a.next(); a.return(p);",
        289,
    ),
    (
        "pending drain moves selected fulfillment and discards rejection",
        "let yes; const p = new Promise(resolve => { yes = resolve; }); async function* g() {} const a = g(); a.return(p); a.next(); a.throw(2); yes(1);",
        268,
    ),
    (
        "pending drain moves selected rejection and discards fulfillment",
        "let no; const p = new Promise((yes, reject) => { no = reject; }); async function* g() {} const a = g(); a.return(p); a.next(); a.throw(2); no(1);",
        264,
    ),
    (
        "settled drain installs only one callback per AwaitReturn",
        "async function* g() {} const a = g(); a.return(Promise.resolve(1)); a.return(Promise.reject(2));",
        212,
    ),
];

#[test]
fn protocol_traces_are_exact_and_retry_without_partial_publication() {
    let profile = ScriptProfile::AsyncGenerators;
    for &(name, source, expected) in CASES {
        let store = MemoryStore::new();
        let mut group = store.begin(None).unwrap();
        create_async_generators_compartment(&mut group, 1, &[]).unwrap();
        let code = compile_artifact_for_profile(source, profile).unwrap();
        install_for_profile(&mut group, 1, &code, profile).unwrap();

        assert!(
            matches!(
                run_delivery(&mut group, 1, source, expected - 1).unwrap(),
                DeliveryProgress::FuelExhausted { .. }
            ),
            "{name}"
        );
        let result = run_delivery(&mut group, 1, source, expected).unwrap();
        let DeliveryProgress::Quiescent { fuel } = result else {
            panic!("{name}: {result:?}");
        };
        assert_eq!(fuel.schedule, "pigiron-script-work-41", "{name}");
        assert_eq!(fuel.consumed, expected, "{name}");
        assert_eq!(fuel.remaining, 0, "{name}");
    }
}
