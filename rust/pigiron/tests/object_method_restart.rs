//! Verified expression operands survive cold native resume and logical transfer.
#![forbid(unsafe_code)]
#![cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]

use std::{
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicUsize, Ordering},
};

use pigiron::{
    heap::{encode_value, DynamicSymbolId, Value},
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    sqlite::SqliteStore,
    store::{MemoryStore, NextHead, Publication, Store, StoreErrorKind, StoreGroup},
    vm::{
        create_exponentiation_compartment, create_object_methods_compartment, run_delivery,
        DeliveryProgress, Endowment,
    },
};
use rusqlite::{params, Connection, OpenFlags};

const BUDGET: u64 = 10_000;
const PROFILE: ScriptProfile = ScriptProfile::ObjectMethods;
const RELEASE: &str = "Object.setPrototypeOf(home, next); out(5); release(8);";
const REJECT: &str = "Object.setPrototypeOf(home, next); out(5); reject(23);";

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        static SERIAL: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "pigiron-method-restart-{}-{}",
            std::process::id(),
            SERIAL.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }

    fn path(&self) -> PathBuf {
        self.0.join("method.sqlite")
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

fn seed(store: &impl Store, body: &str) {
    seed_for_profile(store, body, PROFILE);
}

fn seed_for_profile(store: &impl Store, body: &str, profile: ScriptProfile) {
    let setup = format!(
        "
        function out(value) {{ emit(new Uint8Array([value])); }}
        let release, reject;
        const pending = new Promise(function (r, j) {{ release = r; reject = j; }});
        const initial = {{
          get n() {{ out(3); return 2; }},
          set n(value) {{ out(value); }}
        }};
        const next = {{ n: 9 }};
        const key = {{ toString() {{ out(4); return 'n'; }} }};
        const home = {{ __proto__: initial, async task() {{
          try {{ {body} }} catch (error) {{ out(error); }}
        }} }};
        home.task();
        "
    );
    let mut group = store.begin(None).unwrap();
    let provision = match profile {
        ScriptProfile::ObjectMethods => create_object_methods_compartment,
        ScriptProfile::Exponentiation => create_exponentiation_compartment,
        _ => unreachable!(),
    };
    provision(
        &mut group,
        1,
        &[Endowment {
            name: "emit".into(),
            tag: 16,
        }],
    )
    .unwrap();
    for source in [&setup, RELEASE, REJECT] {
        let artifact = compile_artifact_for_profile(source, profile)
            .unwrap_or_else(|error| panic!("{body}: {error:?}"));
        install_for_profile(&mut group, 1, &artifact, profile).unwrap();
    }
    assert!(matches!(
        run_delivery(&mut group, 1, &setup, BUDGET).unwrap(),
        DeliveryProgress::Quiescent { .. }
    ));
    commit_for_profile(group, "pending", profile);
}

fn commit(group: impl StoreGroup, revision: &str) {
    commit_for_profile(group, revision, PROFILE);
}

fn commit_for_profile(group: impl StoreGroup, revision: &str, profile: ScriptProfile) {
    assert!(matches!(
        group.commit(
            NextHead {
                revision: revision.into(),
                format_version: (profile as u8).to_string(),
                consumer: vec![],
            },
            &[]
        ),
        Publication::Committed(_)
    ));
}

fn outputs(store: &impl Store, revision: &str) -> Vec<u8> {
    let head = store.snapshot().unwrap().unwrap();
    store
        .batch(&head, revision)
        .unwrap()
        .unwrap_or_default()
        .iter()
        .map(|record| {
            assert_eq!(record.tag, 16);
            let [byte] = record.payload.as_slice() else {
                panic!("expected one output byte")
            };
            *byte
        })
        .collect()
}

fn point(path: &Path, prefix: &[u8]) -> Vec<Vec<u8>> {
    let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    let mut statement = db
        .prepare("SELECT key FROM pigiron_record WHERE substr(key,1,?)=? ORDER BY key")
        .unwrap();
    statement
        .query_map(params![prefix.len(), prefix], |row| row.get(0))
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .unwrap()
}

fn operand_key(frame: &[u8], position: u32) -> Vec<u8> {
    let frame_id = frame.strip_prefix(b"script-async-frame/").unwrap();
    [
        b"script-async-value/".as_slice(),
        frame_id,
        &(2 + position).to_be_bytes(),
    ]
    .concat()
}

#[test]
fn selected_super_base_survives_reopen_and_exact_fuel_retry() {
    for (operator, expected_setup, expected_settle) in [
        ("=", &[][..], &[5, 4, 8, 9][..]),
        ("+=", &[4, 3][..], &[5, 10, 9][..]),
    ] {
        let body = format!("super[key] {operator} await pending; out(super.n);");
        for (settle, expected) in [(RELEASE, expected_settle), (REJECT, &[5, 23])] {
            let warm = MemoryStore::new();
            seed(&warm, &body);
            assert_eq!(outputs(&warm, "pending"), expected_setup);
            let fixture = Fixture::new();
            let path = fixture.path();
            seed(&SqliteStore::open(&path).unwrap(), &body);
            let mut control = warm.begin(Some("pending")).unwrap();
            let DeliveryProgress::Quiescent { fuel } =
                run_delivery(&mut control, 1, settle, BUDGET).unwrap()
            else {
                panic!("control did not quiesce");
            };
            commit(control, "settled");
            assert_eq!(outputs(&warm, "settled"), expected);

            let cold = SqliteStore::open(&path).unwrap();
            let before = cold.snapshot().unwrap().unwrap();
            let mut group = cold.begin(Some("pending")).unwrap();
            assert!(matches!(
                run_delivery(&mut group, 1, settle, fuel.consumed - 1).unwrap(),
                DeliveryProgress::FuelExhausted { .. }
            ));
            assert_eq!(cold.snapshot().unwrap().unwrap(), before);
            assert!(cold.batch(&before, "settled").unwrap().is_none());
            assert!(matches!(
                run_delivery(&mut group, 1, settle, fuel.consumed).unwrap(),
                DeliveryProgress::Quiescent { fuel: exact }
                    if exact.consumed == fuel.consumed && exact.remaining == 0
            ));
            commit(group, "settled");
            assert_eq!(outputs(&cold, "settled"), expected);
        }
    }
}

fn corrupted_roles() -> [(&'static str, u32, Value); 5] {
    [
        ("return {['x']: await pending};", 1, Value::Number(7.0)),
        ("super[key] = await pending;", 0, Value::Bool(true)),
        ("super[key] += await pending;", 0, Value::Null),
        ("super[key] += await pending;", 1, Value::Number(7.0)),
        (
            "for (super[await pending] in {x:0}) {}",
            0,
            Value::Number(7.0),
        ),
    ]
}

#[test]
fn corrupted_expression_roles_stop_sqlite_resume_before_publication() {
    for (body, position, replacement) in corrupted_roles() {
        let fixture = Fixture::new();
        let path = fixture.path();
        seed(&SqliteStore::open(&path).unwrap(), body);
        let frames = point(&path, b"script-async-frame/");
        assert_eq!(frames.len(), 1);
        let key = operand_key(&frames[0], position);
        {
            let db = Connection::open(&path).unwrap();
            assert_eq!(
                db.execute(
                    "UPDATE pigiron_record SET value=? WHERE key=?",
                    params![encode_value(&replacement), key],
                )
                .unwrap(),
                1
            );
        }
        let store = SqliteStore::open(&path).unwrap();
        let before = store.snapshot().unwrap().unwrap();
        let mut group = store.begin(Some("pending")).unwrap();
        let error = run_delivery(&mut group, 1, RELEASE, BUDGET).unwrap_err();
        assert_eq!(error.kind, StoreErrorKind::Corrupt, "{body}");
        assert_eq!(
            error.diagnostic, "invalid continuation expression operand",
            "{body}"
        );
        group.discard().unwrap();
        assert_eq!(store.snapshot().unwrap().unwrap(), before);
        assert!(store.batch(&before, "settled").unwrap().is_none());
    }
}

#[cfg(feature = "browser-cli")]
#[test]
fn logical_transfer_checks_expression_roles_without_literal_or_spread_owners() {
    use pigiron::store::transfer::LogicalCheckpoint;
    use serde_json::json;

    for (body, position, replacement) in corrupted_roles() {
        let store = MemoryStore::new();
        seed(&store, body);
        let mut image = store.export_checkpoint("object-methods").unwrap().to_json();
        assert_eq!(
            LogicalCheckpoint::from_json(&image, "object-methods")
                .unwrap()
                .to_json(),
            image,
            "{body}"
        );
        let points = image["points"].as_array_mut().unwrap();
        let label = |row: &serde_json::Value| -> Vec<u8> {
            serde_json::from_value(row[0][1].clone()).unwrap()
        };
        let frame = points
            .iter()
            .map(label)
            .find(|key| key.starts_with(b"script-async-frame/"))
            .unwrap();
        let key = operand_key(&frame, position);
        let point = points.iter_mut().find(|row| label(row) == key).unwrap();
        point[1] = json!(encode_value(&replacement));
        let error = LogicalCheckpoint::from_json(&image, "object-methods")
            .err()
            .expect("invalid expression role passed import");
        assert_eq!(error.kind, StoreErrorKind::Corrupt, "{body}");
        assert_eq!(
            error.diagnostic, "invalid continuation expression operand",
            "{body}"
        );
    }
}

#[test]
fn a_suspended_super_loop_head_consumes_the_original_yield_and_closes_on_rejection() {
    let for_in = "
        for (super[await pending] in {x: 0}) {
            out(this[8] === 'x' ? 7 : 99);
        }
    ";
    let for_of = "
        let count = 0;
        const iterator = {
            [Symbol.iterator]() { return this; },
            next() {
                out(1);
                count++;
                return count === 1 ? {value: 7, done: false} : {done: true};
            },
            return() { out(6); return {}; }
        };
        for (super[await pending] of iterator) {
            out(this[8] === 7 ? 7 : 99);
        }
    ";
    for (body, initial, accepted, rejected) in [
        (for_in, &[][..], &[5, 7][..], &[5, 23][..]),
        (for_of, &[1][..], &[5, 7, 1][..], &[5, 6, 23][..]),
    ] {
        for (settle, expected) in [(RELEASE, accepted), (REJECT, rejected)] {
            let fixture = Fixture::new();
            let path = fixture.path();
            {
                let cold = SqliteStore::open(&path).unwrap();
                seed(&cold, body);
                assert_eq!(outputs(&cold, "pending"), initial);
            }
            let cold = SqliteStore::open(&path).unwrap();
            let mut group = cold.begin(Some("pending")).unwrap();
            assert!(matches!(
                run_delivery(&mut group, 1, settle, BUDGET).unwrap(),
                DeliveryProgress::Quiescent { .. }
            ));
            commit(group, "settled");
            assert_eq!(outputs(&cold, "settled"), expected);
        }
    }
}

const POWER_PROFILE: ScriptProfile = ScriptProfile::Exponentiation;
const MEMBER_POWER: &str = "
    const first = Symbol('first');
    const second = Symbol('second');
    let coercions = 0;
    const target = { [first]: 2, [second]: 9 };
    const dynamic = {
        toString() { out(++coercions); return coercions === 1 ? first : second; }
    };
    const result = target[dynamic] **= await pending;
    out(result / 2);
    out(target[second]);
";

#[test]
fn ordinary_member_power_preserves_its_symbol_reference_across_reopen() {
    for (settle, expected) in [(RELEASE, &[5, 128, 9][..]), (REJECT, &[5, 23][..])] {
        let warm = MemoryStore::new();
        seed_for_profile(&warm, MEMBER_POWER, POWER_PROFILE);
        let fixture = Fixture::new();
        let path = fixture.path();
        seed_for_profile(
            &SqliteStore::open(&path).unwrap(),
            MEMBER_POWER,
            POWER_PROFILE,
        );
        let cold = SqliteStore::open(&path).unwrap();
        assert_eq!(outputs(&warm, "pending"), [1]);
        assert_eq!(outputs(&cold, "pending"), [1]);

        let mut warm_group = warm.begin(Some("pending")).unwrap();
        let DeliveryProgress::Quiescent { fuel } =
            run_delivery(&mut warm_group, 1, settle, BUDGET).unwrap()
        else {
            panic!("warm delivery did not quiesce");
        };
        commit_for_profile(warm_group, "settled", POWER_PROFILE);
        assert_eq!(outputs(&warm, "settled"), expected);

        let mut cold_group = cold.begin(Some("pending")).unwrap();
        assert!(matches!(
            run_delivery(&mut cold_group, 1, settle, fuel.consumed - 1).unwrap(),
            DeliveryProgress::FuelExhausted { .. }
        ));
        assert!(matches!(
            run_delivery(&mut cold_group, 1, settle, fuel.consumed).unwrap(),
            DeliveryProgress::Quiescent { fuel: exact }
                if exact.consumed == fuel.consumed && exact.remaining == 0
        ));
        commit_for_profile(cold_group, "settled", POWER_PROFILE);
        assert_eq!(outputs(&cold, "settled"), expected);
    }
}

fn corrupted_member_power_roles() -> [(u32, Value); 4] {
    [
        (0, Value::Null),
        (0, Value::Undefined),
        (1, Value::Number(7.0)),
        (1, Value::DynamicSymbol(DynamicSymbolId::new(42).unwrap())),
    ]
}

#[test]
fn corrupt_member_power_roles_stop_native_resume_before_publication() {
    for (position, replacement) in corrupted_member_power_roles() {
        let fixture = Fixture::new();
        let path = fixture.path();
        seed_for_profile(
            &SqliteStore::open(&path).unwrap(),
            MEMBER_POWER,
            POWER_PROFILE,
        );
        let frames = point(&path, b"script-async-frame/");
        assert_eq!(frames.len(), 1);
        let key = operand_key(&frames[0], position);
        {
            let db = Connection::open(&path).unwrap();
            assert_eq!(
                db.execute(
                    "UPDATE pigiron_record SET value=? WHERE key=?",
                    params![encode_value(&replacement), key],
                )
                .unwrap(),
                1
            );
        }
        let store = SqliteStore::open(&path).unwrap();
        let before = store.snapshot().unwrap().unwrap();
        let mut group = store.begin(Some("pending")).unwrap();
        let error = run_delivery(&mut group, 1, RELEASE, BUDGET).unwrap_err();
        assert_eq!(error.kind, StoreErrorKind::Corrupt, "{replacement:?}");
        assert_eq!(
            error.diagnostic,
            if matches!(replacement, Value::DynamicSymbol(_)) {
                "missing Symbol metadata"
            } else {
                "invalid continuation expression operand"
            },
            "{replacement:?}"
        );
        group.discard().unwrap();
        assert_eq!(store.snapshot().unwrap().unwrap(), before);
        assert!(store.batch(&before, "settled").unwrap().is_none());
    }
}

#[cfg(feature = "browser-cli")]
#[test]
fn logical_transfer_checks_member_power_receiver_and_key() {
    use pigiron::store::transfer::LogicalCheckpoint;
    use serde_json::json;

    let store = MemoryStore::new();
    seed_for_profile(&store, MEMBER_POWER, POWER_PROFILE);
    let initial = store.export_checkpoint("member-power").unwrap().to_json();
    assert_eq!(
        LogicalCheckpoint::from_json(&initial, "member-power")
            .unwrap()
            .to_json(),
        initial
    );
    for (position, replacement) in corrupted_member_power_roles() {
        let mut image = initial.clone();
        let points = image["points"].as_array_mut().unwrap();
        let label = |row: &serde_json::Value| -> Vec<u8> {
            serde_json::from_value(row[0][1].clone()).unwrap()
        };
        let frame = points
            .iter()
            .map(label)
            .find(|key| key.starts_with(b"script-async-frame/"))
            .unwrap();
        let key = operand_key(&frame, position);
        let point = points.iter_mut().find(|row| label(row) == key).unwrap();
        point[1] = json!(encode_value(&replacement));
        let error = LogicalCheckpoint::from_json(&image, "member-power")
            .err()
            .expect("invalid member reference passed import");
        assert_eq!(error.kind, StoreErrorKind::Corrupt, "{replacement:?}");
        assert_eq!(
            error.diagnostic,
            if matches!(replacement, Value::DynamicSymbol(_)) {
                "missing dynamic Symbol metadata in transfer"
            } else {
                "invalid continuation expression operand"
            },
            "{replacement:?}"
        );
    }
}
