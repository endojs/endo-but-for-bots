//! Cold derived receiver bindings and parked class formation under native SQLite.
#![forbid(unsafe_code)]
#![cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]

use std::{env, path::Path, process::Command};

use pigiron::{
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    sqlite::SqliteStore,
    store::{NextHead, Publication, StoreErrorKind, StoreGroup, DERIVED_CLASSES_FORMAT},
    vm::{create_derived_classes_compartment, run_delivery, DeliveryProgress, Endowment},
};

#[allow(dead_code)]
#[path = "support/cold.rs"]
mod cold;

const PROFILE: ScriptProfile = ScriptProfile::DerivedClasses;
const ALLOWANCE: u64 = 20_000_000;
const SEED: &str = "
    let saved, finish, value;
    const roots = [];
    const gate = new Promise(r => { finish = r; });
    class Base { constructor(x) { this.x = x; } }
    class Other { constructor() { this.x = 0; } }
    class Child extends Base {
        constructor(park) {
            const read = () => this;
            if (park) {
                saved = read;
                (async () => { value = super(await gate); out(new Uint8Array([value.x])); })();
                return {};
            }
            super(0); roots.push(read);
        }
    }
    for (let i = 0; i < count; ++i) new Child(false);
    new Child(true);
    Object.setPrototypeOf(Child, Other);
    function* build() {
        class Parked extends (yield 12, Base) { [yield 13]() { return this.x; } }
        return Parked;
    }
    const gen = build();
    if (gen.next().value !== 12) throw 1;
";
const RESUME: &str = "
    if (gen.next().value !== 13) throw 2;
    finish(41);
";
const VERIFY: &str = "
    const cls = gen.next('method').value;
    const outOfTree = new cls(19);
    out(new Uint8Array([value === saved(), saved().x, outOfTree.method()]));
";

fn publish(group: impl StoreGroup, revision: &str) {
    let result = group.commit(
        NextHead {
            revision: revision.into(),
            format_version: DERIVED_CLASSES_FORMAT.into(),
            consumer: vec![],
        },
        &[],
    );
    assert!(matches!(result, Publication::Committed(_)), "{result:?}");
}

fn seed(path: &Path, count: usize) {
    let store = SqliteStore::open(path).unwrap();
    let mut group = store.begin(None).unwrap();
    create_derived_classes_compartment(
        &mut group,
        1,
        &[Endowment {
            name: "out".into(),
            tag: 34,
        }],
    )
    .unwrap();
    let count = format!("const count = {count};");
    for source in [&count, SEED, RESUME, VERIFY] {
        let code = compile_artifact_for_profile(source, PROFILE).unwrap();
        install_for_profile(&mut group, 1, &code, PROFILE).unwrap();
    }
    for source in [&count, SEED] {
        assert!(matches!(
            run_delivery(&mut group, 1, source, ALLOWANCE).unwrap(),
            DeliveryProgress::Quiescent { .. }
        ));
    }
    publish(group, "parked");
}

#[test]
#[ignore = "fresh native SQLite process entry"]
fn sqlite_child() {
    let path = env::var_os("PIGIRON_DERIVED_DB").unwrap();
    let action = env::var("PIGIRON_DERIVED_ACTION").unwrap();
    let budget = env::var("PIGIRON_DERIVED_BUDGET").unwrap().parse().unwrap();
    let store = SqliteStore::open(path).unwrap();
    let (from, to, source) = if action == "verify" {
        ("settled", "verified", VERIFY)
    } else {
        ("parked", "settled", RESUME)
    };
    let mut group = cold::Observed::new(store.begin(Some(from)).unwrap());
    let result = run_delivery(&mut group, 1, source, budget);
    if action == "fault" {
        let error = match result {
            Err(error) => error,
            Ok(DeliveryProgress::Quiescent { .. }) => {
                let publication = group.commit(
                    NextHead {
                        revision: to.into(),
                        format_version: DERIVED_CLASSES_FORMAT.into(),
                        consumer: vec![],
                    },
                    &[],
                );
                let Publication::Failed(error) = publication else {
                    panic!("injected storage fault returned {publication:?}");
                };
                error
            }
            other => panic!("unexpected delivery under injected fault {other:?}"),
        };
        assert!(
            error.diagnostic.contains("injected derived binding write"),
            "{error}"
        );
        return;
    }
    if action == "corrupt" {
        assert_eq!(result.unwrap_err().kind, StoreErrorKind::Corrupt);
        return;
    }
    if action == "short" {
        assert!(matches!(
            result.unwrap(),
            DeliveryProgress::FuelExhausted { .. }
        ));
        group.discard().unwrap();
        assert_eq!(store.snapshot().unwrap().unwrap().revision, from);
        return;
    }
    let DeliveryProgress::Quiescent { fuel } = result.unwrap() else {
        panic!("delivery exhausted")
    };
    let selected = group
        .trace
        .reads
        .iter()
        .filter(|(key, size)| size.is_some() && key.key.starts_with(b"script-derived-"))
        .count();
    assert!(selected > 0);
    let expected: &[u8] = if action == "verify" {
        &[1, 41, 19]
    } else {
        &[41]
    };
    assert_eq!(group.trace.outputs, expected);
    publish(group, to);
    let head = store.snapshot().unwrap().unwrap();
    let batch = store.batch(&head, to).unwrap().unwrap();
    assert_eq!(batch.len(), 1);
    assert_eq!(batch[0].payload, expected);
    let work = store.work();
    assert_eq!(work.fullscan_steps, 0);
    println!(
        "work {} {selected} {} {}",
        fuel.consumed, work.read_records, work.read_bytes
    );
}

fn child(path: &Path, action: &str, budget: u64) -> Vec<u64> {
    let out = Command::new(env::current_exe().unwrap())
        .args(["--exact", "sqlite_child", "--ignored", "--nocapture"])
        .env("PIGIRON_DERIVED_DB", path)
        .env("PIGIRON_DERIVED_ACTION", action)
        .env("PIGIRON_DERIVED_BUDGET", budget.to_string())
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{action}: {} {}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout)
        .unwrap()
        .lines()
        .find_map(|line| line.strip_prefix("work "))
        .map(|s| s.split_whitespace().map(|n| n.parse().unwrap()).collect())
        .unwrap_or_default()
}

#[test]
fn cold_derived_wake_visits_only_selected_bindings_at_both_scales() {
    let mut control = None;
    for count in [1, 256] {
        let fixture = cold::Fixture::new();
        let path = fixture.path();
        seed(&path, count);
        let store = SqliteStore::open(&path).unwrap();
        let before = store.snapshot().unwrap().unwrap();
        let budget = control
            .as_ref()
            .map_or(ALLOWANCE, |(run, _): &(Vec<u64>, Vec<u64>)| run[0]);
        if control.is_some() {
            child(&path, "short", budget - 1);
            assert_eq!(store.snapshot().unwrap().unwrap(), before);
            assert!(store.batch(&before, "settled").unwrap().is_none());
        }
        let resumed = child(&path, "resume", budget);
        let verified = child(&path, "verify", ALLOWANCE);
        println!("{count} unrelated activations: resume {resumed:?}, verify {verified:?}");
        if let Some(expected) = &control {
            assert_eq!(&(resumed, verified), expected);
        } else {
            control = Some((resumed, verified));
        }
    }
}

#[test]
fn missing_parked_heritage_owner_aborts_cold_delivery() {
    let fixture = cold::Fixture::new();
    let path = fixture.path();
    seed(&path, 1);
    let conn = rusqlite::Connection::open(&path).unwrap();
    let owner = b"script-derived-heritage-owner/";
    let changes = conn
        .execute(
            "DELETE FROM pigiron_record WHERE space=3 AND substr(key,1,?1)=?2",
            rusqlite::params![owner.len(), owner.as_slice()],
        )
        .unwrap();
    assert_eq!(changes, 1);
    drop(conn);
    child(&path, "corrupt", ALLOWANCE);
    let store = SqliteStore::open(&path).unwrap();
    let head = store.snapshot().unwrap().unwrap();
    assert_eq!(head.revision, "parked");
    assert!(store.batch(&head, "settled").unwrap().is_none());
}

#[test]
fn failed_binding_write_can_replay_from_the_same_parked_frame() {
    let fixture = cold::Fixture::new();
    let path = fixture.path();
    seed(&path, 1);
    let db = rusqlite::Connection::open(&path).unwrap();
    db.execute_batch(
        "CREATE TRIGGER fail_binding BEFORE INSERT ON pigiron_record
         WHEN NEW.space = 3 AND substr(NEW.key, 1, length('script-derived-binding/'))
              = CAST('script-derived-binding/' AS BLOB)
         BEGIN SELECT RAISE(ABORT, 'injected derived binding write'); END;",
    )
    .unwrap();
    let store = SqliteStore::open(&path).unwrap();
    let head = store.snapshot().unwrap().unwrap();
    child(&path, "fault", ALLOWANCE);
    assert_eq!(store.snapshot().unwrap().unwrap(), head);
    assert!(store.batch(&head, "settled").unwrap().is_none());
    db.execute_batch("DROP TRIGGER fail_binding").unwrap();
    child(&path, "resume", ALLOWANCE);
    child(&path, "verify", ALLOWANCE);
}
