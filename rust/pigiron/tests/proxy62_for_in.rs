//! Proxy-backed enumeration through Script for-in.
#![forbid(unsafe_code)]
#![cfg(feature = "conformance-cli")]

#[allow(dead_code)]
#[path = "support/script_oracle.rs"]
mod script_oracle;

use pigiron::{
    heap::Value,
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    store::{MemoryStore, NextHead, Publication, Store, StoreGroup},
    vm::{create_proxy_compartment, evaluate, DeliveryProgress},
};

fn check(source: &str, expected: Value) {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_proxy_compartment(&mut group, 1, &[]).unwrap();
    script_oracle::check(
        &mut group,
        ScriptProfile::Proxy62,
        source,
        script_oracle::Outcome::Value(expected),
    );
}

#[test]
fn own_keys_are_snapped_in_trap_order_and_unseen_string_descriptors_are_live() {
    check(
        r#"
        let trace = '';
        const parent = new Proxy({}, {
          ownKeys() { trace += 'P;'; return ['hidden', 'gone', 'inherited']; },
          getOwnPropertyDescriptor(t, k) {
            trace += 'p' + k + ';';
            return {configurable: true, enumerable: true};
          },
          getPrototypeOf() { trace += 'Q;'; return null; }
        });
        const source = new Proxy({}, {
          ownKeys() { trace += 'K;'; return ['10', Symbol.iterator, '2', 'hidden', 'gone']; },
          getOwnPropertyDescriptor(t, k) {
            trace += 'd' + k + ';';
            if (k === 'gone') return;
            return {configurable: true, enumerable: k !== 'hidden'};
          },
          getPrototypeOf() { trace += 'G;'; return parent; }
        });
        for (const k in source) trace += '=' + k + ';';
        trace;
        "#,
        Value::from("K;d10;=10;d2;=2;dhidden;dgone;G;P;pgone;=gone;pinherited;=inherited;Q;"),
    );
}

#[test]
fn virtual_prototype_can_revisit_a_level_then_exit() {
    check(
        r#"
        let trace = '', reads = 0;
        const p = new Proxy({a: 1}, {
          ownKeys() { trace += 'K'; return ['a']; },
          getOwnPropertyDescriptor(t, k) { trace += 'D'; return Reflect.getOwnPropertyDescriptor(t, k); },
          getPrototypeOf() { trace += 'G'; return reads++ === 0 ? p : null; }
        });
        for (const key in p) trace += key;
        trace;
        "#,
        Value::from("KDaGKG"),
    );
}

#[test]
fn revocation_before_candidate_lookup_throws_and_unwinds_the_cursor() {
    check(
        r#"
        let trace = '';
        const pair = Proxy.revocable({a: 1, b: 2}, {
          ownKeys() { trace += 'K'; return ['a', 'b']; },
          getOwnPropertyDescriptor(t, k) { trace += 'D'; return Reflect.getOwnPropertyDescriptor(t, k); },
          getPrototypeOf() { trace += 'G'; return null; }
        });
        try { for (const key in pair.proxy) { trace += key; pair.revoke(); } }
        catch (e) { if (e instanceof TypeError) trace += 'T'; }
        for (const key in {c: 3}) trace += key;
        trace;
        "#,
        Value::from("KDaTc"),
    );
}

#[test]
fn permanent_virtual_prototype_cycle_hits_the_depth_resource() {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_proxy_compartment(&mut group, 1, &[]).unwrap();
    let source = r#"
        const p = new Proxy({}, {getPrototypeOf() { return p; }});
        for (const key in p) throw key;
    "#;
    let profile = ScriptProfile::Proxy62;
    let artifact = compile_artifact_for_profile(source, profile).unwrap();
    install_for_profile(&mut group, 1, &artifact, profile).unwrap();
    let mut previous = None;
    for _ in 0..2 {
        let (progress, outcome) = evaluate(&mut group, 1, source, 1_000_000).unwrap();
        let DeliveryProgress::ResourceExhausted { resource, fuel } = progress else {
            panic!("unexpected completion: {progress:?}");
        };
        assert_eq!(resource, "prototype-depth");
        assert!(outcome.is_none());
        if let Some(consumed) = previous {
            assert_eq!(consumed, fuel.consumed);
        }
        previous = Some(fuel.consumed);
    }
}

fn start_suspended(store: &impl Store) {
    let mut group = store.begin(None).unwrap();
    create_proxy_compartment(&mut group, 1, &[]).unwrap();
    script_oracle::check(
        &mut group,
        ScriptProfile::Proxy62,
        r#"
        let trace = '';
        const target = {a: 1, b: 2};
        const source = new Proxy(target, {
          ownKeys() { trace += 'K;'; return ['a', 'b']; },
          getOwnPropertyDescriptor(t, k) {
            trace += k + ';';
            return Reflect.getOwnPropertyDescriptor(t, k);
          },
          getPrototypeOf() { trace += 'G;'; return {b: 3}; }
        });
        function* keys() { for (const key in source) yield key; }
        const iterator = keys();
        iterator.next().value === 'a' && trace === 'K;a;';
        "#,
        script_oracle::Outcome::Value(Value::Bool(true)),
    );
    assert!(matches!(
        group.commit(
            NextHead {
                revision: "suspended".into(),
                format_version: "62".into(),
                consumer: Vec::new(),
            },
            &[],
        ),
        Publication::Committed(_)
    ));
}

fn resume_suspended(store: &impl Store) {
    let mut group = store.begin(Some("suspended")).unwrap();
    script_oracle::check(
        &mut group,
        ScriptProfile::Proxy62,
        r#"
        delete target.b;
        target.late = 3;
        iterator.next().value === 'b' && iterator.next().done && trace === 'K;a;b;G;';
        "#,
        script_oracle::Outcome::Value(Value::Bool(true)),
    );
}

#[test]
fn suspended_cursor_keeps_the_snapshot_across_a_memory_checkpoint() {
    let store = MemoryStore::new();
    start_suspended(&store);
    resume_suspended(&store);
}

#[cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]
#[allow(dead_code)]
#[path = "support/cold.rs"]
mod cold;

#[cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]
#[test]
fn suspended_cursor_keeps_the_snapshot_across_sqlite_reopen() {
    use pigiron::sqlite::SqliteStore;

    let fixture = cold::Fixture::new();
    start_suspended(&SqliteStore::open(&fixture.path()).unwrap());
    resume_suspended(&SqliteStore::open(&fixture.path()).unwrap());
}
