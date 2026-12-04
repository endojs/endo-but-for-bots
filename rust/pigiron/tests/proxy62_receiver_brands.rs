//! Raw native receiver and private-element observations for PROXY-CLASSIFY-1.
#![forbid(unsafe_code)]
#![cfg(feature = "conformance-cli")]

#[allow(dead_code)]
#[path = "support/script_oracle.rs"]
mod script_oracle;

use pigiron::{
    heap::Value,
    program_wire::{compile_artifact_for_profile, ScriptProfile},
    store::{MemoryStore, Store},
    vm::{admit_guest_compartment, create_proxy_compartment},
};
use script_oracle::{check, Outcome};

fn run(source: &str) {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_proxy_compartment(&mut group, 1, &[]).unwrap();
    check(
        &mut group,
        ScriptProfile::Proxy62,
        source,
        Outcome::Value(Value::Bool(true)),
    );
}

#[test]
fn private_elements_belong_to_the_actual_receiver() {
    run(r#"
        class Example {
            #field = 7;
            #method() { return 11; }
            static hasField(receiver) { return #field in receiver; }
            static hasMethod(receiver) { return #method in receiver; }
            read() { return this.#field; }
            call() { return this.#method(); }
        }

        const target = new Example();
        const proxy = new Proxy(target, {get() { throw 'unexpected get'; }});
        let failures = 0;
        try { Example.prototype.read.call(proxy); }
        catch (error) { if (!(error instanceof TypeError)) throw error; failures++; }
        try { Example.prototype.call.call(proxy); }
        catch (error) { if (!(error instanceof TypeError)) throw error; failures++; }

        failures === 2 &&
            Example.hasField(target) && Example.hasMethod(target) &&
            !Example.hasField(proxy) && !Example.hasMethod(proxy) &&
            target.read() === 7 && target.call() === 11;
        "#);
}

#[test]
fn map_and_uint8array_use_the_actual_receiver() {
    run(r#"
        function rejects(receiver, method, args) {
            try { Reflect.apply(method, receiver, args); }
            catch (error) { if (!(error instanceof TypeError)) throw error; return true; }
            return false;
        }

        const handler = {get() { throw 'unexpected get'; }};
        const map = new Map([['key', 17]]);
        const bytes = new Uint8Array(2);
        const set = Uint8Array.prototype.set;
        const values = Uint8Array.prototype.values;

        const mapRejected = rejects(new Proxy(map, handler), Map.prototype.get, ['key']);
        const bytesWrapped = new Proxy(bytes, handler);
        const setRejected = rejects(bytesWrapped, set, [[3, 5]]);
        const valuesRejected = rejects(bytesWrapped, values, []);
        const unchanged = bytes[0] === 0 && bytes[1] === 0;
        Reflect.apply(set, bytes, [[7, 11]]);
        const iterator = Reflect.apply(values, bytes, []);
        mapRejected && setRejected && valuesRejected && unchanged &&
            Reflect.apply(Map.prototype.get, map, ['key']) === 17 &&
            iterator.next().value === 7 && iterator.next().value === 11 &&
            iterator.next().done;
        "#);
}

#[test]
fn promise_then_checks_the_actual_receiver_before_property_access() {
    run(r#"
        const promise = Promise.resolve(13);
        const then = Promise.prototype.then;
        let gets = 0;
        const proxy = new Proxy(promise, {get() { gets++; throw 'unexpected get'; }});
        let rejected = false;
        try { Reflect.apply(then, proxy, []); }
        catch (error) { if (!(error instanceof TypeError)) throw error; rejected = true; }
        const result = Reflect.apply(then, promise, [value => value + 1]);
        rejected && gets === 0 && result !== promise && result instanceof Promise;
        "#);
}

#[test]
fn a_sibling_compartment_can_use_real_receivers_with_shared_intrinsics() {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_proxy_compartment(&mut group, 1, &[]).unwrap();
    let profile = ScriptProfile::Proxy62;
    check(
        &mut group,
        profile,
        r#"
        var receiver = new Compartment({answer: 23});
        const method = Compartment.prototype.evaluate;
        const map = new Map([['key', 29]]);
        var peer = new Compartment({receiver, method, map, answer: 31});
        true;
        "#,
        Outcome::Value(Value::Bool(true)),
    );

    const RECEIVER_SOURCE: &str = "answer;";
    const PEER_SOURCE: &str = r#"
        const correct = method === Compartment.prototype.evaluate &&
            Reflect.apply(method, receiver, ['answer;']) === 23 &&
            Reflect.apply(Map.prototype.get, map, ['key']) === 29;
        correct && function() { return answer + this.value; };
    "#;
    for (binding, source) in [("receiver", RECEIVER_SOURCE), ("peer", PEER_SOURCE)] {
        let artifact = compile_artifact_for_profile(source, profile).unwrap();
        admit_guest_compartment(&mut group, 1, binding, &artifact).unwrap();
    }
    let source = format!(
        r#"
        const peerFunction = peer.evaluate({peer_source:?});
        const retained = new Proxy(peerFunction, {{}});
        const handler = {{get() {{ throw 'unexpected get'; }}}};
        const wrap = new Proxy(receiver, handler);
        const evaluate = Compartment.prototype.evaluate;
        let rejected = false;
        try {{ Reflect.apply(evaluate, wrap, [{RECEIVER_SOURCE:?}]); }}
        catch (error) {{ if (!(error instanceof TypeError)) throw error; rejected = true; }}
        rejected && receiver.evaluate({RECEIVER_SOURCE:?}) === 23 &&
            Reflect.apply(retained, {{value: 11}}, []) === 42;
        "#,
        peer_source = PEER_SOURCE,
    );
    check(
        &mut group,
        profile,
        &source,
        Outcome::Value(Value::Bool(true)),
    );
}
