//! Cold native persistence and rollback of lexical new.target.

#![cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]

use std::{env, path::Path, process::Command};

use pigiron::{
    heap::{encode_value, Heap, ObjectId, Value},
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    sqlite::SqliteStore,
    store::{
        NextHead, PointKey, Publication, Space, StoreErrorKind, StoreGroup, NEW_TARGET_FORMAT,
    },
    vm::{
        compartment_global, create_new_target_compartment, run_delivery, DeliveryProgress,
        Endowment,
    },
};

#[allow(dead_code)]
#[path = "support/cold.rs"]
mod cold;

const PROFILE: ScriptProfile = ScriptProfile::NewTarget;
const LIMIT: u64 = 1_000_000;
const PREFIX: &[u8] = b"script-arrow-new-target/";
const ASYNC_FRAME: &[u8] = b"script-async-frame/";

const SEED: &str = "
    function F() { return () => () => new.target; }
    function A(gate) { return async () => { await gate; return () => new.target; }; }
    function emit(value) { out(new Uint8Array([value])); }
    function* generator() { yield 1; return new.target; }
    var ctor = new F, empty = F(), plain = () => 0, gen = generator();
    var settle, settleOwn, child, asyncArrow;
    var gate = new Promise(resolve => { settle = resolve; });
    var ownGate = new Promise(resolve => { settleOwn = resolve; });
    async function ordinaryAsync() {
        await ownGate; emit(new.target === undefined ? 11 : 91);
    }
    gen.next();
";

const SUSPEND: &str = "
    child = ctor();
    emit(ctor()() === F && child() === F && empty()() === undefined && plain() === 0 ? 1 : 90);
    asyncArrow = new A(gate);
    asyncArrow().then(read => emit(read() === A ? 10 : 99));
    ordinaryAsync();
";

const RESUME: &str = "
    settle(undefined);
    settleOwn(undefined);
    emit(gen.next().value === undefined ? 12 : 92);
";

fn publish(group: impl StoreGroup, revision: &str) {
    let outcome = group.commit(
        NextHead {
            revision: revision.into(),
            format_version: NEW_TARGET_FORMAT.into(),
            consumer: Vec::new(),
        },
        &[],
    );
    assert!(matches!(outcome, Publication::Committed(_)), "{outcome:?}");
}

fn seed(store: &SqliteStore) {
    let mut group = store.begin(None).unwrap();
    create_new_target_compartment(
        &mut group,
        1,
        &[Endowment {
            name: "out".into(),
            tag: 33,
        }],
    )
    .unwrap();
    for source in [SEED, SUSPEND, RESUME] {
        let artifact = compile_artifact_for_profile(source, PROFILE).unwrap();
        install_for_profile(&mut group, 1, &artifact, PROFILE).unwrap();
    }
    assert!(matches!(
        run_delivery(&mut group, 1, SEED, LIMIT).unwrap(),
        DeliveryProgress::Quiescent { .. }
    ));
    publish(group, "seed");
}

fn run(store: &SqliteStore, from: &str, source: &str, budget: u64) -> u64 {
    let mut group = store.begin(Some(from)).unwrap();
    let DeliveryProgress::Quiescent { fuel } = run_delivery(&mut group, 1, source, budget).unwrap()
    else {
        panic!("could not complete delivery from {from}");
    };
    let revision = if from == "seed" { "suspend" } else { "resume" };
    publish(group, revision);
    let head = store.snapshot().unwrap().unwrap();
    let outputs: Vec<_> = store
        .batch(&head, revision)
        .unwrap()
        .unwrap()
        .into_iter()
        .map(|output| output.payload[0])
        .collect();
    assert_eq!(
        outputs,
        if from == "seed" {
            vec![1]
        } else {
            vec![12, 11, 10]
        }
    );
    assert_eq!(fuel.schedule, PROFILE.schedule());
    fuel.consumed
}

fn captures_in(store: &SqliteStore, revision: &str, name: &str) -> (PointKey, Option<Vec<u8>>) {
    let mut group = store.begin(Some(revision)).unwrap();
    let global = compartment_global(&mut group, 1).unwrap().unwrap();
    let mut heap = Heap::new(&mut group);
    let Value::Object(owner) = heap
        .get_property(global, &name.encode_utf16().collect::<Vec<_>>())
        .unwrap()
    else {
        panic!("no closure {name}");
    };
    let key = PointKey {
        space: Space::Execution,
        key: [PREFIX, &owner.to_bytes()].concat(),
    };
    let record = group.read_bounded(&key, 130).unwrap();
    (key, record)
}

fn referenced_constructor(store: &SqliteStore, revision: &str, name: &str) -> Vec<u8> {
    let mut group = store.begin(Some(revision)).unwrap();
    let global = compartment_global(&mut group, 1).unwrap().unwrap();
    let value = Heap::new(&mut group)
        .get_property(global, &name.encode_utf16().collect::<Vec<_>>())
        .unwrap();
    assert!(matches!(value, Value::Object(_)));
    encode_value(&value)
}

type Point = (u8, Vec<u8>, Vec<u8>);

fn points(path: &Path) -> Vec<Point> {
    let db = rusqlite::Connection::open(path).unwrap();
    let mut query = db
        .prepare(
            "SELECT space, key, value FROM pigiron_record
         UNION ALL SELECT 1, key, value FROM pigiron_collection
         UNION ALL SELECT 5, key, value FROM pigiron_set_mask_pack ORDER BY 1, 2",
        )
        .unwrap();
    query
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

#[test]
#[ignore = "entry point for a fresh SQLite process"]
fn sqlite_child() {
    let path = env::var_os("PIGIRON_NEW_TARGET_DB").unwrap();
    let previous = env::var("PIGIRON_NEW_TARGET_PREVIOUS").unwrap();
    let action = env::var("PIGIRON_NEW_TARGET_ACTION").unwrap();
    let budget: u64 = env::var("PIGIRON_NEW_TARGET_FUEL")
        .unwrap()
        .parse()
        .unwrap();
    let store = SqliteStore::open(path).unwrap();
    let source = if previous == "seed" { SUSPEND } else { RESUME };
    match action.as_str() {
        "commit" => assert_eq!(run(&store, &previous, source, budget), budget),
        "short" => {
            let mut group = store.begin(Some(&previous)).unwrap();
            assert!(matches!(
                run_delivery(&mut group, 1, source, budget - 1).unwrap(),
                DeliveryProgress::FuelExhausted { .. }
            ));
            group.discard().unwrap();
        }
        "corrupt" => {
            let mut group = store.begin(Some(&previous)).unwrap();
            assert_eq!(
                run_delivery(&mut group, 1, source, budget)
                    .unwrap_err()
                    .kind,
                StoreErrorKind::Corrupt
            );
        }
        "fault" => {
            let mut group = store.begin(Some(&previous)).unwrap();
            let result = run_delivery(&mut group, 1, source, budget);
            let error = match result {
                Err(error) => error,
                Ok(DeliveryProgress::Quiescent { .. }) => match group.commit(
                    NextHead {
                        revision: "unexpected".into(),
                        format_version: NEW_TARGET_FORMAT.into(),
                        consumer: Vec::new(),
                    },
                    &[],
                ) {
                    Publication::Failed(error) => error,
                    other => panic!("unexpected publication {other:?}"),
                },
                other => panic!("unexpected delivery {other:?}"),
            };
            assert!(
                error.diagnostic.contains("injected capture-point fault"),
                "{error}"
            );
        }
        _ => panic!("unexpected child action {action}"),
    }
}

fn child(path: &Path, previous: &str, action: &str, budget: u64) {
    let output = Command::new(env::current_exe().unwrap())
        .args(["--exact", "sqlite_child", "--ignored", "--nocapture"])
        .env("PIGIRON_NEW_TARGET_DB", path)
        .env("PIGIRON_NEW_TARGET_PREVIOUS", previous)
        .env("PIGIRON_NEW_TARGET_ACTION", action)
        .env("PIGIRON_NEW_TARGET_FUEL", budget.to_string())
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{previous}/{action}:\n{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn cold_calls_and_suspension_restore_match_warm_publication() {
    let warm = cold::Fixture::new();
    let warm_path = warm.path();
    let warm = SqliteStore::open(&warm_path).unwrap();
    seed(&warm);
    let suspend_fuel = run(&warm, "seed", SUSPEND, LIMIT);
    assert_eq!(
        points(&warm_path)
            .iter()
            .filter(|(_, key, _)| key.starts_with(ASYNC_FRAME))
            .count(),
        2
    );
    let resume_fuel = run(&warm, "suspend", RESUME, LIMIT);

    let fixture = cold::Fixture::new();
    let path = fixture.path();
    {
        let store = SqliteStore::open(&path).unwrap();
        seed(&store);
        let ctor = referenced_constructor(&store, "seed", "F");
        assert_eq!(captures_in(&store, "seed", "ctor").1, Some(ctor));
        assert_eq!(captures_in(&store, "seed", "empty").1, Some(vec![0]));
        assert_eq!(captures_in(&store, "seed", "plain").1, None);
    }
    for (revision, fuel) in [("seed", suspend_fuel), ("suspend", resume_fuel)] {
        let before = points(&path);
        child(&path, revision, "short", fuel);
        assert_eq!(points(&path), before);
        child(&path, revision, "commit", fuel);
    }
    let after = points(&path);
    assert!(after
        .iter()
        .all(|(_, key, _)| !key.starts_with(ASYNC_FRAME)));
    assert_eq!(after, points(&warm_path));
}

#[test]
fn corrupted_companions_and_faults_leave_the_checkpoint_unchanged() {
    use rusqlite::{params, Connection};

    for replacement in [
        None,
        Some(vec![0, 0]),
        Some(vec![6; 131]),
        Some(vec![1]),
        Some(encode_value(&Value::Object(ObjectId::from_bytes(
            u64::MAX.to_be_bytes(),
        )))),
    ] {
        let fixture = cold::Fixture::new();
        let path = fixture.path();
        let key = {
            let store = SqliteStore::open(&path).unwrap();
            seed(&store);
            run(&store, "seed", SUSPEND, LIMIT);
            captures_in(&store, "suspend", "asyncArrow").0
        };
        let db = Connection::open(&path).unwrap();
        if let Some(record) = replacement {
            db.execute(
                "UPDATE pigiron_record SET value = ?1 WHERE space = 3 AND key = ?2",
                params![record, key.key],
            )
            .unwrap();
        } else {
            db.execute(
                "DELETE FROM pigiron_record WHERE space = 3 AND key = ?1",
                params![key.key],
            )
            .unwrap();
        }
        let before = points(&path);
        child(&path, "suspend", "corrupt", LIMIT);
        assert_eq!(points(&path), before);
    }

    let fixture = cold::Fixture::new();
    let path = fixture.path();
    let key = {
        let store = SqliteStore::open(&path).unwrap();
        seed(&store);
        captures_in(&store, "seed", "plain").0
    };
    let db = Connection::open(&path).unwrap();
    db.execute(
        "INSERT INTO pigiron_record VALUES (3, ?1, ?2)",
        params![key.key, [0u8]],
    )
    .unwrap();
    let before = points(&path);
    child(&path, "seed", "corrupt", LIMIT);
    assert_eq!(points(&path), before);
    db.execute(
        "DELETE FROM pigiron_record WHERE space = 3 AND key = ?1",
        params![key.key],
    )
    .unwrap();

    db.execute_batch(
        "CREATE TRIGGER fail_capture BEFORE INSERT ON pigiron_record
         WHEN NEW.space = 3 AND substr(NEW.key, 1, 24) = CAST('script-arrow-new-target/' AS BLOB)
         BEGIN SELECT RAISE(ABORT, 'injected capture-point fault'); END;",
    )
    .unwrap();
    let before = points(&path);
    child(&path, "seed", "fault", LIMIT);
    assert_eq!(points(&path), before);
}
