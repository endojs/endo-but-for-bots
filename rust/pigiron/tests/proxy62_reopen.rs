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
    alias.n === 42;
"#;
const LIVE: &str = "record.proxy === alias && record.revoke === revoke && alias.n === 42;";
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
        for source in [SETUP, LIVE, REVOKE, DEAD] {
            let artifact = compile_artifact_for_profile(source, profile).unwrap();
            install_for_profile(&mut group, 1, &artifact, profile).unwrap();
        }
        completed(&mut group, SETUP);
        publish(group, "live");
    }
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
