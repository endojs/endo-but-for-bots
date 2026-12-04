//! Ordered own-key trap results, invariant ordering, and bounded resources.
#![forbid(unsafe_code)]
#![cfg(feature = "conformance-cli")]

#[path = "support/script_oracle.rs"]
mod script_oracle;

use pigiron::{
    heap::Value,
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    store::{MemoryStore, Store},
    vm::{create_proxy_compartment, evaluate, DeliveryProgress, GuestError},
};
use script_oracle::{check, Outcome};

const PROFILE: ScriptProfile = ScriptProfile::Proxy62;

fn run(source: &str, expected: Outcome<'_>) {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_proxy_compartment(&mut group, 1, &[]).unwrap();
    check(&mut group, PROFILE, source, expected);
}

fn resource(source: &str, expected: &str) {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_proxy_compartment(&mut group, 1, &[]).unwrap();
    let artifact = compile_artifact_for_profile(source, PROFILE).unwrap();
    install_for_profile(&mut group, 1, &artifact, PROFILE).unwrap();
    let (progress, _) = evaluate(&mut group, 1, source, 5_000_000).unwrap();
    assert!(
        matches!(progress, DeliveryProgress::ResourceExhausted {resource, ..} if resource == expected),
        "{progress:?}"
    );
}

#[test]
fn retains_typed_keys_and_result_order_when_filtering() {
    run(
        r#"
        const symbol = Symbol('a');
        const other = Symbol('a');
        const target = Object.defineProperty({}, 'a', {enumerable: true});
        const proxy = new Proxy(target, {
            ownKeys() { return ['9', symbol, '1', other, '\uD800', '\uFFFD', 'a']; }
        });
        const keys = Reflect.ownKeys(proxy);
        const names = Object.getOwnPropertyNames(proxy);
        const symbols = Object.getOwnPropertySymbols(proxy);
        const enumerable = Object.keys(proxy);
        [
            keys.length === 7 && keys[0] === '9' && keys[1] === symbol &&
                keys[2] === '1' && keys[3] === other && keys[6] === 'a',
            names[0] === '9' && names[1] === '1' &&
                names[2] === '\uD800' && names[3] === '\uFFFD' && names[4] === 'a',
            symbols.length === 2 && symbols[0] === symbol && symbols[1] === other,
            enumerable.length === 1 && enumerable[0] === 'a',
        ];
        "#,
        Outcome::Array(&[
            Value::Bool(true),
            Value::Bool(true),
            Value::Bool(true),
            Value::Bool(true),
        ]),
    );
}

#[test]
fn reads_complete_valid_list_before_duplicate_or_target_checks() {
    run(
        r#"
        const marker = {};
        let trace = '';
        const target = new Proxy({}, {isExtensible() { trace += '!'; return true; }});
        const invalid = new Proxy(target, {ownKeys() {
            return {
                length: 3,
                get 0() { trace += '0'; return 'a'; },
                get 1() { trace += '1'; return 'a'; },
                get 2() { trace += '2'; throw marker; },
            };
        }});
        try { Reflect.ownKeys(invalid); }
        catch (e) { if (e !== marker) throw e; trace += 'm'; }
        const duplicate = new Proxy(target, {ownKeys() { return ['a', 'a']; }});
        try { Reflect.ownKeys(duplicate); }
        catch (e) { if (!(e instanceof TypeError)) throw e; trace += 'd'; }
        trace;
        "#,
        Outcome::Value(Value::from("012md")),
    );
    run(
        "Reflect.ownKeys(new Proxy({}, {ownKeys() { return [1]; }}));",
        Outcome::Abrupt(GuestError::TypeError),
    );
}

#[test]
fn checks_target_extensibility_then_keys_then_descriptors_in_target_order() {
    run(
        r#"
        let trace = '';
        const target = {open: 1};
        Object.defineProperty(target, 'fixed', {value: 2});
        const inner = new Proxy(target, {
            isExtensible(t) { trace += 'E'; return Reflect.isExtensible(t); },
            ownKeys(t) { trace += 'K'; return Reflect.ownKeys(t); },
            getOwnPropertyDescriptor(t, key) {
                trace += key === 'open' ? 'o' : 'f';
                return Reflect.getOwnPropertyDescriptor(t, key);
            },
        });
        const missing = new Proxy(inner, {ownKeys() { return ['open']; }});
        try { Reflect.ownKeys(missing); }
        catch (e) { if (!(e instanceof TypeError)) throw e; trace += 'm'; }

        Object.preventExtensions(target);
        const extra = new Proxy(inner, {ownKeys() { return ['fixed', 'extra', 'open']; }});
        try { Reflect.ownKeys(extra); }
        catch (e) { if (!(e instanceof TypeError)) throw e; trace += 'x'; }

        const reordered = new Proxy(inner, {ownKeys() { return ['fixed', 'open']; }});
        const keys = Reflect.ownKeys(reordered);
        [keys[0], keys[1], trace];
        "#,
        Outcome::Array(&[
            Value::from("fixed"),
            Value::from("open"),
            Value::from("EKofmEKofxEKof"),
        ]),
    );
}

#[test]
fn bounds_array_like_length_code_units_and_trie_memory() {
    resource(
        r#"
        const p = new Proxy({}, {ownKeys() {
            return {length: 65538, get 0() { throw 1; }};
        }});
        Reflect.ownKeys(p);
        "#,
        "proxy-own-keys-entries",
    );
    resource(
        r#"
        const p = new Proxy(new Uint8Array(65538), {});
        Reflect.ownKeys(p);
        "#,
        "proxy-own-keys-entries",
    );
    resource(
        r#"
        let key = 'x';
        for (let i = 0; i < 16; i++) key += key;
        const p = new Proxy({}, {ownKeys() {
            return [key,key,key,key,key,key,key,key,key,key,key,key,key,key,key,key,key];
        }});
        Reflect.ownKeys(p);
        "#,
        "proxy-own-keys-units",
    );
    resource(
        r#"
        let key = 'x';
        for (let i = 0; i < 15; i++) key += key;
        const p = new Proxy({}, {ownKeys() {
            return ['a'+key,'b'+key,'c'+key,'d'+key,'e'+key,'f'+key,'g'+key,'h'+key,'i'+key];
        }});
        Reflect.ownKeys(p);
        "#,
        "proxy-scratch-bytes",
    );
}

#[test]
fn ordinary_reflect_own_keys_keeps_predecessor_limits_and_fuel_precedence() {
    use pigiron::vm::create_json_compartment;

    fn observe(profile: ScriptProfile, length: u32, budget: u64) -> DeliveryProgress {
        let store = MemoryStore::new();
        let mut group = store.begin(None).unwrap();
        if profile == ScriptProfile::Json61 {
            create_json_compartment(&mut group, 1, &[]).unwrap();
        } else {
            create_proxy_compartment(&mut group, 1, &[]).unwrap();
        }
        let seed = format!("var view = new Uint8Array({length});");
        let source = "Reflect.ownKeys(view);";
        for script in [&seed, source] {
            let artifact = compile_artifact_for_profile(script, profile).unwrap();
            install_for_profile(&mut group, 1, &artifact, profile).unwrap();
        }
        assert!(matches!(
            evaluate(&mut group, 1, &seed, 5_000_000).unwrap().0,
            DeliveryProgress::Quiescent { .. }
        ));
        evaluate(&mut group, 1, source, budget).unwrap().0
    }

    let older = ScriptProfile::Json61;
    let newer = ScriptProfile::Proxy62;
    for (length, budget) in [(3, 1_000), (65_537, 40_000), (65_537, 100_000)] {
        match (
            observe(older, length, budget),
            observe(newer, length, budget),
        ) {
            (
                DeliveryProgress::Quiescent { fuel: old },
                DeliveryProgress::Quiescent { fuel: new },
            ) if length == 3 => assert_eq!(old.consumed, new.consumed),
            (
                DeliveryProgress::FuelExhausted { fuel: old },
                DeliveryProgress::FuelExhausted { fuel: new },
            ) if budget == 40_000 => assert_eq!(old.consumed, new.consumed),
            (
                DeliveryProgress::ResourceExhausted {
                    resource: "own-properties",
                    fuel: old,
                },
                DeliveryProgress::ResourceExhausted {
                    resource: "own-properties",
                    fuel: new,
                },
            ) if budget == 100_000 => assert_eq!(old.consumed, new.consumed),
            (old, new) => panic!("unexpected outcomes {old:?} and {new:?}"),
        }
    }
}
