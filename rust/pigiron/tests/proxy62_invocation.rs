//! Guest observations of Proxy Call and Construct.
#![forbid(unsafe_code)]
#![cfg(feature = "conformance-cli")]

#[path = "support/script_oracle.rs"]
mod script_oracle;

use pigiron::{
    heap::Value,
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    store::{MemoryStore, Store},
    vm::{create_proxy_compartment, evaluate, DeliveryProgress},
};
use script_oracle::{check, Outcome};

fn run(source: &str, expected: Outcome<'_>) {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_proxy_compartment(&mut group, 1, &[]).unwrap();
    check(&mut group, ScriptProfile::Proxy62, source, expected);
}

#[test]
fn call_and_reflect_apply_preserve_receiver_and_capture_through_revocation() {
    run(
        r#"
        function target(a) { return this.value + a; }
        const receiver = {value: 7, proxy: new Proxy(target, {apply: null})};
        const forwarded = receiver.proxy(2);
        let pair;
        const handler = {get apply() {
            pair.revoke();
            return function(t, thisArg, args) {
                if (t !== target || this !== handler || thisArg !== receiver) throw 1;
                if (!Array.isArray(args) || args.length !== 2) throw 2;
                return thisArg.value + args[0] + args[1];
            };
        }};
        pair = Proxy.revocable(target, handler);
        const trapped = Reflect.apply(pair.proxy, receiver, [3, 4]);
        let trace = typeof pair.proxy;
        try {
            Reflect.apply(pair.proxy, receiver, {get length() { trace += '!'; return 0; }});
        } catch (e) {
            if (!(e instanceof TypeError)) throw e;
            trace += 'R';
        }
        [forwarded, trapped, trace];
        "#,
        Outcome::Array(&[
            Value::Number(9.0),
            Value::Number(14.0),
            Value::from("function!R"),
        ]),
    );
}

#[test]
fn construct_forwards_new_target_and_requires_object_result_from_trap() {
    run(
        r#"
        function Build(value) { this.value = value; this.seen = new.target; }
        function Alternate() {}
        const forwarded = new Proxy(Build, {construct: undefined});
        const original = new forwarded(7);
        const alternate = Reflect.construct(forwarded, [9], Alternate);
        const handler = {construct(target, args, newTarget) {
            if (this !== handler || target !== Build || newTarget !== Alternate) throw 1;
            return {value: args[0], seen: newTarget};
        }};
        const trapped = Reflect.construct(new Proxy(Build, handler), [11], Alternate);
        const broken = new Proxy(Build, {construct() { return 1; }});
        let rejected = false;
        try { new broken(); } catch (e) { rejected = e instanceof TypeError; }
        [
            original.value, original.seen === forwarded,
            alternate.value, alternate.seen === Alternate,
            trapped.value, trapped.seen === Alternate,
            rejected
        ];
        "#,
        Outcome::Array(&[
            Value::Number(7.0),
            Value::Bool(true),
            Value::Number(9.0),
            Value::Bool(true),
            Value::Number(11.0),
            Value::Bool(true),
            Value::Bool(true),
        ]),
    );
}

#[test]
fn realm_and_array_brand_traversals_do_not_select_traps() {
    run(
        r#"
        function Alternate() {}
        let constructed = 0;
        function Guest() { constructed++; }
        const pair = Proxy.revocable(Alternate, {get(target, key) {
            if (key !== 'prototype') throw 1;
            pair.revoke();
            return null;
        }});
        let threw = false;
        try { Reflect.construct(Guest, [], pair.proxy); }
        catch (e) { threw = e instanceof TypeError; }

        const empty = Proxy.revocable([], {get() { throw 2; }});
        const wrapped = new Proxy(empty.proxy, {get() { throw 3; }});
        const isArray = Array.isArray(wrapped);
        empty.revoke();
        let revoked = false;
        try { Array.isArray(wrapped); } catch (e) { revoked = e instanceof TypeError; }
        [constructed, threw, isArray, revoked];
        "#,
        Outcome::Array(&[
            Value::Number(0.0),
            Value::Bool(true),
            Value::Bool(true),
            Value::Bool(true),
        ]),
    );
}

#[test]
fn trapless_call_forwarding_shares_the_existing_depth_limit() {
    let source = r#"
        let target = function () { throw 1; };
        for (let i = 0; i < 70; i++) target = new Proxy(target, {});
        target();
    "#;
    let profile = ScriptProfile::Proxy62;
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_proxy_compartment(&mut group, 1, &[]).unwrap();
    let artifact = compile_artifact_for_profile(source, profile).unwrap();
    install_for_profile(&mut group, 1, &artifact, profile).unwrap();
    let (progress, _) = evaluate(&mut group, 1, source, 1_000_000).unwrap();
    assert!(matches!(
        progress,
        DeliveryProgress::ResourceExhausted {
            resource: "call-depth",
            ..
        }
    ));
}
