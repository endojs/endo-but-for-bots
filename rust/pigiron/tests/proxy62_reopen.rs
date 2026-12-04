//! Durable Proxy aliases and the transaction boundary for a captured revoker.
#![forbid(unsafe_code)]
#![cfg(all(
    feature = "conformance-cli",
    feature = "native-sqlite",
    not(target_arch = "wasm32")
))]

#[allow(dead_code)]
#[path = "support/cold.rs"]
mod cold;

use pigiron::{
    heap::Value,
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    sqlite::SqliteStore,
    store::{NextHead, Publication, StoreGroup},
    vm::{create_proxy_compartment, evaluate, DeliveryProgress, Endowment, Evaluation},
};
use std::process::Command;

const BUDGET: u64 = 100_000;
const SETUP: &str = r#"
    const target = {n: 41};
    const handler = {get(t,k,r){return t[k] + (r === alias ? 1 : 0);}};
    const record = Proxy.revocable(target, handler);
    const alias = record.proxy;
    const revoke = record.revoke;
    const peer = new Compartment().globalThis;
    const R = peer.Reflect;
    const O = peer.Object;
    const extracted = [peer.Proxy, peer.Proxy.revocable, R.apply, R.construct,
        R.defineProperty, R.deleteProperty, R.get, R.getOwnPropertyDescriptor,
        R.getPrototypeOf, R.has, R.isExtensible, R.ownKeys, R.preventExtensions,
        R.set, R.setPrototypeOf, O.assign, O.isSealed, O.seal];
    alias.n === 42;
"#;
const LIVE: &str = "record.proxy === alias && record.revoke === revoke && alias.n === 42;";
const USE_EXTRACTED: &str = r#"
    (() => {
        const [P,revocable,apply,construct,define,del,get,describe,proto,has,
            extensible,keys,prevent,set,setProto,assign,isSealed,seal] = extracted;
        const locked=[Proxy,Proxy.revocable,Reflect.apply,Reflect.construct,
            Reflect.defineProperty,Reflect.deleteProperty,Reflect.get,
            Reflect.getOwnPropertyDescriptor,Reflect.getPrototypeOf,Reflect.has,
            Reflect.isExtensible,Reflect.ownKeys,Reflect.preventExtensions,Reflect.set,
            Reflect.setPrototypeOf,Object.assign,Object.isSealed,Object.seal];
        for(let i=0;i<locked.length;i++) if(extracted[i]!==locked[i]) return false;
        const t={};
        const p=construct(P,[t,{}]);
        const base={marker:17};
        if(!setProto(p,base) || proto(p)!==base || !extensible(p)) return false;
        if(!define(p,'x',{value:1,writable:true,configurable:true,enumerable:true})) return false;
        if(!set(p,'x',23) || get(p,'x')!==23 || describe(p,'x').value!==23) return false;
        if(!has(p,'marker') || keys(p)[0]!=='x' || !del(p,'x') || has(p,'x')) return false;
        const copied=assign(t,{n:9});
        if(copied!==t || seal(p)!==p || !isSealed(p) || !prevent(p) || extensible(p)) return false;
        const pair=revocable(x=>x+2,{});
        if(apply(pair.proxy,null,[3])!==5) return false;
        pair.revoke();
        try { apply(pair.proxy,null,[3]); } catch(e) {return e instanceof TypeError;}
        return false;
    })();
"#;
const REVOKE: &str = "revoke(); out(new Uint8Array([17])); true;";
const DEAD: &str = r#"
    let caught = false;
    try { alias.n; } catch (e) { caught = e instanceof TypeError; }
    caught && record.proxy === alias && revoke() === undefined;
"#;

fn completed(group: &mut impl StoreGroup, source: &str) -> u64 {
    let result = evaluate(group, 1, source, BUDGET).unwrap();
    match result {
        (DeliveryProgress::Quiescent { fuel }, Some(Evaluation::Completed(Value::Bool(true)))) => {
            fuel.consumed
        }
        other => panic!("unexpected delivery result for {source}: {other:?}"),
    }
}

fn publish(group: impl StoreGroup, revision: &str) {
    assert!(matches!(
        group.commit(
            NextHead {
                revision: revision.into(),
                format_version: "62".into(),
                consumer: vec![],
            },
            &[]
        ),
        Publication::Committed(_)
    ));
}

#[test]
fn revoked_state_and_aborted_syscalls_across_fresh_processes() {
    let fixture = cold::Fixture::new();
    let db = fixture.path();
    {
        let store = SqliteStore::open(&db).unwrap();
        let mut group = store.begin(None).unwrap();
        create_proxy_compartment(
            &mut group,
            1,
            &[Endowment {
                name: "out".into(),
                tag: 23,
            }],
        )
        .unwrap();
        let profile = ScriptProfile::Proxy62;
        for source in [SETUP, LIVE, USE_EXTRACTED, REVOKE, DEAD] {
            let artifact = compile_artifact_for_profile(source, profile).unwrap();
            install_for_profile(&mut group, 1, &artifact, profile).unwrap();
        }
        completed(&mut group, SETUP);
        publish(group, "live");
    }
    let warm_fuel = {
        let store = SqliteStore::open(&db).unwrap();
        let mut group = store.begin(Some("live")).unwrap();
        completed(&mut group, USE_EXTRACTED)
    };
    for phase in ["live", "rolled-back", "revoked"] {
        let output = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "proxy_checkpoint_child",
                "--ignored",
                "--nocapture",
            ])
            .env("PIGIRON_PROXY_TEST_DB", &db)
            .env("PIGIRON_PROXY_TEST_HEAD", phase)
            .env("PIGIRON_PROXY_SURFACE_FUEL", warm_fuel.to_string())
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{phase}\n{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
    }
}

#[test]
#[ignore = "subprocess entry for revoked_state_and_aborted_syscalls_across_fresh_processes"]
fn proxy_checkpoint_child() {
    let db = std::env::var_os("PIGIRON_PROXY_TEST_DB").unwrap();
    let revision = std::env::var("PIGIRON_PROXY_TEST_HEAD").unwrap();
    let store = SqliteStore::open(std::path::Path::new(&db)).unwrap();
    let head = store.snapshot().unwrap().unwrap();
    assert_eq!(head.revision, revision);
    match revision.as_str() {
        "live" => {
            {
                let mut group = store.begin(Some(&revision)).unwrap();
                let expected: u64 = std::env::var("PIGIRON_PROXY_SURFACE_FUEL")
                    .unwrap()
                    .parse()
                    .unwrap();
                assert_eq!(completed(&mut group, USE_EXTRACTED), expected);
            }
            let needed = {
                let mut group = store.begin(Some(&revision)).unwrap();
                completed(&mut group, REVOKE)
            };
            let mut group = store.begin(Some(&revision)).unwrap();
            let attempt = evaluate(&mut group, 1, REVOKE, needed - 1).unwrap();
            assert!(
                matches!(attempt, (DeliveryProgress::FuelExhausted { .. }, None)),
                "{attempt:?}"
            );
            publish(group, "rolled-back");
        }
        "rolled-back" => {
            assert!(store.batch(&head, "rolled-back").unwrap().is_none());
            let mut group = store.begin(Some(&revision)).unwrap();
            completed(&mut group, LIVE);
            completed(&mut group, REVOKE);
            publish(group, "revoked");
        }
        "revoked" => {
            let batch = store.batch(&head, "revoked").unwrap().unwrap();
            assert_eq!(batch.len(), 1);
            assert_eq!(batch[0].tag, 23);
            assert_eq!(batch[0].payload, [17]);
            let mut group = store.begin(Some(&revision)).unwrap();
            completed(&mut group, DEAD);
        }
        _ => panic!("unexpected phase"),
    }
}
