//! Guest-observable Proxy trap lookup, invariant checks, and coercion.
#![forbid(unsafe_code)]
#![cfg(feature = "conformance-cli")]

#[allow(dead_code)]
#[path = "support/script_oracle.rs"]
mod script_oracle;

use pigiron::{
    heap::Value,
    program_wire::ScriptProfile,
    store::{MemoryStore, Store},
    vm::create_proxy_compartment,
};
use script_oracle::{check, Outcome};

fn check_trace(source: &str, trace: &str) {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_proxy_compartment(&mut group, 1, &[]).unwrap();
    check(
        &mut group,
        ScriptProfile::Proxy62,
        source,
        Outcome::Value(Value::from(trace)),
    );
}

#[test]
fn trap_lookup_observes_handler_changes_and_preserves_receivers() {
    check_trace(
        r#"
        let trace = '';
        function record(result) { trace += result + ';'; }
        const target = {get x() { trace += 'forward;'; return 1; }};
        const selected = {};
        const base = {};
        const handler = new Proxy(base, {
          get(t, k, r) {
            trace += t === base && k === 'get' && r === handler ? 'lookup;' : 'bad lookup;';
            return Reflect.get(t, k, r);
          }
        });
        const proxy = new Proxy(target, handler);
        record(Reflect.get(proxy, 'x', selected));
        Object.defineProperty(base, 'get', {configurable: true, get() {
          trace += this === handler ? 'getter;' : 'bad getter;';
          return function(t, k, r) {
            trace += this === handler && t === target && k === 'x' && r === selected
              ? 'call;' : 'bad call;';
            return 2;
          };
        }});
        record(Reflect.get(proxy, 'x', selected));
        const sentinel = {};
        Object.defineProperty(base, 'get', {get() { trace += 'throw;'; throw sentinel; }});
        try { Reflect.get(proxy, 'x', selected); }
        catch (e) { trace += e === sentinel ? 'caught;' : 'wrong error;'; }
        trace;
        "#,
        "lookup;forward;1;lookup;getter;call;2;lookup;throw;caught;",
    );
}

#[test]
fn revocation_during_missing_trap_lookup_forwards_once() {
    check_trace(
        r#"
        let trace = '';
        function record(result) { trace += result + ';'; }
        const receiver = {};
        const target = {get x() {
          trace += this === receiver ? 'forward;' : 'bad receiver;';
          return 7;
        }};
        const handler = {get get() {
          trace += this === handler ? 'lookup;' : 'bad handler;';
          pair.revoke();
          return undefined;
        }};
        const pair = Proxy.revocable(target, handler);
        record(Reflect.get(pair.proxy, 'x', receiver));
        try { Reflect.get(pair.proxy, 'x', receiver); }
        catch (e) { trace += e instanceof TypeError ? 'revoked;' : 'wrong error;'; }
        trace;
        "#,
        "lookup;forward;7;revoked;",
    );
}

#[test]
fn abrupt_nested_invariant_checks_precede_descriptor_conversion() {
    check_trace(
        r#"
        let trace = '';
        const sentinel = {};
        const fields = new Proxy({}, {
          has() { trace += 'descriptor has;'; throw sentinel; },
          get() { trace += 'descriptor get;'; throw sentinel; }
        });
        const throwing = new Proxy({}, {
          getOwnPropertyDescriptor() { trace += 'target descriptor;'; throw sentinel; },
          isExtensible() { trace += 'target extensible;'; return true; }
        });
        const left = new Proxy(throwing, {
          getOwnPropertyDescriptor() { trace += 'outer descriptor;'; return fields; }
        });
        try { Reflect.getOwnPropertyDescriptor(left, 'x'); }
        catch (e) { trace += e === sentinel ? 'caught sentinel;' : 'wrong error;'; }

        const pair = Proxy.revocable({}, {
          getOwnPropertyDescriptor() {
            trace += 'target descriptor;';
            pair.revoke();
            return undefined;
          },
          isExtensible() { trace += 'target extensible;'; return true; }
        });
        const right = new Proxy(pair.proxy, {
          getOwnPropertyDescriptor() { trace += 'outer descriptor;'; return fields; }
        });
        try { Reflect.getOwnPropertyDescriptor(right, 'x'); }
        catch (e) { trace += e instanceof TypeError ? 'caught revocation;' : 'wrong error;'; }
        trace;
        "#,
        "outer descriptor;target descriptor;caught sentinel;outer descriptor;target descriptor;caught revocation;",
    );
}

#[test]
fn proxy_coercion_observes_hooks_in_hint_order() {
    check_trace(
        r#"
        let trace = '';
        function record(result) { trace += result + ';'; }
        const target = {
          valueOf() { trace += this === value ? 'valueOf;' : 'bad receiver;'; return {}; },
          toString() { trace += this === value ? 'toString;' : 'bad receiver;'; return '4'; }
        };
        const value = new Proxy(target, {
          get(t, k, r) {
            trace += r === value ? '' : 'bad receiver;';
            trace += k === Symbol.toPrimitive ? '@@toPrimitive;' : k + ';';
            return Reflect.get(t, k, r);
          }
        });
        target[Symbol.toPrimitive] = function(hint) {
          trace += this === value ? hint + ';' : 'bad receiver;';
          return '2';
        };
        record(value + '');
        record(+value);
        record(String(value));
        delete target[Symbol.toPrimitive];
        record(+value);
        record(String(value));
        trace;
        "#,
        concat!(
            "@@toPrimitive;default;2;@@toPrimitive;number;2;@@toPrimitive;string;2;",
            "@@toPrimitive;valueOf;valueOf;toString;toString;4;",
            "@@toPrimitive;toString;toString;4;",
        ),
    );
}
