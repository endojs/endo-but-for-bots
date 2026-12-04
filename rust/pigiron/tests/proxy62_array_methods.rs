//! Array consumers of Proxy internal methods.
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
fn callbacks_and_reductions_observe_has_before_get() {
    check(
        r#"
        let trace = '';
        const target = {0: 10, length: 2};
        const proxy = new Proxy(target, {
            has(t, k) {
                trace += 'h' + k;
                return k === '1';
            },
            get(t, k, r) {
                trace += 'g' + k;
                return k === '1' ? 7 : Reflect.get(t, k, r);
            },
            getPrototypeOf() { throw 'unexpected getPrototypeOf'; }
        });
        let ok = true;
        Array.prototype.forEach.call(proxy, (value, index, receiver) => {
            trace += 'c' + index;
            ok = value === 7 && receiver === proxy;
        });
        ok = ok && trace === 'glengthh0h1g1c1';
        trace = '';
        const child = Object.create(proxy);
        const total = Array.prototype.reduceRight.call(child, (acc, value, index, receiver) => {
            trace += 'c' + index;
            ok = ok && receiver === child;
            return acc + value;
        }, 3);
        ok && total === 10 && trace === 'glengthh1g1c1h0';
        "#,
    );
}

#[test]
fn map_and_filter_construct_species_and_define_result_indices() {
    check(
        r#"
        let trace = '';
        const output = new Proxy({}, {
            set() { throw 'unexpected set'; },
            defineProperty(t, k, d) {
                trace += 'd' + k + d.value;
                return d.writable && d.enumerable && d.configurable &&
                    Reflect.defineProperty(t, k, d);
            }
        });
        function Species() {}
        const species = new Proxy(Species, {
            construct(t, args, newTarget) {
                if (t !== Species || newTarget !== species) throw 'constructor identity';
                trace += 'c' + args[0];
                return output;
            }
        });
        function Constructor() {}
        const constructor = new Proxy(Constructor, {
            get(t, k) {
                if (k !== Symbol.species) throw 'unexpected constructor key';
                trace += 's';
                return species;
            }
        });
        const source = [4];
        Object.defineProperty(source, 'constructor', {value: constructor});
        const proxy = new Proxy(new Proxy(source, {}), {});
        const mapped = Array.prototype.map.call(proxy, v => v * 2);
        let ok = Array.isArray(proxy) && mapped === output && mapped[0] === 8 &&
            trace === 'sc1d08';
        trace = '';
        const filtered = Array.prototype.filter.call(proxy, v => v === 4);
        ok && filtered === output && filtered[0] === 4 && trace === 'sc0d04';
        "#,
    );
}

#[test]
fn species_checks_constructor_realm_before_getting_species() {
    check(
        r#"
        function Constructor() {}
        const pair = Proxy.revocable(Constructor, {});
        let speciesReads = 0;
        const constructor = new Proxy(pair.proxy, {
            get() {
                speciesReads++;
                return Constructor;
            }
        });
        const array = [];
        Object.defineProperty(array, 'constructor', {value: constructor});
        pair.revoke();
        let threw = false;
        try { array.map(v => v); }
        catch (e) { threw = e instanceof TypeError; }
        threw && speciesReads === 0;
        "#,
    );
}

#[test]
fn end_mutations_use_proxy_set_and_delete_in_order() {
    check(
        r#"
        let trace = '';
        let refuseDelete = false;
        let refuseSet = false;
        const target = {length: 0};
        const proxy = new Proxy(target, {
            get(t, k, r) {
                trace += 'g' + k;
                return Reflect.get(t, k, r);
            },
            set(t, k, v, r) {
                trace += 's' + k + v;
                return r === proxy && !refuseSet && Reflect.set(t, k, v);
            },
            deleteProperty(t, k) {
                trace += 'd' + k;
                return !refuseDelete && Reflect.deleteProperty(t, k);
            }
        });
        let ok = Array.prototype.push.call(proxy, 7) === 1 &&
            trace === 'glengths07slength1';
        trace = '';
        refuseDelete = true;
        try { Array.prototype.pop.call(proxy); ok = false; }
        catch (e) { ok = ok && e instanceof TypeError; }
        ok = ok && trace === 'glengthg0d0' && target.length === 1;
        trace = '';
        refuseDelete = false;
        ok = ok && Array.prototype.pop.call(proxy) === 7 &&
            trace === 'glengthg0d0slength0' && !('0' in target);
        trace = '';
        refuseSet = true;
        try { Array.prototype.push.call(proxy, 8); ok = false; }
        catch (e) { ok = ok && e instanceof TypeError; }
        ok && trace === 'glengths08';
        "#,
    );
}

#[test]
fn to_string_fallback_observes_proxy_array_brand_and_revocation() {
    check(
        r#"
        const array = [];
        let revokeOnGet = false;
        let trace = '';
        const pair = Proxy.revocable(array, {
            get(t, k) {
                if (k === 'join') {
                    trace += 'j';
                    if (revokeOnGet) pair.revoke();
                    return null;
                }
                if (k === Symbol.toStringTag) trace += 't';
            }
        });
        const inner = pair.proxy;
        const outer = new Proxy(inner, {});
        let ok = Array.prototype.toString.call(outer) === '[object Array]' && trace === 'jt';
        trace = '';
        revokeOnGet = true;
        try { Array.prototype.toString.call(outer); ok = false; }
        catch (e) { ok = ok && e instanceof TypeError; }
        ok && trace === 'j';
        "#,
    );
}
