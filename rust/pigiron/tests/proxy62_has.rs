//! Trace the Proxy [[HasProperty]] boundaries through guest `in` and Reflect.has.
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
fn has_rejects_hiding_own_properties_in_the_specified_order() {
    check(
        r#"
        const object = {loose:1};
        Object.defineProperty(object, 'fixed', {value:1});
        let trace = '';
        const inner = new Proxy(object,{
            getOwnPropertyDescriptor(t,k){trace+='d';return Reflect.getOwnPropertyDescriptor(t,k);},
            isExtensible(t){trace+='e';return Reflect.isExtensible(t);}
        });
        const handler = {has(t,k){trace+='h'; return k==='virtual';}};
        const outer = new Proxy(inner,handler);
        const inheritor = Object.create(outer);
        let ok = ('virtual' in inheritor) && trace === 'h';
        ok = ok && !Reflect.has(outer,'absent') && trace === 'hhd';
        ok = ok && !('loose' in outer) && trace === 'hhdhde';
        try { Reflect.has(outer,'fixed'); ok = false; } catch (e) { ok = ok && e instanceof TypeError; }
        ok = ok && trace === 'hhdhdehd';
        Object.preventExtensions(object);
        try { Reflect.has(outer,'loose'); ok = false; } catch(e) { ok = ok && e instanceof TypeError; }
        ok && trace === 'hhdhdehdhde';
    "#,
    );
}

#[test]
fn has_forwards_symbol_identity_and_checks_target_before_key_conversion() {
    check(
        r#"
        const sym = Symbol('q');
        const target = {};
        Object.defineProperty(target,sym,{value:9});
        let got = 0;
        const inherited = Object.create(new Proxy(target, {has:null}));
        const p = new Proxy(target,{has(t,k) {got++; return t === target && k === sym;}});
        let ok = sym in inherited && Reflect.has(p,sym) && !(Symbol('q') in p);
        try {Reflect.has(null, {toString(){got += 100;return 'x';}}); ok=false;}
        catch(e){ok = ok && e instanceof TypeError;}
        ok && got === 2;
    "#,
    );
}

#[test]
fn delete_checks_remaining_properties_after_the_trap_and_preserves_boolean_refusal() {
    check(
        r#"
        const object = {loose:1,removed:1};
        Object.defineProperty(object,'fixed',{value:1});
        const log = [];
        const inner = new Proxy(object, {
            getOwnPropertyDescriptor(t,k){ log.push('d');return Reflect.getOwnPropertyDescriptor(t,k); },
            isExtensible(t){ log.push('e');return Reflect.isExtensible(t); }
        });
        const h = {deleteProperty(t,k) {log.push('x');return false;}};
        const p = new Proxy(inner,h);
        let ok = !Reflect.deleteProperty(p,'fixed') && log.join('') === 'x';
        try { delete p.loose; ok=false; } catch(e) { ok = ok && e instanceof TypeError; }
        h.deleteProperty = function(t,k){log.push('y'); if(k==='removed'){delete object.removed;} return true;};
        ok = ok && delete p.removed && !('removed' in object) && log.join('') === 'xxyd';
        try { Reflect.deleteProperty(p,'fixed'); ok=false; } catch(e) { ok = ok && e instanceof TypeError; }
        Object.preventExtensions(object);
        try { Reflect.deleteProperty(p,'loose'); ok=false; } catch(e) { ok = ok && e instanceof TypeError; }
        ok && log.join('') === 'xxydydyde' && !Reflect.deleteProperty(new Uint8Array(1),'0');
    "#,
    );
}
