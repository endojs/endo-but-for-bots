//! Guest prototype dispatch, invariant reads, and the raw ordinary cycle check.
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
fn ordinary_cycle_check_stops_at_first_exotic_and_instanceof_uses_guest_dispatch() {
    check(
        r#"
        function T() {}
        const o = {};
        let reads = 0;
        const p = new Proxy({}, {getPrototypeOf() { reads++; return reads === 1 ? p : T.prototype; }});
        let ok = Reflect.setPrototypeOf(o,p) && reads === 0 && Object.getPrototypeOf(o) === p;
        ok = ok && o instanceof T && reads === 2;
        const head = {};
        const child = Object.create(head);
        ok && !Reflect.setPrototypeOf(head,child) && !Reflect.setPrototypeOf(head,head);
    "#,
    );
}

#[test]
fn prototype_traps_validate_results_and_compare_post_trap_target() {
    check(
        r#"
        const target = {};
        const a = {};
        let trace = '';
        const inner = new Proxy(target, {
          getPrototypeOf(t){ trace += 'g'; return Reflect.getPrototypeOf(t); },
          isExtensible(t){ trace += 'e'; return Reflect.isExtensible(t); }
        });
        const h = {getPrototypeOf(){ trace += 'G'; return a; },setPrototypeOf(){ trace += 'S'; return false; }};
        const p = new Proxy(inner,h);
        let ok = Reflect.getPrototypeOf(p) === a && trace === 'Ge';
        ok = ok && !Reflect.setPrototypeOf(p,null) && trace === 'GeS';
        h.getPrototypeOf = function(){ trace += 'x'; return 1; };
        try { Object.getPrototypeOf(p); ok = false; } catch(e) { ok = ok && e instanceof TypeError; }
        ok = ok && trace === 'GeSx';
        h.setPrototypeOf = function(t,v){ trace += 'w'; Object.preventExtensions(target); return {}; };
        try { Object.setPrototypeOf(p,a); ok=false; } catch(e) { ok = ok && e instanceof TypeError; }
        ok && trace === 'GeSxweg' && Reflect.setPrototypeOf(p,Object.prototype) && trace === 'GeSxwegweg';
    "#,
    );
}

#[test]
fn a_revoked_proxy_in_an_ordinary_prototype_chain_preserves_own_property_access() {
    check(
        r#"
        let trace = '';
        const pair = Proxy.revocable({x: 7}, {
          get(t, k, r) { trace += 'g'; return Reflect.get(t, k, r); },
          has(t, k) { trace += 'h'; return Reflect.has(t, k); },
          set(t, k, v, r) { trace += 's'; return Reflect.set(t, k, v, r); }
        });
        const child = { own: 11, fromSuper() { return super.x; } };
        Object.setPrototypeOf(child, pair.proxy);
        if (child.x !== 7 || !('x' in child) || child.fromSuper() !== 7) throw 1;
        child.written = 13;
        if (trace !== 'ghgs' || child.written !== 13) throw 2;
        pair.revoke();
        function revoked(f) {
          try { f(); } catch (e) { return e instanceof TypeError; }
          return false;
        }
        const activeTrace = trace;
        const blocked = revoked(() => child.x) && revoked(() => 'x' in child)
          && revoked(() => { child.missing = 5; }) && revoked(() => child.fromSuper());
        child.own = 17;
        blocked && trace === activeTrace && child.own === 17 && ('written' in child)
          && !Object.getOwnPropertyDescriptor(child, 'missing')
          && Object.getPrototypeOf(child) === pair.proxy;
        "#,
    );
}
