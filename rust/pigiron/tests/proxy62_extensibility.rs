//! Guest-visible Proxy extensibility operations and their invariant reads.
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
fn extensibility_observes_target_after_trap_and_skips_it_on_refusal() {
    check(
        r#"
        let trace = '';
        const object = {};
        const target = new Proxy(object, {
          isExtensible(t) { trace += 'i'; return Reflect.isExtensible(t); }
        });
        const h = {
          preventExtensions(t) { trace += this === h && t === target ? 'p' : '!'; return 0; }
        };
        const outer = new Proxy(target, h);
        let ok = Reflect.preventExtensions(outer) === false && trace === 'p';
        try { Object.preventExtensions(outer); ok = false; } catch (e) { ok = ok && e instanceof TypeError; }
        ok = ok && trace === 'pp';
        h.preventExtensions = function(t) { trace += 'x'; return true; };
        try { Reflect.preventExtensions(outer); ok = false; } catch (e) { ok = ok && e instanceof TypeError; }
        ok = ok && trace === 'ppxi';
        h.preventExtensions = function(t) { trace += 'y'; Object.preventExtensions(object); return {}; };
        ok && Object.preventExtensions(outer) === outer && trace === 'ppxiyi' &&
          !Reflect.isExtensible(object) && !Object.isExtensible(outer) && trace === 'ppxiyii';
    "#,
    );
}

#[test]
fn is_extensible_checks_truthiness_and_target_after_reentrant_revocation() {
    check(
        r#"
        let count = 0;
        let current;
        const object = {};
        const h = { get isExtensible() {
          const that = this;
          current();
          return function(t) {
            count++;
            return that === h && this === h && t === object ? {} : false;
          };
        }};
        const pair = Proxy.revocable(object,h);
        current = pair.revoke;
        let ok = Reflect.isExtensible(pair.proxy);
        try { Object.isExtensible(pair.proxy); ok = false; } catch (e) { ok = ok && e instanceof TypeError; }
        const liar = new Proxy(object,{isExtensible() {return false;}});
        try { Reflect.isExtensible(liar); ok = false; } catch (e) { ok = ok && e instanceof TypeError; }
        ok && count === 1 && !Object.isExtensible(3) && Object.preventExtensions(3) === 3;
    "#,
    );
}
