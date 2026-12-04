//! Guest-visible Proxy [[GetOwnProperty]] dispatch and invariants.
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

fn check(source: &str) {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_proxy_compartment(&mut group, 1, &[]).unwrap();
    script_oracle::check(
        &mut group,
        ScriptProfile::Proxy62,
        source,
        script_oracle::Outcome::Value(Value::Bool(true)),
    );
}

#[test]
fn nested_target_observation_precedes_descriptor_conversion() {
    check(
        r#"
        let trace = '';
        const target = new Proxy({}, {
          getOwnPropertyDescriptor(t, k) { trace += 'd'; return undefined; },
          isExtensible(t) { trace += 'i'; return true; }
        });
        const fields = new Proxy({}, {
          has(t,k) { trace += ':' + k; return k === 'configurable' || k === 'value'; },
          get(t,k,r) { trace += '=' + k; return k === 'value' ? 17 : true; }
        });
        const handler = {
          get getOwnPropertyDescriptor() {
            trace += 's';
            return function(t,k) {
              trace += this === handler && t === target && k === 'x' ? 'c' : '!';
              return fields;
            };
          }
        };
        const outer = new Proxy(target, handler);
        const dispatch = Reflect.getOwnPropertyDescriptor;
        const d = dispatch(outer, 'x');
        const expected =
          'scdi:enumerable:configurable=configurable:value=value:writable:get:set';
        const first = trace === expected && d.value === 17 && d.writable === false &&
          d.enumerable === false && d.configurable === true;
        const e = Object.getOwnPropertyDescriptor(new Proxy(outer, {}), 'x');
        first && e.value === 17 && trace === expected + expected;
    "#,
    );
}

#[test]
fn hiding_and_incompatible_descriptors_throw_in_the_prescribed_order() {
    check(
        r#"
        let trace = '';
        const target = Object.defineProperty({}, 'x', {value: -0, writable: true});
        const inner = new Proxy(target, {
          getOwnPropertyDescriptor(t,k) { trace += 'd'; return Reflect.getOwnPropertyDescriptor(t,k); },
          isExtensible(t) { trace += 'i'; return Reflect.isExtensible(t); }
        });
        const h = {getOwnPropertyDescriptor() { return result; }};
        const proxy = new Proxy(inner, h);
        let result, ok = true;
        function rejects() {
          try { Reflect.getOwnPropertyDescriptor(proxy, 'x'); return false; }
          catch (e) { return e instanceof TypeError; }
        }
        ok = rejects() && trace === 'd';
        result = null;
        ok = ok && rejects() && trace === 'd';
        result = {value: -0, writable: false};
        ok = ok && rejects() && trace === 'ddi';
        result = {value: 1, writable: true};
        ok = ok && Reflect.getOwnPropertyDescriptor(proxy, 'x').value === 1;
        Object.defineProperty(target, 'x', {writable: false});
        result = {value: 0};
        ok = ok && rejects();
        result = {value: -0};
        const d = Reflect.getOwnPropertyDescriptor(proxy, 'x');
        ok && (1 / d.value === -Infinity) && !d.writable && !d.configurable;
    "#,
    );
}

#[test]
fn descriptor_presence_and_reentrant_revocation_are_observable() {
    check(
        r#"
        let trace = '';
        const object = {};
        const handler = {
          get getOwnPropertyDescriptor() {
            trace += 's';
            pair.revoke();
            return function(t,k) {
              trace += this === handler && t === object ? 'c' : '!';
              return new Proxy({}, {
                has(t,k) { return k === 'get' || k === 'set'; },
                get(t,k) { trace += k; return k === 'get' ? null : undefined; }
              });
            };
          }
        };
        const pair = Proxy.revocable(object, handler);
        let ok = true;
        try { Object.getOwnPropertyDescriptor(pair.proxy, 'x'); ok = false; }
        catch(e) { ok = e instanceof TypeError && trace === 'scget'; }
        try { Reflect.getOwnPropertyDescriptor(pair.proxy, 'x'); ok = false; }
        catch(e) { ok = ok && e instanceof TypeError && trace === 'scget'; }
        const proxy = new Proxy(object, {
          getOwnPropertyDescriptor() { return {value: undefined, get: undefined}; }
        });
        try { Reflect.getOwnPropertyDescriptor(proxy, 'x'); ok = false; }
        catch(e) { ok = ok && e instanceof TypeError; }
        ok;
    "#,
    );
}

#[test]
fn define_dispatch_exposes_partial_descriptors_and_stops_on_refusal() {
    check(
        r#"
        let trace = '';
        const key = Symbol('k');
        const target = new Proxy({}, {
          getOwnPropertyDescriptor() { trace += 'd'; return undefined; },
          isExtensible() { trace += 'i'; return true; }
        });
        let permit = false;
        const handler = {
          get defineProperty() {
            trace += 's';
            return function(t, k, d) {
              const names = Reflect.ownKeys(d);
              trace += this === handler && t === target && k === key &&
                names.length === 2 && names[0] === 'value' &&
                names[1] === 'enumerable' && d.value === undefined &&
                d.enumerable === true ? 'c' : '!';
              return permit ? {} : 0;
            };
          }
        };
        const desc = new Proxy({}, {
          has(t,k) { trace += ':' + k; return k === 'value' || k === 'enumerable'; },
          get(t,k) { trace += '=' + k; return k === 'enumerable' ? 1 : undefined; }
        });
        const proxy = new Proxy(target, handler);
        const define = Reflect.defineProperty;
        const conversion =
          ':enumerable=enumerable:configurable:value=value:writable:get:set';
        let ok = define(proxy, key, desc) === false && trace === conversion + 'sc';
        try { Object.defineProperty(proxy, key, desc); ok = false; }
        catch (e) { ok = ok && e instanceof TypeError; }
        ok = ok && trace === conversion + 'sc' + conversion + 'sc';
        permit = true;
        ok && define(new Proxy(proxy, {}), key, desc) === true &&
          trace === conversion + 'sc' + conversion + 'sc' + conversion + 'scdi';
    "#,
    );
}

#[test]
fn define_uses_post_trap_target_state_and_enforces_frozen_transitions() {
    check(
        r#"
        const target = {};
        let mutate = false;
        const p = new Proxy(target, {
          defineProperty(t,k,d) {
            if (mutate) return Reflect.defineProperty(t,k,d);
            return true;
          }
        });
        function rejects(k, d) {
          try { Reflect.defineProperty(p,k,d); return false; }
          catch (e) { return e instanceof TypeError; }
        }
        let ok = rejects('x', {configurable:false});
        mutate = true;
        ok = ok && Object.defineProperty(p,'x',{value:1,writable:true,configurable:false}) === p;
        mutate = false;
        ok = ok && rejects('x', {writable:false}) && !rejects('x', {value:2});
        mutate = true;
        ok = ok && Reflect.defineProperty(p, 'x', {writable:false});
        mutate = false;
        ok = ok && rejects('x', {value:2}) && !rejects('x', {value:1});
        Object.preventExtensions(target);
        ok && rejects('y', {}) && Reflect.defineProperty(new Proxy(target,{}), 'y', {}) === false;
    "#,
    );
}

#[test]
fn reflect_define_distinguishes_exotic_refusal_from_abrupt_conversion() {
    check(
        r#"
        const array = [1, 2, 3];
        Object.defineProperty(array, '1', {configurable:false});
        let ok = Reflect.defineProperty(new Proxy(array,{}), 'length',
                                        {value:0,writable:false}) === false;
        ok = ok && array.length === 2 && Reflect.getOwnPropertyDescriptor(array, '2') === undefined;
        try { Reflect.defineProperty(array, 'length', {value:3.5}); ok = false; }
        catch (e) { ok = ok && e instanceof RangeError; }
        const bytes = new Uint8Array(1);
        try { Reflect.defineProperty(bytes, '0', {value:Symbol('x')}); ok = false; }
        catch (e) { ok = ok && e instanceof TypeError; }
        ok && Reflect.defineProperty(bytes, '1', {value:4}) === false &&
          Reflect.defineProperty(bytes, '0', {value:257}) === true && bytes[0] === 1;
    "#,
    );
}

#[test]
fn object_prototype_own_property_predicates_use_the_trap() {
    check(
        r#"
        let trace = '';
        const proxy = new Proxy({}, {
          getOwnPropertyDescriptor(t,k) {
            trace += k;
            if (k === 'absent') return undefined;
            return {enumerable:k === 'yes',configurable:true};
          }
        });
        const own = Object.prototype.hasOwnProperty;
        const enumerable = Object.prototype.propertyIsEnumerable;
        own.call(proxy, 'yes') && !own.call(proxy, 'absent') &&
          !enumerable.call(proxy, 'no') && enumerable.call(proxy, 'yes') &&
          trace === 'yesabsentnoyes';
    "#,
    );
}
