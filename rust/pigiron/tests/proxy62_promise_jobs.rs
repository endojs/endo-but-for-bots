//! Durable pending reactions and enqueue-time realm selection for Proxy jobs.
#![forbid(unsafe_code)]
#![cfg(all(
    feature = "conformance-cli",
    feature = "native-sqlite",
    not(target_arch = "wasm32")
))]

#[allow(dead_code)]
#[path = "support/cold.rs"]
mod cold;

use std::process::Command;

use pigiron::{
    heap::Value,
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    sqlite::SqliteStore,
    store::{NextHead, Publication, StoreGroup},
    vm::{create_proxy_compartment, evaluate, DeliveryProgress, Evaluation},
};

const SETUP: &str = r#"
    let trace = '';
    let resolvePending;
    const pending = new Promise(resolve => { resolvePending = resolve; });
    const retained = Proxy.revocable(value => { trace += value; }, {});
    pending.then(retained.proxy.bind(null)).catch(error => {
        trace += error instanceof TypeError ? 'p' : '?';
    });
    retained.revoke();
    trace === '';
"#;

const ENQUEUE: &str = r#"
    resolvePending('unexpected');

    const queued = Proxy.revocable(() => { trace += '?'; }, {});
    Promise.resolve(1).then(new Proxy(queued.proxy, {})).catch(error => {
        trace += error instanceof TypeError ? 'q' : '?';
    });
    queued.revoke();
    Promise.reject(2).then(undefined, queued.proxy).catch(error => {
        trace += error instanceof TypeError ? 'r' : '?';
    });

    const before = Proxy.revocable(() => { trace += '?'; }, {});
    Promise.resolve({get then() {
        before.revoke();
        return before.proxy;
    }}).catch(error => { trace += error instanceof TypeError ? 'b' : '?'; });
    const after = Proxy.revocable(() => { trace += '?'; }, {});
    Promise.resolve({then: after.proxy}).catch(error => {
        trace += error instanceof TypeError ? 'a' : '?';
    });
    after.revoke();

    const live = new Proxy(function(resolve) { resolve(this.value); }, {});
    Promise.resolve({then: live, value: 'l'}).then(value => { trace += value; });
    const receiver = Proxy.revocable({}, {});
    Promise.resolve().then(receiver.revoke).then(() => {
        try { receiver.proxy.value; } catch (error) {
            trace += error instanceof TypeError ? 'v' : '?';
        }
    });
    trace === '';
"#;

const CHECK: &str = "trace === 'pqrbalv';";

fn completed(group: &mut impl StoreGroup, source: &str) {
    let result = evaluate(group, 1, source, 100_000).unwrap();
    assert!(
        matches!(
            result,
            (
                DeliveryProgress::Quiescent { .. },
                Some(Evaluation::Completed(Value::Bool(true)))
            )
        ),
        "{source}\n{result:?}"
    );
}

#[test]
fn revoked_reaction_and_thenable_jobs_reject_across_reopen() {
    let fixture = cold::Fixture::new();
    let db = fixture.path();
    {
        let store = SqliteStore::open(&db).unwrap();
        let mut group = store.begin(None).unwrap();
        create_proxy_compartment(&mut group, 1, &[]).unwrap();
        let profile = ScriptProfile::Proxy62;
        for source in [SETUP, ENQUEUE, CHECK] {
            let artifact = compile_artifact_for_profile(source, profile).unwrap();
            install_for_profile(&mut group, 1, &artifact, profile).unwrap();
        }
        completed(&mut group, SETUP);
        assert!(matches!(
            group.commit(
                NextHead {
                    revision: "pending".into(),
                    format_version: "62".into(),
                    consumer: vec![],
                },
                &[]
            ),
            Publication::Committed(_)
        ));
    }
    let output = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "proxy_promise_jobs_child",
            "--ignored",
            "--nocapture",
        ])
        .env("PIGIRON_PROXY_PROMISE_DB", &db)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
#[ignore = "subprocess entry for revoked_reaction_and_thenable_jobs_reject_across_reopen"]
fn proxy_promise_jobs_child() {
    let db = std::env::var_os("PIGIRON_PROXY_PROMISE_DB").unwrap();
    let store = SqliteStore::open(std::path::Path::new(&db)).unwrap();
    let mut group = store.begin(Some("pending")).unwrap();
    completed(&mut group, ENQUEUE);
    completed(&mut group, CHECK);
}

#[test]
fn binding_a_proxy_observes_target_length_before_getting_it() {
    use pigiron::store::{MemoryStore, Store};

    let source = r#"
        const target = function add(x, y) { return this.base + x + y; };
        let trace = '';
        const handler = {
            getPrototypeOf(t) {
                if (this !== handler || t !== target) throw 1;
                trace += 'p';
                return Reflect.getPrototypeOf(t);
            },
            getOwnPropertyDescriptor(t, key) {
                if (this !== handler || t !== target || key !== 'length') throw 2;
                trace += 'd';
                return Reflect.getOwnPropertyDescriptor(t, key);
            },
            get(t, key, receiver) {
                if (this !== handler || t !== target || receiver !== proxy) throw 3;
                trace += key === 'length' ? 'l' : 'n';
                return Reflect.get(t, key, receiver);
            }
        };
        const proxy = new Proxy(target, handler);
        const bound = Object.getPrototypeOf(target).bind.call(proxy, {base: 5}, 2);
        trace === 'pdln' && bound.length === 1 && bound.name === 'bound add'
            && bound(3) === 10;
    "#;
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_proxy_compartment(&mut group, 1, &[]).unwrap();
    let profile = ScriptProfile::Proxy62;
    let artifact = compile_artifact_for_profile(source, profile).unwrap();
    install_for_profile(&mut group, 1, &artifact, profile).unwrap();
    completed(&mut group, source);
}
