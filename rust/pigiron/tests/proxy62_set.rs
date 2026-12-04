//! Receiver, result and invariant witnesses for guest Proxy [[Set]].
#![forbid(unsafe_code)]
#![cfg(feature = "conformance-cli")]

#[path = "support/script_oracle.rs"]
mod script_oracle;

use pigiron::{
    heap::Value,
    program_wire::ScriptProfile,
    store::{MemoryStore, Store},
    vm::{create_proxy_compartment, GuestError},
};
use script_oracle::{check, Outcome};

fn run(source: &str, expected: Outcome<'_>) {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_proxy_compartment(&mut group, 1, &[]).unwrap();
    check(&mut group, ScriptProfile::Proxy62, source, expected);
}

#[test]
fn set_forwards_through_prototypes_and_preserves_super_and_reflect_receivers() {
    run(
        r#"
        const target = { value: 1, set x(next) { this.value = next; } };
        const proxy = new Proxy(target, {set: null});
        const child = Object.create(proxy);
        child.x = 3;
        Reflect.set(proxy, 'x', 5, child);
        proxy.value = 7;

        class Base {}
        class Child extends Base { assign(value) { super.x = value; } }
        Object.setPrototypeOf(Child.prototype, proxy);
        const instance = new Child;
        instance.assign(9);
        [target.value, child.value, instance.value, Reflect.set(proxy, 'value', 1, undefined)];
        "#,
        Outcome::Array(&[
            Value::Number(7.0),
            Value::Number(5.0),
            Value::Number(9.0),
            Value::Bool(false),
        ]),
    );
}

#[test]
fn receiver_descriptor_and_definition_are_dispatched_in_order() {
    run(
        r#"
        let trace = '';
        const target = {existing: 1, set accessor(_) { trace += '!'; }};
        const receiver = new Proxy(target, {
            getOwnPropertyDescriptor(t, k) {
                trace += 'g';
                return Reflect.getOwnPropertyDescriptor(t, k);
            },
            defineProperty(t, k, patch) {
                trace += 'd';
                if (k === 'existing') {
                    if (Object.keys(patch).length !== 1) throw 1;
                } else {
                    if (!patch.enumerable || !patch.configurable || !patch.writable) throw 2;
                }
                return Reflect.defineProperty(t, k, patch);
            },
        });
        const base = {existing: 5};
        const updated = Reflect.set(base, 'existing', 11, receiver);
        const created = Reflect.set(base, 'fresh', 13, receiver);
        const blocked = Reflect.set(base, 'accessor', 15, receiver);
        [updated, created, blocked, base.existing, target.existing, target.fresh, trace];
        "#,
        Outcome::Array(&[
            Value::Bool(true),
            Value::Bool(true),
            Value::Bool(false),
            Value::Number(5.0),
            Value::Number(11.0),
            Value::Number(13.0),
            Value::from("gdgdg"),
        ]),
    );
}

#[test]
fn set_enforces_post_trap_invariants_and_skips_them_after_false() {
    run(
        r#"
        let trace = '';
        const target = {};
        const inner = new Proxy(target, {
            getOwnPropertyDescriptor(t, k) {
                trace += 'D';
                return Reflect.getOwnPropertyDescriptor(t, k);
            },
        });
        let pair;
        const handler = {get set() {
            trace += 'L';
            pair.revoke();
            return function(t, key, value, receiver) {
                if (this !== handler || t !== inner || receiver !== pair.proxy) throw 1;
                trace += 'T';
                Object.defineProperty(target, key, {value: -0});
                return true;
            };
        }};
        pair = Proxy.revocable(inner, handler);
        try { Reflect.set(pair.proxy, 'zero', 0); }
        catch (e) { if (!(e instanceof TypeError)) throw e; trace += 'R'; }
        const accepting = new Proxy(inner, {set() { return 1; }});
        const stable = Reflect.set(accepting, 'zero', -0);
        Object.defineProperty(target, 'nan', {value: NaN});
        const nan = Reflect.set(accepting, 'nan', NaN);
        Object.defineProperty(target, 'getter', {get() {}});
        let refused = false;
        try { Reflect.set(accepting, 'getter', undefined); }
        catch (e) { refused = e instanceof TypeError; }

        const rejecting = new Proxy(inner, {set() { return 0; }});
        const rejected = Reflect.set(rejecting, 'zero', 0);
        let strict = false;
        try { rejecting.zero = 0; }
        catch (e) { strict = e instanceof TypeError; }
        [stable, nan, refused, rejected, strict, trace];
        "#,
        Outcome::Array(&[
            Value::Bool(true),
            Value::Bool(true),
            Value::Bool(true),
            Value::Bool(false),
            Value::Bool(true),
            Value::from("LTDRDDD"),
        ]),
    );
    run(
        "Reflect.set(new Proxy({}, {set: 42}), 'x', 0);",
        Outcome::Abrupt(GuestError::TypeError),
    );
}
