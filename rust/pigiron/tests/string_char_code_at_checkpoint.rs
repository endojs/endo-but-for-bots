//! Public native callable reflection, cold replay, and authenticated transfer.
#![cfg(all(
    feature = "browser-cli",
    feature = "conformance-cli",
    feature = "native-sqlite",
    not(target_arch = "wasm32")
))]

use std::{env, fs, num::NonZeroU128, path::Path, process::Command};

use pigiron::{
    heap::Value,
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    sqlite::SqliteStore,
    store::{transfer::LogicalCheckpoint, NextHead, Publication, StoreErrorKind, StoreGroup},
    vm::{
        create_bigint_arithmetic_compartment, create_string_char_code_at_compartment, evaluate,
        initialize_consumer_for_profile, open_consumer, recover_resolver, retain_resolver,
        run_resolver_delivery, DeliveryProgress, Endowment, Evaluation, Lineage, Origin,
        PinEntropy, Scalar,
    },
};
use rusqlite::{params, Connection};
use serde_json::{json, Value as Json};

#[allow(dead_code)]
#[path = "support/checkpoint_points.rs"]
mod checkpoint_points;
#[allow(dead_code)]
#[path = "support/cold.rs"]
mod cold;
use cold::Fixture;

const PROFILE: ScriptProfile = ScriptProfile::StringCharCodeAt48;
const PRIOR: ScriptProfile = ScriptProfile::BigIntArithmetic47;
const LINEAGE: Lineage = Lineage::new([48; 32]);
const LINEAGE_HEX: &str = "3030303030303030303030303030303030303030303030303030303030303030";
const ORIGIN: Origin = Origin::new(LINEAGE, 1);
const BUDGET: u64 = 1_000_000;
const NAME: &[u8] = b"\x07\x11String.prototype.charCodeAt";
const LEGACY_NAME: &[u8] = b"\x07\x11String.prototype.slice";

const PARK: &str = r#"
    var reply;
    const gate = new Promise(resolve => { reply = resolve; });
    globalThis.branch = new Compartment();
    globalThis.saved = String.prototype.charCodeAt;
    globalThis.bound = saved.bind('A\uD800B');
    var trace = '';
    var answer = 0;
    const receiver = {
        toString() {
            trace += 'R';
            out(new Uint8Array([82]));
            return '\uFFFF';
        }
    };
    const position = {
        valueOf() {
            trace += 'P';
            out(new Uint8Array([80]));
            return 0;
        }
    };
    function invoke(value) {
        if (saved !== String.prototype.charCodeAt ||
            saved !== branch.globalThis.String.prototype.charCodeAt ||
            Reflect.apply(saved, 'AB', [1]) !== 66 ||
            saved.apply('AB', [1]) !== 66 || bound(1) !== 0xd800) throw 1;
        answer = saved.call(receiver, position);
        out(new Uint8Array([value, answer === 65535 ? 48 : 0]));
        return true;
    }
    async function resume() { invoke(await gate); }
    resume();
    true;
"#;
const CLEAR: &str = "reply = undefined; true;";
const INVOKE: &str = "invoke(42);";
const UNCHANGED: &str = "trace === '' && answer === 0;";
const DONE: &str = "trace === 'RP' && answer === 65535 && bound(1) === 0xd800;";
const REFLECT: &str = r#"
    (function () {
        const proto = String.prototype;
        const fn = proto.charCodeAt;
        const fp = Object.getPrototypeOf(function () {});
        function locked(o, key, value) {
            const desc = Object.getOwnPropertyDescriptor(o, key);
            return desc.value === value && !desc.configurable && !desc.enumerable &&
                !desc.writable && !('get' in desc) && !('set' in desc);
        }
        function typeError(f) {
            try { f(); } catch (e) { return e instanceof TypeError; }
            return false;
        }
        const keys = Reflect.ownKeys(proto);
        return keys.length === 7 && keys[0] === 'length' && keys[1] === 'constructor' &&
            keys[2] === 'charCodeAt' && keys[3] === 'slice' && keys[4] === 'toString' &&
            keys[5] === 'valueOf' && keys[6] === Symbol.iterator &&
            Reflect.ownKeys(fn).join(',') === 'length,name' &&
            locked(proto, 'charCodeAt', fn) &&
            locked(fn, 'length', 1) && locked(fn, 'name', 'charCodeAt') &&
            !Object.isExtensible(fn) && Object.getPrototypeOf(fn) === fp &&
            fn.call === fp.call && Object.getOwnPropertyDescriptor(String, 'charCodeAt') === undefined &&
            Object.getOwnPropertyDescriptor(proto, 'CharCodeAt') === undefined &&
            Object.getOwnPropertyDescriptor(proto, 'charCodeAt\0') === undefined &&
            typeError(() => new fn()) && typeError(() => Reflect.construct(fn, [], Object)) &&
            fn === saved && saved === branch.globalThis.String.prototype.charCodeAt;
    })();
"#;

fn install(group: &mut impl StoreGroup, profile: ScriptProfile, texts: &[&str]) {
    for source in texts {
        let artifact = compile_artifact_for_profile(source, profile).unwrap();
        install_for_profile(group, 1, &artifact, profile).unwrap();
    }
}

fn check(group: &mut impl StoreGroup, profile: ScriptProfile, source: &str) -> u64 {
    match evaluate(group, 1, source, BUDGET).unwrap() {
        (DeliveryProgress::Quiescent { fuel }, Some(Evaluation::Completed(Value::Bool(true)))) => {
            assert_eq!(fuel.schedule, profile.schedule());
            fuel.consumed
        }
        result => panic!("{source}: {result:?}"),
    }
}

fn publish(group: impl StoreGroup, revision: &str) {
    let format_version = group.checkpoint_format().to_owned();
    let result = group.commit(
        NextHead {
            revision: revision.into(),
            format_version,
            consumer: vec![],
        },
        &[],
    );
    assert!(matches!(result, Publication::Committed(_)), "{result:?}");
}

fn seed(store: &SqliteStore, enrolled: bool) {
    let mut group = store.begin(None).unwrap();
    if enrolled {
        initialize_consumer_for_profile(&mut group, LINEAGE, PROFILE).unwrap();
    }
    create_string_char_code_at_compartment(
        &mut group,
        1,
        &[Endowment {
            name: "out".into(),
            tag: 48,
        }],
    )
    .unwrap();
    assert_eq!(
        group.checkpoint_format(),
        if enrolled {
            "48+consumer-invoke-1"
        } else {
            "48"
        }
    );
    install(
        &mut group,
        PROFILE,
        &[PARK, CLEAR, INVOKE, UNCHANGED, DONE, REFLECT],
    );
    check(&mut group, PROFILE, PARK);
    check(&mut group, PROFILE, REFLECT);
    if enrolled {
        retain_resolver(
            &mut group,
            ORIGIN,
            &[114, 101, 112, 108, 121],
            PinEntropy::new([48; 16]),
            "parked",
        )
        .unwrap()
        .unwrap();
        check(&mut group, PROFILE, CLEAR);
    }
    publish(group, "parked");
}

fn image(store: &SqliteStore) -> Json {
    store.export_transfer(LINEAGE_HEX).unwrap().to_json()
}

fn replay(store: &SqliteStore, enrolled: bool, budget: u64, short: bool) -> u64 {
    let head = store.snapshot().unwrap().unwrap();
    let pin = enrolled.then(|| {
        recover_resolver(store, &head, ORIGIN, NonZeroU128::new(1).unwrap())
            .unwrap()
            .unwrap()
    });
    let mut group = if enrolled {
        open_consumer(store, &head, LINEAGE).unwrap()
    } else {
        store.begin(Some("parked")).unwrap()
    };
    let progress = if let Some(pin) = pin {
        run_resolver_delivery(
            &mut group,
            ORIGIN,
            &pin,
            Scalar::NumberBits(42.0_f64.to_bits()),
            budget,
        )
        .unwrap()
    } else {
        let (progress, result) = evaluate(&mut group, 1, INVOKE, budget).unwrap();
        if short {
            assert!(result.is_none());
        } else {
            assert!(
                matches!(result, Some(Evaluation::Completed(Value::Bool(true)))),
                "{result:?}"
            );
        }
        progress
    };
    let schedule = if enrolled {
        "pigiron-script-work-48+consumer-invoke-1"
    } else {
        PROFILE.schedule()
    };
    if short {
        let DeliveryProgress::FuelExhausted { fuel } = progress else {
            panic!("expected Fuel at {budget}: {progress:?}");
        };
        assert_eq!(fuel.schedule, schedule);
        check(&mut group, PROFILE, UNCHANGED);
        group.discard().unwrap();
        assert_eq!(store.snapshot().unwrap(), Some(head.clone()));
        assert!(store.batch(&head, "done").unwrap().is_none());
        return fuel.consumed;
    }
    let DeliveryProgress::Quiescent { fuel } = progress else {
        panic!("expected quiescence at {budget}: {progress:?}");
    };
    assert_eq!(fuel.schedule, schedule);
    check(&mut group, PROFILE, DONE);
    publish(group, "done");
    let head = store.snapshot().unwrap().unwrap();
    let batch = store.batch(&head, "done").unwrap().unwrap();
    assert_eq!(batch.len(), 3);
    for (ordinal, (record, expected)) in batch.iter().zip([&[82][..], &[80], &[42, 48]]).enumerate()
    {
        assert_eq!((record.tag, record.ordinal), (48, ordinal as u64));
        assert_eq!(record.payload, expected);
    }
    fuel.consumed
}

fn alias(image: &Json, name: &str, expected: &[u8]) -> usize {
    let suffix: Vec<_> = name.encode_utf16().flat_map(u16::to_be_bytes).collect();
    image["points"]
        .as_array()
        .unwrap()
        .iter()
        .position(|point| {
            let key: Vec<u8> = serde_json::from_value(point[0][1].clone()).unwrap();
            let value: Vec<u8> = serde_json::from_value(point[1].clone()).unwrap();
            point[0][0] == 1 && key.ends_with(&suffix) && value.ends_with(expected)
        })
        .unwrap()
}

#[test]
#[ignore = "executed as a fresh process by the checkpoint test"]
fn native_char_code_at_child() {
    let store = SqliteStore::open(env::var_os("PIGIRON_CHAR48_DB").unwrap()).unwrap();
    let mode = env::var("PIGIRON_CHAR48_MODE").unwrap();
    let file = env::var_os("PIGIRON_CHAR48_IMAGE").unwrap();
    if mode == "import" {
        let image = serde_json::from_slice(&fs::read(file).unwrap()).unwrap();
        let checkpoint = LogicalCheckpoint::from_json(&image, LINEAGE_HEX).unwrap();
        store.import_transfer(&checkpoint, LINEAGE_HEX).unwrap();
    } else {
        let enrolled = mode != "base";
        let exact: u64 = env::var("PIGIRON_CHAR48_BUDGET").unwrap().parse().unwrap();
        replay(&store, enrolled, exact - 1, true);
        assert_eq!(replay(&store, enrolled, exact, false), exact);
    }
}

fn child(db: &Path, image: &Path, mode: &str, budget: u64) {
    let output = Command::new(env::current_exe().unwrap())
        .args(["--exact", "native_char_code_at_child", "--ignored"])
        .env("PIGIRON_CHAR48_DB", db)
        .env("PIGIRON_CHAR48_IMAGE", image)
        .env("PIGIRON_CHAR48_MODE", mode)
        .env("PIGIRON_CHAR48_BUDGET", budget.to_string())
        .output()
        .unwrap();
    assert!(
        output.status.success() && String::from_utf8_lossy(&output.stdout).contains("1 passed"),
        "{mode}: {}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn ordinary_properties_and_bound_native_reference_replay_cold() {
    for enrolled in [false, true] {
        let warm = Fixture::new();
        let warm_store = SqliteStore::open(warm.path()).unwrap();
        seed(&warm_store, enrolled);
        let exact = replay(&warm_store, enrolled, BUDGET, false);

        let cold = Fixture::new();
        let cold_store = SqliteStore::open(cold.path()).unwrap();
        seed(&cold_store, enrolled);
        let file = cold.path().with_extension("json");
        if enrolled {
            let parked = image(&cold_store);
            alias(&parked, "saved", NAME);
            let refs = parked["points"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|point| {
                    let value: Vec<u8> = serde_json::from_value(point[1].clone()).unwrap();
                    value.windows(NAME.len()).any(|part| part == NAME)
                })
                .count();
            assert!(
                refs >= 2,
                "expected saved property and dormant bound callable"
            );
            fs::write(&file, serde_json::to_vec(&parked).unwrap()).unwrap();
            let transferred = Fixture::new();
            child(&transferred.path(), &file, "import", 0);
            child(&transferred.path(), &file, "consumer", exact);
            let transferred = image(&SqliteStore::open(transferred.path()).unwrap());
            let uninterrupted = image(&warm_store);
            for field in ["head", "lineage", "batches", "points"] {
                assert_eq!(transferred[field], uninterrupted[field], "{field}");
            }
        }
        drop(cold_store);
        child(
            &cold.path(),
            &file,
            if enrolled { "consumer" } else { "base" },
            exact,
        );
        let reopened = SqliteStore::open(cold.path()).unwrap();
        assert_eq!(
            checkpoint_points::points(&cold.path()),
            checkpoint_points::points(&warm.path())
        );
        if enrolled {
            assert_eq!(image(&reopened), image(&warm_store));
        }
    }
}

#[test]
fn predecessor_accepts_retained_history_and_rejects_new_reference_before_use() {
    const PARK_LEGACY: &str = "globalThis.saved = String.prototype.slice; typeof String.prototype.charCodeAt === 'undefined';";
    const LOAD: &str = "globalThis.saved;";
    const CHECK: &str = "saved.call('abc', 1) === 'bc' && (2n * 21n === 42n);";
    let source = Fixture::new();
    let store = SqliteStore::open(source.path()).unwrap();
    let mut group = store.begin(None).unwrap();
    initialize_consumer_for_profile(&mut group, LINEAGE, PRIOR).unwrap();
    create_bigint_arithmetic_compartment(&mut group, 1, &[]).unwrap();
    install(&mut group, PRIOR, &[PARK_LEGACY, LOAD, CHECK]);
    check(&mut group, PRIOR, PARK_LEGACY);
    let exact = check(&mut group, PRIOR, CHECK);
    publish(group, "legacy");
    let head = store.snapshot().unwrap().unwrap();
    let exported = image(&store);
    // Frozen independently by running this profile 47 history at b51e38fdd.
    assert_eq!(exact, 83);
    for (text, expected) in [
        (
            PARK_LEGACY,
            "4f0e56960216aaa84259e4e36b188e4889f3c374bcf0d1874b852ba668a1ba6e",
        ),
        (
            LOAD,
            "6ca05641cd9e0d3b9a8d23b753fd9912b8421df2f67b30539776b3e5028c0bc9",
        ),
        (
            CHECK,
            "8525eb7b8291a3bf743ef5832031cdd3d4ae4fd43f27ce40ebd8a60b246f3a47",
        ),
    ] {
        let artifact = compile_artifact_for_profile(text, PRIOR).unwrap();
        assert_eq!(checkpoint_points::digest(artifact.bytes()), expected);
    }
    assert_eq!(
        checkpoint_points::digest(&serde_json::to_vec(&exported).unwrap()),
        "961317d636460f30dc26c1c78076a3f559647e4809d8ee5bf03fe9a01c8efbd9",
    );
    let checkpoint = LogicalCheckpoint::from_json(&exported, LINEAGE_HEX).unwrap();
    let dest = Fixture::new();
    let dest = SqliteStore::open(dest.path()).unwrap();
    dest.import_transfer(&checkpoint, LINEAGE_HEX).unwrap();
    let mut group = open_consumer(&dest, &head, LINEAGE).unwrap();
    assert_eq!(check(&mut group, PRIOR, CHECK), exact);
    group.discard().unwrap();
    assert_eq!(image(&dest), exported);

    let index = alias(&exported, "saved", LEGACY_NAME);
    let key: Vec<u8> = serde_json::from_value(exported["points"][index][0][1].clone()).unwrap();
    let mut value: Vec<u8> = serde_json::from_value(exported["points"][index][1].clone()).unwrap();
    value.truncate(value.len() - LEGACY_NAME.len());
    value.extend_from_slice(NAME);
    let mut forged = exported;
    forged["points"][index][1] = json!(value);
    assert!(matches!(LogicalCheckpoint::from_json(&forged, LINEAGE_HEX),
        Err(error) if error.kind == StoreErrorKind::Corrupt));
    drop(store);
    let conn = Connection::open(source.path()).unwrap();
    assert_eq!(
        conn.execute(
            "UPDATE pigiron_record SET value = ?1 WHERE space = 1 AND key = ?2",
            params![value, key]
        )
        .unwrap(),
        1
    );
    drop(conn);
    let reopened = SqliteStore::open(source.path()).unwrap();
    let mut group = open_consumer(&reopened, &head, LINEAGE).unwrap();
    assert!(matches!(evaluate(&mut group, 1, LOAD, BUDGET),
        Err(error) if error.kind == StoreErrorKind::Corrupt));
    group.discard().unwrap();
    assert_eq!(reopened.snapshot().unwrap(), Some(head));
}

#[test]
fn unrelated_heap_inventory_does_not_change_cold_open_point_work() {
    let fixture = Fixture::new();
    let store = SqliteStore::open(fixture.path()).unwrap();
    seed(&store, true);
    drop(store);
    let open = || {
        let store = SqliteStore::open(fixture.path()).unwrap();
        let head = store.snapshot().unwrap().unwrap();
        open_consumer(&store, &head, LINEAGE)
            .unwrap()
            .discard()
            .unwrap();
        let work = store.work();
        assert_eq!(work.fullscan_steps, 0);
        assert_eq!(work.written_records, 0);
        work
    };
    let before = open();
    let graph = pigiron::heap::ObjectId::from_bytes(9999_u64.to_be_bytes());
    cold::populate_graph(&fixture.path(), graph, 10_000);
    assert_eq!(open(), before);
}
