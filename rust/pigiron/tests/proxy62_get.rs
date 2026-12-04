//! Guest-observable Proxy construction, reads, and revocation.
#![forbid(unsafe_code)]
#![cfg(feature = "conformance-cli")]

#[path = "support/script_oracle.rs"]
mod script_oracle;

use pigiron::{
    heap::Value,
    program_wire::ScriptProfile,
    store::{MemoryStore, Store},
    vm::create_proxy_compartment,
};
use script_oracle::{check, Outcome};

fn run(source: &str, expected: Outcome<'_>) {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_proxy_compartment(&mut group, 1, &[]).unwrap();
    check(&mut group, ScriptProfile::Proxy62, source, expected);
}

#[test]
fn get_forwards_to_the_target_with_the_original_receiver() {
    run(
        r#"
        const target = { get value() { return this.marker; } };
        const proxy = new Proxy(target, { get: null });
        const child = Object.create(proxy);
        Object.defineProperty(child, 'marker', {value: 7});
        const reflectGet = Reflect.get;
        [child.value, reflectGet(proxy, 'value', {marker: 19})];
        "#,
        Outcome::Array(&[Value::Number(7.0), Value::Number(19.0)]),
    );
}

#[test]
fn revoking_during_trap_lookup_keeps_the_inflight_capture() {
    run(
        r#"
        let trace = '';
        let revoke;
        const target = {value: 8};
        const receiver = {};
        const proto = { get get() {
            trace += this === handler ? 'L' : '!';
            revoke();
            return function(t, k, r) {
                trace += this === handler && t === target && k === 'value' && r === receiver ? 'G' : '!';
                return 41;
            };
        } };
        const handler = Object.create(proto);
        const pair = Proxy.revocable(target, handler);
        revoke = pair.revoke;
        const answer = Reflect.get(pair.proxy, 'value', receiver);
        revoke();
        try { pair.proxy.value; } catch (e) { if (e instanceof TypeError) trace += 'R'; }
        [answer, trace];
        "#,
        Outcome::Array(&[Value::Number(41.0), Value::from("LGR")]),
    );
}

#[test]
fn get_checks_post_trap_fixed_properties_with_same_value() {
    run(
        r#"
        let n = 0;
        const obj = {};
        const p = new Proxy(obj, {get(t,k) {
            if (k === 'zero') { Object.defineProperty(t,k,{value:-0}); return 0; }
            if (k === 'nan') { Object.defineProperty(t,k,{value:NaN}); return NaN; }
            Object.defineProperty(t,k,{get:undefined}); return 1;
        }});
        try { p.zero; } catch (e) { if (e instanceof TypeError) n += 1; }
        if (p.nan !== p.nan) n += 2;
        try { p.absent; } catch (e) { if (e instanceof TypeError) n += 4; }
        n;
        "#,
        Outcome::Value(Value::Number(7.0)),
    );
}

#[test]
fn harden_rejects_live_and_revoked_proxies_before_mutating_any_wrapper() {
    run(
        r#"
        let observed = 0;
        const traps = {
            get(){ observed++; },
            ownKeys(){ observed++; return []; },
            getPrototypeOf(){ observed++; return null; },
            preventExtensions(){ observed++; return true; }
        };
        const {proxy, revoke} = Proxy.revocable({}, traps);
        const first = { value: 1 };
        const root = { first, proxy };
        let count = 0;
        try { harden(root); } catch (err) { if (err instanceof TypeError) count++; }
        revoke();
        try { harden(root); } catch (err) { if (err instanceof TypeError) count++; }
        first.value = 37;
        count === 2 && observed === 0 && first.value === 37 && Object.isExtensible(root);
        "#,
        Outcome::Value(Value::Bool(true)),
    );
}
